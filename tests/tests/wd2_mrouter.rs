// SPDX-License-Identifier: MPL-2.0

//! The 6600 as the maker's PC software had it, over infrared: a computer looks at its files, contacts and calendar and
//! changes them (mRouter, `ngfxe_pc::mrouter`). Needs `--features wd2` and the die in the die cache (`NGFXE_CACHE`;
//! `ngfxe factory build nhl10-v5.53.0` makes it): a loud skip without it.
//!
//! The die its build pins, started for the first time as an app starts it, with a memory card, the network on the air
//! and the DSP's own code running (LLE mode). The computer is the apps' ([`Computer`]). Infrared goes on by the menu;
//! from there the phone calls the computer by itself. The trial holds:
//!
//! - the drives are the phone's own and the card, and what was on the card is read with its time;
//! - on either drive a file longer than a packet comes back byte for byte, is renamed and deleted, and a folder that is
//!   not empty stays;
//! - a contact is added, read, changed so that nothing of the old one stays, and deleted;
//! - a meeting that comes every week, with an alarm, is added, changed and deleted.
//!
//! It prints the counts, never a pixel. No firmware byte is kept.

use std::time::Duration;

use ngfxe_app_files::PhoneTime;
use ngfxe_app_files::card::{Given, SECTORS_32_MB, new_card};
use ngfxe_media::personal::{Event, EventKind, Number, NumberKind, Repeat, When};
use ngfxe_pc::files::{FileAnswer, FileStep, Service};
use ngfxe_pc::mrouter::calendar::{CalendarAnswer, CalendarStep};
use ngfxe_pc::mrouter::contacts::{ContactAnswer, ContactStep};
use ngfxe_pc::{Job, Outcome, Transport};
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::soak::SECOND;
use ngfxe_tests::wd2::pc::Computer;
use ngfxe_tests::wd2::phone::{HOLD, Phone, Start, panel_took_all};
use ngfxe_tests::{fail, read_image};

/// The build.
const BUILD: &str = "nhl10-v5.53.0";
/// How long the phone may take to call the computer, and for all of a job's steps.
const LOOK: Duration = Duration::from_secs(60);
const DONE_BY: u64 = 240 * SECOND;

/// Runs `job` on the computer in front of the phone, to its end.
fn done(p: &mut Phone, job: Job) -> Result<Outcome, Failed> {
    let what = job.what();
    let pc = p.pc.as_mut().ok_or_else(|| fail("no computer"))?;
    pc.job(job);
    p.until(&what, DONE_BY, |p| p.pc.as_ref().is_some_and(|pc| !pc.ended.is_empty()))?;
    let pc = p.pc.as_mut().ok_or_else(|| fail("no computer"))?;
    let ended = pc.ended.remove(0);
    ended.map_err(|e| fail(format!("{what}: {e}; it said {:?}", pc.said)))
}

fn files(p: &mut Phone, steps: Vec<FileStep>) -> Result<Vec<FileAnswer>, Failed> {
    let job = Job::Files {
        on: Transport::Irda,
        service: Service::MRouter,
        steps,
        obex_max: 0,
        timeout: LOOK,
    };
    match done(p, job)? {
        Outcome::Files(all) => Ok(all),
        o => Err(fail(format!("another outcome: {o:?}"))),
    }
}

fn contacts(p: &mut Phone, steps: Vec<ContactStep>) -> Result<Vec<ContactAnswer>, Failed> {
    let job = Job::Contacts {
        on: Transport::Irda,
        steps,
        timeout: LOOK,
    };
    match done(p, job)? {
        Outcome::Contacts(all) => Ok(all),
        o => Err(fail(format!("another outcome: {o:?}"))),
    }
}

fn dates(p: &mut Phone, steps: Vec<CalendarStep>) -> Result<Vec<CalendarAnswer>, Failed> {
    let job = Job::Calendar {
        on: Transport::Irda,
        steps,
        timeout: LOOK,
    };
    match done(p, job)? {
        Outcome::Calendar(all) => Ok(all),
        o => Err(fail(format!("another outcome: {o:?}"))),
    }
}

/// A file's bytes, no two rows alike.
fn body(n: u32) -> Vec<u8> {
    (0..n).map(|i| (i * 7 + i / 256) as u8).collect()
}

