// SPDX-License-Identifier: MPL-2.0

//! The 6230 and ngfxe's PC keep the same contacts, calendar and notes (`Job::Sync`, the PC's side of it
//! `ngfxe_syncml`), on 05.50's die, made by the factory. Needs `--features tiku` and `NGFXE_FIRMWARES`; a loud skip
//! without the firmware. All entries are made up here.
//!
//! The PC begins each time, over the USB cable; what a session did is held to what the phone lists of itself over the
//! same cable (`Job::ReadPersonal`):
//!
//! - *not now*: with its clock not set, and with the last session's result still on its screen, the phone takes none;
//! - *both ways*: two contacts, a meeting, a to-do and a note go to the phone, and a note written on it comes back;
//!   then a number changed and a to-do written with the phone's own keys come back in the session in which a contact
//!   deleted on the PC goes from the phone;
//! - *the cable pulled out* in the middle, early and late: the session after it brings what is missing and doubles
//!   nothing; a contact that was on its way and did not come goes when a person asks for it;
//! - *another PC*, an empty one, takes all the phone has, and then loses the contact deleted on the phone;
//! - *infrared* carries the same.
//!
//! The session's log, played on a phone of its own, gives the same records and the same machine. No firmware byte is kept.

use std::path::Path;
use std::time::Duration;

use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{PlugAction, PlugAt};
use ngfxe_hostlink::frontend::guest_of;
use ngfxe_hostlink::virtual_pc::{Job, Outcome, Transport, Update};
use ngfxe_pc::fbus::personal::List;
use ngfxe_pc::fbus::seq::{Script, Step};
use ngfxe_pc::sync::Synced;
use ngfxe_phonet::isi;
use ngfxe_syncml::Service;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::fail;
use ngfxe_tests::session::{self, Linked};
use ngfxe_tests::tiku::{self, AT_REST};

/// A second of the phone's time in steps.
const SECOND: u64 = 26_000_000;
/// How long a job looks for the phone.
const LOOK: Duration = Duration::from_secs(30);
/// The longest a job is waited for.
const LONGEST: Duration = Duration::from_secs(300);

const CARD: &str = "text/x-vcard";
const CALENDAR: &str = "text/x-vcalendar";
const ANN: &str =
    "BEGIN:VCARD\r\nVERSION:2.1\r\nN:Sample;Ann\r\nTEL;HOME:5550100\r\nEMAIL:ann@example.com\r\nEND:VCARD\r\n";
const BOB: &str = "BEGIN:VCARD\r\nVERSION:2.1\r\nN:Tester;Bob\r\nTEL;CELL:5550200\r\nEND:VCARD\r\n";
const CARL: &str = "BEGIN:VCARD\r\nVERSION:2.1\r\nN:Model;Carl\r\nTEL;WORK:5550300\r\nEND:VCARD\r\n";
const DORA: &str = "BEGIN:VCARD\r\nVERSION:2.1\r\nN:Pattern;Dora\r\nTEL;CELL:5550400\r\nEND:VCARD\r\n";
const LUNCH: &str = "BEGIN:VCALENDAR\r\nVERSION:1.0\r\nBEGIN:VEVENT\r\nSUMMARY:Lunch\r\nCATEGORIES:MEETING\r\n\
                     DTSTART:20260925T120000\r\nDTEND:20260925T130000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
const STAMPS: &str = "BEGIN:VCALENDAR\r\nVERSION:1.0\r\nBEGIN:VTODO\r\nSUMMARY:Buy stamps\r\nDUE:20260925T120000\r\n\
                      PRIORITY:1\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
const MILK: &str = "Milk and bread";

/// The phone's clock service, and what sets it: message 01, block 01 of 12 octets with 10:30 on 7 December 2026
/// \[C:run: 05.50 answers 02 with status 1, and its clock is set\].
const PN_CLOCK: u8 = 0x19;
/// See [`PN_CLOCK`].
const SET_CLOCK: [u8; 14] = [0, 1, 1, 0x0C, 1, 3, 0x07, 0xEA, 12, 7, 10, 30, 0, 0];
/// From the idle screen, the first contact's number with a 9 put to its end.
const NUMBER: &str = "rsk select select lsk down select rsk 9 select end";
/// From the idle screen, the first contact deleted.
const DELETED: &str = "rsk down down select select select lsk end";
/// From the idle screen, the first note, "Mm", written: the organiser's fourth list, still empty.
const NOTE: &str = "select down down down down down down select down down down select select 6 6 select select end";
/// From the idle screen, a to-do, "Aaa", written into the organiser's third list, which has one.
const TO_DO: &str = "select down down down down down down select down down select lsk select 2 2 2 select select end";
/// A session's result acknowledged, and the idle screen after it.
const ACKNOWLEDGED: &str = "select end";
const ALL: &[&str] = &["contacts", "calendar", "notes"];

