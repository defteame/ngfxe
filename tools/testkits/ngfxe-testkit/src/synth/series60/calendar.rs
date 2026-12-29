// SPDX-License-Identifier: MPL-2.0

//! A Series 60 phone's calendar with its to-do list ([`calendar`]), and its notes ([`notes`]).

use super::multimedia::numbers;
use super::{Cell, LONG_TEXT, TIME, Table, WHEN, WORD, compressed, count, database, store_again, text};

/// The first day of 2004, a Thursday, as the calendar numbers it.
pub const NEW_YEAR: u16 = 8766;

/// What an entry is, by its days and minutes.
#[derive(Clone, Copy, Debug)]
pub enum Is {
    /// A meeting: the day and the minute it begins at, and those it ends at.
    Meeting([u16; 4]),
    /// A memo: its first day and its last.
    Memo([u16; 2]),
    /// An anniversary, on this day.
    Anniversary(u16),
    /// A to-do: the day it is due, `u16::MAX` for one due on no day, its priority from 1, the highest, to 3, and the day it
    /// was done.
    Todo(u16, u16, Option<u16>),
}

/// How an entry comes again.
#[derive(Clone, Copy, Debug)]
pub struct Again<'a> {
    /// 1 by days, 2 by weeks, 3 by months, 5 by years.
    pub by: u8,
    /// Its first day and its last.
    pub days: [u16; 2],
    /// Each so many of them.
    pub every: u16,
    /// It has no last day.
    pub ever: bool,
    /// The days of the week, Monday the lowest bit, or of the month, its first.
    pub on: u32,
    /// The days taken out.
    pub without: &'a [u16],
}

/// An entry of a calendar.
#[derive(Clone, Copy, Debug)]
pub struct Planned<'a> {
    /// What it is.
    pub is: Is,
    /// Its words.
    pub text: &'a str,
    /// Its place.
    pub place: &'a str,
    /// How it comes again.
    pub again: Option<Again<'a>>,
    /// How many minutes before it the phone calls.
    pub alarm: Option<i32>,
    /// The kinds it is filed under, as one from a PC can be, by the phone's numbers (4 a meeting, 6 personal), those of its
    /// own (12) with a name.
    pub kinds: &'a [(u8, &'a str)],
    /// Who is asked to come, as one from a PC can say.
    pub guests: &'a [&'a str],
    /// What a phone that keeps its times in universal time says of the zone an entry was made in, in minutes: the zone's,
    /// those of its daylight saving, and what both come to on the entry's day; 99 each for days alone.
    pub zone: Option<[i16; 3]>,
}

impl<'a> Planned<'a> {
    /// `is` with these words, once, with no place and no alarm.
    #[must_use]
    pub const fn new(is: Is, text: &'a str) -> Planned<'a> {
        Planned {
            is,
            text,
            place: "",
            again: None,
            alarm: None,
            kinds: &[],
            guests: &[],
            zone: None,
        }
    }
}

/// `text` as an entry keeps it, and whether it does: one of more than 128 characters has a stream of its own.
fn said(text: &str) -> (Vec<u8>, bool) {
    let units = text.encode_utf16().count();
    let said = format!("{text}\u{2029}");
    ([count(units + 1), compressed(&said)].concat(), units <= 128)
}

/// The number of a text's UTF-16 units, and these.
fn counted(text: &str) -> Vec<u8> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut out = (units.len() as u32).to_le_bytes().to_vec();
    out.extend(units.iter().flat_map(|c| c.to_le_bytes()));
    out
}

/// The stream of a `text` that is not in its entry.
fn apart(text: &str) -> Vec<u8> {
    let store = [
        4,
        0x1000_3A1E,
        0x1000_0063,
        0,
        0x1000_3A1F,
        0,
        0x1000_0066,
        0,
        0x1000_3A25_u32,
    ];
    let mut b: Vec<u8> = store.iter().flat_map(|w| w.to_le_bytes()).collect();
    b.extend(said(text).0);
    b
}

/// The bytes of `p`, which is at `place`, and the `kept`th entry the phone kept; `apart` is the stream of a long text.
fn planned(p: &Planned<'_>, place: u32, kept: u32, apart: u32) -> Vec<u8> {
    let words = |w: &[u16]| w.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
    let (kind, more, done) = match p.is {
        Is::Meeting(_) => (0, 0x5008, false),
        Is::Todo(_, _, done) => (1, 0x5208, done.is_some()),
        Is::Memo(_) => (2, 0x5208, false),
        Is::Anniversary(_) => (3, 0x5208, false),
    };
    let (bytes, within) = said(p.text);
    let has = more & !(u16::from(!within) << 3)
        | u16::from(done)
        | u16::from(p.again.is_some()) << 1
        | u16::from(p.alarm.is_some()) << 4;
    let mut b = vec![kind];
    b.extend(place.to_le_bytes());
    b.extend(has.to_le_bytes());
    b.extend(kept.to_le_bytes());
    b.extend([1, 0, 0]);
    b.extend(words(&[NEW_YEAR, 547]));
    if let Some(a) = p.again {
        b.push(a.by);
        b.extend(words(&[a.days[0], a.days[1], a.every]));
        b.extend([0, u8::from(a.ever)]);
        match a.by {
            2 => b.extend([a.on as u8, 1]),
            3 => b.extend(a.on.to_le_bytes()),
            _ => {}
        }
        b.push(u8::from(!a.without.is_empty()));
        if !a.without.is_empty() {
            b.extend(count(a.without.len()));
            b.extend(words(a.without));
        }
    }
    if let Some(before) = p.alarm {
        let whole = u16::from(kind != 0);
        b.extend(text("CalenAlarmSound"));
        b.extend(words(&[(before + 1440) as u16 - whole, whole]));
    }
    if within {
        b.extend([8, 0, 0]);
        b.extend(bytes);
    } else {
        b.push(0);
        b.extend(apart.to_le_bytes());
    }
    match p.is {
        Is::Meeting(at) => b.extend(words(&at)),
        Is::Memo([first, last]) => b.extend(words(&[first, last, 0])),
        Is::Anniversary(day) => b.extend(words(&[day, day, 0, 2004, 0x0101])),
        Is::Todo(due, priority, done) => {
            b.extend([11, 0, 0, 0]);
            b.extend(words(&[due]));
            if due != u16::MAX {
                b.extend([0; 2]);
            }
            b.extend(done.iter().flat_map(|d| d.to_le_bytes()));
            b.extend([0; 3]);
            b.extend(words(&[priority]));
        }
    }
    b
}

