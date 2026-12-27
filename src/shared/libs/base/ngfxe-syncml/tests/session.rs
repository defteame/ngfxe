// SPDX-License-Identifier: MPL-2.0

//! Sessions of a phone with the service, in SyncML's own messages: a small phone keeps contacts, sends what changed
//! since its last anchor, takes what the service sends and answers it, as the Sync Protocol 1.1 has it.

use std::collections::BTreeMap;

use ngfxe_syncml::message::{self, Command, Message};
use ngfxe_syncml::tag;
use ngfxe_syncml::wbxml::{self, Writer};
use ngfxe_syncml::{ITEMS_MAX, Names, Refused, Service, Stage, Told, Unput};

#[path = "session/phones.rs"]
mod phones;

/// The phone's side: its entries by its own ids, and what it remembers of the last session.
#[derive(Default)]
struct Phone {
    /// What it keeps: contacts (0), dates (1) or notes (2), as the service numbers them.
    keeps: usize,
    /// Where its next session breaks off.
    cut: Option<Cut>,
    /// It was switched off in the middle of a session, and has lost its record of what changed when: its anchor is a
    /// count begun anew, and it answers a comparison of everything with two of its entries.
    lost: Option<u32>,
    /// The last number it gave an entry when that happened. An entry up to it can't be deleted, nor changed but by one of
    /// another name.
    stiff: u32,
    /// It can't change an entry it has: 500, and the old one stays.
    fixed: bool,
    /// It is one that says how many more contacts it has room for, of so many.
    room: Option<usize>,
    /// It is one of those, and doesn't say it.
    mute: bool,
    entries: BTreeMap<u32, Vec<u8>>,
    /// Entries put, changed and deleted since the last session.
    dirty: Vec<u32>,
    gone: Vec<u32>,
    last: String,
    /// The longest message it takes; 0: it names none.
    largest: usize,
    /// The session's number, and its messages.
    session: u32,
    message: u32,
}

/// Where a session breaks off: neither side hears more of it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cut {
    /// Before the phone's first entry.
    First,
    /// After the first message of the phone's entries.
    Mine,
    /// In the service's entries, of which the phone has taken so many.
    Ours(usize),
    /// After the last entry: the service has heard what became of all, and the phone doesn't hear the end.
    Last,
}

const URL: &str = "http://sync.operator/";
const STORE: &str = "C:Contacts.cdb";

impl Phone {
    /// Its store: the service's address for it, its own, and the entries' type.
    fn store(&self) -> (&'static str, &'static str, &'static str) {
        match self.keeps {
            0 if self.room.is_some() => ("./Contacts", "/telecom/pb.vcf", "text/x-vcard"),
            0 => ("./Contacts", STORE, "text/x-vcard"),
            1 => ("./Calendar", "C:Calendar", "text/x-vcalendar"),
            _ => ("./Notes", "/telecom/note.txt", "text/plain"),
        }
    }

    fn put(&mut self, id: u32, card: &str) {
        self.entries.insert(id, card.as_bytes().to_vec());
        self.dirty.push(id);
        self.lost.iter_mut().for_each(|n| *n += 1);
    }

    fn delete(&mut self, id: u32) {
        self.entries.remove(&id);
        self.gone.push(id);
    }

    /// It is switched off in the middle of a session: nothing it hasn't told by now will be told, and its entries are
    /// numbered anew.
    fn off(&mut self) {
        (self.lost, self.last) = (Some(0), "0".to_string());
        self.entries = (1..).zip(std::mem::take(&mut self.entries).into_values()).collect();
        self.stiff = u32::try_from(self.entries.len()).unwrap();
        self.dirty.clear();
        self.gone.clear();
    }

    /// What it answers a comparison of everything with.
    fn all(&self) -> Vec<(u32, Option<Vec<u8>>)> {
        let mut all: Vec<_> = self.entries.iter().map(|(k, v)| (*k, Some(v.clone()))).collect();
        if self.lost.is_some() && all.len() > 2 {
            let middle = all.swap_remove((all.len() - 1) / 2);
            all.truncate(1);
            all.push(middle);
        }
        all
    }

    /// Its entries' contents, in order.
    fn holds(&self) -> Vec<String> {
        let mut v: Vec<_> = self
            .entries
            .values()
            .map(|v| String::from_utf8(v.clone()).unwrap())
            .collect();
        v.sort();
        v
    }

    /// A message of `body`, `last` the package's.
    fn message(&mut self, last: bool, body: impl FnOnce(&mut Writer, &mut u32)) -> Vec<u8> {
        self.message += 1;
        let mut w = Writer::new(tag::SYNCML_11, "");
        w.open(tag::SYNC_ML);
        w.open(tag::SYNC_HDR);
        w.text(tag::VER_DTD, "1.1");
        w.text(tag::VER_PROTO, "SyncML/1.1");
        w.text(tag::SESSION_ID, &self.session.to_string());
        w.text(tag::MSG_ID, &self.message.to_string());
        place(&mut w, tag::TARGET, URL);
        place(&mut w, tag::SOURCE, "a phone");
        if self.message == 1 {
            w.open(tag::CRED);
            w.text(tag::DATA, "cGhvbmU6cGhvbmU=");
            w.close();
        }
        if self.largest > 0 {
            w.open(tag::META);
            w.text(tag::MAX_MSG_SIZE, &self.largest.to_string());
            w.close();
        }
        w.close();
        w.open(tag::SYNC_BODY);
        let mut n = 0;
        body(&mut w, &mut n);
        if last {
            w.empty(tag::FINAL);
        }
        w.close();
        w.close();
        w.finish()
    }

