// SPDX-License-Identifier: MPL-2.0

//! The node runs small programs, as a machine beside it would run it: the MPU over its tables, the chip's clocks,
//! timers, interrupts, debug port and DMA together. A program's result does not depend on how the run is cut, and a
//! saved node goes on as the one it was saved from.

#![expect(clippy::unwrap_used, reason = "test code")]

mod support;

use ngfxe_card::disk::Disk;
use ngfxe_cpu_arm::Ti925tCaches;
use ngfxe_cpu_arm::arch::UNITS;
use ngfxe_emu_core::build::LaidMedia;
use ngfxe_emu_core::surface::{Applied, Input, PhoneIo as _};
use ngfxe_emu_core::xlat::store::Key;
use ngfxe_emu_core::{DiagEvent, Node as _, NodeRun, RunExit, Time};
use ngfxe_emu_state::{Loader, Saver};
use ngfxe_ip_omap::omap1::clocks::{self, Dpll, status};
use ngfxe_ip_omap::omap1::{gpio, i2c, intc, latches, lcd, mpuio, uwire, watchdog};
use ngfxe_node_omap1::config::Start;
use ngfxe_node_omap1::keys::{DOOR, GLASS, LID};
use ngfxe_node_omap1::levers;
use ngfxe_node_omap1::map::CONFIG;
use ngfxe_node_omap1::mpu_xlat_setup::{MpuXlatMode, MpuXlatSetup};
use ngfxe_node_omap1::screens::Port;
use ngfxe_node_omap1::{DOC_SLOT, MMC_SLOT, Omap1Node, REFERENCE_TICKS, SDRAM_BASE, TIME_BASE, plain_profile};
use ngfxe_part_audio::aic23b;
use ngfxe_part_mem::docg3::{self, reg};
use support::{bytes, ms};

/// Where a program lies and starts.
const CODE: u32 = SDRAM_BASE + 0x8000;
/// Where it leaves its results.
const RESULT: u32 = SDRAM_BASE + 0x1000;
/// Its translation table.
const TABLE: u32 = SDRAM_BASE + 0x4000;

/// A node that starts at [`CODE`], `words` there and `more` laid.
fn node(words: &[u32], more: Vec<(u32, Box<[u8]>)>) -> Omap1Node {
    support::node_of(started(words, more))
}

/// The start of such a node.
fn started(words: &[u32], more: Vec<(u32, Box<[u8]>)>) -> Start {
    let mut pieces = vec![(CODE, bytes(words))];
    pieces.extend(more);
    Start {
        pieces,
        entry: CODE,
        regs: Vec::new(),
        at_reset: false,
    }
}

/// Runs `n` to `h`.
fn run(n: &mut Omap1Node, h: Time) {
    while n.now() < h {
        let exit = n.run_to(h);
        assert!(
            matches!(exit, RunExit::Limit | RunExit::Yield),
            "{exit:?}: {:?}",
            n.take_halt()
        );
    }
}

/// The word at `at`.
fn word(n: &Omap1Node, at: u32) -> u32 {
    u32::from_le_bytes(n.fab().peek(at, 4).unwrap().try_into().unwrap())
}

/// The lines it printed.
fn printed(n: &mut Omap1Node) -> Vec<String> {
    let mut diags = Vec::new();
    n.take_diags(&mut diags);
    diags.iter().map(DiagEvent::to_string).collect()
}

/// Every section's bytes.
fn saved(n: &mut Omap1Node) -> Vec<Vec<u8>> {
    (0..n.sections().len())
        .map(|i| {
            let mut w = Saver::new("a node's section");
            n.visit_section(i, &mut w);
            w.finish().unwrap()
        })
        .collect()
}

/// A program, word by word: the few instructions these need, ARM state.
#[derive(Default)]
struct Asm {
    words: Vec<u32>,
    /// Literals to lay behind the code: the instruction that loads each, its value.
    literals: Vec<(usize, u32)>,
}

impl Asm {
    fn op(&mut self, w: u32) -> &mut Self {
        self.words.push(w);
        self
    }
    /// `LDR rd, =v`
    fn load(&mut self, rd: u32, v: u32) -> &mut Self {
        self.literals.push((self.words.len(), v));
        self.op(0xE59F_0000 | rd << 12)
    }
    /// `MOV rd, #v`, `v` a byte
    fn mov(&mut self, rd: u32, v: u32) -> &mut Self {
        assert!(v < 256);
        self.op(0xE3A0_0000 | rd << 12 | v)
    }
    /// `STR rd, [rn, #off]`
    fn str(&mut self, rd: u32, rn: u32, off: u32) -> &mut Self {
        self.op(0xE580_0000 | rn << 16 | rd << 12 | off)
    }
    /// `LDR rd, [rn, #off]`
    fn ldr(&mut self, rd: u32, rn: u32, off: u32) -> &mut Self {
        self.op(0xE590_0000 | rn << 16 | rd << 12 | off)
    }
    /// `STRH rd, [rn, #off]`
    fn strh(&mut self, rd: u32, rn: u32, off: u32) -> &mut Self {
        assert!(off < 256);
        self.op(0xE1C0_00B0 | rn << 16 | rd << 12 | (off & 0xF0) << 4 | off & 0xF)
    }
    /// `LDRH rd, [rn, #off]`
    fn ldrh(&mut self, rd: u32, rn: u32, off: u32) -> &mut Self {
        assert!(off < 256);
        self.op(0xE1D0_00B0 | rn << 16 | rd << 12 | (off & 0xF0) << 4 | off & 0xF)
    }
    /// `STRB rd, [rn, #off]`
    fn strb(&mut self, rd: u32, rn: u32, off: u32) -> &mut Self {
        self.op(0xE5C0_0000 | rn << 16 | rd << 12 | off)
    }
    /// `value` at `[rn, #off]`, through r12.
    fn put16(&mut self, rn: u32, off: u32, value: u32) -> &mut Self {
        self.load(12, value).strh(12, rn, off)
    }
    /// `ADD rd, rd, #v`
    fn add(&mut self, rd: u32, v: u32) -> &mut Self {
        self.op(0xE280_0000 | rd << 16 | rd << 12 | v)
    }
    /// A branch to the word `to`, under condition `cond` (14 always, 0 EQ, 1 NE).
    fn branch(&mut self, cond: u32, to: usize) -> &mut Self {
        let off = to as i32 - self.words.len() as i32 - 2;
        self.op(cond << 28 | 0x0A00_0000 | off as u32 & 0x00FF_FFFF)
    }
    /// The place of the next instruction.
    fn here(&self) -> usize {
        self.words.len()
    }
    /// The program, its literals behind it.
    fn done(&mut self) -> Vec<u32> {
        let mut words = core::mem::take(&mut self.words);
        for &(at, v) in &self.literals {
            let off = (words.len() - at - 2) * 4;
            assert!(off < 4096);
            words[at] |= off as u32;
            words.push(v);
        }
        words
    }
}

/// The clock manager, UART3, MPU timer 1, the level 1 handler, the MPU's port into the DSP.
const CLKM: u32 = 0xFFFE_CE00;
const UART3: u32 = 0xFFFB_9800;
const TIMER1: u32 = 0xFFFE_C500;
const LEVEL1: u32 = 0xFFFE_CB00;
const MPUI: u32 = 0xFFFE_C900;

/// The debug port from the 12 MHz reference, the divisor 6: 125,000 bit/s.
fn debug_port(a: &mut Asm) {
    // the peripherals' clock and the reference on
    a.load(0, CLKM).put16(0, 8, 0x0006);
    a.load(1, UART3);
    // LCR's latch bit, the divisor, 8 data bits, the FIFO on, MDR1 the 16 x UART
    for (off, v) in [(0x0C, 0x83), (0, 6), (4, 0), (0x0C, 0x03), (8, 0x01), (0x20, 0x00)] {
        a.mov(2, v).strb(2, 1, off);
    }
}

#[test]
fn a_program_writes_to_the_debug_port() {
    let mut a = Asm::default();
    debug_port(&mut a);
    for c in b"hello\n" {
        a.mov(2, u32::from(*c)).strb(2, 1, 0);
    }
    let end = a.here();
    a.branch(14, end);
    let mut n = node(&a.done(), Vec::new());
    run(&mut n, ms(2));
    assert_eq!(printed(&mut n), ["uart3     hello"]);
    assert_eq!(n.fab().d.catch.line(), None);
}

/// A program whose MPU waits for timer 1's interrupts and counts them, its vectors over the tables' first megabyte.
fn ticking() -> Omap1Node {
    // the handler, at the IRQ vector: ends the interrupt at level 1, adds one to the count
    let mut irq = Asm::default();
    irq.load(8, LEVEL1)
        .ldr(9, 8, 0x10)
        .mov(9, 1)
        .str(9, 8, 0x18)
        .load(8, RESULT)
        .ldr(9, 8, 0)
        .add(9, 1)
        .str(9, 8, 0)
        // SUBS pc, lr, #4
        .op(0xE25E_F004);
    let mut vectors = vec![0; 6];
    vectors.extend(irq.done());

    let mut a = Asm::default();
    // the tables, every domain a manager's, the MMU on
    a.load(0, TABLE)
        .op(0xEE02_0F10) // MCR p15, 0, r0, c2, c0
        .op(0xE3E0_0000) // MVN r0, #0
        .op(0xEE03_0F10) // MCR p15, 0, r0, c3, c0
        .op(0xEE11_0F10) // MRC p15, 0, r0, c1, c0
        .op(0xE380_0001) // ORR r0, r0, #1
        .op(0xEE01_0F10) // MCR p15, 0, r0, c1, c0
        .op(0xE1A0_0000)
        .op(0xE1A0_0000);
    // the timers' clock on; timer 1: 12 MHz over 2, 6,000 of them, again and again
    a.load(0, CLKM).put16(0, 8, 0x0080);
    a.load(1, TIMER1).load(2, 5999).str(2, 1, 4).mov(2, 0x23).str(2, 1, 0);
    // level 1: source 26 an edge, on IRQ, unmasked
    a.load(3, LEVEL1).mov(2, 0).str(2, 3, 0x1C + 26 * 4);
    a.load(2, !(1 << 26)).str(2, 3, 4);
    // IRQ on in the CPSR
    a.op(0xE3A0_2053).op(0xE121_F002); // MOV r2, #0x53; MSR cpsr_c, r2
    let wait = a.here();
    a.op(0xE3A0_2000).op(0xEE07_2F90); // MOV r2, #0; MCR p15, 0, r2, c7, c0, 4
    a.branch(14, wait);

    // sections: the vectors' megabyte the SDRAM's first; the SDRAM and the registers onto themselves
    let mut table = vec![0u32; 4096];
    let section = |pa: u32| pa & 0xFFF0_0000 | 0xC12;
    table[0] = section(SDRAM_BASE);
    table[0x100] = section(SDRAM_BASE);
    table[0xFFF] = section(0xFFF0_0000);
    node(&a.done(), vec![(SDRAM_BASE, bytes(&vectors)), (TABLE, bytes(&table))])
}

#[test]
fn a_waiting_program_counts_its_timer_s_interrupts() {
    let mut n = ticking();
    run(&mut n, Time(ms(10).0 + ms(1).0 / 2));
    assert_eq!(word(&n, RESULT), 10, "one a millisecond");
    let steps = n.core().counts().steps;
    assert!(steps < 1_000, "{steps} instructions: the MPU waits between them");
    // what it waited and what it ran, by the core's own count of its cycles, are the whole time
    let both = |n: &Omap1Node| {
        let (num, den) = n.core().clock().ratio();
        let ran = n.core().census().units * num / (den * u64::from(UNITS)) / (TIME_BASE.master_hz() / 1_000_000);
        (n.waited_us().unwrap(), ran)
    };
    let (waited, ran) = both(&n);
    assert!((waited + ran).abs_diff(10_500) <= 2, "{waited} us waited, {ran} us ran");
    assert!(waited > 9_000, "{waited} of 10,500 us");
    // a node loaded from it counts on from there
    let state = saved(&mut n);
    let mut later = restored(ticking(), &state);
    run(&mut later, ms(12));
    let (waited, ran) = both(&later);
    assert!((waited + ran).abs_diff(1_500) <= 2, "{waited} us waited, {ran} us ran");
}

#[test]
fn the_state_does_not_depend_on_how_the_run_is_cut() {
    let (mut whole, mut cut) = (ticking(), ticking());
    run(&mut whole, ms(5));
    let mut t = 0;
    for step in (0u64..).map(|k| 1 + (k * 7_919) % 100_003) {
        t = (t + step).min(ms(5).0);
        run(&mut cut, Time(t));
        if t == ms(5).0 {
            break;
        }
    }
    let names: Vec<String> = whole.sections().iter().map(|s| s.name.to_string()).collect();
    for ((name, a), b) in names.iter().zip(saved(&mut whole)).zip(saved(&mut cut)) {
        assert!(a == b, "{name} differs");
    }
    // nor does the time it waited, a count beside its state
    let [a, b] = [&whole, &cut].map(|n| n.waited_us().unwrap());
    assert!(a.abs_diff(b) <= 1, "{a} and {b} us");
}

/// `n` with every section of `state` loaded.
fn restored(mut n: Omap1Node, state: &[Vec<u8>]) -> Omap1Node {
    for (i, s) in state.iter().enumerate() {
        let mut r = Loader::new("a node's section", s);
        n.visit_section(i, &mut r);
        assert_eq!((r.remaining(), r.into_error()), (0, None));
    }
    n.loaded();
    n
}

#[test]
fn a_saved_node_goes_on_as_the_one_it_was_saved_from() {
    let mut a = ticking();
    run(&mut a, Time(ms(3).0 + 12_345));
    assert_ne!(
        *a.core().caches(),
        Ti925tCaches::default(),
        "its TLBs hold what it walked"
    );
    let state = saved(&mut a);
    let mut b = restored(ticking(), &state);
    for n in [&mut a, &mut b] {
        run(n, ms(7));
        assert_eq!(word(n, RESULT), 6);
    }
    assert_eq!(saved(&mut a), saved(&mut b));
}

