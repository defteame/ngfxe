// SPDX-License-Identifier: MPL-2.0

//! A phone and ngfxe's PC that keep the same contacts, calendar and notes (`Job::Sync`): the entries, all made up here,
//! what a person does on the PC's side, and what the phone lists of itself, which a session is held to.

use std::time::Duration;

use ngfxe_emu_proto::common::LinkId;
use ngfxe_hostlink::virtual_pc::{Job, JobError, Outcome, Transport, Update};
use ngfxe_pc::fbus::personal::List;
use ngfxe_pc::sync::Synced;
use ngfxe_syncml::{Names, Service};
use ngfxe_testkit::trial::{Failed, say};

use crate::fail;
use crate::session::Linked;

/// How long a job looks for the phone.
pub const LOOK: Duration = Duration::from_secs(30);
/// The longest a job is waited for.
pub const LONGEST: Duration = Duration::from_secs(300);
/// Every store of the PC's, by the names a job takes.
pub const ALL: &[&str] = &["contacts", "calendar", "notes"];

/// The kinds of the PC's entries.
pub const CARD: &str = "text/x-vcard";
/// See [`CARD`].
pub const CALENDAR: &str = "text/x-vcalendar";
/// See [`CARD`].
pub const TEXT: &str = "text/plain";

/// The people.
pub const ANN: &str =
    "BEGIN:VCARD\r\nVERSION:2.1\r\nN:Sample;Ann\r\nTEL;HOME:5550100\r\nEMAIL:ann@example.com\r\nEND:VCARD\r\n";
/// See [`ANN`].
pub const BOB: &str = "BEGIN:VCARD\r\nVERSION:2.1\r\nN:Tester;Bob\r\nTEL;CELL:5550200\r\nEND:VCARD\r\n";
/// See [`ANN`].
pub const CARL: &str = "BEGIN:VCARD\r\nVERSION:2.1\r\nN:Model;Carl\r\nTEL;WORK:5550300\r\nEND:VCARD\r\n";
/// See [`ANN`].
pub const DORA: &str = "BEGIN:VCARD\r\nVERSION:2.1\r\nN:Pattern;Dora\r\nTEL;CELL:5550400\r\nEND:VCARD\r\n";
/// A meeting.
pub const LUNCH: &str = "BEGIN:VCALENDAR\r\nVERSION:1.0\r\nBEGIN:VEVENT\r\nSUMMARY:Lunch\r\nCATEGORIES:MEETING\r\n\
                         DTSTART:20260925T120000\r\nDTEND:20260925T130000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
/// A to-do.
pub const STAMPS: &str = "BEGIN:VCALENDAR\r\nVERSION:1.0\r\nBEGIN:VTODO\r\nSUMMARY:Buy stamps\r\nDUE:20260925T120000\r\n\
                          PRIORITY:1\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
/// A note.
pub const MILK: &str = "Milk and bread";

/// The phone's clock service, and what sets it: message 01, block 01 of 12 octets with 10:30 on 7 December 2026.
pub const PN_CLOCK: u8 = 0x19;
/// See [`PN_CLOCK`].
pub const SET_CLOCK: [u8; 14] = [0, 1, 1, 0x0C, 1, 3, 0x07, 0xEA, 12, 7, 10, 30, 0, 0];

