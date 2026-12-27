// SPDX-License-Identifier: MPL-2.0

//! The repeated move (`ngfxe_cpu_c55x::movepass`): a single repeat of a lone copy or fill made word by word in one loop
//! leaves the core, its memory and its bus exactly where interpreting every iteration leaves them: registers (the
//! pointers, RPTC, the flow bookkeeping's ages), instructions, cycles, the clock and its remainder, tripwires, the
//! instruction cache's counts, every access in its order, and the machine's step. Each program runs with the pass
//! refused and allowed, compared after every run, with interrupt lines moving between runs, steps the machine will not
//! cross, words that wait, words held and let through, words that want the core back, a source among the MMRs, copies
//! over the running loop's own code, and accesses nothing answers.

mod support;

use ngfxe_cpu_c55x::{BareBus, BusFault, C55xBus, Config, Lead3, Mode, Regs, Trip, Tripwires, Unmapped, int_line};
use ngfxe_emu_core::{IrqInputs, Origin, Processor, RunExit, Time};
use support::{Asm, CODE};

const NOP: &str = "0010000E";
const RETI: &str = "0100100E xxxxx101";
const RPT_K8: &str = "0100110E kkkkkkkk";
const RPT_K16: &str = "0000110E kkkkkkkk kkkkkkkk";
const RPTCC: &str = "0000000E xCCCCCCC kkkkkkkk";
const MOV_BRC0: &str = "0001011E kkkkkkkk kkkk1001";
const MOV_MDP67: &str = "0001011E xxxxxkkk kkkk0010";
const RPTBLOCAL: &str = "0100101E 1lllllll";
const B_L7: &str = "0100101E 0LLLLLLL";
const MOV_K16_DST: &str = "01110110 KKKKKKKK KKKKKKKK DDDD10xx";
const MOV_XMEM_YMEM: &str = "10000000 mmmmmmnn nnnn01xx";
const MOV_SRC_SMEM: &str = "1100SSSS MMMMMMMM"; // not-a-model-name: an opcode bit pattern

/// The vectors' page (program bytes `0x010000`–`0x0100FF`).
const VEC_PAGE: u16 = 0x0100;
/// The handlers' base: vector `n`'s at `HANDLERS + n × 0x40`.
const HANDLERS: u32 = 0x01_1000;
/// The RAM's end as a data word: nothing answers from here on.
const RAM_END: u32 = 0xC000;
/// Where other code may lie among the words, a data word ([`twice_beside`]).
const OTHER: u32 = 0x2F80;
/// The words [`Rules::hold`] holds and [`Rules::wait`] makes wait, `[lo, hi)`.
const SLOW: (u32, u32) = (0x2020, 0x2060);

/// What a test asks of its bus, besides the RAM.
#[derive(Copy, Clone, Default)]
struct Rules {
    /// Interrupt lines move between runs.
    lines: bool,
    /// INTM set: an interrupt stays pending.
    intm: bool,
    /// The machine's step that is not crossed the first time.
    refuse: Option<u64>,
    /// The words of [`SLOW`] wait, by their address.
    wait: bool,
    /// The words of [`SLOW`] are held in some runs.
    hold: bool,
    /// Held, they can still be read.
    read_held: bool,
    /// A write to a word divisible by 64 wants the core back.
    yields: bool,
    /// The pointer that steps in a circle, AR2 or AR3: the words 0x1000 to 0x20FF.
    circular: Option<u8>,
    /// An access nothing answers raises an interrupt.
    berr: bool,
}

/// A bus with the machine's steps over the bare harness: 90 master ticks each.
struct Steps {
    bus: BareBus,
    rules: Rules,
    now: u64,
    crossed: u64,
    /// The crossings asked for in vain.
    refused: u64,
    moves: bool,
    held: bool,
    wanted: bool,
    waited: u64,
    /// Every data access in its order, folded.
    seen: u64,
}

impl Steps {
    fn see(&mut self, word: u32, value: u16, write: bool) {
        let x = u64::from(word) << 17 | u64::from(value) << 1 | u64::from(write);
        self.seen = (self.seen ^ x).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(23);
    }