/// A folder of the computer's own on `drive`: a file goes both ways, takes another name and goes, the folder last.
fn a_folder(c: &mut Checks, p: &mut Phone, drive: &str) -> Result<(), Failed> {
    let folder = format!("{drive}/Nokia/From a PC");
    let (file, renamed) = (
        format!("{folder}/note.bin"),
        "\u{0417}\u{0432}\u{0443}\u{043a} \u{e9}.bin",
    );
    let there = format!("{folder}/{renamed}");
    let bytes = body(6_000);
    let got = files(
        p,
        vec![
            FileStep::Write {
                path: file.clone(),
                data: bytes.clone(),
                make: true,
                replace: false,
            },
            FileStep::Rename {
                path: file,
                name: renamed.into(),
            },
            FileStep::List { path: folder.clone() },
            FileStep::Read {
                path: there.clone(),
                limit: 1 << 20,
            },
            FileStep::RemoveFolder { path: folder.clone() },
            FileStep::Delete { path: there },
            FileStep::RemoveFolder { path: folder },
        ],
    )?;
    let [
        wrote,
        named,
        FileAnswer::Entries(list),
        FileAnswer::Bytes(read),
        full,
        gone,
        empty,
    ] = &got[..]
    else {
        return Err(fail(format!("{drive}: {got:?}")));
    };
    c.eq(
        &format!("{drive}: written, renamed, deleted, and the folder at the end"),
        [wrote, named, gone, empty],
        [&FileAnswer::Done; 4],
    )?;
    let list: Vec<_> = list.iter().map(|e| (e.name.as_str(), e.size)).collect();
    c.eq("the folder's list", list, vec![(renamed, Some(6_000))])?;
    c.ok("the file came back byte for byte", *read == bytes)?;
    c.eq("a folder that is not empty stays", full, &FileAnswer::InUse)
}

/// A contact's place, name and numbers.
type Card = (u16, String, Vec<(NumberKind, String)>);

/// The one contact in `a`.
fn one(a: &ContactAnswer) -> Option<Card> {
    let ContactAnswer::Contacts(all) = a else { return None };
    let [card] = &all[..] else { return None };
    let number = |n: &Number| (n.kind, n.number.clone());
    let numbers = card.contact.numbers.iter().map(number).collect();
    Some((card.contact.location, card.contact.name.clone(), numbers))
}

fn a_contact(c: &mut Checks, p: &mut Phone) -> Result<(), Failed> {
    let card = |lines: &str| format!("BEGIN:VCARD\r\nVERSION:3.0\r\n{lines}END:VCARD\r\n").into_bytes();
    let new = card("N:Lovelace;Ada;;;\r\nTEL;TYPE=CELL:+15550100\r\nTEL;TYPE=HOME:+15550101\r\nNOTE:one\\, two\r\n");
    let got = contacts(p, vec![ContactStep::Add { card: new }, ContactStep::List])?;
    let kinds = |all: &[(NumberKind, &str)]| all.iter().map(|(k, n)| (*k, String::from(*n))).collect::<Vec<_>>();
    let added = got.first().and_then(one);
    let Some((location, ..)) = added else {
        return Err(fail(format!("no contact: {got:?}")));
    };
    let numbers = kinds(&[(NumberKind::Mobile, "+15550100"), (NumberKind::Home, "+15550101")]);
    let ada = Some((location, String::from("Ada Lovelace"), numbers));
    c.eq("the contact added", added, ada.clone())?;
    c.eq("the contact read", one(&got[1]), ada)?;
    let other = card("N:Lovelace;Augusta;;;\r\nTEL;TYPE=WORK:+15550102\r\n");
    let got = contacts(
        p,
        vec![
            ContactStep::Change { location, card: other },
            ContactStep::List,
            ContactStep::Delete { location },
            ContactStep::Delete { location },
            ContactStep::List,
        ],
    )?;
    let numbers = kinds(&[(NumberKind::Work, "+15550102")]);
    let augusta = Some((location, String::from("Augusta Lovelace"), numbers));
    c.eq("the contact changed", one(&got[0]), augusta.clone())?;
    c.eq("nothing of the old one stays", one(&got[1]), augusta)?;
    c.eq(
        "it goes once",
        &got[2..],
        &[
            ContactAnswer::Done,
            ContactAnswer::NotFound,
            ContactAnswer::Contacts(Vec::new()),
        ],
    )
}