    /// One session: `code` the kind asked for, `each` the entries a message of the phone's carries. Returns the kind
    /// the service named and the number of messages.
    fn sync(&mut self, s: &mut Service, code: u32, each: usize) -> (u32, u32) {
        (self.session, self.message) = (self.session + 1, 0);
        let next = match self.lost {
            Some(n) => n.to_string(),
            None => format!("20261225T{:06}Z", self.session),
        };
        let last = self.last.clone();
        let (there, here, media) = self.store();
        let raw = self.message(true, |w, n| {
            w.open(tag::ALERT);
            id(w, n);
            w.text(tag::DATA, &code.to_string());
            w.open(tag::ITEM);
            place(w, tag::TARGET, there);
            place(w, tag::SOURCE, here);
            w.open(tag::META);
            w.open(tag::ANCHOR);
            if !last.is_empty() {
                w.text(tag::LAST, &last);
            }
            w.text(tag::NEXT, &next);
            w.close();
            w.close();
            w.close();
            w.close();
            w.open(tag::GET);
            id(w, n);
            w.open(tag::ITEM);
            place(w, tag::TARGET, "./devinf11");
            w.close();
            w.close();
        });
        let a = said(s, &raw);
        assert!(a.last);
        assert_eq!(a.commands[0].data, "212", "the user is taken for the session");
        let alert = a.commands.iter().find(|c| c.tag == tag::ALERT).expect("its alert");
        let how: u32 = alert.data.parse().unwrap();
        assert_eq!(alert.items[0].target, here);
        assert_eq!(alert.items[0].meta.next, next);
        let devinf = a
            .commands
            .iter()
            .find(|c| c.tag == tag::RESULTS)
            .expect("its description");
        assert!(devinf.items[0].data.windows(11).any(|w| w == b"text/x-vcar"));
        described(&devinf.items[0].data, self.keeps == 2);

        // its changes, or everything
        let all = matches!(how, 201 | 203);
        let mut changes: Vec<(u32, Option<Vec<u8>>)> = if all {
            self.all()
        } else if how == 205 || how == 204 {
            Vec::new()
        } else {
            let put = self
                .dirty
                .iter()
                .filter_map(|k| Some((*k, Some(self.entries.get(k)?.clone()))));
            put.chain(self.gone.iter().map(|k| (*k, None))).collect()
        };
        if self.cut == Some(Cut::First) {
            return (how, self.message);
        }
        let mut a;
        loop {
            let rest = changes.split_off(each.min(changes.len()));
            let now = std::mem::replace(&mut changes, rest);
            let free = self.room.filter(|_| !self.mute);
            let free = free.map(|n| n.saturating_sub(self.entries.len()));
            let raw = self.message(changes.is_empty(), |w, n| {
                w.open(tag::SYNC);
                id(w, n);
                place(w, tag::TARGET, there);
                place(w, tag::SOURCE, here);
                if let Some(n) = free {
                    w.open(tag::META);
                    w.open(tag::MEM);
                    w.text(tag::FREE_ID, &n.to_string());
                    w.close();
                    w.close();
                }
                for (k, v) in &now {
                    w.open(if v.is_some() { tag::REPLACE } else { tag::DELETE });
                    id(w, n);
                    w.open(tag::ITEM);
                    place(w, tag::SOURCE, &k.to_string());
                    if let Some(v) = v {
                        w.open(tag::META);
                        w.text(tag::TYPE, media);
                        w.close();
                        w.opaque(tag::DATA, v);
                    }
                    w.close();
                    w.close();
                }
                w.close();
            });
            a = said(s, &raw);
            let statuses = a.commands.iter().filter(|c| c.tag == tag::STATUS).count();
            assert_eq!(statuses, now.len() + 2, "the header, the Sync and each entry");
            if self.cut == Some(Cut::Mine) {
                return (how, self.message);
            }
            if changes.is_empty() {
                break;
            }
            // it asks for the rest
            assert!(!a.last && a.commands.last().unwrap().data == "222");
        }
        // the service's changes, as many messages as they take
        if how == 205 {
            self.entries.clear();
        }
        loop {
            let sent: Vec<Command> = a.commands.iter().filter(|c| c.tag == tag::SYNC).cloned().collect();
            let more = !a.last;
            let theirs = a.header.id.clone();
            let mut ties = Vec::new();
            let mut heard = Vec::new();
            for (n, c) in sent.iter().flat_map(|c| &c.commands).enumerate() {
                if self.cut == Some(Cut::Ours(n)) {
                    break;
                }
                let i = &c.items[0];
                let mut code = 201;
                let k = i.target.parse().unwrap_or(0);
                let named = |d: &Vec<u8>| String::from_utf8_lossy(d).lines().nth(2).map(String::from);
                let same = self.entries.get(&k).map(named) == Some(named(&i.data));
                match c.tag {
                    tag::ADD => {
                        let k = self.entries.keys().next_back().copied().unwrap_or(0) + 1;
                        self.entries.insert(k, i.data.clone());
                        self.lost.iter_mut().for_each(|n| *n += 1);
                        ties.push((i.source.clone(), k));
                    }
                    tag::DELETE if k <= self.stiff => code = 500,
                    tag::REPLACE if self.fixed || (k <= self.stiff && same) => code = 500,
                    tag::REPLACE if !self.entries.contains_key(&k) => code = 404,
                    tag::REPLACE => {
                        self.entries.insert(k, i.data.clone());
                    }
                    tag::DELETE => {
                        self.entries.remove(&k);
                    }
                    t => panic!("{t:?}"),
                }
                heard.push((c.id.clone(), code));
            }
            if matches!(self.cut, Some(Cut::Ours(_))) {
                return (how, self.message);
            }
            let raw = self.message(!more, |w, n| {
                for (about, code) in &heard {
                    w.open(tag::STATUS);
                    id(w, n);
                    w.text(tag::MSG_REF, &theirs);
                    w.text(tag::CMD_REF, about);
                    w.text(tag::DATA, &code.to_string());
                    w.close();
                }
                if !ties.is_empty() {
                    w.open(tag::MAP);
                    id(w, n);
                    place(w, tag::TARGET, there);
                    place(w, tag::SOURCE, here);
                    for (service, phone) in &ties {
                        w.open(tag::MAP_ITEM);
                        place(w, tag::TARGET, service);
                        place(w, tag::SOURCE, &phone.to_string());
                        w.close();
                    }
                    w.close();
                }
                if more {
                    w.open(tag::ALERT);
                    id(w, n);
                    w.text(tag::DATA, "222");
                    w.close();
                }
            });
            a = said(s, &raw);
            if !more {
                break;
            }
        }
        assert!(a.last);
        assert_eq!(s.session.stage, Stage::Over);
        if self.cut == Some(Cut::Last) {
            return (how, self.message);
        }
        self.last = next;
        self.dirty.clear();
        self.gone.clear();
        (how, self.message)
    }
}

fn place(w: &mut Writer, t: tag::Tag, uri: &str) {
    w.open(t);
    w.text(tag::LOC_URI, uri);
    w.close();
}

/// The service's description is in the numbers Device Information 1.1 gives its elements (\[D\], as a 7610's own
/// description has them \[C:run\]), written here by hand: a phone reads a store's name, types and kinds by them. The
/// store of notes is told of only to a phone that asks for its notes.
fn described(data: &[u8], notes: bool) {
    let d = wbxml::read(data).expect("a document");
    assert_eq!((d.public, d.root.tag), (0x0FD4, tag::Tag(0, 0x0A)));
    let tokens = |e: &wbxml::Element| e.children.iter().map(|c| c.tag.1).collect::<Vec<u8>>();
    // VerDTD, Man, Mod, DevID, DevTyp, SupportNumberOfChanges, DataStore twice or three times
    let (all, stores) = (
        [0x25, 0x11, 0x15, 0x09, 0x0B, 0x29, 0x07, 0x07, 0x07],
        8 + usize::from(notes),
    );
    assert_eq!(tokens(&d.root), all[..stores]);
    let text = data.windows(10).any(|w| w == b"text/plain");
    assert_eq!(text, notes);
    for store in d.root.all(tag::Tag(0, 0x07)) {
        // SourceRef, DisplayName, Rx-Pref, Tx-Pref, SyncCap; CTType and VerCT; SyncType
        assert_eq!(tokens(store), [0x1D, 0x0C, 0x1A, 0x22, 0x1F]);
        assert_eq!(
            (tokens(&store.children[2]), tokens(&store.children[3])),
            (vec![0x06, 0x24], vec![0x06, 0x24])
        );
        assert_eq!(tokens(&store.children[4]), [0x20; 6]);
    }
}

fn id(w: &mut Writer, n: &mut u32) {
    *n += 1;
    w.text(tag::CMD_ID, &n.to_string());
}

/// The service's answer to `raw`, read.
fn said(s: &mut Service, raw: &[u8]) -> Message {
    let a = s.answer(raw).expect("an answer");
    message::read(&a).expect("a message")
}

fn card(name: &str, tel: &str) -> String {
    format!("BEGIN:VCARD\r\nVERSION:2.1\r\nN:{name}\r\nTEL;CELL:{tel}\r\nEND:VCARD\r\n")
}

/// The contacts the service holds, by content.
fn held(s: &Service) -> Vec<String> {
    held_in(s, 0)
}

/// What the service's store `i` holds, by content.
fn held_in(s: &Service, i: usize) -> Vec<String> {
    let mut v: Vec<String> = s.stores[i]
        .entries
        .iter()
        .filter(|e| !e.gone)
        .map(|e| String::from_utf8(e.data.clone()).unwrap())
        .collect();
    v.sort();
    v
}

/// The contacts that may be at the phone though it hasn't said so, by content.
fn unsure(s: &Service) -> Vec<String> {
    let sent = s.stores[0].entries.iter().filter(|e| e.sent && !e.gone);
    let mut v: Vec<String> = sent.map(|e| String::from_utf8(e.data.clone()).unwrap()).collect();
    v.sort();
    v
}