    /// Whether a word of [`SLOW`] is held; its wait charged if it is not.
    fn slow(&mut self, word: u32, write: bool) -> Result<(), BusFault> {
        if (SLOW.0..SLOW.1).contains(&word) {
            if self.held && (write || !self.rules.read_held) {
                return Err(BusFault::Stall);
            }
            if self.rules.wait {
                self.waited += u64::from(word & 7) * 31;
            }
        }
        Ok(())
    }
}

impl C55xBus for Steps {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.bus.fetch(addr, buf)
    }
    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        self.slow(word, false)?;
        let v = self.bus.read(word, at)?;
        self.see(word, v, false);
        Ok(v)
    }
    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        self.slow(word, true)?;
        self.bus.write(word, value, at)?;
        self.see(word, value, true);
        self.wanted |= self.rules.yields && word.is_multiple_of(64);
        Ok(())
    }
    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        self.bus.io_read(port, at)
    }
    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.bus.io_write(port, value, at)
    }
    fn may_stall(&mut self) -> bool {
        self.held
    }
    fn take_wait(&mut self) -> u64 {
        std::mem::take(&mut self.waited)
    }
    fn pass_nops(&mut self) -> bool {
        true
    }
    fn pass_moves(&mut self) -> bool {
        self.moves
    }
}

impl ngfxe_emu_core::StepCrossing for Steps {
    fn yield_after_step(&mut self) -> bool {
        std::mem::take(&mut self.wanted)
    }

    fn cross_step(&mut self, local: u64) -> Option<u64> {
        let to = local / 90;
        assert!(to > self.now, "a crossing moves the machine on");
        if self.rules.refuse.is_some_and(|r| self.now <= r && r < to) {
            self.refused += 1;
            return None;
        }
        self.crossed += to - self.now;
        self.now = to;
        Some((to + 1) * 90)
    }

    fn may_cross(&mut self) -> bool {
        self.rules.refuse != Some(self.now)
    }
}

/// A RAM up to [`RAM_END`] holding `code` at [`CODE`], a vector table whose every record points at a handler
/// `NOP; RETI`, and words that all differ in `0x2000`–`0x2FFF`.
fn bus_with(code: &[u8]) -> BareBus {
    let mut bus = BareBus::new();
    bus.map_ram("ram", 0, (RAM_END << 1) as usize);
    let words: Vec<u16> = (0..0x1000u16).map(|i| i.wrapping_mul(0x9E37) ^ 0x5A5A).collect();
    bus.put_words(0x2000, &words);
    bus.load(CODE, code);
    let mut h = Asm::default();
    h.ins(NOP, &[], None, &[]).ins(RETI, &[], None, &[]);
    for n in 0..32u8 {
        let at = (u32::from(VEC_PAGE) << 8) | (u32::from(n) << 3);
        let target = HANDLERS + u32::from(n) * 0x40;
        let [_, hi, mid, lo] = target.to_be_bytes();
        bus.load(at, &[0x6A, hi, mid, lo, 0x20, 0x20, 0x20, 0x20]);
        bus.load(target, &h.bytes);
    }
    bus
}

/// A core at [`CODE`] whose interrupts can be taken, its accumulators and temporaries holding values that differ, at
/// `num / den` master ticks a cycle.
fn core(rules: Rules, (num, den): (u64, u64)) -> Lead3<Steps> {
    let mut cfg = Config::lead3();
    if rules.berr {
        cfg.unmapped = Unmapped::Berr;
    }
    let mut c = Lead3::new(cfg);
    c.force_pc(CODE);
    let r = c.regs_mut();
    r.sp = 0x7000;
    r.ssp = 0x7800;
    r.sp_init = true;
    r.ssp_init = true;
    r.ivpd = VEC_PAGE;
    r.ivph = VEC_PAGE;
    r.ier = [0xFFFC, 0x07FF];
    r.ac = [0x12_3456_789A, 0xFF_0BAD_CAFE, 1, 2];
    r.t = [0x1111, 0x2222, 0x3333, 0x4444];
    (r.bk[0], r.bsa[1]) = (0x1100, 0x1000);
    let _ = c.set_mode(Mode::Intm, rules.intm);
    if let Some(n) = rules.circular {
        let _ = c.set_mode(Mode::arlc(n), true);
    }
    c.set_rate(num, den);
    c
}

/// Where a core stands: its registers, counts, clock, tripwires and instruction cache's counts.
type Whole = (Regs, u64, u64, (u64, u64, u64, u64), Tripwires, [u64; 4]);

