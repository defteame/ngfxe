// SPDX-License-Identifier: MPL-2.0

//! Calendars read: vCalendar 1.0 (the versit consortium's), which phones write, and iCalendar 2.0 (RFC 5545), which
//! calendars write today; and an entry or a to-do written as vCalendar 1.0, for a phone.
//!
//! A phone has no time zone: a time is taken by its digits, whatever zone the file names. Reading is lenient: what is
//! unknown is passed over.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::versit::{Property, properties, readable};
use super::{Calendar, Event, EventKind, Priority, Repeat, Todo, When, days_in, plain};

/// The entries and to-dos in `file`, in order; their places in the phone are not in it.
#[must_use]
pub fn read(file: &[u8]) -> Calendar {
    let lines = properties(&readable(file));
    let newer = lines
        .iter()
        .any(|p| p.name == "VERSION" && p.value.trim().starts_with('2'));
    let mut out = Calendar::default();
    // the entry's lines; an alarm of its own (iCalendar's VALARM) gives its time alone
    let mut body: Vec<&Property> = Vec::new();
    let (mut inside, mut alarm) = (false, false);
    for p in &lines {
        let what = p.value.trim().to_ascii_uppercase();
        match (p.name.as_str(), what.as_str()) {
            ("BEGIN", "VEVENT" | "VTODO") => {
                body.clear();
                (inside, alarm) = (true, false);
            }
            ("END", "VEVENT") if inside => {
                out.events.extend(event(&body, newer));
                inside = false;
            }
            ("END", "VTODO") if inside => {
                out.todos.push(todo(&body, newer));
                inside = false;
            }
            ("BEGIN", _) => alarm = true,
            ("END", _) => alarm = false,
            _ if inside && (!alarm || p.name == "TRIGGER") => body.push(p),
            _ => {}
        }
    }
    out
}

/// The first property `name` that says something.
fn find<'a>(body: &[&'a Property], name: &str) -> Option<&'a Property> {
    body.iter()
        .find(|p| p.name == name && !p.value.trim().is_empty())
        .copied()
}

fn text(body: &[&Property], name: &str, newer: bool) -> String {
    find(body, name).map_or_else(String::new, |p| String::from(p.whole(newer).trim()))
}

/// `20261207T103000`, `20261207T103000Z` or `20261207`.
fn time(s: &str) -> Option<When> {
    let digits: Vec<u8> = s
        .trim()
        .bytes()
        .filter(|b| !matches!(b, b'-' | b':' | b'T' | b'Z' | b't' | b'z'))
        .collect();
    let n = |from: usize, len: usize| -> Option<u16> {
        let d = digits.get(from..from.checked_add(len)?)?;
        core::str::from_utf8(d).ok()?.parse().ok()
    };
    let part = |from: usize| -> Option<u8> { n(from, 2)?.try_into().ok() };
    match digits.len() {
        8 => When::new(n(0, 4)?, part(4)?, part(6)?, 0, 0, 0),
        12 | 14 => When::new(n(0, 4)?, part(4)?, part(6)?, part(8)?, part(10)?, part(12).unwrap_or(0)),
        _ => None,
    }
}

/// Days since a day long ago, in the Gregorian calendar.
fn day(w: When) -> i64 {
    // years from March, so that a leap day is a year's last
    let (y, m) = if w.month > 2 {
        (i64::from(w.year), i64::from(w.month).saturating_sub(3))
    } else {
        (
            i64::from(w.year).saturating_sub(1),
            i64::from(w.month).saturating_add(9),
        )
    };
    let year_days = 153i64.saturating_mul(m).saturating_add(2).div_euclid(5);
    365i64
        .saturating_mul(y)
        .saturating_add(y.div_euclid(4))
        .saturating_sub(y.div_euclid(100))
        .saturating_add(y.div_euclid(400))
        .saturating_add(year_days)
        .saturating_add(i64::from(w.day))
}

fn minutes(w: When) -> i64 {
    day(w)
        .saturating_mul(1440)
        .saturating_add(i64::from(w.hour).saturating_mul(60))
        .saturating_add(i64::from(w.minute))
}