/// The contacts whose change isn't at the phone after a session, by content.
fn undelivered(s: &Service) -> Vec<String> {
    let of = |id: &u32| s.stores[0].entries.iter().find(|e| e.id == *id);
    let all = s.session.stores[0].refused.iter().filter_map(of);
    let mut v: Vec<String> = all.map(|e| String::from_utf8(e.data.clone()).unwrap()).collect();
    v.sort();
    v
}

/// The service's contact with `text` changed to `to`, or deleted.
fn change(s: &mut Service, text: &str, to: Option<&str>) {
    let store = &mut s.stores[0];
    store.count += 1;
    let e = store
        .entries
        .iter_mut()
        .find(|e| String::from_utf8_lossy(&e.data).contains(text));
    let e = e.expect("the entry");
    e.changed = store.count;
    match to {
        Some(d) => e.data = d.as_bytes().to_vec(),
        None => e.gone = true,
    }
}

/// Puts a contact into the service's store.
fn put(s: &mut Service, card: &str) {
    assert_eq!(s.put(&[("text/x-vcard", card.as_bytes())]), Ok(1));
}

fn told(added: u32, changed: u32, deleted: u32, sent: u32) -> Vec<Told> {
    vec![Told {
        store: "Contacts",
        added,
        changed,
        deleted,
        sent,
        refused: 0,
    }]
}

/// The first session compares everything and leaves both sides with the same entries; the next ones carry only what
/// changed, either way.
#[test]
fn both_sides_have_the_same_after_each_session() {
    let mut s = Service::default();
    let mut p = Phone::default();
    p.put(1, &card("Ann", "100"));
    p.put(2, &card("Bob", "200"));
    // both have Bob already: tied, not doubled
    put(&mut s, &card("Bob", "200"));
    put(&mut s, &card("Cid", "300"));
    assert_eq!(p.sync(&mut s, 200, 10).0, 201, "never met: everything is compared");
    let all = [card("Ann", "100"), card("Bob", "200"), card("Cid", "300")];
    assert_eq!(held(&s), all);
    assert_eq!(p.entries.len(), 3);
    assert_eq!(s.take_told(), told(1, 0, 0, 1));
    // nothing changed
    assert_eq!(p.sync(&mut s, 200, 10).0, 200);
    assert_eq!(s.take_told(), told(0, 0, 0, 0));
    // one added, one changed, one deleted on the phone; one added at the service
    p.put(9, &card("Dan", "400"));
    p.put(1, &card("Ann", "111"));
    p.delete(2);
    put(&mut s, &card("Eve", "500"));
    assert_eq!(p.sync(&mut s, 200, 10).0, 200);
    assert_eq!(s.take_told(), told(1, 1, 1, 1));
    let all = [
        card("Ann", "111"),
        card("Cid", "300"),
        card("Dan", "400"),
        card("Eve", "500"),
    ];
    assert_eq!(held(&s), all);
    let mut there: Vec<_> = p
        .entries
        .values()
        .map(|v| String::from_utf8(v.clone()).unwrap())
        .collect();
    there.sort();
    assert_eq!(there, all);
}

/// The service asks for the synchronisation, as over a cable: the phone goes on with the session it was told, whose
/// messages the service counts on, and both sides have the same after it.
#[test]
fn the_service_can_ask_for_a_session() {
    let mut s = Service::default();
    put(&mut s, &card("Bob", "200"));
    assert_eq!(s.notify("1", &["bookmarks"]), None);
    assert_eq!(s.session, ngfxe_syncml::Session::default());
    let raw = s.notify("1", &["contacts", "calendar"]).expect("its message");
    let m = message::read(&raw).expect("a message");
    assert_eq!(
        (
            m.header.session.as_str(),
            m.header.id.as_str(),
            m.header.target.as_str()
        ),
        ("1", "1", "/")
    );
    assert!(
        !m.header.source.is_empty() && m.last && raw.len() < 512,
        "{} octets",
        raw.len()
    );
    let asked: Vec<_> = m
        .commands
        .iter()
        .map(|c| {
            (
                c.tag,
                c.data.as_str(),
                c.items[0].source.as_str(),
                c.items[0].meta.kind.as_str(),
            )
        })
        .collect();
    assert_eq!(
        asked,
        [
            (tag::ALERT, "206", "contacts", "text/x-vcard"),
            (tag::ALERT, "206", "calendar", "text/x-vcalendar")
        ]
    );
    // the phone's first session has that number
    let mut p = Phone::default();
    p.put(1, &card("Ann", "100"));
    let (how, messages) = p.sync(&mut s, 201, 10);
    assert_eq!(
        (how, s.session.messages),
        (201, messages + 1),
        "its own first message counted"
    );
    assert_eq!((held(&s).len(), p.entries.len()), (2, 2));
    assert_eq!(s.take_told(), told(1, 0, 0, 1));
    // later it counts its sessions itself and names the kind as it was asked, as the 6230 does
    put(&mut s, &card("Eve", "300"));
    s.notify("1", &["contacts"]).expect("its message");
    let (how, messages) = p.sync(&mut s, 206, 10);
    assert_eq!(
        (how, s.session.id.as_str(), s.session.messages),
        (200, "2", messages + 1)
    );
    assert_eq!((held(&s).len(), p.entries.len()), (3, 3));
    assert_eq!(s.take_told(), told(0, 0, 0, 1));
}

/// The message a service begins with, octet by octet: phones that go by no name in it have been synchronised with this
/// one, and it stays as it is.
#[test]
fn the_message_a_service_begins_with() {
    let own: [&[u8]; 5] = [
        b"\x02\x9fSj\0mlq\x031.1\0\x01r\x03SyncML/1.1\0\x01e\x031\0\x01[\x031\0\x01nW\x03/\0\x01\x01gW\x03ngfxe\0\x01\x01\x01k",
        b"FK\x031\0\x01O\x03206\0\x01TgW\x03contacts\0\x01\x01Z\0\x01S\x03text/x-vcard\0\x01\x01\x01\x01\0\0",
        b"FK\x032\0\x01O\x03206\0\x01TgW\x03calendar\0\x01\x01Z\0\x01S\x03text/x-vcalendar\0\x01\x01\x01\x01\0\0",
        b"FK\x033\0\x01O\x03206\0\x01TgW\x03notes\0\x01\x01Z\0\x01S\x03text/plain\0\x01\x01\x01\x01\0\0",
        b"\x12\x01\x01",
    ];
    let all = ["contacts", "calendar", "notes"];
    let first = Service::default().notify("1", &all).expect("its message");
    assert_eq!(first, own.concat());
    assert_eq!(
        first,
        Service::default().notify_as(&Names::default(), "1", &all).unwrap()
    );
}

/// Under other names it differs in these alone, and the stores are asked for by their addresses all the same.
#[test]
fn a_service_begins_under_the_names_a_phone_goes_by() {
    let names = Names {
        service: "PC Suite",
        stores: ["Contacts", "Calendar", "Notes"],
    };
    let own: [&[u8]; 5] = [
        b"\x02\x9fSj\0mlq\x031.1\0\x01r\x03SyncML/1.1\0\x01e\x031\0\x01[\x031\0\x01nW\x03/\0\x01\x01gW\x03PC Suite\0\x01\x01\x01k",
        b"FK\x031\0\x01O\x03206\0\x01TgW\x03Contacts\0\x01\x01Z\0\x01S\x03text/x-vcard\0\x01\x01\x01\x01\0\0",
        b"FK\x032\0\x01O\x03206\0\x01TgW\x03Calendar\0\x01\x01Z\0\x01S\x03text/x-vcalendar\0\x01\x01\x01\x01\0\0",
        b"FK\x033\0\x01O\x03206\0\x01TgW\x03Notes\0\x01\x01Z\0\x01S\x03text/plain\0\x01\x01\x01\x01\0\0",
        b"\x12\x01\x01",
    ];
    let mut s = Service::default();
    let first = s.notify_as(&names, "1", &["contacts", "calendar", "notes"]);
    assert_eq!(first.expect("its message"), own.concat());
    let [head, contacts, _, _, end] = own;
    let first = s.notify_as(&names, "1", &["contacts"]);
    assert_eq!(first.expect("its message"), [head, contacts, end].concat());
    assert_eq!(s.notify_as(&names, "1", &["Contacts"]), None);
}

