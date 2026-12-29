// SPDX-License-Identifier: MPL-2.0

//! The MPU's watchdog at [`BASE`], a 16-bit down-counter on the 12 MHz reference over 14 \[C:doc: SPRU682A §2\].
//!
//! It starts as a watchdog, `0xFFFF` in its count: it resets the MPU and the DSP when it passes zero, 19.57 s on at 256
//! clocks a count. There a write to `LOAD_TIM` of a value other than the last one starts the count from it; its control
//! register does nothing and its clock never stands \[C:doc: §2.2; SPRU678A table 11's note\].
//!
//! `0xF5` and then `0xA0` written to `TIMER_MODE`'s low byte make it a timer, like the MPU's three with 16 bits and an
//! interrupt of its own; another value after `0xF5` resets the chip. `TIMER_MODE`'s bit 15 written 1 makes it a
//! watchdog again, `0xFFFF` in its count \[C:doc: §2.2, table 15\]. A timer takes `LOAD_TIM` when it starts \[C:doc:
//! §2.3\]; `ST` after a single run is as [`super::timer`]'s \[S\].

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};

use super::down::Down;

/// Its base \[C:doc: SPRU682A §2.4\].
pub const BASE: u32 = 0xFFFE_C800;
/// Its window.
pub const SIZE: u32 = 0x100;
/// Its clock: the reference over this \[C:doc: §2.2\].
pub const CLOCK_DIV: u64 = 14;

/// `CNTL_TIMER`.
pub const CNTL: u32 = 0x00;
/// `LOAD_TIM` written, `READ_TIM` read \[C:doc: SPRS197's register table\].
pub const COUNT: u32 = 0x04;
/// `TIMER_MODE`.
pub const MODE: u32 = 0x08;

/// `CNTL_TIMER`'s `ST`.
pub const ST: u32 = 1 << 7;
/// `CNTL_TIMER`'s `AR`.
pub const AR: u32 = 1 << 8;
/// `CNTL_TIMER`'s bits: `PTV`, `AR`, `ST`, `FREE`.
const CNTL_BITS: u32 = 0x0F82;
/// `TIMER_MODE`'s `WATCHDOG`.
pub const WATCHDOG: u32 = 1 << 15;
/// The first key.
const KEY_1: u32 = 0xF5;
/// The second.
const KEY_2: u32 = 0xA0;
/// The count at power-on.
const FULL: u32 = 0xFFFF;

/// The section's version.
pub const STATE_VERSION: u32 = 2;
/// The section's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("watchdog", STATE_VERSION).reading_from(1);

/// The watchdog.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "w->")]
pub struct Watchdog {
    /// The net its interrupt pulses as a timer (wiring).
    #[skip(wiring)]
    pub irq: Option<NetId>,
    /// The net its reset pulses (wiring).
    #[skip(wiring)]
    pub bite: Option<NetId>,
    /// Its clock (wiring).
    #[skip(wiring)]
    pub clock: ClockDomain,
    /// Whether the clock manager lets the clock run to a timer; a watchdog's always runs.
    #[skip(derived)]
    pub clocked: bool,
    /// `CNTL_TIMER`.
    #[state]
    pub cntl: u32,
    /// Whether it is a watchdog.
    #[state]
    pub guards: bool,
    /// Whether the last write was the first key.
    #[state]
    pub keyed: bool,
    /// The count and `LOAD_TIM`.
    #[state]
    pub down: Down,
    /// Times it passed zero.
    #[state]
    pub zeros: u64,
}

impl Watchdog {
    /// The watchdog at its power-on, on `clock`, counting from master time 0.
    #[must_use]
    pub const fn new(clock: ClockDomain, irq: Option<NetId>, bite: Option<NetId>) -> Watchdog {
        let mut down = Down::new(FULL, 8);
        down.counting = true;
        down.clock = Some(clock);
        Watchdog {
            irq,
            bite,
            clock,
            clocked: false,
            cntl: 0x0002,
            guards: true,
            keyed: false,
            down,
            zeros: 0,
        }
    }

