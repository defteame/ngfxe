// SPDX-License-Identifier: MPL-2.0

//! The calendar and the to-do list as iCalendar 2.0 (RFC 5545), in UTF-8, as calendars import it.
//!
//! The times are floating (the phone has no time zone): ten o'clock on the phone is ten o'clock wherever the file is
//! opened. Entries for whole days are dates, and their end is the day after their last, as the format has it.

use alloc::format;
use alloc::string::String;

use super::{Calendar, Event, EventKind, Priority, Repeat, Todo, When, fold, value};

/// The calendar's entries and to-dos as one file, written at `made`, a time in UTC. The notes are no part of it.
#[must_use]
pub fn write(c: &Calendar, made: When) -> String {
    let mut out = String::new();
    for l in [
        "BEGIN:VCALENDAR",
        "VERSION:2.0",
        "PRODID:-//ngfxe//A phone's calendar//EN",
        "CALSCALE:GREGORIAN",
    ] {
        fold(&mut out, l);
    }
    for e in &c.events {
        event(&mut out, e, made);
    }
    for t in &c.todos {
        todo(&mut out, t, made);
    }
    fold(&mut out, "END:VCALENDAR");
    out
}

/// `20261207T103000`.
fn basic(w: When) -> String {
    format!("{w}").replace(['-', ':'], "")
}

/// `20261207`.
fn date(w: When) -> String {
    basic(w).split('T').next().unwrap_or_default().into()
}

/// The entry's id: the same each time the phone is exported, so that a calendar that takes the file twice has the entry
/// once, and not another phone's of the same number.
fn uid(out: &mut String, what: &str, location: u32, text: &str, time: &str) {
    let h = ngfxe_digest::fnv::fnv1a64_of(format!("{location}\n{time}\n{text}").as_bytes());
    fold(out, &format!("UID:{what}-{h:016x}@ngfxe.com"));
}

/// The property `name` with `text` as its value, where that is not empty.
fn line(out: &mut String, name: &str, text: &str) {
    let v = value(text);
    if !v.is_empty() {
        fold(out, &format!("{name}:{v}"));
    }
}

/// An entry. One without a date has no place in a calendar and is left out.
fn event(out: &mut String, e: &Event, made: When) {
    let Some(mut start) = e.start else { return };
    let end = e.end.filter(|end| *end > start);
    if let (EventKind::Birthday, Some(born)) = (e.kind, e.born) {
        // the phone keeps this year's date and the year of birth apart
        start = When::new(born, start.month, start.day, 0, 0, 0).unwrap_or(start);
    }
    fold(out, "BEGIN:VEVENT");
    uid(out, "event", e.location, &e.text, &basic(start));
    fold(out, &format!("DTSTAMP:{}Z", basic(made)));
    if e.kind.whole_days() {
        let last = end.filter(|_| e.kind != EventKind::Birthday).unwrap_or(start);
        fold(out, &format!("DTSTART;VALUE=DATE:{}", date(start)));
        fold(out, &format!("DTEND;VALUE=DATE:{}", date(last.next_day())));
    } else {
        fold(out, &format!("DTSTART:{}", basic(start)));
        if let Some(end) = end {
            fold(out, &format!("DTEND:{}", basic(end)));
        }
    }
    let title = match (e.text.trim().is_empty(), e.detail.trim().is_empty()) {
        (false, _) => e.text.as_str(),
        (true, false) if e.kind == EventKind::Call => e.detail.as_str(),
        _ => e.kind.name(),
    };
    line(out, "SUMMARY", title);
    if e.kind == EventKind::Call {
        line(out, "DESCRIPTION", &e.detail);
    } else {
        line(out, "LOCATION", &e.detail);
    }
    line(out, "CATEGORIES", e.kind.name());
    if let Some(r) = e.repeat.or((e.kind == EventKind::Birthday).then_some(Repeat::Yearly)) {
        let every = match r {
            Repeat::Yearly => String::from("FREQ=YEARLY"),
            Repeat::Monthly => String::from("FREQ=MONTHLY"),
            Repeat::Hours(h) if h.is_multiple_of(168) && h > 0 => interval("WEEKLY", h.wrapping_div(168)),
            Repeat::Hours(h) if h.is_multiple_of(24) && h > 0 => interval("DAILY", h.wrapping_div(24)),
            Repeat::Hours(h) => interval("HOURLY", h.max(1)),
        };
        // the phone counts how often it comes again, the format how often it comes
        let end = match (e.times, e.until) {
            (0, None) => String::new(),
            (0, Some(last)) if e.kind.whole_days() => format!(";UNTIL={}", date(last)),
            (0, Some(last)) => format!(";UNTIL={}T235959", date(last)),
            (n, _) => format!(";COUNT={}", u32::from(n).saturating_add(1)),
        };
        fold(out, &format!("RRULE:{every}{end}"));
    }
    for day in &e.without {
        fold(
            out,
            &if e.kind.whole_days() {
                format!("EXDATE;VALUE=DATE:{}", date(*day))
            } else {
                format!("EXDATE:{}", basic(*day))
            },
        );
    }
    alarm(out, e.alarm, title);
    fold(out, "END:VEVENT");
}

