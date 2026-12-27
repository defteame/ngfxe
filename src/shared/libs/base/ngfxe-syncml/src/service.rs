// SPDX-License-Identifier: MPL-2.0

//! The service: its stores, and a session with one phone (Sync Protocol 1.1).
//!
//! A session is three packages from the phone: which stores to synchronise and how (`Alert`), what changed on it
//! (`Sync`), and what became of the service's changes (`Status`, `Map`); each is answered by one of the service's. The
//! service takes any user name and password. An entry's content is the phone's own: a vCard 2.1, a vCalendar 1.0 or a
//! note's plain text, kept as it came.

use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;

use crate::message::{self, Command, Header, Item, Message};
use crate::store::{Gives, Store};
use crate::tag::{self, Tag, devinf};
use crate::wbxml::Writer;

/// The media type of a message in WBXML.
pub const TYPE_WBXML: &str = "application/vnd.syncml+wbxml";
/// The media type of a device's description in it.
const TYPE_DEVINF: &str = "application/vnd.syncml-devinf+wbxml";
/// Where a device's description is asked for and given.
const DEVINF: &str = "./devinf11";

/// What the phones call their contacts that say in each session how many more they have room for (`Mem`'s `FreeID`), and
/// what there is room for: 500 contacts, on the 6230 1,000, one less for each it has \[C:run: the 6220, 6610i, 7250i,
/// 5140, 3220, 6020 and 6230\].
const IRMC: &str = "/telecom/";
const BOOK: usize = 500;

/// The entries a store holds, at most \[S\].
pub const ITEMS_MAX: usize = 2_000;
/// The octets of the entries all stores hold, at most \[S\].
pub const OCTETS_MAX: usize = 4 * 1024 * 1024;
/// The longest message sent to a phone that names no bound, octets \[S\].
const LARGEST: usize = 8_000;
/// Room kept in a message for its end and the next command's frame, octets \[S\].
const ROOM: usize = 256;

/// The entries sent again by which a phone is known to send them without end \[S\]: more than two messages carry.
const AGAIN_MAX: u32 = 60;

/// How many stores there are.
pub const STORES: usize = 3;
/// The store of notes, which not every phone has.
pub(crate) const NOTES: usize = 2;

/// The stores: contacts, the calendar with its tasks, and notes.
const KINDS: [StoreKind; STORES] = [
    StoreKind {
        uri: "contacts",
        title: "Contacts",
        types: &[("text/x-vcard", "2.1")],
        words: &["contact", "card", "address", "phoneb"],
    },
    StoreKind {
        uri: "calendar",
        title: "Calendar",
        types: &[("text/x-vcalendar", "1.0")],
        words: &["calen", "agenda", "event", "task", "todo", "to-do"],
    },
    StoreKind {
        uri: "notes",
        title: "Notes",
        types: &[("text/plain", "1.0")],
        words: &["note", "memo"],
    },
];

/// What the service calls itself and its stores where it speaks first ([`Service::notify_as`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Names {
    /// Itself.
    pub service: &'static str,
    /// Its stores: contacts, the calendar and notes.
    pub stores: [&'static str; STORES],
}

impl Default for Names {
    /// Its own name, and its stores' addresses.
    fn default() -> Names {
        Names {
            service: "ngfxe",
            stores: KINDS.each_ref().map(|k| k.uri),
        }
    }
}

/// What a store is.
struct StoreKind {
    uri: &'static str,
    title: &'static str,
    /// The media types it takes and gives, each with its version.
    types: &'static [(&'static str, &'static str)],
    /// What a person may call it in the phone's own form.
    words: &'static [&'static str],
}

/// How many contacts a phone has that says so ([`IRMC`]), with room for `free` more: `there` at least, as many are known
/// to be there. One that doesn't say may have any number. A 6230 with 500 more than `there` counts as one with `there`:
/// its room is no part of what it says \[D\].
fn has(free: Option<u32>, there: usize) -> usize {
    let free = free.and_then(|n| usize::try_from(n).ok());
    // no room at all: it is full
    let Some(taken) = free.and_then(|n| n.max(1).checked_next_multiple_of(BOOK)?.checked_sub(n)) else {
        return usize::MAX;
    };
    let more = there.saturating_sub(taken).div_ceil(BOOK);
    taken.saturating_add(more.saturating_mul(BOOK))
}

/// The store an address names, at the service or else at the phone.
fn store_of(target: &str, source: &str) -> Option<usize> {
    [target, source].iter().find_map(|a| {
        let a = a.to_ascii_lowercase();
        KINDS.iter().position(|k| k.words.iter().any(|w| a.contains(w)))
    })
}

