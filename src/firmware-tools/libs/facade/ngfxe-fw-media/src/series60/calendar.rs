// SPDX-License-Identifier: MPL-2.0

//! A Series 60 phone's calendar, with the to-do list (`System/Data/Calendar`), and its notes (`System/Data/Notepad.dat`)
//! \[C:run: the 7610's and the 6600's\].
//!
//! The calendar is a permanent store with several entries to a stream. An entry says what it is, how it comes again, its
//! alarm, its words and its days, and after the last of a stream's is the place of each. Days are counted from 1 January
//! 1980 and hours in minutes, both on the phone's own clock: they are what it shows, whatever its zone. Only a 9500
//! keeps its meetings in universal time, and shows them by its home city's ([`Home`]) \[C:run\].

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_fmt_symbian::database::{Database, Row};
use ngfxe_fmt_symbian::store::Values;
use ngfxe_media::personal::{Event, EventKind, Note, Priority, Repeat, Todo, When};

use super::clock::{self, Home};
use super::kept::{Kept, Streams, plain};

/// What the store's first stream names the calendar by.
const CALENDAR: u32 = 0x1000_00F1;
/// The word before an entry's place.
const PLACE: u32 = 0x1100_00F2;
/// Of an entry's attributes: a to-do that is done, an entry that comes again, its words are in it, one with an alarm.
const DONE: u16 = 0x01;
const AGAIN: u16 = 0x02;
const WITHIN: u16 = 0x08;
const ALARM: u16 = 0x10;
/// What a stream of an entry's words begins with: a store of its own whose one text has no looks.
const WORDS: [u32; 9] = [
    4,
    0x1000_3A1E,
    0x1000_0063,
    0,
    0x1000_3A1F,
    0,
    0x1000_0066,
    0,
    0x1000_3A25,
];
/// The minutes of a day.
const DAY: u16 = 1440;
/// The last year of the phone's calendar.
const LAST: u16 = 2100;

/// An entry of the calendar's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Planned {
    Event(Event),
    Todo(Todo),
}

/// The day of a to-do that is due on none.
const NEVER: u16 = u16::MAX;
/// The alarm of an entry whose own was too far from it to be kept: none.
const NO_ALARM: (u16, u16) = (u16::MAX, 0);
/// The length of what is behind an entry's kinds where a zone is there too, by its octet, and what that is in bytes.
const ZONED: usize = 60;
const BEFORE_ZONE: usize = 16;
/// In the place of a zone's minutes: the entry has days alone.
const NO_ZONE: i16 = 99;

/// The `minute` of the day numbered `day`.
fn at(day: u16, minute: u16) -> Option<When> {
    after((day, minute), 0)
}

/// So many minutes `later` than the minute of a day.
fn after((day, minute): (u16, u16), later: i64) -> Option<When> {
    let minute = i64::from(Some(minute).filter(|m| *m < DAY)?);
    clock::on(i64::from(day), minute.checked_add(later)?).filter(|w| w.year <= LAST)
}

/// How an entry comes again.
struct Again {
    /// `None` where it is not in one of the ways the phone's own list of them has.
    every: Option<Repeat>,
    /// The last day; `None` for one that comes for ever.
    until: Option<u16>,
    /// The days taken out.
    without: Vec<u16>,
}

/// How the entry `v` is in comes again; `None` where the rest of it can't be found.
fn again(v: &mut Values<'_>) -> Option<Again> {
    let (kind, first, last, every) = (v.u8()?, v.u16()?, v.u16()?, v.u16()?);
    v.u8()?;
    let ever = v.u8()? == 1;
    let hours = |each: u16| every.checked_mul(each).filter(|h| *h > 0).map(Repeat::Hours);
    let once = every == 1;
    let every = match kind {
        1 => hours(24),
        2 => {
            // the days of the week, Monday the lowest bit, and the one a week begins with
            let days = u32::from(v.u8()?);
            v.u8()?;
            let first = u32::from(first).wrapping_add(1).wrapping_rem(7);
            hours(168).filter(|_| days.checked_shr(first) == Some(1) && days.is_power_of_two())
        }
        3 => {
            // the days of the month, its first the lowest bit
            let days = v.u32()?;
            let day = at(first, 0).map(|w| u32::from(w.day));
            let own = days.is_power_of_two() && days.trailing_zeros().checked_add(1) == day;
            (once && own).then_some(Repeat::Monthly)
        }
        5 => once.then_some(Repeat::Yearly),
        _ => return None,
    };
    let mut without = Vec::new();
    match v.u8()? {
        0 => {}
        1 => {
            for _ in 0..v.count()? {
                without.push(v.u16()?);
            }
        }
        _ => return None,
    }
    Some(Again {
        every,
        until: (!ever).then_some(last),
        without,
    })
}