fn whole(c: &Lead3<Steps>) -> Whole {
    let k = c.clock();
    (
        *c.regs(),
        c.instret(),
        c.cycles(),
        (k.num, k.den, k.local, k.frac),
        *c.tripwires(),
        c.icache().counts(),
    )
}

/// A deterministic generator (xorshift64).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// What a pair of runs came to.
#[derive(Default)]
struct Came {
    /// The iterations the pass made.
    passed: u64,
    /// The runs that ended with the core held, or wanted back.
    gated: u32,
    yielded: u32,
    /// Whether an access nothing answers stopped the core.
    stopped: bool,
    /// The writes over words already fetched.
    fetched: u64,
    /// MDP67 at the end.
    mark: u8,
}

/// [`twice_beside`] nothing.
fn twice(code: &[u8], rate: (u64, u64), rules: Rules, seed: u64) -> Came {
    twice_beside(code, &[], rate, rules, seed)
}

/// One program, with `other` at [`OTHER`], run interpreted and with the pass allowed, through 300 run-ahead runs of
/// random lengths, compared after each run; its memory at the end.
fn twice_beside(code: &[u8], other: &[u8], rate: (u64, u64), rules: Rules, seed: u64) -> Came {
    let mut a = core(rules, rate);
    let mut b = core(rules, rate);
    let steps = |moves| Steps {
        bus: bus_with(code),
        rules,
        now: 0,
        crossed: 0,
        refused: 0,
        moves,
        held: false,
        wanted: false,
        waited: 0,
        seen: 0,
    };
    let (mut ab, mut bb) = (steps(false), steps(true));
    for bus in [&mut ab, &mut bb] {
        bus.bus.load(OTHER << 1, other);
    }
    let mut rng = Rng(seed | 1);
    let mut came = Came::default();
    let mut limit = 0u64;
    for i in 0..300 {
        limit += 1 + rng.next() % 4_000;
        // the end of the step the machine stands at
        let edge = Time((ab.now + 1) * 90);
        let ea = a.run_ahead(&mut ab, Time(limit), edge);
        let eb = b.run_ahead(&mut bb, Time(limit), edge);
        assert_eq!(ea, eb, "run {i}");
        assert_eq!(whole(&a), whole(&b), "run {i} to {limit}");
        assert_eq!((a.stopped(), a.last()), (b.stopped(), b.last()), "run {i}");
        assert_eq!(
            (ab.now, ab.crossed, ab.refused, ab.waited, ab.seen),
            (bb.now, bb.crossed, bb.refused, bb.waited, bb.seen),
            "run {i}: the machine's step, the waits, the accesses"
        );
        match ea {
            RunExit::Limit => {}
            RunExit::Gated => came.gated += 1,
            RunExit::Yield => came.yielded += 1,
            RunExit::Stop => {
                came.stopped = true;
                break;
            }
            _ => panic!("run {i}: {ea:?}"),
        }
        // a refusal holds for the run that met it: the machine's next step crosses
        if rules.refuse.is_some_and(|r| ab.now >= r) {
            (ab.rules.refuse, bb.rules.refuse) = (None, None);
        }
        // the machine stands at the step the run ended in; the next run starts there
        limit = limit.max(a.local().0);
        for bus in [&mut ab, &mut bb] {
            bus.now = bus.now.max(a.local().0 / 90);
        }
        let held = rules.hold && rng.next().is_multiple_of(2);
        (ab.held, bb.held) = (held, held);
        if rules.lines && rng.next().is_multiple_of(3) {
            let l = match rng.next() % 4 {
                0 => IrqInputs::NONE,
                1 => int_line(5).unwrap(),
                2 => int_line(17).unwrap(),
                _ => IrqInputs(int_line(5).unwrap().0 | int_line(9).unwrap().0),
            };
            a.set_irq_inputs(l);
            b.set_irq_inputs(l);
        }
    }
    for w in 0..RAM_END {
        assert_eq!(ab.bus.word(w), bb.bus.word(w), "word {w:#06x}");
    }
    assert_eq!(a.move_passes().iterations, 0, "refused, nothing passes");
    came.passed = b.move_passes().iterations;
    came.fetched = b.tripwires().count(Trip::FetchedWindowWrite);
    came.mark = b.regs().mdp67;
    came
}