/// One store's part in a session.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Syncing {
    /// The store's number.
    pub store: u32,
    /// How: the alert's code, 200 to 205.
    pub how: u32,
    /// The phone's name for its own store.
    pub theirs: String,
    /// The phone's anchor of this synchronisation.
    pub next: String,
    /// Both sides remember the same last one.
    pub met: bool,
    /// How many entries the phone sent by the ids it had for them.
    pub known: u32,
    /// How many more entries the phone says it has room for.
    pub free: Option<u32>,
    /// How many times the phone sent an entry it had sent before.
    pub again: u32,
    /// The entries the phone sent or that match its own.
    pub had: Vec<u32>,
    /// The entries still to send.
    pub left: Vec<u32>,
    /// The entries the phone refused; once the session is over, all whose change isn't at the phone.
    pub refused: Vec<u32>,
    /// Entries added, changed and deleted by the phone, sent to it, and refused by it.
    pub counts: [u32; 5],
}

/// Where a session stands: which package of the phone's comes next.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Stage {
    /// Its alerts.
    #[default]
    Alerts,
    /// Its changes.
    Changes,
    /// What became of the service's.
    Results,
    /// None: the session is over.
    Over,
    /// None: the phone ended the session before that.
    Ended,
}

impl Stage {
    /// The stage of number `n`, as a saved session has it.
    #[must_use]
    pub const fn from_u8(n: u8) -> Option<Stage> {
        Some(match n {
            0 => Stage::Alerts,
            1 => Stage::Changes,
            2 => Stage::Results,
            3 => Stage::Over,
            4 => Stage::Ended,
            _ => return None,
        })
    }
}

/// A command sent whose status is waited for.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Waited {
    /// The message it went in.
    pub message: u32,
    /// Its number there.
    pub command: u32,
    /// The store.
    pub store: u32,
    /// The entry.
    pub entry: u32,
    /// The phone's id of it; empty for one it is to add.
    pub phone: String,
}

/// A session with a phone.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Session {
    /// The id the phone gave it.
    pub id: String,
    /// The phone's id.
    pub phone: String,
    /// The service's messages so far.
    pub messages: u32,
    /// Where it stands.
    pub stage: Stage,
    /// The longest message the phone takes, octets.
    pub largest: u32,
    /// The stores it synchronises; once it is over, what was done.
    pub stores: Vec<Syncing>,
    /// The commands whose status is waited for.
    pub waited: Vec<Waited>,
    /// An entry whose content comes in several messages: the store, the phone's id, what came so far.
    pub part: Option<(u32, String, Vec<u8>)>,
}

impl Session {
    /// Whether the phone is in the middle of it.
    #[must_use]
    pub fn running(&self) -> bool {
        self.messages > 0 && !matches!(self.stage, Stage::Over | Stage::Ended)
    }
}

/// What a store's synchronisation did, once the phone has said it is over.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Told {
    /// The store, in words.
    pub store: &'static str,
    /// Entries the phone added.
    pub added: u32,
    /// Entries it changed.
    pub changed: u32,
    /// Entries it deleted.
    pub deleted: u32,
    /// Entries sent to it.
    pub sent: u32,
    /// Entries of the service's it refused.
    pub refused: u32,
}

/// Why entries are not put into a store.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unput {
    /// No store takes the media type of one of them.
    Kind,
    /// They are more than the store has room for.
    Full,
}

/// Why a request has no answer in SyncML.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refused {
    /// It is no SyncML 1.1 message in WBXML.
    NotSyncml,
    /// The phone sends one entry again and again, and would never come to an end: a 6220 of software 4.08 that went off
    /// in the middle of a session calls every contact 0 and sends the first \[C:run\].
    Endless,
}

/// The service.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Service {
    /// Contacts, the calendar with its tasks, and notes.
    pub stores: [Store; STORES],
    /// The session with the phone.
    pub session: Session,
    /// What the finished sessions did.
    pub told: Vec<Told>,
}

/// The service's message being written.
struct Answer {
    w: Writer,
    /// Its number.
    message: u32,
    commands: u32,
}

impl Answer {
    /// The message's start and its header, from `source` to `target`.
    fn header(&mut self, session: &str, target: &str, source: &str) {
        self.w.open(tag::SYNC_ML);
        self.w.open(tag::SYNC_HDR);
        self.w.text(tag::VER_DTD, "1.1");
        self.w.text(tag::VER_PROTO, "SyncML/1.1");
        self.w.text(tag::SESSION_ID, session);
        let n = self.message;
        self.w.text(tag::MSG_ID, &n.to_string());
        self.place(tag::TARGET, target);
        self.place(tag::SOURCE, source);
        self.w.close();
    }

    fn number(&mut self) -> u32 {
        self.commands = self.commands.saturating_add(1);
        let n = self.commands;
        self.w.text(tag::CMD_ID, &n.to_string());
        n
    }

