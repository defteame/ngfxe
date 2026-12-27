// SPDX-License-Identifier: MPL-2.0

//! The operator's Sync service as the apps and the command line give and report it: the contacts, calendar entries and
//! to-dos in the files a person adds, what the service keeps for a list and as files of today, and what
//! *Synchronisation…* answers. The service (`ngfxe-ipnet`'s `sync`) keeps them the same as the phone's whenever the
//! phone's own Sync program synchronises. Notes come from a phone that synchronises them.

use ngfxe_emu_proto::payload::{SyncEntry, SyncStore};
use ngfxe_media::kind::Kind;
use ngfxe_media::personal::{self, Calendar, Contact, Note, When};
use serde::{Deserialize, Serialize};

use crate::command::Notice;
use crate::content::Via;

/// The octets of the files a person adds at once, at most: what the service keeps altogether (`ngfxe_syncml`'s
/// `OCTETS_MAX`, which this layer does not reach; `tests/tests/operator_bounds.rs` holds it equal).
pub const FILES_MAX: usize = 4 * 1024 * 1024;

/// The media type of a note.
const NOTE: &str = "text/plain";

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

/// The answer while the computer beside the phone has the service (`content::syncs`).
pub const AT_IT: &str = "Nothing was added: the phone is synchronising. Add it when that is done.";

/// How a synchronisation of the phone with the computer beside it goes, over a cable, infrared or Bluetooth, as a page
/// shows it. What it changed is the Sync service's to say, as after one over the air.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PcSync {
    /// Where it stands.
    pub stage: PcSyncStage,
    /// What it waits for, or why it failed, in whole sentences.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub why: Option<String>,
    /// It is the phone's own Sync program that will synchronise, over the network: the computer only makes the phone ready
    /// for that. Left out where not.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub air: bool,
    /// The link the person chose for it. Left out where they chose none, and it goes over the phone's first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub over: Option<Via>,
}

impl PcSync {
    /// One that did not come to its end, for `why`.
    #[must_use]
    pub fn failed(why: &str) -> PcSync {
        PcSync {
            stage: PcSyncStage::Failed,
            why: Some(why.to_owned()),
            air: false,
            over: None,
        }
    }
}

/// Where a synchronisation with the computer beside the phone stands ([`PcSync`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PcSyncStage {
    /// Nobody asked for one.
    #[default]
    None,
    /// It waits for its link.
    Waiting,
    /// It looks for the phone, or the two are at it.
    Running,
    /// Nothing began: the phone has to start again once first, which the person agrees to ([`PcSync::why`]).
    NeedsRestart,
    /// The phone switches itself off for that. A page switches it on and asks again.
    Restarting,
    /// The phone's own Sync program can have its settings ([`PcSync::air`]).
    Ready,
    /// The two have the same.
    Done,
    /// It did not come to its end, or did not begin.
    Failed,
}

/// What a page says of a synchronisation with the computer beside the phone ([`PcSync::why`]).
pub mod words {
    /// No phone runs.
    pub const NO_PHONE: &str = "Start the phone first: it synchronises while it runs.";
    /// Its software was not seen to synchronise with a computer.
    pub const NO_LINK: &str = "This phone doesn't synchronise with a computer.";
    /// Its network has no Sync service, which keeps the entries (the option takes effect at restart).
    pub const NO_SERVICE: &str =
        "Turn on Emulate operator network (Configuration › Network and internet), then restart the phone.";
    /// A PC tool is connected.
    pub const TOOL: &str = "A PC tool has the link. This waits until it disconnects.";
    /// It never answered on its cable.
    pub const SILENT: &str = "The phone didn't answer. It may still be starting. If it isn't, switch it off and on.";
    /// Nobody answered over infrared.
    pub const NOT_FOUND: &str = "The phone was not found. Turn on its infrared, then try again.";
    /// Nobody answered over Bluetooth.
    pub const NOT_ON_AIR: &str = "The phone was not found. Turn on its Bluetooth, then try again.";
    /// Over Bluetooth it asks its person whether the computer may connect.
    pub const ACCEPT: &str = "If the phone asks, let “ngfxe PC” connect.";
    /// Its person said no to that, or nothing.
    pub const NOT_ACCEPTED: &str = "The connection was not accepted on the phone. Try again, and press Yes there.";
    /// The code entered on it is not the computer's.
    pub const WRONG_CODE: &str = "The code entered on the phone was a different one. Try again, and enter the code \
                                  shown here.";
    /// It refuses before it begins.
    pub const NOT_NOW: &str = "The phone isn't ready. Set its clock, go to the start screen, press OK on any message.";
    /// It has to start again before it can ([`super::PcSyncStage::NeedsRestart`]).
    pub const RESTART: &str = "The phone has to restart once before it can synchronise. Save what you're writing first: \
                               an unsaved text and a running game are lost.";
    /// It did not take what it has to restart for.
    pub const NO_RESTART: &str = "The phone didn't answer, and stays on. Go to its start screen, then try again.";
    /// It needs no restart after all.
    pub const READY: &str = "The phone can synchronise without a restart. Try again.";
    /// It left before the end.
    pub const ENDED: &str = "The phone stopped before the end. Try again: nothing is doubled.";
    /// Its cable came out.
    pub const CABLE_OUT: &str = "The cable was taken out before the end. Plug it in, press OK on any message on the \
                                 phone, then try again. If the phone doesn't answer, switch it off and on.";
    /// The person stopped it.
    pub const STOPPED: &str = "Cancelled. Synchronise again when you like: nothing is doubled.";
}

