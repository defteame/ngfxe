// SPDX-License-Identifier: MPL-2.0

//! Dates and spans in the words xtask prints them in, by the host's one civil calendar (`ngfxe_host::clock`): a UTC
//! stamp a person reads (`2026-10-12 19:03:05 UTC`), a day (`2026-10-29`), a span (`12 min`).

use ngfxe_host::clock;
pub(crate) use ngfxe_host::clock::date_text;

/// Seconds since the Unix epoch as a UTC date and time (`2026-10-12 19:03:05 UTC`).
pub(crate) fn utc(secs: u64) -> String {
    let (y, mo, d, h, mi, s) = clock::civil(secs);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02} UTC")
}

/// A span of seconds as a person says it: `45 s`, `12 min`, `2 h 5 min`.
pub(crate) fn span(secs: u64) -> String {
    const MINUTES: u64 = 2 * 60;
    const HOURS: u64 = 2 * 60 * 60;
    match secs {
        0..MINUTES => format!("{secs} s"),
        MINUTES..HOURS => format!("{} min", secs / 60),
        _ => format!("{} h {} min", secs / 3600, secs % 3600 / 60),
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_host::clock::days_from_civil;

    use super::{date_text, span, utc};

    #[test]
    fn dates_and_spans_read_as_people_write_them() {
        assert_eq!(utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(utc(1_791_832_985), "2026-10-12 19:23:05 UTC");
        assert_eq!(utc(951_782_400), "2000-02-29 00:00:00 UTC");
        assert_eq!(date_text(days_from_civil(2026, 10, 29)), "2026-10-29");
        assert_eq!(date_text(days_from_civil(2028, 2, 29)), "2028-02-29");
        assert_eq!(span(45), "45 s");
        assert_eq!(span(720), "12 min");
        assert_eq!(span(7_500), "2 h 5 min");
    }
}
