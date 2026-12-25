// SPDX-License-Identifier: MPL-2.0

//! The calendar's and the to-do list's messages of the older phones, which leave [`super`]'s unanswered: two stores, the
//! to-do list's under a resource of its own ([`PN_TODO`]), and no notes.
//!
//! The requests are Gammu's and gnokii's \[R\]. The layouts are read back from entries made with the phone's keys on
//! 8310 06.20 \[C:run\]: each kind, with and without an alarm, each repeat and each priority its menus offer. Numbers are
//! big-endian.
//!
//! An entry of the calendar has its place at byte 4 (2 bytes), its kind at 6 (1 a meeting, 2 a call, 4 a birthday, 8 a
//! memo, 0 where the place is empty) and its day at 8: the year in 2 bytes, the month and the day. Then, by its kind:
//!
//! | Kind | Byte | What |
//! |---|---|---|
//! | a meeting, a call | 12 | the hour and the minute |
//! | | 14 | the alarm, minutes before, 2 bytes; `FFFF` for none |
//! | | 16 | how often it comes again |
//! | | 18 | the text's characters, then those of a call's number |
//! | | 20 | the text, then the number |
//! | a memo | 12 | how often it comes again |
//! | | 14, 16 | its characters, and the text |
//! | a birthday | 14 | the alarm, seconds before 23:59:58 of the day, 4 bytes; `0000FFFF` for none |
//! | | 18 | the year of birth, 2 bytes |
//! | | 20 | 1 for an alarm without a sound |
//! | | 21, 22 | its characters, and the text |
//!
//! How often is in hours, 2 bytes, as in the newer messages: `FFFF` yearly, 0 never. The texts are UCS-2.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::endian::{be_u16, be_u32};
use ngfxe_media::personal::{Event, EventKind, Priority, Repeat, Todo, When};

use crate::{isi, text};

/// The places of the calendar's entries (answer `0x3B`), of [`super::PN_CALENDAR`].
pub const LIST: u8 = 0x3A;
/// One entry of the calendar (answer `0x1A`), of [`super::PN_CALENDAR`].
pub const READ: u8 = 0x19;
/// The to-do list's resource (the FBUS frame's type).
pub const PN_TODO: u8 = 0x55;
/// The numbers of the to-dos (answer `0x16`).
pub const TODO_LIST: u8 = 0x15;
/// One to-do (answer `0x04`).
pub const TODO_READ: u8 = 0x03;

/// The last second of a birthday, from which its alarm is counted back: 23:59:58.
const BIRTHDAY_END: i32 = 86_398;
/// What a birthday without an alarm has for it.
const NO_ALARM: i32 = 0xFFFF;

/// What a list's answer holds.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Listed<T> {
    /// How many entries the phone holds: more than `numbers` where the answer begins after one, or has no room for all.
    pub held: u16,
    /// The entries' numbers, in the phone's order.
    pub numbers: Vec<T>,
}

/// `0x3A`: the places of the calendar's entries after the one at `after` (none: from the first).
#[must_use]
pub fn list(after: Option<u16>) -> Vec<u8> {
    isi::request(LIST, &after.unwrap_or(0xFFFE).to_be_bytes())
}

/// Reads [`list`]'s answer; `None` when it is cut short.
#[must_use]
pub fn list_answer(p: &[u8]) -> Option<Listed<u16>> {
    let n = usize::from(*p.get(6)?);
    Some(Listed {
        held: be_u16(p, 4)?,
        numbers: p
            .get(8..)?
            .chunks_exact(2)
            .take(n)
            .filter_map(|c| be_u16(c, 0))
            .collect(),
    })
}

/// `0x19`: the calendar's entry at `place`.
#[must_use]
pub fn read(place: u16) -> Vec<u8> {
    isi::request(READ, &place.to_be_bytes())
}

/// Reads [`read`]'s answer; `None` when it is cut short, or of a kind that is not known.
#[must_use]
pub fn event(p: &[u8]) -> Option<Event> {
    let kind = match *p.get(6)? {
        0x01 => EventKind::Meeting,
        0x02 => EventKind::Call,
        0x04 => EventKind::Birthday,
        0x08 => EventKind::Memo,
        _ => return None,
    };
    let (year, month, day) = (be_u16(p, 8)?, *p.get(10)?, *p.get(11)?);
    let at = |hour, minute| When::new(year, month, day, hour, minute, 0);
    let e = Event {
        location: u32::from(be_u16(p, 4)?),
        kind,
        ..Event::default()
    };
    Some(match kind {
        EventKind::Birthday => Event {
            start: at(0, 0),
            // one in the day itself comes after the entry's beginning
            alarm: i32::try_from(be_u32(p, 14)?)
                .ok()
                .filter(|s| *s != NO_ALARM)
                .map(|s| (s - BIRTHDAY_END) / 60),
            repeat: Some(Repeat::Yearly),
            born: be_u16(p, 18).filter(|y| (1..=9999).contains(y)),
            text: characters(p, 22, *p.get(21)?)?,
            ..e
        },
        EventKind::Memo => Event {
            start: at(0, 0),
            repeat: repeat(be_u16(p, 12)?),
            text: characters(p, 16, *p.get(14)?)?,
            ..e
        },
        _ => {
            let (first, second) = (*p.get(18)?, *p.get(19)?);
            Event {
                start: at(*p.get(12)?, *p.get(13)?),
                alarm: be_u16(p, 14).filter(|a| *a != u16::MAX).map(i32::from),
                repeat: repeat(be_u16(p, 16)?),
                text: characters(p, 20, first)?,
                detail: characters(p, 20 + usize::from(first) * 2, second)?,
                ..e
            }
        }
    })
}