/// The move repeated.
#[derive(Copy, Clone)]
enum Move {
    /// `MOV Xmem, Ymem`: AR2 and AR3 with these modifiers (0 none, 1 `+`, 2 `-`).
    Copy(u32, u32),
    /// `MOV *AR2+, *AR2+`.
    Same,
    /// `MOV src, Smem`: register `src` through AR3 with this modifier.
    Fill(u32, u32),
}

impl Move {
    fn put(self, a: &mut Asm) {
        match self {
            Move::Copy(x, y) => a.ins(MOV_XMEM_YMEM, &[(b'm', 2 << 3 | x), (b'n', 3 << 3 | y)], None, &[]),
            Move::Same => a.ins(MOV_XMEM_YMEM, &[(b'm', 2 << 3 | 1), (b'n', 2 << 3 | 1)], None, &[]),
            Move::Fill(s, y) => a.ins(
                MOV_SRC_SMEM,
                &[(b'S', s), (b'M', ngfxe_isa_c55x::operand::ar_indirect(3, y))],
                None,
                &[],
            ),
        };
    }
}

/// A loop: BRC0 changed (the core counts the instructions since), AR2 and AR3 set to `from` and `to`, the repeat `rpt`
/// of `m`, MDP67 (no pointer here is in its page) set to `mark`, and back.
fn repeat_loop(rpt: &str, fields: &[(u8, u32)], m: Move, (from, to): (u32, u32), mark: u32) -> Vec<u8> {
    let mut a = Asm::default();
    for n in [1, 2] {
        a.ins(MOV_BRC0, &[(b'k', n)], None, &[]);
    }
    a.ins(MOV_K16_DST, &[(b'K', from), (b'D', 0xA)], None, &[]);
    a.ins(MOV_K16_DST, &[(b'K', to), (b'D', 0xB)], None, &[]);
    a.ins(rpt, fields, None, &[]);
    m.put(&mut a);
    a.ins(MOV_MDP67, &[(b'k', mark)], None, &[]);
    let back = (CODE + 0x80 - a.here(CODE) - 2) & 0x7F;
    a.ins(B_L7, &[(b'L', back)], None, &[]);
    a.bytes
}

/// A copy of `n + 1` words from 0x2000 to 0x4000.
fn copy(n: u32) -> Vec<u8> {
    repeat_loop(RPT_K16, &[(b'k', n)], Move::Copy(1, 1), (0x2000, 0x4000), 0x40)
}

const RATES: [(u64, u64); 3] = [(18, 1), (90, 7), (13, 3)];

#[test]
fn a_repeated_copy_or_fill_runs_as_the_interpreter_runs_it() {
    let mut passed = 0;
    for (i, &rate) in RATES.iter().enumerate() {
        let mut seed = 0x9E37 + i as u64;
        let mut go = |code: &[u8]| {
            seed += 2;
            twice(code, rate, Rules::default(), seed).passed
        };
        for k in [0u32, 1, 2, 3, 63, 64, 65, 66, 200] {
            passed += go(&repeat_loop(
                RPT_K8,
                &[(b'k', k)],
                Move::Copy(1, 1),
                (0x2000, 0x4000),
                0x40,
            ));
        }
        for x in 0..3 {
            for y in 0..3 {
                let m = Move::Copy(x, y);
                passed += go(&repeat_loop(RPT_K16, &[(b'k', 700)], m, (0x2800, 0x2A00), 0x40));
            }
        }
        // AC1, AC3, T0, T3, AR2 (which is no pointer here)
        for s in [1, 3, 4, 7, 0xA] {
            for y in 0..3 {
                let m = Move::Fill(s, y);
                passed += go(&repeat_loop(RPT_K16, &[(b'k', 700)], m, (0x2800, 0x2A00), 0x40));
            }
        }
    }
    assert!(passed > 500_000, "the pass made {passed} iterations");
}

#[test]
fn a_pointer_stored_through_itself_is_the_interpreter_s() {
    let m = Move::Fill(0xB, 1);
    let code = repeat_loop(RPT_K16, &[(b'k', 700)], m, (0x2800, 0x2A00), 0x40);
    assert_eq!(twice(&code, (18, 1), Rules::default(), 3).passed, 0);
}

