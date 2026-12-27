// SPDX-License-Identifier: MPL-2.0

//! The 7610 and ngfxe's PC keep the same contacts, calendar and notes (`Job::Sync`, the PC's side of it
//! `ngfxe_syncml`) over a USB cable and over Bluetooth. Needs `--features wd2` and the phone's die in the die cache
//! (`NGFXE_CACHE`; `ngfxe factory build rh51-v4.0421.4` makes it): a loud skip without it. All entries are made up here.
//!
//! The die its build pins starts for the first time and stands at its idle screen, a cable is put into the Pop-Port, and
//! nothing is pressed for it. The PC begins each time, under the names the phone's PC Suite service goes by; what a
//! session did is held to what the phone then keeps in its flash, as the apps read it:
//!
//! - *both ways*: two contacts, one of them in Cyrillic letters and with two numbers, a meeting, a to-do and a note go to
//!   the phone; then a number changed on the PC and one deleted there go to it in the session in which a contact deleted
//!   with the phone's own keys goes from the PC;
//! - *the cable pulled out* twice while the PC sends: the session after it brings what is missing and doubles nothing;
//! - *a snapshot* in the middle of a session, which goes on to its end; the phone started again from it synchronises whole
//!   and doubles nothing;
//! - *another PC*, an empty one, takes all the phone has.
//!
//! The phone shows no result, so the next session begins with nothing pressed. The session's log, played on a phone of its
//! own, gives the same records and the same machine.
//!
//! Over Bluetooth, turned on by the menu, the phone asks for the computer's code the first time and each time whether the
//! computer may connect:
//!
//! - with No nothing goes either way, and the PC says that it was not accepted;
//! - with Yes entries go both ways as over the cable, a second session finds nothing to do, and an empty PC takes all;
//! - after one cancelled in the middle the phone may let the computer in and go at once, a single time: the one after it
//!   brings what is missing, and nothing is there twice.
//!
//! No firmware byte is kept.

use std::ops::{Deref, DerefMut};
use std::path::Path;

use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{HostPath, PlugAction};
use ngfxe_fw_media::Media;
use ngfxe_hostlink::frontend::guest_of;
use ngfxe_hostlink::virtual_pc::{Job, JobId, Transport, Update};
use ngfxe_pc::job::JobError;
use ngfxe_pc::{Error, Outcome, Trouble};
use ngfxe_syncml::{Names, Service};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::pc_sync::{self, ALL, ANN, BOB, CALENDAR, CARD, CARL, DORA, Did, LONGEST, LUNCH, MILK, STAMPS, TEXT};
use ngfxe_tests::session::{self, Linked};
use ngfxe_tests::soak::SECOND;
use ngfxe_tests::wd2::BUILD;
use ngfxe_tests::wd2::cabled::{Cabled, configured};
use ngfxe_tests::wd2::pc::Computer;
use ngfxe_tests::wd2::phone::{ASKED_BY, HOLD, Phone, SOFT, SOFT_KEYS, place};
use ngfxe_tests::{fail, read_image};

/// A person in Cyrillic letters, with two numbers.
const IRYNA: &str = "BEGIN:VCARD\r\nVERSION:2.1\r\nN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:\
                     =D0=9A=D0=BE=D0=B2=D0=B0=D0=BB=D1=8C;=D0=86=D1=80=D0=B8=D0=BD=D0=B0\r\n\
                     TEL;CELL:5550500\r\nTEL;HOME:5550501\r\nEND:VCARD\r\n";
/// From the idle screen, the first contact of the list deleted.
const DELETED: &str = "menu right select clear lsk end";

/// The phone and the PC.
struct Walk {
    phone: Cabled,
    pc: Box<Service>,
    names: Names,
}

impl Deref for Walk {
    type Target = Cabled;

    fn deref(&self) -> &Cabled {
        &self.phone
    }
}

impl DerefMut for Walk {
    fn deref_mut(&mut self) -> &mut Cabled {
        &mut self.phone
    }
}

/// The names the phone's build has for a PC that begins.
fn names() -> Result<Names, Failed> {
    let caps = ngfxe_catalogue::caps::by_id(BUILD).ok_or_else(|| fail("the build is not in the catalogue"))?;
    let of = caps.syncs.first().and_then(|s| s.names);
    let n = of.ok_or_else(|| fail("the build has no names for a PC"))?;
    Ok(Names {
        service: n.pc,
        stores: n.stores,
    })
}

