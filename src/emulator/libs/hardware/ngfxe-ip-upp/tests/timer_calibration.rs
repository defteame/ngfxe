// SPDX-License-Identifier: MPL-2.0

//! The firmware's delay-loop calibration (flash `0x0134C194..0x0134C1F0`, transcribed instruction for instruction),
//! leg A: run through the device bracket against the model and three broken timers, each asserted on its own symptom.
//! ZERO reads 0 everywhere (K = 1, no hang); LATCH latches MTPLR but MTPCR never counts (hangs in loop 1); FROZEN holds
//! MTPCR at its reload (hangs in loop 2). The band comes from the declared rate and cost model alone.
//!
//! Leg B, the real routine on the assembled machine, boots a firmware image: it is a trial
//! (`tests/tests/assembled_firmware.rs`), not a model test.

mod support;

use ngfxe_device_bench::Bench;
use ngfxe_emu_bus::Device;
use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};
use ngfxe_ip_upp::ctsi::{self, Ctsi};
use support::bench;

/// The machine's tick rate \[S\] (26 MHz on every registered UPP board).
const CAL_MACHINE_HZ: u64 = 26_000_000;
/// The CTSI timer input rate \[S\].
const CAL_TIMER_INPUT_HZ: u32 = ctsi::TIMER_INPUT_HZ_DEFAULT;
/// Machine ticks per guest instruction: one `ctx.now++` per step \[S\].
const CAL_CPI: u64 = 1;
/// Machine ticks per input edge: 26,000,000 / 32,768 = 793.
const CAL_TICKS_PER_EDGE: u64 = CAL_MACHINE_HZ / CAL_TIMER_INPUT_HZ as u64;
/// The prescaler the firmware's `wos_upp.c` writes \[C\].
const CAL_PLR: u32 = ctsi::PRESCALER_9F as u32;
/// Input edges loop 2 must consume: 0x9F - 0x4F = 80.
const CAL_EDGES_LOOP2: u64 = (CAL_PLR - (CAL_PLR >> 1)) as u64;
/// Leg A's declared cost model, in guest instructions.
const CAL_I_READ: u64 = 8;
const CAL_I_DELAY31: u64 = 56;
const CAL_I_DELAY0: u64 = 16;
/// A loop that runs longer than this has hung.
const CAL_HANG_BUDGET: u32 = 2_000_000;
/// A value the prescale counter can never answer.
const CAL_SPILLED_R3: u32 = 0x1234_ABCD;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Flavour {
    Live,
    Zero,
    Latch,
    Frozen,
}

/// The three broken timers, as real devices behind the same bracket.
struct Broken {
    mode: Flavour,
    mtplr: u16,
    reads: u64,
    writes: u64,
}

impl Device for Broken {
    const FIDELITY: Fidelity = Fidelity {
        device: "ctsi-broken",
        rung: Rung::L0,
        target: Rung::L0,
    };

    fn read(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.reads += 1;
        match self.mode {
            Flavour::Zero | Flavour::Live => 0,
            Flavour::Latch => {
                if a.off == ctsi::MTPLR {
                    u32::from(self.mtplr)
                } else {
                    0
                }
            }
            Flavour::Frozen => {
                if a.off == ctsi::MTPLR || a.off == ctsi::MTPCR {
                    u32::from(self.mtplr)
                } else {
                    0
                }
            }
        }
    }

    fn write(&mut self, a: &Access, v: u32, _: &mut Effects) {
        self.writes += 1;
        if self.mode != Flavour::Zero && a.off == ctsi::MTPLR {
            self.mtplr = v as u16;
        }
    }

    fn peek(&self, _: u32, _: Width) -> Option<u32> {
        None
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {}
}

enum Timer {
    Live(Box<Ctsi>),
    Broken(Broken),
}

struct CalFix {
    bench: Bench,
    timer: Timer,
}

impl CalFix {
    fn new(flavour: Flavour) -> CalFix {
        let timer = if flavour == Flavour::Live {
            let mut c = Ctsi::new();
            c.set_clock(CAL_MACHINE_HZ, CAL_TIMER_INPUT_HZ).unwrap();
            assert_eq!(u64::from(c.input_period), CAL_TICKS_PER_EDGE);
            Timer::Live(Box::new(c))
        } else {
            Timer::Broken(Broken {
                mode: flavour,
                mtplr: 0,
                reads: 0,
                writes: 0,
            })
        };
        CalFix {
            // loop 1's test, a real call site
            bench: bench("timer-calibration").masked().origin(0x0134_C1AA, 0x0134_C194, 0),
            timer,
        }
    }