/// A program that starts timer 1 for 2 ms, once, writes `idlect1` to `ARM_IDLECT1` and, with `waits`, waits for an
/// interrupt; the 32 kHz timer's ends its sleep after 3 ms. It leaves timer 1's count and the requests it wakes with,
/// wipes the requests as a kernel's wake-up does, waits for timer 1's, and leaves the source that came.
fn sleeping(idlect1: u16, waits: bool) -> Omap1Node {
    const LEVEL2: u32 = 0xFFFE_0000;
    const TIMER32K: u32 = 0xFFFB_9000;
    // MOV r2, #0; MCR p15, 0, r2, c7, c0, 4
    let wait = |a: &mut Asm| {
        a.op(0xE3A0_2000).op(0xEE07_2F90);
    };
    let mut a = Asm::default();
    let on = clocks::enable::TIMCK | clocks::enable::XORPCK;
    a.load(0, CLKM).put16(0, clocks::IDLECT2, u32::from(on));
    // DPLL1 at 12 MHz * 25 / 2: not the clock a node that opens a kept one is built with
    a.load(6, clocks::DPLL1_BASE).put16(6, 0, 0x2CB0);
    // level 2's source 22 alone gets through, by level 1's source 0, a level
    a.load(8, LEVEL1).load(7, LEVEL2).load(4, RESULT);
    a.mov(2, 2).str(2, 8, 0x1C);
    a.load(2, !(1 << 22)).str(2, 7, 4).load(2, !1).str(2, 8, 4);
    // 100 sleep clocks, once; then timer 1: 12 MHz over 2, 12,000 of them, once
    a.load(1, TIMER32K).mov(2, 99).str(2, 1, 0).mov(2, 7).str(2, 1, 8);
    a.load(1, TIMER1).load(2, 11_999).str(2, 1, 4).mov(2, 0x21).str(2, 1, 0);
    a.put16(0, clocks::IDLECT1, u32::from(idlect1));
    if waits {
        wait(&mut a);
    }
    a.put16(0, clocks::IDLECT1, 0x0400);
    a.ldr(2, 1, 8).str(2, 4, 4).ldr(2, 8, 0).str(2, 4, 8);
    for handler in [7, 8] {
        a.ldr(2, handler, 0x10).mov(2, 1).str(2, handler, 0x18);
        a.mov(2, 0).str(2, handler, 0);
    }
    a.load(2, !(1 << 26)).str(2, 8, 4);
    wait(&mut a);
    a.ldr(2, 8, 0x10).str(2, 4, 0);
    let end = a.here();
    a.branch(14, end);
    node(&a.done(), Vec::new())
}

/// The two ways into the MPU's idle mode with `IDLTIM_ARM` set: the wait-for-interrupt instruction, `SETARM_IDLE`.
const TIMERS_STAND: [(u16, bool); 2] = [
    (0x0400 | clocks::IDLTIM_ARM, true),
    (0x0400 | clocks::IDLTIM_ARM | clocks::SETARM_IDLE, false),
];

#[test]
fn a_timer_whose_clock_idles_with_the_mpu_goes_on_after_the_wake() {
    for (idlect1, waits) in TIMERS_STAND {
        let mut n = sleeping(idlect1, waits);
        run(&mut n, ms(5));
        let left = word(&n, RESULT + 4);
        assert!((11_000..11_999).contains(&left), "{idlect1:04X}: {left} counts left");
        assert_eq!(
            word(&n, RESULT + 8) >> 26 & 1,
            0,
            "{idlect1:04X}: nothing came in the sleep"
        );
        run(&mut n, ms(6));
        assert_eq!(word(&n, RESULT), 26, "{idlect1:04X}");
        assert_eq!(n.fab().d.timers[0].zeros, 1);
    }
    // with IDLTIM_ARM 0 the timer ends in the sleep, and the wake-up wipes its request
    for (idlect1, waits) in [(0x0400, true), (0x0400 | clocks::SETARM_IDLE, false)] {
        let mut n = sleeping(idlect1, waits);
        run(&mut n, ms(20));
        assert_eq!(word(&n, RESULT + 4), 0, "{idlect1:04X}");
        assert_eq!(word(&n, RESULT + 8) >> 26 & 1, 1, "{idlect1:04X}");
        assert_eq!(word(&n, RESULT), 0, "{idlect1:04X}");
    }
}

/// The clock stands from the end of the instruction that waits, wherever a run ends: a node cut or saved around it, or
/// translated, is the one left alone.
#[test]
fn a_timer_s_idle_does_not_depend_on_how_the_run_is_cut() {
    for (idlect1, waits) in TIMERS_STAND {
        let make = || sleeping(idlect1, waits);
        let mut whole = make();
        run(&mut whole, ms(1));
        let from = whole.fab().d.timers[0].down.epoch;
        assert!((1..ms(1).0).contains(&from), "the count stands since {from}");
        run(&mut whole, ms(6));
        let names: Vec<String> = whole.sections().iter().map(|s| s.name.to_string()).collect();
        let want = saved(&mut whole);
        let same = |n: &mut Omap1Node, what: &str| {
            run(n, ms(6));
            for ((name, a), b) in names.iter().zip(&want).zip(saved(n)) {
                assert!(*a == b, "{idlect1:04X}: {name} differs, {what}");
            }
        };
        // a few of the core's instructions before and behind
        let cuts = (from - 400..from + 400).step_by(89);
        for t in cuts.chain([from - 1, from, from + 1, ms(2).0, ms(3).0 + 12_345]) {
            let mut n = make();
            run(&mut n, Time(t));
            let state = saved(&mut n);
            same(&mut n, &format!("cut at {t}"));
            same(&mut restored(make(), &state), &format!("saved at {t}"));
        }
        for mode in [MpuXlatMode::On, MpuXlatMode::Check] {
            let mut n = make();
            let setup = MpuXlatSetup {
                hot: 1,
                here: true,
                ..MpuXlatSetup::default()
            };
            n.set_mpu_xlat(mode, setup).unwrap();
            same(&mut n, &format!("{mode:?}"));
        }
    }
}

#[test]
fn a_dma_channel_copies_the_sdram_and_ends_with_an_interrupt() {
    const DMA: u32 = 0xFFFE_D800;
    let from = SDRAM_BASE + 0x2000;
    let mut a = Asm::default();
    a.load(0, DMA);
    // channel 0: words, both ends on EMIFF, both addresses stepping, 4 frames of 16, an interrupt at the block's end
    for (off, v) in [
        (0x00, 0x0002),
        (0x02, 0x5000),
        (0x04, 0x0020),
        (0x08, from & 0xFFFF),
        (0x0A, from >> 16),
        (0x0C, RESULT & 0xFFFF),
        (0x0E, RESULT >> 16),
        (0x10, 16),
        (0x12, 4),
    ] {
        a.put16(0, off, v);
    }
    a.load(12, 0x5080).strh(12, 0, 0x02);
    let poll = a.here();
    a.ldrh(1, 0, 0x06).op(0xE311_0020).branch(0, poll); // TST r1, #0x20; BEQ
    a.load(2, RESULT).str(1, 2, 0x100);
    let end = a.here();
    a.branch(14, end);
    let data: Vec<u32> = (0..64).map(|k| 0x0101_0101 * k).collect();
    let mut n = node(&a.done(), vec![(from, bytes(&data))]);
    run(&mut n, ms(1));
    for (k, v) in data.iter().enumerate() {
        assert_eq!(word(&n, RESULT + 4 * k as u32), *v, "word {k}");
    }
    assert_ne!(word(&n, RESULT + 0x100) & 0x20, 0, "the block's end in CSR");
}

#[test]
fn a_reset_the_software_asks_ends_the_run_in_words() {
    let mut a = Asm::default();
    a.load(0, CLKM).put16(0, 0x10, 0x0008);
    let end = a.here();
    a.branch(14, end);
    let mut n = node(&a.done(), Vec::new());
    assert_eq!(n.run_to(ms(1)), RunExit::Stop);
    assert!(n.now() < ms(1), "at the store");
    let why = n.take_halt().unwrap();
    assert!(why.contains("ARM_RSTCT1"), "{why}");
}

/// A reset of the chip empties the TLBs and the caches, and closes the rows the SDRAM had open.
#[test]
fn a_reset_of_the_chip_leaves_no_translation_and_no_open_row() {
    /// The row the fourth bank has open, none for `u32::MAX`: the last word of the memory's section.
    fn fourth(n: &mut Omap1Node) -> u32 {
        let of = |s: &ngfxe_emu_core::SectionDecl| s.name.to_string().contains("sdram");
        let i = n.sections().iter().position(of).unwrap();
        let mut w = Saver::new("the memory's rows");
        n.visit_section(i, &mut w);
        u32::from_le_bytes(*w.finish().unwrap().last_chunk().unwrap())
    }
    let mut a = Asm::default();
    // the starts are counted; the second one ends here
    a.load(1, RESULT).ldr(2, 1, 0).add(2, 1).str(2, 1, 0);
    a.op(0xE352_0002); // CMP r2, #2
    let second = a.here();
    a.op(0);
    // a word in the fourth bank, then the MMU and both caches on, and the reset
    a.load(5, SDRAM_BASE + 0x1800).ldr(6, 5, 0);
    a.load(0, TABLE)
        .op(0xEE02_0F10) // MCR p15, 0, r0, c2, c0
        .op(0xE3E0_0000) // MVN r0, #0
        .op(0xEE03_0F10) // MCR p15, 0, r0, c3, c0
        .op(0xEE11_0F10) // MRC p15, 0, r0, c1, c0
        .op(0xE380_0005) // ORR r0, r0, #5
        .op(0xE380_0A01) // ORR r0, r0, #0x1000
        .op(0xEE01_0F10) // MCR p15, 0, r0, c1, c0
        .op(0xE1A0_0000)
        .op(0xE1A0_0000);
    a.load(0, CLKM).put16(0, 0x10, 0x0008);
    let end = a.here();
    a.branch(14, end);
    a.words[second] = 0x0A00_0000 | (end - second - 2) as u32; // BEQ end
    let mut table = vec![0u32; 4096];
    table[0x100] = SDRAM_BASE | 0xC1E;
    table[0xFFF] = 0xFFF0_0C12;
    let mut n = support::node_of(Start {
        pieces: vec![(CODE, bytes(&a.done())), (TABLE, bytes(&table))],
        entry: CODE,
        regs: Vec::new(),
        at_reset: true,
    });
    let (mut held, mut open) = (false, false);
    for k in 1..=400 {
        run(&mut n, Time(ms(2).0 / 400 * k));
        if word(&n, RESULT) == 1 {
            held |= *n.core().caches() != Ti925tCaches::default();
            open |= fourth(&mut n) != u32::MAX;
        }
    }
    assert_eq!(
        (word(&n, RESULT), held, open),
        (2, true, true),
        "two starts, the first one's marks"
    );
    assert_eq!(*n.core().caches(), Ti925tCaches::default());
    assert_eq!(fourth(&mut n), u32::MAX);
}

/// Where the start stands in the boot device's place, a reset of the chip makes it again: `ARM_SYSST` shows its cause,
/// the blocks start again but for what TI's list keeps, and the memory keeps what it holds \[C:doc: SPRU678A §3.9\].
#[test]
fn a_reset_of_the_chip_makes_the_start_again() {
    // by software, and by the watchdog at a wrong second word of the pair that stops it
    for (bites, cause) in [(false, status::GLOB_SWRST), (true, status::ARM_WDRST)] {
        let mut a = Asm::default();
        // the starts are counted, each one's ARM_SYSST and r3 kept, the causes cleared
        a.load(0, CLKM).load(1, RESULT);
        a.ldr(2, 1, 0).add(2, 1).str(2, 1, 0);
        a.op(0xE081_4102); // ADD r4, r1, r2, LSL #2
        a.ldrh(5, 0, 0x18).strh(5, 4, 0).str(3, 1, 0x20);
        a.put16(0, 0x18, 0);
        a.op(0xE352_0002); // CMP r2, #2
        let second = a.here();
        a.op(0);
        // the pin block, both interrupt handlers' masks, the configuration module, DPLL1; then the reset
        a.load(6, mpuio::BASE);
        a.put16(6, mpuio::OUTPUT, 0x0040).put16(6, mpuio::IO_CNTL, 0xFFBF);
        a.put16(6, mpuio::GPIO_MASKIT, 0xFFF7).put16(6, mpuio::INT_EDGE, 0x0008);
        for (at, v) in [
            (intc::L1_BASE + intc::MIR, 0x1234_5678),
            (intc::L2_BASE + intc::MIR, 0x89AB_CDEF),
            (latches::CONFIG.base + latches::COMP_MODE_CTRL_0, latches::NATIVE),
        ] {
            a.load(6, at).load(7, v).str(7, 6, 0);
        }
        a.load(6, clocks::DPLL1_BASE).put16(6, 0, 0x2CB0);
        if bites {
            a.load(6, watchdog::BASE);
            a.put16(6, watchdog::MODE, 0x00F5).put16(6, watchdog::MODE, 0);
        } else {
            a.put16(0, 0x10, 0x0008);
        }
        let end = a.here();
        a.branch(14, end);
        a.words[second] = 0x0A00_0000 | (end - second - 2) as u32; // BEQ end
        let mut n = support::node_of(Start {
            pieces: vec![(CODE, bytes(&a.done()))],
            entry: CODE,
            regs: vec![(3, 0x5AA5)],
            at_reset: true,
        });
        run(&mut n, ms(5));
        assert_eq!(word(&n, RESULT), 2, "two starts");
        let sysst = |k: u32| word(&n, RESULT + 4 * k) as u16;
        assert_eq!(sysst(1), status::POR | status::EXT_RST | status::ARM_MCRST);
        assert_eq!(sysst(2), cause | status::ARM_MCRST);
        assert_eq!(word(&n, RESULT + 0x20), 0x5AA5, "its registers");
        let d = &n.fab().d;
        assert_eq!((d.mpuio.out, d.mpuio.dir), (0x0040, 0xFFBF), "kept");
        assert_eq!((d.mpuio.pin_mask, d.mpuio.rising), (0, 0), "reset");
        assert_eq!((d.level2.mir, d.level1.mir), (0x89AB_CDEF, u32::MAX), "kept, reset");
        assert_eq!(d.kept[CONFIG].get(latches::COMP_MODE_CTRL_0), latches::NATIVE, "kept");
        assert_eq!(d.dpll.ctl, Dpll::new().ctl, "every reset stops DPLL1");
        assert_eq!(n.core().clock(), n.fab().tree.mpu, "and the core has its clock");
    }
}