/// The words `v` is at, their number first.
fn words(v: &mut Values<'_>) -> Option<String> {
    let units = usize::try_from(v.count()?).ok()?;
    Some(plain(v.compressed(units)?.trim_end_matches('\u{2029}')))
}

/// The words of an entry with more than 128 characters, in this stream of `store`.
fn apart(store: &Streams<'_>, number: u32) -> Option<String> {
    let bytes = store.stream(number)?;
    let mut v = Values::new(&bytes);
    for word in WORDS {
        v.u32().filter(|w| *w == word)?;
    }
    words(&mut v).filter(|_| v.left() == 0)
}

/// An entry as its bytes have it, before what is behind the last of a stream's says whether it is in universal time.
enum Draft {
    Event {
        event: Event,
        /// Its beginning and its end, each a day and a minute.
        start: (u16, u16),
        end: Option<(u16, u16)>,
        /// The days taken out.
        without: Vec<u16>,
    },
    Todo(Todo),
}

impl Draft {
    /// The entry, at this `place`. `utc`: it is in universal time, and was made where a clock added so many minutes to it;
    /// it is shown by the clocks `at_home`.
    fn planned(self, place: &str, utc: Option<i64>, at_home: Option<Home>) -> Option<Planned> {
        let shown = |at: (u16, u16)| {
            let adds = match (utc, at_home) {
                (None, _) => 0,
                (Some(_), Some(home)) => home.adds(at)?,
                (Some(there), None) => there,
            };
            after(at, adds)
        };
        let (mut event, start, end, without) = match self {
            Draft::Todo(t) => return Some(Planned::Todo(t)),
            Draft::Event {
                event,
                start,
                end,
                without,
            } => (event, start, end, without),
        };
        event.detail = plain(place);
        let first = shown(start)?;
        event.start = Some(first);
        if let Some(end) = end {
            event.end = Some(shown(end)?);
        }
        for day in without {
            // the days are the clock's own
            event.without.push(When {
                hour: first.hour,
                minute: first.minute,
                ..at(day, 0)?
            });
        }
        Some(Planned::Event(event))
    }
}

/// The entry of `store` that `v` is at; `None` where its end can't be found, and in it `None` for one that says what is
/// not understood.
fn entry(store: &Streams<'_>, v: &mut Values<'_>) -> Option<Option<Draft>> {
    // its stream and its place there, and the number it had when it was last kept, which the phone finds it by
    let (is, _, has, location) = (v.u8()?, v.u32()?, v.u16()?, v.u32()?);
    // how it is synchronised, and when it was changed last
    v.take(7)?;
    let again = if has & AGAIN == 0 { None } else { Some(again(v)?) };
    let alarm = if has & ALARM == 0 {
        None
    } else {
        // its sound; how many minutes before, a day added, and for an entry of whole days one of them apart
        v.text()?;
        Some((v.u16()?, v.u16()?))
    };
    let text = if has & WITHIN == 0 {
        v.u8().filter(|b| *b == 0)?;
        apart(store, v.u32()?)
    } else {
        v.take(3).filter(|b| **b == [8, 0, 0])?;
        Some(words(v)?)
    };
    if is == 1 {
        // the list it is in, of which the phone shows one
        v.u32()?;
        let due = v.u16()?;
        let done = has & DONE != 0;
        // two bytes only a due day has after it, three more, and when it was done
        v.take(if due == NEVER { 0 } else { 2 })?;
        v.take(if done { 5 } else { 3 })?;
        let priority = match v.u16()? {
            1 => Some(Priority::High),
            2 => Some(Priority::Medium),
            3 => Some(Priority::Low),
            _ => None,
        };
        let todo = || {
            Some(Draft::Todo(Todo {
                location,
                text: text?,
                due: if due == NEVER { None } else { Some(at(due, 0)?) },
                priority: priority?,
                done,
                alarm: None,
            }))
        };
        return Some(todo().filter(|_| again.is_none() && alarm.is_none()));
    }
    let (kind, start, end) = match is {
        0 => (EventKind::Meeting, (v.u16()?, v.u16()?), Some((v.u16()?, v.u16()?))),
        2 => {
            let (first, last) = (v.u16()?, v.u16()?);
            v.take(2)?;
            (EventKind::Memo, (first, 0), Some((last, 0)))
        }
        3 => {
            let day = v.u16()?;
            // the day again, and its year
            v.take(8)?;
            (EventKind::Anniversary, (day, 0), None)
        }
        _ => return None,
    };
    let event = || {
        let mut e = Event {
            location,
            kind,
            text: text?,
            ..Event::default()
        };
        let mut without = Vec::new();
        if let Some((before, more)) = alarm.filter(|a| *a != NO_ALARM) {
            let before = i32::from(before).checked_add(i32::from(more))?;
            e.alarm = Some(before.checked_sub(i32::from(DAY))?);
            (more == u16::from(kind.whole_days())).then_some(())?;
        }
        if let Some(a) = again {
            e.repeat = Some(a.every?);
            if let Some(day) = a.until {
                e.until = Some(at(day, 0)?);
            }
            without = a.without;
        }
        Some(Draft::Event {
            event: e,
            start,
            end,
            without,
        })
    };
    Some(event())
}

