// SPDX-License-Identifier: MPL-2.0

//! Sessions of a phone with the service, in SyncML's own messages: a small phone keeps contacts, sends what changed
//! since its last anchor, takes what the service sends and answers it, as the Sync Protocol 1.1 has it.

use std::collections::BTreeMap;

use ngfxe_syncml::message::{self, Command, Message};
use ngfxe_syncml::tag;
use ngfxe_syncml::wbxml::{self, Writer};
use ngfxe_syncml::{ITEMS_MAX, Refused, Service, Stage, Told, Unput};

#[path = "session/phones.rs"]
mod phones;

/// The phone's side: its entries by its own ids, and what it remembers of the last session.
#[derive(Default)]
struct Phone {
    /// What it keeps: contacts (0), dates (1) or notes (2), as the service numbers them.
    keeps: usize,
    /// The link goes once it has the service's changes: neither side hears more of the session.
    cut: bool,
    /// It can't change an entry it has: 500, and the old one stays.
    fixed: bool,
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

const URL: &str = "http://sync.operator/";
const STORE: &str = "C:Contacts.cdb";

impl Phone {
    /// Its store: the service's address for it, its own, and the entries' type.
    fn store(&self) -> (&'static str, &'static str, &'static str) {
        match self.keeps {
            0 => ("./Contacts", STORE, "text/x-vcard"),
            1 => ("./Calendar", "C:Calendar", "text/x-vcalendar"),
            _ => ("./Notes", "/telecom/note.txt", "text/plain"),
        }
    }

    fn put(&mut self, id: u32, card: &str) {
        self.entries.insert(id, card.as_bytes().to_vec());
        self.dirty.push(id);
    }

    fn delete(&mut self, id: u32) {
        self.entries.remove(&id);
        self.gone.push(id);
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
        let next = format!("20261225T{:06}Z", self.session);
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
            self.entries.iter().map(|(k, v)| (*k, Some(v.clone()))).collect()
        } else if how == 205 || how == 204 {
            Vec::new()
        } else {
            let put = self
                .dirty
                .iter()
                .filter_map(|k| Some((*k, Some(self.entries.get(k)?.clone()))));
            put.chain(self.gone.iter().map(|k| (*k, None))).collect()
        };
        let mut a;
        loop {
            let rest = changes.split_off(each.min(changes.len()));
            let now = std::mem::replace(&mut changes, rest);
            let raw = self.message(changes.is_empty(), |w, n| {
                w.open(tag::SYNC);
                id(w, n);
                place(w, tag::TARGET, there);
                place(w, tag::SOURCE, here);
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
            for c in sent.iter().flat_map(|c| &c.commands) {
                let i = &c.items[0];
                let mut code = 201;
                match c.tag {
                    tag::ADD => {
                        let k = self.entries.keys().next_back().copied().unwrap_or(0) + 1;
                        self.entries.insert(k, i.data.clone());
                        ties.push((i.source.clone(), k));
                    }
                    tag::REPLACE if self.fixed => code = 500,
                    tag::REPLACE => {
                        self.entries.insert(i.target.parse().unwrap(), i.data.clone());
                    }
                    tag::DELETE => {
                        self.entries.remove(&i.target.parse().unwrap());
                    }
                    t => panic!("{t:?}"),
                }
                heard.push((c.id.clone(), code));
            }
            if self.cut {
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

/// A phone made anew, or taken back to an earlier state, names another last time: everything is compared, nothing is
/// doubled, and what it lost comes back.
#[test]
fn a_phone_that_lost_its_entries_gets_them_back() {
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
    assert_eq!(new.entries.len(), 2);
    assert_eq!(held(&s).len(), 2);
    assert_eq!(s.take_told(), told(0, 0, 0, 1));
}

/// The link goes in the middle, when the phone has the service's changes and the service hasn't heard so: the next
/// session compares everything, and nothing is doubled on either side. The same goes for a service taken back to what
/// it was before that session.
#[test]
fn a_session_cut_off_doubles_nothing() {
    for kept in [false, true] {
        let mut s = Service::default();
        let mut p = Phone::default();
        p.put(1, &card("Ann", "100"));
        p.sync(&mut s, 200, 10);
        s.take_told();
        put(&mut s, &card("Bob", "200"));
        p.put(7, &card("Cid", "300"));
        let mut before = s.clone();
        p.cut = true;
        assert_eq!(p.sync(&mut s, 200, 10).0, 200);
        assert!(s.session.running());
        assert_eq!(p.entries.len(), 3, "Bob has come");
        if kept {
            before.compare_all();
            s = before;
        }
        p.cut = false;
        assert_eq!(p.sync(&mut s, 200, 10).0, 201, "everything is compared");
        let all = [card("Ann", "100"), card("Bob", "200"), card("Cid", "300")];
        assert_eq!(held(&s), all);
        assert_eq!(p.entries.len(), 3);
        assert_eq!(s.take_told(), told(u32::from(kept), 0, 0, 0));
        // and from then on only what changed
        assert_eq!(p.sync(&mut s, 200, 10).0, 200);
        assert_eq!(s.take_told(), told(0, 0, 0, 0));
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
    p.cut = true;
    p.sync(&mut s, 200, 10);
    assert_eq!(p.entries.len(), 3, "Cid has come");
    // Bob and Cid in the phone's words, another number for Ann
    let words = [
        (1, "Weber;Ann;;;", "111"),
        (2, "B\u{f6}b;", "200"),
        (3, ";Cid;;;", "300"),
    ];
    for (id, name, tel) in words {
        p.put(id, &card(name, tel));
    }
    assert_eq!(p.sync(&mut s, 200, 10).0, 201);
    p.cut = false;
    assert_eq!(p.sync(&mut s, 200, 10).0, 201, "everything again");
    let mut all = words.map(|(_, name, tel)| card(name, tel));
    all.sort();
    assert_eq!(held(&s), all);
    assert_eq!(p.entries.len(), 3);
    assert_eq!(
        s.take_told(),
        told(0, 0, 0, 0),
        "Ann's number came with the session cut off"
    );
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

/// A contact put on both sides since they last met is one, with the numbers of both. What the phone has twice of its
/// own stays twice.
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
    assert_eq!(
        s.take_told(),
        told(1, 0, 0, 1),
        "the phone's second Ida, and Ann's number to it"
    );
    let ann = two("100", "500").replace("END:", "TEL:200\r\nEND:");
    let mut all = [
        card("Bob", "300"),
        card(";Ida;;;", "400"),
        card(";Ida;;;", "400"),
        ann.clone(),
    ];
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

/// The one-way kinds: the phone's replace the service's (203), the service's the phone's (205).
#[test]
fn one_side_can_replace_the_other() {
    let mut s = Service::default();
    let mut p = Phone::default();
    p.put(1, &card("Ann", "100"));
    put(&mut s, &card("Old", "1"));
    assert_eq!(p.sync(&mut s, 203, 10).0, 203);
    assert_eq!(held(&s), [card("Ann", "100")]);
    p.put(3, &card("Lost", "3"));
    assert_eq!(p.sync(&mut s, 205, 10).0, 205);
    assert_eq!(p.entries.len(), 1);
    assert_eq!(held(&s), [card("Ann", "100")]);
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