/// A reset of the chip stops the clocks the DSP's clock manager gave, with the chip's own clocks as they were too: its
/// watchdog's and its serial ports'.
#[test]
fn a_reset_of_the_chip_stops_the_dsp_s_clocks() {
    let mut a = Asm::default();
    // the starts are counted; the second one ends here
    a.load(1, RESULT).ldr(2, 1, 0).add(2, 1).str(2, 1, 0);
    a.op(0xE352_0002); // CMP r2, #2
    let second = a.here();
    a.op(0);
    // DSP_IDLECT2's EN_XORPCK and EN_WDTCK, a while with them, then the reset
    a.load(3, latches::DSP_CLKM.base).put16(3, 0x08, 0x0003);
    a.load(4, 100);
    let wait = a.here();
    a.op(0xE254_4001).branch(1, wait); // SUBS r4, r4, #1; BNE
    a.load(0, CLKM).put16(0, 0x10, 0x0008);
    let end = a.here();
    a.branch(14, end);
    a.words[second] = 0x0A00_0000 | (end - second - 2) as u32; // BEQ end
    let mut n = support::node_of(Start {
        pieces: vec![(CODE, bytes(&a.done()))],
        entry: CODE,
        regs: Vec::new(),
        at_reset: true,
    });
    let clocks = |n: &Omap1Node| {
        let d = &n.fab().d;
        [
            d.mcbsps[0].clock.is_some(),
            d.mcbsps[2].clock.is_some(),
            d.side.watchdog.clocked,
        ]
    };
    let mut ran = false;
    for k in 1..=500 {
        run(&mut n, Time(ms(5).0 / 500 * k));
        ran |= clocks(&n) == [true; 3];
    }
    assert_eq!(
        (word(&n, RESULT), ran),
        (2, true),
        "two starts, the clocks on in the first"
    );
    assert_eq!(clocks(&n), [false; 3]);
}

/// The memory card's power-up and the first command, as the phone's code writes them \[C:fw\].
#[test]
fn the_card_controller_s_first_command_ends_with_its_interrupt() {
    const MMC: u32 = 0xFFFB_7800;
    const MOD_CONF_CTRL_0: u32 = 0xFFFE_1080;
    const LEVEL2: u32 = 0xFFFE_0000;
    let ends = |mod_conf: u32| {
        let mut a = Asm::default();
        a.load(0, MMC).load(1, MOD_CONF_CTRL_0).load(2, LEVEL2).load(3, RESULT);
        // the divider and the power, the 48 MHz, every flag's interrupt, GO_IDLE_STATE behind its 80 clocks
        a.put16(0, 0x0C, 0x0880).load(12, mod_conf).str(12, 1, 0);
        a.put16(0, 0x14, 0x7DFD).put16(0, 0x00, 0x00C0);
        let poll = a.here();
        a.ldrh(4, 0, 0x10).op(0xE314_0001).branch(0, poll); // TST r4, #1; BEQ
        a.ldr(5, 2, 0).str(5, 3, 0);
        let end = a.here();
        a.branch(14, end);
        let mut n = node(&a.done(), Vec::new());
        run(&mut n, ms(1));
        word(&n, RESULT)
    };
    assert_eq!(ends(1 << 23), 1 << 23, "level 2's source 23");
    assert_eq!(ends(0), 0, "without its clock the command never ends");
}

/// A program that starts a card as the 9500's driver does, then reads its block 5 to [`READ_TO`] and writes its block 7
/// from [`WRITE_FROM`], each through the system DMA \[C:fw: the commands, and the channels' lines, frames and FIFO
/// levels\]. `supply`: what it drives on the supply's line. It leaves the flags of its first question at [`RESULT`] + 4,
/// and 1 at [`RESULT`] at its end.
fn uses_a_card(supply: bool) -> Start {
    const MMC: u32 = 0xFFFB_7800;
    const DMA: u32 = 0xFFFE_D800;
    const MOD_CONF_CTRL_0: u32 = 0xFFFE_1080;
    // clears the flags, sends the command, waits for its end or its time-out
    let command = |a: &mut Asm, cmd: u32, argument: u32| {
        a.put16(0, 0x04, argument & 0xFFFF).put16(0, 0x08, argument >> 16);
        a.put16(0, 0x10, 0x7DFD).put16(0, 0x00, cmd);
        let poll = a.here();
        a.ldrh(4, 0, 0x10).op(0xE314_0081).branch(0, poll); // TST r4, #0x81; BEQ
    };
    // channel 0 between the FIFO and `memory`, a frame a request
    let channel = |a: &mut Asm, to_memory: bool, memory: u32| {
        let fifo = MMC + 0x20;
        let (csdp, ccr, src, dst, elements, frames) = if to_memory {
            (0x000D, 0x4036, fifo, memory, 32, 8)
        } else {
            (0x0601, 0x1035, memory, fifo, 1, 256)
        };
        for (off, v) in [
            (0x00, csdp),
            (0x04, 0x0020),
            (0x08, src & 0xFFFF),
            (0x0A, src >> 16),
            (0x0C, dst & 0xFFFF),
            (0x0E, dst >> 16),
            (0x10, elements),
            (0x12, frames),
            (0x02, ccr),
            (0x02, ccr | 0x80),
        ] {
            a.put16(3, off, v);
        }
    };
    // the block's end at the controller and at the channel
    let moved = |a: &mut Asm| {
        for (base, off, flag) in [(0, 0x10, 0x08), (3, 0x06, 0x20)] {
            let poll = a.here();
            a.ldrh(4, base, off).op(0xE314_0000 | flag).branch(0, poll);
        }
    };
    let mut a = Asm::default();
    a.load(0, MMC).load(1, MOD_CONF_CTRL_0).load(2, gpio::BASE).load(3, DMA);
    a.put16(0, 0x0C, 0x0804);
    a.put16(2, gpio::DATA_OUTPUT, u32::from(supply) << 15);
    a.put16(2, gpio::DIRECTION, 0x7FFF);
    a.load(12, 1 << 23).str(12, 1, 0);
    a.put16(0, 0x18, 0x00FD);
    command(&mut a, 0x0080, 0);
    command(&mut a, 1 << 12 | 3 << 8 | 1, 0x00FF_8000);
    a.load(5, RESULT).str(4, 5, 4);
    command(&mut a, 1 << 12 | 2 << 8 | 2, 0);
    command(&mut a, 2 << 12 | 1 << 8 | 3, 1 << 16);
    command(&mut a, 2 << 12 | 1 << 8 | 7, 1 << 16);
    a.put16(0, 0x24, 511);
    command(&mut a, 2 << 12 | 1 << 8 | 16, 512);
    channel(&mut a, true, READ_TO);
    a.put16(0, 0x2C, 0x9F00);
    command(&mut a, 1 << 15 | 3 << 12 | 1 << 8 | 17, 5 * 512);
    moved(&mut a);
    channel(&mut a, false, WRITE_FROM);
    a.put16(0, 0x2C, 0x1F80);
    command(&mut a, 3 << 12 | 1 << 8 | 24, 7 * 512);
    moved(&mut a);
    a.load(5, RESULT).mov(4, 1).str(4, 5, 0);
    let end = a.here();
    a.branch(14, end);
    Start {
        pieces: vec![(CODE, bytes(&a.done())), (WRITE_FROM, sector(9).into())],
        entry: CODE,
        regs: Vec::new(),
        at_reset: false,
    }
}

/// Where [`uses_a_card`] reads its block to, and writes one from.
const READ_TO: u32 = SDRAM_BASE + 0x2000;
const WRITE_FROM: u32 = SDRAM_BASE + 0x3000;

fn sector(seed: u8) -> [u8; 512] {
    core::array::from_fn(|k| (k as u8).wrapping_mul(7) ^ (k >> 8) as u8 ^ seed)
}

/// A card with [`sector`] 1 in its block 5, as the session lays it.
fn card() -> LaidMedia {
    let mut card = ngfxe_card::Image::blank(ngfxe_card::SECTORS_MIN).unwrap();
    assert!(card.write(5, &sector(1)));
    LaidMedia::one(MMC_SLOT, card.to_file().into())
}

/// The card in the slot answers once its supply is on, and its blocks go through the DMA both ways; the run does not
/// depend on how it is cut. It is the node's medium, and a node saved between two blocks goes on.
#[test]
fn a_program_reads_and_writes_a_memory_card() {
    let mut n = support::card_node_of(uses_a_card(true), card()).unwrap();
    run(&mut n, ms(20));
    assert_eq!(word(&n, RESULT), 1, "{:X}", n.fab().d.mmc.stat);
    assert_eq!(n.fab().peek(READ_TO, 512), Some(&sector(1)[..]));
    let now = n.memory_card().unwrap();
    assert_eq!((now.sector(5), now.sector(7)), (Some(&sector(1)), Some(&sector(9))));
    assert_eq!((n.memory_card_changes(), n.media()), (Some(1), 1));
    let mut cut = support::card_node_of(uses_a_card(true), card()).unwrap();
    for t in 1..=200 {
        run(&mut cut, Time(ms(20).0 * t / 200));
    }
    assert!(saved(&mut cut) == saved(&mut n), "cut in 200");

    // no answer without the supply, nor from an empty slot
    let dark = support::card_node_of(uses_a_card(false), card()).unwrap();
    let empty = support::card_node_of(uses_a_card(true), LaidMedia::default()).unwrap();
    for mut n in [dark, empty] {
        run(&mut n, ms(20));
        assert_eq!((word(&n, RESULT), word(&n, RESULT + 4) & 0x81), (0, 0x80));
    }
    // a card is no card, or has no slot
    let refused = |r: Result<Omap1Node, _>| r.err().map(|e: ngfxe_emu_core::build::NodeRefusal| e.0).unwrap();
    let bad = LaidMedia::one(MMC_SLOT, vec![0; 100].into());
    assert!(refused(support::card_node_of(uses_a_card(true), bad)).starts_with("the memory card: "));
    assert_eq!(
        refused(support::doc_node_of(uses_a_card(true), card())),
        "a memory card for a board with no slot"
    );
}

/// The peripherals' reset puts the pins' block to its reset values, but for the two registers only the power-on resets
/// \[C:doc: SPRU679A §2.2, SPRU678A §3.9\].
#[test]
fn the_peripherals_reset_reaches_the_pins_block() {
    const MPUIO: u32 = 0xFFFB_5000;
    // OUTPUT_REG, IO_CNTL, GPIO_INT_EDGE_REG, GPIO_MASKIT, GPIO_DEBOUNCING_REG
    const REGISTERS: [u32; 5] = [0x04, 0x08, 0x1C, 0x2C, 0x30];
    let after = |reset: bool| {
        let mut a = Asm::default();
        a.load(0, CLKM).load(1, MPUIO).load(2, RESULT);
        a.put16(0, 0x14, 1);
        for (off, v) in REGISTERS.into_iter().zip(0x11..) {
            a.put16(1, off, v);
        }
        if reset {
            a.put16(0, 0x14, 0).put16(0, 0x14, 1);
        }
        for (off, to) in REGISTERS.into_iter().zip((0..).step_by(4)) {
            a.ldrh(3, 1, off).str(3, 2, to);
        }
        let end = a.here();
        a.branch(14, end);
        let mut n = node(&a.done(), Vec::new());
        run(&mut n, ms(1));
        [0, 4, 8, 12, 16].map(|at| word(&n, RESULT + at))
    };
    assert_eq!(after(false), [0x11, 0x12, 0x13, 0x14, 0x15]);
    assert_eq!(after(true), [0x11, 0x12, 0, 0, 0]);
}

/// The power extension's start of the DSP, as its code writes it, and its wait \[C:fw\].
#[test]
fn a_dsp_let_go_in_its_idle_boot_mode_reads_as_idle() {
    let wait = |mode: u32| {
        let mut a = Asm::default();
        a.load(0, CLKM).load(1, MPUI);
        a.put16(0, 0x10, 0x0004);
        a.load(2, mode).str(2, 1, 0x18);
        a.put16(0, 0x10, 0x0006);
        let poll = a.here();
        a.ldrh(3, 0, 0x18).op(0xE313_0040).branch(0, poll); // TST r3, #0x40; BEQ
        a.load(2, RESULT).strh(3, 2, 0);
        let end = a.here();
        a.branch(14, end);
        let mut n = node(&a.done(), Vec::new());
        run(&mut n, ms(1));
        word(&n, RESULT) & 0x40
    };
    assert_eq!(wait(2), 0x40);
    assert_eq!(wait(4), 0, "a program's start: nothing of it runs");
}

/// The GPIO pin the DiskOnChip's interrupt output is on, where a board wires it.
const DOC_PIN: u32 = 1 << 9;

/// A program that names the DiskOnChip on chip select 0, has it erase a block and waits while [`DOC_PIN`] is high, then
/// writes `after` as its interrupt control. It leaves the chip's id, and the pins before the erase, behind the wait and
/// at its own end.
fn erase_and_wait(after: u32) -> Start {
    fn put(a: &mut Asm, puts: &[(u32, u32)]) {
        for &(r, v) in puts {
            a.mov(3, v).strb(3, 0, r);
        }
    }
    let mut a = Asm::default();
    a.load(0, docg3::REG_BASE).load(1, gpio::BASE).load(2, RESULT);
    // the normal mode, the identification, the flash on and reset
    put(&mut a, &[(reg::MODE, 0x05), (reg::MODE_CONFIRM, 0xFA), (reg::NOP, 0)]);
    a.ldrh(3, 0, reg::CHIP_ID).str(3, 2, 0);
    put(
        &mut a,
        &[(reg::CONTROL, 0x10), (reg::SEQUENCE, 0), (reg::COMMAND, 0xFF)],
    );
    let busy = a.here();
    a.op(0xE5D0_3000 | reg::CONTROL); // LDRB r3, [r0, #CONTROL]
    a.op(0xE313_0001).branch(0, busy); // TST r3, #1
    a.ldrh(3, 1, gpio::DATA_INPUT).str(3, 2, 4);
    // block 8 erased, its end told by the output's level
    a.put16(0, reg::INT_CTRL, 0x8101);
    let block = [(reg::ADDRESS, 0), (reg::ADDRESS, 8 >> 2), (reg::ADDRESS, 0)];
    put(&mut a, &[(reg::SEQUENCE, 0x27), (reg::COMMAND, 0x60)]);
    put(&mut a, &block);
    put(&mut a, &[(reg::COMMAND, 0xD0)]);
    let high = a.here();
    a.ldrh(3, 1, gpio::DATA_INPUT);
    a.op(0xE313_0C02).branch(1, high); // TST r3, #DOC_PIN
    a.str(3, 2, 8);
    a.put16(0, reg::INT_CTRL, after)
        .ldrh(3, 1, gpio::DATA_INPUT)
        .str(3, 2, 12);
    let end = a.here();
    a.branch(14, end);
    Start {
        pieces: vec![(CODE, bytes(&a.done()))],
        entry: CODE,
        ..Start::default()
    }
}

/// A node with a DiskOnChip whose program identifies it, erases a block and waits for each step's end.
fn finds_the_disk_on_chip() -> Omap1Node {
    support::doc_node_of(erase_and_wait(0x8100), LaidMedia::default()).unwrap()
}

