// SPDX-License-Identifier: MPL-2.0

//! The 5140, the 3220, the 6020 and the 6220 keep the same contacts, calendar and notes as ngfxe's PC (`Job::Sync`):
//! the four of the shipped models whose software synchronises with a PC. The 3220 has its cable alone, the 5140 and the
//! 6220 infrared alone, and the 6020 both, but its older version infrared alone.
//!
//! - *No hardware version*: the 5140, the 3220 and the 6020 have none, and nothing is begun. Given one
//!   (`Job::GiveVersion`), the phone switches itself off once, and synchronises when it is on again. The 6220 has one:
//!   it is given none, and stays on.
//! - *Both ways*: two contacts, a meeting, a to-do and, but on the 6220, which has none, a note go to the phone. Then a
//!   contact deleted and one written with the phone's keys go to the PC in the session that brings its changes.
//! - *Stopped in the middle*, early and late: the session after it brings what is missing and doubles nothing. A contact
//!   that was on its way and did not come goes when a person asks for it.
//! - *Another PC*, an empty one, takes all the phone has.
//! - *The other way*: on the 6020 the same PC goes on over infrared. The 5140 and the 6220 have no OBEX on the cable,
//!   and the PC says so.
//!
//! What a session did is held to what the phone lists of itself over its cable (`Job::ReadPersonal`). All entries are
//! made up. No phone starts again by itself in any of it.
//!
//! Firmware trials (`--ignored`, the default tier's `gate` profile); an absent die is a loud skip.

use std::time::Duration;

use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_hostlink::virtual_pc::{Job, Outcome, Transport, Update};
use ngfxe_pc::fbus::personal::List;
use ngfxe_pc::fbus::seq::{Script, Step};
use ngfxe_pc::sync::Synced;
use ngfxe_pc::sync::version::{ASSUMED, Given};
use ngfxe_phonet::isi;
use ngfxe_syncml::Service;
use ngfxe_testkit::trial::{Failed, say};
use ngfxe_tests::pc_sync::{
    self, ALL, ANN, BOB, CALENDAR, CARD, CARL, DORA, Did, LONGEST, LUNCH, MILK, PN_CLOCK, SET_CLOCK, STAMPS, TEXT,
};
use ngfxe_tests::session::{self, Linked};

/// A phone at rest on every build.
const AT_REST: u64 = 600_000_000;
/// The meeting of [`LUNCH`] with other words.
const DINNER: &str = "BEGIN:VCALENDAR\r\nVERSION:1.0\r\nBEGIN:VEVENT\r\nSUMMARY:Dinner\r\nCATEGORIES:MEETING\r\n\
                      DTSTART:20260925T190000\r\nDTEND:20260925T200000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
/// The key that chooses, in the keys below: the middle one where the phone has it, else the left one.
const CHOOSE: &str = "*";
/// Two seconds for the phone's note about what it did, which would take the key after it.
const NOTE: &str = ".";
/// From the idle screen, the first contact deleted.
const DELETED: &str = "rsk down down * * * lsk . end";
/// From the idle screen, a contact "Dd" with the number 5550400 written.
const WRITTEN: &str = "rsk down * 3 3 * 5 5 5 0 4 0 0 * . end";
/// A session's result acknowledged, and the idle screen after it.
const ACKNOWLEDGED: &str = "* end";

/// A phone, and how it synchronises.
struct Case {
    build: &'static str,
    on: Transport,
    /// The other way it takes; `None`: the cable has no OBEX.
    other: Option<Transport>,
    /// The hardware version it is given; `None`: it has one.
    version: Option<&'static str>,
    /// Its store has notes.
    notes: bool,
}

/// The phone and the PC.
struct Walk {
    l: Linked,
    pc: Box<Service>,
    case: Case,
}

impl Walk {
    fn rest(&mut self, seconds: f64) {
        let to = self.l.s.steps() + (self.l.link_step as f64 * 1_000.0 * seconds) as u64;
        self.l.run_to(to);
    }

    fn keys(&mut self, names: &str) {
        let pad = self.l.s.keypad().expect("a keypad");
        let middle = ngfxe_emu_script::keys::id_of(pad, "select").is_some();
        for k in names.split(' ') {
            if k == NOTE {
                self.rest(2.0);
                continue;
            }
            self.l.press(match k {
                CHOOSE if middle => "select",
                CHOOSE => "lsk",
                k => k,
            });
        }
        self.rest(2.0);
    }

    /// The first key only wakes the 6020's 03.52 from its theme's moving screen saver.
    fn wake(&mut self) {
        if self.case.build == "rm30-v0352" {
            self.keys("end");
        }
    }

    fn infrared_on(&mut self) {
        self.wake();
        for k in session::infrared_on(self.case.build) {
            self.l.press(&k);
        }
        self.keys("end");
        self.rest(3.0);
    }

