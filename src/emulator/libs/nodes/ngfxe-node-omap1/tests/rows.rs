// SPDX-License-Identifier: MPL-2.0

//! A block of the DSP's DMA that waits for no event goes row after row at the pace of its accesses, whatever the core
//! runs beside it.

#![expect(clippy::unwrap_used, reason = "test code")]

mod support;

use ngfxe_cpu_arm::ArmBus as _;
use ngfxe_emu_core::pins::i2c::I2cTarget as _;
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

/// An MPU that sleeps.
const SLEEPS: [u32; 6] = [
    0xE59F_5008, // LDR r5, =ARM_CKCTL
    0xE59F_6008, // LDR r6, =SETARM_IDLE
    0xE585_6004, // STR r6, [r5, #4]
    0xEAFF_FFFD, // B to the STR
    0xFFFE_CE00,
    0x0800,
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