/// The board's DiskOnChip answers on chip select 0. Its interrupt output is a GPIO pin, high until it asks, low until
/// its source is held off.
#[test]
fn a_program_finds_the_disk_on_chip_and_waits_at_its_interrupt() {
    let mut n = finds_the_disk_on_chip();
    run(&mut n, ms(1));
    assert_eq!(word(&n, RESULT), u32::from(docg3::ID));
    assert_eq!(
        (word(&n, RESULT + 4) & DOC_PIN, word(&n, RESULT + 12)),
        (DOC_PIN, 0),
        "the erase lasts"
    );
    run(&mut n, ms(4));
    assert_eq!(
        (word(&n, RESULT + 8) & DOC_PIN, word(&n, RESULT + 12) & DOC_PIN),
        (0, DOC_PIN)
    );
}

/// A board may join the DiskOnChip's interrupt output to nothing: the chip works and asks, by a level or by a pulse, and
/// no pin moves. The pulse is taken all the same.
#[test]
fn a_disk_on_chip_whose_interrupt_is_not_wired_moves_no_pin() {
    for (control, level) in [(0x8101, true), (0xC101, false)] {
        let mut n = support::open_doc_node_of(erase_and_wait(control));
        run(&mut n, ms(4));
        assert_eq!(word(&n, RESULT), u32::from(docg3::ID));
        let d = &mut n.fab_mut().d;
        let doc = d.doc.as_mut().unwrap();
        assert_eq!((doc.n_erases, doc.asks(), doc.take_pulse()), (1, level, false));
        assert_eq!((d.gpio.input, d.gpio.status), (0, 0));
    }
}

/// A program that waits as a chip's start does: for the 32 kHz timer's count, for a UART's transmitter between its
/// characters, and for the timer's interrupt at the handler.
fn waits_by_reading() -> Omap1Node {
    const TIMER32K: u32 = 0xFFFB_9000;
    let mut a = Asm::default();
    debug_port(&mut a);
    a.load(0, TIMER32K).load(1, UART3).load(2, RESULT).load(8, LEVEL1);
    // 40 sleep clocks, again and again, with its interrupt
    a.mov(3, 40).str(3, 0, 0).mov(3, 0x0F).str(3, 0, 8);
    let again = a.here();
    a.mov(4, 0);
    let count = a.here();
    // LDR r3, [r0, #4]; ADD r4, r4, #1; CMP r3, #20
    a.op(0xE590_3004).add(4, 1).op(0xE353_0014).branch(1, count);
    a.str(4, 2, 0);
    a.mov(3, u32::from(b'.')).strb(3, 1, 0);
    let sends = a.here();
    // LDRB r3, [r1, #0x14]; ADD r5, r5, #1; TST r3, #0x40
    a.op(0xE5D1_3014).add(5, 1).op(0xE313_0040).branch(0, sends);
    a.str(5, 2, 4);
    a.ldr(3, 8, 0).str(3, 2, 8);
    a.branch(14, again);
    node(&a.done(), vec![])
}

/// A program of the privileged mode with the MMU on that waits as EPOC's drivers do, by timer 2's count: the clock
/// manager's registers written as they stand, the timer stopped, loaded, started and read until it is 0. Then both
/// interrupt handlers let a request out and take the next, a frame goes by the MicroWire, its status read meanwhile,
/// and the timers' clock changes, again and again.
fn waits_as_a_driver() -> Omap1Node {
    const TIMER2: u32 = 0xFFFE_C600;
    const LEVEL2: u32 = 0xFFFE_0000;
    // MVN r3, #0; ADD r6, r6, r3
    const ONES: u32 = 0xE3E0_3000;
    const SUM: u32 = 0xE086_6003;
    let mut p = Asm::default();
    p.load(0, CLKM)
        .load(1, TIMER2)
        .load(2, RESULT)
        .load(8, LEVEL1)
        .load(9, LEVEL2)
        .load(10, uwire::BASE);
    // the timers' clock, the peripherals' and the reference on; the MicroWire's
    p.put16(0, clocks::IDLECT2, 0x0086)
        .put16(10, uwire::SR3, u32::from(uwire::CLK_EN))
        .mov(6, 0)
        .mov(7, 0);
    let again = p.here();
    for off in [clocks::CKCTL, clocks::IDLECT1, clocks::IDLECT2] {
        p.ldrh(3, 0, off).strh(3, 0, off).op(SUM);
    }
    p.ldr(3, 1, 0)
        .op(0xE3C3_3001) // BIC r3, r3, #1
        .str(3, 1, 0)
        .mov(3, 30)
        .str(3, 1, 4)
        .ldr(3, 1, 0)
        .op(0xE383_3021) // ORR r3, r3, #0x21
        .str(3, 1, 0);
    let count = p.here();
    p.ldr(3, 1, 8)
        .add(6, 1)
        .op(0xE353_0000) // CMP r3, #0
        .branch(1, count);
    // level 1: the timer's request seen, let out, taken and ended
    p.ldr(3, 8, intc::ITR).op(SUM);
    p.mov(3, 0).str(3, 8, intc::MIR);
    p.ldr(3, 8, intc::SIR_IRQ).op(SUM);
    p.mov(3, 1).str(3, 8, intc::CONTROL);
    p.op(ONES).str(3, 8, intc::MIR);
    p.ldr(3, 8, intc::MIR).str(3, 8, intc::MIR);
    // level 2: one of the software's, on to level 1's source 0
    p.load(3, !0x20).str(3, 9, intc::MIR);
    p.mov(3, 0x20).str(3, 9, intc::ISR);
    p.ldr(3, 9, intc::SIR_IRQ).op(SUM);
    p.ldr(3, 8, intc::ITR).op(SUM);
    p.mov(3, 1).str(3, 9, intc::CONTROL);
    p.op(ONES).str(3, 9, intc::MIR);
    p.mov(3, 0).str(3, 8, intc::ITR);
    // eight bits out
    p.put16(10, uwire::TDR, 0x5500)
        .put16(10, uwire::CSR, u32::from(uwire::START) | 8 << 5)
        .mov(4, 8);
    let goes = p.here();
    p.ldrh(3, 10, uwire::CSR)
        .op(SUM)
        .op(0xE254_4001) // SUBS r4, r4, #1
        .branch(1, goes)
        .ldrh(3, 10, uwire::TDR)
        .op(SUM);
    // the timers from DPLL1, or from the reference
    p.ldrh(3, 0, clocks::CKCTL)
        .op(0xE223_3A01) // EOR r3, r3, #0x1000
        .strh(3, 0, clocks::CKCTL);
    p.add(7, 1).str(7, 2, 0).str(6, 2, 4).branch(14, again);
    privileged(&p.done())
}

#[test]
fn an_access_that_moves_nothing_leaves_the_state_as_every_phase_would() {
    for (what, make) in [
        ("the timer and the UART", waits_by_reading as fn() -> Omap1Node),
        ("the DiskOnChip", finds_the_disk_on_chip as fn() -> Omap1Node),
        ("a driver's wait", waits_as_a_driver as fn() -> Omap1Node),
        ("a timer's interrupts", busy as fn() -> Omap1Node),
    ] {
        let (mut quiet, mut every) = (make(), make());
        every.fab_mut().quiet = false;
        let names: Vec<String> = quiet.sections().iter().map(|s| s.name.to_string()).collect();
        // the ends of the runs fall anywhere, inside the waits too
        let mut t = 0;
        for step in (0u64..).map(|k| 1 + (k * 7_919_011) % 1_000_003).take(60) {
            t += step;
            run(&mut quiet, Time(t));
            run(&mut every, Time(t));
            for ((name, a), b) in names.iter().zip(saved(&mut quiet)).zip(saved(&mut every)) {
                assert!(a == b, "{what}: {name} differs at {t}");
            }
        }
        assert_ne!(
            word(&quiet, RESULT),
            0,
            "{what}: the program got through its first wait"
        );
    }
}

/// Where the pages of [`busy`]'s code lie to the MPU, and in the SDRAM; its data.
const TEXT: u32 = 0x5000_0000;
const TEXT_AT: u32 = SDRAM_BASE + 0x10_0000;
const DATA: u32 = SDRAM_BASE + 0x20_0000;

/// A program in pages that User reads and does not write: loads and stores around a buffer, a Thumb call, the timer
/// read, and a call of the privileged mode that changes a domain, sends 16 sets of the data cache outside, now and then
/// writes the loop's code and empties the TLB; under timer 1's interrupts, ten times a millisecond.
fn busy() -> Omap1Node {
    support::node_of(busy_start())
}

/// The start of [`busy`]'s node.
fn busy_start() -> Start {
    const PRIV: u32 = 0x800;
    const THUMB: u32 = 0xC00;
    // the handler, at the IRQ vector: ends the interrupt at level 1, adds one to the count
    let mut irq = Asm::default();
    irq.load(8, LEVEL1)
        .ldr(9, 8, 0x10)
        .mov(9, 1)
        .str(9, 8, 0x18)
        .load(8, RESULT)
        .ldr(9, 8, 0)
        .add(9, 1)
        .str(9, 8, 0)
        .op(0xE25E_F004); // SUBS pc, lr, #4
    let mut vectors = vec![0; 6];
    // SWI: LDR pc, [pc, #4]
    (vectors[2], vectors[5]) = (0xE59F_F004, TEXT + PRIV);
    vectors.extend(irq.done());

    let mut a = Asm::default();
    a.load(0, TABLE)
        .op(0xEE02_0F10) // MCR p15, 0, r0, c2, c0
        .load(0, 0x5555_5551)
        .op(0xEE03_0F10) // MCR p15, 0, r0, c3, c0
        .op(0xEE11_0F10) // MRC p15, 0, r0, c1, c0
        .op(0xE380_0005) // ORR r0, r0, #5
        .op(0xE380_0A01) // ORR r0, r0, #0x1000
        .op(0xEE01_0F10) // MCR p15, 0, r0, c1, c0
        .op(0xE1A0_0000)
        .op(0xE1A0_0000);
    // a loop while the domain of the code to come is closed; then it is a client's
    a.mov(1, 200);
    let first = a.here();
    a.op(0xE251_1001) // SUBS r1, r1, #1
        .branch(1, first)
        .load(0, 0x5555_5555)
        .op(0xEE03_0F10); // MCR p15, 0, r0, c3, c0
    // the timers' clock on; timer 1: 12 MHz over 2, 600 of them, again and again
    a.load(0, CLKM).put16(0, 8, 0x0080);
    a.load(1, TIMER1).load(2, 599).str(2, 1, 4).mov(2, 0x23).str(2, 1, 0);
    a.load(3, LEVEL1).mov(2, 0).str(2, 3, 0x1C + 26 * 4);
    a.load(2, !(1 << 26)).str(2, 3, 4);
    // User, IRQ on: MOV r2, #0x10; MSR cpsr_c, r2; LDR pc, =TEXT
    a.op(0xE3A0_2010).op(0xE121_F002).load(15, TEXT);

    let mut u = Asm::default();
    u.load(13, DATA + 0x8000)
        .load(11, DATA)
        .load(10, DATA)
        .load(12, (TEXT + THUMB) | 1);
    u.mov(6, 1).mov(7, 0);
    let outer = u.here();
    u.mov(5, 100);
    let inner = u.here();
    u.op(0xE49A_0004) // LDR r0, [r10], #4
        .op(0xE026_61E0) // EOR r6, r6, r0, ROR #3
        .op(0xE086_6005) // ADD r6, r6, r5: the word the privileged mode changes
        .str(6, 10, 0x400)
        .op(0xE5DA_1103) // LDRB r1, [r10, #0x103]
        .strb(6, 10, 0x801)
        .op(0xE1A0_E00F) // MOV lr, pc
        .op(0xE12F_FF1C) // BX r12
        .op(0xE255_5001) // SUBS r5, r5, #1
        .branch(1, inner)
        .add(7, 1)
        .op(0xEF00_0000) // SWI 0
        .load(4, 0x3FFC)
        .op(0xE00A_3004) // AND r3, r10, r4
        .op(0xE08B_A003) // ADD r10, r11, r3
        .load(2, TIMER1)
        .ldr(3, 2, 8)
        .op(0xE086_6003) // ADD r6, r6, r3
        .load(2, RESULT)
        .str(7, 2, 8)
        .str(6, 2, 12)
        .branch(14, outer);
    let changed = TEXT_AT + (inner as u32 + 2) * 4;

    let mut p = Asm::default();
    p.op(0xEE13_0F10) // MRC p15, 0, r0, c3, c0
        .op(0xE220_0020) // EOR r0, r0, #0x20: domain 2 a client's, a manager's
        .op(0xEE03_0F10) // MCR p15, 0, r0, c3, c0
        .op(0xEE07_AF3A) // MCR p15, 0, r10, c7, c10, 1
        .mov(1, 0);
    let clean = p.here();
    p.op(0xEE07_1F5E) // MCR p15, 0, r1, c7, c14, 2
        .add(1, 0x10)
        .op(0xE311_0C01) // TST r1, #0x100
        .branch(0, clean)
        .load(1, changed)
        .op(0xE317_000F) // TST r7, #15
        .op(0x0591_2000) // LDREQ r2, [r1]
        .op(0x0222_2503) // EOREQ r2, r2, #0xC00000: ADD, SUB
        .op(0x0581_2000) // STREQ r2, [r1]
        .op(0x0E07_0F15) // MCREQ p15, 0, r0, c7, c5, 0
        .op(0x0E08_0F17) // MCREQ p15, 0, r0, c8, c7, 0
        .op(0xE1B0_F00E); // MOVS pc, lr
    // PUSH {r0, r1}; ADDS r0, r0, r1; LSLS r0, r0, #2; POP {r0, r1}; BX lr; NOP
    let thumb = [0x1840_B403, 0xBC03_0080, 0x46C0_4770];

    let mut table = vec![0u32; 4096];
    let section = |pa: u32| pa & 0xFFF0_0000 | 0xC12;
    table[0] = section(SDRAM_BASE);
    table[0x100] = section(SDRAM_BASE);
    table[0x101] = section(TEXT_AT);
    // the data in domain 2, cached and buffered; the code in domain 1, the privileged modes' to write
    table[0x102] = section(DATA) | 2 << 5 | 0xC;
    table[0x500] = TEXT_AT | 0x812 | 1 << 5 | 0xC;
    table[0xFFF] = section(0xFFF0_0000);
    let data: Vec<u32> = (0..0x1000u32).map(|k| k.wrapping_mul(0x9E37_79B9)).collect();
    started(
        &a.done(),
        vec![
            (SDRAM_BASE, bytes(&vectors)),
            (TABLE, bytes(&table)),
            (TEXT_AT, bytes(&u.done())),
            (TEXT_AT + PRIV, bytes(&p.done())),
            (TEXT_AT + THUMB, bytes(&thumb)),
            (DATA, bytes(&data)),
        ],
    )
}