    fn pulse(net: Option<NetId>, fx: &mut Effects) {
        if let Some(net) = net {
            fx.raise(net);
            fx.lower(net);
        }
    }

    fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        let passed = self.down.catch_up(t);
        self.zeros = self.zeros.wrapping_add(passed);
        if passed != 0 {
            Self::pulse(if self.guards { self.bite } else { self.irq }, fx);
        }
    }

    /// The count's clock again: after a load, and where the mode or the clock manager's gate changes.
    pub fn wire(&mut self) {
        self.down.clock = (self.guards || self.clocked).then_some(self.clock);
    }

    /// Whether the clock manager lets a timer's clock run, from `t` on.
    pub fn set_clocked(&mut self, t: Time, on: bool, fx: &mut Effects) {
        if on != self.clocked {
            self.catch_up(t, fx);
            self.down.rebase(t);
            self.clocked = on;
            self.wire();
            self.down.take(t);
        }
    }

    fn cntl_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        lanes::read(self.cntl, a)
    }

    fn cntl_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        self.cntl = lanes::merge(self.cntl, a, v) & CNTL_BITS;
        if !self.guards {
            self.control(a.time);
        }
    }

    /// `CNTL_TIMER` taken by a timer at `t`.
    fn control(&mut self, t: Time) {
        self.down.rebase(t);
        self.down.shift = (self.cntl >> 9 & 7) as u8 + 1;
        self.down.reloads = self.cntl & AR != 0;
        let runs = self.cntl & ST != 0;
        if runs && !self.down.counting {
            self.down.start(t);
        }
        self.down.counting = runs;
    }

    fn count_rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        lanes::read(self.down.count_at(a.time), a)
    }

    fn load_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        let v = lanes::merge(self.down.load, a, v) & FULL;
        let new = v != self.down.load;
        self.down.load = v;
        if self.guards && new {
            self.down.start(a.time);
        }
    }

    fn mode_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        lanes::read(if self.guards { WATCHDOG } else { 0 }, a)
    }

    fn mode_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        let v = lanes::merge(0, a, v);
        let key = v & 0xFF;
        if self.guards {
            if self.keyed && key != KEY_2 {
                Self::pulse(self.bite, fx);
            } else if self.keyed {
                self.guards = false;
                self.wire();
                self.control(a.time);
            }
            self.keyed = !self.keyed && key == KEY_1;
        } else if v & WATCHDOG != 0 {
            self.guards = true;
            self.wire();
            self.down.load = FULL;
            self.down.shift = 8;
            self.down.reloads = false;
            self.down.start(a.time);
        }
    }
}

regs! {
    /// The watchdog's registers.
    pub const REGS: RegTable<Watchdog> = "OMAP1 MPU watchdog" {
        0x00 CNTL_TIMER L1 off rw(Watchdog::cntl_rd, Watchdog::cntl_wr);
        0x04 LOAD_TIM   L1 off rw(Watchdog::count_rd, Watchdog::load_wr);
        0x08 TIMER_MODE L1 off rw(Watchdog::mode_rd, Watchdog::mode_wr);
    }
}

impl Device for Watchdog {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.watchdog`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.watchdog",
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
            COUNT => None,
            MODE => Some(lanes::peek(if self.guards { WATCHDOG } else { 0 }, off, w)),
            _ => Some(0),
        }
    }

    /// A watchdog again, its whole count before it from now.
    fn reset(&mut self, _: ResetKind, cx: &mut Ctx) {
        *self = Watchdog {
            clocked: self.clocked,
            zeros: self.zeros,
            ..Watchdog::new(self.clock, self.irq, self.bite)
        };
        self.down.epoch = cx.now;
    }
}

impl Timed for Watchdog {
    fn next_due(&self) -> Time {
        self.down.zero_time()
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