    fn place(&mut self, tag: Tag, uri: &str) {
        self.w.open(tag);
        self.w.text(tag::LOC_URI, uri);
        self.w.close();
    }

    /// A status for the command `about` of the message `message`; `next`: the anchor an alert's status gives back.
    fn status(&mut self, message: &str, about: &str, tag: Tag, refs: (&str, &str), code: u16, next: Option<&str>) {
        self.w.open(tag::STATUS);
        self.number();
        self.w.text(tag::MSG_REF, message);
        self.w.text(tag::CMD_REF, about);
        self.w.text(tag::CMD, name(tag));
        if !refs.0.is_empty() {
            self.w.text(tag::TARGET_REF, refs.0);
        }
        if !refs.1.is_empty() {
            self.w.text(tag::SOURCE_REF, refs.1);
        }
        self.w.text(tag::DATA, &code.to_string());
        if let Some(next) = next {
            self.w.open(tag::ITEM);
            self.w.open(tag::DATA);
            self.w.open(tag::ANCHOR);
            self.w.text(tag::NEXT, next);
            self.w.close();
            self.w.close();
            self.w.close();
        }
        self.w.close();
    }
}

/// A command's name, as a status writes it.
fn name(tag: Tag) -> &'static str {
    match tag {
        tag::ADD => "Add",
        tag::ALERT => "Alert",
        tag::ATOMIC => "Atomic",
        tag::COPY => "Copy",
        tag::DELETE => "Delete",
        tag::GET => "Get",
        tag::MAP => "Map",
        tag::PUT => "Put",
        tag::REPLACE => "Replace",
        tag::RESULTS => "Results",
        tag::SEQUENCE => "Sequence",
        tag::SYNC => "Sync",
        tag::SYNC_HDR => "SyncHdr",
        _ => "Exec",
    }
}

impl Service {
    /// Puts entries, each with its media type, into the stores that take them, for the phone's next synchronisation:
    /// all of them or none. An entry a store has already, octet for octet, isn't put twice; returns how many were put.
    ///
    /// # Errors
    ///
    /// A type no store takes, or no room for all of them.
    pub fn put(&mut self, entries: &[(&str, &[u8])]) -> Result<u32, Unput> {
        let mut new: Vec<(usize, &str, &[u8])> = Vec::new();
        for &(kind, data) in entries {
            let media = kind.split(';').next().unwrap_or("").trim();
            let i = KINDS
                .iter()
                .position(|k| k.types.iter().any(|t| t.0.eq_ignore_ascii_case(media)))
                .ok_or(Unput::Kind)?;
            let there = |s: &Store| s.entries.iter().any(|e| !e.gone && e.data == data);
            if !self.stores.get(i).is_some_and(there) && !new.iter().any(|n| (n.0, n.2) == (i, data)) {
                new.push((i, media, data));
            }
        }
        let octets = new.iter().fold(0usize, |n, e| n.saturating_add(e.2.len()));
        for i in 0..STORES {
            let n = new.iter().filter(|e| e.0 == i).count();
            if n > 0 && !self.room(i, n, octets) {
                return Err(Unput::Full);
            }
        }
        for (i, media, data) in &new {
            if let Some(s) = self.stores.get_mut(*i) {
                s.put(media, data);
            }
        }
        Ok(u32::try_from(new.len()).unwrap_or(u32::MAX))
    }

    /// Whether the store `i` takes `n` more entries of `more` octets together.
    fn room(&self, i: usize, n: usize, more: usize) -> bool {
        let held = self
            .stores
            .iter()
            .flat_map(|s| &s.entries)
            .fold(more, |n, e| n.saturating_add(e.data.len()));
        let fits = |s: &Store| s.entries.len().saturating_add(n) <= ITEMS_MAX;
        held <= OCTETS_MAX && self.stores.get(i).is_some_and(fits)
    }

    /// The message that asks a phone to synchronise, for a connection the service starts (a cable, infrared,
    /// Bluetooth): for each store of `stores`, by its address (`contacts`, `calendar`), an alert for a two-way
    /// synchronisation the service asks for (206). The phone answers it with a session's first message, as the client
    /// [`Self::answer`] serves, under `session` or a number of its own; what an earlier session left open is forgotten.
    ///
    /// None, and nothing changed, where the service has none of the stores.
    #[must_use]
    pub fn notify(&mut self, session: &str, stores: &[&str]) -> Option<Vec<u8>> {
        self.notify_as(&Names::default(), session, stores)
    }

