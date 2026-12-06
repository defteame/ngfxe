// SPDX-License-Identifier: MPL-2.0

//! The memory's side of the cost model. A bus's wait states ([`C55xBus::fetch_wait`] for a bundle's program bytes,
//! [`C55xBus::take_wait`] for its data accesses) become whole cycles of the core at its rate. A single repeat's
//! repetitions and a local loop's body fetch nothing after their first fetch. A bus without waits (the bare harness)
//! adds nothing to the cost model's cycles. The debugger's accesses wait for nobody.

mod support;

use ngfxe_cpu_c55x::{BareBus, BusFault, C55xBus, Clock, Config, Lead3, Mode, int_line};
use ngfxe_emu_core::{Origin, Processor};
use support::{Asm, CODE, core_with, run};

const NOP: &str = "0010000E";
const RPT_K8: &str = "0100110E kkkkkkkk";
const RPTB: &str = "0000111E llllllll llllllll";
const RPTBLOCAL: &str = "0100101E 1lllllll";
const MOV_BRC0: &str = "0001011E kkkkkkkk kkkk1001";
const MOV_SMEM_DST: &str = "1010DDDD MMMMMMMM";

/// Where the slow memory starts: `core_with`'s second RAM, program byte `0x800000` (data word `0x400000`).
const SLOW: u32 = 0x80_0000;
/// Master ticks a 16-bit access to it waits: two cycles at the core's default rate (18 ticks a cycle).
const PER_HALF: u64 = 36;

/// A bus whose memory from [`SLOW`] up waits [`PER_HALF`] ticks a 16-bit fetch or read, and a write when
/// `writes_wait` (counted in `writes`).
struct Slow {
    inner: BareBus,
    wait: u64,
    writes_wait: bool,
    writes: u64,
    /// The fetches the cost model told the bus of ([`C55xBus::fetched`]), in order.
    told: Vec<(u32, u32)>,
}

impl C55xBus for Slow {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.inner.fetch(addr, buf)
    }
    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        if word << 1 >= SLOW {
            self.wait += PER_HALF;
        }
        self.inner.read(word, at)
    }
    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        if self.writes_wait && word << 1 >= SLOW {
            self.wait += PER_HALF;
            self.writes += 1;
        }
        self.inner.write(word, value, at)
    }
    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        self.inner.io_read(port, at)
    }
    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.inner.io_write(port, value, at)
    }
    fn fetch_wait(&mut self, addr: u32, len: u32) -> u64 {
        if addr >= SLOW {
            PER_HALF * u64::from(len.div_ceil(2))
        } else {
            0
        }
    }
    fn take_wait(&mut self) -> u64 {
        core::mem::take(&mut self.wait)
    }
    fn fetched(&mut self, addr: u32, len: u32) {
        self.told.push((addr, len));
    }
}

impl ngfxe_emu_core::StepCrossing for Slow {}

/// `code` loaded at `at` on a core in the firmware's configuration, over the slow bus or the plain one.
fn cores(code: &[u8], at: u32) -> ((Lead3<Slow>, Slow), (Lead3<BareBus>, BareBus)) {
    let (_, mut bare) = core_with(Config::lead3(), &[]);
    bare.load(at, code);
    let slow = Slow {
        inner: bare.clone(),
        wait: 0,
        writes_wait: false,
        writes: 0,
        told: Vec::new(),
    };
    let mut a: Lead3<Slow> = Lead3::new(Config::lead3());
    a.force_pc(at);
    let mut b: Lead3<BareBus> = Lead3::new(Config::lead3());
    b.force_pc(at);
    ((a, slow), (b, bare))
}

fn steps<B: C55xBus>(c: &mut Lead3<B>, bus: &mut B, n: usize) {
    for i in 0..n {
        let s = c.step(bus);
        assert_eq!(s, ngfxe_cpu_c55x::Step::Ran, "bundle {i}: {:?}", c.stopped());
    }
}

