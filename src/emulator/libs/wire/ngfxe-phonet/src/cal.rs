// SPDX-License-Identifier: MPL-2.0

//! The calendar's messages (resource `0x13`), which serve the to-do list and the notes too: one store, whose entries are
//! listed by kind and read by number.
//!
//! The layouts are Gammu's \[R\], each read back from entries written over the cable on 6220 06.34, 6610i 04.40, 7250i
//! 05.41, 3220 06.22 and 5140 03.17 \[C:run\]. The 6610i and the 7250i have no notes: their list is empty. Numbers are
//! big-endian. A phone older than these leaves them unanswered: its messages are [`older`]'s.
//!
//! | Byte of an entry | What |
//! |---|---|
//! | 5 | the kind: 0 the calendar's, 1 a to-do, 2 a note |
//! | 10 | its number, 4 bytes |
//! | 14 | the alarm, minutes before the start, 4 bytes; all ones for none |
//! | 21 | the icon |
//! | 27 | what a calendar entry is; `80` for a to-do without a day |
//! | 28, 34 | the start and the end: the year in 2 bytes, month, day, hour, minute |
//! | 40 | how often it comes again, in hours, 2 bytes; `FFFE` monthly, `FFFF` yearly, 0 never |
//! | 42 | the year of birth, 2 bytes; `FFFF` for none |
//! | 44 | a to-do's priority: `10` low, `20` medium, `30` high |
//! | 45 | a to-do done |
//! | 46 | how many times it comes again, 2 bytes |
//! | 50 | the text's characters, 2 bytes |
//! | 52 | the second text's characters: a meeting's place, a call's number |
//! | 54 | the two texts, UCS-2 |
//!
//! A to-do is due at its start. Its end is no day of its own: 6220 04.08 leaves what was in memory there for one that came
//! by a synchronisation (a day in 2112), and every build shows the start of one written with two different days. One
//! without a day has the build's first day at both places, 1 January 1980 or 2002, whatever was written, and is shown
//! with dashes \[C:run on eleven builds of the 6220, 6610i, 7250i, 5140, 3220, 6020 and 6230\].

use alloc::vec::Vec;

use ngfxe_bytes::endian::{be_u16, be_u32};
use ngfxe_media::personal::{Event, EventKind, Note, Priority, Repeat, Todo, When};

use crate::{isi, text};

pub mod older;

/// The calendar's resource (the FBUS frame's type).
pub const PN_CALENDAR: u8 = 0x13;
/// The numbers of the entries of a kind (answer `0x9F`, [`PER_LIST`] at most).
pub const LIST: u8 = 0x9E;
/// One entry (answer `0x7E`).
pub const READ: u8 = 0x7D;
/// Byte 27 of a to-do without a day.
const NO_DAY: u8 = 0x80;
/// How many numbers an answer holds at most \[C:run\]: more are asked for after its last.
pub const PER_LIST: usize = 50;

/// A kind of entry.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The calendar's.
    Event,
    /// The to-do list's.
    Todo,
    /// The notes.
    Note,
}

impl Kind {
    /// Every kind, in the service's order.
    pub const ALL: [Kind; 3] = [Kind::Event, Kind::Todo, Kind::Note];

    /// Its byte in a request and in an entry.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Kind::Event => 0,
            Kind::Todo => 1,
            Kind::Note => 2,
        }
    }
}

/// `0x9E`: the numbers of `kind`'s entries after the entry `after` (0: from the first).
#[must_use]
pub fn list(kind: Kind, after: u32) -> Vec<u8> {
    let [a, b, c, d] = after.to_be_bytes();
    isi::request(LIST, &[0xFF, 0xFF, a, b, c, d, kind.code()])
}

/// `0x7D`: the entry `id`.
#[must_use]
pub fn read(id: u32) -> Vec<u8> {
    let [a, b, c, d] = id.to_be_bytes();
    isi::request(READ, &[0, 0, a, b, c, d, 0xFF, 0xFF, 0xFF, 0xFF])
}

/// Reads [`list`]'s answer: the numbers; `None` when it is cut short.
#[must_use]
pub fn list_answer(p: &[u8]) -> Option<Vec<u32>> {
    let n = usize::from(*p.get(4)?);
    let ids = p.get(10..)?.chunks_exact(4).take(n);
    Some(ids.filter_map(|c| be_u32(c, 0)).filter(|id| *id != 0).collect())
}

