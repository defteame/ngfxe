// SPDX-License-Identifier: MPL-2.0

//! A calendar entry in the form a Series 60 phone keeps it in \[C:run: what the 7610's and the 6600's own calendar
//! wrote, and what the 6600's service answers\] \[C:fw\].
//!
//! Over the line it is a small store: where the entry begins, in four octets, and the entry. Days are counted from
//! 1 January 1980 and hours in minutes, both on the phone's own clock. A count is in one, two or four octets, its
//! lowest bits saying which; a text is its count and compressed Unicode.

use alloc::vec::Vec;

use ngfxe_bytes::endian::le_u32;
use ngfxe_media::personal::{Event, EventKind, Priority, Repeat, Todo, When};

/// The attributes the phone's own calendar gives an entry with its text in it: a meeting, and any other kind. The place
/// follows the entry of each.
const MEETING: u16 = 0x5008;
const OTHER: u16 = 0x5208;
/// More of them: a to-do that is done, an entry that comes again, one with an alarm.
const DONE: u16 = 0x01;
const AGAIN: u16 = 0x02;
const ALARM: u16 = 0x10;
/// The word before the place.
const PLACE: u32 = 0x1100_00F2;
/// The sound of the phone's own alarms.
const SOUND: &str = "CalenAlarmSound";
/// The first year and the last of the phone's calendar.
const YEARS: core::ops::RangeInclusive<u16> = 1980..=2100;
const DAY: i32 = 1440;

/// What the phone keeps of an entry beside what it says; for one that is new, zeros, and the phone sees to it.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Kept {
    /// Where the entry is in the file.
    at: u32,
    /// Its running number.
    running: u32,
    /// With whom it is synchronised, and the day and the minute of its last change.
    then: [u8; 7],
    /// The day it was made.
    made: Option<u16>,
}

impl Kept {
    /// What the phone kept of `entry`, as it gave it.
    pub(super) fn of(entry: &[u8]) -> Option<Kept> {
        let e = entry.get(le_u32(entry, 0)? as usize..)?;
        let made = e.last_chunk::<19>().filter(|t| t[2] == 0x15);
        Some(Kept {
            at: le_u32(e, 1)?,
            running: le_u32(e, 7)?,
            then: *e.get(11..)?.first_chunk()?,
            made: made.map(|t| u16::from_le_bytes([t[0], t[1]])),
        })
    }
}

/// Appends a count.
fn put_count(b: &mut Vec<u8>, n: usize) {
    let n = n as u32;
    match n {
        0..0x80 => b.push((n << 1) as u8),
        0x80..0x4000 => b.extend_from_slice(&((n << 2 | 1) as u16).to_le_bytes()),
        _ => b.extend_from_slice(&(n << 3 | 3).to_le_bytes()),
    }
}

/// Appends a name, as the phone keeps a text of no style: as [`put_text`], its count twice as large \[C:run\] (the
/// lowest bit would say that its characters are of 8 bits).
pub(super) fn put_name(b: &mut Vec<u8>, t: &str) {
    put_units(b, t, 2);
}

/// Appends a text: its count in UTF-16 units, and them in the compressed form of Unicode's report 6. A unit goes as it
/// is where the form's first state has it in one octet, and is quoted otherwise.
fn put_text(b: &mut Vec<u8>, t: &str) {
    put_units(b, t, 1);
}

fn put_units(b: &mut Vec<u8>, t: &str, times: usize) {
    let units: Vec<u16> = t
        .encode_utf16()
        .filter(|u| *u >= 0x20 || matches!(u, 0x09 | 0x0A | 0x0D))
        .collect();
    put_count(b, units.len() * times);
    for u in units {
        if u < 0x100 {
            b.push(u as u8);
        } else {
            b.push(0x0E);
            b.extend_from_slice(&u.to_be_bytes());
        }
    }
}

fn put(b: &mut Vec<u8>, words: &[u16]) {
    b.extend(words.iter().flat_map(|w| w.to_le_bytes()));
}

