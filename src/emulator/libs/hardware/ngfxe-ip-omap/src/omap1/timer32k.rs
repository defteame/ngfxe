// SPDX-License-Identifier: MPL-2.0

//! The 32 kHz timer at [`BASE`]: a 24-bit down-counter on the 32,768 Hz sleep clock, the tick of an operating system
//! whose other clocks may stand \[C:doc: SPRU682A §3\].
//!
//! It takes `TVR` when it starts, when `TRB` is written 1 and, with `ARL`, each time it reaches zero; without `ARL` it
//! stops there and clears `TSS`. Its interrupt comes every `TVR + 1` sleep clocks, for a `TVR` of 0 every one \[C:doc:
//! table 16\], where `IT_ENA` is set. The interrupt line is active for about 15 us \[C:doc: §3.1\], which its edge
//! input does not see: here it pulses.
//!
//! A start, a stop or a reload acts at the next sleep clock \[C:doc: §3.1.1\]: `TRB` reads 1 until then. TI asks for
//! two writes of a register to lie a sleep clock apart and does not say what a closer one does; here each acts \[S\].
//! `TCR`'s read is the count as it stands.

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};

/// Its base \[C:doc: SPRU682A §3.2\].
pub const BASE: u32 = 0xFFFB_9000;
/// Its window.
pub const SIZE: u32 = 0x100;

/// `TVR`: the value a load takes.
pub const TVR: u32 = 0x00;
/// `TCR`, read-only: the count.
pub const TCR: u32 = 0x04;
/// `CR`.
pub const CR: u32 = 0x08;

/// `CR`'s `TSS`: it runs.
pub const TSS: u32 = 1 << 0;
/// `CR`'s `TRB`: it loads at the next sleep clock.
pub const TRB: u32 = 1 << 1;
/// `CR`'s `IT_ENA`: its interrupt is on.
pub const IT_ENA: u32 = 1 << 2;
/// `CR`'s `ARL`: it reloads at zero.
pub const ARL: u32 = 1 << 3;
/// `TVR`'s and `TCR`'s bits.
const COUNT: u32 = 0x00FF_FFFF;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("timer32k", STATE_VERSION);

/// The timer.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "t->")]
pub struct Timer32k {
    /// The net its interrupt pulses (wiring).
    #[skip(wiring)]
    pub irq: Option<NetId>,
    /// The sleep clock, which never stands (wiring).
    #[skip(wiring)]
    pub clock: ClockDomain,
    /// `CR` as written, `TSS` cleared by a single run's end; `TRB` never kept.
    #[state]
    pub cr: u32,
    /// `TVR`.
    #[state]
    pub tvr: u32,
    /// The count at sleep clock [`Timer32k::from`], or of a timer that stands.
    #[state]
    pub count: u32,
    /// The sleep clock (counted from power-on) the count is reckoned from: where the last start, stop or load acted.
    #[state]
    pub from: u64,
    /// Interrupts so far, `IT_ENA` set or not.
    #[state]
    pub zeros: u64,
}

impl Timer32k {
    /// A timer on the sleep clock, at its reset, pulsing `irq`.
    #[must_use]
    pub const fn new(clock: ClockDomain, irq: Option<NetId>) -> Timer32k {
        Timer32k {
            irq,
            clock,
            cr: ARL,
            tvr: COUNT,
            count: COUNT,
            from: 0,
            zeros: 0,
        }
    }

    /// The sleep clocks since power-on by `t`.
    fn clocks_by(&self, t: Time) -> u64 {
        self.clock.edges_by(Time::ZERO, t)
    }

    const fn runs(&self) -> bool {
        self.cr & TSS != 0
    }

    /// The count at `t`, every zero before it passed.
    #[must_use]
    pub fn count_at(&self, t: Time) -> u32 {
        let k = self.clocks_by(t).saturating_sub(self.from);
        if self.runs() {
            self.count.saturating_sub(k.min(u64::from(COUNT)) as u32)
        } else {
            self.count
        }
    }

    /// When it next interrupts: one sleep clock after reaching zero.
    #[must_use]
    pub fn zero_time(&self) -> Time {
        if self.runs() {
            self.clock.edge_time(Time::ZERO, self.from + u64::from(self.count) + 1)
        } else {
            Time::NEVER
        }
    }

    fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        let now = self.clocks_by(t);
        let end = self.from + u64::from(self.count) + 1;
        if !self.runs() || now < end {
            return;
        }
        let period = u64::from(self.tvr) + 1;
        let more = if self.cr & ARL != 0 { (now - end) / period } else { 0 };
        self.from = end + more * period;
        if self.cr & ARL != 0 {
            self.count = self.tvr;
        } else {
            self.cr &= !TSS;
            self.count = 0;
        }
        self.zeros = self.zeros.wrapping_add(more + 1);
        if self.cr & IT_ENA != 0
            && let Some(net) = self.irq
        {
            fx.raise(net);
            fx.lower(net);
        }
    }

    fn tvr_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        lanes::read(self.tvr, a)
    }

    fn tvr_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        self.tvr = lanes::merge(self.tvr, a, v) & COUNT;
    }

    fn tcr_rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        lanes::read(self.count_at(a.time), a)
    }

    fn cr_rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        let loads = self.clocks_by(a.time) < self.from;
        lanes::read(self.cr | if loads { TRB } else { 0 }, a)
    }

    /// A write: a start (which loads), a stop or a reload, from the next sleep clock on.
    fn cr_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        let new = lanes::merge(self.cr, a, v) & (TSS | TRB | IT_ENA | ARL);
        let started = new & TSS != 0 && !self.runs();
        let stopped = new & TSS == 0 && self.runs();
        if started || new & TRB != 0 {
            self.count = self.tvr;
            self.from = self.clocks_by(a.time) + 1;
        } else if stopped {
            self.count = self.count_at(a.time);
        }
        self.cr = new & !TRB;
    }
}

regs! {
    /// The timer's registers.
    pub const REGS: RegTable<Timer32k> = "OMAP1 32 kHz timer" {
        0x00 TVR L1 off rw(Timer32k::tvr_rd, Timer32k::tvr_wr);
        0x04 TCR L1 off r(Timer32k::tcr_rd);
        0x08 CR  L1 off rw(Timer32k::cr_rd, Timer32k::cr_wr);
    }
}

impl Device for Timer32k {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.timer32k`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.timer32k",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        REGS.write(self, a, v, fx);
    }

    /// `TCR` needs the time: [`Timer32k::count_at`] takes it.
    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        match off & !3 {
            TVR => Some(lanes::peek(self.tvr, off, w)),
            TCR => None,
            CR => Some(lanes::peek(self.cr, off, w)),
            _ => Some(0),
        }
    }

    /// Stopped, `TVR` and `TCR` at their largest, `ARL` set \[C:doc: tables 19 to 21\].
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        *self = Timer32k {
            zeros: self.zeros,
            ..Timer32k::new(self.clock, self.irq)
        };
    }
}

impl Timed for Timer32k {
    fn next_due(&self) -> Time {
        self.zero_time()
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
