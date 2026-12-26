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

use crate::alike::{Alike, alike, joined, said};
use crate::message::{self, Command, Header, Item, Message};
use crate::tag::{self, Tag, devinf};
use crate::wbxml::Writer;

/// The media type of a message in WBXML.
pub const TYPE_WBXML: &str = "application/vnd.syncml+wbxml";
/// The media type of a device's description in it.
const TYPE_DEVINF: &str = "application/vnd.syncml-devinf+wbxml";
/// Where a device's description is asked for and given.
const DEVINF: &str = "./devinf11";
/// The service's name for itself where it speaks first.
const SERVICE: &str = "ngfxe";
/// The entries a store holds, at most \[S\].
pub const ITEMS_MAX: usize = 2_000;
/// The octets of the entries all stores hold, at most \[S\].
pub const OCTETS_MAX: usize = 4 * 1024 * 1024;
/// The longest message sent to a phone that names no bound, octets \[S\].
const LARGEST: usize = 8_000;
/// Room kept in a message for its end and the next command's frame, octets \[S\].
const ROOM: usize = 256;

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

/// What a store is.
struct StoreKind {
    uri: &'static str,
    title: &'static str,
    /// The media types it takes and gives, each with its version.
    types: &'static [(&'static str, &'static str)],
    /// What a person may call it in the phone's own form.
    words: &'static [&'static str],
}

/// The store an address names, at the service or else at the phone.
fn store_of(target: &str, source: &str) -> Option<usize> {
    [target, source].iter().find_map(|a| {
        let a = a.to_ascii_lowercase();
        KINDS.iter().position(|k| k.words.iter().any(|w| a.contains(w)))
    })
}

/// An entry of a store.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Entry {
    /// The service's id for it.
    pub id: u32,
    /// The store's count at its last change.
    pub changed: u64,
    /// It was deleted: kept until the phone has heard.
    pub gone: bool,
    /// Its media type.
    pub kind: String,
    /// Its content.
    pub data: Vec<u8>,
}

/// Its content's length alone: somebody's contact has no place in a log.
impl core::fmt::Debug for Entry {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Entry")
            .field("id", &self.id)
            .field("changed", &self.changed)
            .field("gone", &self.gone)
            .field("kind", &self.kind)
            .field("octets", &self.data.len())
            .finish()
    }
}

/// A store: its entries, and what the phone and the service know of each other's.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Store {
    /// The entries.
    pub entries: Vec<Entry>,
    /// The changes so far.
    pub count: u64,
    /// The last id given.
    pub ids: u32,
    /// The count at the last synchronisation.
    pub synced: u64,
    /// The phone's anchor of it; empty: never synchronised.
    pub anchor: String,
    /// The phone's id of each entry it has.
    pub map: Vec<(String, u32)>,
}

impl Store {
    fn change(&mut self) -> u64 {
        self.count = self.count.saturating_add(1);
        self.count
    }

    fn entry(&mut self, id: u32) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    /// The service's id of the entry the phone calls `phone`.
    fn known(&self, phone: &str) -> Option<u32> {
        self.map.iter().find(|m| m.0 == phone).map(|m| m.1)
    }

    /// The phone's id of the entry `id`.
    fn theirs(&self, id: u32) -> Option<&str> {
        self.map.iter().find(|m| m.1 == id).map(|m| m.0.as_str())
    }

    fn tie(&mut self, phone: &str, id: u32) {
        self.map.retain(|m| m.0 != phone && m.1 != id);
        self.map.push((String::from(phone), id));
    }

    fn put(&mut self, kind: &str, data: &[u8]) -> u32 {
        let changed = self.change();
        self.ids = self.ids.saturating_add(1);
        self.entries.push(Entry {
            id: self.ids,
            changed,
            gone: false,
            kind: String::from(kind),
            data: data.to_vec(),
        });
        self.ids
    }

    fn remove(&mut self, id: u32) {
        let changed = self.change();
        if let Some(e) = self.entry(id) {
            (e.gone, e.changed) = (true, changed);
            e.data = Vec::new();
        }
    }

    /// The entry that is the same as `data`, which the phone calls `phone`, or else the one the phone had by that id
    /// and has changed; none of those in `had`. `i`: the store's number.
    fn twin(&self, i: usize, phone: &str, data: &[u8], had: &[u32]) -> Option<(u32, Alike)> {
        let left = |e: &&Entry| !e.gone && !had.contains(&e.id);
        let old = self.known(phone);
        let old = self.entries.iter().filter(left).find(|e| Some(e.id) == old);
        let old = old.map(|e| (e.id, alike(i, &e.data, data)));
        let same = || {
            let e = self.entries.iter().filter(left);
            let mut e = e.map(|e| (e.id, alike(i, &e.data, data)));
            e.find(|e| e.1 == Alike::Same)
        };
        old.filter(|o| o.1 == Alike::Same)
            .or_else(same)
            .or(old.filter(|o| o.1 == Alike::Kin))
    }