/// The number of the day `year`-`month`-`day`.
fn number(year: u16, month: u8, day: u8) -> Option<u16> {
    if !YEARS.contains(&year) {
        return None;
    }
    // the days before each month of a year that begins with March
    let (y, m) = if month < 3 {
        (u32::from(year) - 1, u32::from(month) + 9)
    } else {
        (u32::from(year), u32::from(month) - 3)
    };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + u32::from(day);
    u16::try_from(days.checked_sub(FIRST)?).ok()
}

/// What the count in [`number`] is for 1 January 1980.
const FIRST: u32 = 1979 * 365 + 1979 / 4 - 1979 / 100 + 1979 / 400 + 306 + 1;

fn day(w: When) -> Option<u16> {
    number(w.year, w.month, w.day)
}

fn minute(w: When) -> u16 {
    u16::from(w.hour) * 60 + u16::from(w.minute)
}

/// Appends how `e`, which begins at `first`, comes again as `how` says; `None` for a way the phone does not have.
fn put_again(b: &mut Vec<u8>, how: Repeat, e: &Event, first: When) -> Option<()> {
    let (start, times) = (day(first)?, e.times);
    // the last day, when it comes back `times` times, each `n` days on
    let after = |n: u16| start.checked_add(n.checked_mul(times)?);
    let (kind, every, last) = match how {
        Repeat::Hours(h) if h > 0 && h % 168 == 0 => (2u8, h / 168, after(h / 24)),
        Repeat::Hours(h) if h > 0 && h % 24 == 0 => (1, h / 24, after(h / 24)),
        Repeat::Hours(_) => return None,
        Repeat::Monthly => {
            let months = u16::from(first.month) - 1 + times;
            // a month too short for the day is left out by the phone: its last day is enough here
            let last = When::new(first.year + months / 12, (months % 12) as u8 + 1, 1, 0, 0, 0);
            (
                3,
                1,
                last.and_then(day).and_then(|d| d.checked_add(u16::from(first.day) - 1)),
            )
        }
        Repeat::Yearly => (5, 1, number(first.year.checked_add(times)?, first.month, first.day)),
    };
    let end = number(*YEARS.end(), 12, 31)?;
    let ever = times == 0 && e.until.is_none();
    let last = match e.until {
        Some(until) if times == 0 => day(until).filter(|d| *d >= start)?,
        _ if ever => end,
        _ => last.unwrap_or(end),
    };
    b.push(kind);
    put(b, &[start, last, every]);
    b.extend_from_slice(&[0, u8::from(ever)]);
    match kind {
        // the day of the week, Monday the lowest bit, and the one a week begins with
        2 => b.extend_from_slice(&[1 << ((start + 1) % 7), 1]),
        3 => b.extend_from_slice(&(1u32 << (first.day - 1)).to_le_bytes()),
        _ => {}
    }
    // the days it is taken out of
    b.push(u8::from(!e.without.is_empty()));
    if !e.without.is_empty() {
        put_count(b, e.without.len());
        let days = e.without.iter().map(|w| day(*w)).collect::<Option<Vec<u16>>>()?;
        put(b, &days);
    }
    Some(())
}

/// What every entry begins with, up to its words.
fn begin(kind: u8, attributes: u16, kept: Kept) -> Vec<u8> {
    let mut b = Vec::from(4u32.to_le_bytes());
    b.push(kind);
    b.extend_from_slice(&kept.at.to_le_bytes());
    b.extend_from_slice(&attributes.to_le_bytes());
    b.extend_from_slice(&kept.running.to_le_bytes());
    b.extend_from_slice(&kept.then);
    b
}

fn put_words(b: &mut Vec<u8>, text: &str) {
    b.extend_from_slice(&[8, 0, 0]); // here, in no style
    let mut t = alloc::string::String::from(text);
    t.push('\u{2029}');
    put_text(b, &t);
}