    fn stores(&self) -> &'static [&'static str] {
        if self.case.notes { ALL } else { &ALL[..2] }
    }

    /// What a session did, by the stores the phone has.
    fn did(&self, contacts: [u32; 4], calendar: [u32; 4], notes: [u32; 4]) -> Vec<Did> {
        let mut all = vec![("Contacts", contacts), ("Calendar", calendar), ("Notes", notes)];
        all.truncate(self.stores().len());
        all
    }

    /// How often the phone started again by itself, and how often it went off.
    fn stops(&self) -> (u64, u64) {
        let st = self.l.s.assembled().machine.stats();
        (st.resets, st.power_offs)
    }

    /// A session to its end, and its result acknowledged on the phone.
    fn synced(&mut self, on: Transport) -> Result<Vec<Did>, Failed> {
        let r = self.l.job(pc_sync::job(&self.pc, on, self.stores()), LONGEST).1;
        let did = pc_sync::done(self.case.build, &mut self.pc, r)?;
        self.rest(1.0);
        self.keys(ACKNOWLEDGED);
        Ok(did)
    }

    /// A session stopped `after` seconds of its beginning. The PC has what it had by then.
    fn stopped(&mut self, after: f64) -> Result<(), Failed> {
        let (on, n) = (self.case.on, self.l.ups.len());
        let now = ngfxe_hostlink::frontend::guest_of(&self.l.s);
        let (id, open) = self
            .l
            .links
            .job(pc_sync::job(&self.pc, on, self.stores()), now)
            .map_err(|j| ngfxe_tests::fail(format!("no link for {}", j.what())))?;
        if let Some(c) = open {
            self.l.command(c);
        }
        self.rest(after);
        self.l.links.stop_job(on, id, "stopped by the trial");
        // longer than the phone waits for a PC that is gone
        self.rest(45.0);
        let ended = self.l.ups[n..]
            .iter()
            .any(|(_, u)| matches!(u, Update::Finished { id: i, result: Err(_) } if *i == id));
        assert!(ended, "{}: the session is over before {after} s", self.case.build);
        pc_sync::broken_off(&mut self.pc, &self.l.ups[n..]);
        self.keys(ACKNOWLEDGED);
        Ok(())
    }

    fn lists(&mut self, list: List) -> Result<Vec<String>, Failed> {
        pc_sync::lists(&mut self.l, list, false)
    }

    /// The phone's clock set over its cable.
    fn set_clock(&mut self) {
        let step = Step {
            what: String::from("the clock"),
            typ: PN_CLOCK,
            payload: isi::request(0x01, &SET_CLOCK),
            reply: None,
            msgids: None,
            timeout: Duration::from_secs(20),
            carries: 0,
        };
        let job = Job::Script(Script {
            steps: vec![step],
            total: 0,
        });
        let r = self.l.job(job, LONGEST).1;
        let set = matches!(&r, Ok(Outcome::Script(s)) if s.answers[0].payload.get(3..5) == Some(&[0x02, 0x01][..]));
        assert!(set, "{}: the clock: {r:?}", self.case.build);
        self.rest(1.0);
    }

    /// Without a hardware version no session begins; with one the phone stays as it is.
    fn version(&mut self) {
        let build = self.case.build;
        if self.case.version.is_some() {
            let r = self
                .l
                .job(pc_sync::job(&self.pc, self.case.on, self.stores()), LONGEST)
                .1;
            assert!(matches!(r, Ok(Outcome::Synced(Synced::NoVersion))), "{build}: {r:?}");
        }
        let r = self
            .l
            .job(
                Job::GiveVersion(String::from(self.case.version.unwrap_or(ASSUMED))),
                LONGEST,
            )
            .1;
        if self.case.version.is_none() {
            assert!(matches!(r, Ok(Outcome::Version(Given::Has))), "{build}: {r:?}");
            return;
        }
        assert!(matches!(r, Ok(Outcome::Version(Given::GoesOff))), "{build}: {r:?}");
        self.rest(6.0);
        assert_eq!(
            self.stops(),
            (0, 1),
            "{build}: the phone switches itself off, and stays off"
        );
        let key = self.l.key("power");
        self.l.command(Command::Key { key, down: true });
        self.rest(1.6);
        self.l.command(Command::Key { key, down: false });
        self.rest(26.0);
        if self.case.on == Transport::Irda {
            self.infrared_on();
        }
    }
}

