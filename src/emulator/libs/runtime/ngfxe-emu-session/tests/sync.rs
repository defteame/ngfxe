// SPDX-License-Identifier: MPL-2.0

//! Entries given to a phone's Sync program, on the synthetic test program (no firmware byte in git): a session whose
//! network has the Sync service takes them, logs the command and tells the host at once what the service keeps; one
//! without the service drops them, says why, and logs nothing, so no log holds them without the option. The service
//! goes to a computer and comes back the same way.

use ngfxe_emu_proto::api::{Command, Event, ReplayEntry};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, Internet, SessionOptions};
use ngfxe_emu_proto::payload::{SyncEntry, SyncReport, SyncStage};
use ngfxe_emu_session::{Session, SessionInputs};
use ngfxe_emu_testkit::synthetic;

const CARD: &[u8] = b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:Virtanen;Anna\r\nEND:VCARD\r\n";

fn entry(content_type: &str) -> SyncEntry {
    SyncEntry {
        content_type: String::from(content_type),
        data: CARD.to_vec(),
    }
}

/// A session with the operator's internet, and with its Sync service or without.
fn session(service: bool) -> Session {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    o.board.id = Some(String::from("rm37"));
    o.run.interactive = true;
    let cell = &mut o.net.cell;
    (cell.on, cell.gprs, cell.internet, cell.sync) = (true, true, Internet::Operator, service);
    let inputs = SessionInputs {
        image: Some(Ok(synthetic::synthetic_image())),
        ..SessionInputs::default()
    };
    let mut s = Session::open(o, inputs).expect("the synthetic program opens");
    s.drain_events(&mut Vec::new());
    s
}

/// The commands `s` logged since it was last asked, what the service told and the lines it printed.
fn said(s: &mut Session) -> (Vec<Command>, Vec<SyncReport>, Vec<String>) {
    let mut events = Vec::new();
    s.drain_events(&mut events);
    let (mut logged, mut told, mut lines) = (Vec::new(), Vec::new(), Vec::new());
    for e in events {
        match e {
            Event::Replay(r) => {
                if let ReplayEntry::Command(c) = r.entry {
                    logged.push(c);
                }
            }
            Event::Sync(r) => told.push(r),
            e => lines.extend(e.lines().iter().map(|l| l.text.clone())),
        }
    }
    (logged, told, lines)
}

/// What a session with the service or without does with `entries`.
fn given(service: bool, entries: Vec<SyncEntry>) -> (Vec<Command>, Vec<SyncReport>, Vec<String>) {
    let mut s = session(service);
    s.command(Command::SyncIn { entries, again: false });
    said(&mut s)
}

#[test]
fn entries_are_logged_and_told_only_where_the_service_took_them() {
    let one = vec![entry("text/x-vcard")];
    let (logged, told, _) = given(true, one.clone());
    let entries = one.clone();
    assert_eq!(logged, [Command::SyncIn { entries, again: false }]);
    let last = told.last().expect("the service tells what it keeps");
    assert_eq!(last.stage, SyncStage::None);
    assert_eq!(last.entries.as_ref(), Some(&one));

    let (logged, told, lines) = given(false, one);
    assert_eq!((logged, told), (vec![], vec![]));
    assert!(
        lines
            .iter()
            .any(|l| l.contains("Sync program were not taken") && l.contains("sync=on")),
        "{lines:?}"
    );

    // an entry of a kind the service has no store for
    let (logged, _, lines) = given(true, vec![entry("image/jpeg")]);
    assert_eq!(logged, []);
    assert!(
        lines.iter().any(|l| l.contains("Sync program were not taken")),
        "{lines:?}"
    );
}

/// A computer synchronises a copy of the service and brings it back: one command in the log and the entries told. What is
/// no service is dropped with a line, as is a service brought to a phone without one.
#[test]
fn the_service_goes_to_a_computer_and_back() {
    let mut s = session(true);
    let mut away = s.sync_service().expect("a copy");
    assert_eq!(away.put(&[("text/x-vcard", CARD)]), Ok(1));
    s.command(Command::SyncBack(away.octets()));
    let (logged, told, _) = said(&mut s);
    assert!(matches!(&logged[..], [Command::SyncBack(_)]), "{logged:?}");
    let last = told.last().expect("the service tells what it keeps");
    assert_eq!(last.entries.as_ref(), Some(&vec![entry("text/x-vcard")]));
    assert_eq!(s.sync_service(), Some(away.clone()));

    // one that may be at the phone is named by its place, until it goes there again
    away.stores[0].entries[0].sent = true;
    s.command(Command::SyncBack(away.octets()));
    let (_, told, _) = said(&mut s);
    assert_eq!(told.last().expect("told").unsure, [0]);
    let again = Command::SyncIn {
        entries: Vec::new(),
        again: true,
    };
    s.command(again.clone());
    let (logged, told, _) = said(&mut s);
    assert_eq!(logged, [again]);
    assert!(told.last().expect("told").unsure.is_empty());
    away.send_unsure();

    s.command(Command::SyncBack(vec![1, 2, 3]));
    let (logged, told, lines) = said(&mut s);
    assert_eq!((logged, told), (vec![], vec![]));
    assert!(lines.iter().any(|l| l.contains("was not kept")), "{lines:?}");

    let mut s = session(false);
    assert_eq!(s.sync_service(), None);
    s.command(Command::SyncBack(away.octets()));
    assert_eq!(said(&mut s).0, []);
}
