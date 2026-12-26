// SPDX-License-Identifier: MPL-2.0

//! A phone's personal data read over its cable (`ngfxe_pc::fbus::personal`) and exported (`ngfxe_media::personal`), and
//! its files deleted (`ngfxe_pc::fbus::files`), on a build of each shipped model.
//!
//! - Written first, through the phone's own ways: contacts with every detail on the phone and on the SIM card, each kind
//!   of calendar entry, to-dos and (where the phone has them) a note over its services; a to-do installed from a calendar
//!   file, where the phone takes one, and saved with the keys; two texts from the network, one
//!   written and saved with the keys, and one saved so among the templates; a missed, an answered and a dialled call.
//! - Read, each list holds what was written. Nothing on the phone changes: both texts are still unread and the missed call
//!   still missed, and a second read is the first again.
//! - Exported, each file is read back by its format's rules, with the same people, days and words, and none holds the
//!   phone's serial number (IMEI) or the SIM card's numbers.
//! - A picture put in the Gallery is deleted by its [`FileRef`]. The next file made there has its number, and the same
//!   reference leaves it alone.
//! - On the 8310, which has no file system, an older calendar and a to-do list of its own (`ngfxe_phonet::cal::older`):
//!   contacts, a meeting, a call and a memo over its services, a to-do with its keys, a text from the network and three
//!   calls, read back twice.
//! - The 1100, the 2300 and the 1600 give a PC their own contacts alone: these are read back twice and exported, and a call
//!   they have is counted as one that could not be read. What their memory has (`ngfxe_phonet::store`) is the same list,
//!   and at each moment of a change it is the old list, the new one or none.
//!
//! Firmware trials (`--ignored`, the default tier's `gate` profile); an absent die is a loud skip.
//! `NGFXE_PERSONAL_KEEP=DIR` keeps each build's exported files in `DIR/<build>`, for another program to open.

#![allow(clippy::print_stderr)]

use std::ops::Range;
use std::time::Duration;

use ngfxe_catalogue::caps;
use ngfxe_content::{Install, Item, JobOptions, Next, Options, plan_all};
use ngfxe_desc::content::{ContentKind, FsFolder, Transport};
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_hostlink::frontend::guest_of;
use ngfxe_hostlink::virtual_pc::{Job, Outcome, Update};
use ngfxe_media::personal::{
    CallList, Contact, EventKind, ExportFile, Keeper, MessageKind, NoSim, NumberKind, Personal, Priority, Repeat, When,
    package,
};
use ngfxe_pc::fbus::files::{At, Deleted, FileDone, FileRead, FileRef};
use ngfxe_pc::fbus::personal::{List, PersonalRead};
use ngfxe_pc::fbus::seq::{Script, Step};
use ngfxe_pc::fbus::{Dialect, Memory};
use ngfxe_phonet::fs::{self, Answer};
use ngfxe_phonet::{cal, isi, store};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::session::{Linked, infrared_on};

/// A phone at rest on every build.
const AT_REST: u64 = 600_000_000;

/// A phone under way.
struct Phone {
    d: Linked,
    test: String,
}

impl Phone {
    fn open(test: &str, build: &str, die: &std::path::Path) -> Phone {
        let mut d = Linked::open(test, die, |o, _| {
            if ngfxe_tests::builds()
                .get(build)
                .is_some_and(|b| b.recorded_on_own_code())
            {
                o.machine.dsp = DspChoice::Lle;
            }
        });
        d.run_to(AT_REST);
        Phone {
            d,
            test: test.to_owned(),
        }
    }

    fn rest(&mut self, seconds: u64) {
        let to = self.d.s.steps() + self.d.link_step * 1_000 * seconds;
        self.d.run_to(to);
    }

    fn job(&mut self, job: Job) -> Outcome {
        let what = job.what();
        let (_, r) = self.d.job(job, Duration::from_secs(300));
        r.unwrap_or_else(|e| panic!("{}: {what}: {e}", self.test))
    }

    /// The phone's answer to one request of the service `typ`.
    fn ask(&mut self, typ: u8, payload: Vec<u8>) -> Vec<u8> {
        let step = Step {
            what: String::from("a request"),
            typ,
            payload,
            reply: None,
            msgids: None,
            timeout: Duration::from_secs(20),
            carries: 0,
        };
        let script = Script {
            steps: vec![step],
            total: 0,
        };
        match self.job(Job::Script(script)) {
            Outcome::Script(s) => s.answers[0].payload.clone(),
            o => panic!("{}: {o:?}", self.test),
        }
    }

    fn read(&mut self, list: List) -> PersonalRead {
        match self.job(Job::ReadPersonal { list, wait: false }) {
            Outcome::Personal(r) => r,
            o => panic!("{}: {o:?}", self.test),
        }
    }

    fn press(&mut self, keys: &str) {
        for k in keys.split(' ') {
            self.d.press(k);
        }
    }
}

fn ucs2(t: &str) -> Vec<u8> {
    t.encode_utf16().flat_map(u16::to_be_bytes).collect()
}

/// `0x19`: the phone's clock, set to 7 December 2026, 10:30.
fn set_clock(p: &mut Phone) {
    let a = p.ask(
        0x19,
        isi::request(1, &[0, 1, 1, 12, 1, 3, 7, 0xEA, 12, 7, 10, 30, 0, 0]),
    );
    assert_eq!(a[3..5], [2, 1], "{}: the clock", p.test);
}