/// What a page says while the phone asks its person for the computer's `code`.
#[must_use]
pub fn enter(code: &str) -> String {
    format!("If the phone asks for a code, enter {code}. It waits only a short time.")
}

/// The entries in `files`, each its name and its octets. `notes`: a `.txt` file of UTF-8 is a note. An app leaves it
/// out: not every phone synchronises notes.
///
/// # Errors
///
/// A file that holds none, by name.
pub fn entries(files: &[(String, Vec<u8>)], notes: bool) -> Result<Vec<SyncEntry>, String> {
    let mut out = Vec::new();
    for (name, data) in files {
        let text = notes && name.to_ascii_lowercase().ends_with(".txt") && !data.is_empty();
        if text && std::str::from_utf8(data).is_ok() {
            out.push(SyncEntry {
                content_type: String::from(NOTE),
                data: data.clone(),
            });
            continue;
        }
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
    /// The calendar's entries, the to-dos and the notes.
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
        } else if e.content_type.eq_ignore_ascii_case(NOTE) {
            k.calendar.notes.push(Note {
                location: 0,
                text: String::from_utf8_lossy(&e.data).into_owned(),
            });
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
    for (n, t) in (1..).zip(&mut k.calendar.notes) {
        t.location = n;
    }
    k
}

/// What a person knows an entry by: a contact's name, or its number or address where it has none; what a calendar entry,
/// a to-do or a note says, its first line.
#[must_use]
pub fn name(e: &SyncEntry) -> String {
    let k = kept(std::slice::from_ref(e));
    let contact = k.contacts.into_iter().next().map(|c| {
        let number = c.numbers.into_iter().map(|n| n.number);
        let all = std::iter::once(c.name).chain(number).chain(c.emails);
        all.into_iter().find(|s| !s.trim().is_empty()).unwrap_or_default()
    });
    let c = k.calendar;
    let said = (c.events.into_iter().map(|e| e.text))
        .chain(c.todos.into_iter().map(|t| t.text))
        .chain(c.notes.into_iter().map(|n| n.text));
    let line = |s: String| s.lines().map(str::trim).find(|l| !l.is_empty()).map(String::from);
    contact.or_else(|| said.filter_map(line).next()).unwrap_or_default()
}

/// What the phone didn't take, `refused`, and apart from it what was deleted here: `kept`, all the service keeps, has
/// it no more. A phone may answer a deletion with an error and delete the entry all the same \[C:run\].
#[must_use]
pub fn deletions<'a>(kept: &[SyncEntry], refused: &'a [SyncEntry]) -> (Vec<&'a SyncEntry>, Vec<&'a SyncEntry>) {
    refused.iter().partition(|e| kept.contains(e))
}

/// The store an entry is in.
#[must_use]
pub fn store(e: &SyncEntry) -> SyncStore {
    if e.content_type.eq_ignore_ascii_case("text/x-vcard") {
        SyncStore::Contacts
    } else if e.content_type.eq_ignore_ascii_case(NOTE) {
        SyncStore::Notes
    } else {
        SyncStore::Calendar
    }
}

/// What the service keeps as files, made `unix` seconds after 1970: the contacts and the calendar as address books and
/// calendars of today import them (vCard 3.0, iCalendar 2.0), none for a list with nothing in it, and a text for each
/// note. Each file is its name, its media type and its text.
#[must_use]
pub fn files(k: &Kept, unix: u64) -> Vec<(String, &'static str, String)> {
    let mut out = Vec::new();
    if !k.contacts.is_empty() {
        out.push((
            String::from("contacts.vcf"),
            "text/vcard",
            personal::vcard::write(&k.contacts),
        ));
    }
    if !(k.calendar.events.is_empty() && k.calendar.todos.is_empty()) {
        let (y, mo, d, h, mi, s) = crate::folder::civil(unix);
        let two = |n: u32| u8::try_from(n).unwrap_or(0);
        let made = When::new(u16::try_from(y).unwrap_or(0), two(mo), two(d), two(h), two(mi), two(s));
        let made = made.unwrap_or(LONG_AGO);
        out.push((
            String::from("calendar.ics"),
            "text/calendar",
            personal::ical::write(&k.calendar, made),
        ));
    }
    let notes = personal::notes(&k.calendar.notes, &[]);
    out.extend(notes.into_iter().map(|(name, text)| (name, NOTE, text)));
    out
}