/// A phone that keeps notes has them the same as the service's: plain text, and two notes are one only where their
/// whole text is the same, whatever their lines begin with.
#[test]
fn notes_are_plain_text() {
    let mut s = Service::default();
    let mut p = Phone {
        keeps: 2,
        ..Phone::default()
    };
    p.put(1, "Milk, bread");
    p.put(2, "TEL:100\nAsk Ann");
    for note in ["Milk, bread", "TEL:100\nAsk Bob"] {
        assert_eq!(s.put(&[("text/plain; charset=utf-8", note.as_bytes())]), Ok(1));
    }
    assert!(s.notify("1", &["notes"]).is_some());
    assert_eq!(p.sync(&mut s, 206, 10).0, 201);
    let all = ["Milk, bread", "TEL:100\nAsk Ann", "TEL:100\nAsk Bob"];
    assert_eq!(held_in(&s, 2), all);
    assert_eq!(p.entries.len(), 3);
    assert!(held(&s).is_empty() && s.take_told()[0].store == "Notes");
    p.delete(1);
    assert_eq!(p.sync(&mut s, 200, 10).0, 200);
    assert_eq!(held_in(&s, 2), all[1..]);
}

/// Many entries go in several messages each way, none longer than the phone takes.
#[test]
fn many_entries_take_several_messages() {
    let mut s = Service::default();
    let mut p = Phone {
        largest: 2_000,
        ..Phone::default()
    };
    for k in 0..40 {
        p.put(k + 1, &card(&format!("Mine {k}"), "1"));
        put(&mut s, &card(&format!("Theirs {k}"), "2"));
    }
    let (how, messages) = p.sync(&mut s, 200, 9);
    assert_eq!(how, 201);
    assert!(messages > 7, "{messages} messages");
    assert_eq!((held(&s).len(), p.entries.len()), (80, 80));
    assert_eq!(s.take_told(), told(40, 0, 0, 40));
}

/// Another phone, or one that was emptied: it names another last time and has nothing by the ids it once gave. What it
/// has is known by its content. Whether it has the rest it doesn't say, so that goes only once a person wants it to.
#[test]
fn what_another_phone_lacks_goes_to_it_on_request() {
    let mut s = Service::default();
    let mut p = Phone::default();
    p.put(1, &card("Ann", "100"));
    p.put(2, &card("Bob", "200"));
    p.sync(&mut s, 200, 10);
    s.take_told();
    let mut new = Phone {
        session: 7,
        ..Phone::default()
    };
    new.put(5, &card("Ann", "100"));
    assert_eq!(new.sync(&mut s, 200, 10).0, 201);
    let all = [card("Ann", "100"), card("Bob", "200")];
    assert_eq!(
        (new.entries.len(), held(&s), unsure(&s)),
        (1, all.to_vec(), all[1..].to_vec())
    );
    assert_eq!(s.take_told(), told(0, 0, 0, 0));
    s.send_unsure();
    assert_eq!(new.sync(&mut s, 200, 10).0, 200);
    assert_eq!((new.holds(), held(&s)), (all.to_vec(), all.to_vec()));
    assert_eq!((s.take_told(), unsure(&s).len()), (told(0, 0, 0, 1), 0));
}

/// A session breaks off, wherever, and the next one comes to its end: no entry is lost and none is there twice. Before
/// it, each side has added an entry, changed one and deleted one, and the service has added two more.
///
/// A phone that remembers what it changed ends up the same as the service. One switched off in between has lost that
/// (`Phone::off`): what it hadn't said yet stays unknown here, an entry it may have taken isn't sent again, and one that
/// it has keeps its old state there, where it hadn't heard of the change or the deletion before.
#[test]
fn a_session_cut_off_loses_and_doubles_nothing() {
    let name = |k: u32| format!("N{k}");
    let cuts = [
        Cut::First,
        Cut::Mine,
        Cut::Ours(0),
        Cut::Ours(3),
        Cut::Ours(9),
        Cut::Last,
    ];
    for (cut, off) in cuts.into_iter().flat_map(|c| [(c, false), (c, true)]) {
        let at = format!("{cut:?}, off {off}");
        let (mut s, mut p) = (Service::default(), Phone::default());
        for k in 1..=8 {
            p.put(k, &card(&name(k), "1"));
        }
        p.sync(&mut s, 200, 10);
        s.take_told();
        p.put(2, &card(&name(2), "1\r\nTEL:2"));
        p.delete(3);
        p.put(9, &card("Mine", "1"));
        change(&mut s, "N5", Some(&card(&name(5), "1\r\nTEL:5")));
        change(&mut s, "N6", None);
        for n in ["Ours", "Yours", "Theirs"] {
            put(&mut s, &card(n, "1"));
        }
        p.cut = Some(cut);
        p.sync(&mut s, 200, 1);
        s.left();
        assert!(!s.session.running());
        if off {
            p.off();
        }
        p.cut = None;
        p.sync(&mut s, if off { 201 } else { 200 }, 10);
        let many = |all: &[String], n: &str| all.iter().filter(|c| c.contains(&format!("N:{n}\r"))).count();
        let (here, there) = (held(&s), p.holds());
        for n in ["N1", "N2", "N4", "N5", "N7", "N8"] {
            assert_eq!((many(&here, n), many(&there, n)), (1, 1), "{at}: {n}");
        }
        for n in ["Ours", "Yours", "Theirs"] {
            assert_eq!(many(&here, n), 1, "{at}: {n}");
            assert!(many(&there, n) < 2, "{at}: {n} twice at the phone");
        }
        assert_eq!(
            (many(&there, "Mine"), many(&there, "N3"), many(&here, "N6")),
            (1, 0, 0),
            "{at}"
        );
        let heard = matches!(cut, Cut::Ours(3 | 9) | Cut::Last);
        assert_eq!(many(&there, "N6"), usize::from(off && !heard), "{at}: deleted here");
        let new = card(&name(5), "1\r\nTEL:5");
        assert_eq!(
            (here.contains(&new), there.contains(&new)),
            (true, !off || heard),
            "{at}: N5's change"
        );
        // the phone lacks only what isn't certain, the service only what the phone doesn't say
        for c in here.iter().filter(|c| !there.contains(c) && !unsure(&s).contains(c)) {
            assert!(
                off && ["N:N2\r", "N:N3\r", "N:N5\r"].iter().any(|n| c.contains(n)),
                "{at}: {c:?}"
            );
        }
        for c in there.iter().filter(|c| !here.contains(c)) {
            let old = ["N:N2\r", "N:Mine\r", "N:N5\r", "N:N6\r"];
            assert!(off && old.iter().any(|n| c.contains(n)), "{at}: {c:?}");
        }
        if !off {
            assert_eq!((here, unsure(&s)), (there, vec![]), "{at}");
        }
        // the phone says again what changes from then on
        p.put(12, &card("New", "1"));
        assert_eq!(p.sync(&mut s, 200, 10).0, 200, "{at}");
        assert!(held(&s).contains(&card("New", "1")), "{at}");
        // what isn't certain goes once a person wants it to
        let more = unsure(&s);
        let had = p.holds().len();
        s.send_unsure();
        p.sync(&mut s, 200, 10);
        assert_eq!((p.holds().len(), unsure(&s)), (had + more.len(), vec![]), "{at}");
    }
}