/// `0x0B`: a contact, as the tools write one.
fn write_contact(p: &mut Phone, memory: u8, location: u8, blocks: &[(u8, Vec<u8>)]) {
    let mut body = vec![0, 1, 1, 0, 0, 0x10, 2, memory, 0, location, 0, 0, 0, 0, 0, 0, 0];
    body.push(blocks.len() as u8);
    for (kind, data) in blocks {
        body.extend([*kind, 0, 0, data.len() as u8 + 5, 0xFF]);
        body.extend(data);
    }
    let a = p.ask(0x03, isi::request(0x0B, &body));
    assert!(a[3] == 0x0C && a[6] != 0x0F, "{}: a contact: {a:02X?}", p.test);
}

fn words(t: &str) -> Vec<u8> {
    let w = ucs2(t);
    [&[w.len() as u8][..], &w].concat()
}

fn number(kind: u8, n: &str) -> Vec<u8> {
    [&[kind, 0, 0, 0][..], &words(n)].concat()
}

/// A calendar entry to write.
struct Entry<'t> {
    kind: cal::Kind,
    what: u8,
    start: [u8; 6],
    end: [u8; 6],
    alarm: Option<u32>,
    repeat: u16,
    born: u16,
    priority: u8,
    done: u8,
    text: &'t str,
    detail: &'t str,
}

const DAY: [u8; 6] = [7, 0xEA, 12, 20, 12, 0];
const PLAIN: Entry<'static> = Entry {
    kind: cal::Kind::Event,
    what: 1,
    start: DAY,
    end: DAY,
    alarm: None,
    repeat: 0,
    born: 0,
    priority: 0x20,
    done: 0,
    text: "",
    detail: "",
};

/// `0x65`: the entry written at the store's next free number; the phone's result.
fn write_entry(p: &mut Phone, icon: u8, e: &Entry<'_>) -> u8 {
    let a = p.ask(cal::PN_CALENDAR, isi::request(0x95, &[e.kind.code()]));
    let place = [a[8], a[9]];
    let mut b = vec![e.kind.code(), 0, 0, 0, place[0], place[1], 0, 0, 0, 0];
    b.extend(e.alarm.unwrap_or(u32::MAX).to_be_bytes());
    b.extend([0x80, 0, 0, icon]);
    b.extend(if e.alarm.is_some() { [0xFF; 4] } else { [0; 4] });
    b.extend([if e.what == 0 { 2 } else { 0 }, e.what]);
    b.extend(e.start);
    b.extend(e.end);
    b.extend(e.repeat.to_be_bytes());
    b.extend(e.born.to_be_bytes());
    b.extend([e.priority, e.done, 0, 0]);
    b.extend((e.text.len() as u16).to_be_bytes());
    b.extend([e.detail.len() as u8, 0, 0, 0]);
    b.extend(ucs2(e.text));
    b.extend(ucs2(e.detail));
    b.push(0);
    let a = p.ask(cal::PN_CALENDAR, isi::request(0x65, &b));
    assert_eq!(a[3], 0x66, "{}: {a:02X?}", p.test);
    a[4]
}

/// The builds with no to-do list, each with the icon its calendar's entries take, as measured: on the 3100's 06.31 a
/// meeting is refused with each icon from 0 to 94 and taken with 95, and a to-do is refused with 1 and with 95 \[C:run\].
const NO_TODOS: &[(&str, u8)] = &[("rh19-v0631", 95)];

/// What of the calendar a phone keeps beyond its events: notes, a to-do list (the 3100 has neither), and a to-do from a
/// calendar file.
#[derive(Clone, Copy)]
struct Took {
    notes: bool,
    todos: bool,
    installed: bool,
}

/// A to-do in a calendar file, as another program writes one.
const RENEW: &[u8] =
    b"BEGIN:VCALENDAR\r\nVERSION:1.0\r\nBEGIN:VTODO\r\nSUMMARY:Renew the card\r\nDUE:20260925T120000\r\n\
                       PRIORITY:2\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";

/// Installs [`RENEW`] as the app does, by the build's own route, and saves it on the phone; whether the build takes one.
fn install_todo(p: &mut Phone, build: &str, select: bool) -> bool {
    let caps = caps::by_id(build).expect("the build's caps");
    if !caps.takes(ContentKind::VCalendar) {
        return false;
    }
    for k in infrared_on(build) {
        p.d.press(&k);
    }
    p.rest(1);
    p.press("end");
    p.rest(3);
    let options = Options {
        transports: &[Transport::Irda],
        ..Options::default()
    };
    let plan = plan_all(&[Item::new("renew.vcs", RENEW)], caps, &options).remove(0);
    let mut install = Install::new(plan.expect("a plan"), JobOptions::default());
    let mut next = install.start();
    while let Next::Run(job) = next {
        next = install.next(&Ok(p.job(job)));
    }
    assert!(matches!(next, Next::Done(_)), "{}: {next:?}", p.test);
    p.rest(4);
    // "Calendar note received": shown, then saved
    p.press(if select { "select select" } else { "lsk lsk lsk" });
    p.rest(3);
    p.press("end end");
    p.rest(2);
    true
}

