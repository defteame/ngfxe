// SPDX-License-Identifier: MPL-2.0

//! The DSP's three 32-bit timers, one [`DspTimer`] each \[C:doc: SPRU682A §4\].
//!
//! They count as the MPU's do ([`super::super::timer`]): down once every `2^(PTV+1)` clocks, `LOAD_TIM` taken at the
//! start and, with `AR`, at each zero, an interrupt's edge as zero passes. Two things differ \[C:doc: table 26 and
//! §4.2\]: `ST` alone starts a timer and falls when a single run ends, and one that would reload 0 stands at 0 with its
//! interrupt out, one edge for good.
//!
//! The registers have 16 bits. `LOAD_TIM` and `READ_TIM` are two each, the high half at the lower word; a read of
//! `READ_TIM_HI` keeps the low half of the same count for the next read of `READ_TIM_LO` \[C:doc: §4.4\]. `LOAD_TIM`
//! or `PTV` written while the timer runs acts from the next load, or at once: TI leaves both undefined \[S\]. What
//! `LOAD_TIM` and `READ_TIM` hold after a reset, undefined on the chip, is 0 \[S\].
//!
//! The clock is the reference or half the DSP's own ([`DspTimer::set_clock`]).

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};

use super::super::down::Down;

/// `CNTL_TIMER`'s offset.
pub const CNTL: u32 = 0x00;
/// `LOAD_TIM_HI`'s; `LOAD_TIM_LO` follows.
pub const LOAD_HI: u32 = 0x04;
/// `LOAD_TIM_LO`'s.
pub const LOAD_LO: u32 = 0x06;
/// `READ_TIM_HI`'s; `READ_TIM_LO` follows.
pub const READ_HI: u32 = 0x08;
/// `READ_TIM_LO`'s.
pub const READ_LO: u32 = 0x0A;

/// `CNTL_TIMER`'s `ST`: it runs.
pub const ST: u16 = 1 << 0;
/// `CNTL_TIMER`'s `AR`: it reloads at zero.
pub const AR: u16 = 1 << 1;
/// `CNTL_TIMER`'s bits.
const CNTL_BITS: u16 = 0xFF;

/// The section's version.
pub const STATE_VERSION: u32 = 2;
/// The section's leaf, one copy a timer.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("dsp-timer", STATE_VERSION).reading_from(1);

/// One timer.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "t->")]
pub struct DspTimer {
    /// The net its interrupt pulses (wiring).
    #[skip(wiring)]
    pub irq: Option<NetId>,
    /// `CNTL_TIMER`.
    #[state]
    pub cntl: u16,
    /// The count and `LOAD_TIM`.
    #[state]
    pub down: Down,
    /// `READ_TIM_LO` as the last read of `READ_TIM_HI` left it.
    #[state]
    low: u16,
    /// Times it passed zero.
    #[state]
    pub zeros: u64,
}

impl DspTimer {
    /// A timer at its reset, its clock standing, pulsing `irq`.
    #[must_use]
    pub const fn new(irq: Option<NetId>) -> DspTimer {
        DspTimer {
            irq,
            cntl: 0,
            down: Down::new(0, 1),
            low: 0,
            zeros: 0,
        }
    }

    /// The zeros passed by `t`, an interrupt for them.
    fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        let passed = self.down.catch_up(t);
        if passed == 0 {
            return;
        }
        self.zeros = self.zeros.wrapping_add(passed);
        if !self.down.reloads {
            self.cntl &= !ST;
        } else if self.down.load == 0 {
            // it would reload 0: it stands there, its interrupt out
            self.down.counting = false;
            self.down.at_epoch = 0;
        }
        if let Some(net) = self.irq {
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

    fn cntl_rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        lanes::read(u32::from(self.cntl), a)
    }

    fn cntl_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        self.down.rebase(a.time);
        let ran = self.cntl & ST != 0;
        self.cntl = v as u16 & CNTL_BITS;
        self.down.shift = (self.cntl >> 2 & 7) as u8 + 1;
        self.down.reloads = self.cntl & AR != 0;
        let runs = self.cntl & ST != 0;
        if runs && !ran {
            self.down.start(a.time);
        }
        self.down.counting &= runs;
    }

    fn load_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        self.down.load = if a.off & !1 == LOAD_HI {
            self.down.load & 0xFFFF | v << 16
        } else {
            self.down.load & 0xFFFF_0000 | v & 0xFFFF
        };
    }

    fn read_rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        if a.off & !1 == READ_LO {
            return u32::from(self.low);
        }
        let count = self.down.count_at(a.time);
        self.low = count as u16;
        count >> 16
    }
}

regs! {
    /// A timer's registers.
    pub const REGS: RegTable<DspTimer> = "OMAP1 DSP timer" {
        0x00 CNTL_TIMER  L1 off rw(DspTimer::cntl_rd, DspTimer::cntl_wr);
        0x04 LOAD_TIM_HI L1 off w(DspTimer::load_wr);
        0x06 LOAD_TIM_LO L1 off w(DspTimer::load_wr);
        0x08 READ_TIM_HI L1 off r(DspTimer::read_rd);
        0x0A READ_TIM_LO L1 off r(DspTimer::read_rd);
    }
}

impl Device for DspTimer {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.dsp.timer`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.dsp.timer",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        REGS.write(self, a, v, fx);
    }

    /// `READ_TIM_HI` needs the time: [`Down::count_at`] takes it.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        match off & !1 {
            CNTL => Some(u32::from(self.cntl)),
            READ_HI => None,
            READ_LO => Some(u32::from(self.low)),
            _ => Some(0),
        }
    }

    /// Stopped, every register 0; the clock is the clock manager's.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        let clock = self.down.clock;
        *self = DspTimer {
            zeros: self.zeros,
            ..DspTimer::new(self.irq)
        };
        self.down.clock = clock;
    }
}

impl Timed for DspTimer {
    fn next_due(&self) -> Time {
        self.down.zero_time()
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
