// SPDX-License-Identifier: MPL-2.0

//! The host's clocks, what a frontend paces by ([`crate::pace`]) and stamps the RTC file with, and the civil calendar a
//! date or a stamp is spelled and read by. A measurement of the host, never of the phone: nothing in a machine reads it.
//!
//! Behind two traits so each placement brings its own: [`HostTime`] (the wall and the calendar) and [`Sleep`] (a
//! blocking sleep: a native thread's; the web worker awaits a `setTimeout` instead). [`Native`] is `Instant`,
//! `SystemTime` and `thread::sleep`.
//!
//! No CPU time is read here: `--speed-every`'s meter is the command line's own, by the wall clock.

use std::time::Instant;

/// The host's clocks as a frontend reads them.
pub trait HostTime {
    /// Monotonic wall-clock microseconds from an arbitrary origin.
    fn wall_us(&self) -> u64;
    /// Seconds since 1970, UTC (the Unix time).
    fn unix_seconds(&self) -> i64;
}

/// A blocking sleep (native threads).
pub trait Sleep {
    /// Sleeps about `us` microseconds.
    fn sleep_us(&self, us: u64);
}

/// The native host's clocks: `Instant` from its creation, `SystemTime`, `thread::sleep`.
#[derive(Copy, Clone, Debug)]
pub struct Native {
    t0: Instant,
}

impl Default for Native {
    fn default() -> Self {
        Native::new()
    }
}

impl Native {
    /// The clocks, the wall's origin now.
    #[must_use]
    pub fn new() -> Native {
        Native { t0: Instant::now() }
    }
}

impl HostTime for Native {
    fn wall_us(&self) -> u64 {
        u64::try_from(self.t0.elapsed().as_micros()).unwrap_or(u64::MAX)
    }
    fn unix_seconds(&self) -> i64 {
        match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => i64::try_from(d.as_secs()).unwrap_or(i64::MAX),
            Err(e) => -i64::try_from(e.duration().as_secs()).unwrap_or(i64::MAX),
        }
    }
}

impl Sleep for Native {
    fn sleep_us(&self, us: u64) {
        std::thread::sleep(std::time::Duration::from_micros(us));
    }
}

/// Seconds since 1970 now (UTC): the system clock read once, here; `None` while it reads before 1970. Native only (a
/// web worker has no `SystemTime`).
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn unix_now() -> Option<u64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

/// The civil date (year, month 1–12, day 1–31) of a count of days since 1970-01-01, by the proleptic Gregorian
/// calendar (Howard Hinnant's `civil_from_days`: 400-year eras of 146,097 days, years counted from March so the leap
/// day ends the year).
#[must_use]
pub const fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    // a month is 1..=12 and a day 1..=31, so neither cast loses a bit
    (y, m as u32, d as u32)
}

/// The days since 1970-01-01 of a civil date, the inverse of [`civil_from_days`] (Howard Hinnant's
/// `days_from_civil`). The arithmetic alone: a caller checks its own month and day first.
#[must_use]
pub const fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The days since 1970-01-01 of a `YYYY-MM-DD` date, `None` for any other text or a date that is no day (`2026-02-30`,
/// `2026-13-01`).
#[must_use]
pub fn day_of_text(s: &str) -> Option<i64> {
    let shaped = s.len() == 10
        && s.bytes().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == b'-'
            } else {
                c.is_ascii_digit()
            }
        });
    if !shaped {
        return None;
    }
    let y: i64 = s.get(..4)?.parse().ok()?;
    let m: u32 = s.get(5..7)?.parse().ok()?;
    let d: u32 = s.get(8..)?.parse().ok()?;
    let days = days_from_civil(y, m, d);
    (civil_from_days(days) == (y, m, d)).then_some(days)
}