/// Puts everything on the phone; what of the calendar it took.
fn write(p: &mut Phone, build: &str) -> Took {
    set_clock(p);
    write_contact(
        p,
        5,
        1,
        &[
            (0x07, words("Ada Example")),
            (0x1E, vec![1, 0, 0x55]),
            (0x0B, number(3, "+15550123")),
            (0x0B, number(2, "+15550124")),
            (0x0B, number(6, "+15550125")),
            (0x0B, number(0x0A, "+15550126")),
            (0x08, words("ada@example.com")),
            (0x09, words("1 Test Street, Testville")),
            (0x0A, words("=1+1, a note; really")),
            (0x2C, words("http://example.com/")),
        ],
    );
    write_contact(p, 5, 41, &[(0x07, words("Zoë Żak")), (0x0B, number(3, "+15550131"))]);
    write_contact(p, 6, 3, &[(0x07, words("Bob Sample")), (0x0B, number(0x0A, "5550199"))]);
    // a to-do is taken whatever its icon, and says which icon the build's meetings have; a phone with no to-do list
    // (`NO_TODOS`) refuses it, and its meetings take the icon measured there alone
    let stamps = Entry {
        kind: cal::Kind::Todo,
        end: [7, 0xEA, 12, 25, 15, 0],
        priority: 0x30,
        text: "Buy stamps",
        ..PLAIN
    };
    let todo = write_entry(p, 1, &stamps);
    let todos = todo == 0;
    let meeting = Entry {
        start: [7, 0xEA, 12, 8, 10, 0],
        end: [7, 0xEA, 12, 8, 11, 0],
        alarm: Some(15),
        text: "Project meeting",
        detail: "Room 5",
        ..PLAIN
    };
    let call = Entry {
        what: 2,
        repeat: 168,
        text: "Call Bob",
        detail: "5550199",
        ..PLAIN
    };
    let birthday = Entry {
        what: 4,
        start: [7, 0xEA, 5, 17, 0, 0],
        end: [7, 0xEA, 5, 17, 0, 0],
        repeat: 0xFFFF,
        born: 1990,
        text: "Ada Example",
        ..PLAIN
    };
    let memo = Entry {
        what: 8,
        start: [7, 0xEA, 12, 24, 0, 0],
        end: [7, 0xEA, 12, 26, 0, 0],
        text: "At home",
        ..PLAIN
    };
    let reminder = Entry {
        what: 0,
        text: "Water the plants",
        ..PLAIN
    };
    let book = Entry {
        kind: cal::Kind::Todo,
        what: 0x80,
        priority: 0x10,
        done: 1,
        text: "Return the book",
        ..PLAIN
    };
    let measured = NO_TODOS.iter().find(|(b, _)| *b == build).map(|(_, icon)| *icon);
    assert_eq!(
        todos,
        measured.is_none(),
        "{}: a to-do refused ({todo}) or taken",
        p.test
    );
    let icon = if let Some(icon) = measured {
        // what was measured, whole: a to-do refused, with the meetings' icon too; a meeting refused with each icon below
        // its own, then taken with it (below)
        assert_eq!(todo, 4, "{}: a to-do", p.test);
        assert_eq!(write_entry(p, icon, &stamps), 4, "{}: a to-do with icon {icon}", p.test);
        for other in 0..icon {
            assert_eq!(
                write_entry(p, other, &meeting),
                4,
                "{}: a meeting with icon {other}",
                p.test
            );
        }
        icon
    } else {
        let ids = cal::list_answer(&p.ask(cal::PN_CALENDAR, cal::list(cal::Kind::Todo, 0))).expect("a list");
        p.ask(cal::PN_CALENDAR, cal::read(ids[0]))[21]
    };
    for e in [meeting, call, birthday, memo, reminder] {
        assert_eq!(write_entry(p, icon, &e), 0, "{}: {}", p.test, e.text);
    }
    if todos {
        assert_eq!(write_entry(p, icon, &book), 0, "{}: {}", p.test, book.text);
    }
    let note = Entry {
        kind: cal::Kind::Note,
        what: 0x80,
        priority: 0,
        text: "Shopping: milk, <b>eggs</b>",
        ..PLAIN
    };
    let notes = write_entry(p, icon, &note) == 0;
    // "Gm", written with the keys and saved in the first of the folders the phone offers; "Ad" in the second, the templates
    let select = ["npl5", "rh12", "rh37", "rm30"].iter().any(|b| build.starts_with(b));
    for (keys, folder) in [("4 6", ""), ("2 3", "down ")] {
        // the 6020's 03.52 has been at rest long enough for its theme's moving screen saver, which the first key only
        // wakes \[C:run\]
        if build == "rm30-v0352" {
            p.press("end");
        }
        p.press(&if select {
            format!("select select select select {keys} lsk down down select {folder}select")
        } else {
            format!("lsk lsk lsk lsk {keys} lsk down down down lsk {folder}lsk")
        });
        p.rest(5);
        p.press("end end");
        p.rest(2);
    }
    let installed = install_todo(p, build, select);
    for (from, text) in [("+15550123", "Hello there"), ("+15550177", "=2+2 is <i>four</i>")] {
        p.d.command(Command::SmsIn {
            from: from.to_owned(),
            text: text.to_owned(),
        });
        p.rest(12);
    }
    calls(p);
    Took {
        notes,
        todos,
        installed,
    }
}

/// A call nobody answers, one that is answered, one that is made.
fn calls(p: &mut Phone) {
    p.d.command(Command::CallIn {
        from: String::from("+15550111"),
    });
    p.rest(8);
    p.d.command(Command::Hangup);
    p.rest(8);
    p.d.command(Command::CallIn {
        from: String::from("+15550123"),
    });
    p.rest(8);
    p.press("send");
    p.rest(4);
    p.press("end");
    p.rest(4);
    p.press("end 5 5 5 0 1 9 9 send");
    p.rest(8);
    p.press("end");
    p.rest(4);
}

fn when(day: u8, hour: u8, minute: u8) -> Option<When> {
    When::new(2026, 12, day, hour, minute, 0)
}

/// Every list read, none of it missing.
fn lists(p: &mut Phone) -> Personal {
    let mut all = Personal::default();
    for list in List::ALL {
        let r = p.read(list);
        assert!(r.no_sim.is_none() && r.lost == 0, "{}: {r:?}", p.test);
        all.take(r.found);
    }
    all
}