#[test]
fn a_wait_is_whole_cycles_at_the_core_rate() {
    let mut c = Clock::DEFAULT; // 18 ticks a cycle
    assert_eq!(c.cycles_of(0), 0);
    assert_eq!(c.cycles_of(1), 1);
    assert_eq!(c.cycles_of(36), 2);
    assert_eq!(c.cycles_of(37), 3);
    c.num = 12; // 195 MHz at 2.34 GHz
    assert_eq!(c.cycles_of(270), 23, "270 ticks (115 ns) are 22.5 cycles, rounded up");
    c.num = 180; // 13 MHz
    assert_eq!(c.cycles_of(270), 2);
    // 27 ticks every 2 cycles (13.5 a cycle): 27 ticks are 2 cycles exactly, 28 are 3 (rounded up)
    (c.num, c.den) = (27, 2);
    assert_eq!(c.cycles_of(27), 2);
    assert_eq!(c.cycles_of(28), 3);
}

/// The clock's 64-bit paths (no 128-bit division at every bundle) give the 128-bit formulas' numbers: at the rates the
/// machine sets, with a denominator, and where the product or the dividend leaves 64 bits.
#[test]
fn the_clock_arithmetic_is_the_128_bit_formulas() {
    let advance = |c: &Clock, cycles: u64| -> (u64, u64) {
        let t = u128::from(cycles) * u128::from(c.num) + u128::from(c.frac);
        let den = u128::from(c.den.max(1));
        (
            c.local.saturating_add(u64::try_from(t / den).unwrap_or(u64::MAX)),
            u64::try_from(t % den).unwrap_or(0),
        )
    };
    let cycles_of = |c: &Clock, ticks: u64| -> u64 {
        if ticks == 0 {
            return 0;
        }
        let t = u128::from(ticks) * u128::from(c.den.max(1));
        u64::try_from(t.div_ceil(u128::from(c.num.max(1)))).unwrap_or(u64::MAX)
    };
    let rates = [
        (18, 1),
        (12, 1),
        (180, 1),
        (27, 2),
        (0, 0),
        (1, 0),
        (u64::MAX, 3),
        (7, u64::MAX),
        (u64::MAX, u64::MAX),
    ];
    let counts = [
        0,
        1,
        2,
        17,
        18,
        1 << 20,
        u64::from(u32::MAX),
        u64::MAX / 18,
        u64::MAX / 2,
        u64::MAX - 1,
        u64::MAX,
    ];
    for (num, den) in rates {
        for local in [0, 1 << 40, u64::MAX - 5] {
            for frac in [0, 1, den.saturating_sub(1)] {
                let c0 = Clock {
                    num,
                    den,
                    local,
                    frac: if den <= 1 { 0 } else { frac },
                };
                for &n in &counts {
                    let mut c = c0;
                    c.advance(n);
                    assert_eq!(
                        (c.local, c.frac),
                        advance(&c0, n),
                        "advance({n}) at {num}/{den}, {local}+{frac}"
                    );
                    assert_eq!(c0.cycles_of(n), cycles_of(&c0, n), "cycles_of({n}) at {num}/{den}");
                }
            }
        }
    }
}

#[test]
fn a_straight_line_from_slow_memory_waits_per_16_bits_fetched() {
    let mut a = Asm::default();
    for _ in 0..4 {
        a.ins(NOP, &[], None, &[]);
    }
    let ((mut s, mut sb), (mut p, mut pb)) = cores(&a.bytes, SLOW);
    steps(&mut s, &mut sb, 4);
    steps(&mut p, &mut pb, 4);
    // each one-byte NOP fetches one 16-bit word: 2 cycles of wait on the 1 of the NOP
    assert_eq!(p.cycles(), 4);
    assert_eq!(s.cycles(), 4 * 3);
    assert_eq!(s.clock().local, s.cycles() * 18);
}

#[test]
fn code_from_fast_memory_waits_nothing_and_a_bus_without_waits_costs_what_it_did() {
    let mut a = Asm::default();
    for _ in 0..4 {
        a.ins(NOP, &[], None, &[]);
    }
    let ((mut s, mut sb), (mut p, mut pb)) = cores(&a.bytes, CODE);
    steps(&mut s, &mut sb, 4);
    steps(&mut p, &mut pb, 4);
    assert_eq!((s.cycles(), p.cycles()), (4, 4));
    // and on the harness every test uses
    let (mut c, mut bus) = core_with(Config::lead3(), &a.bytes);
    run(&mut c, &mut bus, 4);
    assert_eq!(c.cycles(), 4);
}