/// A calendar whose entries are these, the ones in a stream together.
#[must_use]
pub fn calendar(streams: &[&[Planned<'_>]]) -> Vec<u8> {
    calendar_again(streams, 0)
}

/// The same, whose entries are in streams with numbers that were used `times` before, by entries deleted since.
#[must_use]
pub fn calendar_again(streams: &[&[Planned<'_>]], times: u8) -> Vec<u8> {
    const FIRST: u32 = 15;
    let used = u32::from(times) << 24;
    let list = |of: &[u32]| [count(of.len()), numbers(of)].concat();
    let with: Vec<u32> = (FIRST..).take(streams.len()).map(|n| n | used).collect();
    let mut all = vec![
        list(&[11]),
        list(&[]),
        list(&with),
        vec![0; 8],
        numbers(&[1]),
        vec![0],
        vec![0; 9],
        vec![0; 12],
        vec![0; 8],
        [vec![1, 1, 0xD0, 0], numbers(&[1, 2, 3, 4, 5, 6, 7, 8, 9])].concat(),
        text("To-do list"),
        text("Calendar"),
        [count(3), numbers(&[0x1000_00F1, 10, 0x1000_3A34, 12, 0x101F_A9E1, 14])].concat(),
        vec![0; 2],
    ];
    // the first entry a phone keeps has the number 2
    let mut kept = 2..;
    let mut long = Vec::new();
    for (entries, of) in streams.iter().zip(FIRST..) {
        let again = entries.iter().any(|p| p.again.is_some());
        let mut b = vec![if again { 1 } else { 2 }, entries.len() as u8];
        for ((p, n), kept) in entries.iter().zip(0u32..).zip(&mut kept) {
            let next = FIRST + (streams.len() + long.len()) as u32;
            b.extend(planned(p, n << 28 | used | of, kept, used | next));
            if !said(p.text).1 {
                long.push(apart(p.text));
            }
        }
        for p in *entries {
            b.extend(numbers(&[0x1100_00F2, 0]));
            b.extend(counted(p.place));
            b.extend(numbers(&[p.guests.len() as u32]));
            for guest in p.guests {
                b.extend([0, 2, 0, 0]);
                b.extend(counted(guest));
            }
            b.extend(NEW_YEAR.to_le_bytes());
            let mut kinds = numbers(&[p.kinds.len() as u32]);
            for (kind, name) in p.kinds {
                kinds.push(*kind);
                kinds.extend(counted(name));
            }
            kinds.extend([0; 12]);
            // the length, with five octets before it, as far as it goes into one; a zone counts thirteen more
            let mut length = kinds.len() + 5;
            if let Some(zone) = p.zone {
                kinds.extend([0; 4]);
                kinds.extend(zone.iter().flat_map(|w| w.to_le_bytes()));
                kinds.extend([0; 25]);
                length = kinds.len() + 18;
            }
            b.push(length as u8);
            b.extend(kinds);
        }
        all.push(b);
    }
    let long_ones = long.len();
    all.extend(long);
    let changed = if times == 0 { 2 } else { streams.len() + long_ones };
    store_again(&all, 13, changed, times)
}

/// The database of the notes `notes`, the first one's number 0.
#[must_use]
pub fn notes(notes: &[&str]) -> Vec<u8> {
    let row = |(note, id): (&&str, i64)| vec![Cell::Number(id), Cell::Number(TIME), Cell::Text((*note).to_owned())];
    database(&[Table {
        name: "Table1",
        columns: vec![("key", WORD, true), ("time", WHEN, true), ("memo", LONG_TEXT, true)],
        rows: notes.iter().zip(0..).map(row).collect(),
    }])
}

/// The file of the one note `note`, of a phone that keeps each in its own: a direct store, whose first stream names the text
/// and the program's name.
#[must_use]
pub fn note(note: &str) -> Vec<u8> {
    const PROGRAM: u32 = 0x101F_8E50;
    let mut file = numbers(&[0x1000_0037, 0x1000_3A12, PROGRAM, 0, 0]);
    let words = file.len() as u32;
    file.extend(text(note));
    let name = file.len() as u32;
    file.extend(numbers(&[PROGRAM]));
    file.extend(text("Note.app"));
    let first = file.len() as u32;
    file.extend(count(2));
    file.extend(numbers(&[PROGRAM, words, 0x1000_3A34, name]));
    file[16..20].copy_from_slice(&first.to_le_bytes());
    file
}