/// The same machine, its MPU's code interpreted, translated, and translated with each run compared.
#[test]
fn a_translated_program_leaves_the_state_of_the_interpreted_one() {
    let setup = MpuXlatSetup {
        hot: 2,
        here: true,
        ..MpuXlatSetup::default()
    };
    let mut plain = busy();
    let full = MpuXlatSetup { quick: false, ..setup };
    let ways = [
        (MpuXlatMode::On, setup),
        (MpuXlatMode::On, full),
        (MpuXlatMode::Check, setup),
    ];
    let mut others = ways.map(|(mode, setup)| {
        let mut n = busy();
        n.set_mpu_xlat(mode, setup).unwrap();
        ((mode, setup.quick), n)
    });
    let names: Vec<String> = plain.sections().iter().map(|s| s.name.to_string()).collect();
    let mut t = 0;
    for step in (0u64..).map(|k| 1 + (k * 7_919_011) % 2_000_003).take(60) {
        t += step;
        run(&mut plain, Time(t));
        let want = saved(&mut plain);
        for (mode, n) in &mut others {
            run(n, Time(t));
            for ((name, a), b) in names.iter().zip(&want).zip(saved(n)) {
                assert!(
                    *a == b,
                    "{mode:?}: {name} differs at {t}\n{}",
                    n.mpu_xlat_report().unwrap()
                );
            }
        }
    }
    let (rounds, irqs) = (word(&plain, RESULT + 8), word(&plain, RESULT));
    assert!(rounds > 32 && irqs > 32, "{rounds} rounds, {irqs} interrupts");
    // each emptying of the TLB empties both values' of the domains' register: the second has what the first asked for,
    // and each has what the other asks for later where the short ways are taken
    let brought = [0, 1].map(|i| {
        let report = others[i].1.mpu_xlat_report().unwrap();
        let (before, _) = report.split_once(" entry(s) brought").unwrap();
        before.rsplit(' ').next().unwrap().parse::<u64>().unwrap()
    });
    assert!(brought[1] > 4 && brought[0] > brought[1], "{brought:?}");
    let report = others[2].1.mpu_xlat_report().unwrap();
    let (ran, differ) = others[2].1.mpu_xlat_checks().unwrap();
    assert!(ran > 500 && differ == 0, "{ran} runs, {differ} differ\n{report}");
}

/// `EMIFS_CS0_CONFIG`: how long an access to the DiskOnChip takes, after a reset 100 cycles of 12 MHz and more.
const CS0_CONFIG: u32 = 0xFFFE_CC10;

/// A read of the DiskOnChip takes the time its chip select's register sets: 8 wait states more of a clock halved are 16
/// cycles more of the traffic controller's.
#[test]
fn a_read_of_the_disk_on_chip_takes_what_its_chip_select_is_set_to() {
    const CYCLES: u32 = 400_000;
    let cycles = |config: u32| {
        let mut p = Asm::default();
        p.load(0, docg3::REG_BASE)
            .load(2, RESULT)
            .load(4, CS0_CONFIG)
            .load(3, config)
            .str(3, 4, 0)
            .mov(7, 0);
        let again = p.here();
        p.ldrh(3, 0, reg::CHIP_ID).add(7, 1).str(7, 2, 0).branch(14, again);
        let start = Start {
            pieces: vec![(CODE, bytes(&p.done()))],
            entry: CODE,
            ..Start::default()
        };
        let mut n = support::doc_node_of(start, LaidMedia::default()).unwrap();
        run(&mut n, Time(u64::from(CYCLES) * REFERENCE_TICKS));
        f64::from(CYCLES) / f64::from(word(&n, RESULT))
    };
    let more = cycles(0x10A1) - cycles(0x1021);
    assert!((more - 16.0).abs() < 0.1, "{more} cycles more");
}

/// A node with a DiskOnChip that runs `program` at [`TEXT`] in the privileged mode, the MMU on.
fn privileged(program: &[u32]) -> Omap1Node {
    let mut a = Asm::default();
    a.load(0, TABLE)
        .op(0xEE02_0F10) // MCR p15, 0, r0, c2, c0
        .load(0, 0x5555_5555)
        .op(0xEE03_0F10) // MCR p15, 0, r0, c3, c0
        .op(0xEE11_0F10) // MRC p15, 0, r0, c1, c0
        .op(0xE380_0005) // ORR r0, r0, #5
        .op(0xE380_0A01) // ORR r0, r0, #0x1000
        .op(0xEE01_0F10) // MCR p15, 0, r0, c1, c0
        .op(0xE1A0_0000)
        .op(0xE1A0_0000)
        .load(15, TEXT);

    let mut table = vec![0u32; 4096];
    let section = |pa: u32| pa & 0xFFF0_0000 | 0xC12;
    table[0x100] = section(SDRAM_BASE);
    table[0x101] = section(TEXT_AT);
    table[0x200] = section(0);
    table[0x500] = TEXT_AT | 0x812 | 1 << 5 | 0xC;
    table[0xFFF] = section(0xFFF0_0000);
    let start = Start {
        pieces: vec![
            (CODE, bytes(&a.done())),
            (TABLE, bytes(&table)),
            (TEXT_AT, bytes(program)),
        ],
        entry: CODE,
        ..Start::default()
    };
    support::doc_node_of(start, LaidMedia::default()).unwrap()
}

/// A program of the privileged mode with the MMU on that resets the DiskOnChip's flash and waits for it, reads and writes
/// its registers and its data port, and reads the 32 kHz timer's count, again and again.
fn reaches_devices() -> Omap1Node {
    const DOC: u32 = 0x2000_0000;
    const TIMER32K: u32 = 0xFFFB_9000;
    let mut p = Asm::default();
    let put = |p: &mut Asm, puts: &[(u32, u32)]| {
        for &(r, v) in puts {
            p.mov(3, v).strb(3, 0, r);
        }
    };
    p.load(0, DOC + docg3::REG_BASE)
        .load(1, TIMER32K)
        .load(2, RESULT)
        .load(9, DOC + docg3::DATA);
    p.load(4, CS0_CONFIG).mov(3, 0).str(3, 4, 0);
    p.mov(3, 40).str(3, 1, 0).mov(3, 3).str(3, 1, 8).mov(7, 0).mov(6, 0);
    put(&mut p, &[(reg::MODE, 0x05), (reg::MODE_CONFIRM, 0xFA), (reg::NOP, 0)]);
    let outer = p.here();
    put(
        &mut p,
        &[(reg::CONTROL, 0x10), (reg::SEQUENCE, 0), (reg::COMMAND, 0xFF)],
    );
    let busy = p.here();
    p.op(0xE5D0_3000 | reg::CONTROL) // LDRB r3, [r0, #CONTROL]
        .add(6, 1)
        .op(0xE313_0001) // TST r3, #1
        .branch(0, busy)
        .mov(5, 60);
    let inner = p.here();
    p.strb(5, 0, reg::TEST)
        .op(0xE5D0_3000 | reg::TEST) // LDRB r3, [r0, #TEST]
        .op(0xE086_6003) // ADD r6, r6, r3
        .strb(5, 0, reg::ADDRESS)
        .ldrh(3, 0, reg::CHIP_ID)
        .op(0xE026_61E3) // EOR r6, r6, r3, ROR #3
        .ldrh(4, 9, 0)
        .op(0xE086_6004) // ADD r6, r6, r4
        .op(0xE591_3004) // LDR r3, [r1, #4]
        .op(0xE086_6003) // ADD r6, r6, r3
        .op(0xE782_3105) // STR r3, [r2, r5, LSL #2]
        .op(0xE255_5001) // SUBS r5, r5, #1
        .branch(1, inner)
        .add(7, 1)
        .str(7, 2, 0)
        .str(6, 2, 0x100)
        .branch(14, outer);
    privileged(&p.done())
}

/// The devices' registers that the blocks reach themselves leave the state of the interpreted machine, those that move
/// something among them; a run that is undone to be checked reaches none.
#[test]
fn the_registers_a_block_reaches_leave_the_state_of_the_interpreted_machine() {
    for make in [reaches_devices as fn() -> Omap1Node, waits_as_a_driver] {
        reached_from_blocks(make);
    }
}

fn reached_from_blocks(make: fn() -> Omap1Node) {
    let setup = MpuXlatSetup {
        hot: 2,
        here: true,
        ..MpuXlatSetup::default()
    };
    let mut plain = make();
    let mut others = [MpuXlatMode::On, MpuXlatMode::Check].map(|mode| {
        let mut n = make();
        n.set_mpu_xlat(mode, setup).unwrap();
        (mode, n)
    });
    let names: Vec<String> = plain.sections().iter().map(|s| s.name.to_string()).collect();
    let mut t = 0;
    for step in (0u64..).map(|k| 1 + (k * 7_919_011) % 1_000_003).take(60) {
        t += step;
        run(&mut plain, Time(t));
        let want = saved(&mut plain);
        for (mode, n) in &mut others {
            run(n, Time(t));
            for ((name, a), b) in names.iter().zip(&want).zip(saved(n)) {
                assert!(
                    *a == b,
                    "{mode:?}: {name} differs at {t}\n{}",
                    n.mpu_xlat_report().unwrap()
                );
            }
        }
    }
    let rounds = word(&plain, RESULT);
    assert!(rounds > 32, "{rounds} rounds");
    let reached = others.each_ref().map(|(_, n)| {
        let report = n.mpu_xlat_report().unwrap();
        let (before, _) = report.split_once(" register(s) of devices").unwrap();
        before.rsplit(' ').next().unwrap().parse::<u64>().unwrap()
    });
    assert!(reached[0] > 1000 && reached[1] == 0, "{reached:?} registers reached");
    assert_eq!(others[1].1.mpu_xlat_checks().unwrap().1, 0);
}

/// The memories lie in the translator's arena from its first start on, not before, and stay there; a machine whose
/// translator comes and goes while it runs is the interpreted one.
#[test]
fn a_translator_that_comes_later_finds_the_machine_as_it_is() {
    let setup = MpuXlatSetup {
        hot: 2,
        here: true,
        ..MpuXlatSetup::default()
    };
    let parts = |n: &Omap1Node| {
        let (f, sdram) = (n.fab(), n.fab().view.region_at(SDRAM_BASE).unwrap());
        let owner = f.view.region(sdram).unwrap().backing.unwrap().store;
        f.stores
            .arena_of(owner)
            .map(|a| (a.owner == owner, a.parts.len(), a.span))
    };
    let (mut plain, mut n) = (busy(), busy());
    let mut ran = 0;
    for t in 1..=15 {
        match t {
            4 | 9 => {
                n.set_mpu_xlat(MpuXlatMode::Check, setup).unwrap();
                assert_eq!(parts(&n), Some((true, 3, 1 << 27)));
            }
            7 => {
                ran = n.mpu_xlat_ran().unwrap();
                n.set_mpu_xlat(MpuXlatMode::Off, setup).unwrap();
            }
            _ => (),
        }
        assert_eq!(parts(&n).is_some(), t >= 4, "{t} ms");
        run(&mut plain, ms(t));
        run(&mut n, ms(t));
        assert!(saved(&mut n) == saved(&mut plain), "differs at {t} ms");
    }
    let (again, checks) = (n.mpu_xlat_ran().unwrap(), n.mpu_xlat_checks().unwrap());
    assert!(
        ran > 1000 && again > 1000 && checks.1 == 0,
        "{ran}, {again} instructions, {checks:?}"
    );
}

/// A node loaded into one that translates goes on as the one it was saved from.
#[test]
fn a_loaded_node_forgets_the_blocks_of_the_one_before() {
    let setup = MpuXlatSetup {
        hot: 2,
        here: true,
        ..MpuXlatSetup::default()
    };
    let (mut from, mut to) = (busy(), busy());
    to.set_mpu_xlat(MpuXlatMode::On, setup).unwrap();
    run(&mut from, ms(7));
    run(&mut to, ms(3));
    for (i, bytes) in saved(&mut from).into_iter().enumerate() {
        let mut r = Loader::new("a node's section", &bytes);
        to.visit_section(i, &mut r);
        assert_eq!((r.remaining(), r.into_error()), (0, None));
    }
    to.loaded();
    run(&mut from, ms(12));
    run(&mut to, ms(12));
    let names: Vec<String> = from.sections().iter().map(|s| s.name.to_string()).collect();
    for ((name, a), b) in names.iter().zip(saved(&mut from)).zip(saved(&mut to)) {
        assert!(a == b, "{name} differs");
    }
}

/// The blocks of one run, taken by another machine or read from a store, run there where none could be made, and leave
/// the interpreter's state; whether they come before the translator is on or while it runs.
#[test]
fn blocks_from_another_run_leave_the_state_of_the_interpreted_one() {
    let hot = |hot| MpuXlatSetup {
        hot,
        here: true,
        ..MpuXlatSetup::default()
    };
    let key = Key::new("a build", "a firmware");
    let first = || {
        let mut n = busy();
        n.set_xlat_recording(true);
        n.set_mpu_xlat(MpuXlatMode::On, hot(2)).unwrap();
        run(&mut n, ms(20));
        n
    };
    let mut from = first();
    assert!(from.xlat_records() > 4, "{} records", from.xlat_records());
    let store = from.xlat_store(&key).unwrap();
    let (early, late) = (from.take_xlat_caches().unwrap(), first().take_xlat_caches().unwrap());
    assert!(early.blocks() > 4 && from.mpu_xlat_mode() == MpuXlatMode::Off);
    assert!(from.xlat_store(&key).is_none(), "nothing is left to keep");

    // no key is ever met often enough: what runs came with them
    let never = hot(u32::MAX);
    let (mut plain, mut read, mut carried, mut taken) = (busy(), busy(), busy(), busy());
    read.put_xlat_store(&store, &key).unwrap();
    read.set_mpu_xlat(MpuXlatMode::On, never).unwrap();
    carried.put_xlat_caches(early).unwrap();
    carried.set_mpu_xlat(MpuXlatMode::On, never).unwrap();
    taken.set_mpu_xlat(MpuXlatMode::On, never).unwrap();
    let mut late = Some(late);
    for t in 1..=12 {
        run(&mut plain, ms(t));
        let want = saved(&mut plain);
        for (name, n) in [("read", &mut read), ("carried", &mut carried), ("taken", &mut taken)] {
            run(n, ms(t));
            assert!(
                saved(n) == want,
                "{name} differs at {t} ms\n{}",
                n.mpu_xlat_report().unwrap()
            );
        }
        if t == 5 {
            assert_eq!(taken.mpu_xlat_ran(), Some(0));
            taken.put_xlat_caches(late.take().unwrap()).unwrap();
        }
    }
    for n in [&read, &carried, &taken] {
        let ran = n.mpu_xlat_ran().unwrap();
        assert!(ran > 1000, "{ran} instructions\n{}", n.mpu_xlat_report().unwrap());
    }
}

