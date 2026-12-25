// SPDX-License-Identifier: MPL-2.0

//! A Series 60 phone's calls, from the database of its log (`System/Data/Logdbu.dat`) \[C:run: the 7610's and the 6600's\].
//!
//! The log has a row for each call, message and connection. A call that is in the phone's list of dialled, received or missed
//! ones says which; one that says none is in none of them. The phone shows a number once in a list, by its newest call: an
//! earlier one says which came after it, and is left out here too.

use alloc::string::String;

use ngfxe_fmt_symbian::database::{Database, Row, Value};
use ngfxe_media::personal::{Call, CallList};

use super::clock::Clock;
use super::kept::{Kept, plain};

/// What the log numbers a voice call by.
const VOICE: i64 = 0x1000_550D;

/// The call in `row`, which is in the list `list`.
fn call(row: &Row, list: i64, clock: Clock) -> Option<Call> {
    let text = |column: &str| match row.value(column) {
        None => Some(String::new()),
        Some(Value::Text(t)) => Some(plain(t)),
        Some(_) => None,
    };
    Some(Call {
        list: match list {
            1 => CallList::Received,
            2 => CallList::Dialled,
            3 => CallList::Missed,
            _ => return None,
        },
        location: 0,
        number: text("Number")?,
        name: text("Remote")?,
        time: clock.when(row.number("ETime")?),
    })
}

/// The calls in `file`, the newest first, at the times `clock` shows; `None` where it does not read as the log's database.
pub(super) fn read(file: &[u8], clock: Clock) -> Option<Kept<Call>> {
    let db = Database::open(file)?;
    let kinds = db.rows("Type")?;
    let voice = kinds
        .rows
        .iter()
        .find(|r| r.number("UId") == Some(VOICE))?
        .number("Id")?;
    let mut events = db.rows("Event")?;
    events.rows.sort_by_key(|r| core::cmp::Reverse(r.number("ETime")));
    let listed = events
        .rows
        .iter()
        .filter(|r| r.number("EType") == Some(voice) && r.value("Duplicate").is_none())
        .filter_map(|r| r.number("Recent").filter(|n| *n > 0).map(|n| call(r, n, clock)));
    let mut kept = Kept::of(listed, events.lost);
    let mut places = [0u16; 3];
    for c in &mut kept.records {
        // its place in its list, as the released phones count them
        let place = match c.list {
            CallList::Missed => &mut places[0],
            CallList::Received => &mut places[1],
            CallList::Dialled => &mut places[2],
        };
        *place = place.saturating_add(1);
        c.location = *place;
    }
    Some(kept)
}