/// An entry.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Entry {
    /// Of the calendar.
    Event(Event),
    /// A to-do.
    Todo(Todo),
    /// A note.
    Note(Note),
}

/// Reads [`read`]'s answer; `None` when it is cut short, or of a kind that is not known.
#[must_use]
pub fn entry(p: &[u8]) -> Option<Entry> {
    let location = be_u32(p, 10)?;
    let (first, second) = (usize::from(be_u16(p, 50)?), usize::from(*p.get(52)?));
    let texts = p.get(54..)?;
    let (first, rest) = texts.split_at_checked(first.checked_mul(2)?)?;
    let words = text::ucs2_to_nul(first);
    let detail = text::ucs2_to_nul(rest.get(..second.checked_mul(2)?).unwrap_or_default());
    let alarm = be_u32(p, 14).filter(|a| *a != u32::MAX);
    let before = alarm.map(|a| i32::try_from(a).unwrap_or(i32::MAX));
    Some(match *p.get(5)? {
        0 => {
            let kind = match *p.get(27)? {
                0x01 => EventKind::Meeting,
                0x02 => EventKind::Call,
                0x04 | 0x20 => EventKind::Birthday,
                0x08 => EventKind::Memo,
                _ => EventKind::Reminder,
            };
            Entry::Event(Event {
                location,
                kind,
                text: words,
                detail,
                start: time(p, 28),
                end: time(p, 34),
                alarm: before,
                repeat: match be_u16(p, 40)? {
                    0 => None,
                    0xFFFE => Some(Repeat::Monthly),
                    0xFFFF => Some(Repeat::Yearly),
                    h => Some(Repeat::Hours(h)),
                },
                times: be_u16(p, 46)?,
                born: be_u16(p, 42).filter(|y| kind == EventKind::Birthday && (1..=9999).contains(y)),
                ..Event::default()
            })
        }
        1 => Entry::Todo(Todo {
            location,
            text: words,
            due: if *p.get(27)? == NO_DAY { None } else { time(p, 28) },
            priority: match *p.get(44)? {
                0x10 => Priority::Low,
                0x30 => Priority::High,
                _ => Priority::Medium,
            },
            done: *p.get(45)? == 1,
            alarm,
        }),
        2 => Entry::Note(Note { location, text: words }),
        _ => return None,
    })
}

