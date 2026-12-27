// SPDX-License-Identifier: MPL-2.0

//! The ultra-low-power device module, ULPD, at [`BASE`]: the deep sleep's timing, the 48 MHz clock, the requests for
//! clocks and the gauge of the sleep clock \[C:doc: SPRU678A §3.6 and tables 26 to 41\].
//!
//! The 48 MHz clock is on whenever something asks for it, locked at once: the DPLL's or the APLL's lock time is not
//! counted, and neither are the sleeps' phases. The other registers keep what software writes.
//!
//! The gauge counts sleep clocks and 12 MHz clocks from the first sleep clock after `GAUGING_EN` is set to the first
//! after it is cleared, where its interrupt comes and the counters can be read. TI gives the counters and the bits
//! \[C:doc: tables 27 to 33\], not the edges they start and stop on nor what clears `IT_STATUS_REG`: here the next
//! gauging does \[S\].

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};

/// Its base \[C:doc: SPRU678A table 26\].
pub const BASE: u32 = 0xFFFE_0800;
/// Its window.
pub const SIZE: u32 = 0x100;

/// `COUNTER_32_LSB_REG`.
pub const COUNTER_32_LSB: u32 = 0x00;
/// `COUNTER_32_MSB_REG`.
pub const COUNTER_32_MSB: u32 = 0x04;
/// `COUNTER_HIGH_FREQ_LSB_REG`.
pub const COUNTER_HIGH_FREQ_LSB: u32 = 0x08;
/// `COUNTER_HIGH_FREQ_MSB_REG`.
pub const COUNTER_HIGH_FREQ_MSB: u32 = 0x0C;
/// `GAUGING_CTRL_REG`.
pub const GAUGING_CTRL: u32 = 0x10;
/// `IT_STATUS_REG`.
pub const IT_STATUS: u32 = 0x14;
/// `SETUP_ANALOG_CELL3_ULPD1_REG`.
pub const SETUP: u32 = 0x24;
/// `CLOCK_CTRL_REG`.
pub const CLOCK_CTRL: u32 = 0x30;
/// `SOFT_REQ_REG`.
pub const SOFT_REQ: u32 = 0x34;
/// `COUNTER_32_FIQ_REG`.
pub const COUNTER_32_FIQ: u32 = 0x38;
/// `DPLL_CTRL_REG`.
pub const DPLL_CTRL: u32 = 0x3C;
/// `STATUS_REQ_REG`.
pub const STATUS_REQ: u32 = 0x40;
/// `LOCK_TIME_REGISTER`.
pub const LOCK_TIME: u32 = 0x48;
/// `APLL_CTRL_REG`.
pub const APLL_CTRL: u32 = 0x4C;
/// `POWER_CTRL_REG`.
pub const POWER_CTRL: u32 = 0x50;

/// `GAUGING_CTRL_REG`'s `GAUGING_EN`.
pub const GAUGING_EN: u16 = 1 << 0;
/// `IT_STATUS_REG`'s `IT_GAUGING`: the gauging ended.
pub const IT_GAUGING: u16 = 1 << 0;
/// `DPLL_CTRL_REG`'s `PLL_ENABLE`.
pub const PLL_ENABLE: u16 = 1 << 4;
/// `STATUS_REQ_REG` with nothing asking for a clock: `PERIPH_nREQ` and `WAKEUP_nREQ` are active low.
pub const NO_REQUEST: u16 = 1 << 2 | 1 << 1;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("ulpd", STATE_VERSION);

