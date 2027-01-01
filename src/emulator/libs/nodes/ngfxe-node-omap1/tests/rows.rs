// SPDX-License-Identifier: MPL-2.0

//! A block of the DSP's DMA that waits for no event goes row after row at the pace of its accesses, whatever the core
//! runs beside it. Its rows may go late beside the core's run, and nobody can tell: not a program that asks the DMA how
//! far it is, that reads or writes the words a row is about to, or that runs the code a row lays; nor one put together
//! at random.

#![expect(clippy::unwrap_used, reason = "test code")]

mod support;

use ngfxe_cpu_arm::ArmBus as _;
use ngfxe_emu_core::pins::i2c::I2cTarget as _;
use ngfxe_emu_core::surface::PhoneIo as _;
use ngfxe_emu_core::{Effects, FaultPolicy, Node as _, NodeRun, Origin, RunExit, Time};
use ngfxe_emu_state::{Loader, Saver};
use ngfxe_ip_omap::omap1::{clocks, latches, mcbsp};
use ngfxe_node_omap1::config::Start;
use ngfxe_node_omap1::{Omap1Node, SDRAM_BASE};
use ngfxe_part_audio::aic23b::{self, reg};
use support::{bytes, ms};

/// Where the MPU's program lies, and the subsystem's RAM as the MPU sees it.
const CODE: u32 = SDRAM_BASE + 0x8000;
const RAM: u32 = 0xE000_0000;
/// The DSP's memory management unit.
const MMU: u32 = 0xFFFE_D200;
/// McBSP1, which has the codec's data, and McBSP3, whose generator is its master clock.
const DATA: u32 = mcbsp::DSP_BASES[0];
const CLOCK: u32 = mcbsp::DSP_BASES[1];
/// A microsecond of the node's time.
const BEAT: u64 = ms(1).0 / 1000;

/// The DSP's byte addresses: its program and the handler, 4 KB of each kind of memory for the blocks to go to and fro
/// between, the functions a block may lay, and those it takes them from.
const PROGRAM: u32 = 0x1_0000;
const HANDLER: u32 = 0x1_7000;
const VECTORS: u32 = 0x1_7800;
const PLACES: [(u16, u32); 6] = [
    (0, 0x1_8000),
    (0, 0x1_9000),
    (1, 0x2000),
    (1, 0x3000),
    (2, 0x10_2000),
    (2, 0x10_3000),
];
const FUNCTIONS: u32 = 0x1_A000;
const OTHERS: u32 = 0x1_B000;
/// The words the programs count in and keep what they saw in, from the word `0x200` on.
const SEEN: u32 = 0x200;

/// An MPU that sleeps, and one that asks for the flag of the DSP's first mailbox again and again, which brings the DSP
/// to each question.
const SLEEPS: [u32; 6] = [
    0xE59F_5008, // LDR r5, =ARM_CKCTL
    0xE59F_6008, // LDR r6, =SETARM_IDLE
    0xE585_6004, // STR r6, [r5, #4]
    0xEAFF_FFFD, // B to the STR
    0xFFFE_CE00,
    0x0800,
];
const ASKS: [u32; 4] = [
    0xE59F_0004, // LDR r0, =the mailboxes
    0xE1D0_21BC, // LDRH r2, [r0, #0x1C]
    0xEAFF_FFFD, // B to the LDRH
    0xFFFC_F000,
];

/// `MOV #v, port(#p)`.
fn port(p: u16, v: u16) -> [u8; 6] {
    let ([ph, pl], [vh, vl]) = (p.to_be_bytes(), v.to_be_bytes());
    [0xFB, 0x51, vh, vl, ph, pl]
}

/// The instruction `op` on the word `at`, by its address of 23 bits.
fn on(op: &[u8], at: u32) -> Vec<u8> {
    [op, &at.to_be_bytes()[1..]].concat()
}

/// `ADD AR1, AC1`: AC1 keeps what every load and every function gave, to the end.
const KEEP: [u8; 2] = [0x24, 0x91];

/// `MOV *(#at), AR1` and `MOV AR1, *(#to)`, kept.
fn copy(at: u32, to: u32) -> Vec<u8> {
    [on(&[0xA9, 0x31], at), on(&[0xC9, 0x31], to), KEEP.into()].concat()
}

