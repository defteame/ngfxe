// SPDX-License-Identifier: MPL-2.0

//! What a person takes off a phone, over the cable, against a scripted phone that holds invented people and files:
//!
//! - each of its lists read whole, wherever its entries lie, with the count as it goes; what cannot be read is passed over
//!   and counted; a phone that stops answering ends the job;
//! - an unread message is asked for with the byte that leaves it unread;
//! - the log says how many, never what or who;
//! - a file is read, and deleted, only while it is the file that was chosen, and a folder only with all that was in it.

#[path = "support/phone.rs"]
mod phone;
#[path = "support/updates.rs"]
mod updates;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use ngfxe_media::personal::{Keeper, MessageKind, When};
use ngfxe_pc::fbus::files::{At, Deleted, FileDone, FileRead, FileRef, SUMMED_AT_MOST};
use ngfxe_pc::fbus::personal::{List, PersonalRead};
use ngfxe_pc::job::JobError;
use ngfxe_pc::virtual_pc::line;
use ngfxe_pc::{Job, Outcome, Pc, Transport, Update};
use ngfxe_phonet::{cal, fs};
use phone::{Phone, run_fbus};
use updates::finished;

fn ucs2(t: &str) -> Vec<u8> {
    t.encode_utf16().flat_map(u16::to_be_bytes).collect()
}

/// A file the scripted phone holds.
#[derive(Clone)]
struct Held {
    name: &'static str,
    data: Vec<u8>,
    time: [u8; 8],
    /// The folder it is in.
    parent: u32,
}

/// The folder the pictures are in.
const PICTURES: u32 = 0x0001_0006;

/// What the scripted phone holds.
#[derive(Default)]
struct Store {
    /// Phonebook entries by memory and location: their blocks.
    book: BTreeMap<(u8, u16), Vec<u8>>,
    /// Messages by memory, folder and location, whole from byte 14.
    messages: BTreeMap<(u8, u8, u16), Vec<u8>>,
    /// Calendar entries by number: the kind and the text.
    calendar: BTreeMap<u32, (u8, &'static str)>,
    files: BTreeMap<u32, Held>,
    /// The folders that can be deleted, by name.
    folders: BTreeMap<u32, &'static str>,
    /// The phone does not delete this one, and answers this code for why.
    keeps: Option<(u32, u8)>,
    /// The SIM card cannot be read, and the phone answers this code for why.
    no_sim: Option<u8>,
    /// It gives a PC its own contacts alone, and says how many calls there are.
    not_given: bool,
    /// An older phone that has not started so far: it refuses its events and leaves the calendar's other lists unanswered.
    older_starting: bool,
    /// Entries (memory, location) that get no answer.
    silent: Vec<(u8, u16)>,
    /// The files the phone was asked to sum.
    summed: usize,
}

fn block(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut b = vec![kind, 0, 0, 0, 1];
    b.extend_from_slice(data);
    b.resize(b.len().next_multiple_of(4), 0);
    b[3] = b.len() as u8;
    b
}

fn name(t: &str) -> Vec<u8> {
    let w = ucs2(t);
    block(0x07, &[&[w.len() as u8][..], &w].concat())
}

fn number(t: &str) -> Vec<u8> {
    let w = ucs2(t);
    block(0x0B, &[&[3, 0, 0, 0, w.len() as u8][..], &w].concat())
}

impl Store {
    fn answer(&mut self, typ: u8, p: &[u8]) -> Option<Vec<(u8, Vec<u8>)>> {
        let a = match typ {
            0x13 | 0x14 if self.not_given => vec![1, 0, 0, fs::REFUSED, 1, p[3], 0, 0, 0, 0],
            0x13 if self.older_starting && p[10] != cal::Kind::Event.code() => return None,
            0x13 if self.older_starting => vec![1, 0, 0, fs::REFUSED, 1, p[3], 0, 0, 0, 0],
            0x03 => self.phonebook(p)?,
            0x14 => self.sms(p),
            0x13 => self.calendar(p),
            0x6D => self.file(p),
            0x08 => vec![1, 0x5C, 0, 0x12, self.no_sim.unwrap_or(0x05), 0x63, 0, 0],
            _ => return Some(Vec::new()),
        };
        Some(vec![(typ, a)])
    }