/// Whether entries go to the service, and what the command answers: `service`, the phone's network has it; `out`, the
/// computer beside the phone has it now.
#[must_use]
pub fn sync_in(service: bool, out: bool, entries: &[SyncEntry]) -> (bool, Notice) {
    if !service {
        return (false, Notice::error(NO_SERVICE));
    }
    if out {
        return (false, Notice::error(AT_IT));
    }
    if entries.is_empty() {
        // those it keeps already, which may be at the phone
        return (true, Notice::info("They go to the phone when it next synchronises."));
    }
    let k = kept(entries);
    let counted = [
        (k.contacts.len(), "contact", "contacts"),
        (k.calendar.events.len(), "calendar entry", "calendar entries"),
        (k.calendar.todos.len(), "to-do", "to-dos"),
        (k.calendar.notes.len(), "note", "notes"),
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
        let files = [
            (String::from("Anna.vcf"), ANN.to_vec()),
            (String::from("day.ics"), DAY.to_vec()),
        ];
        entries(&files, false).unwrap()
    }

    #[test]
    fn a_refused_entry_that_is_kept_no_more_was_deleted_here() {
        let all = both();
        let note = SyncEntry {
            content_type: String::from("text/plain"),
            data: b"Milk and bread".to_vec(),
        };
        let refused = [all[0].clone(), note.clone()];
        assert_eq!(deletions(&all, &refused), (vec![&all[0]], vec![&note]));
        assert_eq!(deletions(&all, &all).1, Vec::<&SyncEntry>::new());
        let stores: Vec<_> = refused.iter().chain(&all[1..]).map(store).collect();
        let (contacts, calendar) = (SyncStore::Contacts, SyncStore::Calendar);
        assert_eq!(stores, [contacts, SyncStore::Notes, calendar, calendar]);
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
        assert_eq!(
            all.iter().map(name).collect::<Vec<_>>(),
            ["Anna Virtanen", "Lunch", "Milk"]
        );
        let twice = kept(&[all.clone(), all.clone()].concat());
        assert_eq!(twice.contacts.iter().map(|c| c.location).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(
            twice.calendar.todos.iter().map(|t| t.location).collect::<Vec<_>>(),
            [1, 2]
        );
        let all = files(&k, 1_798_200_000);
        let names: Vec<_> = all.iter().map(|(n, t, _)| (n.as_str(), *t)).collect();
        assert_eq!(
            names,
            [("contacts.vcf", "text/vcard"), ("calendar.ics", "text/calendar")]
        );
        assert!(all[1].2.contains("DTSTAMP:20261225T120000Z\r\n"), "{}", all[1].2);
        assert_eq!(files(&Kept::default(), 0), []);
        let why = entries(&[(String::from("Sky.jpg"), vec![0xFF, 0xD8])], true).unwrap_err();
        assert!(why.starts_with("Sky.jpg holds no contacts"), "{why}");
    }

    #[test]
    fn notes_come_as_text_and_go_as_files() {
        let two = [
            (String::from("a.txt"), b"Milk, bread".to_vec()),
            (String::from("b.TXT"), b"Milk, bread\nand tea".to_vec()),
        ];
        assert!(entries(&two, false).unwrap_err().starts_with("a.txt holds no contacts"));
        let all = entries(&two, true).unwrap();
        assert!(all.iter().all(|e| e.content_type == NOTE));
        assert_eq!(all.iter().map(name).collect::<Vec<_>>(), ["Milk, bread", "Milk, bread"]);
        let number = SyncEntry {
            content_type: String::from("text/x-vcard"),
            data: b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:\r\nTEL:+358401\r\nEND:VCARD\r\n".to_vec(),
        };
        assert_eq!(name(&number), "+358401");
        let k = kept(&all);
        let notes: Vec<_> = k.calendar.notes.iter().map(|n| (n.location, n.text.as_str())).collect();
        assert_eq!(notes, [(1, "Milk, bread"), (2, "Milk, bread\nand tea")]);
        assert_eq!(
            files(&k, 0),
            [
                (String::from("Milk, bread.txt"), NOTE, String::from("Milk, bread")),
                (
                    String::from("Milk, bread (2).txt"),
                    NOTE,
                    String::from("Milk, bread\r\nand tea")
                ),
            ]
        );
        assert_eq!(
            sync_in(true, false, &all).1.text,
            "2 notes added. The phone gets them when it next synchronises."
        );
    }

    #[test]
    fn the_answers_say_what_is_true() {
        let (send, n) = sync_in(false, false, &both());
        assert!(!send && n.error && n.text == NO_SERVICE);
        let (send, n) = sync_in(true, true, &both());
        assert_eq!((send, n.text.as_str(), n.error), (false, AT_IT, true));
        let (send, n) = sync_in(true, false, &both());
        assert!(send && !n.error);
        assert_eq!(
            n.text,
            "1 contact, 1 calendar entry and 1 to-do added. The phone gets them when it next synchronises."
        );
        assert_eq!(
            sync_in(true, false, &both()[..1]).1.text,
            "1 contact added. The phone gets it when it next synchronises."
        );
        assert_eq!(
            sync_in(true, false, &[]).1.text,
            "They go to the phone when it next synchronises."
        );
    }
}
