// SPDX-License-Identifier: MPL-2.0

//! A Series 60 phone's clock: what it shows for a time it keeps.
//!
//! The phone keeps the times of its files and calls in universal time, and shows them by the offset its person set, an hour
//! on with daylight saving on \[C:run: a 7610 and a 6600 set to -3:00, +5:30 and +12:00, and with daylight saving on\].
//! The 7610's own Log leaves the half hour out: at +5:30 it shows a call half an hour earlier than the phone's clock was
//! then. The time here is the clock's. A message has its time of day as it is shown (`super::messages`).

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
    let mut v = Values::new(Some(file).filter(|f| f.len() == LEN)?);
    v.u8().filter(|n| *n == VERSION)?;
    // the country
    v.take(2)?;
    // seconds east of universal time, their lower half: of the numbers with it, one at most is of whole minutes and no
    // farther than a place is
    let low = i64::from(u16::from_le_bytes(*v.take(2)?.first_chunk()?));
    let offset = [low, low.checked_sub(0x1_0000)?]
        .into_iter()
        .find(|s| s.checked_rem(60) == Some(0) && s.abs() <= FARTHEST)?;
    // how dates, times and sums are written
    v.take(51)?;
    // the zones with daylight saving on, a bit each, and the phone's own
    let (saving, zone) = (v.u32()?, v.u32()?);
    let hour = if saving & (zone | HOME) == 0 { 0 } else { 3600 };
    offset.checked_add(hour)?.checked_mul(1_000_000)
}