/// What a session did to a store: entries the phone added, changed and deleted, and the PC's that went to it.
pub type Did = (&'static str, [u32; 4]);

/// The job that synchronises `stores` of `pc` over `on`.
#[must_use]
pub fn job(pc: &Service, on: Transport, stores: &[&str]) -> Job {
    job_as(Names::default(), pc, on, stores)
}

/// [`job`] with a phone that goes by the PC's `names`.
#[must_use]
pub fn job_as(names: Names, pc: &Service, on: Transport, stores: &[&str]) -> Job {
    Job::Sync {
        on,
        service: Box::new(pc.clone()),
        stores: stores.iter().map(|s| String::from(*s)).collect(),
        names: Box::new(names),
        versioned: true,
        obex_max: if on == Transport::Usb { 0x2000 } else { 0x400 },
        timeout: LOOK,
    }
}

/// `r` as a session that came to its end: `pc` has its stores, and what it did is returned.
///
/// # Errors
///
/// It ended in another way.
pub fn done(test: &str, pc: &mut Box<Service>, r: Result<Outcome, JobError>) -> Result<Vec<Did>, Failed> {
    let Ok(Outcome::Synced(Synced::Done(after))) = r else {
        return Err(fail(format!("{test}: the synchronisation ended with {r:?}")));
    };
    *pc = after;
    let told = pc.take_told();
    say(&format!("{test}: {told:?}"));
    if let Some(t) = told.iter().find(|t| t.refused != 0) {
        return Err(fail(format!("{test}: the phone refused entries: {t:?}")));
    }
    Ok(told
        .iter()
        .map(|t| (t.store, [t.added, t.changed, t.deleted, t.sent]))
        .collect())
}

/// What the PC has after a job that broke off, whose updates `ups` are: `pc` as it was by then.
pub fn broken_off(pc: &mut Box<Service>, ups: &[(LinkId, Update)]) {
    let had = ups.iter().rev().find_map(|(_, u)| match u {
        Update::Service { service, .. } => Some(service.0.clone()),
        _ => None,
    });
    stopped(pc, had);
}

/// The same, `had` the last the job told of what the PC has.
pub fn stopped(pc: &mut Box<Service>, had: Option<Box<Service>>) {
    if let Some(had) = had {
        *pc = had;
    }
    pc.left();
}

/// Whether an entry of the PC's was on its way when a session broke off, and nobody has heard of it since.
#[must_use]
pub fn unsure(pc: &Service) -> bool {
    pc.stores.iter().flat_map(|s| &s.entries).any(|e| e.sent)
}

/// `entries` put into the PC's stores, each with its kind.
///
/// # Errors
///
/// A store takes none of them.
pub fn put(pc: &mut Service, entries: &[(&str, &str)]) -> Result<(), Failed> {
    let entries: Vec<(&str, &[u8])> = entries.iter().map(|(k, d)| (*k, d.as_bytes())).collect();
    pc.put(&entries)
        .map(|_| ())
        .map_err(|why| fail(format!("the PC's store takes no entry: {why:?}")))
}

/// The PC's entry with `text` in the store `store` changed to `to`, or deleted.
pub fn change(pc: &mut Service, store: usize, text: &str, to: Option<&str>) {
    let s = &mut pc.stores[store];
    s.count += 1;
    for e in &mut s.entries {
        if !e.gone && String::from_utf8_lossy(&e.data).contains(text) {
            e.changed = s.count;
            match to {
                Some(d) => e.data = d.as_bytes().to_vec(),
                None => e.gone = true,
            }
        }
    }
}

/// The PC's cards that hold `text`.
#[must_use]
pub fn cards(pc: &Service, text: &str) -> usize {
    let held = pc.stores[0].entries.iter().filter(|e| !e.gone);
    held.filter(|e| String::from_utf8_lossy(&e.data).contains(text)).count()
}

/// The phone's contacts with their numbers, or what its calendar and its notes say, in order: read by Nokia's own
/// function on its USB (`usb`) or over the FBUS cable.
///
/// # Errors
///
/// The phone does not give them.
pub fn lists(l: &mut Linked, list: List, usb: bool) -> Result<Vec<String>, Failed> {
    let read = Job::ReadPersonal { list, wait: true };
    let job = if usb {
        Job::OnUsb {
            job: Box::new(read),
            timeout: LOOK,
        }
    } else {
        read
    };
    let found = match l.job(job, LONGEST).1 {
        Ok(Outcome::Personal(p)) => p.found,
        other => return Err(fail(format!("the phone's {list:?} are not read: {other:?}"))),
    };
    let mut all: Vec<String> = Vec::new();
    for x in found.contacts.iter().flatten() {
        let numbers: Vec<&str> = x.numbers.iter().map(|n| n.number.as_str()).collect();
        all.push(format!("{} {}", x.name, numbers.join(" ")));
    }
    if let Some(x) = &found.calendar {
        all.extend(x.events.iter().map(|e| e.text.clone()));
        all.extend(x.todos.iter().map(|e| e.text.clone()));
        all.extend(x.notes.iter().map(|e| e.text.clone()));
    }
    all.sort();
    Ok(all)
}