/// The profile one run leaves makes a later run's blocks at their first meeting, where none would be made without it,
/// and leaves the interpreter's state; whether it comes before the translator is on or after. A translator turned off
/// leaves its lists to the next, and another firmware's profile or a cut one is none.
#[test]
fn a_kept_profile_s_blocks_leave_the_state_of_the_interpreted_one() {
    let hot = |hot| MpuXlatSetup {
        hot,
        here: true,
        ..MpuXlatSetup::default()
    };
    // no key is ever met often enough: what runs is on a list
    let never = hot(u32::MAX);
    let mut from = busy();
    assert!(from.xlat_profile(FLASH, vec![]).is_none(), "nothing is translated");
    from.set_mpu_xlat(MpuXlatMode::On, hot(2)).unwrap();
    run(&mut from, ms(20));
    let kept = from.xlat_profile(FLASH, b"the modem's".to_vec()).unwrap();
    let (mut plain, mut early, mut late, mut junk) = (busy(), busy(), busy(), busy());
    assert_eq!(early.warm_xlat(FLASH, &kept).as_deref(), Some(&b"the modem's"[..]));
    assert!(junk.warm_xlat(FLASH, &kept[..kept.len() - 1]).is_none(), "cut short");
    assert!(junk.warm_xlat(b"another modem", &kept).is_none());
    for n in [&mut early, &mut late, &mut junk] {
        n.set_mpu_xlat(MpuXlatMode::On, never).unwrap();
    }
    assert!(late.warm_xlat(FLASH, &kept).is_some());
    for t in 1..=12 {
        if t == 8 {
            let ran = early.mpu_xlat_ran().unwrap();
            assert!(ran > 1000, "{ran} instructions\n{}", early.mpu_xlat_report().unwrap());
            early.set_mpu_xlat(MpuXlatMode::Off, never).unwrap();
            early.set_mpu_xlat(MpuXlatMode::On, never).unwrap();
        }
        run(&mut plain, ms(t));
        let want = saved(&mut plain);
        for (name, n) in [("early", &mut early), ("late", &mut late), ("junk", &mut junk)] {
            run(n, ms(t));
            assert!(
                saved(n) == want,
                "{name} differs at {t} ms\n{}",
                n.mpu_xlat_report().unwrap()
            );
        }
    }
    for n in [&early, &late] {
        let ran = n.mpu_xlat_ran().unwrap();
        assert!(ran > 1000, "{ran} instructions\n{}", n.mpu_xlat_report().unwrap());
    }
    assert_eq!(junk.mpu_xlat_ran(), Some(0), "no profile of its firmware");
    // the blocks it was given stay on a session's own
    let again = late.xlat_profile(FLASH, vec![]).unwrap();
    let mut third = busy();
    assert!(again[4..8] != [0; 4] && third.warm_xlat(FLASH, &again).is_some());
}

/// The form a flash image brings a profile in: its own, taken by a node as the session's is, and none for another
/// firmware's, another chip's, a cut one and one with a part no translator fills.
#[test]
fn a_profile_has_a_plain_form() {
    let disk = |first| {
        let mut d = Disk::erased(ngfxe_card::disk::FLOOR * 2).unwrap();
        d.block_mut(0).unwrap()[0] = first;
        d.as_made().to_file()
    };
    let of = |file: &[u8]| {
        let laid = LaidMedia::one(DOC_SLOT, file.to_vec().into_boxed_slice());
        support::doc_node_of(busy_start(), laid).unwrap()
    };
    let (chip, other) = (disk(1), disk(2));
    let mut n = of(&chip);
    n.set_mpu_xlat(
        MpuXlatMode::On,
        MpuXlatSetup {
            hot: 2,
            here: true,
            ..MpuXlatSetup::default()
        },
    )
    .unwrap();
    run(&mut n, ms(20));
    let kept = n.xlat_profile(FLASH, vec![]).unwrap();
    let plain = plain_profile(FLASH, &chip, &kept).unwrap();
    assert_eq!(plain_profile(FLASH, &chip, &plain).as_ref(), Some(&plain));
    assert!(plain[4..8] != [0; 4] && of(&chip).warm_xlat(FLASH, &plain).is_some());
    assert!(of(&other).warm_xlat(FLASH, &plain).is_none(), "another chip's");
    assert_eq!(plain_profile(FLASH, &other, &kept), None);
    assert_eq!(plain_profile(b"another modem", &chip, &kept), None);
    assert_eq!(plain_profile(FLASH, &chip, &kept[..kept.len() - 1]), None);
    assert_eq!(plain_profile(FLASH, b"no chip", &kept), None);
    let filled = n.xlat_profile(FLASH, b"no DSP's".to_vec()).unwrap();
    assert_eq!(plain_profile(FLASH, &chip, &filled), None);
}

/// The start of a modem's flash.
const FLASH: &[u8] = b"a modem's firmware";

/// A kept profile's blocks are made ahead of their first meetings where the setup says so, and the state is the
/// interpreter's.
#[test]
fn a_kept_profile_s_blocks_are_made_ahead() {
    let mut from = busy();
    let hot = MpuXlatSetup {
        hot: 2,
        here: true,
        ..MpuXlatSetup::default()
    };
    from.set_mpu_xlat(MpuXlatMode::On, hot).unwrap();
    run(&mut from, ms(20));
    let kept = from.xlat_profile(FLASH, vec![]).unwrap();
    let ahead = |n: &Omap1Node| {
        let report = n.mpu_xlat_report().unwrap();
        let of = |side: &str| side.rsplit(['(', ' ']).next().and_then(|n| n.parse::<u64>().ok());
        let sides: Vec<u64> = report.split(" of them ahead").filter_map(of).collect();
        assert_eq!(sides.len(), 2, "{report}");
        sides.iter().sum::<u64>()
    };
    let (mut plain, mut n) = (busy(), support::node_with_threads(busy_start()));
    assert!(n.warm_xlat(FLASH, &kept).is_some());
    n.set_mpu_xlat(
        MpuXlatMode::On,
        MpuXlatSetup {
            hot: u32::MAX,
            ahead: 2,
            ..MpuXlatSetup::default()
        },
    )
    .unwrap();
    for t in 1..=200 {
        run(&mut plain, ms(t));
        run(&mut n, ms(t));
        if t % 20 == 0 {
            assert!(saved(&mut n) == saved(&mut plain), "differs at {t} ms");
        }
    }
    assert!(ahead(&n) > 0, "{}", n.mpu_xlat_report().unwrap());
}

/// The lockstep's blocks write a journal: no other machine takes them, and no store has them.
#[test]
fn the_lockstep_s_blocks_stay_with_it() {
    let key = Key::new("a build", "a firmware");
    let mut check = busy();
    assert!(check.set_speed(levers::MPU_XLAT_CHECK, true));
    run(&mut check, ms(3));
    assert!(check.xlat_store(&key).is_none());
    let caches = check.take_xlat_caches().unwrap();
    let mut on = busy();
    assert!(on.set_speed(levers::MPU_XLAT, true));
    assert!(on.put_xlat_caches(caches).is_err());
    let store = on.xlat_store(&key).unwrap();
    assert!(on.put_xlat_store(&store, &Key::new("another", "a firmware")).is_err());
}

/// Each switch by its name, on as built but for the translator's, and no other name.
#[test]
fn the_speed_switches_are_set_by_name() {
    let mut n = busy();
    for name in n.speed_switches() {
        assert!(n.set_speed(name, false) && n.set_speed(name, true), "{name}");
    }
    assert_eq!(n.mpu_xlat_mode(), MpuXlatMode::Off, "off as built");
    assert_eq!(
        n.app_speed_switches(),
        [
            levers::XLAT_JUMPS,
            levers::MPU_XLAT,
            levers::DSP_XLAT,
            levers::TWO_CORES
        ],
        "on in the apps"
    );
    for (name, on, mode) in [
        (levers::XLAT_JUMPS, true, MpuXlatMode::Off),
        (levers::MPU_XLAT, true, MpuXlatMode::On),
        (levers::MPU_XLAT_CHECK, true, MpuXlatMode::Check),
        (levers::MPU_XLAT, false, MpuXlatMode::Off),
    ] {
        assert!(n.set_speed(name, on));
        assert_eq!(n.mpu_xlat_mode(), mode, "{name} {on}");
    }
    assert!(!n.set_speed("mpu-xlat.other", true) && !n.set_speed("", true));
}

/// The board's codec takes a word of two bytes over the I²C, and nobody has the address beside its own. The chip's own
/// reset leaves the codec as it is.
#[test]
fn a_program_sets_the_codec_s_register_over_i2c() {
    const WORD: u32 = (aic23b::reg::RATE as u32) << 9 | 0x023;
    let send = |address: u32, reset: bool| {
        let mut a = Asm::default();
        a.load(0, i2c::BASE).load(2, RESULT);
        // the second start leaves the codec alone
        a.ldr(4, 2, 4).add(4, 1).str(4, 2, 4);
        a.op(0xE354_0002); // CMP r4, #2
        let second = a.here();
        a.op(0);
        a.load(5, CLKM);
        a.put16(
            5,
            clocks::IDLECT2,
            u32::from(clocks::enable::XORPCK | clocks::enable::PERCK),
        );
        let con = i2c::con::EN | i2c::con::BE;
        a.put16(0, i2c::CON, u32::from(con));
        a.put16(0, i2c::SCLL, 9).put16(0, i2c::SCLH, 9); // 400 kHz
        a.put16(0, i2c::SA, address).put16(0, i2c::CNT, 2);
        let go = i2c::con::MST | i2c::con::TRX | i2c::con::STP | i2c::con::STT;
        a.put16(0, i2c::CON, u32::from(con | go)).put16(0, i2c::DATA, WORD);
        let wait = a.here();
        a.ldrh(3, 0, i2c::STAT);
        a.op(0xE213_3000 | u32::from(i2c::flag::NACK | i2c::flag::ARDY)); // ANDS r3, r3, #flags
        a.branch(0, wait).str(3, 2, 0);
        if reset {
            a.load(0, CLKM).put16(0, clocks::RSTCT1, u32::from(clocks::SW_RST));
        }
        let end = a.here();
        a.branch(14, end);
        a.words[second] = 0x0A00_0000 | (end - second - 2) as u32; // BEQ end
        let mut n = support::codec_node_of(Start {
            pieces: vec![(CODE, bytes(&a.done()))],
            entry: CODE,
            at_reset: true,
            ..Start::default()
        });
        run(&mut n, ms(2));
        let rate = n.fab().d.codec.as_ref().unwrap().register(aic23b::reg::RATE);
        assert_eq!(word(&n, RESULT + 4), 1 + u32::from(reset), "the starts");
        (word(&n, RESULT) as u16, rate)
    };
    let own = u32::from(aic23b::ADDRESS);
    let set = (i2c::flag::ARDY, Some(0x023));
    assert_eq!(send(own, false), set);
    let default = Some(aic23b::DEFAULTS[aic23b::reg::RATE]);
    assert_eq!(send(own + 1, false), (i2c::flag::NACK, default));
    assert_eq!(send(own, true), set, "after the chip's reset");
}

/// A program that turns GPIO 14's pull off, then reads a byte from the keyboard's controller for each rise of its line
/// and lays them at [`RESULT`], a half-word each.
fn reads_the_keyboard() -> Start {
    let mut a = Asm::default();
    a.load(0, i2c::BASE).load(2, RESULT).load(5, CLKM);
    a.put16(
        5,
        clocks::IDLECT2,
        u32::from(clocks::enable::XORPCK | clocks::enable::PERCK),
    );
    a.load(7, latches::CONFIG.base);
    a.load(12, 1 << 1).str(12, 7, latches::PULL_DWN_CTRL_1);
    a.load(12, latches::NATIVE).str(12, 7, latches::COMP_MODE_CTRL_0);
    a.load(6, mpuio::BASE).put16(6, mpuio::INT_EDGE, 1 << 2);
    a.put16(0, i2c::CON, u32::from(i2c::con::EN));
    a.put16(0, i2c::SCLL, 9).put16(0, i2c::SCLH, 9).put16(0, i2c::SA, 0x56);
    let rise = a.here();
    a.ldrh(3, 6, mpuio::GPIO_INT).op(0xE213_3004); // ANDS r3, r3, #4
    a.branch(0, rise);
    let go = i2c::con::EN | i2c::con::MST | i2c::con::STP | i2c::con::STT;
    a.put16(0, i2c::CNT, 1).put16(0, i2c::CON, u32::from(go));
    let byte = a.here();
    a.ldrh(3, 0, i2c::STAT);
    a.op(0xE213_3000 | u32::from(i2c::flag::RRDY)); // ANDS r3, r3, #RRDY
    a.branch(0, byte);
    a.ldrh(4, 0, i2c::DATA).strh(4, 2, 0).add(2, 2).branch(14, rise);
    Start {
        pieces: vec![(CODE, bytes(&a.done()))],
        entry: CODE,
        ..Start::default()
    }
}