/// A phone that says less than it has never meets a service that takes its word for all of it: with two contacts, the
/// first and the middle one, the others are neither deleted here nor sent again.
#[test]
fn a_short_list_deletes_and_sends_nothing() {
    for n in 1..=9 {
        let (mut s, mut p) = (Service::default(), Phone::default());
        for k in 1..=n {
            p.put(k, &card(&format!("N{k}"), "1"));
        }
        // the phone has forgotten already at their first session
        p.off();
        assert_eq!(p.sync(&mut s, 200, 10).0, 201);
        assert_eq!(held(&s).len(), n.min(2) as usize, "{n}");
        let there = p.holds();
        // the service knows all of them, and the phone forgets again, twice
        let (mut s, mut p) = (Service::default(), Phone::default());
        for k in 1..=n {
            p.put(k, &card(&format!("N{k}"), "1"));
        }
        p.sync(&mut s, 200, 10);
        for _ in 0..3 {
            p.off();
            s.take_told();
            p.sync(&mut s, 201, 10);
            assert_eq!(s.take_told(), told(0, 0, 0, 0), "{n}");
            assert_eq!(
                (held(&s), p.holds(), unsure(&s)),
                (there.clone(), there.clone(), vec![]),
                "{n}"
            );
        }
    }
}

/// A phone that has lost its record numbers its contacts anew: with an old number it would write over another one. What
/// it lists by a new one is known by its content, or, changed on either side, by its name and its place in the order.
#[test]
fn an_old_number_is_never_used_again() {
    let (mut s, mut p) = (Service::default(), Phone::default());
    for (k, n) in (1..).zip(["Ann", "Bob", "Cid", "Dan", "Eve", "Fay"]) {
        p.put(k, &card(n, "1"));
    }
    p.sync(&mut s, 200, 10);
    p.delete(2);
    p.sync(&mut s, 200, 10);
    // Ann changes on the phone and Cid here, both with nothing left of the old but the name; Dan and Eve here too
    p.put(1, &card("Ann", "5"));
    change(&mut s, "Cid", Some(&card("Cid", "6")));
    change(&mut s, "Dan", Some(&card("Dan", "7")));
    change(&mut s, "Eve", None);
    p.off();
    s.take_told();
    assert_eq!(p.sync(&mut s, 201, 10).0, 201);
    let there = [("Ann", "5"), ("Cid", "1"), ("Dan", "1"), ("Eve", "1"), ("Fay", "1")].map(|(n, t)| card(n, t));
    assert_eq!(p.holds(), there, "nothing is written over another");
    let here = [("Ann", "5"), ("Cid", "6"), ("Dan", "7"), ("Fay", "1")].map(|(n, t)| card(n, t));
    assert_eq!(held(&s), here);
    let refused = told(0, 1, 0, 0).into_iter().map(|t| Told { refused: 3, ..t });
    assert_eq!(s.take_told(), refused.collect::<Vec<_>>());
    let waits = [("Cid", "6"), ("Dan", "7"), ("Eve", "1")].map(|(n, t)| card(n, t));
    assert_eq!(undelivered(&s), waits);
    // Cid would be there twice if the new one went before the old one is gone; Dan's person has changed him there too
    p.put(3, &card("Dan", "7"));
    for _ in 0..2 {
        p.sync(&mut s, 200, 10);
        assert_eq!((held(&s), p.holds().len()), (here.to_vec(), 5));
    }
    let refused = s.take_told().into_iter().map(|t| t.refused).collect::<Vec<_>>();
    assert_eq!(
        (refused, undelivered(&s)),
        (vec![2, 2], [&waits[..1], &waits[2..]].concat())
    );
}

/// A phone that meets the service another way for the first time says that it remembers nothing, too, and has its old
/// numbers still.
#[test]
fn old_numbers_that_hold_are_known() {
    let (mut s, mut p) = (Service::default(), Phone::default());
    for (k, n) in (1..).zip(["Ann", "Bob", "Cid"]) {
        p.put(k, &card(n, "1"));
    }
    p.sync(&mut s, 200, 10);
    p.delete(1);
    p.sync(&mut s, 200, 10);
    change(&mut s, "Bob", Some(&card("Bob", "8")));
    p.put(3, &card("Cid", "9"));
    p.last = "0".to_string();
    s.take_told();
    assert_eq!(p.sync(&mut s, 201, 10).0, 201);
    assert_eq!(s.take_told(), told(0, 1, 0, 1));
    let both = vec![card("Bob", "8"), card("Cid", "9")];
    assert_eq!((held(&s), p.holds()), (both.clone(), both));
}

/// One that remembers nothing and has nothing is another phone, or emptied: whether it is to have the contacts is a
/// person's to say.
#[test]
fn a_phone_with_nothing_gets_nothing_unasked() {
    let (mut s, mut p) = (Service::default(), Phone::default());
    let both = vec![card("Ann", "1"), card("Bob", "1")];
    for c in &both {
        put(&mut s, c);
    }
    p.sync(&mut s, 200, 10);
    let mut p = Phone {
        last: "0".to_string(),
        ..Phone::default()
    };
    p.sync(&mut s, 201, 10);
    assert_eq!((held(&s), unsure(&s), p.entries.len()), (both.clone(), both.clone(), 0));
    s.send_unsure();
    p.sync(&mut s, 200, 10);
    assert_eq!((held(&s), unsure(&s), p.holds()), (both.clone(), vec![], both));
}

/// A phone switched off in the middle of a session names two of its contacts from then on. A service that begins anew
/// knows nothing of the others; the phone's count of them says that there are some. So the same file, added again, goes
/// there only once a person asks for it, however full the phone is, and whatever its person does there in between; the
/// same where a phone that should say its count doesn't.
#[test]
fn a_service_that_begins_anew_doubles_nothing() {
    let file: Vec<String> = (1..=8).map(|n| card(&format!("Name {n}"), &n.to_string())).collect();
    let phones = [
        (500, 0),
        (500, 494),
        (500, 495),
        (1000, 495),
        (1000, 496),
        (1000, 700),
        (1000, 995),
    ];
    for ((room, typed), mute) in phones.into_iter().flat_map(|p| [(p, false), (p, true)]) {
        let (mut s, mut p) = (Service::default(), Phone::default());
        (p.room, p.mute) = (Some(room), mute);
        p.sync(&mut s, 201, 10);
        for c in &file {
            put(&mut s, c);
        }
        s.send_unsure();
        p.cut = Some(Cut::Ours(5));
        p.sync(&mut s, 200, 10);
        (p.cut, s) = (None, Service::default());
        for k in 1..=typed {
            p.put(100 + k, &card(&format!("Typed {k}"), &format!("7{k}")));
        }
        p.off();
        let there = p.holds();
        assert_eq!(there.len(), 5 + typed as usize);
        for c in &file {
            put(&mut s, c);
        }
        let named: Vec<String> = p
            .all()
            .into_iter()
            .map(|e| String::from_utf8(e.1.unwrap()).unwrap())
            .collect();
        let mut held_back: Vec<String> = file.iter().filter(|c| !named.contains(c)).cloned().collect();
        let what = format!("{typed} of {room}, {mute}");
        for how in [201, 200, 200] {
            assert_eq!(p.sync(&mut s, how, 10).0, how, "{what}");
            assert_eq!((unsure(&s), p.holds()), (held_back.clone(), there.clone()), "{what}");
            assert!(s.stores[0].short, "{what}");
        }
        // its person deletes the second one of the file, which the service hasn't heard of, and the first, which it has;
        // and writes two new ones
        p.delete(1);
        p.delete(2);
        p.put(2001, &card("Person", "8"));
        p.put(2002, &card("Another", "8"));
        let there = p.holds();
        for _ in 0..2 {
            p.sync(&mut s, 200, 10);
            assert_eq!((unsure(&s), p.holds()), (held_back.clone(), there.clone()), "{what}");
        }
        assert!(
            !held(&s).contains(&file[0]) && held(&s).contains(&card("Person", "8")),
            "{what}"
        );
        // one that is new to both all the same: it may be there, for all the service knows
        let last = card("Zoe", "9");
        put(&mut s, &last);
        held_back.push(last.clone());
        p.sync(&mut s, 200, 10);
        assert_eq!((unsure(&s), p.holds()), (held_back, there), "{what}");
        s.send_unsure();
        p.sync(&mut s, 200, 10);
        assert_eq!((unsure(&s), p.holds().contains(&last)), (vec![], true), "{what}");
        // the person has looked: what is added from now on goes at once
        let later = card("Zuzana", "10");
        put(&mut s, &later);
        p.sync(&mut s, 200, 10);
        assert_eq!((unsure(&s), p.holds().contains(&later)), (vec![], true), "{what}");
    }
}

