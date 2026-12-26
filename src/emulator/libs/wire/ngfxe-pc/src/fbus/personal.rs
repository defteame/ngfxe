// SPDX-License-Identifier: MPL-2.0

//! A phone's personal data read over the cable into `ngfxe_media::personal`'s records: its contacts, its text messages,
//! its calendar with the to-do list and the notes, or its calls, one list a job.
//!
//! Reading changes nothing on the phone: an unread message stays unread and a missed call stays missed \[C:run, on 6220
//! 06.34, 6610i 04.40, 7250i 05.41, 3220 06.22 and 5140 03.17\].
//!
//! An older phone, such as the 8310, has another calendar and to-do list, with messages of their own ([`cal::older`]), and
//! leaves the newer ones unanswered. Which a phone has is found out by asking it; all else is read the same way.
//!
//! A phone answers for its own memory some two seconds after its start, and for its SIM card's contacts and messages, each
//! by itself, up to eight seconds later \[C:run\]. A read that waits for the card ends at once while they are not there
//! ([`read`]), so that the cable is free until it is asked for again.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::time::Duration;

use serde::Serialize;

use ngfxe_media::personal::{Calendar, Call, CallList, Contact, Keeper, NoSim, Personal, TextMessage};
use ngfxe_phonet::cal::older;
use ngfxe_phonet::pbk::{Found, Memory};
use ngfxe_phonet::security::{self, CardState};
use ngfxe_phonet::{cal, fs, pbk, sms};

use super::files::{self, At, FileRead, FileRef};
use super::link::REQUEST_TIMEOUT;
use super::{Error, Link, Message};

/// A contact's picture larger than this is left out: the phones' own are a few kilobytes, and the cable moves some six a
/// second.
const PICTURE_MAX: usize = 200_000;

/// How many entries in a row may go unanswered, or come in no known form, before the phone is taken to have stopped.
const LOST_MAX: u32 = 3;

/// How long the calendar's first list may go unanswered before the phone is asked whether it has an older one.
const OTHER_CALENDAR: Duration = Duration::from_secs(2);

/// One of a phone's lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum List {
    /// The contacts, the phone's and the SIM card's.
    Contacts,
    /// The text messages in every folder.
    Messages,
    /// The calendar, the to-do list and the notes.
    Calendar,
    /// The missed, received and dialled calls.
    Calls,
}

impl List {
    /// Every list, in the order a person's export reads them.
    pub const ALL: [List; 4] = [List::Contacts, List::Messages, List::Calendar, List::Calls];

    /// What it holds, for the log.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            List::Contacts => "contacts",
            List::Messages => "text messages",
            List::Calendar => "calendar, to-do list and notes",
            List::Calls => "calls",
        }
    }
}

/// What a read found.
#[derive(Clone, Default, PartialEq, Eq, Serialize)]
pub struct PersonalRead {
    /// The list that was asked for.
    pub found: Personal,
    /// Why what the SIM card keeps of the list is not in it; `None` where it is, or the card keeps none. What the phone
    /// itself holds was read.
    pub no_sim: Option<NoSim>,
    /// Entries the phone holds that could not be read.
    pub lost: u32,
}

impl fmt::Debug for PersonalRead {
    /// How many of each, never what they say: the jobs' outcomes go to the phone's log.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut d = f.debug_struct("PersonalRead");
        if let Some(c) = &self.found.contacts {
            d.field("contacts", &c.len());
        }
        if let Some(m) = &self.found.messages {
            d.field("messages", &m.len());
        }
        if let Some(c) = &self.found.calendar {
            d.field("events", &c.events.len());
            d.field("todos", &c.todos.len());
            d.field("notes", &c.notes.len());
        }
        if let Some(c) = &self.found.calls {
            d.field("calls", &c.len());
        }
        d.field("no_sim", &self.no_sim).field("lost", &self.lost).finish()
    }
}