    /// The entry that is the same as `data` and that the phone hasn't got yet: new on both sides since they last met.
    /// None of those in `had`. `i`: the store's number.
    fn unmet(&self, i: usize, data: &[u8], had: &[u32]) -> Option<u32> {
        let left = |e: &&Entry| !e.gone && !had.contains(&e.id) && self.theirs(e.id).is_none();
        let mut left = self.entries.iter().filter(left);
        left.find(|e| alike(i, &e.data, data) == Alike::Same).map(|e| e.id)
    }

    /// The entry `id`, which the phone has, becomes a new one, whose id is returned: the phone hears of a deletion and
    /// an addition.
    fn renew(&mut self, id: u32) -> Option<u32> {
        self.theirs(id)?;
        if self.entries.len() >= ITEMS_MAX {
            return None;
        }
        let e = self.entry(id).filter(|e| !e.gone)?;
        let (kind, data) = (e.kind.clone(), e.data.clone());
        self.remove(id);
        Some(self.put(&kind, &data))
    }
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
    /// The entries the phone sent or that match its own.
    pub had: Vec<u32>,
    /// The entries still to send.
    pub left: Vec<u32>,
    /// The entries the phone refused.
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
        let asked: Vec<&StoreKind> = KINDS.iter().filter(|k| stores.contains(&k.uri)).collect();
        if asked.is_empty() {
            return None;
        }
        self.leave();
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
        a.header(session, "/", SERVICE);
        a.w.open(tag::SYNC_BODY);
        for k in asked {
            a.w.open(tag::ALERT);
            a.number();
            a.w.text(tag::DATA, "206");
            a.w.open(tag::ITEM);
            a.place(tag::SOURCE, k.uri);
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

    /// The answer to a phone's message.
    ///
    /// # Errors
    ///
    /// The octets are no SyncML 1.1 message.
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
            self.leave();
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

    /// A new session begins: a store whose last one was broken off after the service's changes had gone out is compared
    /// whole in the next. The phone may have the entries without the service having heard their ids.
    fn leave(&mut self) {
        if !matches!(self.session.stage, Stage::Results | Stage::Ended) {
            return;
        }
        for s in &self.session.stores {
            if let Some(store) = usize::try_from(s.store).ok().and_then(|i| self.stores.get_mut(i)) {
                store.anchor.clear();
            }
        }
    }

    /// Forgets the last time the phone and the service met, so that the next session compares every store whole: for
    /// stores kept from before a session that never came to its end.
    pub fn compare_all(&mut self) {
        for s in &mut self.stores {
            s.anchor.clear();
        }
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
        // the phone and the service remember the same last time, or everything is compared
        let strangers = store.anchor.is_empty() || store.anchor != item.meta.last;
        let how = if strangers && matches!(code, 200 | 202 | 204) {
            201
        } else {
            code
        };
        if how == 203 {
            store.entries.clear();
        }
        let status = if how == code { 200 } else { 508 };
        a.status(
            &h.id,
            &c.id,
            tag::ALERT,
            (&item.target, &item.source),
            status,
            Some(&item.meta.next),
        );
        let last = store.anchor.clone();
        if !matches!(how, 200 | 202 | 204) {
            // cut off before its end, this session is followed by one that compares everything
            store.anchor.clear();
            // the phone's ids from before are the first to compare by
            if how != 201 {
                store.map.clear();
            }
        }
        a.w.open(tag::ALERT);
        a.number();
        a.w.text(tag::DATA, &how.to_string());
        a.w.open(tag::ITEM);
        a.place(tag::TARGET, &item.source);
        a.place(tag::SOURCE, &item.target);
        a.w.open(tag::META);
        a.w.open(tag::ANCHOR);
        if !last.is_empty() {
            a.w.text(tag::LAST, &last);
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
        let (store, how) = (usize::try_from(sync.store).unwrap_or(usize::MAX), sync.how);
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
        let had = sync.had.clone();
        let kind = if item.meta.kind.is_empty() {
            &c.meta.kind
        } else {
            &item.meta.kind
        };
        let Some(s) = self.stores.get_mut(store) else {
            return 404;
        };
        // an entry both have is tied, not doubled: any where everything is compared, else one new on both sides
        let (known, twin) = match s.known(id) {
            known if how == 201 && known.is_none_or(|e| !had.contains(&e)) => match s.twin(store, id, &data, &had) {
                Some((e, Alike::Same)) => (None, Some(e)),
                found => (found.map(|f| f.0), None),
            },
            None => (None, s.unmet(store, &data, &had)),
            known => (known, None),
        };
        let mut owed = false;
        let (n, code, entry) = match (c.tag, known) {
            (tag::DELETE, None) => (None, 211, None),
            (tag::DELETE, Some(e)) => {
                s.remove(e);
                s.map.retain(|m| m.1 != e);
                (Some(2), 200, Some(e))
            }
            (tag::ADD | tag::REPLACE, Some(e)) => {
                let changed = s.change();
                if let Some(x) = s.entry(e) {
                    let data = said(&x.data, &data).unwrap_or(data);
                    (x.data, x.changed, x.gone) = (data, changed, false);
                    x.kind.clone_from(kind);
                }
                (Some(1), 200, Some(e))
            }
            (tag::ADD | tag::REPLACE, None) => {
                let e = match twin {
                    Some(e) => {
                        // tied for the first time: what the phone's lacks isn't lost, but goes to it
                        let first = s.known(id) != Some(e);
                        if let Some(x) = s.entry(e) {
                            let data = said(&x.data, &data).unwrap_or(data);
                            let both = (first && x.kind == *kind).then(|| joined(&x.data, &data)).flatten();
                            owed = both.is_some();
                            x.data = both.unwrap_or(data);
                        }
                        e
                    }
                    None => s.put(kind, &data),
                };
                s.tie(id, e);
                (twin.is_none().then_some(0), 201, Some(e))
            }
            _ => (None, 406, None),
        };
        if let Some(sync) = self.session.stores.get_mut(i) {
            if let Some(e) = entry.filter(|e| !sync.had.contains(e)) {
                sync.had.push(e);
            }
            if let Some(e) = entry.filter(|_| owed) {
                sync.left.push(e);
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
        let code = c.data.parse::<u32>();
        // taken, there already, or gone already
        let taken = matches!(code, Ok(200..=299 | 418));
        if let Some(s) = self.session.stores.iter_mut().find(|s| s.store == w.store) {
            if taken {
                if let Some(n) = s.counts.get_mut(3) {
                    *n = n.saturating_add(1);
                }
            } else {
                // a change the phone can't make, as a 5140 with a contact that lost its e-mail address \[C:run\]
                let store = usize::try_from(w.store).ok().filter(|_| code == Ok(500));
                let anew = store
                    .and_then(|i| self.stores.get_mut(i))
                    .and_then(|t| t.renew(w.entry));
                s.refused.push(w.entry);
                s.refused.extend(anew);
                if let Some(n) = s.counts.get_mut(4) {
                    *n = n.saturating_add(1);
                }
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
            let Some(store) = usize::try_from(s.store).ok().and_then(|i| self.stores.get_mut(i)) else {
                continue;
            };
            if s.how == 201 {
                // an entry the phone didn't send is no longer there
                store.map.retain(|m| s.had.contains(&m.1));
            }
            let owed = core::mem::take(&mut s.left);
            s.left = store
                .entries
                .iter()
                .filter(|e| !s.had.contains(&e.id) || owed.contains(&e.id))
                .filter(|e| match s.how {
                    200 | 204 => {
                        owed.contains(&e.id) || (e.changed > store.synced && (!e.gone || store.theirs(e.id).is_some()))
                    }
                    201 | 205 => !e.gone,
                    _ => false,
                })
                .map(|e| e.id)
                .collect();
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
            let Some(store) = usize::try_from(s.store).ok().and_then(|i| self.stores.get(i)) else {
                continue;
            };
            let uri = usize::try_from(s.store)
                .ok()
                .and_then(|i| KINDS.get(i))
                .map_or("", |k| k.uri);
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
                let Some(e) = store.entries.iter().find(|e| e.id == id) else {
                    s.left.pop();
                    continue;
                };
                let long = a.w.len().saturating_add(e.data.len()).saturating_add(ROOM);
                // an entry longer than a message goes in one of its own
                if long > most && (sent || a.commands > 8) {
                    break;
                }
                let theirs = store.theirs(id);
                let tag = match (e.gone, theirs) {
                    (true, _) => tag::DELETE,
                    (false, Some(_)) => tag::REPLACE,
                    (false, None) => tag::ADD,
                };
                a.w.open(tag);
                let command = a.number();
                if !e.gone {
                    a.w.open(tag::META);
                    a.w.text(tag::TYPE, &e.kind);
                    a.w.close();
                }
                a.w.open(tag::ITEM);
                match theirs {
                    Some(t) => a.place(tag::TARGET, t),
                    None => a.place(tag::SOURCE, &id.to_string()),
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
                });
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
            store.anchor.clone_from(&s.next);
            store.synced = store.count;
            // what the phone refused is offered again
            for id in &s.refused {
                let changed = store.change();
                if let Some(e) = store.entry(*id) {
                    e.changed = changed;
                }
            }
            let synced = store.synced;
            store.entries.retain(|e| !e.gone || e.changed > synced);
            let [added, changed, deleted, sent, refused] = s.counts;
            self.told.push(Told {
                store: k.title,
                added,
                changed,
                deleted,
                sent,
                refused,
            });
            (s.had, s.left, s.refused) = (Vec::new(), Vec::new(), Vec::new());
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