/// `ADD #k, *(#at)`.
fn add(k: u16, at: u32) -> Vec<u8> {
    let [h, l] = k.to_be_bytes();
    on(&[0xF7, 0x31, h, l], at)
}

/// `RPT #n` and a NOP.
fn pause(n: u16) -> Vec<u8> {
    let [h, l] = n.to_be_bytes();
    vec![0x0C, h, l, 0x20]
}

/// A block of the DMA's: its channel, the port and the address of both ends, the elements and frames, its element's
/// type, its interrupts, the frame's and the element's index of the source and the element's and the frame's of the
/// destination, and `DMA_CCR`.
#[derive(Clone, Copy, Debug)]
struct Block {
    channel: u16,
    from: (u16, u32),
    to: (u16, u32),
    count: (u16, u16),
    kind: u16,
    told: u16,
    index: [i16; 4],
    ccr: u16,
}

/// Both ends post-incremented, no event, on.
const ONCE: u16 = 0x5080;
/// Both ends by their indexes.
const INDEXED: u16 = 0xF080;
/// One block after another without end.
const EVER: u16 = 0x0300;

/// A block of 40 rows of 16 words from the first of the places to the second.
const BLOCK: Block = Block {
    channel: 4,
    from: PLACES[0],
    to: PLACES[1],
    count: (16, 40),
    kind: 1,
    told: 0x21,
    index: [1; 4],
    ccr: ONCE,
};

impl Block {
    /// The instructions that lay its registers and turn it on.
    fn laid(&self) -> Vec<u8> {
        let [sf, se, de, df] = self.index.map(i16::cast_unsigned);
        let regs = [
            (0x0, self.to.0 << 9 | self.from.0 << 2 | self.kind),
            (0x2, self.told),
            (0x4, self.from.1 as u16),
            (0x5, (self.from.1 >> 16) as u16),
            (0x6, self.to.1 as u16),
            (0x7, (self.to.1 >> 16) as u16),
            (0x8, self.count.0),
            (0x9, self.count.1),
            (0xA, sf),
            (0xB, se),
            (0xE, de),
            (0xF, df),
            (0x1, self.ccr),
        ];
        let at = |r: u16| 0x0C00 + 0x20 * self.channel + r;
        regs.iter().flat_map(|&(r, v)| port(at(r), v)).collect()
    }
}

/// `value` at the register `pa`, as the MPU writes it, at the node's time.
fn poke(n: &mut Omap1Node, pa: u32, value: u16) {
    let at = n.now();
    let bus = n.fab_mut();
    bus.instruction_ends(|| at);
    let _ = bus.write16(pa, value, &Origin::default());
}

/// Runs `n` to `h`; what it sends goes nowhere.
fn run(n: &mut Omap1Node, h: u64) {
    while n.now() < Time(h) {
        let exit = n.run_to(Time(h));
        assert!(
            matches!(exit, RunExit::Limit | RunExit::Yield),
            "{exit:?}: {:?}",
            n.take_halt()
        );
        n.take_sends(&mut Vec::new());
    }
}

/// Every section's name and bytes.
fn saved(n: &mut Omap1Node) -> Vec<(String, Vec<u8>)> {
    let names: Vec<String> = n.sections().iter().map(|s| s.name.to_string()).collect();
    let one = |(i, name): (usize, String)| {
        let mut w = Saver::new("a node's section");
        n.visit_section(i, &mut w);
        (name, w.finish().unwrap())
    };
    names.into_iter().enumerate().map(one).collect()
}

/// `n` as `sections` have it.
fn set_back(n: &mut Omap1Node, sections: &[(String, Vec<u8>)]) {
    for (i, (_, s)) in sections.iter().enumerate() {
        let mut r = Loader::new("a node's section", s);
        n.visit_section(i, &mut r);
        assert_eq!((r.remaining(), r.into_error()), (0, None));
    }
    n.loaded();
}