/// The keyboard's controller starts when the chip lets its reset line go, tells how the lid stands, then each key and
/// the lid as they move; a key on the matrix pulls its row low under its own column. The run does not depend on how it
/// is cut.
#[test]
fn a_program_hears_the_keys_and_the_lid() {
    let key = |id, down| Input::Key { id, down };
    let lid = |position| Input::Switch { id: LID, position };
    let told = |n: &Omap1Node, count: u32| -> Vec<u32> {
        let half = |i| word(n, RESULT + (i & !1) * 2) >> (16 * (i & 1)) & 0xFFFF;
        (0..count).map(half).collect()
    };
    let play = |slice: Time| {
        let mut n = support::keyed_node_of(reads_the_keyboard());
        let to = |n: &mut Omap1Node, end: Time| {
            while n.now() < end {
                let h = Time(n.now().0 + slice.0).min(end);
                run(n, h);
            }
        };
        to(&mut n, ms(5));
        assert_eq!(told(&n, 1), [0], "its program starts");
        to(&mut n, ms(20));
        assert_eq!(told(&n, 3), [0xF3, 0xE0, 0]);
        let Applied::Done { line: Some(line) } = n.input(&key(1, true)) else {
            panic!("the key moves")
        };
        assert!(
            line.starts_with("KEY       step ") && line.ends_with(" keyboard 44 down"),
            "{line}"
        );
        assert_eq!(n.input(&key(1, true)), Applied::Nothing);
        to(&mut n, ms(22));
        n.input(&key(1, false));
        n.input(&lid(0));
        assert_eq!(n.input(&lid(0)), Applied::Nothing);
        to(&mut n, ms(30));
        assert_eq!(told(&n, 6), [0xF3, 0xE0, 0x58, 0x59, 0xE1, 0]);

        // the matrix: every column is low after a reset
        assert_eq!(n.fab().d.mpuio.rows, 0xFF);
        assert!(matches!(n.input(&key(0, true)), Applied::Done { .. }));
        assert_eq!(n.fab().d.mpuio.rows, !(1 << 1));
        to(&mut n, ms(31));
        assert!(n.fab().d.mpuio.key_line, "the keyboard's interrupt");
        for unknown in [key(2, true), key(9, true), Input::Switch { id: 1, position: 1 }] {
            assert_eq!(n.input(&unknown), Applied::Unsupported);
        }
        saved(&mut n)
    };
    assert_eq!(play(ms(40)), play(Time(ms(1).0 / 7)));
}

/// The switch at the battery's door is a pin, high while the door is closed, as it is at the start. A program sees its
/// level and hears it close, once for each time it moves. A board without the switch has no door to move.
#[test]
fn a_program_hears_the_battery_s_door() {
    const PIN: u32 = 1 << 7;
    let mut a = Asm::default();
    a.load(2, RESULT).load(6, mpuio::BASE).mov(5, 0);
    a.put16(6, mpuio::INT_EDGE, PIN);
    let again = a.here();
    a.ldrh(3, 6, mpuio::INPUT_LATCH).str(3, 2, 0);
    a.ldrh(3, 6, mpuio::GPIO_INT).op(0xE185_5003); // ORR r5, r5, r3
    a.str(5, 2, 4).branch(14, again);
    let start = Start {
        pieces: vec![(CODE, bytes(&a.done()))],
        entry: CODE,
        ..Start::default()
    };
    let mut n = support::door_node_of(start);
    let door = |position| Input::Switch { id: DOOR, position };
    run(&mut n, ms(2));
    assert_eq!((word(&n, RESULT), word(&n, RESULT + 4)), (PIN, 0), "closed");
    assert_eq!((n.switch(DOOR), n.switch(LID)), (Some(0), None));
    assert_eq!(n.input(&door(0)), Applied::Nothing);
    for (position, how, seen, t) in [(1, "opened", (0, 0), 4), (0, "closed", (PIN, PIN), 6)] {
        let Applied::Done { line: Some(line) } = n.input(&door(position)) else {
            panic!("the door moves")
        };
        assert!(line.ends_with(&format!(" battery door {how}")), "{line}");
        assert_eq!(n.switch(DOOR), Some(position));
        assert_eq!(n.input(&door(position)), Applied::Nothing);
        run(&mut n, ms(t));
        assert_eq!((word(&n, RESULT), word(&n, RESULT + 4)), seen, "{how}");
    }
    assert_eq!(ticking().input(&door(1)), Applied::Unsupported);
}

/// A line the board pulls up is high while the chip's own pull on it is off, and low while it is on, as after a reset.
#[test]
fn a_line_the_board_pulls_up_is_high_once_the_chip_lets_it_go() {
    const LINE: u8 = 11;
    let mut a = Asm::default();
    a.load(2, RESULT).load(6, gpio::BASE).load(7, latches::CONFIG.base);
    a.ldrh(3, 6, gpio::DATA_INPUT).str(3, 2, 0);
    a.load(12, 1 << 4).str(12, 7, latches::PULL_DWN_CTRL_1);
    a.load(12, latches::NATIVE).str(12, 7, latches::COMP_MODE_CTRL_0);
    a.ldrh(3, 6, gpio::DATA_INPUT).str(3, 2, 4);
    a.load(12, !(1 << 4)).str(12, 7, latches::PULL_DWN_CTRL_1);
    a.ldrh(3, 6, gpio::DATA_INPUT).str(3, 2, 8);
    let done = a.here();
    a.branch(14, done);
    let start = Start {
        pieces: vec![(CODE, bytes(&a.done()))],
        entry: CODE,
        ..Start::default()
    };
    let mut n = support::pulled_node_of(start.clone(), LINE).unwrap();
    run(&mut n, ms(2));
    assert_eq!([0, 4, 8].map(|at| word(&n, RESULT + at)), [0, 1 << LINE, 0]);
    let Err(refused) = support::pulled_node_of(start, 9) else {
        panic!("GPIO9's pull has a model")
    };
    assert_eq!(
        refused.0,
        "a test's resistor: the pull the chip has on GPIO9 has no model"
    );
}

/// A program that reads a touch screen as the 7710's driver does \[C:fw: `exyin.dll`, 4.10.0\]: when the pen line falls,
/// the two positions, the contact's two voltages in eight bits, and the byte that lets the line work again, eight bits
/// out and twelve in each. The five results go to [`RESULT`], a half-word each, and to the fourth word how often it read.
fn reads_the_touch_screen() -> Start {
    const PEN: u32 = 1 << 4;
    let mut a = Asm::default();
    a.load(0, uwire::BASE)
        .load(2, RESULT)
        .load(6, mpuio::BASE)
        .load(7, CLKM)
        .mov(5, 0);
    a.put16(7, clocks::IDLECT2, u32::from(clocks::enable::XORPCK));
    a.put16(0, uwire::SR3, 1).put16(6, mpuio::INT_EDGE, 0);
    let again = a.here();
    a.ldrh(3, 6, mpuio::GPIO_INT).op(0xE313_0000 | PEN).branch(0, again); // TST r3, #PEN; BEQ
    for (k, byte) in (0..).zip([0xD1, 0x91, 0xB9, 0xC9, 0x94]) {
        a.put16(0, uwire::TDR, byte << 8);
        a.put16(0, uwire::CSR, 1 << 13 | 1 << 12 | 8 << 5 | 12);
        let poll = a.here();
        a.ldrh(4, 0, uwire::CSR).op(0xE314_0901).branch(1, poll); // TST r4, #0x4000; BNE
        a.ldrh(4, 0, uwire::TDR).strh(4, 2, 2 * k);
    }
    a.add(5, 1).str(5, 2, 12).branch(14, again);
    Start {
        pieces: vec![(CODE, bytes(&a.done()))],
        entry: CODE,
        ..Start::default()
    }
}

/// A finger on the touch screen pulls the pen line low, and a program reads where it is and that it presses. The finger
/// follows the display's pixels, one contact on one surface. The run does not depend on how it is cut.
#[test]
fn a_program_reads_the_touch_screen() {
    let finger = |x, y, down| Input::Pointer {
        surface: GLASS,
        contact: 0,
        x,
        y,
        down,
    };
    let read = |n: &Omap1Node| -> Vec<u32> {
        let half = |i: u32| word(n, RESULT + i / 2 * 4) >> (16 * (i % 2)) & 0xFFFF;
        (0..5).map(half).collect()
    };
    let play = |slice: Time| {
        let mut n = support::touch_node_of(reads_the_touch_screen(), 0, true).unwrap();
        let to = |n: &mut Omap1Node, end: Time| {
            while n.now() < end {
                let h = Time(n.now().0 + slice.0).min(end);
                run(n, h);
            }
        };
        to(&mut n, ms(2));
        assert_eq!((read(&n), word(&n, RESULT + 12)), (vec![0; 5], 0), "nobody touches it");
        assert_eq!(n.input(&finger(320, 160, false)), Applied::Nothing);
        let Applied::Done { line: Some(line) } = n.input(&finger(320, 160, true)) else {
            panic!("a touch")
        };
        assert!(line.ends_with(" touch at (320,160)"), "{line}");
        to(&mut n, ms(4));
        assert_eq!(read(&n), [2038, 2061, 0x920, 0xDB0, 2061]);
        assert_eq!(word(&n, RESULT + 12), 1, "the pen line stays low");

        assert_eq!(
            n.input(&finger(321, 160, true)),
            Applied::Done { line: None },
            "it moves"
        );
        assert_eq!(n.input(&finger(321, 160, true)), Applied::Nothing);
        let Applied::Done { line: Some(line) } = n.input(&finger(321, 160, false)) else {
            panic!("the finger lifts")
        };
        assert!(line.ends_with(" touch ends"), "{line}");
        to(&mut n, ms(6));
        assert_eq!(word(&n, RESULT + 12), 1, "the line is quiet");

        n.input(&finger(639, 0, true));
        to(&mut n, ms(8));
        assert_eq!(read(&n)[..2], [3862, 359]);
        assert_eq!(word(&n, RESULT + 12), 2);
        assert_eq!(n.fab().d.touch.as_ref().unwrap().chip.n_unmodelled, 0);
        for (surface, contact) in [(GLASS + 1, 0), (GLASS, 1)] {
            let other = Input::Pointer {
                surface,
                contact,
                x: 0,
                y: 0,
                down: true,
            };
            assert_eq!(n.input(&other), Applied::Unsupported);
        }
        saved(&mut n)
    };
    assert_eq!(play(ms(40)), play(Time(ms(1).0 / 7)));
    assert_eq!(ticking().input(&finger(0, 0, true)), Applied::Unsupported);
}

/// The controller needs a display under its film and a chip select of its own.
#[test]
fn a_touch_screen_needs_its_display_and_its_chip_select() {
    let why = |cs, display| {
        let refused = support::touch_node_of(Start::default(), cs, display);
        refused.err().map(|e| e.0).unwrap_or_default()
    };
    assert_eq!(why(0, true), "");
    assert!(why(0, false).ends_with("no display on the LCD controller under its film"));
    for cs in [1, 3] {
        assert!(why(cs, true).ends_with(&format!("no chip select {cs} on the MicroWire for it")));
    }
}

/// The lid is open on a new node, and where it was put last on one that was saved and loaded. A node without the
/// keyboard's controller has no lid.
#[test]
fn the_lid_is_told_as_it_stands() {
    let mut a = support::keyed_node_of(reads_the_keyboard());
    assert_eq!((a.switch(LID), a.switch(LID + 1)), (Some(1), None));
    run(&mut a, ms(20));
    assert_eq!(a.switch(LID), Some(1));
    a.input(&Input::Switch { id: LID, position: 0 });
    assert_eq!(a.switch(LID), Some(0));
    run(&mut a, ms(22));
    let state = saved(&mut a);
    let b = restored(support::keyed_node_of(reads_the_keyboard()), &state);
    assert_eq!(b.switch(LID), Some(0));
    assert_eq!(ticking().switch(LID), None);
}

/// With the chip's pull on its reset line the controller stays in its reset.
#[test]
fn the_keyboard_s_controller_waits_for_its_reset_line() {
    let mut a = Asm::default();
    a.branch(14, 0);
    let mut n = support::keyed_node_of(Start {
        pieces: vec![(CODE, bytes(&a.done()))],
        entry: CODE,
        ..Start::default()
    });
    run(&mut n, ms(30));
    n.input(&Input::Key { id: 1, down: true });
    run(&mut n, ms(31));
    let mut never = n.fab().d.keyboard.clone().unwrap();
    assert!(!never.asks());
    assert!(never.reset(true, ms(31)), "it was held");
}

/// The picture [`shows_its_screens`] lays for the LCD controller: its palette, whose first entry says 16 bits a pixel,
/// then two lines of 16 pixels.
const PICTURE: u32 = SDRAM_BASE + 0x2000;
const PIXELS: [u16; 32] = {
    let mut p = [0; 32];
    (p[0], p[1], p[2], p[3], p[17]) = (0xAAAA, 0xF800, 0x07E0, 0x001F, 0xFFFF);
    p
};

/// The LCD controller sends [`PICTURE`], and the MicroWire has its clock: r0 is the MicroWire's base, r3 the GPIO's, r5
/// [`RESULT`]. `lines` are the panels' reset lines, driven high where they are `released`.
fn sends_the_picture(a: &mut Asm, lines: u32, released: bool) {
    const DMA_LCD: u32 = 0xFFFE_DB00;
    a.load(0, uwire::BASE)
        .load(1, lcd::BASE)
        .load(2, DMA_LCD)
        .load(3, gpio::BASE)
        .load(5, RESULT);
    // the LCD controller's clock, and the reference, which the MicroWire runs from
    let on = clocks::enable::LCDCK | clocks::enable::XORPCK;
    a.load(6, CLKM).put16(6, clocks::IDLECT2, u32::from(on));
    a.put16(3, gpio::DATA_OUTPUT, if released { lines } else { 0 });
    a.put16(3, gpio::DIRECTION, 0xFFFF & !lines);
    let last = PICTURE + 32 + 64 - 2;
    for (off, v) in [
        (2, PICTURE & 0xFFFF),
        (4, PICTURE >> 16),
        (6, last & 0xFFFF),
        (8, last >> 16),
    ] {
        a.put16(2, off, v);
    }
    for (off, v) in [(lcd::TIMING0, 0), (lcd::TIMING1, 1), (lcd::TIMING2, 2)] {
        a.load(12, v).str(12, 1, off);
    }
    a.load(12, lcd::LCDEN | lcd::LCDTFT).str(12, 1, lcd::CONTROL);
    a.put16(0, uwire::SR3, 1);
}

/// The start of a program with [`PICTURE`] laid.
fn with_the_picture(a: &mut Asm) -> Start {
    let mut picture = vec![0; 32];
    picture[1] = 0x40;
    picture.extend(PIXELS.iter().flat_map(|p| p.to_le_bytes()));
    Start {
        pieces: vec![(CODE, bytes(&a.done())), (PICTURE, picture.into())],
        entry: CODE,
        ..Start::default()
    }
}