    /// [`Self::notify`] under `names`, for a phone that takes the message from the service it has a profile of alone, and
    /// compares the names in it with the profile's. `stores` are the stores' addresses all the same, and only this
    /// message has the other names.
    #[must_use]
    pub fn notify_as(&mut self, names: &Names, session: &str, stores: &[&str]) -> Option<Vec<u8>> {
        let all = KINDS.iter().zip(names.stores);
        let asked: Vec<_> = all.filter(|(k, _)| stores.contains(&k.uri)).collect();
        if asked.is_empty() {
            return None;
        }
        self.session = Session {
            id: String::from(session),
            messages: 1,
            ..Session::default()
        };
        let mut a = Answer {
            // by its number, the form a 6230 takes and answers in \[C:run\]
            w: Writer::new(tag::SYNCML_11, ""),
            message: 1,
            commands: 0,
        };
        // the phone's own id is not known yet: `/` is whoever reads it
        a.header(session, "/", names.service);
        a.w.open(tag::SYNC_BODY);
        for (k, name) in asked {
            a.w.open(tag::ALERT);
            a.number();
            a.w.text(tag::DATA, "206");
            a.w.open(tag::ITEM);
            a.place(tag::SOURCE, name);
            if let Some((kind, _)) = k.types.first() {
                a.w.open(tag::META);
                a.w.text(tag::TYPE, kind);
                a.w.close();
            }
            a.w.close();
            a.w.close();
        }
        a.w.empty(tag::FINAL);
        a.w.close();
        a.w.close();
        Some(a.w.finish())
    }

    /// The phone has left the session before its end.
    pub fn left(&mut self) {
        if self.session.running() {
            self.session.stage = Stage::Ended;
        }
    }

    /// The entries that may be at the phone though it hasn't said so ([`Entry::sent`](crate::Entry::sent)) go to it
    /// with the next synchronisation all the same: a phone that has one then has it twice.
    pub fn send_unsure(&mut self) {
        self.stores.iter_mut().for_each(Store::again);
    }

    /// The answer to a phone's message.
    ///
    /// # Errors
    ///
    /// The octets are no SyncML 1.1 message, or the phone sends the same without end: the session is over then.
    pub fn answer(&mut self, raw: &[u8]) -> Result<Vec<u8>, Refused> {
        let m = message::read(raw).ok_or(Refused::NotSyncml)?;
        let h = &m.header;
        // the session the service asked for goes on with the phone's first message, by the phone's own count of its
        // sessions: a 6230 asked for session 1 answers with its next number \[C:run\]
        let asked = self.session.messages == 1 && self.session.phone.is_empty();
        if asked {
            self.session.phone.clone_from(&h.source);
            self.session.id.clone_from(&h.session);
        }
        // a session of its own number, or the same number begun anew
        else if h.session != self.session.id || h.source != self.session.phone || h.id == "1" {
            self.session = Session {
                id: h.session.clone(),
                phone: h.source.clone(),
                ..Session::default()
            };
        }
        if let Some(n) = h.largest {
            self.session.largest = u32::try_from(n).unwrap_or(u32::MAX);
        }
        self.session.messages = self.session.messages.saturating_add(1);
        let mut a = self.begin(&m);
        let mut next_wanted = false;
        let notes = m.commands.iter().any(asks_for_notes);
        for c in &m.commands {
            next_wanted |= self.command(&mut a, h, c, notes);
        }
        if self.session.stores.iter().any(|s| s.again > AGAIN_MAX) {
            self.left();
            return Err(Refused::Endless);
        }
        let done = self.advance(&m, next_wanted);
        self.send(&mut a);
        let pending = self.session.stage == Stage::Results && self.session.stores.iter().any(|s| !s.left.is_empty());
        if !m.last && !done {
            // the rest of the phone's package
            a.w.open(tag::ALERT);
            a.number();
            a.w.text(tag::DATA, "222");
            a.w.open(tag::ITEM);
            a.place(tag::TARGET, &h.source);
            a.place(tag::SOURCE, &h.target);
            a.w.close();
            a.w.close();
        } else if !pending {
            a.w.empty(tag::FINAL);
        }
        a.w.close();
        a.w.close();
        Ok(a.w.finish())
    }

    /// The message's head: the header, and the status of the phone's.
    fn begin(&self, m: &Message) -> Answer {
        let h: &Header = &m.header;
        let mut a = Answer {
            w: Writer::new(tag::SYNCML_11, &m.words),
            message: self.session.messages,
            commands: 0,
        };
        a.header(&h.session, &h.source, &h.target);
        a.w.open(tag::SYNC_BODY);
        // 212: the phone's user is known for the whole session
        let code = if h.credentials { 212 } else { 200 };
        a.status(&h.id, "0", tag::SYNC_HDR, (&h.target, &h.source), code, None);
        a
    }