/// `at`, `before` minutes earlier; later, for fewer than none.
fn earlier(at: When, before: i32) -> Option<When> {
    let left = minutes(at).saturating_sub(i64::from(before));
    let (d, m) = (left.div_euclid(1440), left.rem_euclid(1440));
    // one day at a time from the day itself: an alarm is a few days away at most
    let mut back = day(at).saturating_sub(d);
    let mut on = at;
    while back < 0 {
        back = back.saturating_add(1);
        on = on.next_day();
    }
    let (mut y, mut mo, mut da) = (on.year, on.month, on.day);
    while back > 0 {
        back = back.saturating_sub(1);
        if da > 1 {
            da = da.saturating_sub(1);
            continue;
        }
        (y, mo) = if mo > 1 {
            (y, mo.saturating_sub(1))
        } else {
            (y.checked_sub(1)?, 12)
        };
        da = days_in(y, mo);
    }
    let (h, min) = (m.div_euclid(60), m.rem_euclid(60));
    When::new(y, mo, da, u8::try_from(h).ok()?, u8::try_from(min).ok()?, 0)
}

/// An entry; none without a date.
fn event(body: &[&Property], newer: bool) -> Option<Event> {
    let first = find(body, "DTSTART")?;
    let start = time(&first.value)?;
    let end = find(body, "DTEND").and_then(|p| time(&p.value));
    let days = first.value.trim().len() == 8 || first.says("DATE");
    let kind = kind(body).unwrap_or(if days { EventKind::Memo } else { EventKind::Meeting });
    let end = if days && newer {
        // iCalendar's end is the day after the last
        end.and_then(|e| {
            let mut last = start;
            for _ in 0..3_660 {
                let next = last.next_day();
                if next >= e {
                    break;
                }
                last = next;
            }
            (last > start).then_some(last)
        })
    } else {
        end
    };
    let (summary, about) = (text(body, "SUMMARY", newer), text(body, "DESCRIPTION", newer));
    let place = text(body, "LOCATION", newer);
    let (text, more) = if summary.is_empty() {
        (about, String::new())
    } else {
        (summary, about)
    };
    let (repeat, times) = find(body, "RRULE").map_or((None, 0), |p| rule(&p.value, start));
    Some(Event {
        location: 0,
        kind,
        text,
        detail: if kind == EventKind::Call { more } else { place },
        start: Some(start),
        end: end.filter(|e| *e > start),
        alarm: alarm(body, start),
        repeat: repeat.or(yearly(kind).then_some(Repeat::Yearly)),
        times,
        until: None, // the times say it
        without: body
            .iter()
            .filter(|p| p.name == "EXDATE")
            .flat_map(|p| p.value.split([';', ',']).filter_map(time))
            .collect(),
        born: None,
    })
}

/// Whether an entry of this kind comes each year by itself.
const fn yearly(kind: EventKind) -> bool {
    matches!(kind, EventKind::Birthday | EventKind::Anniversary)
}

/// What an entry says it is: the categories, or Symbian OS's own word for it. That has one for a birthday and an
/// anniversary; the category a phone without the word files a birthday under tells them apart.
fn kind(body: &[&Property]) -> Option<EventKind> {
    if text(body, "CATEGORIES", false).eq_ignore_ascii_case("SPECIAL OCCASION") {
        return Some(EventKind::Birthday);
    }
    const WORDS: [(&str, EventKind); 10] = [
        ("MEETING", EventKind::Meeting),
        ("APPOINTMENT", EventKind::Meeting),
        ("PHONE CALL", EventKind::Call),
        ("CALL", EventKind::Call),
        ("BIRTHDAY", EventKind::Birthday),
        ("ANNIVERSARY", EventKind::Anniversary),
        ("REMINDER", EventKind::Reminder),
        ("MEMO", EventKind::Memo),
        ("EVENT", EventKind::Memo),
        ("MISCELLANEOUS", EventKind::Memo),
    ];
    ["X-EPOCAGENDAENTRYTYPE", "CATEGORIES"].iter().find_map(|name| {
        let said = find(body, name)?.value.to_ascii_uppercase();
        said.split([',', ';'])
            .find_map(|w| WORDS.iter().find(|(name, _)| *name == w.trim()).map(|(_, k)| *k))
    })
}