#[test]
fn a_data_read_of_slow_memory_waits_once() {
    // MOV *AR1, AC0 with MDP05 = 40h: data word 0x400100 (program byte 0x800200), slow; the code at CODE, fast
    let mut a = Asm::default();
    a.ins(MOV_SMEM_DST, &[(b'M', (1 << 5) | 1), (b'D', 0)], None, &[]);
    a.ins(MOV_SMEM_DST, &[(b'M', (1 << 5) | 1), (b'D', 0)], None, &[]);
    let ((mut s, mut sb), (mut p, mut pb)) = cores(&a.bytes, CODE);
    for r in [s.regs_mut(), p.regs_mut()] {
        r.ar[1] = 0x0100;
        r.mdp05 = 0x40;
    }
    steps(&mut s, &mut sb, 2);
    steps(&mut p, &mut pb, 2);
    assert_eq!(p.cycles(), 2);
    assert_eq!(s.cycles(), 2 * (1 + 2));
}

#[test]
fn a_single_repeat_fetches_its_instruction_once() {
    // RPT #3; NOP -- the NOP runs four times and is fetched once
    let mut a = Asm::default();
    a.ins(RPT_K8, &[(b'k', 3)], None, &[]);
    a.ins(NOP, &[], None, &[]);
    let ((mut s, mut sb), (mut p, mut pb)) = cores(&a.bytes, SLOW);
    steps(&mut s, &mut sb, 5);
    steps(&mut p, &mut pb, 5);
    let fetched = 2 + 2; // RPT's two bytes, the NOP's one: a 16-bit word each, 2 cycles each
    assert_eq!(s.cycles() - p.cycles(), fetched);
    assert_eq!(s.regs().pc, SLOW + 3);
}

/// The fetches the cost model counts are told to the bus, by the machine's state, not by the pre-decode cache's misses:
/// each bundle fetched from memory that waits (its bytes at once), a single repeat's instruction once for all its
/// repetitions, and nothing from memory that does not wait.
#[test]
fn the_fetches_the_cost_model_counts_are_told_to_the_bus() {
    // NOP; NOP; RPT #3; NOP -- run twice from the slow memory (the second time every bundle pre-decoded)
    let mut a = Asm::default();
    a.ins(NOP, &[], None, &[]);
    a.ins(NOP, &[], None, &[]);
    a.ins(RPT_K8, &[(b'k', 3)], None, &[]);
    a.ins(NOP, &[], None, &[]);
    let ((mut s, mut sb), _) = cores(&a.bytes, SLOW);
    let once = [(SLOW, 1), (SLOW + 1, 1), (SLOW + 2, 2), (SLOW + 4, 1)];
    steps(&mut s, &mut sb, 7);
    assert_eq!(
        sb.told, once,
        "each fetch once, the repeated NOP once for its four runs"
    );
    s.force_pc(SLOW);
    steps(&mut s, &mut sb, 7);
    assert_eq!(
        sb.told.len(),
        8,
        "the pre-decoded bundles told again as they run: {:?}",
        sb.told
    );
    assert_eq!(sb.told[4..], once);
    // memory that does not wait: nothing told
    let ((mut f, mut fb), _) = cores(&a.bytes, CODE);
    steps(&mut f, &mut fb, 7);
    assert!(fb.told.is_empty(), "{:?}", fb.told);
}