/// A node whose DSP runs `first` once and then `body` round and round beside an MPU that runs `mpu`, while its DMA's
/// channel 1 sends the codec 8 frames after another. The channels 1, 4 and 5 interrupt it at each block's end.
fn node(mpu: &[u32], first: &[u8], body: &[u8]) -> Omap1Node {
    let mut code = vec![
        0x46, 0x52, // BCLR C54CM
        0xFB, 0x92, 0x01, 0x78, 0x98, // MOV #0178h, mmap(@IVPD): the vectors at 0x17800
        0xFB, 0x00, 0xC2, 0x00, 0x98, // MOV #C200h, mmap(@IER0): the DMA's channels 1, 4 and 5
    ];
    let sound = Block {
        channel: 1,
        from: (0, 0x1_C000),
        to: (3, 0x1_1804),
        count: (2, 8),
        kind: 1,
        told: 0x23,
        index: [-15, 15, 1, -3],
        ccr: 0xF3A8,
    };
    // IDLE stops the core alone; the destinations have indexes of their own
    code.extend([port(0x0001, 1), port(0x0E02, 1)].concat());
    code.extend(sound.laid());
    code.extend([0x46, 0xB2]); // BCLR INTM
    code.extend(first);
    code.extend(body);
    let [bh, bl] = i16::try_from(-(body.len() as i32) - 3).unwrap().to_be_bytes();
    code.extend([0x06, bh, bl]); // B to the body
    assert!(PROGRAM + code.len() as u32 <= HANDLER);
    let mut handler = add(1, SEEN);
    handler.extend([0x48, 0x05]); // RETI
    let [_, vh, vm, vl] = HANDLER.to_be_bytes();
    let vector = |n: u8| -> Box<[u8]> { [0, vh, vm, vl, 0xE6, 0x6E, n, 0x98].into() };
    // MOV #k, AR1 and RET, NOPs behind them: 8 bytes a function
    let function = |k: u32| [0x3C, (k as u8) << 4 | 9, 0x48, 0x04, 0x20, 0x20, 0x20, 0x20];
    let noise = |salt: u32| (0..0x1000u32).map(move |k| ((k ^ salt).wrapping_mul(0x9E37_79B1) >> 23) as u8);
    let mut pieces = vec![
        (CODE, bytes(mpu)),
        (RAM + PROGRAM, code.into()),
        (RAM + HANDLER, handler.into()),
        (RAM + VECTORS + 8 * 9, vector(9)),
        (RAM + VECTORS + 8 * 14, vector(14)),
        (RAM + VECTORS + 8 * 15, vector(15)),
        (RAM + FUNCTIONS, [function(1)].repeat(0x200).concat().into()),
        (RAM + OTHERS, (0..0x200).flat_map(|k| function(2 + k % 14)).collect()),
        (RAM + 0x1_C000, noise(77).take(32).collect()),
    ];
    for (salt, (kind, at)) in (0..).zip(PLACES) {
        let at = if kind == 2 {
            SDRAM_BASE + (at & 0xF_FFFF)
        } else {
            RAM + at
        };
        pieces.push((at, noise(salt).collect()));
    }
    let start = Start {
        pieces,
        entry: CODE,
        ..Start::default()
    };
    let mut n = support::codec_node_of(start);
    for (number, bits) in [
        (reg::POWER_DOWN, 0x007),
        (reg::ANALOG, 0x012),
        (reg::DIGITAL, 0),
        (reg::PHONE_LEFT, 0x073),
        (reg::PHONE_RIGHT, 0x079),
        (reg::FORMAT, 0x053),
        (reg::RATE, 0x00D),
        (reg::ACTIVE, 1u16),
    ] {
        let codec = n.fab_mut().d.codec.as_mut().unwrap();
        let mut fx = Effects::new(FaultPolicy::Zero);
        assert!(codec.addressed(aic23b::ADDRESS, false, &mut fx));
        for byte in ((number as u16) << 9 | bits).to_be_bytes() {
            assert!(codec.written(byte, &mut fx));
        }
    }
    for (pa, value) in [
        (latches::DSP_CLKM.base + 0x08, 1 << 1),
        (CLOCK + mcbsp::PCR, mcbsp::CLKXM),
        (CLOCK + mcbsp::SRGR1, 0),
        (CLOCK + mcbsp::SPCR2, mcbsp::GRST),
        (DATA + mcbsp::PCR, 3),
        (DATA + mcbsp::XCR1, 0x00A0),
        (DATA + mcbsp::XCR2, 0x0041),
        (DATA + mcbsp::SPCR2, 0),
        // the DSP's megabyte at 0x100000 is the SDRAM's first
        (MMU + 0x08, 1),
        (MMU + 0x24, 0),
        (MMU + 0x2C, 0),
        (MMU + 0x30, 0x4008),
        (MMU + 0x34, (SDRAM_BASE >> 16) as u16),
        (MMU + 0x38, 0x0300),
        (MMU + 0x28, 1),
        (MMU + 0x08, 3),
        // both processors at 150 MHz
        (clocks::DPLL1_BASE, 0x2CB0),
        // boot mode 5 for the DSP, and its reset ends
        (0xFFFE_C918, 5),
        (0xFFFE_CE10, 6),
    ] {
        poke(&mut n, pa, value);
    }
    // the port asks once the DMA waits for it
    run(&mut n, 20 * BEAT);
    poke(&mut n, DATA + mcbsp::SPCR2, mcbsp::RST | 3 << 4);
    n
}