/// Reads every list and holds it to what was written.
fn read(p: &mut Phone, took: Took) -> Personal {
    let test = p.test.clone();
    let all = lists(p);
    let c = all.contacts.as_deref().expect("contacts");
    let who: Vec<_> = c.iter().map(|c| (c.name.as_str(), c.keeper, c.location)).collect();
    let want = [
        ("Ada Example", Keeper::Phone, 1),
        ("Zoë Żak", Keeper::Phone, 41),
        ("Bob Sample", Keeper::Sim, 3),
    ];
    assert_eq!(who, want, "{test}");
    let numbers: Vec<_> = c[0].numbers.iter().map(|n| (n.kind, n.number.as_str())).collect();
    assert_eq!(
        numbers,
        [
            (NumberKind::Mobile, "+15550123"),
            (NumberKind::Home, "+15550124"),
            (NumberKind::Work, "+15550125"),
            (NumberKind::General, "+15550126"),
        ],
        "{test}"
    );
    assert_eq!(
        (
            c[0].emails.as_slice(),
            c[0].addresses.as_slice(),
            c[0].notes.as_slice(),
            c[0].urls.as_slice(),
            c[0].group.as_str()
        ),
        (
            &[String::from("ada@example.com")][..],
            &[String::from("1 Test Street, Testville")][..],
            &[String::from("=1+1, a note; really")][..],
            &[String::from("http://example.com/")][..],
            "Family"
        ),
        "{test}"
    );

    let m = all.messages.as_deref().expect("messages");
    let own: Vec<_> = m.iter().filter(|m| !m.prebuilt).collect();
    let said: Vec<_> = own
        .iter()
        .map(|m| (m.number.as_str(), m.text.as_str(), m.unread))
        .collect();
    assert_eq!(
        said,
        [
            ("+15550123", "Hello there", true),
            ("+15550177", "=2+2 is <i>four</i>", true),
            ("", "Gm", false),
            ("", "Ad", false),
        ],
        "{test}"
    );
    assert!(
        own[..2].iter().all(|m| m.keeper == Keeper::Sim && m.folder == "Inbox"),
        "{test}"
    );
    assert_eq!(
        (own[2].kind, own[2].keeper),
        (MessageKind::Draft, Keeper::Phone),
        "{test}"
    );
    assert!(own[2].time.is_some_and(|t| (t.year, t.day) == (2026, 7)), "{test}");
    // the templates: a person's own, and the ones that came with the phone
    let templates: Vec<_> = m.iter().map(|m| m.template).collect();
    let want: Vec<_> = m.iter().map(|m| m.prebuilt || m.text == "Ad").collect();
    assert_eq!(templates, want, "{test}");
    let came = m.len() - own.len();
    assert!(came >= 20, "{test}: {came} templates came with the phone");
    assert_eq!(
        m.iter().filter(|m| m.picture.is_some()).count(),
        10,
        "{test}: ten are pictures"
    );

    let cal = all.calendar.as_ref().expect("the calendar");
    let event = |text: &str| cal.events.iter().find(|e| e.text == text).expect("an entry");
    assert_eq!(cal.events.len(), 5, "{test}");
    let e = event("Project meeting");
    assert_eq!(
        (e.kind, e.detail.as_str(), e.start, e.end, e.alarm),
        (EventKind::Meeting, "Room 5", when(8, 10, 0), when(8, 11, 0), Some(15)),
        "{test}"
    );
    let e = event("Call Bob");
    assert_eq!(
        (e.kind, e.detail.as_str(), e.repeat, e.alarm),
        (EventKind::Call, "5550199", Some(Repeat::Hours(168)), None),
        "{test}"
    );
    let e = event("Ada Example");
    assert_eq!(
        (e.kind, e.repeat, e.born),
        (EventKind::Birthday, Some(Repeat::Yearly), Some(1990)),
        "{test}"
    );
    let e = event("At home");
    assert_eq!(
        (e.kind, e.start, e.end),
        (EventKind::Memo, when(24, 0, 0), when(26, 0, 0)),
        "{test}"
    );
    assert_eq!(event("Water the plants").kind, EventKind::Reminder, "{test}");
    // a to-do is due at its start, whatever its end says, and one written without a day has none
    let mut todos: Vec<_> = cal
        .todos
        .iter()
        .map(|t| (t.text.as_str(), t.due, t.priority, t.done))
        .collect();
    todos.sort_by_key(|t| t.0);
    let mut want = Vec::new();
    if took.todos {
        want.push(("Buy stamps", when(20, 12, 0), Priority::High, false));
        if took.installed {
            let due = When::new(2026, 9, 25, 12, 0, 0);
            want.push(("Renew the card", due, Priority::Medium, false));
        }
        want.push(("Return the book", None, Priority::Low, true));
    }
    assert_eq!(todos, want, "{test}");
    let said: Vec<_> = cal.notes.iter().map(|n| n.text.as_str()).collect();
    assert_eq!(
        said,
        if took.notes {
            &["Shopping: milk, <b>eggs</b>"][..]
        } else {
            &[]
        },
        "{test}"
    );

    called(&test, &all);
    all
}

/// [`calls`], each in its list, with its day.
fn called(test: &str, all: &Personal) {
    let calls = all.calls.as_deref().expect("the calls");
    let list: Vec<_> = calls.iter().map(|c| (c.list, c.number.as_str())).collect();
    assert_eq!(
        list,
        [
            (CallList::Missed, "+15550111"),
            (CallList::Received, "+15550123"),
            (CallList::Dialled, "5550199"),
        ],
        "{test}"
    );
    assert!(
        calls
            .iter()
            .all(|c| c.time.is_some_and(|t| (t.year, t.month, t.day) == (2026, 12, 7))),
        "{test}: {calls:?}"
    );
}