/// The module.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "u->")]
pub struct Ulpd {
    /// The net the gauge's interrupt drives (wiring).
    #[skip(wiring)]
    pub irq: Option<NetId>,
    /// The sleep clock (wiring).
    #[skip(wiring)]
    pub sleep: ClockDomain,
    /// The 12 MHz reference (wiring).
    #[skip(wiring)]
    pub reference: ClockDomain,
    /// `GAUGING_CTRL_REG`.
    #[state]
    pub gauging: u16,
    /// `IT_STATUS_REG`.
    #[state]
    pub it_status: u16,
    /// The sleep clock (counted from power-on) the gauge starts at.
    #[state]
    pub from: u64,
    /// The one it stops at, 0 while none is set.
    #[state]
    pub until: u64,
    /// Sleep clocks the last gauging counted.
    #[state]
    pub slow: u32,
    /// Reference clocks it counted.
    #[state]
    pub fast: u32,
    /// `SETUP_ANALOG_CELL3_ULPD1_REG`.
    #[state]
    pub setup: u16,
    /// `CLOCK_CTRL_REG`.
    #[state]
    pub clock_ctrl: u16,
    /// `SOFT_REQ_REG`.
    #[state]
    pub soft_req: u16,
    /// `COUNTER_32_FIQ_REG`.
    #[state]
    pub fiq: u16,
    /// `DPLL_CTRL_REG` as written.
    #[state]
    pub dpll: u16,
    /// `LOCK_TIME_REGISTER`.
    #[state]
    pub lock_time: u16,
    /// `APLL_CTRL_REG`.
    #[state]
    pub apll: u16,
    /// `POWER_CTRL_REG`.
    #[state]
    pub power: u16,
}

impl Ulpd {
    /// The module at its reset \[C:doc: table 26's reset values\], its gauge's interrupt on `irq`.
    #[must_use]
    pub const fn new(sleep: ClockDomain, reference: ClockDomain, irq: Option<NetId>) -> Ulpd {
        Ulpd {
            irq,
            sleep,
            reference,
            gauging: 0,
            it_status: 0,
            from: 0,
            until: 0,
            slow: 1,
            fast: 1,
            setup: 0x03FF,
            clock_ctrl: 0,
            soft_req: 0,
            fiq: 1,
            dpll: 0x2210,
            lock_time: 0x0960,
            apll: 0x0008,
            power: 0x0008,
        }
    }

    /// When the gauge stops, if it is stopping.
    fn stop_time(&self) -> Time {
        if self.until == 0 {
            Time::NEVER
        } else {
            self.sleep.edge_time(Time::ZERO, self.until)
        }
    }

    /// The gauge stopped by `t`: the counters and the interrupt.
    fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        let end = self.stop_time();
        if t < end {
            return;
        }
        let start = self.sleep.edge_time(Time::ZERO, self.from);
        self.slow = (self.until - self.from).min(u64::from(u32::MAX)) as u32;
        self.fast = self.reference.edges_by(start, end).min(u64::from(u32::MAX)) as u32;
        self.until = 0;
        self.it_status = IT_GAUGING;
        if let Some(net) = self.irq {
            fx.raise(net);
        }
    }

    /// The register at `off`.
    #[must_use]
    pub const fn value(&self, off: u32) -> u32 {
        match off & !3 {
            COUNTER_32_LSB => self.slow & 0xFFFF,
            COUNTER_32_MSB => self.slow >> 16,
            COUNTER_HIGH_FREQ_LSB => self.fast & 0xFFFF,
            COUNTER_HIGH_FREQ_MSB => self.fast >> 16,
            GAUGING_CTRL => self.gauging as u32,
            IT_STATUS => self.it_status as u32,
            SETUP => self.setup as u32,
            CLOCK_CTRL => self.clock_ctrl as u32,
            SOFT_REQ => self.soft_req as u32,
            COUNTER_32_FIQ => self.fiq as u32,
            // BREAKLN 1, LOCK as soon as it is enabled
            DPLL_CTRL => self.dpll as u32 | if self.dpll & PLL_ENABLE != 0 { 1 } else { 0 },
            STATUS_REQ => NO_REQUEST as u32,
            LOCK_TIME => self.lock_time as u32,
            APLL_CTRL => self.apll as u32,
            POWER_CTRL => self.power as u32,
            _ => 0,
        }
    }

    fn rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        lanes::read(self.value(a.off), a)
    }

    fn wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        let v = lanes::merge(self.value(a.off), a, v) as u16;
        match a.off & !3 {
            GAUGING_CTRL => self.gauge(v, a.time, fx),
            SETUP => self.setup = v,
            CLOCK_CTRL => self.clock_ctrl = v & 0x37,
            SOFT_REQ => self.soft_req = v & 0x1F,
            COUNTER_32_FIQ => self.fiq = v & 0xFF,
            DPLL_CTRL => self.dpll = v & 0x2FFC | 0x0002 & self.dpll,
            LOCK_TIME => self.lock_time = v,
            APLL_CTRL => self.apll = v & 0x000F,
            _ => self.power = v & 0x000F,
        }
    }

    /// `GAUGING_CTRL_REG` written.
    fn gauge(&mut self, v: u16, now: Time, fx: &mut Effects) {
        let next = self.sleep.edges_by(Time::ZERO, now) + 1;
        let was = self.gauging & GAUGING_EN != 0;
        let is = v & GAUGING_EN != 0;
        self.gauging = v & 3;
        if is && !was {
            self.from = next;
            self.until = 0;
            if self.it_status != 0 {
                self.it_status = 0;
                if let Some(net) = self.irq {
                    fx.lower(net);
                }
            }
        } else if was && !is {
            // a gauging stopped before its first sleep clock still counts one
            self.until = next.max(self.from + 1);
        }
    }
}