/// `len` bytes of the DSP's memory from `at` on.
fn peek(n: &Omap1Node, at: u32, len: u32) -> Vec<u8> {
    let pa = if at >> 20 == 0 {
        RAM + at
    } else {
        SDRAM_BASE + (at & 0xF_FFFF)
    };
    n.fab().peek(pa, len).unwrap().to_vec()
}

/// The DMA goes on at its own pace beside a core that sleeps, one whose bundles take a clock, and one whose bundles take
/// several: at each microsecond's end as many of the block's rows are there.
#[test]
fn a_block_goes_at_the_pace_of_its_accesses() {
    const IDLES: &[u8] = &[0x7A, 0x00, 0x00, 0x0C];
    let calls = [&[0x6C][..], &FUNCTIONS.to_be_bytes()[1..]].concat();
    let block = Block {
        count: (9, 200),
        ..BLOCK
    };
    let row = u32::from(block.count.0) * 2;
    let mut paces = [IDLES, &pause(500), &calls].map(|body| {
        let mut n = node(&SLEEPS, &block.laid(), body);
        // the DSP's start is later than the node's
        let rows = |n: &Omap1Node| {
            let (from, to) = (peek(n, block.from.1, 200 * row), peek(n, block.to.1, 200 * row));
            let same = |k: &usize| from[*k..][..row as usize] == to[*k..][..row as usize];
            (0..from.len()).step_by(row as usize).take_while(same).count()
        };
        let mut pace = Vec::new();
        for k in 21..80 {
            run(&mut n, k * BEAT);
            pace.push(rows(&n));
        }
        assert_eq!(pace.last(), Some(&200), "the block is through");
        pace
    });
    paces.each_mut().iter_mut().for_each(|p| p.dedup());
    assert!(paces[0].len() > 4, "{:?}", paces[0]);
    assert_eq!(paces[0], paces[1]);
    assert_eq!(paces[0], paces[2]);
}

/// A state taken anywhere in a block goes on in another node as in the one it is from, to the block's end.
#[test]
fn a_state_taken_in_a_block_goes_on() {
    let calls = [&[0x6C][..], &FUNCTIONS.to_be_bytes()[1..]].concat();
    let block = Block {
        count: (9, 200),
        ..BLOCK
    };
    let start = || node(&SLEEPS, &block.laid(), &calls);
    let (mut n, mut taken) = (start(), Vec::new());
    for k in 0..40 {
        run(&mut n, 21 * BEAT + k * (BEAT + 1061));
        taken.push((n.now().0, saved(&mut n)));
    }
    assert!(n.now().0 < 90 * BEAT);
    run(&mut n, 90 * BEAT);
    let end = saved(&mut n);
    let (from, to) = (peek(&n, block.from.1, 3600), peek(&n, block.to.1, 3600));
    assert_eq!(from, to, "the block is through");
    for (at, state) in &taken {
        let mut other = start();
        run(&mut other, 21 * BEAT);
        set_back(&mut other, state);
        run(&mut other, 90 * BEAT);
        assert!(saved(&mut other) == end, "taken at {at}");
    }
}