/// The SIM card's numbers (`ngfxe-part-sim`): the subscriber's and the card's.
const CARD: [&str; 2] = ["001010123456789", "8901010000000000000"];

/// The exported files, none with the phone's number `imei` or the card's.
fn packed(test: &str, all: &Personal, imei: &str) -> Vec<ExportFile> {
    let files = package(all, When::new(2026, 12, 7, 9, 0, 0).expect("a time"), false);
    assert_eq!(imei.len(), 15, "{test}: {imei}");
    for (f, id) in files
        .iter()
        .flat_map(|f| CARD.iter().chain([&imei]).map(move |id| (f, id)))
    {
        let holds = f.bytes.windows(id.len()).any(|w| w == id.as_bytes());
        assert!(!holds, "{test}: {} holds {id}", f.path);
    }
    files
}

/// The exported files, each by its format's rules.
fn exported(test: &str, all: &Personal, took: Took, imei: &str, keep: Option<&std::path::Path>) {
    let files = packed(test, all, imei);
    if let Some(dir) = keep {
        for f in &files {
            let at = dir.join(&f.path);
            std::fs::create_dir_all(at.parent().expect("a folder")).expect("a folder made");
            std::fs::write(at, &f.bytes).expect("a file kept");
        }
    }
    let text = |path: &str| {
        let f = files.iter().find(|f| f.path == path);
        String::from_utf8(f.unwrap_or_else(|| panic!("{test}: no {path}")).bytes.clone()).expect("UTF-8")
    };
    // each card by the reader the installs use
    let cards = text("Contacts.vcf");
    let each: Vec<_> = cards
        .split_inclusive("END:VCARD\r\n")
        .map(|c| ngfxe_content::versit::vcard(c.as_bytes()).expect("a card"))
        .collect();
    let who: Vec<_> = each.iter().map(|c| (c.name.as_str(), c.numbers.len())).collect();
    assert_eq!(who, [("Ada Example", 4), ("Zoë Żak", 1), ("Bob Sample", 1)], "{test}");
    let ics = text("Calendar.ics");
    for (line, n) in [
        ("BEGIN:VEVENT", 5),
        (
            "BEGIN:VTODO",
            if took.todos { 2 } else { 0 } + usize::from(took.installed),
        ),
        ("DUE:20261220T120000", usize::from(took.todos)),
        ("DUE:20260925T120000", usize::from(took.installed)),
        ("DTSTART:20261208T100000", 1),
        ("DTEND;VALUE=DATE:20261227", 1),
        ("RRULE:FREQ=WEEKLY", 1),
        ("DTSTART;VALUE=DATE:19900517", 1),
        ("STATUS:COMPLETED", usize::from(took.todos)),
    ] {
        assert_eq!(
            ics.split("\r\n").filter(|l| *l == line).count(),
            n,
            "{test}: {line}\n{ics}"
        );
    }
    let table = text("Messages/Messages.csv");
    assert!(
        table.contains("Ada Example,\"'+15550123\",Hello there,Yes,SIM card"),
        "{test}: {table}"
    );
    assert!(table.contains(",\"'=2+2 is <i>four</i>\","), "{test}: {table}");
    let page = text("Messages/Conversations.html");
    assert!(
        page.contains("=2+2 is &lt;i&gt;four&lt;/i&gt;") && !page.contains("<i>"),
        "{test}"
    );
    let calls = text("Calls/Calls.csv");
    assert!(calls.contains("Dialled,Bob Sample,5550199"), "{test}: {calls}");
    assert_eq!(files.iter().any(|f| f.path.starts_with("Notes/")), took.notes, "{test}");
}

/// A picture of one pixel, as long as a whole piece of a read ([`fs::PIECE`]): its end is found by asking past it.
fn pixel() -> Vec<u8> {
    let mut gif = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\xff\xff\xff\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;".to_vec();
    gif.resize(usize::from(fs::PIECE), 0);
    gif
}

impl Phone {
    fn fs(&mut self, payload: Vec<u8>) -> Answer {
        fs::answer(&self.ask(fs::PN_FILE, payload)).expect("a file system's answer")
    }

    /// A picture named `name` made in the Gallery's pictures, and what it is.
    fn make(&mut self, folder: &ngfxe_desc::content::FolderCaps, name: &str) -> FileRef {
        let made = When::new(2026, 12, 7, 10, 30, 0);
        if let Some(parent) = folder.id {
            let time = fs::FsTime {
                year: 2026,
                month: 12,
                day: 7,
                hour: 10,
                minute: 30,
                second: 0,
            };
            let Answer::Made { result: 1, id } = self.fs(fs::create(parent, name, 0x0002_0002, Some(time))) else {
                panic!("{}: no file made", self.test);
            };
            assert_eq!(self.fs(fs::write(id, 0, &pixel())), Answer::Written { result: 1 });
            let Answer::Details {
                result: 1,
                fs_type,
                size,
                ..
            } = self.fs(fs::details(id))
            else {
                panic!("{}: no details", self.test);
            };
            return FileRef {
                at: At::Id(id),
                name: name.to_owned(),
                parent: Some(parent),
                store_type: Some(fs_type),
                size: Some(size),
                time: made,
                crc: Some(fs::fs_crc16(&pixel())),
                holds: Vec::new(),
            };
        }
        let path = fs::path(folder.aliases, name);
        let Answer::Opened { result: 0, handle } = self.fs(fs::open_new(&path)) else {
            panic!("{}: no file opened", self.test);
        };
        self.fs(fs::path_write(handle, &pixel()));
        self.fs(fs::close(handle));
        let Answer::Listed {
            result: 0, size, time, ..
        } = self.fs(fs::list(&path))
        else {
            panic!("{}: not listed", self.test);
        };
        assert_eq!(size as usize, pixel().len(), "{}", self.test);
        FileRef {
            at: At::Path(path),
            name: name.to_owned(),
            parent: None,
            store_type: None,
            size: Some(size),
            time,
            crc: Some(fs::fs_crc16(&pixel())),
            holds: Vec::new(),
        }
    }