    /// Takes one command; whether it asks for the service's next message. `notes`: its message asks for the notes.
    fn command(&mut self, a: &mut Answer, h: &Header, c: &Command, notes: bool) -> bool {
        match c.tag {
            tag::ALERT => return self.alert(a, h, c),
            tag::STATUS => {
                self.heard(c);
                return false;
            }
            tag::PUT | tag::RESULTS => a.status(&h.id, &c.id, c.tag, refs(c), 200, None),
            tag::GET => describe(a, h, c, notes),
            tag::SYNC => {
                // a session that is over keeps its stores for their counts alone
                let i = self.session.stores.iter().position(|s| {
                    self.session.stage != Stage::Over
                        && (s.theirs == c.source
                            || Some(s.store) == store_of(&c.target, &c.source).and_then(|n| u32::try_from(n).ok()))
                });
                let code = if i.is_some() { 200 } else { 404 };
                a.status(&h.id, &c.id, tag::SYNC, (&c.target, &c.source), code, None);
                if let Some(s) = i.and_then(|i| self.session.stores.get_mut(i)) {
                    s.free = c.meta.free.or(s.free);
                }
                for e in &c.commands {
                    self.change(a, h, i, e, 0);
                }
            }
            tag::MAP => {
                if let Some(s) = store_of(&c.target, &c.source).and_then(|i| self.stores.get_mut(i)) {
                    for m in &c.items {
                        // an entry the service has: the ids are as many as the entries
                        if let Some(id) = m.target.parse().ok().filter(|id| s.entries.iter().any(|e| e.id == *id)) {
                            s.tie(&m.source, id);
                        }
                    }
                }
                a.status(&h.id, &c.id, tag::MAP, (&c.target, &c.source), 200, None);
            }
            // a command outside a synchronisation, or one no phone's Sync program sends
            _ => a.status(&h.id, &c.id, c.tag, refs(c), 406, None),
        }
        false
    }

    fn alert(&mut self, a: &mut Answer, h: &Header, c: &Command) -> bool {
        // a phone that was asked for a synchronisation may name it as the service did: 206 asks for a 200, 207 to 210
        // for 202 to 205 (a 6230's sessions after the first \[C:run\])
        let code = match c.data.parse::<u32>().unwrap_or(0) {
            206 => 200,
            n @ 207..=210 => n.saturating_sub(5),
            n => n,
        };
        let item = c.items.first().cloned().unwrap_or_default();
        if !(200..=205).contains(&code) {
            // 223: the phone ends the session here
            if code == 223 && self.session.running() {
                self.session.stage = Stage::Ended;
            }
            a.status(&h.id, &c.id, tag::ALERT, (&item.target, &item.source), 200, None);
            return code == 222;
        }
        let found = store_of(&item.target, &item.source);
        let Some((i, store)) = found.and_then(|i| Some((i, self.stores.get_mut(i)?))) else {
            a.status(&h.id, &c.id, tag::ALERT, (&item.target, &item.source), 404, None);
            return false;
        };
        // the phone and the service remember the same last time, or everything is compared. A phone's anchor is its
        // count of changes. One that has lost its record counts from 0 again, and asks for the comparison itself, as it
        // doesn't the first time \[C:run\]: it still says what changes from then on, but not all it has
        let last = item.meta.last.as_str();
        if code == 201 && last == "0" {
            store.forget();
        }
        let met = store.met(last);
        // what may be at the phone shows in a list of everything, if that is one
        let ask = store.unsure() && !store.short && last != "0";
        let how = if (!met || ask) && matches!(code, 200 | 202 | 204) {
            201
        } else {
            code
        };
        let status = if how == code { 200 } else { 508 };
        a.status(
            &h.id,
            &c.id,
            tag::ALERT,
            (&item.target, &item.source),
            status,
            Some(&item.meta.next),
        );
        let last = if met { last } else { store.anchor.as_str() };
        a.w.open(tag::ALERT);
        a.number();
        a.w.text(tag::DATA, &how.to_string());
        a.w.open(tag::ITEM);
        a.place(tag::TARGET, &item.source);
        a.place(tag::SOURCE, &item.target);
        a.w.open(tag::META);
        a.w.open(tag::ANCHOR);
        if !last.is_empty() {
            a.w.text(tag::LAST, last);
        }
        a.w.text(tag::NEXT, &item.meta.next);
        a.w.close();
        a.w.close();
        a.w.close();
        a.w.close();
        let store = u32::try_from(i).unwrap_or(0);
        self.session.stores.retain(|s| s.store != store);
        self.session.stores.push(Syncing {
            store,
            how,
            theirs: item.source,
            next: item.meta.next,
            met,
            ..Syncing::default()
        });
        false
    }