/// `0x15`: the numbers of the to-dos after the one `after` (none: from the first).
#[must_use]
pub fn todos(after: Option<u32>) -> Vec<u8> {
    let [a, b, c, d] = after.unwrap_or(0).to_be_bytes();
    isi::request(TODO_LIST, &[u8::from(after.is_none()), 0, a, b, c, d])
}

/// Reads [`todos`]'s answer; `None` when it is cut short.
#[must_use]
pub fn todos_answer(p: &[u8]) -> Option<Listed<u32>> {
    let n = usize::from(be_u16(p, 4)?);
    Some(Listed {
        held: be_u16(p, 6)?,
        numbers: p
            .get(10..)?
            .chunks_exact(4)
            .take(n)
            .filter_map(|c| be_u32(c, 0))
            .collect(),
    })
}

/// `0x03`: the to-do `id`.
#[must_use]
pub fn read_todo(id: u32) -> Vec<u8> {
    let [a, b, c, d] = id.to_be_bytes();
    isi::request(TODO_READ, &[0, 0, a, b, c, d])
}

/// Reads [`read_todo`]'s answer; `None` when it is cut short, or says that there is no such to-do. The phone keeps a text
/// and a priority: no day, no alarm, and no mark for one that is done.
#[must_use]
pub fn todo(p: &[u8]) -> Option<Todo> {
    if *p.get(5)? != 0 {
        return None;
    }
    Some(Todo {
        location: be_u32(p, 6)?,
        text: characters(p, 14, *p.get(10)?)?,
        priority: match *p.get(4)? {
            1 => Priority::High,
            3 => Priority::Low,
            _ => Priority::Medium,
        },
        ..Todo::default()
    })
}

/// How often an entry comes again.
const fn repeat(hours: u16) -> Option<Repeat> {
    match hours {
        0 => None,
        0xFFFF => Some(Repeat::Yearly),
        h => Some(Repeat::Hours(h)),
    }
}

