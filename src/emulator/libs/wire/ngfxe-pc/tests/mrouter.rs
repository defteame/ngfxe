// SPDX-License-Identifier: MPL-2.0

//! A phone's mRouter login, played through the PC's end of the line: PPP, the name server, the login on port 3004; work
//! on its files and its calendar, with the services behind port 3000, and on its contacts, behind port 3002.

#[path = "support/agnda.rs"]
mod agnda;
#[path = "support/contpro.rs"]
mod contpro;
#[path = "support/scrfs.rs"]
mod scrfs;
#[path = "support/symbian.rs"]
mod symbian;

use core::time::Duration;

use agnda::Agnda;
use contpro::Contpro;
use ngfxe_media::personal::{Event, EventKind, Todo, When};
use ngfxe_pc::files::{Drive, Entry, FileAnswer, FileStep};
use ngfxe_pc::io::Task;
use ngfxe_pc::mrouter::calendar::{self, CalendarAnswer, CalendarStep};
use ngfxe_pc::mrouter::contacts::{self, ContactAnswer, ContactStep};
use ngfxe_pc::mrouter::{Options, Service, Session, files};
use ngfxe_pc::{Error, Io};
use scrfs::Scrfs;
use symbian::{Phone, Quirk};

const MS: Duration = Duration::from_millis(1);

/// Runs the PC's `task` against `phone` until it ends, the line's clock jumping to the next deadline when both are
/// silent.
fn run<T>(io: &Io, mut task: Task<T>, phone: &mut Phone) -> T {
    let mut now = io.now();
    for _ in 0..10_000 {
        if let Some(v) = task.poll(io) {
            return v;
        }
        let heard = io.output();
        let said = phone.hears(now, &heard);
        if said.is_empty() && heard.is_empty() {
            let due = [io.deadline(), phone.next_due()].into_iter().flatten().min();
            now = due.expect("somebody waits for something").max(now + MS);
            io.tick(now);
        } else {
            now += MS;
            io.input(now, &said);
        }
    }
    panic!("neither side comes to an end");
}

fn login(io: &Io, phone: &mut Phone) -> Result<(ngfxe_pc::mrouter::Details, Vec<String>), Error> {
    io.keep_notes(true);
    let line = io.clone();
    let task = Task::new(async move {
        let login = Session::login(line, Options { log: None, seed: 7 }, Duration::from_secs(60));
        let s = Box::pin(login).await?;
        Ok(s.details().cloned().expect("a session has its details"))
    });
    run(io, task, phone).map(|d| (d, io.take_notes()))
}

#[test]
fn a_phone_logs_in_and_says_what_it_is() {
    let io = Io::new(Duration::ZERO);
    let mut phone = Phone::new(Quirk::None);
    let (d, notes) = login(&io, &mut phone).expect("a login");
    assert_eq!(
        (&*d.name, &*d.model, &*d.system, &*d.line),
        ("My phone", "UID=0x101fxxxx", "SymbianOS", "Infrared")
    );
    let service = |name: &str, port| Service {
        name: name.into(),
        port,
    };
    assert_eq!(
        d.services,
        [
            service("ECTCPADAPTER", 3000),
            service("CONTPRO", 3002),
            service("BACKUPPRO", 3003)
        ]
    );
    // the address and the name server the PC gave
    assert_eq!((phone.address, phone.server), ([10, 65, 0, 2], [10, 65, 0, 1]));
    assert_eq!(phone.hello, Some([0x20, 0x00, 0x02, 0x00]), "four octets came back");
    // what tells one handset from another is in no line and no result
    let all = format!("{d:?}{notes:?}");
    assert!(!all.contains("secret-machine") && !all.contains("0011223344"), "{all}");
}

#[test]
fn a_name_and_a_password_are_taken_and_not_kept() {
    let io = Io::new(Duration::ZERO);
    let mut phone = Phone::new(Quirk::Password);
    let (_, notes) = login(&io, &mut phone).expect("a login");
    assert!(phone.accepted, "the phone was told that they are right");
    assert!(notes.iter().any(|n| n.contains("not kept")));
    assert!(
        !notes.iter().any(|n| n.contains("someone") || n.contains("zebra")),
        "{notes:?}"
    );
}

#[test]
fn a_lost_frame_is_made_good() {
    for lost in 0..12 {
        let io = Io::new(Duration::ZERO);
        let mut phone = Phone::new(Quirk::Loses(lost));
        let (d, _) = login(&io, &mut phone).unwrap_or_else(|e| panic!("frame {lost} lost: {e}"));
        assert_eq!(d.services.len(), 3, "frame {lost}");
    }
}