/// `FREQ=WEEKLY;INTERVAL=2`; an interval of one is not written.
fn interval(freq: &str, n: u16) -> String {
    match n {
        1 => format!("FREQ={freq}"),
        n => format!("FREQ={freq};INTERVAL={n}"),
    }
}

/// A to-do.
fn todo(out: &mut String, t: &Todo, made: When) {
    fold(out, "BEGIN:VTODO");
    uid(out, "todo", t.location, &t.text, &t.due.map(basic).unwrap_or_default());
    fold(out, &format!("DTSTAMP:{}Z", basic(made)));
    if let Some(due) = t.due {
        fold(out, &format!("DUE:{}", basic(due)));
    }
    line(out, "SUMMARY", if t.text.trim().is_empty() { "To-do" } else { &t.text });
    let priority = match t.priority {
        Priority::High => 1,
        Priority::Medium => 5,
        Priority::Low => 9,
    };
    fold(out, &format!("PRIORITY:{priority}"));
    fold(
        out,
        if t.done {
            "STATUS:COMPLETED"
        } else {
            "STATUS:NEEDS-ACTION"
        },
    );
    if t.done {
        fold(out, "PERCENT-COMPLETE:100");
    }
    if t.due.is_some() {
        alarm(out, t.alarm.and_then(|m| i32::try_from(m).ok()), &t.text);
    }
    fold(out, "END:VTODO");
}