    fn rd(&mut self, off: u32) -> u16 {
        (match &mut self.timer {
            Timer::Live(c) => self.bench.rd16(c.as_mut(), off),
            Timer::Broken(b) => self.bench.rd16(b, off),
        }) as u16
    }

    fn wr(&mut self, off: u32, v: u16) {
        match &mut self.timer {
            Timer::Live(c) => self.bench.wr16(c.as_mut(), off, u32::from(v)),
            Timer::Broken(b) => self.bench.wr16(b, off, u32::from(v)),
        }
    }

    fn live(&self) -> &Ctsi {
        match &self.timer {
            Timer::Live(c) => c,
            Timer::Broken(_) => panic!("not the live model"),
        }
    }
}

#[derive(Default, Debug)]
struct GtCal {
    plr: u32,
    half: u32,
    n_loop1: u32,
    n_loop2: u32,
    n_loop3: u32,
    s_final: u32,
    k: u32,
    hung_loop1: bool,
    hung_loop2: bool,
    ticks: u64,
}

fn burn(f: &mut CalFix, n: u64) {
    f.bench.cx.now += n * CAL_CPI;
}

fn cal_rd(f: &mut CalFix, off: u32) -> u16 {
    burn(f, CAL_I_READ);
    f.rd(off)
}

/// flash `0x0134C1A4 .. 0x0134C1EE`, instruction for instruction.
fn cal_run(f: &mut CalFix, spilled_r3: u32) -> GtCal {
    let t_start = f.bench.cx.now;
    let mut c = GtCal {
        k: 0x20,
        ..GtCal::default()
    };
    c.plr = u32::from(cal_rd(f, ctsi::MTPLR));
    while cal_rd(f, ctsi::MTPCR) != c.plr as u16 {
        c.n_loop1 += 1;
        if c.n_loop1 >= CAL_HANG_BUDGET {
            c.hung_loop1 = true;
            c.ticks = f.bench.cx.now - t_start;
            return c;
        }
    }
    c.half = c.plr >> 1;
    while cal_rd(f, ctsi::MTPCR) > c.half as u16 {
        c.n_loop2 += 1;
        burn(f, CAL_I_DELAY31);
        if c.n_loop2 >= CAL_HANG_BUDGET {
            c.hung_loop2 = true;
            c.ticks = f.bench.cx.now - t_start;
            return c;
        }
    }
    let mut s = spilled_r3;
    c.n_loop3 = 0;
    while c.n_loop3 < c.n_loop2 {
        burn(f, CAL_I_DELAY0);
        s = u32::from(cal_rd(f, ctsi::MTPCR));
        c.n_loop3 += 1;
    }
    c.s_final = s;
    // __rt_udiv by zero answers 0
    c.k = ((c.n_loop2 << 5) + s).checked_div(s).unwrap_or(0);
    c.ticks = f.bench.cx.now - t_start;
    c
}

struct Band {
    n2_lo: u64,
    n2_hi: u64,
    k_lo: u32,
    k_hi: u32,
}

/// The band, from the declared parameters alone.
fn band() -> Band {
    let ticks2 = CAL_EDGES_LOOP2 * CAL_TICKS_PER_EDGE;
    let cost2 = (CAL_I_READ + CAL_I_DELAY31) * CAL_CPI;
    let n2_pred = ticks2 / cost2;
    let n2_lo = n2_pred * 3 / 4;
    let n2_hi = n2_pred * 5 / 4;
    Band {
        n2_lo,
        n2_hi,
        k_lo: ((n2_lo * 32 + 1) / u64::from(CAL_PLR)) as u32,
        k_hi: (n2_hi * 32 + 1) as u32,
    }
}

/// One flavour's run: the fixture, the MTPLR ← 0x9F the firmware's `wos_upp.c` writes, the routine.
fn run_flavour(flavour: Flavour) -> (CalFix, GtCal) {
    let mut f = CalFix::new(flavour);
    f.wr(ctsi::MTPLR, CAL_PLR as u16);
    let c = cal_run(&mut f, CAL_SPILLED_R3);
    (f, c)
}

#[test]
fn calibration_leg_a() {
    let b = band();
    // the band's own numbers, as recorded
    assert_eq!(CAL_TICKS_PER_EDGE, 793);
    assert_eq!(CAL_EDGES_LOOP2, 80);
    assert_eq!((b.n2_lo, b.n2_hi, b.k_lo, b.k_hi), (743, 1238, 149, 39617));

    let (lf, live) = run_flavour(Flavour::Live);
    let (_, zero) = run_flavour(Flavour::Zero);
    let (latch_fix, latch) = run_flavour(Flavour::Latch);
    let (_, frozen) = run_flavour(Flavour::Frozen);

    // 1. the live model: the acceptance itself
    assert!(
        !live.hung_loop1 && !live.hung_loop2,
        "the calibration did not terminate against the live model"
    );
    assert_eq!(live.plr, CAL_PLR);
    assert_eq!(live.half, CAL_PLR >> 1);
    assert!(live.n_loop1 > 1, "loop 1 left after <= 1 iteration");
    assert!(live.n_loop2 > 1, "loop 2 left after <= 1 iteration");
    assert!(
        u64::from(live.n_loop1) <= u64::from(ctsi::DIVIDE_9F) * (CAL_TICKS_PER_EDGE / CAL_I_READ + 1),
        "loop 1 waited longer than one whole prescale period"
    );
    assert_eq!(live.n_loop3, live.n_loop2);
    assert!(live.s_final >= 1);
    assert!(live.s_final <= CAL_PLR);
    assert_ne!(live.s_final, CAL_SPILLED_R3);
    assert!(
        u64::from(live.n_loop2) >= b.n2_lo && u64::from(live.n_loop2) <= b.n2_hi,
        "loop 2's iteration count is outside the predicted band"
    );
    assert_ne!(live.k, 0, "K = 0 -- the divisor was zero");
    assert_ne!(live.k, 1, "K = 1 -- the all-zero model");
    assert_ne!(live.k, 0x20, "K = 0x20 -- the pre-seed survived");
    assert!(live.k >= b.k_lo && live.k <= b.k_hi, "K is outside [K_lo, K_hi]");
    assert!(b.k_lo > 0x20, "the band no longer excludes the degenerate answers");
    assert!(b.k_hi > b.k_lo);
    let c = lf.live();
    assert!(c.n_input_edges > 0);
    assert!(c.n_mtcr_incs >= 1);
    assert_eq!(c.n_input_edges, live.ticks / CAL_TICKS_PER_EDGE);

    // 2. regression 1, all-zero: it does not hang
    assert!(!zero.hung_loop1 && !zero.hung_loop2);
    assert_eq!(zero.plr, 0);
    assert_eq!((zero.n_loop1, zero.n_loop2, zero.n_loop3), (0, 0, 0));
    assert_eq!(zero.s_final, CAL_SPILLED_R3);
    assert_eq!(zero.k, 1, "the all-zero model stores K = __rt_udiv(S,S) = 1");
    assert!(zero.k < b.k_lo);
    assert_ne!(zero.k, live.k, "THE DISCRIMINATOR");

    // 3. regression 2, latch +0x0114 only: hangs in loop 1
    assert!(latch.hung_loop1);
    assert!(!latch.hung_loop2);
    assert_eq!(latch.plr, CAL_PLR);
    assert_eq!(latch.n_loop1, CAL_HANG_BUDGET);
    assert_eq!((latch.n_loop2, latch.n_loop3), (0, 0));
    assert_eq!(latch.k, 0x20, "the pre-seed stays in RAM");
    assert_ne!(latch.k, live.k);
    if let Timer::Broken(bk) = &latch_fix.timer {
        assert_eq!(bk.writes, 1);
        assert_eq!(bk.reads, 1 + u64::from(CAL_HANG_BUDGET));
    }

    // 4. regression 3, a constant non-zero +0x0112: hangs in loop 2
    assert!(frozen.hung_loop2);
    assert!(!frozen.hung_loop1);
    assert_eq!(frozen.plr, CAL_PLR);
    assert_eq!(frozen.n_loop1, 0);
    assert_eq!(frozen.n_loop2, CAL_HANG_BUDGET);
    assert_eq!(frozen.n_loop3, 0);
    assert_eq!(frozen.k, 0x20);
    assert_ne!(frozen.k, live.k);

    // three distinct failures
    assert!(!(zero.hung_loop1 || zero.hung_loop2));
    assert!(latch.hung_loop1 && !frozen.hung_loop1);
    assert!(frozen.hung_loop2 && !latch.hung_loop2);
}

/// Loop 1 of the live run, derived (no recorded value pins it): MTPLR is read at tick 8, then MTPCR every 8 ticks from
/// 16. The counter comes up empty and reloads at the first input edge, tick `ceil(26,000,000 / 32,768) = 794`, so the
/// first read that sees 0x9F is at tick 800, after 98 failed tests.
#[test]
fn calibration_leg_a_loop1_waits_for_the_first_edge() {
    let (f, live) = run_flavour(Flavour::Live);
    assert_eq!(live.n_loop1, 98);
    assert_eq!(f.live().mtplr, 0x9F);
}