#[test]
fn a_silent_phone_is_given_up_with_how_far_it_came() {
    let io = Io::new(Duration::ZERO);
    let e = login(&io, &mut Phone::new(Quirk::Silent)).expect_err("nobody there");
    assert_eq!(e.to_string(), "the phone did not start PPP");
    let io = Io::new(Duration::ZERO);
    let e = login(&io, &mut Phone::new(Quirk::StopsAfterName)).expect_err("no login");
    assert_eq!(
        e.to_string(),
        "the phone asked for the PC's address and did not connect to it"
    );
}

/// The answers to `steps` from a phone whose files are `have`.
fn steps(have: Scrfs, steps: Vec<FileStep>) -> (Result<Vec<FileAnswer>, Error>, Scrfs) {
    let io = Io::new(Duration::ZERO);
    let mut phone = Phone::new(Quirk::None);
    phone.files = have;
    let line = io.clone();
    let task = Task::new(async move { files::on(line, 7, &steps, Duration::from_secs(60)).await });
    let done = run(&io, task, &mut phone);
    (done, phone.files)
}

fn write(path: &str, data: &[u8], make: bool, replace: bool) -> FileStep {
    FileStep::Write {
        path: path.into(),
        data: data.to_vec(),
        make,
        replace,
        modified: None,
    }
}

fn read(path: &str) -> FileStep {
    FileStep::Read {
        path: path.into(),
        limit: 100_000,
    }
}

fn list(path: &str) -> FileStep {
    FileStep::List { path: path.into() }
}

fn refused(what: &str, code: i32) -> FileAnswer {
    FileAnswer::Refused {
        what: what.into(),
        code: code.cast_unsigned(),
    }
}

#[test]
fn the_drives_and_what_is_in_a_folder() {
    let have = Scrfs::new(&[
        ("C:\\Nokia\\a.txt", b"one"),
        ("C:\\Nokia\\A longer name.txt", b"three"),
        ("C:\\Nokia\\\u{0417}\u{0432}.txt", b""),
        ("C:\\Nokia\\Images\\b.jpg", b"b"),
    ]);
    let (a, _) = steps(
        have,
        vec![FileStep::Drives, list("C:/Nokia"), list("C:\\None"), list("E:")],
    );
    let a = a.expect("a session");
    let drive = |path: &str, name: Option<&str>, size: u64, writable| Drive {
        path: path.into(),
        name: name.map(Into::into),
        size: Some(size << 20),
        free: Some(1_000_000),
        writable: Some(writable),
    };
    assert_eq!(
        a[0],
        FileAnswer::Drives(vec![
            drive("C:", None, 7, true),
            drive("E:", Some("My card"), 32, true),
            drive("Z:", None, 16, false),
        ]),
        "D: does not answer for its volume"
    );
    let entry = |name: &str, size: Option<u64>| Entry {
        name: name.into(),
        folder: size.is_none(),
        size,
        modified: Some("20040921T120000Z".into()),
        permissions: Some("RWD".into()),
    };
    assert_eq!(
        a[1],
        FileAnswer::Entries(vec![
            entry("A longer name.txt", Some(5)),
            entry("a.txt", Some(3)),
            entry("Images", None),
            entry("\u{0417}\u{0432}.txt", Some(0)),
        ])
    );
    assert_eq!(a[2], refused("looking into 'C:\\None'", -12));
    assert_eq!(a[3], FileAnswer::Entries(Vec::new()));
}

#[test]
fn files_go_both_ways_whole() {
    let long: Vec<u8> = (0..50_000u32).map(|k| ((k * 7) >> 3) as u8).collect();
    let (a, phone) = steps(
        Scrfs::new(&[("C:\\Old.bin", &long)]),
        vec![
            read("C:/Old.bin"),
            write("E:/New/Deeper/long.bin", &long, true, false),
            read("E:/New/Deeper/long.bin"),
            write("E:/None/long.bin", &long, false, false),
            write("C:/old.BIN", b"another", true, false),
            write("C:/old.BIN", b"another", true, true),
            read("C:/Old.bin"),
            write("C:/empty", b"", true, false),
            FileStep::Read {
                path: "E:/New/Deeper/long.bin".into(),
                limit: 49_999,
            },
        ],
    );
    let a = a.expect("a session");
    let bytes = |b: &[u8]| FileAnswer::Bytes(b.to_vec());
    assert_eq!(
        a,
        [
            bytes(&long),
            FileAnswer::Done,
            bytes(&long),
            refused("writing 'E:/None/long.bin'", -12),
            FileAnswer::Exists,
            FileAnswer::Done,
            bytes(b"another"),
            FileAnswer::Done,
            FileAnswer::TooLarge,
        ]
    );
    assert_eq!(phone.tree["c:\\empty"].1.as_deref(), Some(&b""[..]));
}