/// `MOV #k, BRC0; <loop> body: NOP; NOP; NOP` with the loop `RPTB` or `RPTBLOCAL`, the body's last NOP its end: the
/// wait cycles past the plain core's, after the loop has run `k + 1` times.
fn loop_waits(local: bool, k: u32) -> u64 {
    let mut a = Asm::default();
    a.ins(MOV_BRC0, &[(b'k', k)], None, &[]);
    if local {
        a.ins(RPTBLOCAL, &[(b'l', 2)], None, &[]);
    } else {
        a.ins(RPTB, &[(b'l', 2)], None, &[]);
    }
    for _ in 0..3 {
        a.ins(NOP, &[], None, &[]);
    }
    let end = a.here(SLOW);
    a.ins(NOP, &[], None, &[]);
    let ((mut s, mut sb), (mut p, mut pb)) = cores(&a.bytes, SLOW);
    let n = 2 + 3 * (k as usize + 1);
    steps(&mut s, &mut sb, n);
    steps(&mut p, &mut pb, n);
    assert_eq!(s.regs().pc, end, "local {local}, k {k}");
    assert_eq!(p.regs().pc, end);
    s.cycles() - p.cycles()
}

#[test]
fn a_local_loop_fetches_its_body_once_and_a_block_repeat_every_time() {
    // the block repeat fetches its body's three NOPs every iteration
    let (b1, b5) = (loop_waits(false, 0), loop_waits(false, 4));
    assert_eq!(b5 - b1, 4 * 3 * 2, "four more iterations of three one-word fetches");
    // the local loop's body enters the queue once: its waits do not grow with its count
    let (l1, l5) = (loop_waits(true, 0), loop_waits(true, 4));
    assert_eq!(l1, l5);
    assert!(l5 < b5);
}

/// A local loop's body enters the queue once, when the loop starts: its bytes are one fetch, charged to the
/// `RPTBLOCAL` bundle (`[RSA, the end of the bundle at REA)`), and its bundles then fetch nothing, whatever the count.
#[test]
fn a_local_loops_body_is_one_fetch_when_the_loop_starts() {
    // MOV #k, BRC0 (3 bytes: two 16-bit words, 4 cycles of wait); RPTBLOCAL (2 bytes: one word, 2 cycles) and its body
    // of three one-byte NOPs, fetched as one range of 3 bytes (two words, 4 cycles)
    for k in [0, 4] {
        assert_eq!(loop_waits(true, k), 4 + 2 + 4, "k {k}");
    }
    // the block repeat fetches its body's bundles one by one: RPTB's 3 bytes (4 cycles), a word a NOP
    assert_eq!(loop_waits(false, 0), 4 + 4 + 3 * 2);
}

/// A local loop at level 1, inside a block repeat at level 0: its body enters the queue once when it starts, as at
/// level 0 (the queue holds the outermost local level).
#[test]
fn a_level_1_local_loops_body_is_one_fetch_when_it_starts() {
    // MOV #0, BRC0; RPTB over [RPTBLOCAL over [NOP; NOP; NOP]; NOP], BRS1 = 0: each loop once
    let mut a = Asm::default();
    a.ins(MOV_BRC0, &[(b'k', 0)], None, &[]);
    a.ins(RPTB, &[(b'l', 5)], None, &[]);
    a.ins(RPTBLOCAL, &[(b'l', 2)], None, &[]);
    for _ in 0..4 {
        a.ins(NOP, &[], None, &[]);
    }
    let end = a.here(SLOW);
    a.ins(NOP, &[], None, &[]);
    let ((mut s, mut sb), (mut p, mut pb)) = cores(&a.bytes, SLOW);
    s.regs_mut().brs1 = 0;
    p.regs_mut().brs1 = 0;
    let n = 3 + 4;
    steps(&mut s, &mut sb, n);
    steps(&mut p, &mut pb, n);
    assert_eq!((s.regs().pc, p.regs().pc), (end, end));
    // MOV #0, BRC0 (4 cycles); RPTB (3 bytes, 4); RPTBLOCAL's word (2) and its body of 3 bytes as one fetch (4); the
    // queue then empty, level 0's last NOP fetched (2)
    assert_eq!(s.cycles() - p.cycles(), 4 + 4 + 2 + 4 + 2);
}

