// SPDX-License-Identifier: MPL-2.0

//! The operator's Sync service as the apps and the command line give and report it: the contacts, calendar entries and
//! to-dos in the files a person adds, what the service keeps for a list and as files of today, and what
//! *Synchronisation…* answers. The service (`ngfxe-ipnet`'s `sync`) keeps them the same as the phone's whenever the
//! phone's own Sync program synchronises.

use ngfxe_emu_proto::payload::SyncEntry;
use ngfxe_media::kind::Kind;
use ngfxe_media::personal::{self, Calendar, Contact, When};

use crate::command::Notice;

/// The octets of the files a person adds at once, at most: what the service keeps altogether (`ngfxe_syncml`'s
/// `OCTETS_MAX`, which this layer does not reach; `tests/tests/operator_bounds.rs` holds it equal).
pub const FILES_MAX: usize = 4 * 1024 * 1024;

/// The time in a file made when nobody knew the time.
const LONG_AGO: When = When {
    year: 1970,
    month: 1,
    day: 1,
    hour: 0,
    minute: 0,
    second: 0,
};

/// The answer when the phone's network has no Sync service (the option takes effect at restart).
pub const NO_SERVICE: &str = "Nothing was added: turn on Emulate operator network (Configuration › Network and \
                              internet), then restart the phone.";

/// The entries in `files`, each its name and its octets.
///
/// # Errors
///
/// A file that holds none, by name.
pub fn entries(files: &[(String, Vec<u8>)]) -> Result<Vec<SyncEntry>, String> {
    let mut out = Vec::new();
    for (name, data) in files {
        let all = personal::single::split(data);
        if all.is_empty() {
            return Err(format!(
                "{name} holds no contacts and no calendar entries: a contacts file ends in .vcf, a calendar in .ics or .vcs"
            ));
        }
        out.extend(all.into_iter().map(|(kind, data)| SyncEntry {
            content_type: String::from(match kind {
                Kind::VCard => "text/x-vcard",
                _ => "text/x-vcalendar",
            }),
            data,
        }));
    }
    Ok(out)
}

/// What the service keeps, read from its entries.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Kept {
    /// The contacts.
    pub contacts: Vec<Contact>,
    /// The calendar's entries and the to-dos; no notes.
    pub calendar: Calendar,
}

/// The entries as records, each list's numbered from 1.
#[must_use]
pub fn kept(entries: &[SyncEntry]) -> Kept {
    let mut k = Kept::default();
    for e in entries {
        if e.content_type.eq_ignore_ascii_case("text/x-vcard") {
            k.contacts
                .extend(personal::vcard::read(&e.data).into_iter().map(|c| c.contact));
        } else {
            let mut c = personal::vcal::read(&e.data);
            k.calendar.events.append(&mut c.events);
            k.calendar.todos.append(&mut c.todos);
        }
    }
    for (n, c) in (1..=u16::MAX).zip(&mut k.contacts) {
        c.location = n;
    }
    for (n, e) in (1..).zip(&mut k.calendar.events) {
        e.location = n;
    }
    for (n, t) in (1..).zip(&mut k.calendar.todos) {
        t.location = n;
    }
    k
}

/// What the service keeps as files address books and calendars of today import (vCard 3.0, iCalendar 2.0), made `unix`
/// seconds after 1970: each its name, its media type and its text, none for a list with nothing in it.
#[must_use]
pub fn files(k: &Kept, unix: u64) -> Vec<(&'static str, &'static str, String)> {
    let mut out = Vec::new();
    if !k.contacts.is_empty() {
        out.push(("contacts.vcf", "text/vcard", personal::vcard::write(&k.contacts)));
    }
    if !(k.calendar.events.is_empty() && k.calendar.todos.is_empty()) {
        let (y, mo, d, h, mi, s) = crate::folder::civil(unix);
        let two = |n: u32| u8::try_from(n).unwrap_or(0);
        let made = When::new(u16::try_from(y).unwrap_or(0), two(mo), two(d), two(h), two(mi), two(s));
        let made = made.unwrap_or(LONG_AGO);
        out.push((
            "calendar.ics",
            "text/calendar",
            personal::ical::write(&k.calendar, made),
        ));
    }
    out
}