#[test]
fn names_folders_and_what_the_phone_does_not_let_go() {
    let mut have = Scrfs::new(&[("C:\\A\\one.txt", b"1"), ("C:\\A\\Contacts.cdb", b"2")]);
    have.held = vec!["c:\\a\\contacts.cdb".into()];
    have.room = 100;
    let path = |p: &str| p.into();
    let (a, phone) = steps(
        have,
        vec![
            FileStep::Rename {
                path: path("C:/A/one.txt"),
                name: "two.txt".into(),
            },
            read("C:/A/Contacts.cdb"),
            FileStep::Delete {
                path: path("C:/A/Contacts.cdb"),
            },
            FileStep::Delete {
                path: path("C:/A/one.txt"),
            },
            FileStep::RemoveFolder { path: path("C:/A") },
            FileStep::MakeFolder { path: path("C:/B/C/") },
            FileStep::MakeFolder { path: path("C:/B/C") },
            FileStep::RemoveFolder { path: path("C:/B/C") },
            write("C:/B/large.bin", &[0; 101], false, false),
            write("Z:/x", b"", false, false),
            FileStep::Open { path: path("C:/A") },
        ],
    );
    assert_eq!(
        a.expect("a session"),
        [
            FileAnswer::Done,
            FileAnswer::InUse,
            FileAnswer::InUse,
            refused("deleting 'C:/A/one.txt'", -1),
            FileAnswer::InUse,
            FileAnswer::Done,
            FileAnswer::Done,
            FileAnswer::Done,
            refused("writing 'C:/B/large.bin'", -26),
            refused("writing 'Z:/x'", -21),
            FileAnswer::NotOffered,
        ]
    );
    let left: Vec<&str> = phone.tree.values().map(|f| f.0.as_str()).collect();
    assert_eq!(
        left,
        ["C:\\A", "C:\\A\\Contacts.cdb", "C:\\A\\two.txt", "C:\\B"],
        "no part of a file that did not fit is left"
    );
    assert_eq!(files::words((-26i32).cast_unsigned()), "the phone's memory is full");
}

#[test]
fn a_phone_without_the_service_says_so() {
    let mut have = Scrfs::new(&[]);
    have.start = -1;
    let (a, _) = steps(have, vec![FileStep::Drives]);
    assert_eq!(
        a.expect_err("no service").to_string(),
        "the phone did not start its file service: its error number is -1"
    );
}

/// The answers to `steps` from a phone whose contacts are `have`.
fn with_contacts(have: Contpro, steps: Vec<ContactStep>) -> (Result<Vec<ContactAnswer>, Error>, Contpro) {
    let io = Io::new(Duration::ZERO);
    let mut phone = Phone::new(Quirk::None);
    phone.contacts = have;
    let line = io.clone();
    let task = Task::new(async move { contacts::on(line, 7, &steps, Duration::from_secs(60)).await });
    let r = run(&io, task, &mut phone);
    (r, phone.contacts)
}

/// A phone with `n` contacts.
fn contacts_of(n: u32) -> Contpro {
    Contpro {
        all: (1..=n)
            .map(|k| (k, format!("N:Example;Ada {k}\r\nTEL;CELL:{k}\r\n")))
            .collect(),
        last: n,
        ..Contpro::default()
    }
}

#[test]
fn contacts_are_read_added_changed_and_deleted() {
    let card = |name: &str, uid: &str| {
        format!("BEGIN:VCARD\r\nVERSION:2.1\r\nN:Example;{name}\r\n{uid}END:VCARD\r\n").into_bytes()
    };
    let (r, phone) = with_contacts(
        contacts_of(95),
        vec![
            ContactStep::List,
            ContactStep::Add { card: card("New", "") },
            ContactStep::Change {
                location: 7,
                card: card("Changed", "UID:from elsewhere\r\n"),
            },
            ContactStep::Delete { location: 90 },
            ContactStep::Delete { location: 90 },
            ContactStep::Change {
                location: 90,
                card: card("Nobody", ""),
            },
        ],
    );
    let r = r.expect("the service");
    let ContactAnswer::Contacts(all) = &r[0] else {
        panic!("{:?}", r[0]);
    };
    assert_eq!(all.len(), 95, "three packs");
    assert_eq!(
        (all[94].contact.location, all[94].contact.name.as_str()),
        (95, "Ada 95 Example")
    );
    assert_eq!(all[94].contact.numbers[0].number, "95");
    let one = |a: &ContactAnswer| match a {
        ContactAnswer::Contacts(c) if c.len() == 1 => (c[0].contact.location, c[0].contact.name.clone()),
        a => panic!("{a:?}"),
    };
    assert_eq!(one(&r[1]), (96, "New Example".into()));
    assert_eq!(one(&r[2]), (7, "Changed Example".into()));
    let has = &phone.all.iter().find(|c| c.0 == 7).expect("the contact").1;
    assert_eq!(has, "N:Example;Changed\r\n", "the number it had is not in the new card");
    assert_eq!(
        r[3..],
        [ContactAnswer::Done, ContactAnswer::NotFound, ContactAnswer::NotFound]
    );
    let left: Vec<u32> = phone.all.iter().map(|c| c.0).collect();
    assert_eq!((left.len(), left.contains(&90)), (95, false));
}

