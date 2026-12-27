// SPDX-License-Identifier: MPL-2.0

//! The real-time clock at [`BASE`]: time and calendar in BCD over a 15-bit count of the sleep clock, an alarm and a
//! periodic interrupt \[C:doc: SPRU687\]. The chip has no battery of its own for it: a power-on finds it at 1 January
//! of year 00, standing \[C:doc: SPRS197 §3.6\], and a warm reset leaves it alone \[C:doc: SPRU678A §3.9\].
//!
//! `BUSY` reads 1 in a second's last sleep clock, TI's 15 us before the update made one clock \[S\]; an access then
//! still counts, where TI ensures nothing. `STOP_RTC` acts at once, where the chip takes a sleep clock. The hour's
//! correction goes in at the hour's first second: `RTC_COMP`'s clocks are taken from it, or added. `TEST_MODE` is a
//! kept bit.
//!
//! The periodic interrupt pulses, and the alarm's stands until its bit of `RTC_STATUS_REG` is written 1 \[C:doc:
//! §1.2.6\].

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};

/// Its base \[C:doc: SPRU687 table 3\].
pub const BASE: u32 = 0xFFFB_4800;
/// Its window.
pub const SIZE: u32 = 0x100;

/// `SECONDS_REG`, the first of the seven of the time, 4 bytes apart: minutes, hours, days, months, years, the weekday.
pub const SECONDS: u32 = 0x00;
/// `ALARM_SECONDS_REG`, the first of the alarm's six, as the time's without the weekday.
pub const ALARM_SECONDS: u32 = 0x20;
/// `RTC_CTRL_REG`.
pub const CTRL: u32 = 0x40;
/// `RTC_STATUS_REG`.
pub const STATUS: u32 = 0x44;
/// `RTC_INTERRUPTS_REG`.
pub const INTERRUPTS: u32 = 0x48;
/// `RTC_COMP_LSB_REG`.
pub const COMP_LSB: u32 = 0x4C;
/// `RTC_COMP_MSB_REG`.
pub const COMP_MSB: u32 = 0x50;

/// `RTC_CTRL_REG`'s bits.
pub mod ctrl {
    /// `STOP_RTC`: 1 runs.
    pub const RUN: u8 = 1 << 0;
    /// `ROUND_30S`.
    pub const ROUND: u8 = 1 << 1;
    /// `AUTO_COMP`.
    pub const AUTO_COMP: u8 = 1 << 2;
    /// `MODE_12_24`: 1 the twelve-hour mode.
    pub const TWELVE: u8 = 1 << 3;
    /// `SET_32_COUNTER`.
    pub const SET_COUNTER: u8 = 1 << 5;
    /// `RTC_DISABLE`.
    pub const DISABLE: u8 = 1 << 6;
}
/// `RTC_STATUS_REG`'s bits.
pub mod status {
    /// `BUSY`.
    pub const BUSY: u8 = 1 << 0;
    /// `RUN`.
    pub const RUN: u8 = 1 << 1;
    /// `1S_EVENT`; the minute's, the hour's and the day's follow.
    pub const SECOND: u8 = 1 << 2;
    /// The four events.
    pub const EVENTS: u8 = 0xF << 2;
    /// `ALARM`.
    pub const ALARM: u8 = 1 << 6;
    /// `POWER_UP`.
    pub const POWER_UP: u8 = 1 << 7;
}
/// `RTC_INTERRUPTS_REG`'s bits; `EVERY` is bits 1:0.
pub mod interrupts {
    /// `IT_TIMER`.
    pub const TIMER: u8 = 1 << 2;
    /// `IT_ALARM`.
    pub const ALARM: u8 = 1 << 3;
}

/// The sleep clocks of a second.
const SECOND: i32 = 32_768;
/// The hours' `PM_nAM`.
const PM: u8 = 1 << 7;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("rtc", STATE_VERSION);

/// The clock.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "r->")]
pub struct Rtc {
    /// The net the periodic interrupt pulses (wiring).
    #[skip(wiring)]
    pub timer_irq: Option<NetId>,
    /// The net the alarm's drives (wiring).
    #[skip(wiring)]
    pub alarm_irq: Option<NetId>,
    /// The sleep clock, which never stands (wiring).
    #[skip(wiring)]
    pub clock: ClockDomain,
    /// Seconds, minutes, hours of 24, days, months, years, the weekday, in BCD.
    #[state]
    pub time: [u8; 7],
    /// The alarm's, without a weekday.
    #[state]
    pub alarm: [u8; 6],
    /// `RTC_CTRL_REG`.
    #[state]
    pub ctrl: u8,
    /// `RTC_STATUS_REG`'s kept bits: the events, `ALARM`, `POWER_UP`.
    #[state]
    pub status: u8,
    /// `RTC_INTERRUPTS_REG`.
    #[state]
    pub interrupts: u8,
    /// `RTC_COMP`.
    #[state]
    pub comp: u16,
    /// The count of sleep clocks at [`Rtc::from`], negative where the hour's correction adds some.
    #[state]
    count: i32,
    /// The sleep clock (counted from power-on) the count is reckoned from.
    #[state]
    from: u64,
}