/// Appends the place, and the day the entry was made; the phone writes its own day there into one that is new
/// \[C:run\].
fn put_place(b: &mut Vec<u8>, place: &str, day: u16) {
    let units: Vec<u16> = place.encode_utf16().collect();
    b.extend_from_slice(&PLACE.to_le_bytes());
    b.extend_from_slice(&[0; 4]);
    b.extend_from_slice(&(units.len() as u32).to_le_bytes());
    put(b, &units);
    b.extend_from_slice(&[0; 4]);
    put(b, &[day]);
    b.push(0x15);
    b.extend_from_slice(&[0; 16]);
}

/// `e` as the phone keeps it; `None` for one that its calendar does not have.
pub(super) fn event(e: &Event, kept: Kept) -> Option<Vec<u8>> {
    let start = e.start?;
    let first = day(start)?;
    let end = e.end.filter(|w| *w >= start).unwrap_or(start);
    let yearly = matches!(e.kind, EventKind::Birthday | EventKind::Anniversary);
    let (kind, base) = match e.kind {
        EventKind::Meeting | EventKind::Call | EventKind::Reminder => (0, MEETING),
        EventKind::Memo => (2, OTHER),
        EventKind::Birthday | EventKind::Anniversary => (3, OTHER),
    };
    let repeat = if yearly { Some(Repeat::Yearly) } else { e.repeat };
    let mut attributes = base;
    if repeat.is_some() {
        attributes |= AGAIN;
    }
    if e.alarm.is_some() {
        attributes |= ALARM;
    }
    let mut b = begin(kind, attributes, kept);
    if let Some(how) = repeat {
        put_again(&mut b, how, e, start)?;
    }
    if let Some(before) = e.alarm {
        // for whole days, one of the minutes apart
        let whole = u16::from(kind != 0);
        put_name(&mut b, SOUND);
        let minutes = before.checked_add(DAY)?.checked_sub(i32::from(whole))?;
        put(&mut b, &[u16::try_from(minutes).ok()?, whole]);
    }
    put_words(&mut b, &e.text);
    match kind {
        0 => put(&mut b, &[first, minute(start), day(end)?, minute(end)]),
        2 => put(&mut b, &[first, day(end)?, 0]),
        _ => {
            let year = e.born.unwrap_or(start.year).clamp(*YEARS.start(), *YEARS.end());
            put(&mut b, &[first, first, 0, year, 0x0101]);
        }
    }
    put_place(&mut b, &e.detail, kept.made.unwrap_or(first));
    Some(b)
}

/// `t` as the phone keeps it, in the to-do list `list`; `None` for one that its calendar does not have.
pub(super) fn todo(t: &Todo, kept: Kept, list: u32) -> Option<Vec<u8>> {
    let due = day(t.due?)?;
    let mut b = begin(1, OTHER | if t.done { DONE } else { 0 }, kept);
    put_words(&mut b, &t.text);
    b.extend_from_slice(&list.to_le_bytes());
    put(&mut b, &[due]);
    if t.done {
        put(&mut b, &[due]);
    }
    b.extend_from_slice(&[0; 5]);
    put(
        &mut b,
        &[match t.priority {
            Priority::High => 1,
            Priority::Medium => 2,
            Priority::Low => 3,
        }],
    );
    put_place(&mut b, "", kept.made.unwrap_or(due));
    Some(b)
}

#[cfg(test)]
mod tests {
    use alloc::string::String;
    use alloc::vec;

    use super::*;

    fn at(s: &str) -> Option<When> {
        When::parse(s)
    }

    #[test]
    fn days_are_counted_from_1980() {
        assert_eq!(number(1980, 1, 1), Some(0));
        assert_eq!(number(1980, 3, 1), Some(60));
        assert_eq!(number(2004, 1, 1), Some(8766));
        assert_eq!(number(2100, 12, 31), Some(44_194));
        assert_eq!(number(1979, 12, 31), None);
        assert_eq!(number(2101, 1, 1), None);
    }

    #[test]
    fn a_text_has_its_count_and_its_characters() {
        let text = |t: &str| {
            let mut b = Vec::new();
            put_text(&mut b, t);
            b
        };
        assert_eq!(text("ab\u{e9}\u{2029}"), [8, b'a', b'b', 0xE9, 0x0E, 0x20, 0x29]);
        assert_eq!(text("a\u{7}b"), [4, b'a', b'b']);
        let long = text(&"x".repeat(200));
        assert_eq!((&long[..2], long.len()), (&0x0321u16.to_le_bytes()[..], 202));
    }