/// Whether entries go to the service, and what the command answers: `service`, the phone's network has it.
#[must_use]
pub fn sync_in(service: bool, entries: &[SyncEntry]) -> (bool, Notice) {
    if !service {
        return (false, Notice::error(NO_SERVICE));
    }
    let k = kept(entries);
    let counted = [
        (k.contacts.len(), "contact", "contacts"),
        (k.calendar.events.len(), "calendar entry", "calendar entries"),
        (k.calendar.todos.len(), "to-do", "to-dos"),
    ];
    let all: Vec<String> = counted
        .iter()
        .filter(|(n, ..)| *n > 0)
        .map(|(n, one, more)| format!("{n} {}", if *n == 1 { one } else { more }))
        .collect();
    let what = match all.as_slice() {
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => all.concat(),
    };
    let one = counted.iter().map(|(n, ..)| n).sum::<usize>() == 1;
    (
        true,
        Notice::info(format!(
            "{what} added. The phone gets {} when it next synchronises.",
            if one { "it" } else { "them" }
        )),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANN: &[u8] = b"BEGIN:VCARD\r\nVERSION:3.0\r\nN:Virtanen;Anna;;;\r\nTEL;TYPE=CELL:+358401\r\nEND:VCARD\r\n";
    const DAY: &[u8] =
        b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nDTSTART:20261228T120000\r\nSUMMARY:Lunch\r\n\
        END:VEVENT\r\nBEGIN:VTODO\r\nSUMMARY:Milk\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";

    fn both() -> Vec<SyncEntry> {
        entries(&[
            (String::from("Anna.vcf"), ANN.to_vec()),
            (String::from("day.ics"), DAY.to_vec()),
        ])
        .unwrap()
    }

    #[test]
    fn files_become_entries_and_entries_files() {
        let all = both();
        let kinds: Vec<_> = all.iter().map(|e| e.content_type.as_str()).collect();
        assert_eq!(kinds, ["text/x-vcard", "text/x-vcalendar", "text/x-vcalendar"]);
        let k = kept(&all);
        assert_eq!(k.contacts[0].name, "Anna Virtanen");
        assert_eq!(k.calendar.events[0].text, "Lunch");
        assert_eq!(k.calendar.todos[0].text, "Milk");
        let twice = kept(&[all.clone(), all.clone()].concat());
        assert_eq!(twice.contacts.iter().map(|c| c.location).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(
            twice.calendar.todos.iter().map(|t| t.location).collect::<Vec<_>>(),
            [1, 2]
        );
        let all = files(&k, 1_798_200_000);
        let names: Vec<_> = all.iter().map(|(n, t, _)| (*n, *t)).collect();
        assert_eq!(
            names,
            [("contacts.vcf", "text/vcard"), ("calendar.ics", "text/calendar")]
        );
        assert!(all[1].2.contains("DTSTAMP:20261225T120000Z\r\n"), "{}", all[1].2);
        assert_eq!(files(&Kept::default(), 0), []);
        let why = entries(&[(String::from("Sky.jpg"), vec![0xFF, 0xD8])]).unwrap_err();
        assert!(why.starts_with("Sky.jpg holds no contacts"), "{why}");
    }

    #[test]
    fn the_answers_say_what_is_true() {
        let (send, n) = sync_in(false, &both());
        assert!(!send && n.error && n.text == NO_SERVICE);
        let (send, n) = sync_in(true, &both());
        assert!(send && !n.error);
        assert_eq!(
            n.text,
            "1 contact, 1 calendar entry and 1 to-do added. The phone gets them when it next synchronises."
        );
        assert_eq!(
            sync_in(true, &both()[..1]).1.text,
            "1 contact added. The phone gets it when it next synchronises."
        );
    }
}