/// The BCD number after `v`.
const fn up(v: u8) -> u8 {
    if v & 0x0F >= 9 { (v & 0xF0) + 0x10 } else { v + 1 }
}

/// The value of a BCD number.
const fn number(v: u8) -> u8 {
    (v >> 4) * 10 + (v & 0x0F)
}

/// `v` in BCD.
const fn bcd(v: u8) -> u8 {
    (v / 10) << 4 | (v % 10)
}

/// The last day of month `month` of year `year`, all in BCD \[C:doc: table 1\].
const fn last_day(month: u8, year: u8) -> u8 {
    match month {
        0x04 | 0x06 | 0x09 | 0x11 => 0x30,
        0x02 if number(year).is_multiple_of(4) => 0x29,
        0x02 => 0x28,
        _ => 0x31,
    }
}

impl Rtc {
    /// The clock at its reset \[C:doc: tables 4 to 21\].
    #[must_use]
    pub const fn new(clock: ClockDomain, timer_irq: Option<NetId>, alarm_irq: Option<NetId>) -> Rtc {
        Rtc {
            timer_irq,
            alarm_irq,
            clock,
            time: [0, 0, 0, 1, 1, 0, 0],
            alarm: [0, 0, 0, 1, 1, 0],
            ctrl: 0,
            status: status::POWER_UP,
            interrupts: 0,
            comp: 0,
            count: 0,
            from: 0,
        }
    }

    fn clocks_by(&self, t: Time) -> u64 {
        self.clock.edges_by(Time::ZERO, t)
    }

    const fn runs(&self) -> bool {
        self.ctrl & (ctrl::RUN | ctrl::DISABLE | ctrl::SET_COUNTER) == ctrl::RUN
    }

    /// The sleep clock the second under way ends at.
    const fn second_end(&self) -> u64 {
        self.from + (SECOND - self.count) as u64
    }

    /// Whether the second under way is in its last sleep clock at `t`.
    fn busy(&self, t: Time) -> bool {
        self.runs() && self.clocks_by(t) + 1 >= self.second_end()
    }

    /// The next minute, and the greater units it carries into: how many there are.
    fn minute(&mut self) -> u8 {
        let [_, minute, hour, day, month, year, weekday] = &mut self.time;
        *minute = up(*minute);
        if *minute < 0x60 {
            return 1;
        }
        *minute = 0;
        *hour = up(*hour);
        if *hour < 0x24 {
            return 2;
        }
        *hour = 0;
        *weekday = if *weekday >= 6 { 0 } else { *weekday + 1 };
        let last = last_day(*month, *year);
        *day = up(*day);
        if *day > last {
            *day = 1;
            *month = up(*month);
            if *month > 0x12 {
                *month = 1;
                *year = if *year >= 0x99 { 0 } else { up(*year) };
            }
        }
        3
    }

    /// A second ends.
    fn second(&mut self, fx: &mut Effects) {
        // the greater units that moved: 1 the minute, 2 the hour too, 3 the day too
        let carried = if self.ctrl & ctrl::ROUND != 0 {
            self.ctrl &= !ctrl::ROUND;
            let ends = self.time[0] >= 0x30;
            self.time[0] = 0;
            if ends { self.minute() } else { 0 }
        } else {
            self.time[0] = up(self.time[0]);
            if self.time[0] >= 0x60 {
                self.time[0] = 0;
                self.minute()
            } else {
                0
            }
        };
        if carried >= 2 && self.ctrl & ctrl::AUTO_COMP != 0 {
            self.count = i32::from(self.comp as i16);
        }
        if self.interrupts & interrupts::TIMER != 0 && carried >= self.interrupts & 3 {
            self.status = self.status & !status::EVENTS | (((2u8 << carried) - 1) * status::SECOND);
            if let Some(net) = self.timer_irq {
                fx.raise(net);
                fx.lower(net);
            }
        }
        if self.interrupts & interrupts::ALARM != 0 && self.status & status::ALARM == 0 && self.time[..6] == self.alarm
        {
            self.status |= status::ALARM;
            if let Some(net) = self.alarm_irq {
                fx.raise(net);
            }
        }
    }

    fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        if !self.runs() {
            return;
        }
        let now = self.clocks_by(t);
        while now >= self.second_end() {
            self.from = self.second_end();
            self.count = 0;
            self.second(fx);
        }
    }

    /// The hours `v`, of 24, as the mode shows them.
    const fn hours(&self, v: u8) -> u8 {
        if self.ctrl & ctrl::TWELVE == 0 {
            return v;
        }
        let h = number(v);
        let shown = if h.is_multiple_of(12) { 12 } else { h % 12 };
        bcd(shown) | if h >= 12 { PM } else { 0 }
    }

    /// The hours of 24 a write of `v` means in the mode.
    const fn hours_from(&self, v: u8) -> u8 {
        if self.ctrl & ctrl::TWELVE == 0 {
            return v & 0x3F;
        }
        bcd(number(v & 0x1F) % 12 + if v & PM != 0 { 12 } else { 0 })
    }

    /// The register at `off` at `t`, with no read's effect.
    #[must_use]
    pub fn value(&self, off: u32, t: Time) -> u8 {
        let n = (off >> 2 & 7) as usize;
        match off & !3 {
            0x08 => self.hours(self.time[2]),
            0x28 => self.hours(self.alarm[2]),
            0x00..=0x18 => self.time[n],
            0x20..=0x34 => self.alarm[n],
            CTRL => self.ctrl,
            STATUS => {
                self.status | if self.runs() { status::RUN } else { 0 } | if self.busy(t) { status::BUSY } else { 0 }
            }
            INTERRUPTS => self.interrupts,
            COMP_LSB => self.comp as u8,
            COMP_MSB => (self.comp >> 8) as u8,
            _ => 0,
        }
    }

    fn rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        lanes::read(u32::from(self.value(a.off, a.time)), a)
    }

    fn wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        /// The bits each of the time's registers keeps.
        const BITS: [u8; 7] = [0x7F, 0x7F, 0xFF, 0x3F, 0x1F, 0xFF, 0x07];
        self.catch_up(a.time, fx);
        if a.off & 3 != 0 {
            return;
        }
        let v = v as u8;
        let n = (a.off >> 2 & 7) as usize;
        match a.off {
            0x08 => self.time[2] = self.hours_from(v),
            0x28 => self.alarm[2] = self.hours_from(v),
            0x00..=0x18 => self.time[n] = v & BITS[n],
            0x20..=0x34 => self.alarm[n] = v & BITS[n],
            CTRL => {
                let now = self.clocks_by(a.time);
                if self.runs() {
                    self.count += (now - self.from) as i32;
                }
                self.from = now;
                self.ctrl = v & 0x7F;
                if v & ctrl::SET_COUNTER != 0 {
                    self.count = i32::from(self.comp & 0x7FFF);
                }
            }
            STATUS => {
                if v & status::ALARM != 0
                    && self.status & status::ALARM != 0
                    && let Some(net) = self.alarm_irq
                {
                    fx.lower(net);
                }
                self.status &= !(v & (status::ALARM | status::POWER_UP));
            }
            INTERRUPTS => self.interrupts = v & 0x0F,
            COMP_LSB => self.comp = self.comp & 0xFF00 | u16::from(v),
            _ => self.comp = self.comp & 0x00FF | u16::from(v) << 8,
        }
    }
}

regs! {
    /// The clock's registers.
    pub const REGS: RegTable<Rtc> = "OMAP1 RTC" {
        0x00 SECONDS       L1 off rw(Rtc::rd, Rtc::wr);
        0x04 MINUTES       L1 off rw(Rtc::rd, Rtc::wr);
        0x08 HOURS         L1 off rw(Rtc::rd, Rtc::wr);
        0x0C DAYS          L1 off rw(Rtc::rd, Rtc::wr);
        0x10 MONTHS        L1 off rw(Rtc::rd, Rtc::wr);
        0x14 YEARS         L1 off rw(Rtc::rd, Rtc::wr);
        0x18 WEEKS         L1 off rw(Rtc::rd, Rtc::wr);
        0x20 ALARM_SECONDS L1 off rw(Rtc::rd, Rtc::wr);
        0x24 ALARM_MINUTES L1 off rw(Rtc::rd, Rtc::wr);
        0x28 ALARM_HOURS   L1 off rw(Rtc::rd, Rtc::wr);
        0x2C ALARM_DAYS    L1 off rw(Rtc::rd, Rtc::wr);
        0x30 ALARM_MONTHS  L1 off rw(Rtc::rd, Rtc::wr);
        0x34 ALARM_YEARS   L1 off rw(Rtc::rd, Rtc::wr);
        0x40 RTC_CTRL      L1 off rw(Rtc::rd, Rtc::wr);
        0x44 RTC_STATUS    L1 off rw(Rtc::rd, Rtc::wr);
        0x48 RTC_INTERRUPTS L1 off rw(Rtc::rd, Rtc::wr);
        0x4C RTC_COMP_LSB  L1 off rw(Rtc::rd, Rtc::wr);
        0x50 RTC_COMP_MSB  L1 off rw(Rtc::rd, Rtc::wr);
    }
}

impl Device for Rtc {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.rtc`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.rtc",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        REGS.write(self, a, v, fx);
    }

    /// `RTC_STATUS_REG` needs the time: [`Rtc::value`] takes it.
    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        if off & !3 == STATUS {
            return None;
        }
        Some(lanes::peek(u32::from(self.value(off, Time::ZERO)), off, w))
    }

    fn reset(&mut self, kind: ResetKind, cx: &mut Ctx) {
        if kind != ResetKind::PowerOn {
            return;
        }
        if self.status & status::ALARM != 0
            && let Some(net) = self.alarm_irq
        {
            cx.fx.lower(net);
        }
        *self = Rtc::new(self.clock, self.timer_irq, self.alarm_irq);
    }
}

impl Timed for Rtc {
    fn next_due(&self) -> Time {
        if self.runs() {
            self.clock.edge_time(Time::ZERO, self.second_end())
        } else {
            Time::NEVER
        }
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