    fn delete(&mut self, f: &FileRef) -> FileDone {
        match self.job(Job::FsDelete(vec![f.clone()])) {
            Outcome::Deleted(Deleted { files }) => files[0],
            o => panic!("{}: {o:?}", self.test),
        }
    }
}

/// A file of the Gallery read, deleted, and its place taken by another.
fn files(p: &mut Phone) -> String {
    let caps =
        p.d.s
            .image_identity()
            .and_then(|id| ngfxe_catalogue::content_caps(&id.product, &id.version))
            .expect("the build's content facts");
    let folder = caps.folder(FsFolder::Graphics).expect("the Gallery's pictures");
    let first = p.make(folder, "First.gif");
    let got = p.job(Job::FsRead {
        file: first.clone(),
        limit: 10_000,
    });
    assert_eq!(got, Outcome::File(FileRead::Whole(pixel())), "{}", p.test);
    assert_eq!(p.delete(&first), FileDone::Deleted, "{}", p.test);
    assert_eq!(p.delete(&first), FileDone::Gone, "{}", p.test);
    let second = p.make(folder, "Other.gif");
    let again = match (&first.at, &second.at) {
        (At::Id(a), At::Id(b)) if a == b => "the next file made has a deleted one's number",
        (At::Id(_), At::Id(_)) => "the next file made has another number",
        _ => "by path",
    };
    // the reference to the first, at the second's place
    let stale = FileRef {
        at: second.at.clone(),
        ..first
    };
    assert_eq!(p.delete(&stale), FileDone::Changed, "{}", p.test);
    assert_eq!(p.delete(&second), FileDone::Deleted, "{}", p.test);
    again.to_owned()
}

fn trial(build: &str) {
    let test = format!("personal_data::{build}");
    let Some(die) = ngfxe_tests::selected_die_or_skip(&test, build) else {
        return;
    };
    let scratch = TempDir::in_or_fresh("NGFXE_PERSONAL_KEEP", build, &format!("personal-{build}"))
        .unwrap_or_else(|e| panic!("{test}: a scratch directory: {e}"));
    let mut p = Phone::open(&test, build, &die);
    let took = write(&mut p, build);
    let first = read(&mut p, took);
    // read again: nothing was marked, cleared or moved by the first
    assert_eq!(read(&mut p, took), first, "{test}");
    let Outcome::GnokiiIdentity(who) = p.job(Job::Identify {
        dialect: Dialect::Gnokii,
        boot_timeout: Duration::ZERO,
    }) else {
        panic!("{test}: no identity")
    };
    exported(&test, &first, took, &who.imei, scratch.kept().then_some(scratch.path()));
    let again = files(&mut p);
    say(&format!(
        "{test}: PASS ({} its notes, {} its to-dos, {} one from a calendar file; {again})",
        if took.notes { "with" } else { "without" },
        if took.todos { "with" } else { "without" },
        if took.installed { "with" } else { "without" }
    ));
}

/// An entry of an older phone's calendar, written at the next free place in the form it is read in (`cal::older`): `body`
/// is the entry from its kind on.
fn write_older_entry(p: &mut Phone, message: u8, body: &[u8]) {
    let place = p.ask(cal::PN_CALENDAR, isi::request(0x31, &[]));
    let a = p.ask(cal::PN_CALENDAR, isi::request(message, &[&place[4..6], body].concat()));
    assert_eq!((a[3], a[6]), (message + 1, 0), "{}: {a:02X?}", p.test);
}

/// Puts on an older phone what each of its lists is read for.
fn write_older(p: &mut Phone) {
    set_clock(p);
    write_contact(
        p,
        5,
        1,
        &[
            (0x07, words("Ada Example")),
            (0x0B, number(3, "+15550123")),
            (0x0B, number(2, "+15550124")),
            (0x08, words("ada@example.com")),
        ],
    );
    write_contact(p, 6, 3, &[(0x07, words("Bob Sample")), (0x0B, number(0x0A, "5550199"))]);
    let day = |kind: u8, day: u8| vec![kind, 0, 7, 0xEA, 12, day];
    // 10:00, an alarm 15 minutes before; 12:00, no alarm, every week, with a number; a day's
    let meeting = [day(1, 8), vec![10, 0, 0, 15, 0, 0, 7, 0], ucs2("Project")].concat();
    let call = [
        day(2, 20),
        vec![12, 0, 0xFF, 0xFF, 0, 168, 8, 7],
        ucs2("Call Bob5550199"),
    ]
    .concat();
    let memo = [day(8, 24), vec![0, 0, 7, 0], ucs2("At home")].concat();
    for (message, body) in [(0x01, meeting), (0x03, call), (0x07, memo)] {
        write_older_entry(p, message, &body);
    }
    // a to-do over the service is refused in each form that was tried: the menu's *To-do list*, *Options*, *Add*, "Gm",
    // *Options*, *Save*, and the priority it offers, medium
    p.press("lsk 7 lsk lsk lsk 4 6 lsk lsk lsk");
    p.rest(4);
    p.press("end end");
    p.rest(2);
    p.d.command(Command::SmsIn {
        from: String::from("+15550123"),
        text: String::from("Hello there"),
    });
    p.rest(12);
    calls(p);
}