/// Runs the program with every row at its time and with rows late, `blocks` or not for the DSP's code, to the times
/// `steps` apart: the two are the same at each, and go on so after the one is set back to what the other saved. How
/// many rows went late.
fn compare(what: &str, blocks: bool, start: impl Fn() -> Omap1Node, steps: impl Iterator<Item = u64>) -> u64 {
    let (mut each, mut late) = (start(), start());
    assert!(each.set_speed("late-rows", false));
    each.set_dsp_xlat(blocks).unwrap();
    late.set_dsp_xlat(blocks).unwrap();
    let before = [&each, &late].map(|n| n.fab().rows_were_late());
    let mut t = each.now().0;
    for (k, step) in steps.enumerate() {
        t += step;
        run(&mut each, t);
        run(&mut late, t);
        let (a, b) = (saved(&mut each), saved(&mut late));
        let differ: Vec<&String> = a.iter().zip(&b).filter(|(a, b)| a != b).map(|(a, _)| &a.0).collect();
        assert!(differ.is_empty(), "{what}, blocks {blocks}, at {t}: {differ:?}");
        if k % 5 == 3 {
            set_back(&mut late, &a);
        }
    }
    assert_eq!(each.fab().rows_were_late(), before[0]);
    late.fab().rows_were_late() - before[1]
}

/// Cuts of a run, `n` of them, from a fraction of a microsecond to some hundred.
fn cuts(n: u64) -> impl Iterator<Item = u64> {
    (0..n).map(|k| 1 + (k * 7_919_777) % (240 * BEAT + 11))
}

/// Twelve programs of the DSP beside the MPU's `mpu`, `blocks` or not for the DSP's code: each is the same with rows late
/// and without.
fn a_row_moved_late_changes_nothing(mpu: &[u32], blocks: bool) {
    let place = |k: usize| PLACES[k].1 >> 1;
    let block = |from: usize, to: usize| Block {
        from: PLACES[from],
        to: PLACES[to],
        ..BLOCK
    };
    // a word in each of four of the rows: they get other values in one of the places, or are read in another
    let word = |of: usize, k: u32| place(of) + 0x10 * (7 + 9 * (k % 4)) + 1;
    let others = |of: usize| -> Vec<u8> { (0..4).flat_map(|k| add(0x101, word(of, k))).collect() };
    let reads = |of: usize| -> Vec<u8> { (0..90).flat_map(|k| copy(word(of, k), SEEN + 5)).collect() };
    let regs = |n: u16, regs: &[u16]| -> Vec<u8> {
        let one = |(k, r): (u32, &u16)| {
            let [h, l] = (0x0C00 + 0x20 * n + r).to_be_bytes();
            // MOV port(#r), AR1 and MOV AR1, *(#to)
            [vec![0xA9, 0x51, h, l], on(&[0xC9, 0x31], SEEN + 1 + k)].concat()
        };
        (0..).zip(regs).flat_map(one).collect()
    };
    let programs: [(&str, Vec<u8>, bool); 12] = [
        (
            "works on its own",
            [block(0, 1).laid(), add(1, SEEN + 9).repeat(150)].concat(),
            true,
        ),
        (
            "asks how far the DMA is",
            [
                block(0, 1).laid(),
                [pause(60), regs(4, &[0xC, 0xD, 0x1])].concat().repeat(8),
            ]
            .concat(),
            true,
        ),
        (
            "asks whether the block has ended",
            [block(2, 5).laid(), [pause(90), regs(4, &[0x3])].concat().repeat(9)].concat(),
            true,
        ),
        (
            "reads the words written",
            [others(0), block(0, 3).laid(), reads(3)].concat(),
            true,
        ),
        (
            "reads them outside",
            [others(0), block(0, 4).laid(), reads(4)].concat(),
            true,
        ),
        (
            "writes what is read",
            [block(2, 1).laid(), add(0x101, place(2) + 0x1C2).repeat(120)].concat(),
            true,
        ),
        (
            "writes that outside",
            [block(5, 1).laid(), add(0x101, place(5) + 0x1C2).repeat(120)].concat(),
            true,
        ),
        (
            "writes what is written",
            [block(4, 0).laid(), add(0x101, place(0) + 0x121).repeat(120)].concat(),
            true,
        ),
        (
            "sleeps until the block's end",
            [block(1, 0).laid(), pause(100), vec![0x7A, 0x00, 0x00, 0x0C]].concat(),
            true,
        ),
        (
            "hears of each row",
            [
                Block {
                    told: 0x29,
                    ..block(0, 1)
                }
                .laid(),
                add(1, SEEN + 9).repeat(150),
            ]
            .concat(),
            false,
        ),
        (
            "turns the block off",
            [
                block(0, 1).laid(),
                pause(300),
                port(0x0C81, 0).to_vec(),
                copy(place(1) + 0x90, SEEN + 5),
            ]
            .concat(),
            true,
        ),
        (
            "has blocks beside one another",
            [
                block(0, 1).laid(),
                Block {
                    channel: 5,
                    kind: 0,
                    count: (24, 60),
                    ..block(1, 4)
                }
                .laid(),
                Block {
                    channel: 0,
                    ccr: INDEXED | EVER,
                    count: (8, 12),
                    index: [33, 1, 3, -5],
                    ..block(4, 2)
                }
                .laid(),
                add(1, SEEN + 9).repeat(100),
                pause(900),
            ]
            .concat(),
            true,
        ),
    ];
    for (what, body, some) in &programs {
        let went = compare(what, blocks, || node(mpu, &[], body), cuts(12));
        assert_eq!(went != 0, *some, "{went} rows late: {what}, blocks {blocks}");
    }
}