regs! {
    /// The module's registers.
    pub const REGS: RegTable<Ulpd> = "OMAP1 ULPD" {
        0x00 COUNTER_32_LSB_REG           L1 off r(Ulpd::rd);
        0x04 COUNTER_32_MSB_REG           L1 off r(Ulpd::rd);
        0x08 COUNTER_HIGH_FREQ_LSB_REG    L1 off r(Ulpd::rd);
        0x0C COUNTER_HIGH_FREQ_MSB_REG    L1 off r(Ulpd::rd);
        0x10 GAUGING_CTRL_REG             L1 off rw(Ulpd::rd, Ulpd::wr);
        0x14 IT_STATUS_REG                L1 off r(Ulpd::rd);
        0x24 SETUP_ANALOG_CELL3_ULPD1_REG L0 off rw(Ulpd::rd, Ulpd::wr);
        0x30 CLOCK_CTRL_REG               L0 off rw(Ulpd::rd, Ulpd::wr);
        0x34 SOFT_REQ_REG                 L0 off rw(Ulpd::rd, Ulpd::wr);
        0x38 COUNTER_32_FIQ_REG           L0 off rw(Ulpd::rd, Ulpd::wr);
        0x3C DPLL_CTRL_REG                L1 off rw(Ulpd::rd, Ulpd::wr);
        0x40 STATUS_REQ_REG               L0 off r(Ulpd::rd);
        0x48 LOCK_TIME_REGISTER           L0 off rw(Ulpd::rd, Ulpd::wr);
        0x4C APLL_CTRL_REG                L0 off rw(Ulpd::rd, Ulpd::wr);
        0x50 POWER_CTRL_REG               L0 off rw(Ulpd::rd, Ulpd::wr);
    }
}

impl Device for Ulpd {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.ulpd`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.ulpd",
        rung: Rung::L0,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        REGS.write(self, a, v, fx);
    }

    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        Some(lanes::peek(self.value(off), off, w))
    }

    /// The power-on's reset takes every register; a warm one leaves `SETUP_ANALOG_CELL3_ULPD1_REG`, `DPLL_CTRL_REG`
    /// and `IT_STATUS_REG`, whose interrupt stands on \[C:doc: SPRU678A §3.9\].
    fn reset(&mut self, kind: ResetKind, cx: &mut Ctx) {
        let new = Ulpd::new(self.sleep, self.reference, self.irq);
        if kind != ResetKind::PowerOn {
            *self = Ulpd {
                setup: self.setup,
                dpll: self.dpll,
                it_status: self.it_status,
                ..new
            };
            return;
        }
        if let Some(net) = self.irq
            && self.it_status != 0
        {
            cx.fx.lower(net);
        }
        *self = new;
    }
}

impl Timed for Ulpd {
    fn next_due(&self) -> Time {
        self.stop_time()
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