/// Reads an older phone's lists and holds them to [`write_older`].
fn read_older(p: &mut Phone) -> Personal {
    let test = p.test.clone();
    let all = lists(p);
    let c = all.contacts.as_deref().expect("contacts");
    let who: Vec<_> = c.iter().map(|c| (c.name.as_str(), c.keeper, c.location)).collect();
    assert_eq!(
        who,
        [("Ada Example", Keeper::Phone, 1), ("Bob Sample", Keeper::Sim, 3)],
        "{test}"
    );
    let numbers: Vec<_> = c[0].numbers.iter().map(|n| (n.kind, n.number.as_str())).collect();
    assert_eq!(
        (numbers.as_slice(), c[0].emails.as_slice()),
        (
            &[(NumberKind::Mobile, "+15550123"), (NumberKind::Home, "+15550124")][..],
            &[String::from("ada@example.com")][..]
        ),
        "{test}"
    );
    let m = all.messages.as_deref().expect("messages");
    let said: Vec<_> = m
        .iter()
        .filter(|m| !m.prebuilt)
        .map(|m| (m.number.as_str(), m.text.as_str(), m.unread))
        .collect();
    assert_eq!(said, [("+15550123", "Hello there", true)], "{test}");

    let cal = all.calendar.as_ref().expect("the calendar");
    let event = |text: &str| cal.events.iter().find(|e| e.text == text).expect("an entry");
    assert_eq!((cal.events.len(), cal.notes.len()), (3, 0), "{test}");
    let e = event("Project");
    assert_eq!(
        (e.kind, e.start, e.alarm, e.repeat),
        (EventKind::Meeting, when(8, 10, 0), Some(15), None),
        "{test}"
    );
    let e = event("Call Bob");
    assert_eq!(
        (e.kind, e.detail.as_str(), e.start, e.alarm, e.repeat),
        (
            EventKind::Call,
            "5550199",
            when(20, 12, 0),
            None,
            Some(Repeat::Hours(168))
        ),
        "{test}"
    );
    let e = event("At home");
    assert_eq!((e.kind, e.start), (EventKind::Memo, when(24, 0, 0)), "{test}");
    let todos: Vec<_> = cal.todos.iter().map(|t| (t.text.as_str(), t.priority)).collect();
    assert_eq!(todos, [("Gm", Priority::Medium)], "{test}");
    called(&test, &all);
    all
}

/// An older phone's lists, twice the same.
fn older_trial(build: &str) {
    let test = format!("personal_data::{build}");
    let Some(die) = ngfxe_tests::selected_die_or_skip(&test, build) else {
        return;
    };
    let mut p = Phone::open(&test, build, &die);
    write_older(&mut p);
    let first = read_older(&mut p);
    assert_eq!(read_older(&mut p), first, "{test}");
    say(&format!("{test}: PASS (an older calendar and to-do list)"));
}

/// The contacts the phone's memory has in `area`; `None` while it writes them.
fn stored(p: &Phone, area: &Range<usize>) -> Option<Vec<Contact>> {
    let (all, lost) = store::contacts(&p.d.flash()[area.clone()])?;
    assert_eq!(lost, 0, "{}", p.test);
    Some(all)
}

/// The contact at `location` written over the cable, with the memory read after each millisecond of it and of what the
/// phone does after: what was there before (`old`), nothing while the phone writes, and then the new list alone. That
/// list, and how often there was nothing.
fn changed(p: &mut Phone, area: &Range<usize>, old: &[Contact], location: u16, name: &str) -> (Vec<Contact>, u32) {
    let job = Job::WritePhonebook {
        memory: Memory::Phone,
        location,
        name: name.to_owned(),
        number: String::from("*21#p5"),
    };
    let now = guest_of(&p.d.s);
    let (id, open) = p.d.links.job(job, now).expect("a cable");
    if let Some(c) = open {
        p.d.command(c);
    }
    let (mut new, mut none, mut left) = (None, 0, 3_000);
    while left > 0 {
        p.d.slice(p.d.link_step);
        let ended = |u: &Update| matches!(u, Update::Finished { id: i, .. } if *i == id);
        left -= u32::from(p.d.ups.iter().any(|(_, u)| ended(u)));
        match (stored(p, area), &new) {
            (None, _) => none += 1,
            (Some(all), None) if all != old => new = Some(all),
            (Some(all), None) => assert_eq!(all, old, "{}", p.test),
            (Some(all), Some(new)) => assert_eq!(&all, new, "{}: it goes back", p.test),
        }
    }
    (new.unwrap_or_else(|| panic!("{}: nothing changed", p.test)), none)
}