/// `n` characters of UCS-2 from byte `at`, up to the first NUL; `None` when the answer ends before them.
fn characters(p: &[u8], at: usize, n: u8) -> Option<String> {
    p.get(at..)?.get(..usize::from(n) * 2).map(text::ucs2_to_nul)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An answer read from the phone, as hex.
    fn hex(t: &str) -> Vec<u8> {
        t.split(' ').map(|b| u8::from_str_radix(b, 16).expect("hex")).collect()
    }

    fn at(month: u8, day: u8, hour: u8, minute: u8) -> Option<When> {
        When::new(2002, month, day, hour, minute, 0)
    }

    #[test]
    fn requests_are_the_measured_bytes() {
        assert_eq!(list(None), [0, 1, 0, 0x3A, 0xFF, 0xFE]);
        assert_eq!(list(Some(4)), [0, 1, 0, 0x3A, 0, 4]);
        assert_eq!(read(5), [0, 1, 0, 0x19, 0, 5]);
        assert_eq!(todos(None), [0, 1, 0, 0x15, 1, 0, 0, 0, 0, 0]);
        assert_eq!(todos(Some(0x8000_0001)), [0, 1, 0, 0x15, 0, 0, 0x80, 0, 0, 1]);
        assert_eq!(read_todo(0x8000_0001), [0, 1, 0, 3, 0, 0, 0x80, 0, 0, 1]);
    }

    #[test]
    fn a_list_says_how_many_there_are_and_which_come_next() {
        let listed = |held, numbers: &[u16]| {
            Some(Listed {
                held,
                numbers: numbers.to_vec(),
            })
        };
        let p = hex("01 43 00 3b 00 05 05 07 00 04 00 03 00 02 00 05 00 01");
        assert_eq!(list_answer(&p), listed(5, &[4, 3, 2, 5, 1]));
        // after the place 4, after the last, and of an empty calendar
        let p = hex("01 43 00 3b 00 05 04 07 00 03 00 02 00 05 00 01");
        assert_eq!(list_answer(&p), listed(5, &[3, 2, 5, 1]));
        assert_eq!(list_answer(&hex("01 43 00 3b 00 05 00 07")), listed(5, &[]));
        assert_eq!(list_answer(&hex("01 43 00 3b 00 00 00 00")), listed(0, &[]));

        let listed = |held, numbers: &[u32]| {
            Some(Listed {
                held,
                numbers: numbers.to_vec(),
            })
        };
        let p = hex("01 47 00 16 00 02 00 02 00 00 80 00 00 01 80 00 00 00");
        assert_eq!(todos_answer(&p), listed(2, &[0x8000_0001, 0x8000_0000]));
        let p = hex("01 47 00 16 00 01 00 02 00 00 80 00 00 00");
        assert_eq!(todos_answer(&p), listed(2, &[0x8000_0000]));
        assert_eq!(todos_answer(&hex("01 47 00 16 00 00 00 00 00 00")), listed(0, &[]));
    }

    #[test]
    fn each_kind_of_entry() {
        let gym = hex("01 43 00 1a 00 05 01 00 07 d2 01 01 12 1e 00 0a 01 50 03 00 00 47 00 79 00 6d");
        assert_eq!(
            event(&gym),
            Some(Event {
                location: 5,
                kind: EventKind::Meeting,
                text: String::from("Gym"),
                start: at(1, 1, 18, 30),
                alarm: Some(10),
                repeat: Some(Repeat::Hours(336)),
                ..Event::default()
            })
        );
        let bob = hex(
            "01 43 00 1a 00 03 02 00 07 d2 01 01 09 00 ff ff 00 00 03 07 00 42 00 6f 00 62 00 35 00 35 00 35 00 30 \
             00 31 00 34 00 32",
        );
        assert_eq!(
            event(&bob),
            Some(Event {
                location: 3,
                kind: EventKind::Call,
                text: String::from("Bob"),
                detail: String::from("5550142"),
                start: at(1, 1, 9, 0),
                ..Event::default()
            })
        );
        let memo = |often: &str| {
            hex(&alloc::format!(
                "01 43 00 1a 00 05 08 00 07 d2 01 01 {often} 04 55 00 52 00 65 00 6e 00 74"
            ))
        };
        assert_eq!(
            event(&memo("ff ff")),
            Some(Event {
                location: 5,
                kind: EventKind::Memo,
                text: String::from("Rent"),
                start: at(1, 1, 0, 0),
                repeat: Some(Repeat::Yearly),
                ..Event::default()
            })
        );
        let repeats = |often| event(&memo(often)).and_then(|e| e.repeat);
        assert_eq!((repeats("00 a8"), repeats("00 00")), (Some(Repeat::Hours(168)), None));
    }

    #[test]
    fn a_birthday_keeps_its_year_and_its_alarm() {
        let eva = |alarm: &str| {
            event(&hex(&alloc::format!(
                "01 43 00 1a 00 04 04 00 07 c4 03 02 55 55 {alarm} 07 b7 00 03 00 45 00 76 00 61"
            )))
            .expect("an entry")
        };
        let e = eva("00 02 a2 fe");
        assert_eq!(
            (e.kind, e.text.as_str(), e.born),
            (EventKind::Birthday, "Eva", Some(1975))
        );
        assert_eq!(e.start.map(|w| (w.month, w.day, w.hour)), Some((3, 2, 0)));
        assert_eq!(
            (e.repeat, e.alarm),
            (Some(Repeat::Yearly), Some(24 * 60)),
            "a day before"
        );
        // at 09:00 on the day, and none
        assert_eq!(
            (eva("00 00 d2 ee").alarm, eva("00 00 ff ff").alarm),
            (Some(-9 * 60), None)
        );
    }

    #[test]
    fn an_empty_place_is_no_entry() {
        assert_eq!(event(&hex("01 43 00 1a 00 00 10 01")), None);
        assert_eq!(todo(&hex("01 47 00 04 00 08 80 00 00 02 00 00 00 00")), None);
    }

    #[test]
    fn a_to_do_is_a_text_and_a_priority() {
        let eggs = |priority: &str| {
            hex(&alloc::format!(
                "01 47 00 04 {priority} 00 80 00 00 01 05 00 00 00 00 45 00 67 00 67 00 73 00 00"
            ))
        };
        for (byte, priority) in [("01", Priority::High), ("02", Priority::Medium), ("03", Priority::Low)] {
            assert_eq!(
                todo(&eggs(byte)),
                Some(Todo {
                    location: 0x8000_0001,
                    text: String::from("Eggs"),
                    priority,
                    ..Todo::default()
                })
            );
        }
    }

    #[test]
    fn a_damaged_answer_never_reads_past_its_end() {
        for whole in [
            "01 43 00 1a 00 05 01 00 07 d2 01 01 12 1e 00 0a 01 50 03 00 00 47 00 79 00 6d",
            "01 43 00 1a 00 04 04 00 07 c4 03 02 55 55 00 00 d2 ee 07 b7 00 03 00 45 00 76 00 61",
            "01 43 00 1a 00 05 08 00 07 d2 01 01 00 00 04 55 00 52 00 65 00 6e 00 74",
            "01 47 00 04 01 00 80 00 00 01 05 00 00 00 00 45 00 67 00 67 00 73 00 00",
        ] {
            let whole = hex(whole);
            for n in 0..whole.len() {
                let p = &whole[..n];
                assert!(event(p).is_none() && todo(p).is_none(), "{n} of {}", whole.len());
                let _ = (list_answer(p), todos_answer(p));
            }
            for k in 0..whole.len() {
                let mut p = whole.clone();
                p[k] = 0xFF;
                let _ = (event(&p), todo(&p), list_answer(&p), todos_answer(&p));
            }
        }
    }
}