/// A count of days since 1970-01-01 as `YYYY-MM-DD`.
#[must_use]
pub fn date_text(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The civil date and time (UTC) of a count of seconds since 1970: [`civil_from_days`] and the time of day. A year
/// past `u32` reads 0.
#[must_use]
pub fn civil(unix: u64) -> (u32, u32, u32, u32, u32, u32) {
    let (y, m, d) = civil_from_days(i64::try_from(unix / 86_400).unwrap_or(0));
    let secs = unix % 86_400;
    let u = |v: u64| u32::try_from(v).unwrap_or(0);
    (
        u32::try_from(y).unwrap_or(0),
        m,
        d,
        u(secs / 3_600),
        u(secs / 60 % 60),
        u(secs % 60),
    )
}

/// The inverse of [`civil`]: seconds since 1970 of a civil date and time (UTC), `None` for one that is not a date
/// (a month past 1–12, a day past 1–31, an hour past 23, a minute past 59, a second past 60).
#[must_use]
pub fn unix_of(ymdhms: (u32, u32, u32, u32, u32, u32)) -> Option<i64> {
    let (y, m, d, h, mi, s) = ymdhms;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 60 {
        return None;
    }
    let days = days_from_civil(i64::from(y), m, d);
    Some(days * 86_400 + i64::from(h) * 3_600 + i64::from(mi) * 60 + i64::from(s))
}

/// A count of seconds since 1970 as its UTC stamp, `YYYY-MM-DDTHH:MM:SSZ` (RFC 3339), spelled by [`civil`].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Utc(pub u64);

impl std::fmt::Display for Utc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (y, mo, d, h, mi, s) = civil(self.0);
        write!(f, "{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The calendar at known instants: the epoch, a leap day, the instant a kept snapshot's name is tested with
    /// (`ngfxe-app-model`'s `folder`), the last second of 2099 and of a non-leap century's February.
    #[test]
    fn the_civil_date_of_known_instants() {
        assert_eq!(civil(0), (1970, 1, 1, 0, 0, 0));
        assert_eq!(civil(951_782_400), (2000, 2, 29, 0, 0, 0));
        assert_eq!(civil(1_790_000_000), (2026, 9, 21, 14, 13, 20));
        assert_eq!(civil(4_102_444_799), (2099, 12, 31, 23, 59, 59));
        assert_eq!(civil(4_107_542_399), (2100, 2, 28, 23, 59, 59));
        assert_eq!(civil(4_107_542_400), (2100, 3, 1, 0, 0, 0));
    }

    /// The day count and the civil date are each other's inverse across eras, before 1970 too, and a day after
    /// another is the next date.
    #[test]
    fn days_and_dates_are_inverses() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(days_from_civil(1969, 12, 31), -1);
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(-719_468), (0, 3, 1));
        assert_eq!(civil_from_days(days_from_civil(2028, 2, 29)), (2028, 2, 29));
        let mut prev = civil_from_days(-800_001);
        for days in -800_000..800_000 {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
            assert!((1..=12).contains(&m) && (1..=31).contains(&d));
            let next_month = (prev.0, prev.1 + 1, 1) == (y, m, d);
            let next_year = (prev.0 + 1, 1, 1) == (y, m, d) && prev.1 == 12;
            assert!((prev.0, prev.1, prev.2 + 1) == (y, m, d) || next_month || next_year);
            prev = (y, m, d);
        }
    }

    /// A civil date and time back to its seconds; what is not a date is `None`.
    /// A date is read only when it is a day, and printed as it is read.
    #[test]
    fn a_date_is_a_day() {
        for (t, days) in [("1970-01-01", 0), ("2000-02-29", 11_016), ("2099-12-31", 47_481)] {
            assert_eq!(day_of_text(t), Some(days), "{t}");
            assert_eq!(date_text(days), t);
        }
        for t in [
            "2026-13-45",
            "2026-02-30",
            "2026-00-10",
            "2026-1-01",
            "2026-01-00",
            "2200-02-29",
            "+026-01-01",
            "2026/01/01",
            "",
        ] {
            assert_eq!(day_of_text(t), None, "{t}");
        }
    }

    #[test]
    fn unix_of_inverts_civil() {
        for t in [0_u64, 951_782_400, 1_790_000_000, 4_102_444_799] {
            assert_eq!(unix_of(civil(t)), i64::try_from(t).ok());
        }
        assert_eq!(unix_of((1969, 12, 31, 23, 59, 59)), Some(-1));
        assert_eq!(unix_of((2026, 13, 1, 0, 0, 0)), None);
        assert_eq!(unix_of((2026, 1, 0, 0, 0, 0)), None);
        assert_eq!(unix_of((2026, 1, 1, 24, 0, 0)), None);
        assert_eq!(unix_of((2026, 1, 1, 0, 60, 0)), None);
        assert_eq!(unix_of((2026, 1, 1, 0, 0, 61)), None);
    }

    /// The stamp's text at known instants.
    #[test]
    fn utc_spells_the_civil_calendar() {
        assert_eq!(Utc(0).to_string(), "1970-01-01T00:00:00Z");
        assert_eq!(Utc(951_782_400).to_string(), "2000-02-29T00:00:00Z");
        assert_eq!(Utc(1_790_294_400 + 3_661).to_string(), "2026-09-25T01:01:01Z");
    }

    #[test]
    fn the_native_clocks_run() {
        let n = Native::new();
        let a = n.wall_us();
        n.sleep_us(1_000);
        assert!(n.wall_us() >= a + 900);
        assert!(n.unix_seconds() > 1_600_000_000);
        assert!(unix_now().is_some_and(|t| t > 1_600_000_000));
    }
}
