// SPDX-License-Identifier: MPL-2.0

//! The repeated-NOP wait (`ngfxe_cpu_c55x::nopwait`): a single repeat of a lone `NOP` passed as time leaves the core
//! exactly where interpreting every iteration leaves it: registers (RPTC, the flow bookkeeping's ages), instructions,
//! cycles, the clock and its remainder at whole and fractional rates, tripwires, the instruction cache's counts, and
//! the machine's step (each end crossed, or refused). Each program runs with the wait refused and allowed, compared
//! after every run, with interrupt lines rising and falling between runs (taken inside the repeat, masked by INTM and
//! left pending, behind the pre-2.2 INTM window). A conditional repeat (`RPTCC`) is never passed.

mod support;

use ngfxe_cpu_c55x::{BareBus, BusFault, C55xBus, Config, Lead3, Mode, Regs, Tripwires, int_line};
use ngfxe_emu_core::{IrqInputs, Origin, Processor, RunExit, Time};
use support::{Asm, CODE};

const NOP: &str = "0010000E";
const RETI: &str = "0100100E xxxxx101";
const RPT_K8: &str = "0100110E kkkkkkkk";
const RPT_K16: &str = "0000110E kkkkkkkk kkkkkkkk";
const RPT_CSR: &str = "0100100E xxxxx000";
const RPTCC: &str = "0000000E xCCCCCCC kkkkkkkk";
const MOV_MDP05: &str = "0001011E xxxxxkkk kkkk0001";
const B_L7: &str = "0100101E 0LLLLLLL";
const BSET: [&str; 4] = [
    "0100011E kkkk0001",
    "0100011E kkkk0011",
    "0100011E kkkk0101",
    "0100011E kkkk0111",
];

/// The vectors' page (program bytes `0x010000`–`0x0100FF`).
const VEC_PAGE: u16 = 0x0100;
/// The handlers' base: vector `n`'s at `HANDLERS + n × 0x40`.
const HANDLERS: u32 = 0x01_1000;

/// A bus with the machine's steps over the bare harness (as the run-ahead tests' `Steps`): `step` master ticks each,
/// every step's end crossed but `refuse`'s; the repeated-NOP wait allowed when `nops`.
struct Steps {
    bus: BareBus,
    step: u64,
    now: u64,
    refuse: Option<u64>,
    crossed: u64,
    nops: bool,
    /// The data words written (an interrupt's context save among them).
    writes: u64,
}

impl C55xBus for Steps {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.bus.fetch(addr, buf)
    }
    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        self.bus.read(word, at)
    }
    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        self.writes += 1;
        self.bus.write(word, value, at)
    }
    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        self.bus.io_read(port, at)
    }
    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.bus.io_write(port, value, at)
    }

    fn pass_nops(&mut self) -> bool {
        self.nops
    }
}

impl ngfxe_emu_core::StepCrossing for Steps {
    fn cross_step(&mut self, local: u64) -> Option<u64> {
        let to = local / self.step;
        assert!(to > self.now, "a crossing moves the machine on");
        if self.refuse.is_some_and(|r| self.now <= r && r < to) {
            return None;
        }
        self.crossed += to - self.now;
        self.now = to;
        Some((to + 1) * self.step)
    }

    fn may_cross(&mut self) -> bool {
        self.refuse != Some(self.now)
    }
}

/// A RAM bus holding `code` at [`CODE`], a vector table whose every record points at a handler `NOP; RETI`.
fn bus_with(code: &[u8]) -> BareBus {
    let mut bus = BareBus::new();
    bus.map_ram("ram", 0, 0x2_0000);
    bus.load(CODE, code);
    let mut h = Asm::default();
    h.ins(NOP, &[], None, &[]).ins(RETI, &[], None, &[]);
    for n in 0..32u8 {
        let at = (u32::from(VEC_PAGE) << 8) | (u32::from(n) << 3);
        let target = HANDLERS + u32::from(n) * 0x40;
        bus.load(
            at,
            &[
                0x6A,
                (target >> 16) as u8,
                (target >> 8) as u8,
                target as u8,
                0x20,
                0x20,
                0x20,
                0x20,
            ],
        );
        bus.load(target, &h.bytes);
    }
    bus
}