#[test]
fn interrupts_and_refused_steps_meet_a_repeated_copy_where_the_interpreter_meets_them() {
    let mut passed = 0;
    for seed in 1..8u64 {
        for &rate in &RATES {
            for intm in [false, true] {
                for refuse in [None, Some(seed * 40)] {
                    let rules = Rules {
                        lines: true,
                        intm,
                        refuse,
                        ..Rules::default()
                    };
                    passed += twice(&copy(700), rate, rules, seed).passed;
                }
            }
        }
    }
    assert!(passed > 500_000, "the pass made {passed} iterations");
}

#[test]
fn words_that_wait_are_held_or_want_the_core_back_end_a_pass_as_a_bundle() {
    let (mut passed, mut gated, mut yielded) = (0, 0, 0);
    for seed in 1..8u64 {
        for &rate in &RATES {
            // the slow words read, and written
            for m in [
                copy(300),
                repeat_loop(RPT_K16, &[(b'k', 300)], Move::Copy(1, 1), (0x2800, 0x2000), 0x40),
                repeat_loop(RPT_K16, &[(b'k', 300)], Move::Fill(1, 2), (0, 0x2100), 0x40),
            ] {
                let rules = Rules {
                    wait: true,
                    hold: seed & 1 != 0,
                    yields: seed & 2 != 0,
                    lines: seed & 4 != 0,
                    ..Rules::default()
                };
                let c = twice(&m, rate, rules, seed);
                passed += c.passed;
                gated += c.gated;
                yielded += c.yielded;
            }
        }
    }
    assert!(passed > 200_000, "the pass made {passed} iterations");
    assert!(gated > 100, "the core was held {gated} times");
    assert!(yielded > 100, "the core was wanted back {yielded} times");
}

#[test]
fn a_source_running_into_the_mmrs_is_read_by_the_interpreter_there() {
    // 0x60 is the first word of memory: from 0x90 down, 48 words are memory's and the rest MMRs
    let m = Move::Copy(2, 1);
    for &rate in &RATES {
        let code = repeat_loop(RPT_K16, &[(b'k', 0x80)], m, (0x90, 0x4000), 0x40);
        let c = twice(&code, rate, Rules::default(), 11);
        assert!(c.passed > 1_000 && !c.stopped, "the pass made {} iterations", c.passed);
    }
}

#[test]
fn a_move_with_one_pointer_or_a_circular_one_or_a_raising_bus_is_the_interpreter_s() {
    let copy = |m, at| repeat_loop(RPT_K16, &[(b'k', 700)], m, at, 0x40);
    let same = copy(Move::Same, (0x2800, 0x2A00));
    assert_eq!(twice(&same, (18, 1), Rules::default(), 3).passed, 0);
    for circular in [Some(2), Some(3)] {
        let rules = Rules {
            circular,
            ..Rules::default()
        };
        let c = twice(&copy(Move::Copy(1, 1), (0x1000, 0x1080)), (18, 1), rules, 3);
        assert_eq!(c.passed, 0, "AR{circular:?}");
    }
    let rules = Rules {
        berr: true,
        ..Rules::default()
    };
    assert_eq!(
        twice(&copy(Move::Copy(1, 1), (0x2800, 0x2A00)), (18, 1), rules, 3).passed,
        0
    );
}

#[test]
fn a_word_waited_for_by_an_iteration_that_is_held_is_not_waited_for_twice() {
    // the words from 0x2020 on wait where they are read and are held where they are written, both in one iteration
    let mut gated = 0;
    for seed in 1..8u64 {
        for &rate in &RATES {
            let code = repeat_loop(RPT_K16, &[(b'k', 100)], Move::Copy(1, 1), (0x2010, 0x2030), 0x40);
            let rules = Rules {
                wait: true,
                hold: true,
                read_held: true,
                ..Rules::default()
            };
            gated += twice(&code, rate, rules, seed).gated;
        }
    }
    assert!(gated > 100, "the core was held {gated} times");
}