    #[test]
    fn a_meeting_every_week_with_an_alarm() {
        let e = Event {
            kind: EventKind::Meeting,
            text: "Test".into(),
            detail: "Lab".into(),
            start: at("2004-01-01T09:05:00"),
            end: at("2004-01-01T10:00:00"),
            alarm: Some(15),
            repeat: Some(Repeat::Hours(336)),
            times: 3,
            ..Event::default()
        };
        let kept = Kept {
            at: 0x1000_000F,
            running: 7,
            then: [0, 0, 0, 0x3D, 0x22, 0x1C, 0x02],
            made: Some(8765),
        };
        let b = event(&e, kept).expect("an entry");
        assert_eq!(Kept::of(&b), Some(kept));
        let mut want = vec![
            4, 0, 0, 0, 0, 0x0F, 0, 0, 0x10, 0x1A, 0x50, 7, 0, 0, 0, 0, 0, 0, 0x3D, 0x22, 0x1C, 0x02, 2,
        ];
        for w in [8766u16, 8766 + 42, 2] {
            want.extend(w.to_le_bytes());
        }
        want.extend([0, 0, 8, 1, 0, 60]); // a Thursday
        want.extend(b"CalenAlarmSound");
        want.extend([0xAF, 5, 0, 0, 8, 0, 0, 10]); // 1455
        want.extend(b"Test\x0E\x20\x29");
        for w in [8766u16, 545, 8766, 600] {
            want.extend(w.to_le_bytes());
        }
        want.extend([
            0xF2, 0, 0, 0x11, 0, 0, 0, 0, 3, 0, 0, 0, b'L', 0, b'a', 0, b'b', 0, 0, 0, 0, 0, 0x3D, 0x22, 0x15,
        ]);
        want.extend([0; 16]);
        assert_eq!(b, want);
    }

    #[test]
    fn a_repeat_ends_on_a_day_and_leaves_days_out() {
        let e = Event {
            kind: EventKind::Anniversary,
            start: at("2004-01-01T00:00:00"),
            alarm: Some(-480),
            until: at("2010-01-01T00:00:00"),
            without: vec![
                at("2005-01-01T00:00:00").expect("a day"),
                at("2007-01-01T00:00:00").expect("a day"),
            ],
            ..Event::default()
        };
        let b = event(&e, Kept::default()).expect("an entry");
        let mut want = vec![3, 0, 0, 0, 0, 0x1A, 0x52];
        want.extend([0; 11]);
        want.push(5);
        for w in [8766u16, 8766 + 2192, 1] {
            want.extend(w.to_le_bytes());
        }
        want.extend([0, 0, 1, 4]);
        for w in [8766u16 + 366, 8766 + 1096] {
            want.extend(w.to_le_bytes());
        }
        want.push(60);
        want.extend(b"CalenAlarmSound");
        want.extend([0xBF, 3, 1, 0]); // at eight in the morning: 959, and one
        assert_eq!(b[4..4 + want.len()], want);
        let before = Event {
            until: at("2003-12-31T00:00:00"),
            ..e
        };
        assert_eq!(event(&before, Kept::default()), None);
    }

    #[test]
    fn what_the_calendar_does_not_have() {
        let e = Event {
            start: at("2004-01-01T09:05:00"),
            ..Event::default()
        };
        assert!(event(&e, Kept::default()).is_some());
        let none = |e: Event| assert_eq!(event(&e, Kept::default()), None);
        none(Event::default());
        none(Event {
            start: at("1975-01-01T00:00:00"),
            ..Event::default()
        });
        none(Event {
            repeat: Some(Repeat::Hours(5)),
            ..e
        });
        assert_eq!(
            todo(
                &Todo {
                    text: String::from("x"),
                    ..Todo::default()
                },
                Kept::default(),
                1
            ),
            None
        );
    }
}