impl Walk {
    fn job(&self) -> Job {
        pc_sync::job_as(self.names, &self.pc, Transport::Usb, ALL)
    }

    fn keys(&mut self, names: &str) {
        for k in names.split(' ') {
            self.l.press(k);
            self.on(SECOND);
        }
    }

    /// A session to its end, which did `did` to the contacts, the calendar and the notes.
    fn synced(&mut self, c: &mut Checks, did: [[u32; 4]; 3]) -> Result<(), Failed> {
        let from = guest_of(&self.l.s);
        let job = self.job();
        let r = self.l.job(job, LONGEST).1;
        let mut told = pc_sync::done("wd2_sync", &mut self.pc, r)?;
        // this phone has them in an order of its own
        told.sort_by_key(|(store, _)| ["Contacts", "Calendar", "Notes"].iter().position(|s| s == store));
        let took = guest_of(&self.l.s) - from;
        say(&format!("wd2_sync: a session in {took:.1?}"));
        let want: Vec<Did> = ["Contacts", "Calendar", "Notes"].into_iter().zip(did).collect();
        c.eq("what the synchronisation did", told, want)?;
        self.on(SECOND);
        Ok(())
    }

    /// Begins a session: the PC's updates before it, and its number.
    fn begun(&mut self) -> Result<(usize, JobId), Failed> {
        let (n, now, job) = (self.l.ups.len(), guest_of(&self.l.s), self.job());
        match self.l.links.job(job, now) {
            Ok((id, None)) => Ok((n, id)),
            _ => Err(fail("the job is not taken on the open link")),
        }
    }

    /// How the job `id` ended, by the updates from `n` on.
    fn ended(&self, n: usize, id: JobId) -> Option<bool> {
        self.l.ups[n..].iter().find_map(|(_, u)| match u {
            Update::Finished { id: i, result } if *i == id => Some(result.is_ok()),
            _ => None,
        })
    }

    /// A session whose cable is pulled out `after` its beginning, and put in again. The PC has what it had by then.
    fn cut(&mut self, c: &mut Checks, after: u64) -> Result<(), Failed> {
        let (n, id) = self.begun()?;
        self.on(after);
        self.cable(PlugAction::Out);
        self.on(3 * SECOND);
        c.eq(
            "the synchronisation ends with an error when the cable goes",
            self.ended(n, id),
            Some(false),
        )?;
        let Walk { phone, pc, .. } = self;
        pc_sync::broken_off(pc, &phone.l.ups[n..]);
        self.cable(PlugAction::In);
        self.on(4 * SECOND);
        Ok(())
    }

    fn has(&self, c: &mut Checks, contacts: &[&str], says: &[&str]) -> Result<(), Failed> {
        holds(c, &self.l.flash(), contacts, says)
    }
}

/// The phone's contacts with their numbers, and what its calendar and its notes say, in order: from its `flash`.
fn holds(c: &mut Checks, flash: &[u8], contacts: &[&str], says: &[&str]) -> Result<(), Failed> {
    let media = Media::open(flash).map_err(|e| fail(format!("the phone's flash: {e}")))?;
    let kept = media.contacts().map_err(|e| fail(format!("the contacts: {e}")))?;
    let mut held: Vec<String> = Vec::new();
    for x in &kept.records {
        let mut numbers: Vec<&str> = x.numbers.iter().map(|n| n.number.as_str()).collect();
        numbers.sort_unstable();
        held.push(format!("{} {}", x.name, numbers.join(" ")));
    }
    held.sort();
    c.eq(
        "the phone's contacts",
        held,
        contacts.iter().map(ToString::to_string).collect(),
    )?;
    let (calendar, lost) = media.calendar().map_err(|e| fail(format!("the calendar: {e}")))?;
    let mut said: Vec<String> = calendar.events.into_iter().map(|e| e.text).collect();
    said.extend(calendar.todos.into_iter().map(|e| e.text));
    said.extend(calendar.notes.into_iter().map(|e| e.text));
    said.sort();
    c.eq(
        "the phone's calendar and notes",
        said,
        says.iter().map(ToString::to_string).collect(),
    )?;
    c.eq("entries that were not read", (kept.lost, lost), (0, 0))
}