/// Its first session, cut off after the first of its messages: what it had no time to name may be what is new here.
#[test]
fn a_first_list_cut_off_doubles_nothing() {
    let (mut s, mut p) = (Service::default(), Phone::default());
    p.room = Some(1000);
    for n in 1..=9 {
        p.put(n, &card(&format!("Name {n}"), &n.to_string()));
    }
    put(&mut s, &card("Name 8", "8"));
    p.cut = Some(Cut::Mine);
    p.sync(&mut s, 200, 4);
    p.cut = None;
    p.off();
    let there = p.holds();
    for code in [201, 200, 200] {
        p.sync(&mut s, code, 4);
        assert_eq!((unsure(&s), p.holds()), (vec![card("Name 8", "8")], there.clone()));
        assert!(s.stores[0].short);
    }
}

/// A phone that has never been switched off in the middle of one names all it has, be it two contacts or a full book, and
/// gets what is new here at once, also after its person has deleted some and written others. It gets it after a session
/// cut off too, where all it has was known before.
#[test]
fn a_phone_whose_contacts_are_known_gets_what_is_new() {
    let phones = (0..5).flat_map(|n| [(n, 500), (n, 1000)]);
    for (n, room) in phones.chain([(499, 500), (500, 1000), (501, 1000)]) {
        let (mut s, mut p) = (Service::default(), Phone::default());
        (p.room, p.last) = (Some(room), "0".to_string());
        for k in 1..=n {
            p.put(k, &card(&format!("Name {k}"), &k.to_string()));
        }
        put(&mut s, &card("Zoe", "9000"));
        p.sync(&mut s, 201, 10);
        assert_eq!((unsure(&s), s.stores[0].short), (vec![], false), "{n} of {room}");
        assert_eq!(
            (p.holds(), p.entries.len()),
            (held(&s), n as usize + 1),
            "{n} of {room}"
        );
        p.delete(1);
        p.put(2001, &card("Person", "9001"));
        put(&mut s, &card("Zora", "9002"));
        p.sync(&mut s, 200, 10);
        assert_eq!((unsure(&s), p.holds()), (vec![], held(&s)), "{n} of {room}");
        let there = p.entries.len();
        for k in 1..=5 {
            put(&mut s, &card(&format!("Zuzana {k}"), &format!("901{k}")));
        }
        p.put(2010, &card("Typed", "9020"));
        p.cut = Some(Cut::First);
        p.sync(&mut s, 200, 10);
        p.cut = None;
        p.off();
        p.sync(&mut s, 201, 10);
        assert_eq!((unsure(&s), p.entries.len()), (vec![], there + 6), "{n} of {room}");
    }
}

/// A phone that can't change a contact is to get a new one in its place. Its person changes the old one before that: there
/// is one all the same, as the person has it.
#[test]
fn a_change_of_one_that_is_to_be_replaced_doubles_nothing() {
    for tel in ["7", "8"] {
        let (mut s, mut p) = (Service::default(), Phone::default());
        p.fixed = true;
        p.put(1, &card("Ann", "1"));
        p.sync(&mut s, 200, 10);
        change(&mut s, "Ann", Some(&card("Ann", "7")));
        p.sync(&mut s, 200, 10);
        assert_eq!(
            (p.holds(), undelivered(&s)),
            (vec![card("Ann", "1")], vec![card("Ann", "7")])
        );
        p.put(1, &card("Ann", tel));
        for _ in 0..2 {
            p.sync(&mut s, 200, 10);
            let one = vec![card("Ann", tel)];
            assert_eq!(
                (held(&s), p.holds(), undelivered(&s)),
                (one.clone(), one, vec![]),
                "{tel}"
            );
        }
    }
}

/// The same goes for a contact the phone gives back in its own words, and for one its person changed since: it is the
/// phone's old one with a change. A session that compares everything, cut off itself, is followed by another.
#[test]
fn what_the_phone_wrote_anew_is_not_doubled() {
    let (mut s, mut p) = (Service::default(), Phone::default());
    let (ann, bob) = ("Weber;Ann", "\nN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:B=C3=B6b");
    put(&mut s, &card(ann, "100"));
    put(&mut s, &card("", "200").replace("\nN:", bob));
    p.sync(&mut s, 200, 10);
    s.take_told();
    put(&mut s, &card("Cid", "300"));
    p.cut = Some(Cut::Ours(9));
    p.sync(&mut s, 200, 10);
    assert_eq!(p.entries.len(), 3, "Cid has come");
    assert_eq!(unsure(&s), [card("Cid", "300")]);
    // Bob and Cid in the phone's words, another number for Ann
    let words = [
        (1, "Weber;Ann;;;", "111"),
        (2, "B\u{f6}b;", "200"),
        (3, ";Cid;;;", "300"),
    ];
    for (id, name, tel) in words {
        p.put(id, &card(name, tel));
    }
    assert_eq!(p.sync(&mut s, 200, 10).0, 201, "Cid may be there");
    p.cut = None;
    assert_eq!(p.sync(&mut s, 200, 10).0, 200);
    let mut all = words.map(|(_, name, tel)| card(name, tel));
    all.sort();
    assert_eq!(held(&s), all);
    assert_eq!((p.entries.len(), unsure(&s).len()), (3, 0));
    assert_eq!(p.sync(&mut s, 200, 10).0, 200);
    p.put(1, &card("Weber;Ann;;;", "112"));
    p.last.clear();
    s.take_told();
    assert_eq!(p.sync(&mut s, 200, 10).0, 201);
    assert_eq!(s.take_told(), told(0, 1, 0, 0));
    assert_eq!((held(&s).len(), p.entries.len()), (3, 3));
}

/// Both have the same contact before they first meet, each with a number of its own: both have both then. What the
/// phone's person takes out of it later is gone here too.
#[test]
fn a_contact_both_had_keeps_the_numbers_of_both() {
    let (mut s, mut p) = (Service::default(), Phone::default());
    let two = |a: &str, b: &str| card("Weber;Ann", a).replace("END:", &format!("TEL:{b}\r\nEND:"));
    put(&mut s, &two("100", "200"));
    put(&mut s, &card("Bob", "300"));
    p.put(1, &two("100", "400"));
    p.put(2, &card("Bob", "300"));
    s.take_told();
    assert_eq!(p.sync(&mut s, 200, 10).0, 201);
    let all = two("100", "400").replace("END:", "TEL:200\r\nEND:");
    assert_eq!(s.take_told(), told(0, 0, 0, 1), "Bob is the same");
    let mut want = [card("Bob", "300"), all.clone()];
    want.sort();
    assert_eq!(held(&s), want);
    assert_eq!((p.entries.len(), &p.entries[&1]), (2, &all.into_bytes()));
    assert_eq!(p.sync(&mut s, 200, 10).0, 200);
    assert_eq!(s.take_told(), told(0, 0, 0, 0));
    p.put(1, &two("100", "400"));
    p.last.clear();
    assert_eq!(p.sync(&mut s, 200, 10).0, 201);
    assert!(
        held(&s).contains(&two("100", "400")),
        "the person took it out on the phone"
    );
}