/// Reads `list`. `wait`: there is a SIM card in the phone, and while the phone has not got to its contacts or messages the
/// read ends at once with `None`, to be asked for again; else the list is read without them.
///
/// # Errors
///
/// [`Error::NoAnswer`] when the phone did not answer, or stopped answering; what was read until then is dropped.
/// [`Error::NotServed`] when it refuses the whole list: it gives it to no PC, or has not started so far.
pub async fn read(link: &mut Link, list: List, wait: bool) -> Result<Option<PersonalRead>, Error> {
    let mut r = Reading {
        link,
        done: 0,
        total: 0,
        row: 0,
        out: PersonalRead::default(),
    };
    if !r.card(list, wait).await? {
        return Ok(None);
    }
    match list {
        List::Contacts => r.contacts().await?,
        List::Messages => r.messages().await?,
        List::Calendar => r.calendar().await?,
        List::Calls => r.calls().await?,
    }
    Ok(Some(r.out))
}

/// The answer that says which calendar a phone has.
enum First {
    /// [`cal`]'s: the first list of its entries.
    Newer(Message),
    /// [`cal::older`]'s: the first list of its to-dos.
    Older(Message),
}

/// A read under way.
struct Reading<'l> {
    link: &'l mut Link,
    /// Entries read, of the ones the phone holds.
    done: u64,
    total: u64,
    /// Entries lost in a row.
    row: u32,
    out: PersonalRead,
}