/// An alarm `before` minutes ahead of what it is for, or after it for fewer than none.
fn alarm(out: &mut String, before: Option<i32>, text: &str) {
    let Some(m) = before else { return };
    let trigger = format!("TRIGGER:{}PT{}M", if m > 0 { "-" } else { "" }, m.unsigned_abs());
    fold(out, "BEGIN:VALARM");
    fold(out, "ACTION:DISPLAY");
    line(out, "DESCRIPTION", if text.trim().is_empty() { "Alarm" } else { text });
    fold(out, &trigger);
    fold(out, "END:VALARM");
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;
    use alloc::vec;
    use alloc::vec::Vec;

    use super::super::tests::{at, sample};
    use super::*;

    /// The lines between `BEGIN:VCALENDAR`'s head and its end.
    fn body(c: &Calendar) -> Vec<String> {
        let all = write(c, at("2026-12-07T09:00:00"));
        // the ids are checked apart
        let lines: Vec<String> = all
            .split("\r\n")
            .filter(|l| !l.starts_with("UID:"))
            .map(String::from)
            .collect();
        let body = lines.strip_prefix(&[
            "BEGIN:VCALENDAR".to_string(),
            "VERSION:2.0".to_string(),
            "PRODID:-//ngfxe//A phone's calendar//EN".to_string(),
            "CALSCALE:GREGORIAN".to_string(),
        ]);
        let end = ["END:VCALENDAR".to_string(), String::new()];
        body.and_then(|b| b.strip_suffix(&end))
            .expect("the file's head and end")
            .to_vec()
    }

    #[test]
    fn a_calendar_is_events_and_to_dos() {
        let c = sample().calendar.unwrap();
        assert_eq!(
            body(&c),
            [
                "BEGIN:VEVENT",
                "DTSTAMP:20261207T090000Z",
                "DTSTART:20261208T100000",
                "DTEND:20261208T110000",
                "SUMMARY:Project meeting",
                "LOCATION:Room 5",
                "CATEGORIES:Meeting",
                "BEGIN:VALARM",
                "ACTION:DISPLAY",
                "DESCRIPTION:Project meeting",
                "TRIGGER:-PT15M",
                "END:VALARM",
                "END:VEVENT",
                "BEGIN:VEVENT",
                "DTSTAMP:20261207T090000Z",
                "DTSTART;VALUE=DATE:19900517",
                "DTEND;VALUE=DATE:19900518",
                "SUMMARY:Ada Example",
                "CATEGORIES:Birthday",
                "RRULE:FREQ=YEARLY",
                "END:VEVENT",
                "BEGIN:VTODO",
                "DTSTAMP:20261207T090000Z",
                "DUE:20261220T120000",
                "SUMMARY:Buy stamps",
                "PRIORITY:1",
                "STATUS:COMPLETED",
                "PERCENT-COMPLETE:100",
                "END:VTODO",
            ]
        );
    }

    #[test]
    fn days_repeats_and_calls_are_the_formats() {
        let e = Event {
            location: 1,
            kind: EventKind::Memo,
            text: "Away".to_string(),
            start: Some(at("2026-12-30T00:00:00")),
            end: Some(at("2026-12-31T00:00:00")),
            repeat: Some(Repeat::Hours(336)),
            times: 3,
            ..Event::default()
        };
        let call = Event {
            location: 2,
            kind: EventKind::Call,
            detail: "+15550199".to_string(),
            start: Some(at("2026-12-09T09:30:00")),
            end: Some(at("2026-12-09T09:30:00")),
            alarm: Some(0),
            repeat: Some(Repeat::Hours(24)),
            ..Event::default()
        };
        let no_date = Event::default();
        let got = body(&Calendar {
            events: vec![e, call, no_date],
            ..Calendar::default()
        });
        for want in [
            "DTSTART;VALUE=DATE:20261230",
            "DTEND;VALUE=DATE:20270101",
            "RRULE:FREQ=WEEKLY;INTERVAL=2;COUNT=4",
            "SUMMARY:+15550199",
            "DESCRIPTION:+15550199",
            "RRULE:FREQ=DAILY",
            "TRIGGER:PT0M",
        ] {
            assert!(got.iter().any(|l| l == want), "{want}: {got:#?}");
        }
        assert_eq!(got.iter().filter(|l| *l == "BEGIN:VEVENT").count(), 2);
        assert!(!got.iter().any(|l| l.starts_with("DTEND:")), "no end at its own start");
    }

    /// The last day and the days taken out are in the form of the entry's own beginning, and an alarm may come after it.
    #[test]
    fn a_repeat_has_its_end_and_its_exceptions() {
        let meeting = Event {
            kind: EventKind::Meeting,
            start: Some(at("2004-12-07T18:00:00")),
            repeat: Some(Repeat::Hours(168)),
            until: Some(at("2005-03-29T00:00:00")),
            without: vec![at("2004-12-14T18:00:00"), at("2004-12-28T18:00:00")],
            ..Event::default()
        };
        let day = Event {
            kind: EventKind::Anniversary,
            start: Some(at("2004-01-05T00:00:00")),
            until: Some(at("2010-01-05T00:00:00")),
            repeat: Some(Repeat::Yearly),
            without: vec![at("2005-01-05T00:00:00")],
            alarm: Some(-480),
            ..Event::default()
        };
        let got = body(&Calendar {
            events: vec![meeting, day],
            ..Calendar::default()
        });
        assert_eq!(
            got,
            [
                "BEGIN:VEVENT",
                "DTSTAMP:20261207T090000Z",
                "DTSTART:20041207T180000",
                "SUMMARY:Meeting",
                "CATEGORIES:Meeting",
                "RRULE:FREQ=WEEKLY;UNTIL=20050329T235959",
                "EXDATE:20041214T180000",
                "EXDATE:20041228T180000",
                "END:VEVENT",
                "BEGIN:VEVENT",
                "DTSTAMP:20261207T090000Z",
                "DTSTART;VALUE=DATE:20040105",
                "DTEND;VALUE=DATE:20040106",
                "SUMMARY:Anniversary",
                "CATEGORIES:Anniversary",
                "RRULE:FREQ=YEARLY;UNTIL=20100105",
                "EXDATE;VALUE=DATE:20050105",
                "BEGIN:VALARM",
                "ACTION:DISPLAY",
                "DESCRIPTION:Anniversary",
                "TRIGGER:PT480M",
                "END:VALARM",
                "END:VEVENT",
            ]
        );
    }

    /// An entry's id is its own, and the same at the next export.
    #[test]
    fn ids_are_stable_and_apart() {
        let mut c = sample().calendar.unwrap();
        let ids = |c: &Calendar, made: &str| -> Vec<String> {
            let all = write(c, at(made));
            let uids = all.split("\r\n").filter(|l| l.starts_with("UID:"));
            uids.map(String::from).collect()
        };
        let first = ids(&c, "2026-12-07T09:00:00");
        assert_eq!(first, ids(&c, "2027-01-01T00:00:00"));
        assert!(first.len() == 3 && first[0] != first[1] && first[1] != first[2]);
        c.todos[0].text.push('!');
        assert_ne!(ids(&c, "2026-12-07T09:00:00")[2], first[2]);
    }

    #[test]
    fn a_text_cannot_begin_a_property() {
        let got = body(&Calendar {
            todos: vec![Todo {
                text: "a\nEND:VTODO\r\nATTACH:file:///x;b,c".to_string(),
                ..Todo::default()
            }],
            ..Calendar::default()
        });
        assert_eq!(got[2], "SUMMARY:a\\nEND:VTODO\\nATTACH:file:///x\\;b\\,c");
        assert_eq!(got.len(), 6);
    }
}