fn both_ways(c: &mut Checks, w: &mut Walk) -> Result<(), Failed> {
    let entries = [
        (CARD, ANN),
        (CARD, IRYNA),
        (CALENDAR, LUNCH),
        (CALENDAR, STAMPS),
        (TEXT, MILK),
    ];
    pc_sync::put(&mut w.pc, &entries)?;
    w.synced(c, [[0, 0, 0, 2], [0, 0, 0, 2], [0, 0, 0, 1]])?;
    w.has(
        c,
        &["Ann Sample 5550100", "Ірина Коваль 5550500 5550501"],
        &["Buy stamps", "Lunch", MILK],
    )?;
    // both sides at once: the list's first is Ann, by her last name
    w.keys(DELETED);
    pc_sync::change(&mut w.pc, 0, "5550501", Some(&IRYNA.replace("5550501", "5550509")));
    pc_sync::change(&mut w.pc, 1, "Buy stamps", None);
    w.synced(c, [[0, 0, 1, 1], [0, 0, 0, 1], [0; 4]])?;
    c.eq(
        "the PC's card of a contact deleted on the phone",
        pc_sync::cards(&w.pc, "Sample;Ann"),
        0,
    )?;
    w.has(c, &["Ірина Коваль 5550500 5550509"], &["Lunch", MILK])
}

fn pulled_out(c: &mut Checks, w: &mut Walk) -> Result<(), Failed> {
    pc_sync::put(&mut w.pc, &[(CARD, BOB), (CARD, CARL), (CALENDAR, STAMPS)])?;
    for after in [SECOND * 2 / 5, SECOND * 6 / 5] {
        w.cut(c, after)?;
    }
    let job = w.job();
    let r = w.l.job(job, LONGEST).1;
    pc_sync::done("wd2_sync: after the cable was out", &mut w.pc, r)?;
    w.on(SECOND);
    c.ok("nothing is unsure", !pc_sync::unsure(&w.pc))?;
    w.synced(c, [[0; 4]; 3])?;
    w.has(
        c,
        &[
            "Bob Tester 5550200",
            "Carl Model 5550300",
            "Ірина Коваль 5550500 5550509",
        ],
        &["Buy stamps", "Lunch", MILK],
    )?;
    c.eq("the PC's cards, none twice", pc_sync::cards(&w.pc, "BEGIN:VCARD"), 3)
}

/// A snapshot in the middle of a session that brings Dora; the phone started from it, and a PC that has what it had then.
fn snapshot(c: &mut Checks, w: &mut Walk, die: &Path) -> Result<(), Failed> {
    pc_sync::put(&mut w.pc, &[(CARD, DORA)])?;
    let (n, id) = w.begun()?;
    w.on(SECOND * 6 / 5);
    c.eq("the session at the snapshot", w.ended(n, id), None)?;
    w.l.command(Command::SaveSnapshot);
    let state = w.l.saves.last().ok_or_else(|| fail("no snapshot"))?.1.clone();
    let mut then = w.pc.clone();
    pc_sync::broken_off(&mut then, &w.l.ups[n..]);
    let all = [
        "Bob Tester 5550200",
        "Carl Model 5550300",
        "Dora Pattern 5550400",
        "Ірина Коваль 5550500 5550509",
    ];
    let says = ["Buy stamps", "Lunch", MILK];
    // the session it was taken in
    w.on(5 * SECOND);
    c.eq("the session goes on to its end", w.ended(n, id), Some(true))?;
    let Walk { phone, pc, .. } = w;
    pc_sync::broken_off(pc, &phone.l.ups[n..]);
    let told: Vec<u32> = pc.take_told().iter().map(|t| t.sent).collect();
    c.eq("what it brought", told.iter().sum::<u32>(), 1)?;
    w.synced(c, [[0; 4]; 3])?;
    w.has(c, &all, &says)?;
    // the phone from the snapshot
    let l = Linked::open("wd2_sync's snapshot", die, |o, i| {
        configured(o, i, &[]);
        o.snapshots.restore = Some(HostPath(String::from("middle.snap")));
        i.restore = Some(Ok(state));
    });
    let mut again = Walk {
        phone: Cabled { l },
        pc: then,
        names: w.names,
    };
    let job = again.job();
    let r = again.l.job(job, LONGEST).1;
    pc_sync::done("wd2_sync: from the snapshot", &mut again.pc, r)?;
    again.on(SECOND);
    again.synced(c, [[0; 4]; 3])?;
    again.has(c, &all, &says)
}