fn a_meeting(c: &mut Checks, p: &mut Phone) -> Result<(), Failed> {
    let meeting = |location, text: &str| Event {
        location,
        kind: EventKind::Meeting,
        text: text.into(),
        detail: "Lab".into(),
        start: When::new(2004, 1, 8, 9, 5, 0),
        end: When::new(2004, 1, 8, 10, 0, 0),
        alarm: Some(15),
        repeat: Some(Repeat::Hours(168)),
        times: 3,
        ..Event::default()
    };
    let add = |text| CalendarStep::Add {
        event: meeting(0, text),
    };
    let got = dates(p, vec![add("Every week"), add("\u{0422}\u{0435}\u{0441}\u{0442}")])?;
    let [CalendarAnswer::At { location: a }, CalendarAnswer::At { location: b }] = got[..] else {
        return Err(fail(format!("no meetings: {got:?}")));
    };
    c.ok("each has a place of its own", a != b)?;
    let got = dates(
        p,
        vec![
            CalendarStep::Change {
                event: meeting(a, "Later"),
            },
            CalendarStep::Delete { location: b },
            CalendarStep::Change {
                event: meeting(b, "Gone"),
            },
            CalendarStep::Delete { location: a },
            CalendarStep::Delete { location: a },
        ],
    )?;
    c.eq(
        "changed and deleted, each once",
        got,
        vec![
            CalendarAnswer::At { location: a },
            CalendarAnswer::Done,
            CalendarAnswer::NotFound,
            CalendarAnswer::Done,
            CalendarAnswer::NotFound,
        ],
    )
}

fn what_a_computer_does(c: &mut Checks) -> Result<(), Failed> {
    let time = PhoneTime::new(2003, [11, 20, 12, 30, 0]).ok_or_else(|| fail("no time"))?;
    let given = [Given {
        path: "Images/a.bin".into(),
        data: Some(body(3_000)),
        time: Some(time),
    }];
    let card = new_card(SECTORS_32_MB, time, &given).map_err(fail)?;
    let start = Start {
        card: Some(card.to_file()),
        ..Start::default()
    };
    let mut p = Phone::open("wd2_mrouter", read_image(BUILD)?, start)?;
    p.answers(BUILD)?;
    let pc = Computer::with_infrared(&p.f.s);
    p.meets(pc);
    for k in "menu down down down down right right select right".split(' ') {
        p.press_drawn(k)?;
    }
    // "Infrared activated" goes away by itself; from then on the phone looks for a computer
    p.press("select", HOLD)?;

    let look = |path: &str| FileStep::List { path: path.into() };
    let read = |path: &str| FileStep::Read {
        path: path.into(),
        limit: 1 << 20,
    };
    let got = files(
        &mut p,
        vec![
            FileStep::Drives,
            look("E:/Images"),
            read("E:/Images/a.bin"),
            look("E:/Nothing"),
        ],
    )?;
    let [
        FileAnswer::Drives(drives),
        FileAnswer::Entries(images),
        FileAnswer::Bytes(a),
        none,
    ] = &got[..]
    else {
        return Err(fail(format!("no look: {got:?}")));
    };
    let letters: Vec<_> = drives.iter().map(|d| d.path.as_str()).collect();
    c.eq("the drives", letters, vec!["C:", "E:"])?;
    let images: Vec<_> = images
        .iter()
        .map(|e| (e.name.as_str(), e.size, e.modified.as_deref()))
        .collect();
    c.eq(
        "the card's folder",
        images,
        vec![("a.bin", Some(3_000), Some("20031120T123000Z"))],
    )?;
    c.ok("the card's file", *a == body(3_000))?;
    c.ok("no folder of that name", matches!(none, FileAnswer::Refused { .. }))?;
    a_folder(c, &mut p, "C:")?;
    a_folder(c, &mut p, "E:")?;
    a_contact(c, &mut p)?;
    a_meeting(c, &mut p)?;
    panel_took_all(c, &p.f.s)
}

fn main() {
    trial::run(vec![trial::on_die(
        "wd2: a computer changes the 6600's files, contacts and calendar over infrared",
        BUILD,
        false,
        what_a_computer_does,
    )]);
}