/// A text of UTF-16 behind the number of its units.
fn counted(v: &mut Values<'_>) -> Option<String> {
    let units = usize::try_from(v.u32()?).ok()?;
    let (text, _) = v.take(units.checked_mul(2)?)?.as_chunks::<2>();
    let text: Vec<u16> = text.iter().map(|c| u16::from_le_bytes(*c)).collect();
    String::from_utf16(&text).ok()
}

/// What the clock added where the entry was made whose zone `v` is at, in minutes; `None` in it for one of days alone.
fn zone(v: &mut Values<'_>) -> Option<Option<i64>> {
    // the zone's own minutes and those of its daylight saving, and what both come to on the entry's day
    v.take(4)?;
    let adds = i16::from_le_bytes(v.u16()?.to_le_bytes());
    // whether summer is at the year's turn there; the day daylight saving begins and the one it ends, each with its minute
    // in universal time; and what is not known
    v.take(25)?;
    Some((adds != NO_ZONE).then_some(i64::from(adds)))
}

/// The entries in a stream of `store`'s; `None` where it is not one of them to its end.
fn stream(store: &Streams<'_>, bytes: &[u8], at_home: Option<Home>) -> Option<Vec<Option<Planned>>> {
    let mut v = Values::new(bytes);
    // whether they come again
    v.u8()?;
    let drafts = (0..v.u8()?).map(|_| entry(store, &mut v)).collect::<Option<Vec<_>>>()?;
    let mut all = Vec::with_capacity(drafts.len());
    for draft in drafts {
        v.u32().filter(|n| *n == PLACE)?;
        v.u32()?;
        let place = counted(&mut v)?;
        // who is asked to come, which one that came from elsewhere may say: what each is and has answered, and the name
        for _ in 0..v.u32()? {
            v.take(4)?;
            counted(&mut v)?;
        }
        // the day it was changed
        v.u16()?;
        // the length of the rest, five octets before it included, in an octet it may be too long for
        let (length, from) = (usize::from(v.u8()?), v.left());
        // the kinds such an entry is filed under, those of its own with their name
        for _ in 0..v.u32()? {
            v.u8()?;
            counted(&mut v)?;
        }
        let kinds = from.wrapping_sub(v.left());
        let rest = length.wrapping_sub(5).wrapping_sub(kinds) & 0xFF;
        let utc = if rest == ZONED {
            v.take(BEFORE_ZONE)?;
            zone(&mut v)?
        } else {
            v.take(rest)?;
            None
        };
        all.push(draft.and_then(|d| d.planned(&place, utc, at_home)));
    }
    (v.left() == 0).then_some(all)
}

/// The entries in `file`, of a phone `at_home` there; `None` where it does not read as a calendar.
pub(super) fn read(file: &[u8], at_home: Option<Home>) -> Option<Kept<Planned>> {
    let store = Streams::open(file)?;
    let root = store.first()?;
    let mut v = Values::new(&root);
    let mut names = (0..v.count()?).map_while(|_| Some((v.u32()?, v.u32()?)));
    let (_, calendar) = names.find(|(name, _)| *name == CALENDAR)?;
    let parts = store.stream(calendar)?;
    let mut v = Values::new(&parts);
    // the to-do lists, and a list that was always empty
    v.take(12)?;
    let list = store.stream(v.u32()?)?;
    let mut v = Values::new(&list);
    let (mut all, mut lost) = (Vec::new(), 0usize);
    let mut seen = BTreeSet::new();
    for _ in 0..v.count()? {
        // each once, by the part of a number that a store goes by; its highest octet counts how often that was used again
        let number = v.u32()?;
        if !seen.insert(number & 0x00FF_FFFF) {
            continue;
        }
        let bytes = store.stream(number).unwrap_or_default();
        match stream(&store, &bytes, at_home) {
            Some(entries) => all.extend(entries),
            // how many it says there are
            None => lost = lost.saturating_add(bytes.get(1).map_or(1, |n| usize::from(*n).max(1))),
        }
    }
    Some(Kept::of(all.into_iter(), lost))
}

/// The note in `row`.
fn note(row: &Row) -> Option<Note> {
    Some(Note {
        location: u32::try_from(row.number("key")?).ok()?,
        text: plain(row.text("memo")?),
    })
}

/// The notes in `file`; `None` where it does not read as a database of them.
pub(super) fn notes(file: &[u8]) -> Option<Kept<Note>> {
    let rows = Database::open(file)?.rows("Table1")?;
    Some(Kept::of(rows.rows.iter().map(note), rows.lost))
}