    /// Takes a change the phone sent for the session's store `i`, or the changes in a sequence.
    fn change(&mut self, a: &mut Answer, h: &Header, i: Option<usize>, c: &Command, depth: usize) {
        if matches!(c.tag, tag::ATOMIC | tag::SEQUENCE) && depth == 0 {
            a.status(&h.id, &c.id, c.tag, ("", ""), 200, None);
            for e in &c.commands {
                self.change(a, h, i, e, 1);
            }
            return;
        }
        for item in &c.items {
            let code = match i {
                Some(i) => self.entry(i, c, item),
                None => 404,
            };
            if !c.quiet {
                a.status(&h.id, &c.id, c.tag, (&item.target, &item.source), code, None);
            }
        }
    }

    /// Takes one entry's change; its status.
    fn entry(&mut self, i: usize, c: &Command, item: &Item) -> u16 {
        let Some(sync) = self.session.stores.get(i) else {
            return 404;
        };
        let store = usize::try_from(sync.store).unwrap_or(usize::MAX);
        let gives = match sync.how {
            201 => Gives::All { same: sync.met },
            // its ids are nobody's here
            203 if !sync.met => Gives::All { same: false },
            _ => Gives::Changes,
        };
        let id = if item.source.is_empty() {
            &item.target
        } else {
            &item.source
        };
        // content in pieces, the last without `MoreData`
        let mut data = match self.session.part.take() {
            Some((s, phone, begun)) if usize::try_from(s) == Ok(store) && phone == *id => begun,
            _ => Vec::new(),
        };
        data.extend_from_slice(&item.data);
        if !self.room(store, 1, data.len()) {
            return 420;
        }
        if item.more {
            self.session.part = Some((u32::try_from(store).unwrap_or(0), id.clone(), data));
            return 213;
        }
        let kind = if item.meta.kind.is_empty() {
            &c.meta.kind
        } else {
            &item.meta.kind
        };
        let Some(s) = self.stores.get_mut(store) else {
            return 404;
        };
        let known = s.known(id);
        let (n, code, entry) = match c.tag {
            tag::DELETE => (
                s.dropped(id).then_some(2),
                if known.is_some() { 200 } else { 211 },
                None,
            ),
            tag::ADD | tag::REPLACE => {
                let (e, n) = s.take(store, id, kind, data, gives);
                (n, if known.is_some() { 200 } else { 201 }, Some(e))
            }
            _ => (None, 406, None),
        };
        if let Some(sync) = self.session.stores.get_mut(i) {
            sync.again = sync
                .again
                .saturating_add(u32::from(entry.is_some_and(|e| sync.had.contains(&e))));
            if let Some(e) = entry.filter(|e| !sync.had.contains(e)) {
                sync.had.push(e);
                sync.known = sync.known.saturating_add(u32::from(known == entry));
            }
            if let Some(c) = n.and_then(|n| sync.counts.get_mut(n)) {
                *c = c.saturating_add(1);
            }
        }
        code
    }

    /// Takes a status: what became of an entry sent.
    fn heard(&mut self, c: &Command) {
        let (message, command) = (c.message.parse::<u32>(), c.about.parse::<u32>());
        let Some(at) = self
            .session
            .waited
            .iter()
            .position(|w| Ok(w.message) == message && Ok(w.command) == command)
        else {
            return;
        };
        let w = self.session.waited.swap_remove(at);
        let more = self
            .session
            .waited
            .iter()
            .any(|x| (x.store, x.entry) == (w.store, w.entry));
        let i = usize::try_from(w.store).unwrap_or(usize::MAX);
        let (Some(s), Some(store)) = (
            self.session.stores.iter_mut().find(|s| s.store == w.store),
            self.stores.get_mut(i),
        ) else {
            return;
        };
        let gone = store.entry(w.entry).is_some_and(|e| e.gone);
        let taken = match c.data.parse::<u32>() {
            // taken, there already, or gone already
            Ok(200..=299 | 418) => true,
            Ok(404 | 410) if gone => true,
            // the phone has deleted what was changed here
            Ok(404 | 410) => {
                store.nameless(&w.phone);
                false
            }
            // a change the phone can't make, as a 5140 with a contact that lost its e-mail address \[C:run\]
            Ok(500) => {
                store.renew(w.entry);
                false
            }
            _ => false,
        };
        let refused = s.refused.contains(&w.entry);
        if taken && !more && !refused {
            store.confirmed(w.entry);
        }
        if let Some(e) = store.entry(w.entry) {
            // whatever it said, it isn't there unasked
            e.sent = false;
        }
        if !taken && !refused {
            s.refused.push(w.entry);
        }
        if !more || (!taken && !refused) {
            // the entry counts once: with its last status, or with the first that says no
            let n = if taken && !refused { 3 } else { 4 };
            if let Some(n) = s.counts.get_mut(n).filter(|_| !refused) {
                *n = n.saturating_add(1);
            }
        }
    }

