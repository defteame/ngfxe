// SPDX-License-Identifier: MPL-2.0

//! The MPU's three 32-bit timers, one [`MpuTimer`] each, at [`BASES`] \[C:doc: SPRU682A §1\].
//!
//! A timer counts down once every `2^(PTV+1)` clocks. It takes `LOAD_TIM` when it starts and, with `AR`, each time it
//! passes zero; without `AR` it stops at zero. Its interrupt, an edge, comes as it passes zero, `LOAD_TIM + 1` counts
//! after it took the value \[C:doc: §1's formula\]. A stopped timer keeps its count; `READ_TIM` reads it running or not
//! \[C:doc: §1.1\].
//!
//! It runs while `ST` and `CLOCK_ENABLE` are both set \[C:doc: §1.1\]. After a single run `ST` reads as written, and
//! any later write with `ST` and `CLOCK_ENABLE` set starts it again \[S: the manual says only that the count stops\].
//! `LOAD_TIM` or `PTV` written while it runs acts from the next load, or at once: TI leaves both undefined \[S\]. The
//! reset values of `LOAD_TIM` and `READ_TIM`, undefined on the chip, are 0 \[S\].
//!
//! The clock is the 12 MHz reference or DPLL1's output, by `ARM_CKCTL`'s `ARM_TIMXO`, and `ARM_IDLECT2`'s `EN_TIMCK`
//! turns it on: the node tells the timer both ([`MpuTimer::set_clock`]).

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};

use super::down::Down;

/// The three timers' bases \[C:doc: SPRU682A §1.2\].
pub const BASES: [u32; 3] = [0xFFFE_C500, 0xFFFE_C600, 0xFFFE_C700];
/// A timer's window.
pub const SIZE: u32 = 0x100;

/// `CNTL_TIMER`.
pub const CNTL: u32 = 0x00;
/// `LOAD_TIM`, write-only.
pub const LOAD: u32 = 0x04;
/// `READ_TIM`, read-only.
pub const READ: u32 = 0x08;

/// `CNTL_TIMER`'s `ST`: it runs.
pub const ST: u32 = 1 << 0;
/// `CNTL_TIMER`'s `AR`: it reloads at zero.
pub const AR: u32 = 1 << 1;
/// `CNTL_TIMER`'s `CLOCK_ENABLE`.
pub const CLOCK_ENABLE: u32 = 1 << 5;
/// `CNTL_TIMER`'s bits.
const CNTL_BITS: u32 = 0x7F;

/// The section's version.
pub const STATE_VERSION: u32 = 2;
/// The section's leaf, one copy a timer.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("timer", STATE_VERSION).reading_from(1);

/// One timer.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "t->")]
pub struct MpuTimer {
    /// The net its interrupt pulses (wiring).
    #[skip(wiring)]
    pub irq: Option<NetId>,
    /// `CNTL_TIMER`.
    #[state]
    pub cntl: u32,
    /// The count and `LOAD_TIM`.
    #[state]
    pub down: Down,
    /// Times it passed zero.
    #[state]
    pub zeros: u64,
}

impl MpuTimer {
    /// A timer at its reset, its clock standing, pulsing `irq`.
    #[must_use]
    pub const fn new(irq: Option<NetId>) -> MpuTimer {
        MpuTimer {
            irq,
            cntl: 0,
            down: Down::new(0, 1),
            zeros: 0,
        }
    }

    /// The zeros passed by `t`, an interrupt for them (the node advances the timer at each).
    fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        let passed = self.down.catch_up(t);
        self.zeros = self.zeros.wrapping_add(passed);
        if passed != 0
            && let Some(net) = self.irq
        {
            fx.raise(net);
            fx.lower(net);
        }
    }

    /// Its clock from `t` on, `None` for one that stands. The count holds across the change.
    pub fn set_clock(&mut self, t: Time, clock: Option<ClockDomain>, fx: &mut Effects) {
        if clock != self.down.clock {
            self.catch_up(t, fx);
            self.down.rebase(t);
            self.down.clock = clock;
            self.down.take(t);
        }
    }

    fn cntl_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        lanes::read(self.cntl, a)
    }

    fn cntl_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        self.down.rebase(a.time);
        self.cntl = lanes::merge(self.cntl, a, v) & CNTL_BITS;
        self.down.shift = (self.cntl >> 2 & 7) as u8 + 1;
        self.down.reloads = self.cntl & AR != 0;
        let runs = self.cntl & (ST | CLOCK_ENABLE) == ST | CLOCK_ENABLE;
        if runs && !self.down.counting {
            self.down.start(a.time);
        }
        self.down.counting = runs;
    }

    fn load_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        self.down.load = lanes::merge(self.down.load, a, v);
    }

    fn read_rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        lanes::read(self.down.count_at(a.time), a)
    }
}

regs! {
    /// A timer's registers.
    pub const REGS: RegTable<MpuTimer> = "OMAP1 MPU timer" {
        0x00 CNTL_TIMER L1 off rw(MpuTimer::cntl_rd, MpuTimer::cntl_wr);
        0x04 LOAD_TIM   L1 off w(MpuTimer::load_wr);
        0x08 READ_TIM   L1 off r(MpuTimer::read_rd);
    }
}

impl Device for MpuTimer {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.timer`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.timer",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        REGS.write(self, a, v, fx);
    }

    /// `READ_TIM` needs the time: [`Down::count_at`] takes it.
    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        match off & !3 {
            CNTL => Some(lanes::peek(self.cntl, off, w)),
            READ => None,
            _ => Some(0),
        }
    }

    /// Stopped, every register 0; the clock is the clock manager's.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        let clock = self.down.clock;
        *self = MpuTimer {
            zeros: self.zeros,
            ..MpuTimer::new(self.irq)
        };
        self.down.clock = clock;
    }
}

impl Timed for MpuTimer {
    fn next_due(&self) -> Time {
        self.down.zero_time()
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