/// A single repeat inside a running local loop fetches nothing more: its instruction is in the queue already.
#[test]
fn a_single_repeat_inside_a_local_loop_fetches_nothing_more() {
    // MOV #0, BRC0; RPTBLOCAL over [RPT #3; NOP; NOP], the repeated NOP run four times and the loop once
    let mut a = Asm::default();
    a.ins(MOV_BRC0, &[(b'k', 0)], None, &[]);
    a.ins(RPTBLOCAL, &[(b'l', 3)], None, &[]);
    a.ins(RPT_K8, &[(b'k', 3)], None, &[]);
    a.ins(NOP, &[], None, &[]);
    a.ins(NOP, &[], None, &[]);
    let end = a.here(SLOW);
    a.ins(NOP, &[], None, &[]);
    let ((mut s, mut sb), (mut p, mut pb)) = cores(&a.bytes, SLOW);
    let n = 3 + 4 + 1;
    steps(&mut s, &mut sb, n);
    steps(&mut p, &mut pb, n);
    assert_eq!((s.regs().pc, p.regs().pc), (end, end));
    // MOV #0, BRC0 (4 cycles); RPTBLOCAL's word (2) and its body of 4 bytes as one fetch (two words, 4); nothing more
    assert_eq!(s.cycles() - p.cycles(), 4 + 2 + 4);
}

/// An interrupt's entry waits for its context save's writes to a slow stack.
#[test]
fn an_interrupts_entry_waits_for_its_context_save() {
    const RETI: &str = "0100100E xxxxx101";
    let mut a = Asm::default();
    a.ins(NOP, &[], None, &[]);
    let ((mut s, mut sb), (mut p, mut pb)) = cores(&a.bytes, CODE);
    sb.writes_wait = true;
    // the vectors at 010000h (IVPD = IVPH = 0100h), each a branch to its handler -- NOP; RETI -- in fast memory; both
    // stacks in slow memory (SPH = 40h: data words 403000h and 403800h)
    let mut h = Asm::default();
    h.ins(NOP, &[], None, &[]);
    h.ins(RETI, &[], None, &[]);
    for n in 0..32u32 {
        let target = 0x01_1000 + n * 0x40;
        let rec = [
            0x6A,
            (target >> 16) as u8,
            (target >> 8) as u8,
            target as u8,
            0x20,
            0x20,
            0x20,
            0x20,
        ];
        sb.inner.load(0x01_0000 | n << 3, &rec);
        sb.inner.load(target, &h.bytes);
        pb.load(0x01_0000 | n << 3, &rec);
        pb.load(target, &h.bytes);
    }
    for c in [s.regs_mut(), p.regs_mut()] {
        (c.sp, c.ssp, c.sph, c.sp_init, c.ssp_init) = (0x3000, 0x3800, 0x40, true, true);
        (c.ivpd, c.ivph) = (0x0100, 0x0100);
        c.ier = [0xFFFC, 0x07FF];
    }
    let _ = s.set_mode(Mode::Intm, false);
    let _ = p.set_mode(Mode::Intm, false);
    s.set_irq_inputs(int_line(5).unwrap());
    p.set_irq_inputs(int_line(5).unwrap());
    steps(&mut s, &mut sb, 1);
    steps(&mut p, &mut pb, 1);
    let v5 = 0x01_1000 + 5 * 0x40;
    assert_eq!(
        (s.regs().pc, p.regs().pc),
        (v5 + 1, v5 + 1),
        "the entry, then the handler's NOP"
    );
    assert!(sb.writes > 0, "the context save wrote the slow stack");
    // each word written waits 36 ticks, 2 cycles at 18 ticks a cycle; the handler's NOP is in fast memory
    assert_eq!(s.cycles() - p.cycles(), 2 * sb.writes);
}

#[test]
fn the_debuggers_accesses_wait_for_nobody() {
    let mut a = Asm::default();
    a.ins(NOP, &[], None, &[]);
    let ((mut s, mut sb), _) = cores(&a.bytes, CODE);
    let _ = s.peek(&mut sb, 0x40_0100).unwrap();
    s.poke(&mut sb, 0x40_0101, 7).unwrap();
    steps(&mut s, &mut sb, 1);
    assert_eq!(s.cycles(), 1, "the peek's wait is not the NOP's");
}