/// How many minutes before `at` the entry calls, fewer than none for after it: vCalendar gives the time, iCalendar
/// mostly how long before.
fn alarm(body: &[&Property], at: When) -> Option<i32> {
    let absolute = |p: &Property| {
        let t = time(p.value.split(';').next()?)?;
        i32::try_from(minutes(at).saturating_sub(minutes(t))).ok()
    };
    if let Some(p) = find(body, "AALARM").or_else(|| find(body, "DALARM")) {
        return absolute(p);
    }
    let p = find(body, "TRIGGER")?;
    let v = p.value.trim().to_ascii_uppercase();
    let Some(length) = v.trim_start_matches(['-', '+']).strip_prefix('P') else {
        return absolute(p);
    };
    let (mut all, mut n) = (0i32, 0u32);
    for c in length.chars() {
        if let Some(d) = c.to_digit(10) {
            n = n.saturating_mul(10).saturating_add(d);
            continue;
        }
        let each = match c {
            'W' => 10_080,
            'D' => 1_440,
            'H' => 60,
            'M' => 1,
            _ => 0,
        };
        all = all.saturating_add(i32::try_from(n.saturating_mul(each)).unwrap_or(i32::MAX));
        n = 0;
    }
    Some(if v.starts_with('-') { all } else { all.saturating_neg() })
}

/// How often an entry comes again, and how many times (0: without an end), from a rule of either format.
fn rule(value: &str, start: When) -> (Option<Repeat>, u16) {
    let v = value.trim().to_ascii_uppercase();
    let (every, count, until) = if v.contains("FREQ=") {
        let get = |k: &str| v.split(';').find_map(|p| p.strip_prefix(k)).unwrap_or("");
        let n = get("INTERVAL=").parse().unwrap_or(1u16).max(1);
        let every = match get("FREQ=") {
            "HOURLY" => Repeat::Hours(n),
            "DAILY" => Repeat::Hours(n.saturating_mul(24)),
            "WEEKLY" => Repeat::Hours(n.saturating_mul(168)),
            "MONTHLY" => Repeat::Monthly,
            "YEARLY" => Repeat::Yearly,
            _ => return (None, 0),
        };
        (every, get("COUNT=").parse().ok(), time(get("UNTIL=")))
    } else {
        // `D1 #5`, `W2 MO #0`, `MD1 7 20271231T000000`: the unit and the interval, more of the rule, and the end
        let mut words = v.split_whitespace();
        let first = words.next().unwrap_or("");
        let unit = first.trim_end_matches(|c: char| c.is_ascii_digit());
        let n = first
            .strip_prefix(unit)
            .and_then(|n| n.parse().ok())
            .unwrap_or(1u16)
            .max(1);
        let every = match unit {
            "D" => Repeat::Hours(n.saturating_mul(24)),
            "W" => Repeat::Hours(n.saturating_mul(168)),
            "MD" | "MP" if n == 12 => Repeat::Yearly,
            "MD" | "MP" => Repeat::Monthly,
            "YM" | "YD" => Repeat::Yearly,
            _ => return (None, 0),
        };
        let last = words.last().unwrap_or("");
        // without a number a rule means twice
        match last.strip_prefix('#') {
            Some(n) => (every, n.parse().ok(), None),
            None => match time(last) {
                Some(t) => (every, None, Some(t)),
                None => (every, Some(2), None),
            },
        }
    };
    // the formats count how often it comes, the phone how often it comes again
    let times = match (count, until) {
        (Some(n), _) => u32::from(u16::saturating_sub(n, 1)),
        (None, Some(t)) if t >= start => {
            let ahead = minutes(t).saturating_sub(minutes(start));
            let months = i64::from(t.year)
                .saturating_sub(i64::from(start.year))
                .saturating_mul(12)
                .saturating_add(i64::from(t.month))
                .saturating_sub(i64::from(start.month))
                .saturating_sub(i64::from(t.day < start.day));
            let n = match every {
                Repeat::Hours(h) => ahead.div_euclid(i64::from(h.max(1)).saturating_mul(60)),
                Repeat::Monthly => months,
                Repeat::Yearly => months.div_euclid(12),
            };
            u32::try_from(n).unwrap_or(0)
        }
        (None, Some(_)) => 0,
        (None, None) => return (Some(every), 0),
    };
    match u16::try_from(times).unwrap_or(u16::MAX) {
        // it comes once: it doesn't come again
        0 if count != Some(0) => (None, 0),
        n => (Some(every), n),
    }
}