/// Each of the MPU's programs, with the DSP's blocks and without: a test for each, as the four take long one after
/// another.
mod a_row_moved_late_changes_nothing {
    use super::{ASKS, SLEEPS, a_row_moved_late_changes_nothing};

    #[test]
    fn beside_an_mpu_that_sleeps() {
        a_row_moved_late_changes_nothing(&SLEEPS, false);
    }

    #[test]
    fn beside_an_mpu_that_sleeps_with_blocks() {
        a_row_moved_late_changes_nothing(&SLEEPS, true);
    }

    #[test]
    fn beside_an_mpu_that_asks() {
        a_row_moved_late_changes_nothing(&ASKS, false);
    }

    #[test]
    fn beside_an_mpu_that_asks_with_blocks() {
        a_row_moved_late_changes_nothing(&ASKS, true);
    }
}

/// A block lays functions over those the DSP calls beside it, one it called before or not: each call runs the function
/// that is there by then.
#[test]
fn a_function_a_row_lays_runs_as_it_stands() {
    let call = |k: u32| {
        [
            &[0x6C][..],
            &(FUNCTIONS + 8 * k).to_be_bytes()[1..],
            &on(&[0xC9, 0x31], SEEN + 16 + k),
            &KEEP,
        ]
        .concat()
    };
    let lays = |from: u32| {
        let block = Block {
            from: (0, from),
            to: (0, FUNCTIONS + 0x100),
            count: (16, 40),
            ..BLOCK
        };
        block.laid()
    };
    // one that is there when it is first called, and one called before it is and on until after
    let first = [pause(600), call(40), [call(100), pause(7)].concat().repeat(70)].concat();
    // functions late in the block, called while it is under way
    let calls: Vec<u8> = (0..60)
        .flat_map(|k| [call(20 + 5 * (k % 32)), pause(11)].concat())
        .collect();
    // laid back afterwards from what there was, which the first of the places keeps
    let body = [
        lays(OTHERS),
        first.clone(),
        pause(3000),
        lays(OTHERS + 0x500),
        first,
        pause(3000),
        lays(OTHERS),
        calls.clone(),
        pause(3000),
        lays(OTHERS + 0x500),
        calls,
        pause(3000),
    ]
    .concat();
    for mpu in [&SLEEPS[..], &ASKS] {
        for blocks in [false, true] {
            let start = || node(mpu, &[], &body);
            let _ = compare("calls what is laid", blocks, start, cuts(14));
        }
    }
}

/// A sequence that looks random and is the same everywhere.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: u32) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(0x5851_F42D_4C95_7F2D)
            .wrapping_add(0x1405_7B7E_F767_814F);
        ((self.0 >> 33) as u32) % n
    }

    fn one_of<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u32) as usize]
    }
}