/// To-dos of the same words, due at these hours of one day, the service's; they went to a phone that keeps the day alone,
/// and the service has not heard so.
fn kept_by_the_day(hours: &[&str]) -> (Service, Phone) {
    let (mut s, mut p) = (Service::default(), Phone::default());
    p.keeps = 1;
    for h in hours {
        assert_eq!(s.put(&[("text/x-vcalendar", stamps(h).as_bytes())]), Ok(1));
    }
    p.cut = Some(Cut::Ours(hours.len()));
    p.sync(&mut s, 200, 10);
    p.cut = None;
    assert_eq!(p.entries.len(), hours.len());
    p.entries.values_mut().for_each(|e| *e = stamps("000000").into_bytes());
    (s, p)
}

fn stamps(hour: &str) -> String {
    format!("BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nSUMMARY:Stamps\r\nDUE:20260925T{hour}\r\nEND:VTODO\r\nEND:VCALENDAR\r\n")
}

/// A to-do that went to a phone which keeps no more than the day it is due on is that phone's own then: it is there once
/// on both sides, and the hour stays here.
#[test]
fn a_to_do_kept_by_its_day_is_there_once() {
    let (mut s, mut p) = kept_by_the_day(&["120000"]);
    for _ in 0..2 {
        p.sync(&mut s, 200, 10);
        assert_eq!(held_in(&s, 1), [stamps("120000")]);
        assert_eq!(p.entries.len(), 1);
        assert!(s.stores[1].entries.iter().all(|e| !e.sent));
    }
}

/// One to-do here answers for one of the phone's: two of the same words and the same day stay two on both sides, two of
/// the service's, or one of them the phone's own.
#[test]
fn two_to_dos_of_one_day_stay_two() {
    let (mut s, mut p) = kept_by_the_day(&["100000", "150000"]);
    for _ in 0..2 {
        p.sync(&mut s, 200, 10);
        assert_eq!(held_in(&s, 1), [stamps("100000"), stamps("150000")]);
        assert_eq!(p.entries.len(), 2);
    }
    for met in [false, true] {
        let (mut s, mut p) = kept_by_the_day(&["120000"]);
        if met {
            p.sync(&mut s, 200, 10);
        }
        p.put(9, &stamps("000000"));
        for _ in 0..2 {
            p.sync(&mut s, 200, 10);
            assert_eq!(held_in(&s, 1), [stamps("000000"), stamps("120000")]);
            assert_eq!(p.entries.len(), 2);
            assert!(s.stores[1].entries.iter().all(|e| !e.sent));
        }
    }
}

/// Another hour of the same day is a change, on a phone that keeps the hour.
#[test]
fn another_hour_is_a_change() {
    let (mut s, mut p) = (Service::default(), Phone::default());
    p.keeps = 1;
    p.put(1, &stamps("100000"));
    p.sync(&mut s, 200, 10);
    for h in ["110000", "000000", "090000"] {
        p.put(1, &stamps(h));
        s.take_told();
        assert_eq!(p.sync(&mut s, 200, 10).0, 200);
        assert_eq!(s.take_told()[0].changed, 1, "{h}");
        assert_eq!(held_in(&s, 1), [stamps(h)]);
    }
}

/// A number or a note that the phone's person adds to a contact, writes anew or takes out of it is a change, though the
/// contact is the same one. The same text once more is none, nor is a to-do that comes back in the phone's own words.
#[test]
fn a_contact_changed_in_part_at_the_phone_counts() {
    let (mut s, mut p) = (Service::default(), Phone::default());
    let ann = |more: &str| card("Weber;Ann", "100").replace("END:", &format!("{more}END:"));
    p.put(1, &ann(""));
    assert_eq!(p.sync(&mut s, 200, 10).0, 201);
    for (more, changed) in [
        ("TEL:200\r\n", 1),
        ("TEL:200\r\nNOTE:Milk\r\n", 1),
        ("TEL:200\r\nNOTE:Bread\r\n", 1),
        ("TEL:200\r\nNOTE:Bread\r\n", 0),
        ("", 1),
    ] {
        p.put(1, &ann(more));
        s.take_told();
        assert_eq!(p.sync(&mut s, 200, 10).0, 200);
        assert_eq!(s.take_told(), told(0, changed, 0, 0), "{more:?}");
        assert_eq!(held(&s), [ann(more)]);
    }
    let (mut s, mut p) = (Service::default(), Phone::default());
    p.keeps = 1;
    for more in ["", "CLASS:PUBLIC\r\n"] {
        p.put(
            1,
            &format!("BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nSUMMARY:Stamps\r\n{more}END:VTODO\r\nEND:VCALENDAR\r\n"),
        );
        s.take_told();
        p.sync(&mut s, 200, 10);
    }
    assert!(
        s.take_told().iter().all(|t| t.changed == 0),
        "a to-do in the phone's own words"
    );
}

/// A contact put on both sides since they last met is one, with the numbers of both. What the phone has twice is one
/// here, and changes there twice.
#[test]
fn a_contact_new_on_both_sides_is_one() {
    let (mut s, mut p) = (Service::default(), Phone::default());
    let two = |a: &str, b: &str| card("Weber;Ann", a).replace("END:", &format!("TEL:{b}\r\nEND:"));
    put(&mut s, &card("Bob", "300"));
    assert_eq!(p.sync(&mut s, 200, 10).0, 201);
    s.take_told();
    put(&mut s, &card("Ida", "400"));
    put(&mut s, &two("100", "200"));
    p.put(2, &card(";Ida;;;", "400"));
    p.put(3, &two("100", "500"));
    p.put(4, &card(";Ida;;;", "400"));
    assert_eq!(p.sync(&mut s, 200, 10).0, 200, "only what changed");
    assert_eq!(s.take_told(), told(0, 0, 0, 1), "Ann's number goes to it");
    let ann = two("100", "500").replace("END:", "TEL:200\r\nEND:");
    let mut all = [card("Bob", "300"), card(";Ida;;;", "400"), ann.clone()];
    all.sort();
    assert_eq!(held(&s), all);
    assert_eq!((p.entries.len(), &p.entries[&3]), (4, &ann.into_bytes()));
    assert_eq!(p.sync(&mut s, 200, 10).0, 200);
    assert_eq!(s.take_told(), told(0, 0, 0, 0));
}

/// A phone that can't change an entry it has gets it as a new one in the next session, and the old one goes.
#[test]
fn a_change_refused_comes_as_a_new_entry() {
    let (mut s, mut p) = (Service::default(), Phone::default());
    p.fixed = true;
    p.put(1, &card("Ann", "100"));
    p.sync(&mut s, 200, 10);
    s.take_told();
    let store = &mut s.stores[0];
    store.count += 1;
    (store.entries[0].data, store.entries[0].changed) = (card("Ann", "101").into_bytes(), store.count);
    p.sync(&mut s, 200, 10);
    assert_eq!(p.entries[&1], card("Ann", "100").into_bytes());
    let refused = told(0, 0, 0, 0).into_iter().map(|t| Told { refused: 1, ..t });
    assert_eq!(s.take_told(), refused.collect::<Vec<_>>());
    // the old one's deletion, and the new one
    p.sync(&mut s, 200, 10);
    assert_eq!(s.take_told(), told(0, 0, 0, 2));
    assert_eq!(
        p.entries.into_values().collect::<Vec<_>>(),
        [card("Ann", "101").into_bytes()]
    );
    assert_eq!(held(&s), [card("Ann", "101")]);
    assert_eq!(s.stores[0].entries.len(), 1);
}