#[test]
fn a_copy_over_words_already_fetched_is_the_interpreter_s() {
    // onto themselves: the words of the loop that copies, then those of a local loop's body before its repeat; each
    // one the core has fetched is counted
    let at = CODE >> 1;
    let whole_loop = repeat_loop(RPT_K16, &[(b'k', 40)], Move::Copy(1, 1), (at, at), 0x40);
    let mut a = Asm::default();
    a.ins(MOV_BRC0, &[(b'k', 3)], None, &[]);
    for _ in 0..7 {
        a.ins(NOP, &[], None, &[]);
    }
    let body = a.bytes.len() as u32 + 2;
    a.ins(RPTBLOCAL, &[(b'l', 22)], None, &[]);
    for d in [0xA, 0xB] {
        a.ins(MOV_K16_DST, &[(b'K', (CODE + body) >> 1), (b'D', d)], None, &[]);
    }
    for _ in 0..8 {
        a.ins(NOP, &[], None, &[]);
    }
    a.ins(RPT_K16, &[(b'k', 5)], None, &[]);
    Move::Copy(1, 1).put(&mut a);
    a.ins(NOP, &[], None, &[]);
    assert_eq!(a.bytes.len() as u32, body + 23, "the body, its last instruction at 22");
    let back = 0x80 - a.bytes.len() as u32 - 2;
    a.ins(B_L7, &[(b'L', back)], None, &[]);
    for &rate in &RATES {
        for code in [&whole_loop, &a.bytes] {
            let c = twice(code, rate, Rules::default(), 9);
            assert!(!c.stopped && c.fetched > 100, "{} fetched words written", c.fetched);
        }
    }
}

#[test]
fn a_copy_over_code_that_ran_changes_it_as_the_interpreter_sees() {
    // a loop that copies the words at its own end, past what the core has fetched as it copies, and runs them: from
    // four images in turn, each with another mark for MDP67
    const PAD: u32 = 0x100;
    const WORDS: u32 = 0x60;
    let image = |mark: u32, back: u32| {
        let mut a = Asm::default();
        while a.bytes.len() < 0x10 {
            a.ins(NOP, &[], None, &[]);
        }
        a.ins(MOV_MDP67, &[(b'k', mark)], None, &[]);
        let [_, hi, mid, lo] = back.to_be_bytes();
        a.bytes.extend_from_slice(&[0x6A, hi, mid, lo]);
        a.bytes.resize(2 * WORDS as usize, 0x20);
        a.bytes
    };
    let mut a = Asm::default();
    a.ins(MOV_K16_DST, &[(b'K', OTHER), (b'D', 0xA)], None, &[]);
    // the images but the last come back here, AR2 at the next one
    let next = a.here(CODE);
    a.ins(MOV_K16_DST, &[(b'K', (CODE + PAD) >> 1), (b'D', 0xB)], None, &[]);
    a.ins(RPT_K16, &[(b'k', WORDS - 1)], None, &[]);
    Move::Copy(1, 1).put(&mut a);
    while a.bytes.len() < PAD as usize {
        a.ins(NOP, &[], None, &[]);
    }
    a.bytes.extend(image(0x40, CODE));
    let images = [(0x21, next), (0x22, next), (0x23, next), (0x24, CODE)].map(|(m, to)| image(m, to));
    for &rate in &RATES {
        let c = twice_beside(&a.bytes, &images.concat(), rate, Rules::default(), 5);
        assert!(c.passed > 5_000 && !c.stopped, "the pass made {} iterations", c.passed);
        assert!((0x21..=0x24).contains(&c.mark), "the copied code runs: {:#x}", c.mark);
    }
}

#[test]
fn an_access_nothing_answers_stops_a_copy_as_the_bundle() {
    for (from, to, m) in [
        (RAM_END - 100, 0x4000, Move::Copy(1, 1)),
        (0x2000, RAM_END - 100, Move::Copy(1, 1)),
        (0, RAM_END - 100, Move::Fill(1, 1)),
    ] {
        let code = repeat_loop(RPT_K16, &[(b'k', 300)], m, (from, to), 0x40);
        // and with other words held, which these are not
        for hold in [false, true] {
            for seed in 7..15 {
                let c = twice(
                    &code,
                    (18, 1),
                    Rules {
                        hold,
                        ..Rules::default()
                    },
                    seed,
                );
                assert!(c.stopped);
                assert!(c.passed >= 64, "the pass made {} iterations", c.passed);
            }
        }
    }
}

#[test]
fn a_conditional_repeat_is_never_passed() {
    // RPTCC's condition is tested before every iteration (0x10: AC0 != 0, true at every one here)
    let code = repeat_loop(
        RPTCC,
        &[(b'C', 0x10), (b'k', 200)],
        Move::Copy(1, 1),
        (0x2000, 0x4000),
        0x40,
    );
    assert_eq!(twice(&code, (90, 7), Rules::default(), 5).passed, 0);
}