    fn phonebook(&mut self, p: &[u8]) -> Option<Vec<u8>> {
        let mut a = vec![1, 0x57, 0, p[3] + 1, 0];
        if p[3] == 0x03 {
            let mem = p[5];
            let used = self.book.keys().filter(|(m, _)| *m == mem).count() as u8;
            a.extend([mem, 0, 0, 0, 0, 0, 0, 0, 1]);
            a.extend(match mem {
                6 if self.not_given => vec![0x0F, 0, 0, 8, 0x3D, 0, 0, 0],
                6 if self.no_sim.is_some() => vec![0x0F, 0, 0, 8, 0x27, 0, 0, 0],
                1..=3 => vec![2, 0, 0, 12, mem, used, used, used, 20, 0, 0, 0],
                0x10 => vec![0x10, 0, 0, 12, 0, 5, 0, 5, 0, 0, 0, 0],
                _ => vec![0x10, 0, 0, 12, 0, 40, 0, used, 0, 0, 0, 0],
            });
            return Some(a);
        }
        let at = (p[9], u16::from_be_bytes([p[14], p[15]]));
        if self.silent.contains(&at) {
            return None;
        }
        match self.book.get(&at) {
            Some(_) if self.not_given && at.0 <= 3 => a.extend([1, 0x0F, 0, 0, 8, 0x3D, 0, 0, 0]),
            Some(b) => {
                a.extend([1, 1, 0, 0, 0x10]);
                a.resize(22, 0);
                a.extend(b);
            }
            None => a.extend([1, 0x0F, 0, 0, 8, 0x33, 0, 0, 0]),
        }
        Some(a)
    }

    fn sms(&mut self, p: &[u8]) -> Vec<u8> {
        let mut a = vec![1, 0x63, 0, p[3] + 1, 0];
        match p[3] {
            0x08 if self.no_sim.is_some() => a[4] = 0x0F,
            0x08 => a.push(8),
            0x12 => {
                a.push(2);
                for (id, n) in [(2u8, "Inbox"), (5, "Templates")] {
                    let mut b = vec![1, 0x58, id, n.len() as u8];
                    b.extend(ucs2(n));
                    b.resize(0x58, 0);
                    a.extend(b);
                }
            }
            0x0C => {
                let of = self.messages.keys().filter(|k| (k.0, k.1) == (p[4], p[5]));
                let places: Vec<u16> = of.map(|k| k.2).collect();
                a.extend([0, 0, places.len() as u8]);
                a.extend(places.iter().flat_map(|l| l.to_be_bytes()));
                a.resize(818, 0);
            }
            _ => {
                assert_eq!(p[8..], [0, 0], "an unread message is left unread");
                let at = (p[4], p[5], u16::from_be_bytes([p[6], p[7]]));
                a.extend([3, at.0, at.1, p[6], p[7], 0, 0, 0, 1]);
                a.extend(&self.messages[&at]);
            }
        }
        a
    }

    fn calendar(&mut self, p: &[u8]) -> Vec<u8> {
        let id = u32::from_be_bytes([p[6], p[7], p[8], p[9]]);
        if p[3] == 0x9E {
            let of = self.calendar.iter().filter(|(_, (k, _))| *k == p[10]);
            let after: Vec<u32> = of
                .map(|(id, _)| *id)
                .skip_while(|x| id != 0 && *x <= id)
                .take(50)
                .collect();
            let mut a = vec![1, 0x56, 0, 0x9F, after.len() as u8, 7, 0, 0, 0, 0];
            a.extend(after.iter().flat_map(|x| x.to_be_bytes()));
            return a;
        }
        let (kind, text) = self.calendar[&id];
        let mut a = vec![0u8; 54];
        a[..4].copy_from_slice(&[1, 0x56, 0, 0x7E]);
        a[5] = kind;
        a[10..14].copy_from_slice(&id.to_be_bytes());
        a[14..18].fill(0xFF);
        a[27] = 1;
        a[28..34].copy_from_slice(&[7, 0xEA, 12, 8, 10, 0]);
        a[51] = text.len() as u8;
        a.extend(ucs2(text));
        a
    }