/// A to-do.
fn todo(body: &[&Property], newer: bool) -> Todo {
    let due = find(body, "DUE")
        .or_else(|| find(body, "DTSTART"))
        .and_then(|p| time(&p.value))
        // a to-do without a day has the first of the phone's calendar: the 6220's, the 5140's [C:run]
        .filter(|&d| ![1980, 2002].contains(&d.year) || (d.month, d.day, d.hour, d.minute) != (1, 1, 0, 0));
    let summary = text(body, "SUMMARY", newer);
    let number = find(body, "PRIORITY").and_then(|p| p.value.trim().parse::<u8>().ok());
    Todo {
        location: 0,
        text: if summary.is_empty() {
            text(body, "DESCRIPTION", newer)
        } else {
            summary
        },
        due,
        // iCalendar has nine, a phone writes its own three
        priority: match (number, newer) {
            (Some(1..=4), true) | (Some(1), false) => Priority::High,
            (Some(6..=9), true) | (Some(3..=9), false) => Priority::Low,
            _ => Priority::Medium,
        },
        done: find(body, "COMPLETED").is_some()
            || find(body, "STATUS").is_some_and(|p| p.value.trim().eq_ignore_ascii_case("COMPLETED")),
        // a phone's to-do calls when it is due at the latest
        alarm: due.and_then(|d| alarm(body, d)).map(|m| u32::try_from(m).unwrap_or(0)),
    }
}

/// `20261207T103000`.
fn basic(w: When) -> String {
    format!("{w}").replace(['-', ':'], "")
}

/// The property `name` with `text`, where that says something: as it is, or in UTF-8 quoted where it needs it.
fn line(out: &mut String, name: &str, text: &str) {
    let t = plain(text);
    let t = t.trim();
    if t.is_empty() {
        return;
    }
    if t.bytes()
        .all(|b| matches!(b, b' '..=b'~') && !matches!(b, b';' | b'\\' | b'='))
    {
        out.push_str(&format!("{name}:{t}\r\n"));
        return;
    }
    out.push_str(&format!("{name};CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:"));
    out.push_str(&quoted(&t.replace('\n', "\r\n")));
    out.push_str("\r\n");
}

/// `text` as quoted-printable in one line: letters, digits and what no format gives a meaning to stay as they are.
#[must_use]
pub(super) fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b' ' | b'.' | b',' | b'-' | b'/' | b'(' | b')' | b'+' | b'?' | b'!')
        {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("={b:02X}"));
        }
    }
    out
}

/// `body` as a calendar of its own.
fn whole(body: &str) -> String {
    format!("BEGIN:VCALENDAR\r\nVERSION:1.0\r\n{body}END:VCALENDAR\r\n")
}

/// The entry `e` as a vCalendar of its own; none without a date.
#[must_use]
pub fn write_event(e: &Event) -> Option<String> {
    let start = e.start?;
    let mut out = String::from("BEGIN:VEVENT\r\n");
    line(
        &mut out,
        "SUMMARY",
        if e.text.trim().is_empty() {
            e.kind.name()
        } else {
            &e.text
        },
    );
    let detail = if e.kind == EventKind::Call {
        "DESCRIPTION"
    } else {
        "LOCATION"
    };
    line(&mut out, detail, &e.detail);
    out.push_str(&format!("DTSTART:{}\r\n", basic(start)));
    out.push_str(&format!("DTEND:{}\r\n", basic(e.end.unwrap_or(start))));
    let (category, symbian) = match e.kind {
        EventKind::Meeting => ("MEETING", "APPOINTMENT"),
        EventKind::Call => ("PHONE CALL", "APPOINTMENT"),
        EventKind::Birthday | EventKind::Anniversary => ("SPECIAL OCCASION", "ANNIVERSARY"),
        EventKind::Memo => ("MISCELLANEOUS", "EVENT"),
        EventKind::Reminder => ("REMINDER", "REMINDER"),
    };
    out.push_str(&format!("CATEGORIES:{category}\r\nX-EPOCAGENDAENTRYTYPE:{symbian}\r\n"));
    if let Some(t) = e.alarm.and_then(|m| earlier(start, m)) {
        out.push_str(&format!("AALARM:{};;0;\r\n", basic(t)));
    }
    if let Some(r) = e.repeat {
        let every = match r {
            Repeat::Yearly => format!("YM1 {}", start.month),
            Repeat::Monthly => format!("MD1 {}", start.day),
            Repeat::Hours(h) if h > 0 && h.is_multiple_of(168) => format!("W{}", h.wrapping_div(168)),
            Repeat::Hours(h) => format!("D{}", h.div_ceil(24).max(1)),
        };
        let end = match (e.times, e.until) {
            (0, None) => String::from("#0"),
            (0, Some(last)) => basic(When {
                hour: 23,
                minute: 59,
                second: 59,
                ..last
            }),
            (n, _) => format!("#{}", u32::from(n).saturating_add(1)),
        };
        out.push_str(&format!("RRULE:{every} {end}\r\n"));
    }
    if !e.without.is_empty() {
        let days: Vec<String> = e.without.iter().map(|d| basic(*d)).collect();
        out.push_str(&format!("EXDATE:{}\r\n", days.join(";")));
    }
    out.push_str("END:VEVENT\r\n");
    Some(whole(&out))
}