#[test]
fn a_phone_without_contacts_and_one_that_refuses() {
    let (r, _) = with_contacts(Contpro::default(), vec![ContactStep::List]);
    assert_eq!(r, Ok(vec![ContactAnswer::Contacts(Vec::new())]));
    let refuses = Contpro {
        error: -21,
        ..Contpro::default()
    };
    let (r, _) = with_contacts(refuses, vec![ContactStep::List]);
    assert_eq!(
        r.expect_err("no contacts").to_string(),
        "the phone did not open its contacts: its error number is -21"
    );
}

/// The answers to `steps` from a phone whose calendar is `have`.
fn with_calendar(have: Agnda, steps: Vec<CalendarStep>) -> (Result<Vec<CalendarAnswer>, Error>, Agnda) {
    let io = Io::new(Duration::ZERO);
    let mut phone = Phone::new(Quirk::None);
    phone.agenda = Some(have);
    let line = io.clone();
    let task = Task::new(async move { calendar::on(line, 7, &steps, Duration::from_secs(60)).await });
    let r = run(&io, task, &mut phone);
    (r, phone.agenda.expect("the calendar"))
}

#[test]
fn a_calendar_is_changed() {
    let event = |location, text: &str| Event {
        location,
        kind: EventKind::Meeting,
        text: text.into(),
        start: When::parse("2004-01-02T09:05:00"),
        ..Event::default()
    };
    let todo = |location, done| Todo {
        location,
        text: "Bread".into(),
        due: When::parse("2004-01-02T00:00:00"),
        done,
        ..Todo::default()
    };
    // more than a block
    let long = "Many words. ".repeat(400);
    let (r, phone) = with_calendar(
        Agnda::new(&[0x1000_0077], 3),
        vec![
            CalendarStep::Add { event: event(0, &long) },
            CalendarStep::AddTodo { todo: todo(0, false) },
            CalendarStep::Add {
                event: event(0, "Short"),
            },
            CalendarStep::Add {
                event: event(0, "No room"),
            },
            CalendarStep::Change {
                event: event(3, "Later"),
            },
            CalendarStep::ChangeTodo { todo: todo(2, true) },
            CalendarStep::Change {
                event: event(9, "Later"),
            },
            CalendarStep::Delete { location: 1 },
            CalendarStep::Delete { location: 1 },
            CalendarStep::Add {
                event: Event::default(),
            },
        ],
    );
    let at = |location| CalendarAnswer::At { location };
    assert_eq!(
        r.expect("the service"),
        [
            at(1),
            at(2),
            at(3),
            CalendarAnswer::Full,
            at(3),
            at(2),
            CalendarAnswer::NotFound,
            CalendarAnswer::Done,
            CalendarAnswer::NotFound,
            CalendarAnswer::NotOffered,
        ]
    );
    let has = |k: usize, what: &[u8]| phone.all[k].1.windows(what.len()).any(|w| w == what);
    assert_eq!(phone.all.iter().map(|e| e.0).collect::<Vec<_>>(), [2, 3]);
    assert!(
        has(0, b"Bread") && has(0, &0x1000_0077u32.to_le_bytes()),
        "in the phone's list"
    );
    assert!(has(1, b"Later") && !has(1, b"Short"));
}

#[test]
fn a_calendar_that_does_not_open_and_one_without_a_list_of_to_dos() {
    let mut shut = Agnda::default();
    shut.start = -14;
    let (r, _) = with_calendar(shut, Vec::new());
    assert_eq!(
        r.expect_err("no calendar").to_string(),
        "the phone did not open its calendar: its error number is -14"
    );
    let todo = Todo {
        due: When::parse("2004-01-02T00:00:00"),
        ..Todo::default()
    };
    let (r, _) = with_calendar(Agnda::default(), vec![CalendarStep::AddTodo { todo }]);
    assert_eq!(r, Ok(vec![CalendarAnswer::NotOffered]));
}