    fn file(&mut self, p: &[u8]) -> Vec<u8> {
        let id = u32::from_be_bytes([p[6], p[7], p[8], p[9]]);
        let mut a = vec![1, 0x40, 0, p[3] + 1, 1, 0];
        if p[3] == fs::REMOVE
            && let Some((_, code)) = self.keeps.filter(|(kept, _)| *kept == id)
        {
            a[4] = code;
            return a;
        }
        if let Some(name) = self.folders.get(&id) {
            let inside: Vec<u32> = self
                .files
                .iter()
                .filter(|(_, f)| f.parent == id)
                .map(|f| *f.0)
                .collect();
            match p[3] {
                fs::DETAILS => {
                    a.extend([0; 4]);
                    a.extend(fs::object(name, 0, fs::FOLDER, 0x0001_000E, None));
                    a.extend([0, 0, 0, 8 + 4 * inside.len() as u8, 0, 0, 0, 3]);
                    a.extend(inside.iter().flat_map(|id| [0, 1, (id >> 8) as u8, *id as u8]));
                }
                // a folder goes only once it is empty
                _ if inside.is_empty() => {
                    self.folders.remove(&id);
                }
                _ => a[4] = 9,
            }
            return a;
        }
        let Some(f) = self.files.get(&id) else {
            a[4] = 4;
            return a;
        };
        match p[3] {
            fs::DETAILS => {
                a.extend([0; 4]);
                let mut o = fs::object(f.name, f.data.len() as u32, 0x0002_0001, f.parent, None);
                o[0xC8..0xD0].copy_from_slice(&f.time);
                a.extend(o);
            }
            fs::CRC => {
                a.extend(fs::fs_crc16(&f.data).to_be_bytes());
                self.summed += 1;
            }
            fs::READ => {
                let from = u32::from_be_bytes([p[10], p[11], p[12], p[13]]) as usize;
                let len = usize::from(u16::from_be_bytes([p[16], p[17]]));
                if from >= f.data.len() {
                    a[4] = fs::PAST_END;
                } else {
                    let piece = &f.data[from..(from + len).min(f.data.len())];
                    a.extend((piece.len() as u32).to_be_bytes());
                    a.extend(piece);
                }
            }
            _ => {
                self.files.remove(&id);
            }
        }
        a
    }
}

/// Runs `job` against a phone that holds `store`: the updates, the job's end, and the store after.
fn run(job: Job, store: Store) -> (Vec<Update>, Result<Outcome, JobError>, Rc<RefCell<Store>>) {
    let store = Rc::new(RefCell::new(store));
    let s = Rc::clone(&store);
    let mut phone = Phone::new(Box::new(move |typ, p, _| s.borrow_mut().answer(typ, p)));
    let mut pc = Pc::new(Transport::Fbus, Duration::ZERO, 7);
    let id = pc.push(job).unwrap();
    let ups = run_fbus(&mut pc, &mut phone, Duration::from_secs(600));
    let end = finished(&ups, id).clone();
    (ups, end, store)
}

const CONTACTS: Job = Job::ReadPersonal {
    list: List::Contacts,
    wait: false,
};

fn read(list: List, store: Store) -> (Vec<Update>, PersonalRead) {
    let (ups, end, _) = run(Job::ReadPersonal { list, wait: false }, store);
    match end {
        Ok(Outcome::Personal(r)) => (ups, r),
        e => panic!("{e:?}"),
    }
}

fn counts(ups: &[Update]) -> Vec<(u64, u64)> {
    ups.iter()
        .filter_map(|u| match u {
            Update::Counted { done, total, .. } => Some((*done, *total)),
            _ => None,
        })
        .collect()
}

/// Ada on the phone with a picture, Bob far behind her, Cy on the SIM card.
fn contacts() -> Store {
    let mut s = Store::default();
    let picture = block(0x33, &[0, 0, 0, 0, 1, 0, 0x2A]);
    let ada = [name("Ada Example"), number("+15550123"), block(0x1E, &[2]), picture].concat();
    s.book.insert((5, 1), ada);
    s.book.insert((5, 33), [name("Bob Sample"), number("5550199")].concat());
    s.book
        .insert((6, 4), [name("Cy Card      "), number("5550144")].concat());
    s.book.insert((0x10, 2), name("Choir"));
    s.files.insert(
        0x0001_002A,
        Held {
            name: "Ada.jpg",
            data: (0..9_000u32).map(|i| i as u8).collect(),
            time: [7, 0xEA, 12, 7, 10, 0, 0, 0],
            parent: PICTURES,
        },
    );
    s
}

#[test]
fn contacts_are_read_from_both_memories_with_their_group_and_picture() {
    let (ups, r) = read(List::Contacts, contacts());
    assert_eq!((r.no_sim, r.lost), (None, 0));
    let c = r.found.contacts.unwrap();
    let who: Vec<_> = c.iter().map(|c| (c.name.as_str(), c.keeper, c.location)).collect();
    assert_eq!(
        who,
        [
            ("Ada Example", Keeper::Phone, 1),
            ("Bob Sample", Keeper::Phone, 33),
            ("Cy Card", Keeper::Sim, 4)
        ]
    );
    assert_eq!((c[0].group.as_str(), c[0].picture.len()), ("Choir", 9_000));
    assert_eq!((c[1].group.as_str(), c[1].picture.len()), ("", 0));
    assert_eq!(counts(&ups), [(0, 3), (1, 3), (2, 3), (3, 3)]);
}

/// The card's contacts and messages are not there. Waited for, the read ends at once while the phone looks for the card or
/// has just taken it; one whose PIN is asked for will not come by itself. Not waited for, the rest is read, and why.
#[test]
fn a_card_that_is_not_there_yet_is_waited_for_and_then_said_why() {
    use ngfxe_media::personal::NoSim;
    for list in [List::Contacts, List::Messages] {
        for (code, why, comes) in [
            (0x07, NoSim::Unread, true),
            (0x05, NoSim::Unread, true),
            (0x16, NoSim::Out, true),
            (0x02, NoSim::Pin, false),
        ] {
            let store = || {
                let mut s = contacts();
                s.no_sim = Some(code);
                s.book.retain(|(m, _), _| *m != 6);
                s
            };
            let (ups, end, _) = run(Job::ReadPersonal { list, wait: true }, store());
            match end {
                Ok(Outcome::CardNotReady) => assert!(comes && counts(&ups).is_empty(), "{list:?} {code:#x}"),
                Ok(Outcome::Personal(r)) => assert!(!comes && r.no_sim == Some(why), "{list:?} {code:#x}: {r:?}"),
                e => panic!("{e:?}"),
            }
            let (_, r) = read(list, store());
            assert_eq!(r.no_sim, Some(why), "{list:?} {code:#x}");
            let n = r.found.contacts.map(|c| c.len());
            assert_eq!(n, (list == List::Contacts).then_some(2), "what the phone holds");
        }
    }
    // contacts of the card's that the phone gives to no PC are not waited for
    let mut s = contacts();
    s.not_given = true;
    s.book.retain(|(m, _), _| *m != 6);
    let wait = Job::ReadPersonal {
        list: List::Contacts,
        wait: true,
    };
    let (_, end, _) = run(wait, s);
    assert!(
        matches!(&end, Ok(Outcome::Personal(r)) if r.no_sim == Some(NoSim::NotGiven)
            && r.found.contacts.as_ref().is_some_and(|c| c.len() == 2)),
        "{end:?}"
    );
    // what the card keeps none of is read at once
    let mut s = contacts();
    s.no_sim = Some(0x07);
    let (_, end, _) = run(
        Job::ReadPersonal {
            list: List::Calls,
            wait: true,
        },
        s,
    );
    assert!(matches!(end, Ok(Outcome::Personal(r)) if r.no_sim.is_none()));
}

#[test]
fn messages_are_read_from_every_folder_and_left_unread() {
    let mut s = Store::default();
    let mut hello = vec![0, 0x40, 4, 0, 0, 0x62, 0x21, 0x70, 0x01, 0x23, 0, 0, 0, 0, 0, 2];
    hello.extend([0x82, 0x0C, 1, 6, 8, 0x91, 0x51, 0x55, 0x10, 0, 0, 0]);
    hello.extend([0x80, 0x0C, 5, 5, 0xC8, 0x32, 0x9B, 0xFD, 0x06, 0, 0, 0]);
    s.messages.insert((1, 2, 7), hello.clone());
    s.messages.insert((2, 2, 1), hello);
    let template = vec![2, 0x18, 1, 0, 0, 0, 0, 1, 0x80, 8, 2, 2, 0xC7, 0x37, 0, 0];
    s.messages.insert((2, 5, 1), template);
    // one of a kind that is not known
    s.messages.insert((2, 5, 2), vec![9; 20]);
    let (ups, r) = read(List::Messages, s);
    assert_eq!((r.no_sim, r.lost), (None, 1));
    let m = r.found.messages.unwrap();
    let got: Vec<_> = m
        .iter()
        .map(|m| (m.keeper, m.folder.as_str(), m.location, m.text.as_str(), m.unread))
        .collect();
    assert_eq!(
        got,
        [
            (Keeper::Sim, "Inbox", 7, "Hello", true),
            (Keeper::Phone, "Inbox", 1, "Hello", true),
            (Keeper::Phone, "Templates", 1, "Go", true)
        ]
    );
    assert_eq!(m[0].time, When::new(2026, 12, 7, 10, 32, 0));
    assert!(m[2].prebuilt && m[2].kind == MessageKind::Draft);
    assert_eq!(counts(&ups).last(), Some(&(4, 4)));
}

/// More entries than one answer lists, of three kinds.
#[test]
fn a_calendar_longer_than_one_answer_is_read_whole() {
    let mut s = Store::default();
    for id in 1..=120 {
        s.calendar.insert(id, (0, "Meeting"));
    }
    s.calendar.insert(130, (1, "Stamps"));
    s.calendar.insert(131, (2, "A note"));
    let (ups, r) = read(List::Calendar, s);
    let c = r.found.calendar.unwrap();
    assert_eq!((c.events.len(), c.todos.len(), c.notes.len()), (120, 1, 1));
    assert_eq!(counts(&ups).last(), Some(&(122, 122)));
}

/// A calendar that was read: what came of it, how far it was each time it said so, and what the phone was asked, each
/// message's type and what it asks for.
struct Calendar {
    read: PersonalRead,
    counted: Vec<(u64, u64)>,
    asked: Vec<(u8, u8)>,
}

impl Calendar {
    /// How often the phone was asked for this.
    fn times(&self, what: (u8, u8)) -> usize {
        self.asked.iter().filter(|a| **a == what).count()
    }
}

/// The calendar read from a phone that answers with `script`.
fn calendar_of(script: phone::Script_) -> Calendar {
    let mut phone = Phone::new(script);
    let mut pc = Pc::new(Transport::Fbus, Duration::ZERO, 7);
    let id = pc
        .push(Job::ReadPersonal {
            list: List::Calendar,
            wait: false,
        })
        .unwrap();
    let ups = run_fbus(&mut pc, &mut phone, Duration::from_secs(600));
    let asked = [0x13, 0x55].iter().flat_map(|typ| phone.sent(*typ));
    let asked = asked.map(|g| (g.typ, g.payload()[3])).collect();
    match finished(&ups, id).clone() {
        Ok(Outcome::Personal(read)) => Calendar {
            read,
            counted: counts(&ups),
            asked,
        },
        e => panic!("{e:?}"),
    }
}

/// An older phone's calendar: 60 meetings, 25 to an answer, one of them erased since; and five to-dos, two to an answer.
/// It leaves the newer messages unanswered.
#[test]
fn an_older_phone_s_calendar_is_read_by_its_own_messages() {
    let after = |all: Vec<u32>, last: u32, first: bool, fit: usize| -> Vec<u32> {
        let from = if first {
            0
        } else {
            all.iter().position(|n| *n == last).unwrap() + 1
        };
        all[from..].iter().take(fit).copied().collect()
    };
    let got = calendar_of(Box::new(move |typ, p, _| {
        let a = match (typ, p[3]) {
            (0x13, 0x3A) => {
                let last = u16::from_be_bytes([p[4], p[5]]);
                let n = after((1..=60).rev().collect(), u32::from(last), last == 0xFFFE, 25);
                let mut a = vec![1, 0x43, 0, 0x3B, 0, 60, n.len() as u8, 7];
                a.extend(n.iter().flat_map(|n| (*n as u16).to_be_bytes()));
                a
            }
            (0x13, 0x19) if p[5] == 33 => vec![1, 0x43, 0, 0x1A, 0, 0, 0x10, 1],
            (0x13, 0x19) => {
                let mut a = vec![1, 0x43, 0, 0x1A, p[4], p[5], 1, 0, 7, 0xD2, 12, 7, 10, 30];
                a.extend([0xFF, 0xFF, 0, 0, 4, 0]);
                a.extend(ucs2("Plan"));
                a
            }
            (0x55, 0x15) => {
                let last = u32::from_be_bytes([p[6], p[7], p[8], p[9]]);
                let n = after((0x8000_0000..=0x8000_0004).rev().collect(), last, p[4] == 1, 2);
                let mut a = vec![1, 0x47, 0, 0x16, 0, n.len() as u8, 0, 5, 0, 0];
                a.extend(n.iter().flat_map(|n| n.to_be_bytes()));
                a
            }
            (0x55, 0x03) => {
                let mut a = vec![1, 0x47, 0, 4, 1, 0, p[6], p[7], p[8], p[9], 5, 0, 0, 0];
                a.extend(ucs2("Eggs\0"));
                a
            }
            _ => return Some(Vec::new()),
        };
        Some(vec![(typ, a)])
    }));
    let c = got.read.found.calendar.as_ref().unwrap();
    let places: Vec<u32> = c.events.iter().map(|e| e.location).collect();
    assert_eq!(places, (1..=60).rev().filter(|n| *n != 33).collect::<Vec<u32>>());
    assert!(
        c.events
            .iter()
            .all(|e| e.text == "Plan" && e.start == When::new(2002, 12, 7, 10, 30, 0))
    );
    let todos: Vec<_> = c.todos.iter().map(|t| (t.location, t.text.as_str())).collect();
    assert_eq!(todos.len(), 5);
    assert_eq!(todos[0], (0x8000_0004, "Eggs"));
    assert_eq!((c.notes.len(), got.read.lost, got.read.no_sim), (0, 1, None));
    assert_eq!(got.counted.last(), Some(&(65, 65)));
    assert_eq!(
        (got.times((0x13, 0x9E)), got.times((0x13, 0x3A))),
        (1, 3),
        "the other calendar once, its own till the end"
    );
    assert_eq!((got.times((0x13, 0x7D)), got.times((0x55, 0x15))), (0, 3));
}

/// A phone too busy for the first request, which answers the older calendar's list as the newer phones do, and the older
/// to-do list not at all: its calendar is read all the same.
#[test]
fn a_busy_phone_s_calendar_is_not_taken_for_an_older_one() {
    let mut s = Store::default();
    s.calendar.insert(3, (0, "Meeting"));
    s.calendar.insert(4, (2, "A note"));
    let mut heard = false;
    let got = calendar_of(Box::new(move |typ, p, _| match (typ, p[3]) {
        (0x13, 0x9E) if !heard => {
            heard = true;
            Some(Vec::new())
        }
        (0x13, 0x3A) => Some(vec![(typ, vec![1, 0x56, 0, 0x3B, 0, 0, 0, 0])]),
        (0x55, _) => Some(Vec::new()),
        _ => s.answer(typ, p),
    }));
    let c = got.read.found.calendar.as_ref().unwrap();
    assert_eq!((c.events.len(), c.notes.len(), got.read.lost), (1, 1, 0));
    assert_eq!((got.times((0x13, 0x3A)), got.times((0x55, 0x15))), (0, 1));
    // the first list twice, and one for each other kind
    assert_eq!(got.times((0x13, 0x9E)), 4);
}

#[test]
fn calls_are_read_by_list() {
    let mut s = Store::default();
    let time = block(0x13, &[0, 7, 0xEA, 12, 7, 10, 32, 43]);
    s.book.insert((2, 1), [number("+15550111"), time].concat());
    s.book.insert((1, 1), number("5551234"));
    s.book.insert((1, 2), number("5551235"));
    let (_, r) = read(List::Calls, s);
    let c = r.found.calls.unwrap();
    let got: Vec<_> = c.iter().map(|c| (c.list.name(), c.number.as_str())).collect();
    assert_eq!(
        got,
        [("Missed", "+15550111"), ("Dialled", "5551234"), ("Dialled", "5551235")]
    );
    assert_eq!(c[0].time, When::new(2026, 12, 7, 10, 32, 43));
    // calls the phone gives to no PC are counted, however many
    let mut s = Store {
        not_given: true,
        ..Store::default()
    };
    s.book.extend((1..=5).map(|l| ((2, l), number("+15550111"))));
    let (_, r) = read(List::Calls, s);
    assert_eq!((r.lost, r.found.calls), (5, Some(Vec::new())));
}

/// Messages and a calendar the phone gives to no PC, or none yet, are neither waited for nor taken for empty.
#[test]
fn lists_a_phone_does_not_serve_end_the_read() {
    for list in [List::Messages, List::Calendar] {
        for wait in [true, false] {
            let s = Store {
                not_given: true,
                ..Store::default()
            };
            let (_, end, _) = run(Job::ReadPersonal { list, wait }, s);
            assert!(
                matches!(end, Err(JobError::Fbus(ngfxe_pc::fbus::Error::NotServed(_)))),
                "{list:?}: {end:?}"
            );
        }
    }
    let s = Store {
        older_starting: true,
        ..Store::default()
    };
    let list = List::Calendar;
    let (_, end, _) = run(Job::ReadPersonal { list, wait: true }, s);
    assert!(
        matches!(end, Err(JobError::Fbus(ngfxe_pc::fbus::Error::NotServed(_)))),
        "the other lists are not asked for: {end:?}"
    );
}

/// An entry that gets no answer is asked for again, then passed over and counted; three in a row end the job.
#[test]
fn a_phone_that_stops_answering_ends_the_read() {
    let mut s = contacts();
    s.silent.push((5, 1));
    let (_, r) = read(List::Contacts, s);
    assert_eq!((r.lost, r.found.contacts.unwrap().len()), (1, 2));
    let mut s = contacts();
    s.silent = (1..=3).map(|l| (5, l)).collect();
    for l in 2..=6 {
        s.book.insert((5, l), name("Someone"));
    }
    let (_, end, _) = run(CONTACTS, s);
    assert!(matches!(end, Err(JobError::Fbus(_))), "{end:?}");
}

/// The phone's log has the list and how many, never a name, a number or a word of a message.
#[test]
fn the_log_says_how_many_never_what() {
    let mut store = contacts();
    store.messages.insert(
        (2, 5, 1),
        vec![2, 0x18, 1, 0, 0, 0, 0, 1, 0x80, 8, 2, 2, 0xC7, 0x37, 0, 0],
    );
    let (ups, _, _) = run(CONTACTS, store);
    let log: Vec<String> = ups.iter().map(|u| line(7, Transport::Fbus, u)).collect();
    assert_eq!(log[0], "PC        step 7 FBUS job #1: read the phone's contacts");
    assert_eq!(log[1], "PC        step 7 FBUS job #1: 0 of 3");
    let end = "PC        step 7 FBUS job #1 done: Personal(PersonalRead { contacts: 3, no_sim: None, lost: 0 })";
    assert_eq!(log.last().map(String::as_str), Some(end));
    let log = log.join("\n");
    for secret in ["Ada", "Bob", "Cy", "Choir", "555", "jpg"] {
        assert!(!log.contains(secret), "{secret}: {log}");
    }
    let file = chosen(&contacts());
    let (ups, _, _) = run(Job::FsDelete(vec![file]), contacts());
    let log: Vec<String> = ups.iter().map(|u| line(7, Transport::Fbus, u)).collect();
    assert!(!log.join("\n").contains("Ada"), "{log:?}");
}

/// The phone's one file as it stands when a person chooses it.
fn chosen(s: &Store) -> FileRef {
    let (id, f) = s.files.iter().next().unwrap();
    FileRef {
        at: At::Id(*id),
        name: f.name.to_owned(),
        parent: Some(PICTURES),
        store_type: Some(0x0002_0001),
        size: Some(f.data.len() as u32),
        time: When::new(2026, 12, 7, 10, 0, 0),
        crc: Some(fs::fs_crc16(&f.data)),
        holds: Vec::new(),
    }
}

/// A phone gives a deleted file's number to the next one made: another file there is left alone, whatever tells them
/// apart.
#[test]
fn a_file_is_deleted_only_while_it_is_the_one_that_was_chosen() {
    let del = |f: FileRef, s: Store| {
        let (_, end, after) = run(Job::FsDelete(vec![f]), s);
        let left = after.borrow().files.len();
        match end {
            Ok(Outcome::Deleted(Deleted { files })) => (files[0], left),
            e => panic!("{e:?}"),
        }
    };
    let f = chosen(&contacts());
    assert_eq!(del(f.clone(), contacts()), (FileDone::Deleted, 0));
    let other = |change: fn(&mut Held)| {
        let mut s = contacts();
        change(s.files.get_mut(&0x0001_002A).unwrap());
        s
    };
    assert_eq!(del(f.clone(), other(|h| h.name = "New.jpg")), (FileDone::Changed, 1));
    assert_eq!(del(f.clone(), other(|h| h.data.push(0))), (FileDone::Changed, 1));
    assert_eq!(del(f.clone(), other(|h| h.time[6] = 1)), (FileDone::Changed, 1));
    // the same name, size and second: the bytes tell
    assert_eq!(del(f.clone(), other(|h| h.data[8_999] ^= 1)), (FileDone::Changed, 1));
    let mut moved = f.clone();
    moved.parent = Some(0x0001_0007);
    assert_eq!(del(moved, contacts()), (FileDone::Changed, 1));
    let mut gone = contacts();
    gone.files.clear();
    assert_eq!(del(f.clone(), gone), (FileDone::Gone, 0));

    // one that was empty has no checksum, and the entry of a photo records no size: it goes only while it is empty
    let empty = FileRef {
        size: None,
        time: None,
        crc: None,
        ..f
    };
    assert_eq!(del(empty.clone(), other(|h| h.data.clear())), (FileDone::Deleted, 0));
    assert_eq!(
        del(empty.clone(), contacts()),
        (FileDone::Changed, 1),
        "a photo took its place"
    );
    assert_eq!(del(empty, other(|h| h.data.truncate(1))), (FileDone::Changed, 1));
}

/// A file larger than the phone is asked to sum is known by its name, size and time: the phone sums a file in one go, and
/// its watchdog resets it when that takes too long. A smaller one is summed.
#[test]
fn a_large_file_is_deleted_by_its_name_size_and_time_never_summed() {
    let with = |n: u32, change: fn(&mut Held)| {
        let mut s = contacts();
        let h = s.files.get_mut(&0x0001_002A).unwrap();
        h.data = (0..n).map(|i| i as u8).collect();
        let f = chosen(&s);
        change(s.files.get_mut(&0x0001_002A).unwrap());
        let (_, end, after) = run(Job::FsDelete(vec![f]), s);
        let after = after.borrow();
        match end {
            Ok(Outcome::Deleted(Deleted { files })) => (files[0], after.files.len(), after.summed),
            e => panic!("{e:?}"),
        }
    };
    let large = SUMMED_AT_MOST + 1;
    assert_eq!(with(large, |_| {}), (FileDone::Deleted, 0, 0), "not summed");
    assert_eq!(
        with(large, |h| h.data[8_999] ^= 1),
        (FileDone::Deleted, 0, 0),
        "its bytes are not read"
    );
    assert_eq!(
        with(large, |h| h.data.push(0)),
        (FileDone::Changed, 1, 0),
        "another size"
    );
    assert_eq!(
        with(large, |h| h.time[6] = 1),
        (FileDone::Changed, 1, 0),
        "another time"
    );
    assert_eq!(with(SUMMED_AT_MOST, |_| {}), (FileDone::Deleted, 0, 1), "summed");
    assert_eq!(with(SUMMED_AT_MOST, |h| h.data[8_999] ^= 1), (FileDone::Changed, 1, 1));
}

/// A game's folder, with the three files it holds.
const GAME: u32 = 0x0001_0050;

/// A phone with a game, and the game as it was listed: its descriptor, its scores, its JAR.
fn game() -> (Store, FileRef) {
    let mut s = contacts();
    s.folders.insert(GAME, "Snake");
    let parts = [
        (0x51, "Snake.jar", 400),
        (0x52, "Snake.jad", 30),
        (0x53, "scores.rms", 9),
    ];
    for (id, name, len) in parts {
        s.files.insert(
            0x0001_0000 | id,
            Held {
                name,
                data: vec![id as u8; len],
                time: [7, 0xEA, 12, 7, 10, 0, 0, 0],
                parent: GAME,
            },
        );
    }
    let of = |id: u32| {
        let f = &s.files[&id];
        FileRef {
            at: At::Id(id),
            name: f.name.to_owned(),
            parent: Some(GAME),
            size: Some(f.data.len() as u32),
            crc: Some(fs::fs_crc16(&f.data)),
            ..chosen(&s)
        }
    };
    let folder = FileRef {
        at: At::Id(GAME),
        name: "Snake".to_owned(),
        parent: None,
        store_type: Some(fs::FOLDER),
        size: None,
        time: None,
        crc: None,
        holds: vec![of(0x0001_0052), of(0x0001_0053), of(0x0001_0051)],
    };
    (s, folder)
}

/// A folder goes with all that was in it when it was listed, or not at all: another file in it, or one of them changed,
/// and nothing is deleted.
#[test]
fn a_folder_is_deleted_whole_or_left_as_it_is() {
    let del = |change: fn(&mut Store)| {
        let (mut s, f) = game();
        change(&mut s);
        let (_, end, after) = run(Job::FsDelete(vec![f]), s);
        let after = after.borrow();
        let left: Vec<u32> = after
            .files
            .keys()
            .chain(after.folders.keys())
            .map(|id| id & 0xFF)
            .collect();
        match end {
            Ok(Outcome::Deleted(Deleted { files })) => (files[0], left),
            e => panic!("{e:?}"),
        }
    };
    let whole = vec![0x2A, 0x51, 0x52, 0x53, 0x50];
    assert_eq!(del(|_| ()), (FileDone::Deleted, vec![0x2A]));
    let scores = |s: &mut Store| s.files.get_mut(&0x0001_0053).unwrap().data.push(1);
    assert_eq!(del(scores), (FileDone::Changed, whole.clone()), "played since");
    let renamed = |s: &mut Store| *s.folders.get_mut(&GAME).unwrap() = "Golf";
    assert_eq!(
        del(renamed),
        (FileDone::Changed, whole.clone()),
        "another game's folder"
    );
    let one_more = |s: &mut Store| {
        let more = s.files[&0x0001_0053].clone();
        s.files.insert(0x0001_0054, more);
    };
    let mut with = whole.clone();
    with.insert(4, 0x54);
    assert_eq!(del(one_more), (FileDone::Changed, with), "a file that was not listed");
    let gone = |s: &mut Store| {
        s.files.retain(|_, f| f.parent != GAME);
        s.folders.clear();
    };
    assert_eq!(del(gone), (FileDone::Gone, vec![0x2A]));
    let a_file = |s: &mut Store| {
        let f = s.files[&0x0001_0053].clone();
        s.folders.clear();
        s.files.insert(GAME, f);
    };
    assert_eq!(del(a_file).0, FileDone::Changed, "a file has the folder's number");

    // the phone refuses one: the first, and nothing went; the last file, and a part did
    let first = |s: &mut Store| s.keeps = Some((0x0001_0052, 3));
    assert_eq!(del(first), (FileDone::Refused(3), whole));
    let last = |s: &mut Store| s.keeps = Some((0x0001_0051, 3));
    assert_eq!(del(last), (FileDone::Part(3), vec![0x2A, 0x51, 0x50]));
    // and a delete that got no further is finished by the next one, whatever was left of it
    let most = |s: &mut Store| s.files.retain(|id, _| ![0x0001_0052, 0x0001_0053].contains(id));
    assert_eq!(del(most), (FileDone::Deleted, vec![0x2A]));
    let all_but_the_folder = |s: &mut Store| s.files.retain(|_, f| f.parent != GAME);
    assert_eq!(del(all_but_the_folder), (FileDone::Deleted, vec![0x2A]));
}

#[test]
fn a_file_is_read_whole_and_only_the_one_that_was_chosen() {
    let get = |f: FileRef, limit, s: Store| match run(Job::FsRead { file: f, limit }, s).1 {
        Ok(Outcome::File(r)) => r,
        e => panic!("{e:?}"),
    };
    let f = chosen(&contacts());
    let want: Vec<u8> = (0..9_000u32).map(|i| i as u8).collect();
    assert_eq!(get(f.clone(), 10_000, contacts()), FileRead::Whole(want));
    assert_eq!(get(f.clone(), 5_000, contacts()), FileRead::TooLarge(8_000));
    let mut other = f.clone();
    other.name = "Else.jpg".to_owned();
    assert_eq!(get(other, 10_000, contacts()), FileRead::Changed);
    // a file whose length is a whole number of pieces ends with the phone's "past the end"
    let mut s = contacts();
    s.files.get_mut(&0x0001_002A).unwrap().data.truncate(8_000);
    let f = chosen(&s);
    assert!(matches!(get(f, 10_000, s), FileRead::Whole(b) if b.len() == 8_000));
}