    /// Moves the session on after the phone's message; whether the service has more to say though the phone's package
    /// has not ended (`next`: the phone asked for it).
    fn advance(&mut self, m: &Message, next: bool) -> bool {
        match self.session.stage {
            Stage::Alerts if m.last => {
                // a phone may send its changes with its alerts
                let changes = m.commands.iter().any(|c| c.tag == tag::SYNC);
                self.session.stage = Stage::Changes;
                if changes {
                    self.gather();
                }
                false
            }
            Stage::Changes if m.last => {
                self.gather();
                false
            }
            Stage::Results => {
                let left = self.session.stores.iter().any(|s| !s.left.is_empty());
                if m.last && !left && !next {
                    self.over();
                }
                next || left
            }
            _ => false,
        }
    }

    /// The phone's changes are in: which entries go to it.
    fn gather(&mut self) {
        self.session.stage = Stage::Results;
        for s in &mut self.session.stores {
            let i = usize::try_from(s.store).unwrap_or(usize::MAX);
            let Some(store) = self.stores.get_mut(i) else {
                continue;
            };
            // what the phone has named, and whether that is all it has
            let named = store.named((s.how == 201).then_some(s.had.as_slice()));
            let all = (s.store == 0 && s.theirs.starts_with(IRMC)).then(|| has(s.free, named) == named);
            match s.how {
                201 => store.compared(&s.had, usize::try_from(s.known).unwrap_or(usize::MAX), s.met, all),
                205 => store.afresh(),
                _ => {}
            }
            // the phone alone sends with 202 and 203. With 203 it means to replace what is here, but its list may be
            // short: what isn't in it stays
            if !matches!(s.how, 202 | 203) {
                store.strangers(all == Some(false));
                s.left = store.entries.iter().filter(|e| store.owed(e)).map(|e| e.id).collect();
                let stuck = store.entries.iter().filter(|e| store.stuck(i, e)).count();
                let [.., refused] = &mut s.counts;
                *refused = refused.saturating_add(u32::try_from(stuck).unwrap_or(u32::MAX));
            }
        }
        // a store the phone alone sends (202, 203) has nothing to hear; the others hear at least that nothing changed
        self.session.stores.iter_mut().for_each(|s| s.left.reverse());
    }

    /// Sends the service's changes, as many as the message takes.
    fn send(&mut self, a: &mut Answer) {
        if self.session.stage != Stage::Results {
            return;
        }
        let most = match usize::try_from(self.session.largest) {
            Ok(n) if n > 0 => n.min(64 * 1024),
            _ => LARGEST,
        };
        let first = self.session.waited.is_empty();
        for s in &mut self.session.stores {
            let i = usize::try_from(s.store).unwrap_or(usize::MAX);
            let Some(store) = self.stores.get_mut(i) else {
                continue;
            };
            let uri = KINDS.get(i).map_or("", |k| k.uri);
            // one `Sync` even with nothing in it, so the phone knows the store's turn is over
            let none_yet = first && s.counts.get(3) == Some(&0) && s.refused.is_empty();
            if s.left.is_empty() && !(none_yet && matches!(s.how, 200 | 201 | 204 | 205)) {
                continue;
            }
            a.w.open(tag::SYNC);
            a.number();
            a.place(tag::TARGET, &s.theirs);
            a.place(tag::SOURCE, uri);
            let mut sent = false;
            while let Some(id) = s.left.last().copied() {
                // an entry the phone has twice is changed or deleted twice
                let mut names: Vec<String> = store.names(id).map(String::from).collect();
                let new = names.is_empty();
                names.resize(names.len().max(1), String::new());
                // the one in whose place it is goes first: once the phone says that it has, or never
                if let Some(old) = new.then(|| store.before(i, id)).flatten() {
                    if self
                        .session
                        .waited
                        .iter()
                        .any(|w| (w.message, w.store, w.entry) == (a.message, s.store, old))
                    {
                        break;
                    }
                    if !s.refused.contains(&old) {
                        let [.., refused] = &mut s.counts;
                        *refused = refused.saturating_add(1);
                        s.refused.push(id);
                    }
                    s.left.pop();
                    continue;
                }
                let Some(e) = store.entry(id) else {
                    s.left.pop();
                    continue;
                };
                let each = e.data.len().saturating_add(ROOM);
                let long = a.w.len().saturating_add(each.saturating_mul(names.len()));
                // an entry longer than a message goes in one of its own
                if long > most && (sent || a.commands > 8) {
                    break;
                }
                let tag = match (e.gone, new) {
                    (true, _) => tag::DELETE,
                    (false, false) => tag::REPLACE,
                    (false, true) => tag::ADD,
                };
                for phone in names {
                    a.w.open(tag);
                    let command = a.number();
                    if !e.gone {
                        a.w.open(tag::META);
                        a.w.text(tag::TYPE, &e.kind);
                        a.w.close();
                    }
                    a.w.open(tag::ITEM);
                    if new {
                        a.place(tag::SOURCE, &id.to_string());
                    } else {
                        a.place(tag::TARGET, &phone);
                    }
                    if !e.gone {
                        a.w.opaque(tag::DATA, &e.data);
                    }
                    a.w.close();
                    a.w.close();
                    self.session.waited.push(Waited {
                        message: a.message,
                        command,
                        store: s.store,
                        entry: id,
                        phone,
                    });
                }
                e.sent = new;
                s.left.pop();
                sent = true;
            }
            a.w.close();
            if !s.left.is_empty() {
                break;
            }
        }
    }