/// The to-do `t` as a vCalendar of its own.
#[must_use]
pub fn write_todo(t: &Todo) -> String {
    let mut out = String::from("BEGIN:VTODO\r\n");
    line(
        &mut out,
        "SUMMARY",
        if t.text.trim().is_empty() { "To-do" } else { &t.text },
    );
    if let Some(due) = t.due {
        out.push_str(&format!("DUE:{}\r\n", basic(due)));
        if let Some(a) = t.alarm.and_then(|m| earlier(due, i32::try_from(m).ok()?)) {
            out.push_str(&format!("AALARM:{};;0;\r\n", basic(a)));
        }
    }
    let priority = match t.priority {
        Priority::High => 1,
        Priority::Medium => 2,
        Priority::Low => 3,
    };
    let status = if t.done { "COMPLETED" } else { "NEEDS ACTION" };
    out.push_str(&format!("PRIORITY:{priority}\r\nSTATUS:{status}\r\nEND:VTODO\r\n"));
    whole(&out)
}

#[cfg(test)]
mod tests {
    use super::super::tests::at;
    use super::*;

    fn one(lines: &str) -> Event {
        let newer = if lines.contains("FREQ=") || lines.contains("TRIGGER") || lines.contains("VALUE=DATE") {
            "2.0"
        } else {
            "1.0"
        };
        let file =
            format!("BEGIN:VCALENDAR\r\nVERSION:{newer}\r\nBEGIN:VEVENT\r\n{lines}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n");
        read(file.as_bytes()).events.remove(0)
    }

    #[test]
    fn a_phone_s_entry_is_read() {
        let e = one(
            "SUMMARY;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:Jos=C3=A9\r\nLOCATION:Town\r\n\
             DTSTART:20261207T103000\r\nDTEND:20261207T113000\r\nCATEGORIES:MEETING\r\n\
             AALARM:20261207T101500;;0;\r\nRRULE:W1 MO #5",
        );
        assert_eq!(
            (e.kind, e.text.as_str(), e.detail.as_str()),
            (EventKind::Meeting, "Jos\u{e9}", "Town")
        );
        assert_eq!(
            (e.start, e.end),
            (Some(at("2026-12-07T10:30:00")), Some(at("2026-12-07T11:30:00")))
        );
        assert_eq!((e.alarm, e.repeat, e.times), (Some(15), Some(Repeat::Hours(168)), 4));
        let e = one("DESCRIPTION:Mum\r\nDTSTART:20261224T000000\r\nX-EPOCAGENDAENTRYTYPE:ANNIVERSARY");
        assert_eq!(
            (e.kind, e.text.as_str(), e.repeat),
            (EventKind::Anniversary, "Mum", Some(Repeat::Yearly))
        );
        let e = one("DTSTART:20261229T000000\r\nCATEGORIES:MISCELLANEOUS\r\nSUMMARY:Holiday");
        assert_eq!((e.kind, e.text.as_str()), (EventKind::Memo, "Holiday"));
        let e = one(
            "SUMMARY:Ann\r\nDTSTART:20261224T000000\r\nCATEGORIES:SPECIAL OCCASION\r\n\
             X-EPOCAGENDAENTRYTYPE:ANNIVERSARY\r\nAALARM:20261224T080000;;0;\r\n\
             EXDATE:20271224T000000;20291224T000000",
        );
        assert_eq!((e.kind, e.alarm), (EventKind::Birthday, Some(-480)));
        assert_eq!(e.without, [at("2027-12-24T00:00:00"), at("2029-12-24T00:00:00")]);
    }

    #[test]
    fn a_calendar_of_today_is_read() {
        let e = one("DTSTART;TZID=Europe/Kyiv:20261230T090000\r\nSUMMARY:Bins\\, green\r\n\
             RRULE:FREQ=DAILY;INTERVAL=2;UNTIL=20270103T090000Z\r\nBEGIN:VALARM\r\nDESCRIPTION:no\r\n\
             TRIGGER:-P1DT1H30M\r\nEND:VALARM");
        assert_eq!(
            (e.text.as_str(), e.start),
            ("Bins, green", Some(at("2026-12-30T09:00:00")))
        );
        assert_eq!((e.alarm, e.repeat, e.times), (Some(1530), Some(Repeat::Hours(48)), 2));
        // the end is the day after the last
        let e = one("DTSTART;VALUE=DATE:20261230\r\nDTEND;VALUE=DATE:20270102\r\nSUMMARY:Trip");
        assert_eq!((e.kind, e.end), (EventKind::Memo, Some(at("2027-01-01T00:00:00"))));
        let e = one(
            "DTSTART;VALUE=DATE:20261230\r\nDTEND;VALUE=DATE:20261231\r\nSUMMARY:Day\r\n\
             BEGIN:VALARM\r\nTRIGGER:PT8H\r\nEND:VALARM",
        );
        assert_eq!((e.end, e.alarm), (None, Some(-480)));
    }