/// The date and time at `at`, to the minute. The store writes 1 January 1980 where there is none.
fn time(p: &[u8], at: usize) -> Option<When> {
    let b = p.get(at..)?.first_chunk::<6>()?;
    let [y, z, month, day, hour, minute] = *b;
    When::new(u16::from_be_bytes([y, z]), month, day, hour, minute, 0).filter(|w| w.year > 1980)
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    /// An entry as the phones answer it: what is at each place, and the two texts.
    fn answer(kind: u8, put: &[(usize, &[u8])], first: &str, second: &str) -> Vec<u8> {
        let mut p = alloc::vec![0u8; 54];
        p[..4].copy_from_slice(&[0x01, 0x56, 0x00, 0x7E]);
        p[5] = kind;
        p[13] = 0x30;
        p[14..18].fill(0xFF);
        p[42..44].fill(0xFF);
        for (at, b) in put {
            p[*at..*at + b.len()].copy_from_slice(b);
        }
        p[51] = first.encode_utf16().count() as u8;
        p[52] = second.encode_utf16().count() as u8;
        p.extend(
            first
                .encode_utf16()
                .chain(second.encode_utf16())
                .flat_map(u16::to_be_bytes),
        );
        p
    }

    #[test]
    fn requests_are_the_measured_bytes() {
        assert_eq!(list(Kind::Todo, 0x2F), [0, 1, 0, 0x9E, 0xFF, 0xFF, 0, 0, 0, 0x2F, 1]);
        assert_eq!(read(0x30), [0, 1, 0, 0x7D, 0, 0, 0, 0, 0, 0x30, 0xFF, 0xFF, 0xFF, 0xFF]);
    }

    #[test]
    fn a_list_is_its_numbers() {
        let p = [
            0x01, 0x56, 0, 0x9F, 3, 7, 0, 0, 0, 0x0E, 0, 0, 0, 1, 0, 0, 0, 0x2F, 0, 0, 0, 0x38,
        ];
        assert_eq!(list_answer(&p), Some(alloc::vec![1, 0x2F, 0x38]));
        assert_eq!(list_answer(&p[..10]), Some(Vec::new()));
        assert_eq!(list_answer(&p[..4]), None);
    }

    #[test]
    fn a_meeting_a_call_and_a_birthday() {
        let day = [0x07, 0xEA, 12, 8, 10, 0];
        let end = [0x07, 0xEA, 12, 8, 11, 0];
        let p = answer(
            0,
            &[(14, &[0, 0, 0, 15]), (27, &[1]), (28, &day), (34, &end)],
            "Project meeting",
            "Room 5",
        );
        assert_eq!(
            entry(&p),
            Some(Entry::Event(Event {
                location: 0x30,
                kind: EventKind::Meeting,
                text: "Project meeting".to_string(),
                detail: "Room 5".to_string(),
                start: When::new(2026, 12, 8, 10, 0, 0),
                end: When::new(2026, 12, 8, 11, 0, 0),
                alarm: Some(15),
                ..Event::default()
            }))
        );
        let p = answer(
            0,
            &[(27, &[2]), (28, &day), (34, &day), (40, &[0, 168]), (46, &[0, 4])],
            "",
            "+15550199",
        );
        let Some(Entry::Event(e)) = entry(&p) else {
            panic!("no entry")
        };
        assert_eq!((e.kind, e.detail.as_str()), (EventKind::Call, "+15550199"));
        assert_eq!((e.repeat, e.times, e.alarm), (Some(Repeat::Hours(168)), 4, None));
        let p = answer(
            0,
            &[(27, &[4]), (28, &day), (40, &[0xFF, 0xFF]), (42, &[0x07, 0xC6])],
            "Ada Example",
            "",
        );
        let Some(Entry::Event(e)) = entry(&p) else {
            panic!("no entry")
        };
        assert_eq!(
            (e.kind, e.repeat, e.born),
            (EventKind::Birthday, Some(Repeat::Yearly), Some(1990))
        );
    }

    #[test]
    fn a_to_do_and_a_note() {
        // as 6220 04.08 answers one that came by a synchronisation: no end but what was in memory
        let (day, left) = ([0x07, 0xEA, 12, 20, 12, 0], [0x08, 0x40, 2, 24, 3, 42]);
        let p = answer(
            1,
            &[(27, &[1]), (28, &day), (34, &left), (44, &[0x30, 1])],
            "Buy stamps",
            "",
        );
        assert_eq!(
            entry(&p),
            Some(Entry::Todo(Todo {
                location: 0x30,
                text: "Buy stamps".to_string(),
                due: When::new(2026, 12, 20, 12, 0, 0),
                priority: Priority::High,
                done: true,
                alarm: None,
            }))
        );
        let p = answer(
            2,
            &[
                (27, &[0x80]),
                (28, &[0x07, 0xBC, 1, 1, 0, 0]),
                (34, &[0x07, 0xBC, 1, 1, 0, 0]),
            ],
            "A first note",
            "",
        );
        assert_eq!(
            entry(&p),
            Some(Entry::Note(Note {
                location: 0x30,
                text: "A first note".to_string()
            }))
        );
        // a to-do without a day, as the builds that count from 1980 and those that count from 2002 answer it
        for first in [[0x07, 0xBC, 1, 1, 0, 0], [0x07, 0xD2, 1, 1, 0, 0]] {
            let p = answer(
                1,
                &[(27, &[0x80]), (28, &first), (34, &first), (44, &[0x10])],
                "Some day",
                "",
            );
            assert!(matches!(entry(&p), Some(Entry::Todo(t)) if t.due.is_none() && t.priority == Priority::Low));
        }
    }

    #[test]
    fn a_damaged_entry_never_reads_past_its_end() {
        let p = answer(0, &[(27, &[1])], "Project meeting", "Room 5");
        for n in 0..p.len() {
            let _ = entry(&p[..n]);
        }
        assert_eq!(entry(&p[..60]), None, "a text cut short is no entry");
        for at in 0..p.len() {
            let mut q = p.clone();
            q[at] = 0xFF;
            let _ = entry(&q);
            let _ = list_answer(&q);
        }
    }
}