/// The lists of a phone that gives a PC its own contacts alone: those, twice the same, and exported, and the same in its
/// memory, where one deleted by hand is no more; and a call nobody answered, which it counts and does not give.
fn own_trial(build: &str) {
    let test = format!("personal_data::{build}");
    let Some(die) = ngfxe_tests::selected_die_or_skip(&test, build) else {
        return;
    };
    let mut p = Phone::open(&test, build, &die);
    // its store of records in its flash (its description names the 1600's)
    let area = if build == "rh64-v0702" {
        0x003C_0000..0x003F_0000
    } else {
        0x001F_0000..0x001F_C000
    };
    assert_eq!(stored(&p, &area), Some(Vec::new()), "{test}: a new phone's");
    let own = [
        (1, "Ada Example", "+15550123"),
        (4, "Aaron", "5550104"),
        (7, "Bob Sample", "5550199"),
    ];
    for (location, name, tel) in own {
        write_contact(&mut p, 5, location, &[(0x07, words(name)), (0x0B, number(0x0A, tel))]);
    }
    p.rest(3);
    // the first of its list deleted by hand, and so in neither of the two below. The 1600: a key that wakes the display,
    // the list, *Options*, *Delete*, *OK*; the others: *Menu*, *Contacts*, *Delete*, *One by one*, *Delete*, *OK*
    p.press(if build == "rh64-v0702" {
        "lsk down lsk down down lsk lsk lsk"
    } else {
        "select down select down down select select select select"
    });
    p.rest(3);
    p.press(if build == "rh64-v0702" {
        "end"
    } else {
        "clear clear clear clear"
    });
    p.d.command(Command::CallIn {
        from: String::from("+15550111"),
    });
    p.rest(8);
    p.d.command(Command::Hangup);
    p.rest(8);
    let read = |p: &mut Phone| {
        let r = p.read(List::Calls);
        assert_eq!((r.no_sim, r.lost, r.found.calls), (None, 1, Some(Vec::new())), "{test}");
        let r = p.read(List::Contacts);
        assert_eq!((r.no_sim, r.lost), (Some(NoSim::NotGiven), 0), "{test}");
        r.found
    };
    let first = read(&mut p);
    let c = first.contacts.as_deref().expect("contacts");
    let who: Vec<_> = c.iter().map(|c| (c.name.as_str(), c.keeper, c.location)).collect();
    let want = [("Ada Example", Keeper::Phone, 1), ("Bob Sample", Keeper::Phone, 7)];
    assert_eq!(who, want, "{test}");
    let numbers: Vec<_> = c.iter().flat_map(|c| &c.numbers).collect();
    let numbers: Vec<_> = numbers.iter().map(|n| (n.kind, n.number.as_str())).collect();
    let want = [(NumberKind::General, "+15550123"), (NumberKind::General, "5550199")];
    assert_eq!(numbers, want, "{test}");
    assert_eq!(read(&mut p), first, "{test}");
    // the same in its memory
    let mut kept = stored(&p, &area).expect("a store at rest");
    assert_eq!(kept, c, "{test}: its memory");
    let mut none = 0;
    for (location, name) in [(7, "Bob Two"), (2, "J\u{f6}rg"), (1, "\u{417}\u{43e}\u{44f}")] {
        let (new, n) = changed(&mut p, &area, &kept, location, name);
        let at = |all: &[Contact]| all.iter().find(|c| c.location == location).cloned();
        let is = at(&new).expect("the new one");
        assert_eq!(
            (is.name.as_str(), is.numbers[0].number.as_str()),
            (name, "*21#p5"),
            "{test}"
        );
        let rest = |all: &[Contact]| {
            all.iter()
                .filter(|c| c.location != location)
                .cloned()
                .collect::<Vec<_>>()
        };
        assert_eq!(rest(&new), rest(&kept), "{test}");
        (kept, none) = (new, none + n);
    }
    // the phone gives what its memory has
    let given = p.read(List::Contacts).found.contacts;
    assert_eq!(given.as_deref(), Some(&kept[..]), "{test}");
    // the IMEI asked for by itself: together with the version, as gnokii asks, the 1100's and the 2300's link stalls
    let a = p.ask(0x1B, vec![0, 1, 0, 0x00, 0x41]);
    let imei: String = a[10..].iter().take(15).map(|b| char::from(*b)).collect();
    let files = packed(&test, &first, &imei);
    let cards = files.iter().find(|f| f.path == "Contacts.vcf").expect("the contacts");
    let cards = String::from_utf8_lossy(&cards.bytes);
    assert_eq!(cards.matches("END:VCARD\r\n").count(), 2, "{test}");
    say(&format!(
        "{test}: PASS (its own contacts; {none} ms of three changes with none)"
    ));
}

/// Personal data on the 8310's die.
#[test]
#[ignore = "a firmware trial: the default tier's personal-data step (cargo xtask validate --tier default)"]
fn personal_data_on_nhm7_v0620() {
    older_trial("nhm7-v0620");
}

/// Personal data on the 1100's die.
#[test]
#[ignore = "a firmware trial: the default tier's personal-data step (cargo xtask validate --tier default)"]
fn personal_data_on_rh18_v0811() {
    own_trial("rh18-v0811");
}

/// Personal data on the 2300's die.
#[test]
#[ignore = "a firmware trial: the default tier's personal-data step (cargo xtask validate --tier default)"]
fn personal_data_on_rm4_v0811() {
    own_trial("rm4-v0811");
}

/// Personal data on the 1600's die.
#[test]
#[ignore = "a firmware trial: the default tier's personal-data step (cargo xtask validate --tier default)"]
fn personal_data_on_rh64_v0702() {
    own_trial("rh64-v0702");
}

macro_rules! trials {
    ($($t:ident => $build:literal;)*) => {
        $(
            #[doc = concat!("Personal data on the ", $build, " die.")]
            #[test]
            #[ignore = "a firmware trial: the default tier's personal-data step (cargo xtask validate --tier default)"]
            fn $t() {
                trial($build);
            }
        )*
    };
}

trials! {
    personal_data_on_rh20_0634 => "rh20-0634";
    personal_data_on_rm37_0440 => "rm37-0440";
    personal_data_on_nhl4jx_v0541 => "nhl4jx-v0541";
    personal_data_on_rh37_v0622 => "rh37-v0622";
    personal_data_on_npl5_v0317 => "npl5-v0317";
    personal_data_on_rm30_v0522 => "rm30-v0522";
    personal_data_on_rm30_v0352 => "rm30-v0352";
    personal_data_on_rh19_v0631 => "rh19-v0631";
}

#[cfg(feature = "tiku")]
trials! {
    personal_data_on_rh12_v0550 => "rh12-v0550";
}