impl Reading<'_> {
    /// The phone's answer to `payload`, sent again once: an event of the phone's may fall between.
    async fn ask(&mut self, typ: u8, payload: &[u8], ids: &[u8]) -> Result<Message, Error> {
        match self.link.request(typ, payload, None, Some(ids)).await {
            Err(Error::NoAnswer(_)) => self.link.request(typ, payload, None, Some(ids)).await,
            r => r,
        }
    }

    /// One entry more, read.
    fn read(&mut self) {
        self.row = 0;
        self.step();
    }

    /// An entry that could not be read: passed over, unless the ones before it could not either.
    fn lost(&mut self, why: Error) -> Result<(), Error> {
        self.row += 1;
        self.out.lost += 1;
        self.step();
        if self.row >= LOST_MAX { Err(why) } else { Ok(()) }
    }

    fn step(&mut self) {
        self.done += 1;
        self.link.io().counted(self.done.min(self.total), self.total);
    }

    /// Whether `list` is to be read now: what the SIM card keeps of it is there, or will not be, and why is known. While it
    /// may still come, only where the read does not `wait` for it. What the phone gives to no PC never comes, and how its
    /// card is it does not say either.
    ///
    /// # Errors
    ///
    /// [`Error::NotServed`]: the phone gives a PC no messages at all, or none yet.
    async fn card(&mut self, list: List, wait: bool) -> Result<bool, Error> {
        let there = match list {
            List::Contacts => {
                let held = self.held(Memory::Sim).await?;
                if held.not_given {
                    self.out.no_sim = Some(NoSim::NotGiven);
                    return Ok(true);
                }
                held.there
            }
            List::Messages => {
                let m = self
                    .ask(sms::PN_SMS, &sms::status(), &[sms::STATUS + 1, fs::REFUSED])
                    .await?;
                if m.msgid() == Some(fs::REFUSED) {
                    return Err(not_served("messages"));
                }
                sms::sim_there(&m.payload)
            }
            List::Calendar | List::Calls => true,
        };
        if there {
            return Ok(true);
        }
        let ids = [security::STATE + 1, fs::REFUSED];
        let state = match self.ask(security::PN_SECURITY, &security::state(), &ids).await {
            Ok(m) => security::state_answer(&m.payload),
            Err(Error::NoAnswer(_)) => None,
            Err(e) => return Err(e),
        };
        self.out.no_sim = Some(match state {
            Some(CardState::Pin) => NoSim::Pin,
            Some(CardState::NoCard) => NoSim::Out,
            _ => NoSim::Unread,
        });
        Ok(!wait || state == Some(CardState::Pin))
    }

    /// How many entries there are to read.
    fn of(&mut self, total: u64) {
        self.total = total;
        self.link.io().counted(0, total);
    }

    /// How much `memory` holds.
    async fn held(&mut self, memory: Memory) -> Result<pbk::Status, Error> {
        let m = self
            .ask(pbk::PN_PHONEBOOK, &pbk::status(memory), &[pbk::STATUS + 1])
            .await?;
        pbk::status_answer(&m.payload).ok_or_else(|| cut("a memory's size"))
    }

    /// The entry at `location` of `memory`.
    async fn entry(&mut self, memory: Memory, location: u16) -> Result<Found, Error> {
        let m = self
            .ask(pbk::PN_PHONEBOOK, &pbk::read(memory, location), &[pbk::READ + 1])
            .await?;
        pbk::entry(&m.payload).ok_or_else(|| cut("an entry"))
    }

    async fn contacts(&mut self) -> Result<(), Error> {
        let groups = self.groups().await?;
        let phone = self.held(Memory::Phone).await?;
        let sim = self.held(Memory::Sim).await?;
        self.of(u64::from(phone.used) + u64::from(sim.used));
        let mut out: Vec<Contact> = Vec::new();
        let mut pictures: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
        for (keeper, memory, held) in [(Keeper::Phone, Memory::Phone, phone), (Keeper::Sim, Memory::Sim, sim)] {
            // the entries lie anywhere among the places: the count says when the last was found
            let mut left = held.used;
            for location in 1..=held.size {
                if left == 0 {
                    break;
                }
                match self.entry(memory, location).await {
                    Ok(Found::Entry(e)) => {
                        left -= 1;
                        let picture = e.picture;
                        let mut c = e.contact(keeper, location, &groups);
                        if let Some(id) = picture {
                            c.picture = match pictures.get(&id) {
                                Some(p) => p.clone(),
                                None => self.picture(id).await?,
                            };
                            pictures.insert(id, c.picture.clone());
                        }
                        out.push(c);
                        self.read();
                    }
                    Ok(Found::Empty) => {}
                    Ok(Found::PastEnd) => break,
                    Ok(Found::Refused(cause)) => {
                        left -= 1;
                        self.lost(Error::NoAnswer(format!(
                            "the phone refuses its contacts (cause {cause:#04x})"
                        )))?;
                    }
                    Err(e) => {
                        left -= 1;
                        self.lost(e)?;
                    }
                }
            }
        }
        self.out.found.contacts = Some(out);
        Ok(())
    }

    /// The caller groups' names: the phone's own where a person gave one.
    async fn groups(&mut self) -> Result<Vec<String>, Error> {
        let held = self.held(Memory::Groups).await?;
        let mut out = Vec::new();
        for g in 1..=held.size.min(20) {
            let own = match self.entry(Memory::Groups, g).await {
                Ok(Found::Entry(e)) => e.name,
                _ => String::new(),
            };
            let first = pbk::GROUPS.get(usize::from(g) - 1).copied().unwrap_or_default();
            out.push(if own.is_empty() { String::from(first) } else { own });
        }
        Ok(out)
    }

    /// A contact's picture, the file `id`; empty where it is not there, or too large.
    async fn picture(&mut self, id: u32) -> Result<Vec<u8>, Error> {
        let m = self
            .ask(fs::PN_FILE, &fs::details(id), &[fs::DETAILS + 1, fs::REFUSED])
            .await?;
        let Some(fs::Answer::Details {
            result: 1,
            name,
            fs_type,
            size,
            time,
            parent,
            ..
        }) = fs::answer(&m.payload)
        else {
            return Ok(Vec::new());
        };
        let file = FileRef {
            at: At::Id(id),
            name,
            parent: Some(parent),
            store_type: Some(fs_type),
            size: Some(size),
            time,
            crc: None,
            holds: Vec::new(),
        };
        Ok(match files::read_told(self.link, &file, PICTURE_MAX, false).await? {
            FileRead::Whole(b) => b,
            _ => Vec::new(),
        })
    }

    async fn messages(&mut self) -> Result<(), Error> {
        let m = self.ask(sms::PN_SMS, &sms::folders(), &[sms::FOLDERS + 1]).await?;
        let folders = sms::folders_answer(&m.payload).ok_or_else(|| cut("the folders"))?;
        let mut places = Vec::new();
        for (k, f) in folders.iter().enumerate() {
            for keeper in [Keeper::Sim, Keeper::Phone] {
                let m = self
                    .ask(sms::PN_SMS, &sms::list(keeper, f.id), &[sms::LIST + 1, 0x0B])
                    .await?;
                let l = sms::list_answer(&m.payload).ok_or_else(|| cut("a folder's messages"))?;
                places.extend(l.into_iter().map(|at| (k, keeper, at)));
            }
        }
        self.of(places.len() as u64);
        let mut out: Vec<TextMessage> = Vec::new();
        for (k, keeper, at) in places {
            let Some(f) = folders.get(k) else { continue };
            let got = self
                .ask(sms::PN_SMS, &sms::read(keeper, f.id, at), &[sms::READ + 1])
                .await
                .and_then(|m| sms::message(&m.payload, f).ok_or_else(|| cut("a message")));
            match got {
                Ok(m) => {
                    out.push(m);
                    self.read();
                }
                Err(e) => self.lost(e)?,
            }
        }
        self.out.found.messages = Some(out);
        Ok(())
    }

    /// The calendar's first list, by which calendar the phone has. A phone leaves a message it does not know unanswered, so
    /// one that has said nothing for a while is asked for an older phone's to-do list too. Only an older phone answers
    /// that; the older calendar's own list is no such sign, a newer phone answers it as well \[C:run, on the five models
    /// above and 3100 06.31\].
    async fn first_list(&mut self) -> Result<First, Error> {
        let newer = cal::list(cal::Kind::ALL[0], 0);
        let ids = [cal::LIST + 1, fs::REFUSED];
        let first = self
            .link
            .request_within(cal::PN_CALENDAR, &newer, None, Some(&ids), OTHER_CALENDAR)
            .await;
        if !matches!(first, Err(Error::NoAnswer(_))) {
            return first.map(First::Newer);
        }
        self.link.send(older::PN_TODO, &older::todos(None));
        let told = move |m: &Message| {
            let of = |typ: u8, ids: &[u8]| m.typ == typ && m.msgid().is_some_and(|id| ids.contains(&id));
            of(cal::PN_CALENDAR, &ids) || of(older::PN_TODO, &[older::TODO_LIST + 1])
        };
        match self.link.wait(told, REQUEST_TIMEOUT - OTHER_CALENDAR).await {
            Some(m) if m.typ == older::PN_TODO => Ok(First::Older(m)),
            Some(m) => Ok(First::Newer(m)),
            // busy, or gone: once more, as with any other request
            None => {
                let m = self.link.request(cal::PN_CALENDAR, &newer, None, Some(&ids)).await?;
                Ok(First::Newer(m))
            }
        }
    }

    async fn calendar(&mut self) -> Result<(), Error> {
        let mut first = match self.first_list().await? {
            First::Newer(m) => Some(m),
            First::Older(m) => return self.older_calendar(m).await,
        };
        let mut ids: Vec<u32> = Vec::new();
        for kind in cal::Kind::ALL {
            let from = ids.len();
            loop {
                let after = ids.get(from..).and_then(|of| of.last()).copied().unwrap_or(0);
                let m = match first.take() {
                    Some(m) => m,
                    None => {
                        self.ask(cal::PN_CALENDAR, &cal::list(kind, after), &[cal::LIST + 1, fs::REFUSED])
                            .await?
                    }
                };
                // a phone without notes, or without a to-do list, refuses those alone; an older one refuses its events until
                // it has started, and leaves the rest unanswered from then on
                if kind == cal::Kind::Event && m.msgid() == Some(fs::REFUSED) {
                    return Err(not_served("calendar"));
                }
                let more = cal::list_answer(&m.payload).unwrap_or_default();
                // a phone that gives the same numbers again has no more
                let new: Vec<u32> = more.into_iter().filter(|id| !ids.contains(id)).collect();
                let full = new.len() >= cal::PER_LIST;
                ids.extend(new);
                if !full {
                    break;
                }
            }
        }
        self.of(ids.len() as u64);
        let mut out = Calendar::default();
        for id in ids {
            let got = self
                .ask(cal::PN_CALENDAR, &cal::read(id), &[cal::READ + 1])
                .await
                .and_then(|m| cal::entry(&m.payload).ok_or_else(|| cut("a calendar entry")));
            match got {
                Ok(e) => {
                    match e {
                        cal::Entry::Event(e) => out.events.push(e),
                        cal::Entry::Todo(t) => out.todos.push(t),
                        cal::Entry::Note(n) => out.notes.push(n),
                    }
                    self.read();
                }
                Err(e) => self.lost(e)?,
            }
        }
        self.out.found.calendar = Some(out);
        Ok(())
    }

    /// An older phone's calendar and to-do list; `m` answers the to-do list's first request.
    async fn older_calendar(&mut self, mut m: Message) -> Result<(), Error> {
        let mut ids: Vec<u32> = Vec::new();
        while listed(
            &mut ids,
            older::todos_answer(&m.payload).ok_or_else(|| cut("the to-do list"))?,
        ) {
            let next = older::todos(ids.last().copied());
            m = self.ask(older::PN_TODO, &next, &[older::TODO_LIST + 1]).await?;
        }
        let mut places: Vec<u16> = Vec::new();
        loop {
            let next = older::list(places.last().copied());
            let m = self.ask(cal::PN_CALENDAR, &next, &[older::LIST + 1]).await?;
            let more = older::list_answer(&m.payload).ok_or_else(|| cut("the calendar's list"))?;
            if !listed(&mut places, more) {
                break;
            }
        }
        self.of(places.len() as u64 + ids.len() as u64);
        let mut out = Calendar::default();
        for place in places {
            let got = self
                .ask(cal::PN_CALENDAR, &older::read(place), &[older::READ + 1])
                .await
                .and_then(|m| older::event(&m.payload).ok_or_else(|| cut("a calendar entry")));
            self.keep(got, &mut out.events)?;
        }
        for id in ids {
            let got = self
                .ask(older::PN_TODO, &older::read_todo(id), &[older::TODO_READ + 1])
                .await
                .and_then(|m| older::todo(&m.payload).ok_or_else(|| cut("a to-do")));
            self.keep(got, &mut out.todos)?;
        }
        self.out.found.calendar = Some(out);
        Ok(())
    }

    /// An entry that was read, kept in `to`, or one that could not be ([`Reading::lost`]).
    fn keep<T>(&mut self, got: Result<T, Error>, to: &mut Vec<T>) -> Result<(), Error> {
        let entry = match got {
            Ok(e) => e,
            Err(e) => return self.lost(e),
        };
        to.push(entry);
        self.read();
        Ok(())
    }

    async fn calls(&mut self) -> Result<(), Error> {
        let lists = [CallList::Missed, CallList::Received, CallList::Dialled];
        let mut held = [0u16; 3];
        for (h, list) in held.iter_mut().zip(lists) {
            *h = self.held(Memory::of_calls(list)).await?.used;
        }
        self.of(held.iter().map(|h| u64::from(*h)).sum());
        let mut out: Vec<Call> = Vec::new();
        for (n, list) in held.into_iter().zip(lists) {
            for location in 1..=n {
                match self.entry(Memory::of_calls(list), location).await {
                    Ok(Found::Entry(e)) => {
                        out.push(e.call(list, location));
                        self.read();
                    }
                    // the 1100, the 2300 and the 1600 count their calls and give a PC none of them
                    Ok(Found::Refused(_)) => {
                        self.out.lost += 1;
                        self.step();
                    }
                    Ok(_) => {}
                    Err(e) => self.lost(e)?,
                }
            }
        }
        self.out.found.calls = Some(out);
        Ok(())
    }
}

/// Adds the entries of an older phone's list to `to`; whether it holds more, to be asked for after the last of them.
fn listed<T: PartialEq>(to: &mut Vec<T>, more: older::Listed<T>) -> bool {
    let had = to.len();
    for n in more.numbers {
        if !to.contains(&n) {
            to.push(n);
        }
    }
    to.len() > had && to.len() < usize::from(more.held)
}

/// The phone refuses its `what`: the 1600 its messages and, as the 1100 and the 2300, its calendar, always; any phone until
/// it has started so far.
fn not_served(what: &str) -> Error {
    Error::NotServed(format!("the phone gives a PC no {what}"))
}

/// An answer that ends before what it must hold.
fn cut(what: &str) -> Error {
    Error::Malformed(format!("{what}: the answer is cut short"))
}
