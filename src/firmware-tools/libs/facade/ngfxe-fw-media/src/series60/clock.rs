// SPDX-License-Identifier: MPL-2.0

//! A Series 60 phone's clock: what it shows for a time it keeps.
//!
//! The phone keeps the times of its files and calls in universal time, and shows them by the offset its person set, an hour
//! on with daylight saving on \[C:run: a 7610 and a 6600 set to -3:00, +5:30 and +12:00, and with daylight saving on\].
//! The 7610's own Log leaves the half hour out: at +5:30 it shows a call half an hour earlier than the phone's clock was
//! then. The time here is the clock's. A message has its time of day as it is shown (`super::messages`).
//!
//! A 9500's calendar goes by its home city's daylight saving instead ([`Home`]), whatever is set of it \[C:run: a 9500 at
//! home in London, Chicago, Sydney and Mumbai, and in London with daylight saving set on in January\].

use ngfxe_fmt_symbian::store::Values;
use ngfxe_media::personal::When;

use crate::entry::PhoneTime;

/// The setting's file.
pub(super) const FILE: [&str; 3] = ["System", "Bootdata", "LocaleData.D01"];
/// Its length, and its version, its first byte.
const LEN: usize = 75;
const VERSION: u8 = 2;
/// The bit of the phone's own zone among those with daylight saving on, whichever zone that is.
const HOME: u32 = 0x4000_0000;
/// The phone's own zone where its summers are Europe's, the north's (America's) and the south's; of any other there are none.
const EUROPE: u32 = 1;
const NORTH: u32 = 2;
const SOUTH: u32 = 4;
/// The minutes of a day.
const DAY: i64 = 24 * 60;
/// The minutes from Symbian OS's first year to 1 January 1980, which its days are counted from.
const SINCE: i64 = 1_041_396_480;
/// The farthest a place's time is from universal time, seconds.
const FARTHEST: i64 = 14 * 3600;

/// What the phone adds to a time it keeps, microseconds; `None` where its setting does not read, and no time can be told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Clock(Option<i64>);

impl Clock {
    /// Adds nothing: for a time of day that is kept as it is shown.
    pub(super) const AS_KEPT: Clock = Clock(Some(0));

    /// The clock by the setting's `file`; a phone that has none yet shows universal time.
    pub(super) fn of(file: Option<&[u8]>) -> Clock {
        let Some(file) = file else { return Clock::AS_KEPT };
        Clock(added(file))
    }

    /// The time `micros`, as Symbian OS counts it, on this clock.
    pub(super) fn time(self, micros: u64) -> Option<PhoneTime> {
        PhoneTime::of_symbian(micros.checked_add_signed(self.0?)?)
    }

    /// The same, as a record of a person's has it.
    pub(super) fn when(self, micros: i64) -> Option<When> {
        let t = self.time(u64::try_from(micros).ok()?)?;
        When::new(t.year, t.month, t.day, t.hour, t.minute, t.second)
    }
}

/// What a clock set by `file` adds, microseconds.
fn added(file: &[u8]) -> Option<i64> {
    let set = Set::read(file)?;
    let hour = if set.saving & (set.zone | HOME) == 0 { 0 } else { 3600 };
    set.offset.checked_add(hour)?.checked_mul(1_000_000)
}

/// What the setting says of the time.
#[derive(Clone, Copy, Debug)]
struct Set {
    /// Seconds east of universal time.
    offset: i64,
    /// The zones with daylight saving on, a bit each, and the phone's own.
    saving: u32,
    zone: u32,
}

impl Set {
    fn read(file: &[u8]) -> Option<Set> {
        let mut v = Values::new(Some(file).filter(|f| f.len() == LEN)?);
        v.u8().filter(|n| *n == VERSION)?;
        // the country
        v.take(2)?;
        // the offset's lower half: of the numbers with it, one at most is of whole minutes and no farther than a place is
        let low = i64::from(u16::from_le_bytes(*v.take(2)?.first_chunk()?));
        let offset = [low, low.checked_sub(0x1_0000)?]
            .into_iter()
            .find(|s| s.checked_rem(60) == Some(0) && s.abs() <= FARTHEST)?;
        // how dates, times and sums are written
        v.take(51)?;
        Some(Set {
            offset,
            saving: v.u32()?,
            zone: v.u32()?,
        })
    }
}

/// The city a phone is at home in, by the days on which daylight saving begins and ends there.
#[derive(Clone, Copy, Debug)]
pub(super) struct Home(Set);

impl Home {
    /// The one in the setting's `file`; `None` where there is none yet, or it does not read.
    pub(super) fn of(file: Option<&[u8]>) -> Option<Home> {
        Set::read(file?).map(Home)
    }

    /// What its clocks add to universal time at the `minute` of the day numbered `day`, minutes.
    pub(super) fn adds(self, (day, minute): (u16, u16)) -> Option<i64> {
        let own = self.0.offset.checked_div(60)?;
        let there = i64::from(day)
            .checked_mul(DAY)?
            .checked_add(i64::from(minute))?
            .checked_add(own)?
            .div_euclid(DAY);
        let date = on(there, 0)?;
        // the last Sunday until then, by its day in this month: none yet where it is not above 0. Day 0 was a Tuesday
        let sunday = i64::from(date.day).checked_sub(there.checked_add(2)?.rem_euclid(7))?;
        let begins = if self.0.zone == NORTH { (4, 1) } else { (3, 25) };
        let summer = (date.month, sunday) >= begins && (date.month, sunday) < (10, 25);
        let saves = match self.0.zone {
            EUROPE | NORTH => summer,
            SOUTH => !summer,
            _ => false,
        };
        own.checked_add(if saves { 60 } else { 0 })
    }
}

/// So many minutes after the beginning of the day numbered `day`, counted from 1 January 1980.
pub(super) fn on(day: i64, minutes: i64) -> Option<When> {
    let since = SINCE.checked_add(day.checked_mul(DAY)?)?.checked_add(minutes)?;
    Clock::AS_KEPT.when(since.checked_mul(60_000_000)?)
}