    #[test]
    fn to_dos_are_read() {
        let c = read(
            b"BEGIN:VCALENDAR\nVERSION:1.0\nBEGIN:VTODO\nSUMMARY:Milk\nDUE:20261207T090000\nPRIORITY:1\n\
              STATUS:NEEDS ACTION\nEND:VTODO\nBEGIN:VTODO\nDESCRIPTION:Tea\nCOMPLETED:20261201T000000\nEND:VTODO\n\
              END:VCALENDAR\n",
        );
        let all: Vec<_> = c
            .todos
            .iter()
            .map(|t| (t.text.as_str(), t.due.is_some(), t.priority, t.done))
            .collect();
        assert_eq!(
            all,
            [
                ("Milk", true, Priority::High, false),
                ("Tea", false, Priority::Medium, true)
            ]
        );
        // two builds of the 6220 on a to-do without a day
        for due in ["19800101T000000", "20020101T252500"] {
            let file = whole(&format!("BEGIN:VTODO\r\nSUMMARY:Milk\r\nDUE:{due}\r\nEND:VTODO\r\n"));
            assert_eq!(read(file.as_bytes()).todos.remove(0).due, None, "{due}");
        }
    }

    /// What is written for a phone reads back as it was.
    #[test]
    fn what_is_written_is_read() {
        let e = Event {
            kind: EventKind::Meeting,
            text: String::from("Lunch; with \u{416}\nand tea"),
            detail: String::from("Jos\u{e9}"),
            start: Some(at("2026-03-01T00:30:00")),
            end: Some(at("2026-03-01T01:30:00")),
            alarm: Some(1470),
            repeat: Some(Repeat::Hours(336)),
            times: 3,
            ..Event::default()
        };
        let file = write_event(&e).unwrap();
        assert!(file.contains("AALARM:20260228T000000;;0;\r\nRRULE:W2 #4\r\n"), "{file}");
        let mut back = read(file.as_bytes()).events.remove(0);
        back.text = back.text.replace("\r\n", "\n");
        assert_eq!(back, e);
        // a last day in place of a number of times, days left out, and an alarm after the entry has begun
        let e = Event {
            times: 0,
            until: Some(at("2026-04-15T00:00:00")),
            without: alloc::vec![at("2026-03-15T00:30:00"), at("2026-03-29T00:30:00")],
            alarm: Some(-1470),
            ..e
        };
        let file = write_event(&e).unwrap();
        assert!(
            file.contains(
                "AALARM:20260302T010000;;0;\r\nRRULE:W2 20260415T235959\r\nEXDATE:20260315T003000;20260329T003000\r\n"
            ),
            "{file}"
        );
        let back = read(file.as_bytes()).events.remove(0);
        assert_eq!((back.alarm, back.times, &back.without), (e.alarm, 3, &e.without));
        let t = Todo {
            text: String::from("Milk"),
            due: Some(at("2027-01-01T09:00:00")),
            priority: Priority::Low,
            done: true,
            alarm: Some(60),
            ..Todo::default()
        };
        assert_eq!(read(write_todo(&t).as_bytes()).todos, [t]);
    }

    #[test]
    fn nonsense_is_passed_over() {
        for s in [
            "",
            "BEGIN:VEVENT",
            "BEGIN:VEVENT\nDTSTART:2026\nEND:VEVENT",
            "END:VEVENT\nEND:VTODO",
        ] {
            assert_eq!(read(s.as_bytes()), Calendar::default(), "{s}");
        }
        assert_eq!(rule("FREQ=SECONDLY", at("2026-01-01T00:00:00")), (None, 0));
        assert_eq!(rule("D1 #1", at("2026-01-01T00:00:00")), (None, 0));
        assert_eq!(
            rule("MD1 7 20260607T000000", at("2026-01-07T00:00:00")),
            (Some(Repeat::Monthly), 5)
        );
    }
}