fn another_pc(c: &mut Checks, w: &mut Walk) -> Result<(), Failed> {
    *w.pc = Service::default();
    w.synced(c, [[4, 0, 0, 0], [2, 0, 0, 0], [1, 0, 0, 0]])?;
    let cards = ["5550200", "5550300", "5550400", "5550500", "5550509"];
    c.eq(
        "the PC's cards with the phone's numbers",
        cards.map(|n| pc_sync::cards(&w.pc, n)),
        [1; 5],
    )
}

fn walk(c: &mut Checks) -> Result<(), Failed> {
    let die = ngfxe_testkit::corpus::die_or_why(BUILD).map_err(|e| fail(format!("{e:?}")))?;
    let mut w = Walk {
        phone: Cabled::start("wd2_sync", &die)?,
        pc: Box::default(),
        names: names()?,
    };
    w.cable(PlugAction::In);
    both_ways(c, &mut w)?;
    pulled_out(c, &mut w)?;
    snapshot(c, &mut w, &die)?;
    another_pc(c, &mut w)?;
    w.l.command(Command::SaveSnapshot);
    session::steady(&w.l.s)?;
    let d = session::replay_exactly("wd2_sync's replay", &die, &w.l.log, |o, i| configured(o, i, &[]))?;
    c.ok("the replay's records are the session's", d.records == w.l.records)?;
    let (Some((at, end)), Some((one_at, one_end))) = (d.saves.last(), w.l.saves.last()) else {
        return Err(fail("no snapshot"));
    };
    c.eq("the replay's last step", at, one_at)?;
    session::same_machine(one_end, end).map_err(|why| fail(format!("the replay's machine is another: {why}")))
}

/// The phone with its Bluetooth on, and the PC.
struct Air {
    phone: Box<Phone>,
    pc: Box<Service>,
    names: Names,
    /// The code was asked for.
    paired: bool,
}

impl Air {
    /// The phone started for the first time, its Bluetooth on by the menu, at its idle screen; the PC empty.
    fn start() -> Result<Air, Failed> {
        let mut phone = Box::new(Phone::first_start(
            "wd2_sync over Bluetooth",
            BUILD,
            read_image(BUILD)?,
        )?);
        let pc = Computer::with_bluetooth(&phone.f.s);
        phone.meets(pc);
        phone.on(5 * SECOND)?;
        phone.bluetooth_on_or_again(BUILD)?;
        phone.press("end", HOLD)?;
        phone.on(2 * SECOND)?;
        Ok(Air {
            phone,
            pc: Box::default(),
            names: names()?,
            paired: false,
        })
    }

    fn computer(&mut self) -> Result<&mut Computer, Failed> {
        self.phone.pc.as_deref_mut().ok_or_else(|| fail("no computer"))
    }

    /// Begins a session; the phone's person says yes to it, or no.
    fn begun(&mut self, yes: bool) -> Result<(), Failed> {
        let job = pc_sync::job_as(self.names, &self.pc, Transport::Bluetooth, ALL);
        self.computer()?.job(job);
        let (soft, p) = (&SOFT[place(BUILD)?], &mut self.phone);
        if !self.paired {
            p.until_drawn("the computer's code asked for", ASKED_BY, SOFT_KEYS, soft.empty)?;
            // a cursor blinks behind it: the view never stands still
            for k in ["1", "2", "3", "4", "lsk"] {
                p.press(k, HOLD)?;
                p.on(SECOND / 2)?;
            }
            self.paired = true;
        }
        p.until_drawn("whether the computer may connect", ASKED_BY, SOFT_KEYS, soft.yes)?;
        p.on(SECOND / 2)?;
        p.press(if yes { "lsk" } else { "rsk" }, HOLD)
    }

    fn ended(&mut self) -> Result<Result<Outcome, JobError>, Failed> {
        let ended = |p: &Phone| p.pc.as_ref().is_some_and(|pc| !pc.ended.is_empty());
        self.phone
            .until("the end of the synchronisation", 120 * SECOND, ended)?;
        Ok(self.computer()?.ended.remove(0))
    }

    /// The PC after a session that broke off: it has what it had by then.
    fn broke_off(&mut self) -> Result<(), Failed> {
        let had = self.computer()?.stood.take();
        pc_sync::stopped(&mut self.pc, had.map(|s| s.0));
        self.phone.on(5 * SECOND)
    }