    /// The session is over: what both sides now remember of it.
    fn over(&mut self) {
        self.session.stage = Stage::Over;
        for s in &mut self.session.stores {
            let i = usize::try_from(s.store).unwrap_or(usize::MAX);
            let (Some(store), Some(k)) = (self.stores.get_mut(i), KINDS.get(i)) else {
                continue;
            };
            if !matches!(s.how, 202 | 203) {
                let stuck = store.entries.iter().filter(|e| store.stuck(i, e));
                s.refused.extend(stuck.map(|e| e.id));
            }
            store.over(&s.next);
            let [added, changed, deleted, sent, refused] = s.counts;
            self.told.push(Told {
                store: k.title,
                added,
                changed,
                deleted,
                sent,
                refused,
            });
            (s.had, s.left) = (Vec::new(), Vec::new());
        }
        self.session.waited.clear();
        self.session.part = None;
    }

    /// The finished synchronisations not yet told.
    pub fn take_told(&mut self) -> Vec<Told> {
        core::mem::take(&mut self.told)
    }
}

/// A command's first item's places, for its status.
fn refs(c: &Command) -> (&str, &str) {
    c.items
        .first()
        .map_or(("", ""), |i| (i.target.as_str(), i.source.as_str()))
}

/// Whether the command asks to synchronise the notes.
fn asks_for_notes(c: &Command) -> bool {
    let notes = |i: &Item| store_of(&i.target, &i.source) == Some(NOTES);
    c.tag == tag::ALERT && c.items.iter().any(notes)
}

/// Answers a `Get`: the service's description, where that is what the phone asks for.
fn describe(a: &mut Answer, h: &Header, c: &Command, notes: bool) {
    let asked = c.items.iter().any(|i| i.target.contains("devinf"));
    a.status(&h.id, &c.id, tag::GET, refs(c), if asked { 200 } else { 404 }, None);
    if !asked {
        return;
    }
    a.w.open(tag::RESULTS);
    a.number();
    a.w.text(tag::MSG_REF, &h.id);
    a.w.text(tag::CMD_REF, &c.id);
    a.w.open(tag::META);
    a.w.text(tag::TYPE, TYPE_DEVINF);
    a.w.close();
    a.w.open(tag::ITEM);
    a.place(tag::SOURCE, DEVINF);
    a.w.opaque(tag::DATA, &description(&h.target, notes));
    a.w.close();
    a.w.close();
}

/// The service's description (Device Information 1.1): its stores, the types they take, every kind of
/// synchronisation. The notes are in it for a phone that asks for them (`notes`): the others are told of what they
/// know, contacts and a calendar.
fn description(id: &str, notes: bool) -> Vec<u8> {
    let mut w = Writer::new(tag::DEVINF_11, "");
    w.open(devinf::DEV_INF);
    w.text(devinf::VER_DTD, "1.1");
    w.text(devinf::MAN, "ngfxe");
    w.text(devinf::MOD, "ngfxe");
    w.text(devinf::DEV_ID, id);
    w.text(devinf::DEV_TYP, "server");
    w.empty(devinf::SUPPORT_NUMBER_OF_CHANGES);
    for k in KINDS.iter().take(if notes { STORES } else { NOTES }) {
        w.open(devinf::DATA_STORE);
        w.text(devinf::SOURCE_REF, k.uri);
        w.text(devinf::DISPLAY_NAME, k.title);
        for pref in [devinf::RX_PREF, devinf::TX_PREF] {
            for (media, version) in k.types {
                w.open(pref);
                w.text(devinf::CT_TYPE, media);
                w.text(devinf::VER_CT, version);
                w.close();
            }
        }
        w.open(devinf::SYNC_CAP);
        for n in 1..=6u8 {
            w.text(devinf::SYNC_TYPE, &format!("{n}"));
        }
        w.close();
        w.close();
    }
    w.close();
    w.finish()
}