/// A core on `code` whose interrupts can be taken (both stack pointers written, IVPD = IVPH = [`VEC_PAGE`], every
/// maskable vector enabled), INTM as `intm`, CSR as `csr`, at `num / den` master ticks a cycle.
fn core(intm: bool, csr: u16, (num, den): (u64, u64)) -> Lead3<Steps> {
    let mut c = Lead3::new(Config::lead3());
    c.force_pc(CODE);
    let r = c.regs_mut();
    r.sp = 0x3000;
    r.ssp = 0x3800;
    r.sp_init = true;
    r.ssp_init = true;
    r.ivpd = VEC_PAGE;
    r.ivph = VEC_PAGE;
    r.ier = [0xFFFC, 0x07FF];
    r.csr = csr;
    let _ = c.set_mode(Mode::Intm, intm);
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

/// One program run interpreted and with the wait allowed, through 400 run-ahead runs of random lengths (90-tick steps,
/// step `refuse` refused; a line rising or falling between runs when `lines`), compared after each run. Returns the
/// iterations the wait passed and the data words written (the interrupts' context saves).
fn twice(
    code: &[u8],
    intm: bool,
    csr: u16,
    rate: (u64, u64),
    lines: bool,
    refuse: Option<u64>,
    seed: u64,
) -> (u64, u64) {
    let mut a = core(intm, csr, rate);
    let mut b = core(intm, csr, rate);
    let steps = |nops| Steps {
        bus: bus_with(code),
        step: 90,
        now: 0,
        refuse,
        crossed: 0,
        nops,
        writes: 0,
    };
    let (mut ab, mut bb) = (steps(false), steps(true));
    let mut rng = Rng(seed | 1);
    let mut limit = 0u64;
    for i in 0..400 {
        limit += 1 + rng.next() % 4_000;
        // the end of the step the machine stands at
        let edge = Time((ab.now + 1) * 90);
        let ea = a.run_ahead(&mut ab, Time(limit), edge);
        let eb = b.run_ahead(&mut bb, Time(limit), edge);
        assert_eq!(ea, eb, "run {i}");
        assert_eq!(whole(&a), whole(&b), "run {i} to {limit}");
        assert_eq!(
            (ab.now, ab.crossed, ab.writes),
            (bb.now, bb.crossed, bb.writes),
            "run {i}: the machine's step, the words written"
        );
        assert!(matches!(ea, RunExit::Limit), "run {i}: {ea:?} {:?}", a.stopped());
        // a refusal holds for the run that met it: the machine's next step crosses
        if refuse.is_some_and(|r| ab.now >= r) {
            (ab.refuse, bb.refuse) = (None, None);
        }
        // the machine stands at the step the run ended in; the next run starts there
        limit = limit.max(a.local().0);
        if lines && rng.next().is_multiple_of(3) {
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
    (b.nop_waits().iterations, bb.writes)
}

/// `RPT` (`rpt`, with its fields) of a `NOP`, a bundle that changes MDP05, then `B` back to the start; a `BSET INTM`
/// first when `window` (the pre-2.2 INTM window open over the repeat's first iterations).
fn repeat_loop(rpt: &str, fields: &[(u8, u32)], window: bool) -> Vec<u8> {
    let mut a = Asm::default();
    if window {
        let c = Lead3::<BareBus>::new(Config::lead3());
        let (reg, bit) = match ngfxe_cpu_c55x::status::place(c.config().status, Mode::Intm) {
            ngfxe_cpu_c55x::Place::At { reg, bit } => (reg, bit),
            ngfxe_cpu_c55x::Place::Fixed(_) => panic!("INTM has no place"),
        };
        a.ins(BSET[usize::from(reg)], &[(b'k', u32::from(bit))], None, &[]);
    }
    a.ins(rpt, fields, None, &[]);
    a.ins(NOP, &[], None, &[]);
    a.ins(MOV_MDP05, &[(b'k', 0x40)], None, &[]);
    let back = (CODE + 0x80 - a.here(CODE) - 2) & 0x7F;
    a.ins(B_L7, &[(b'L', back)], None, &[]);
    a.bytes
}

const RATES: [(u64, u64); 3] = [(18, 1), (90, 7), (13, 3)];

#[test]
fn a_repeated_nop_passes_as_the_interpreter_runs_it() {
    let mut passed = 0;
    for (i, &rate) in RATES.iter().enumerate() {
        for k in [0u32, 1, 2, 3, 7, 100, 255] {
            let code = repeat_loop(RPT_K8, &[(b'k', k)], false);
            passed += twice(&code, false, 0, rate, false, None, 0x9E37 + u64::from(k) + i as u64).0;
        }
        let code = repeat_loop(RPT_K16, &[(b'k', 1_860)], false);
        passed += twice(&code, false, 0, rate, false, None, 0x51ED + i as u64).0;
        let code = repeat_loop(RPT_CSR, &[], false);
        passed += twice(&code, false, 1_860, rate, false, None, 0xC0FE + i as u64).0;
    }
    assert!(passed > 100_000, "the wait passed {passed} iterations");
}

#[test]
fn a_repeated_nop_passes_with_a_step_the_machine_will_not_cross() {
    for refuse in [0u64, 3, 40, 200] {
        for &rate in &RATES {
            let code = repeat_loop(RPT_K16, &[(b'k', 1_860)], false);
            twice(&code, false, 0, rate, false, Some(refuse), refuse + 7);
        }
    }
}

#[test]
fn interrupts_inside_a_repeated_nop_are_taken_where_the_interpreter_takes_them() {
    let (mut passed, mut saved) = (0, 0);
    for seed in 1..12u64 {
        for &rate in &RATES {
            // taken (INTM clear), and masked and left pending (INTM set: no context saved)
            for intm in [false, true] {
                let code = repeat_loop(RPT_K16, &[(b'k', 1_860)], false);
                let (p, w) = twice(&code, intm, 0, rate, true, None, seed);
                let code = repeat_loop(RPT_K8, &[(b'k', 200)], true);
                let (q, v) = twice(&code, intm, 0, rate, true, Some(seed * 17), seed);
                passed += p + q;
                if intm {
                    assert_eq!(w, 0, "INTM set: no interrupt taken");
                } else {
                    saved += w + v;
                }
            }
        }
    }
    assert!(passed > 100_000, "the wait passed {passed} iterations");
    assert!(saved > 1_000, "the interrupts' context saves: {saved} words");
}

#[test]
fn a_conditional_repeat_is_never_passed() {
    // RPTCC's condition is tested before every iteration: the wait leaves it to the interpreter (condition 0x00:
    // AC0 == 0, true at every iteration here)
    let code = repeat_loop(RPTCC, &[(b'C', 0x00), (b'k', 200)], false);
    assert_eq!(twice(&code, false, 0, (90, 7), true, None, 5).0, 0);
}