    /// A session cancelled once the phone has said what is new there.
    fn cancelled(&mut self, c: &mut Checks) -> Result<(), Failed> {
        self.begun(true)?;
        let said = |p: &Phone| p.pc.as_ref().is_some_and(|pc| pc.stood.is_some());
        self.phone.until("the phone's part", 60 * SECOND, said)?;
        self.computer()?.stop();
        let ended = self.ended()?;
        c.ok(
            "a cancelled synchronisation says so",
            matches!(ended, Err(JobError::Stopped(_))),
        )?;
        self.broke_off()
    }

    /// A session with a yes, which did `did` to the contacts, the calendar and the notes.
    fn synced(&mut self, c: &mut Checks, did: [[u32; 4]; 3]) -> Result<(), Failed> {
        self.begun(true)?;
        let r = self.ended()?;
        let mut told = pc_sync::done("wd2_sync over Bluetooth", &mut self.pc, r)?;
        told.sort_by_key(|(store, _)| ["Contacts", "Calendar", "Notes"].iter().position(|s| s == store));
        let want: Vec<Did> = ["Contacts", "Calendar", "Notes"].into_iter().zip(did).collect();
        c.eq("what the synchronisation over Bluetooth did", told, want)?;
        self.phone.on(2 * SECOND)
    }
}

fn over_bluetooth(c: &mut Checks) -> Result<(), Failed> {
    let mut w = Air::start()?;
    let entries = [
        (CARD, ANN),
        (CARD, IRYNA),
        (CALENDAR, LUNCH),
        (CALENDAR, STAMPS),
        (TEXT, MILK),
    ];
    pc_sync::put(&mut w.pc, &entries)?;
    w.begun(false)?;
    let refused = w.ended()?;
    let no = matches!(refused, Err(JobError::Link(Error::Bluetooth(Trouble::NotAccepted))));
    c.ok("with No the computer is not let in", no)?;
    w.phone.on(2 * SECOND)?;
    holds(c, &w.phone.f.flash(), &[], &[])?;
    w.synced(c, [[0, 0, 0, 2], [0, 0, 0, 2], [0, 0, 0, 1]])?;
    let ann = "Ann Sample 5550100";
    let says = ["Buy stamps", "Lunch", MILK];
    holds(c, &w.phone.f.flash(), &[ann, "Ірина Коваль 5550500 5550501"], &says)?;
    w.synced(c, [[0; 4]; 3])?;
    pc_sync::change(&mut w.pc, 0, "5550501", Some(&IRYNA.replace("5550501", "5550509")));
    pc_sync::change(&mut w.pc, 1, "Buy stamps", None);
    w.synced(c, [[0, 0, 0, 1], [0, 0, 0, 1], [0; 4]])?;
    let iryna = "Ірина Коваль 5550500 5550509";
    let says = ["Lunch", MILK];
    holds(c, &w.phone.f.flash(), &[ann, iryna], &says)?;
    pc_sync::put(&mut w.pc, &[(CARD, BOB), (CARD, CARL)])?;
    w.cancelled(c)?;
    w.begun(true)?;
    let mut r = w.ended()?;
    if let Err(e) = &r {
        say(&format!(
            "wd2_sync over Bluetooth: the first after a cancelled one: {e}"
        ));
        w.broke_off()?;
        w.begun(true)?;
        r = w.ended()?;
    }
    pc_sync::done("wd2_sync over Bluetooth: after one was cancelled", &mut w.pc, r)?;
    w.phone.on(2 * SECOND)?;
    c.ok("nothing is unsure", !pc_sync::unsure(&w.pc))?;
    let all = [ann, "Bob Tester 5550200", "Carl Model 5550300", iryna];
    holds(c, &w.phone.f.flash(), &all, &says)?;
    *w.pc = Service::default();
    w.synced(c, [[4, 0, 0, 0], [1, 0, 0, 0], [1, 0, 0, 0]])?;
    c.eq("the PC's cards", pc_sync::cards(&w.pc, "BEGIN:VCARD"), 4)?;
    holds(c, &w.phone.f.flash(), &all, &says)
}

fn main() {
    trial::run(vec![
        trial::on_die(
            "wd2: the 7610 and a PC keep the same contacts, calendar and notes over USB",
            BUILD,
            false,
            walk,
        ),
        trial::on_die(
            "wd2: the 7610 and a PC keep the same contacts, calendar and notes over Bluetooth",
            BUILD,
            false,
            over_bluetooth,
        ),
    ]);
}