/// What a session did to a store: entries the phone added, changed and deleted, and the PC's that went to it.
type Did = (&'static str, [u32; 4]);

/// The phone and the PC.
struct Walk {
    l: Linked,
    pc: Box<Service>,
}

impl Walk {
    fn on(&mut self, steps: u64) {
        let to = self.l.s.steps() + steps;
        self.l.run_to(to);
    }

    fn keys(&mut self, names: &str) {
        for k in names.split(' ') {
            self.l.press(k);
        }
        self.on(2 * SECOND);
    }

    fn cable(&mut self, action: PlugAction) {
        self.l.command(Command::Plug {
            what: PlugAt::new("pop-port", "usb-cable"),
            action,
        });
        self.on(6 * SECOND);
    }

    fn job(&self, on: Transport, stores: &[&str]) -> Job {
        Job::Sync {
            on,
            service: self.pc.clone(),
            stores: stores.iter().map(|s| String::from(*s)).collect(),
            obex_max: if on == Transport::Usb { 0x2000 } else { 0x400 },
            timeout: LOOK,
        }
    }

    /// The phone's clock set by Nokia's own function on the cable.
    fn set_clock(&mut self, c: &mut Checks) -> Result<(), Failed> {
        let step = Step {
            what: String::from("the clock"),
            typ: PN_CLOCK,
            payload: isi::request(0x01, &SET_CLOCK),
            reply: None,
            msgids: None,
            timeout: Duration::from_secs(5),
            carries: 0,
        };
        let job = Job::OnUsb {
            job: Box::new(Job::Script(Script {
                steps: vec![step],
                total: 0,
            })),
            timeout: LOOK,
        };
        let r = self.l.job(job, LONGEST).1;
        c.ok(
            "the phone's clock is set over the cable",
            matches!(&r, Ok(Outcome::Script(s)) if s.answers[0].payload.get(3..5) == Some(&[0x02, 0x01][..])),
        )?;
        self.on(SECOND);
        Ok(())
    }

    /// The phone takes no session now, `why`.
    fn refused(&mut self, c: &mut Checks, why: &str) -> Result<(), Failed> {
        let r = self.l.job(self.job(Transport::Usb, ALL), LONGEST).1;
        c.ok(
            &format!("no synchronisation {why} ({r:?})"),
            matches!(r, Ok(Outcome::Synced(Synced::NotNow))),
        )
    }

    /// A session to its end, which did `did`, and its result acknowledged on the phone.
    fn synced(&mut self, c: &mut Checks, on: Transport, stores: &[&str], did: &[Did]) -> Result<(), Failed> {
        let from = guest_of(&self.l.s);
        let mut pc = match self.l.job(self.job(on, stores), LONGEST).1 {
            Ok(Outcome::Synced(Synced::Done(pc))) => pc,
            other => return Err(fail(format!("the synchronisation of {stores:?} ended with {other:?}"))),
        };
        let took = guest_of(&self.l.s) - from;
        let told = pc.take_told();
        say(&format!("tiku_sync: {stores:?} over {on:?} in {took:.1?}: {told:?}"));
        self.pc = pc;
        let told: Vec<Did> = told
            .iter()
            .map(|t| (t.store, [t.added, t.changed, t.deleted, t.sent]))
            .collect();
        c.eq("what the synchronisation did", told, did.to_vec())?;
        self.on(SECOND);
        self.keys(ACKNOWLEDGED);
        Ok(())
    }

    /// A session whose cable is pulled out `after` of its beginning, and put in again. The PC has what it had by then.
    fn cut(&mut self, c: &mut Checks, after: u64) -> Result<(), Failed> {
        let n = self.l.ups.len();
        let now = guest_of(&self.l.s);
        let job = self.job(Transport::Usb, ALL);
        let Ok((id, None)) = self.l.links.job(job, now) else {
            return Err(fail("the job is not taken on the open link"));
        };
        self.on(after);
        self.cable(PlugAction::Out);
        let ended = self.l.ups[n..].iter().find_map(|(_, u)| match u {
            Update::Finished { id: i, result } if *i == id => {
                Some(result.as_ref().map(|_| ()).map_err(ToString::to_string))
            }
            _ => None,
        });
        say(&format!(
            "tiku_sync: the cable pulled out after {after} steps: {ended:?}"
        ));
        c.ok(
            "the synchronisation ends with an error when the cable goes",
            matches!(ended, Some(Err(_))),
        )?;
        let had = self.l.ups[n..].iter().rev().find_map(|(_, u)| match u {
            Update::Service { service, .. } => Some(service.0.clone()),
            _ => None,
        });
        if let Some(pc) = had {
            self.pc = pc;
        }
        self.pc.left();
        self.keys(ACKNOWLEDGED);
        self.cable(PlugAction::In);
        Ok(())
    }

    /// The phone's contacts with their numbers, or what its calendar and its notes say, in order.
    fn lists(&mut self, list: List) -> Result<Vec<String>, Failed> {
        let job = Job::OnUsb {
            job: Box::new(Job::ReadPersonal { list, wait: true }),
            timeout: LOOK,
        };
        let found = match self.l.job(job, LONGEST).1 {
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

    /// The PC's cards that hold `text`.
    fn cards(&self, text: &str) -> usize {
        let held = self.pc.stores[0].entries.iter().filter(|e| !e.gone);
        held.filter(|e| String::from_utf8_lossy(&e.data).contains(text)).count()
    }

    fn put(&mut self, entries: &[(&str, &str)]) -> Result<(), Failed> {
        let entries: Vec<(&str, &[u8])> = entries.iter().map(|(k, d)| (*k, d.as_bytes())).collect();
        self.pc
            .put(&entries)
            .map(|_| ())
            .map_err(|why| fail(format!("the PC's store takes no entry: {why:?}")))
    }

    /// The PC's card with `text` deleted there.
    fn delete(&mut self, text: &str) {
        let s = &mut self.pc.stores[0];
        s.count += 1;
        for e in &mut s.entries {
            if String::from_utf8_lossy(&e.data).contains(text) {
                (e.gone, e.changed) = (true, s.count);
            }
        }
    }
}

fn both_ways(c: &mut Checks, w: &mut Walk) -> Result<(), Failed> {
    w.put(&[
        (CARD, ANN),
        (CARD, BOB),
        (CALENDAR, LUNCH),
        (CALENDAR, STAMPS),
        ("text/plain", MILK),
    ])?;
    w.refused(c, "while its clock is not set")?;
    w.set_clock(c)?;
    w.keys(NOTE);
    let held = |pc: &Service| -> Vec<_> {
        let all = pc.stores[0].entries.iter();
        all.map(|e| (e.id, e.changed, e.gone, e.data.clone())).collect()
    };
    let before = held(&w.pc);
    w.synced(
        c,
        Transport::Usb,
        ALL,
        &[
            ("Contacts", [0, 0, 0, 2]),
            ("Calendar", [0, 0, 0, 2]),
            ("Notes", [1, 0, 0, 1]),
        ],
    )?;
    c.ok("the PC keeps what it had", held(&w.pc) == before)?;
    c.eq(
        "the phone's contacts",
        w.lists(List::Contacts)?,
        vec!["Ann Sample 5550100".to_owned(), "Bob Tester 5550200".to_owned()],
    )?;
    c.eq(
        "the phone's calendar, to-dos and notes",
        w.lists(List::Calendar)?,
        ["Buy stamps", "Lunch", MILK, "Mm"].map(String::from).to_vec(),
    )?;
    // both sides at once
    w.keys(NUMBER);
    w.keys(TO_DO);
    w.delete("Tester;Bob");
    w.synced(
        c,
        Transport::Usb,
        ALL,
        &[
            ("Contacts", [0, 1, 0, 1]),
            ("Calendar", [1, 0, 0, 0]),
            ("Notes", [0, 0, 0, 0]),
        ],
    )?;
    c.eq(
        "the PC's card with the number changed on the phone",
        w.cards("5550109"),
        1,
    )?;
    c.eq(
        "the phone's contacts after a change on each side",
        w.lists(List::Contacts)?,
        vec!["Ann Sample 5550109".to_owned()],
    )
}

fn pulled_out(c: &mut Checks, w: &mut Walk) -> Result<(), Failed> {
    w.put(&[(CARD, CARL)])?;
    for after in [SECOND / 2, 2 * SECOND] {
        w.cut(c, after)?;
    }
    let r = w.l.job(w.job(Transport::Usb, ALL), LONGEST).1;
    let Ok(Outcome::Synced(Synced::Done(pc))) = r else {
        return Err(fail(format!(
            "the synchronisation after the cable was out ended with {r:?}"
        )));
    };
    w.pc = pc;
    // its result still stands on the phone's screen
    w.refused(c, "until the last one's result is acknowledged")?;
    w.keys(ACKNOWLEDGED);
    if w.pc.stores[0].entries.iter().any(|e| e.sent) && w.lists(List::Contacts)?.len() == 1 {
        w.pc.send_unsure();
        w.synced(c, Transport::Usb, &["contacts"], &[("Contacts", [0, 0, 0, 1])])?;
    }
    c.eq(
        "the phone's contacts, none twice",
        w.lists(List::Contacts)?,
        vec!["Ann Sample 5550109".to_owned(), "Carl Model 5550300".to_owned()],
    )?;
    c.eq(
        "the phone's calendar, to-dos and notes, none twice",
        w.lists(List::Calendar)?,
        ["Aaa", "Buy stamps", "Lunch", MILK, "Mm"].map(String::from).to_vec(),
    )?;
    c.eq(
        "the PC's cards, none twice",
        (w.cards("BEGIN:VCARD"), w.cards("Sample;Ann"), w.cards("Model;Carl")),
        (2, 1, 1),
    )
}

fn another_pc(c: &mut Checks, w: &mut Walk) -> Result<(), Failed> {
    *w.pc = Service::default();
    w.synced(
        c,
        Transport::Usb,
        ALL,
        &[
            ("Contacts", [2, 0, 0, 0]),
            ("Calendar", [3, 0, 0, 0]),
            ("Notes", [2, 0, 0, 0]),
        ],
    )?;
    w.keys(DELETED);
    w.synced(c, Transport::Usb, &["contacts"], &[("Contacts", [0, 0, 1, 0])])?;
    c.eq(
        "the PC's cards after one deleted on the phone",
        (w.cards("Sample;Ann"), w.cards("Model;Carl")),
        (0, 1),
    )
}

fn infrared(c: &mut Checks, w: &mut Walk) -> Result<(), Failed> {
    w.put(&[(CARD, DORA)])?;
    w.cable(PlugAction::Out);
    w.keys(tiku::INFRARED_ON);
    w.keys("end");
    w.synced(c, Transport::Irda, &["contacts"], &[("Contacts", [0, 0, 0, 1])])?;
    w.cable(PlugAction::In);
    c.ok(
        "the phone has the contact it got over infrared",
        w.lists(List::Contacts)?.contains(&"Dora Pattern 5550400".to_owned()),
    )
}

fn walk(_: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let Some(die) = tiku::die_or_skip("tiku_sync") else {
        return Ok(());
    };
    let mut w = Walk {
        l: Linked::open("tiku_sync", &die, |_, _| {}),
        pc: Box::default(),
    };
    w.l.run_to(AT_REST + 15 * SECOND);
    w.cable(PlugAction::In);
    both_ways(c, &mut w)?;
    pulled_out(c, &mut w)?;
    another_pc(c, &mut w)?;
    infrared(c, &mut w)?;
    w.l.command(Command::SaveSnapshot);
    session::steady(&w.l.s)?;
    replayed(c, &die, &w.l)
}

/// The log of `one` played on a phone of its own, no PC beside it: its records and its machine.
fn replayed(c: &mut Checks, die: &Path, one: &Linked) -> Result<(), Failed> {
    let d = session::replay_exactly("tiku_sync's replay", die, &one.log, |_, _| {})?;
    c.ok("the replay's records are the session's", d.records == one.records)?;
    let (Some((at, end)), Some((one_at, one_end))) = (d.saves.last(), one.saves.last()) else {
        return Err(fail("no snapshot"));
    };
    c.eq("the replay's last step", at, one_at)?;
    session::same_machine(one_end, end).map_err(|why| fail(format!("the replay's machine is another: {why}")))
}

fn main() {
    trial::run(vec![trial::root_trial(
        "tiku: the 6230 and a PC keep the same contacts, calendar and notes",
        Root::Firmwares,
        &[tiku::ZIP],
        walk,
    )]);
}