/// A block put together at random. Its bytes stay within the 4 KB of its places.
fn any_block(d: &mut Dice) -> Block {
    let channel = d.one_of(&[0, 2, 3, 4, 5]);
    let told = d.one_of(&[0x20, 0x21, 0x21, 0x21, 0x20, 0x28, 0x30, 0x24, 0]);
    let more = d.one_of(&[0, 0, 0, 0, 0x40, EVER]);
    if d.below(6) == 0 {
        // functions, whole ones a row
        let rows = 4 + d.below(20) as u16;
        return Block {
            channel,
            from: (0, OTHERS + 8 * d.below(0x100)),
            to: (0, FUNCTIONS + 8 * d.below(0x100)),
            count: (4 * (1 + d.below(4) as u16), rows),
            kind: 1,
            told,
            index: [1; 4],
            ccr: ONCE | more,
        };
    }
    let kind = d.one_of(&[0, 1, 1, 2]);
    let size = 1u32 << kind;
    let count = (2 + d.below(20) as u16, 1 + d.below(24) as u16);
    let mut end = || {
        let (port, at) = d.one_of(&PLACES);
        (port, at + 0x400 + size * d.below(0x100))
    };
    let (from, to) = (end(), end());
    let gap = |d: &mut Dice| (size * d.below(3) + 1) as i16;
    let back = |d: &mut Dice| -((size * d.below(40)) as i16) + 1;
    let (se, de) = (gap(d), gap(d));
    let (sf, df) = if d.below(2) == 0 {
        (gap(d), gap(d))
    } else {
        (back(d), back(d))
    };
    Block {
        channel,
        from,
        to,
        count,
        kind,
        told,
        index: [sf, se, de, df],
        ccr: d.one_of(&[ONCE, INDEXED, INDEXED, 0x9080]) | more,
    }
}

/// A few instructions put together at random: a block, a pause, accesses to the words of the blocks one by one and many
/// in a row, looks at the DMA, calls of the functions a block may lay, a sleep.
fn any_step(d: &mut Dice) -> Vec<u8> {
    let place = |d: &mut Dice| (d.one_of(&PLACES).1 + 0x400 + d.below(0x700)) >> 1;
    let seen = |d: &mut Dice| SEEN + 1 + d.below(30);
    let dma = |d: &mut Dice| {
        let r = d.one_of(&[0x1, 0x3, 0x3, 0x9, 0xC, 0xD, 0xD]);
        (0x0C00 + 0x20 * d.one_of(&[0u16, 2, 3, 4, 5]) + r).to_be_bytes()
    };
    match d.below(16) {
        0..=2 => any_block(d).laid(),
        3..=5 => pause(5 + d.below(400) as u16),
        6 => copy(place(d), seen(d)).repeat(1 + d.below(6) as usize),
        7 => add(d.below(0x1_0000) as u16, place(d)).repeat(1 + d.below(6) as usize),
        // MOV dbl(*(#at)), AC0 and MOV AC0, dbl(*(#to))
        8 => [
            on(&[0xED, 0x31, 0x08], place(d) & !1),
            on(&[0xEB, 0x31, 0x08], place(d) & !1),
        ]
        .concat(),
        // AMAR *(#at), XAR1, RPT #n and ADD #1, *AR1+
        9 | 10 => {
            let n = d.below(60) as u8;
            [on(&[0xEC, 0x31, 0x9E], place(d)), vec![0x0C, 0, n, 0xF7, 0x23, 0, 1]].concat()
        }
        11 | 12 => {
            let [h, l] = dma(d);
            [vec![0xA9, 0x51, h, l], on(&[0xC9, 0x31], seen(d))].concat()
        }
        13 | 14 => {
            let at = FUNCTIONS + 8 * d.below(0x140);
            [&[0x6C][..], &at.to_be_bytes()[1..], &on(&[0xC9, 0x31], seen(d)), &KEEP].concat()
        }
        _ if d.below(3) == 0 => vec![0x7A, 0x00, 0x00, 0x0C],
        _ => add(3, seen(d)).repeat(20),
    }
}

/// The programs of [`a_row_moved_late_changes_nothing_to_any_program`].
const SEEDS: core::ops::Range<u64> = 0..24;

/// Programs put together at random, each round and round: the same with rows late and without, at any end of a run and
/// after any save.
#[test]
fn a_row_moved_late_changes_nothing_to_any_program() {
    let mut went = [0; 2];
    for seed in SEEDS {
        let mut d = Dice(seed * 0x9E37 + 1);
        let steps = 4 + d.below(14);
        let body: Vec<u8> = (0..steps).flat_map(|_| any_step(&mut d)).collect();
        let (mpu, blocks) = (if seed & 1 == 0 { &SLEEPS[..] } else { &ASKS }, seed & 6 != 0);
        let mut cut = Dice(seed + 7);
        let times = (0..10).map(move |_| 1 + u64::from(cut.below(200 * BEAT as u32)));
        went[usize::from(blocks)] += compare(&format!("seed {seed}"), blocks, || node(mpu, &[], &body), times);
    }
    assert!(went.iter().all(|&n| n > 100), "{went:?} rows late");
}