fn walk(case: Case) -> Result<(), Failed> {
    let build = case.build;
    let Some(die) = ngfxe_tests::selected_die_or_skip("phone_sync", build) else {
        return Ok(());
    };
    let (on, other, version, notes) = (case.on, case.other, case.version, case.notes);
    let mut w = Walk {
        l: Linked::open(build, &die, |o, _| o.machine.dsp = DspChoice::Lle),
        pc: Box::default(),
        case,
    };
    w.l.run_to(AT_REST);
    w.set_clock();
    if on == Transport::Irda {
        w.infrared_on();
    }
    pc_sync::put(
        &mut w.pc,
        &[(CARD, ANN), (CARD, BOB), (CALENDAR, LUNCH), (CALENDAR, STAMPS)],
    )?;
    if notes {
        pc_sync::put(&mut w.pc, &[(TEXT, MILK)])?;
    }
    w.version();

    // everything to the phone
    let did = w.synced(on)?;
    assert_eq!(did, w.did([0, 0, 0, 2], [0, 0, 0, 2], [0, 0, 0, 1]), "{build}");
    assert_eq!(
        w.lists(List::Contacts)?,
        ["Ann Sample 5550100", "Bob Tester 5550200"],
        "{build}"
    );
    let note = notes.then_some(MILK);
    let calendar = |first: [&str; 2]| -> Vec<String> { first.into_iter().chain(note).map(String::from).collect() };
    assert_eq!(w.lists(List::Calendar)?, calendar(["Buy stamps", "Lunch"]), "{build}");

    // both sides at once
    w.wake();
    w.keys(DELETED);
    w.keys(WRITTEN);
    assert_eq!(
        w.lists(List::Contacts)?,
        ["Bob Tester 5550200", "Dd 5550400"],
        "{build}: the phone's own keys"
    );
    pc_sync::change(&mut w.pc, 1, "SUMMARY:Lunch", Some(DINNER));
    pc_sync::put(&mut w.pc, &[(CARD, CARL)])?;
    let did = w.synced(on)?;
    assert_eq!(did, w.did([1, 0, 1, 1], [0, 0, 0, 1], [0, 0, 0, 0]), "{build}");
    let three = ["Bob Tester 5550200", "Carl Model 5550300", "Dd 5550400"];
    assert_eq!(w.lists(List::Contacts)?, three, "{build}");
    assert_eq!(w.lists(List::Calendar)?, calendar(["Buy stamps", "Dinner"]), "{build}");
    let held = |pc: &Service| ["BEGIN:VCARD", "Sample;Ann", "5550400"].map(|t| pc_sync::cards(pc, t));
    assert_eq!(held(&w.pc), [3, 0, 1], "{build}: the PC's cards");

    // stopped in the middle: nothing is lost or doubled after it
    pc_sync::put(&mut w.pc, &[(CARD, DORA)])?;
    for after in [1.5, 4.0] {
        w.stopped(after)?;
    }
    w.synced(on)?;
    if pc_sync::unsure(&w.pc) && w.lists(List::Contacts)?.len() == three.len() {
        w.pc.send_unsure();
        let did = w.synced(on)?;
        assert_eq!(did[0], ("Contacts", [0, 0, 0, 1]), "{build}: what did not come");
    }
    let four = [
        "Bob Tester 5550200",
        "Carl Model 5550300",
        "Dd 5550400",
        "Dora Pattern 5550400",
    ];
    assert_eq!(w.lists(List::Contacts)?, four, "{build}: after a session cut off");
    assert_eq!(
        w.lists(List::Calendar)?,
        calendar(["Buy stamps", "Dinner"]),
        "{build}: after a session cut off"
    );
    assert_eq!(held(&w.pc)[0], 4, "{build}: the PC's cards after a session cut off");

    // another PC
    let first = std::mem::take(&mut w.pc);
    let did = w.synced(on)?;
    assert_eq!(did, w.did([4, 0, 0, 0], [2, 0, 0, 0], [1, 0, 0, 0]), "{build}");
    w.pc = first;

    // the other way
    if let Some(other) = other {
        w.infrared_on();
        w.synced(other)?;
        assert_eq!(w.lists(List::Contacts)?, four, "{build}: over {other:?}");
    } else if on == Transport::Irda {
        let r = w.l.job(pc_sync::job(&w.pc, Transport::Fbus, w.stores()), LONGEST).1;
        let said = r.as_ref().map_err(ToString::to_string).err();
        assert_eq!(
            said.as_deref(),
            Some("the phone has no OBEX on its cable"),
            "{build}: {r:?}"
        );
    }
    assert_eq!(
        w.stops(),
        (0, u64::from(version.is_some())),
        "{build}: started again by itself, or went off"
    );
    say(&format!("{build}: PASS"));
    Ok(())
}

macro_rules! trials {
    ($($t:ident => $case:expr;)*) => {
        $(
            #[test]
            #[ignore = "a firmware trial: the default tier's personal-data step (cargo xtask validate --tier default)"]
            fn $t() -> Result<(), Failed> {
                walk($case)
            }
        )*
    };
}

trials! {
    phone_sync_on_npl5_v0317 => Case {
        build: "npl5-v0317", on: Transport::Irda, other: None, version: Some(ASSUMED), notes: true,
    };
    phone_sync_on_rh37_v0622 => Case {
        build: "rh37-v0622", on: Transport::Fbus, other: None, version: Some("6253"), notes: true,
    };
    phone_sync_on_rm30_v0522 => Case {
        build: "rm30-v0522", on: Transport::Fbus, other: Some(Transport::Irda), version: Some(ASSUMED), notes: true,
    };
    phone_sync_on_rm30_v0352 => Case {
        build: "rm30-v0352", on: Transport::Irda, other: None, version: Some(ASSUMED), notes: true,
    };
    phone_sync_on_rh20_0634 => Case {
        build: "rh20-0634", on: Transport::Irda, other: None, version: None, notes: false,
    };
}