/// A program that sends a picture from the LCD controller, starts its panel over the MicroWire, reads the panel's status
/// as the 9500's driver does \[C:fw\], a bit with the command and then twice 16, and the first pixel's red; then draws
/// one red pixel on the display with a RAM of its own. `released`: how it drives the two reset lines. The three words
/// and the red go to [`RESULT`], a half-word each, then a 1.
fn shows_its_screens(released: bool) -> Start {
    // the bits sent and those asked for, at a chip select, and the transfer's end
    fn go(a: &mut Asm, select: u32, sent: u32, wanted: u32) {
        a.put16(0, uwire::CSR, 1 << 13 | 1 << 12 | select << 10 | sent << 5 | wanted);
        let poll = a.here();
        a.ldrh(4, 0, uwire::CSR).op(0xE314_0901).branch(1, poll); // TST r4, #0x4000; BNE
    }
    fn tell(a: &mut Asm, select: u32, word: u32, wanted: u32) {
        a.put16(0, uwire::TDR, word << 7);
        go(a, select, 9, wanted);
    }
    let mut a = Asm::default();
    sends_the_picture(&mut a, 1 << 13 | 1 << 7, released);
    // out of sleep, on, the second gamma curve
    for word in [0x011, 0x029, 0x026, 0x102] {
        tell(&mut a, 3, word, 0);
    }
    tell(&mut a, 3, 0x009, 1);
    a.ldrh(4, 0, uwire::TDR).strh(4, 5, 0);
    for k in 1..3 {
        go(&mut a, 3, 0, 16);
        a.ldrh(4, 0, uwire::TDR).strh(4, 5, 2 * k);
    }
    tell(&mut a, 3, 0x006, 8);
    a.ldrh(4, 0, uwire::TDR).strh(4, 5, 6);
    // out of sleep, on, 16 bits a pixel, the cell of column 5 and row 7
    for word in [
        0x011, 0x029, 0x03A, 0x105, 0x02A, 0x105, 0x105, 0x02B, 0x107, 0x107, 0x02C, 0x1F8, 0x100,
    ] {
        tell(&mut a, 0, word, 0);
    }
    a.mov(4, 1).str(4, 5, 8);
    let end = a.here();
    a.branch(14, end);
    with_the_picture(&mut a)
}

/// The words [`sends_by_the_dma`] sends: out of sleep, on, 16 bits a pixel, all columns and rows, and three lines.
fn a_picture_s_words() -> Vec<u16> {
    let start = [
        0x011, 0x029, 0x03A, 0x105, 0x02A, 0x100, 0x181, 0x02B, 0x100, 0x181, 0x02C,
    ];
    let pixels = (0..3 * 130 * 2).map(|k| 0x100 | ((k * 37) & 0xFF));
    start.into_iter().chain(pixels).collect()
}

/// A program whose system DMA sends [`a_picture_s_words`] to chip select 0 of the MicroWire, each at the request of the
/// one before, nine bits with `wanted` more to come in; the program reads the interface's status all the while.
fn sends_by_the_dma(wanted: u32) -> Start {
    const DMA: u32 = 0xFFFE_D800;
    const WORDS: u32 = SDRAM_BASE + 0x3000;
    let words = a_picture_s_words();
    let mut a = Asm::default();
    sends_the_picture(&mut a, 1 << 13 | 1 << 7, true);
    a.put16(0, uwire::CSR, 9 << 5 | wanted);
    a.load(7, DMA);
    // channel 0: halfwords from EMIFF, stepping, to the peripherals, one at each request of line 7
    for (off, v) in [
        (0x00, 3 << 9 | 1),
        (0x04, 0x0020),
        (0x08, WORDS & 0xFFFF),
        (0x0A, WORDS >> 16),
        (0x0C, uwire::BASE & 0xFFFF),
        (0x0E, uwire::BASE >> 16),
        (0x10, words.len() as u32),
        (0x12, 1),
        (0x02, 0x1087),
    ] {
        a.put16(7, off, v);
    }
    let on = uwire::AUTO_TX_EN | uwire::CS_TOGGLE_TX_EN | uwire::DMA_TX_EN | uwire::IT_EN;
    a.put16(0, uwire::SR5, u32::from(on));
    let read = a.here();
    a.ldrh(4, 0, uwire::CSR).str(4, 5, 8).branch(14, read);
    let mut start = with_the_picture(&mut a);
    let bytes: Vec<u8> = words.iter().flat_map(|w| (w << 7).to_le_bytes()).collect();
    start.pieces.push((WORDS, bytes.into()));
    start
}

/// A program that sends the same picture to the 7710's display and starts it as that phone's loader does \[C:fw: 17.0.0,
/// `0x13B0CFCC` and `0x13B11250`\]: the id, the levels, the status before and after the picture is on; then the driver's
/// self-test's word. The four reads go to [`RESULT`], a half-word each. The words of `then` follow.
fn starts_a_panel_of_registers(then: &[u32]) -> Start {
    fn go(a: &mut Asm, transfer: u32) {
        a.put16(0, uwire::CSR, 1 << 13 | 1 << 12 | 3 << 10 | transfer);
        let poll = a.here();
        a.ldrh(4, 0, uwire::CSR).op(0xE314_0901).branch(1, poll); // TST r4, #0x4000; BNE
    }
    fn tell(a: &mut Asm, word: u32) {
        a.put16(0, uwire::TDR, word);
        go(a, 16 << 5);
    }
    fn read(a: &mut Asm, k: u32, register: u32) {
        tell(a, register << 8);
        go(a, 16);
        a.ldrh(4, 0, uwire::TDR).strh(4, 5, 2 * k);
    }
    let mut a = Asm::default();
    sends_the_picture(&mut a, 1 << 13, true);
    read(&mut a, 0, 0x12);
    for word in [0x3023, 0x310D, 0x3427, 0x3502, 0x3618, 0x373D] {
        tell(&mut a, word);
    }
    read(&mut a, 1, 0x0A);
    tell(&mut a, 0x6100);
    read(&mut a, 2, 0x0A);
    read(&mut a, 3, 0x0D);
    for &word in then {
        tell(&mut a, word);
    }
    let end = a.here();
    a.branch(14, end);
    with_the_picture(&mut a)
}

/// The display on the LCD controller shows what memory holds and answers on the MicroWire; the one with a RAM of its
/// own shows what the MicroWire wrote. Both are dark and silent in their reset. The run does not depend on how it is
/// cut.
#[test]
fn a_program_shows_a_picture_on_each_display() {
    let build =
        |released| support::screens_node_of(shows_its_screens(released), &ngfxe_parts::omap1::CMT_LCD_4850827).unwrap();
    let glass = |n: &Omap1Node, i: usize| {
        let d = n.display(i).unwrap();
        let (cols, rows) = d.size();
        let mut rgb = vec![0xEE; usize::from(cols) * usize::from(rows) * 3];
        assert!(d.rgb888(&mut rgb));
        ((cols, rows), rgb)
    };
    let mut n = build(true);
    run(&mut n, ms(5));
    assert_eq!(word(&n, RESULT + 8), 1, "the program's end");
    // the booster, out of sleep, normal mode; on, the second curve; 0xAAAA's red
    assert_eq!((word(&n, RESULT), word(&n, RESULT + 4)), (0x8003_0000, 0x0015_0440));
    assert_eq!(n.displays(), 2);
    let (size, rgb) = glass(&n, 0);
    let mut want = vec![0; 32 * 3];
    want[..12].copy_from_slice(&[172, 85, 82, 255, 0, 0, 0, 255, 0, 0, 0, 255]);
    want[17 * 3..18 * 3].fill(255);
    assert_eq!((size, rgb), ((16, 2), want));
    let (size, rgb) = glass(&n, 1);
    let red = rgb.chunks_exact(3).filter(|p| **p == [255, 0, 0]).count();
    assert_eq!((size, red), ((130, 130), 1));
    let screens = &n.fab().d.screens;
    let (Port::Commands(panel), own) = (
        &screens.scanned.as_ref().unwrap().panel,
        &screens.serial.as_ref().unwrap().lcd,
    ) else {
        panic!("the 9500's panel takes commands")
    };
    assert_eq!((panel.n_cmds, panel.n_unknown_cmds), (5, 0));
    assert_eq!((own.n_cmds, own.n_unknown_cmds), (6, 0));
    // the controller's next frames may show another picture
    let before = n.display(0).unwrap().generation();
    run(&mut n, ms(6));
    assert_ne!(n.display(0).unwrap().generation(), before);

    let mut cut = build(true);
    for t in 1..=100 {
        run(&mut cut, Time(ms(6).0 * t / 100));
    }
    assert!(saved(&mut cut) == saved(&mut n), "cut in 100");

    let mut held = build(false);
    run(&mut held, ms(5));
    assert_eq!([0, 4, 8].map(|off| word(&held, RESULT + off)), [0, 0, 1]);
    assert!(glass(&held, 0).1.iter().all(|&v| v == 0));
    assert_eq!(glass(&held, 1).1, glass(&build(false), 1).1);
}

/// A picture the DMA sends over the MicroWire leaves the same with a phase that looks at few of the chip's blocks as with
/// whole ones, whether the words go to a display or to the touch screen's controller, which a finger is on.
#[test]
fn a_picture_the_dma_sends_leaves_what_whole_phases_do() {
    let finger = |down| Input::Pointer {
        surface: GLASS,
        contact: 0,
        x: 320,
        y: 160,
        down,
    };
    let sent = a_picture_s_words().len() as u64;
    for touch in [false, true] {
        let build = || {
            if touch {
                support::touch_node_of(sends_by_the_dma(12), 0, true).unwrap()
            } else {
                support::screens_node_of(sends_by_the_dma(0), &ngfxe_parts::omap1::CMT_LCD_4850827).unwrap()
            }
        };
        let (mut near, mut whole) = (build(), build());
        whole.fab_mut().quiet = false;
        let mut t = 0;
        for k in 0..80 {
            if touch && k % 7 == 3 {
                let down = finger(k % 2 == 1);
                assert_eq!(near.input(&down), whole.input(&down));
            }
            t += 1 + (k * 7_919_011) % (ms(8).0 / 40);
            run(&mut near, Time(t));
            run(&mut whole, Time(t));
            assert!(saved(&mut near) == saved(&mut whole), "touch {touch}, cut {k}");
        }
        let d = &near.fab().d;
        assert_eq!(
            (d.uwire.n_frames, d.uwire.busy),
            (sent, false),
            "touch {touch}, {t} ticks"
        );
        if let Some(serial) = &d.screens.serial {
            assert_eq!((serial.lcd.n_cmds, serial.lcd.n_unknown_cmds), (6, 0));
            let mut rgb = vec![0; 130 * 130 * 3];
            assert!(near.display(1).unwrap().rgb888(&mut rgb));
            assert!(rgb.iter().filter(|v| **v != 0).count() > 500, "a picture");
        }
    }
}

/// The 7710's display, whose port takes registers, shows the LCD controller's picture and tells its loader so. The run
/// does not depend on how it is cut.
#[test]
fn a_program_starts_a_panel_of_registers() {
    let mut n = support::register_screen_node_of(starts_a_panel_of_registers(&[]));
    run(&mut n, ms(5));
    assert_eq!((word(&n, RESULT), word(&n, RESULT + 4)), (0, 0xAAA5_0040));
    let d = n.display(0).unwrap();
    let mut rgb = [0xEE; 32 * 3];
    assert!(d.rgb888(&mut rgb));
    assert_eq!((n.displays(), d.size()), (1, (16, 2)));
    assert_eq!(rgb[..12], [172, 85, 82, 255, 0, 0, 0, 255, 0, 0, 0, 255]);
    let Port::Registers(panel) = &n.fab().d.screens.scanned.as_ref().unwrap().panel else {
        panic!("the 7710's panel takes registers")
    };
    assert_eq!((panel.n_words, panel.n_unknown), (11, 0));

    let mut cut = support::register_screen_node_of(starts_a_panel_of_registers(&[]));
    for t in 1..=100 {
        run(&mut cut, Time(ms(5).0 * t / 100));
    }
    assert!(saved(&mut cut) == saved(&mut n), "cut in 100");
}

/// The 7710's display shows the panel's small picture in place of the controller's, which still runs: its first row
/// starts with red, white, black and blue.
#[test]
fn a_program_shows_the_panel_s_small_picture() {
    let small = [0x0E00, 0x6200, 0x4B00, 0x4A9F, 0x4900, 0x99C1];
    let mut n = support::register_screen_node_of(starts_a_panel_of_registers(&small));
    run(&mut n, ms(5));
    let mut rgb = [0xEE; 32 * 3];
    assert!(n.display(0).unwrap().rgb888(&mut rgb));
    let mut want = [0; 32 * 3];
    want[..12].copy_from_slice(&[255, 0, 0, 255, 255, 255, 0, 0, 0, 0, 0, 255]);
    assert_eq!(rgb, want);
}

/// Whether a panel of registers sleeps is told, as its software's last word on it says; a panel of commands, which
/// sleeps after its reset too, and a board without a display tell nothing of it.
#[test]
fn a_display_put_to_sleep_is_told_of() {
    let after = |words: &[u32]| {
        let mut n = support::register_screen_node_of(starts_a_panel_of_registers(words));
        run(&mut n, ms(5));
        n.panel().display_asleep
    };
    assert_eq!(
        [after(&[]), after(&[0x0800]), after(&[0x0800, 0x0900])],
        [Some(false), Some(true), Some(false)]
    );
    let commands = support::screens_node_of(shows_its_screens(true), &ngfxe_parts::omap1::CMT_LCD_4850827).unwrap();
    assert_eq!(commands.panel().display_asleep, None);
    assert_eq!(node(&[0], Vec::new()).panel().display_asleep, None);
}

/// A board's display needs a model of its kind; a board with none has none.
#[test]
fn a_display_needs_its_model() {
    let swapped = support::screens_node_of(Start::default(), &ngfxe_parts::omap1::PDA_LCD_4850839);
    assert_eq!(
        swapped.err().unwrap().0,
        "no model for the display '4850839' in this build"
    );
    let plain = node(&[0], Vec::new());
    assert_eq!((plain.displays(), plain.display(0).is_none()), (0, true));
}

/// The DiskOnChip's medium is the node's, erased where a build lays none; one of another size is refused.
#[test]
fn the_disk_on_chip_s_medium_has_the_chip_s_size() {
    let build = |media| support::doc_node_of(Start::default(), media);
    let n = build(LaidMedia::default()).unwrap();
    let medium = n.medium(0).unwrap();
    // two floors of 2,048 blocks of 64 pages of 528 bytes
    assert_eq!((n.media(), medium.name, medium.len()), (1, DOC_SLOT, 138_412_032));
    let mut last = [0; 4];
    medium.read_at(medium.len() - 4, &mut last).unwrap();
    assert_eq!(last, [0xFF; 4]);

    // no chip's size, and a chip of one floor in the place of one of two
    for bytes in [528, 69_206_016] {
        let short = LaidMedia::one(DOC_SLOT, vec![0; bytes].into_boxed_slice());
        let why = build(short).err().unwrap().0;
        let want = format!("{bytes} bytes, where the chip holds 138412032");
        assert!(why.ends_with(&want), "{why}");
    }
}