/// The one-way kinds: with 203 only the phone sends, and what it doesn't name stays here; with 205 the phone begins
/// with nothing and has what the service has.
#[test]
fn one_side_can_replace_the_other() {
    let mut s = Service::default();
    let mut p = Phone::default();
    p.put(1, &card("Ann", "100"));
    put(&mut s, &card("Old", "1"));
    assert_eq!(p.sync(&mut s, 203, 10).0, 203);
    let all = [card("Ann", "100"), card("Old", "1")];
    assert_eq!((held(&s), p.holds()), (all.to_vec(), all[..1].to_vec()));
    p.put(3, &card("Lost", "3"));
    assert_eq!(p.sync(&mut s, 205, 10).0, 205);
    assert_eq!((held(&s), p.holds()), (all.to_vec(), all.to_vec()));
}

/// An entry in pieces (`MoreData`) is one entry; a store nobody knows is 404; what is no message is refused.
#[test]
fn pieces_strangers_and_nonsense() {
    let mut s = Service::default();
    assert_eq!(s.answer(b"<SyncML/>"), Err(Refused::NotSyncml));
    let mut p = Phone {
        session: 1,
        ..Phone::default()
    };
    let raw = p.message(true, |w, n| {
        for (store, code) in [("Contacts", "203"), ("Bookmarks", "200")] {
            w.open(tag::ALERT);
            id(w, n);
            w.text(tag::DATA, code);
            w.open(tag::ITEM);
            place(w, tag::TARGET, store);
            place(w, tag::SOURCE, store);
            w.close();
            w.close();
        }
    });
    let a = said(&mut s, &raw);
    let codes = |a: &Message| {
        a.commands
            .iter()
            .filter(|c| c.tag == tag::STATUS)
            .map(|c| c.data.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(codes(&a), ["212", "200", "404"]);
    let piece = |p: &mut Phone, data: &[u8], more: bool| {
        p.message(!more, |w, n| {
            w.open(tag::SYNC);
            id(w, n);
            place(w, tag::TARGET, "Contacts");
            place(w, tag::SOURCE, "Contacts");
            w.open(tag::ADD);
            id(w, n);
            w.open(tag::ITEM);
            place(w, tag::SOURCE, "5");
            w.opaque(tag::DATA, data);
            if more {
                w.empty(tag::MORE_DATA);
            }
            w.close();
            w.close();
            w.close();
        })
    };
    let (one, two) = (
        piece(&mut p, b"BEGIN:VCARD\r\nN:A", true),
        piece(&mut p, b"nn\r\nEND:VCARD", false),
    );
    assert_eq!(codes(&said(&mut s, &one)), ["200", "200", "213"]);
    assert_eq!(codes(&said(&mut s, &two)), ["200", "200", "201"]);
    assert_eq!(held(&s), ["BEGIN:VCARD\r\nN:Ann\r\nEND:VCARD"]);
}

/// A phone that sends its first contact again and again gets no answer in the end, and what it had sent stays.
#[test]
fn a_phone_without_end_is_stopped() {
    let (mut s, mut p) = (Service::default(), Phone::default());
    p.put(0, &card("Ann", "100"));
    let raw = p.message(true, |w, n| {
        w.open(tag::ALERT);
        id(w, n);
        w.text(tag::DATA, "201");
        w.open(tag::ITEM);
        place(w, tag::TARGET, "contacts");
        place(w, tag::SOURCE, "/telecom/pb.vcf");
        w.close();
        w.close();
    });
    said(&mut s, &raw);
    let mut answers = 0;
    let end = loop {
        let raw = p.message(false, |w, n| {
            w.open(tag::SYNC);
            id(w, n);
            place(w, tag::TARGET, "contacts");
            place(w, tag::SOURCE, "/telecom/pb.vcf");
            for _ in 0..20 {
                w.open(tag::ADD);
                id(w, n);
                w.open(tag::ITEM);
                place(w, tag::SOURCE, "0");
                w.opaque(tag::DATA, card("Ann", "100").as_bytes());
                w.close();
                w.close();
            }
            w.close();
        });
        match s.answer(&raw) {
            Ok(_) => answers += 1,
            Err(e) => break e,
        }
        assert!(answers < 9, "without end");
    };
    assert_eq!((answers, end), (3, Refused::Endless));
    assert_eq!((s.session.stage, held(&s)), (Stage::Ended, vec![card("Ann", "100")]));
}

/// The phone ends a session before its end (alert 223): it is no longer at it, and what it had sent stays.
#[test]
fn the_phone_can_end_a_session() {
    let mut s = Service::default();
    put(&mut s, &card("Bob", "200"));
    let mut p = Phone {
        session: 1,
        ..Phone::default()
    };
    let begun = p.message(true, |w, n| {
        w.open(tag::ALERT);
        id(w, n);
        w.text(tag::DATA, "200");
        w.open(tag::ITEM);
        place(w, tag::TARGET, "Contacts");
        place(w, tag::SOURCE, STORE);
        w.close();
        w.close();
    });
    assert!(!s.session.running());
    said(&mut s, &begun);
    assert!(s.session.running());
    let ended = p.message(true, |w, n| {
        w.open(tag::ALERT);
        id(w, n);
        w.text(tag::DATA, "223");
        w.close();
    });
    said(&mut s, &ended);
    assert_eq!(s.session.stage, Stage::Ended);
    assert!(!s.session.running());
    assert_eq!(held(&s), [card("Bob", "200")]);
    // the next one begins anew
    p.put(1, &card("Ann", "100"));
    p.sync(&mut s, 200, 10);
    assert_eq!((s.session.stage, held(&s).len()), (Stage::Over, 2));
}

/// Entries are taken all or none, and one the service has already isn't put twice.
#[test]
fn entries_are_put_together() {
    let mut s = Service::default();
    let (ann, bob) = (card("Ann", "100"), card("Bob", "200"));
    let vcard = |c: &str| ("text/x-vcard; charset=utf-8", c.as_bytes().to_vec());
    let all = [vcard(&ann), vcard(&bob), vcard(&ann)];
    let refs: Vec<(&str, &[u8])> = all.iter().map(|(k, d)| (*k, d.as_slice())).collect();
    assert_eq!(s.put(&refs), Ok(2));
    assert_eq!(s.put(&refs), Ok(0));
    assert_eq!(
        s.put(&[("text/x-vcard", b"new".as_slice()), ("image/jpeg", b"a picture")]),
        Err(Unput::Kind)
    );
    let many: Vec<String> = (0..ITEMS_MAX).map(|k| card(&format!("{k}"), "1")).collect();
    let many: Vec<(&str, &[u8])> = many.iter().map(|c| ("text/x-vcard", c.as_bytes())).collect();
    assert_eq!(s.put(&many), Err(Unput::Full));
    assert_eq!(held(&s), [ann, bob]);
}

#[test]
fn what_is_said_of_a_service_has_no_entry_of_anybody() {
    let mut s = Service::default();
    assert_eq!(
        s.put(&[("text/x-vcard", b"BEGIN:VCARD\r\nN:Rowan;Alma\r\nEND:VCARD\r\n")]),
        Ok(1)
    );
    let said = format!("{s:?}");
    assert!(said.contains("octets: 38"), "{said}");
    assert!(!said.contains("Rowan") && !said.contains("82, 111, 119"), "{said}");
}
