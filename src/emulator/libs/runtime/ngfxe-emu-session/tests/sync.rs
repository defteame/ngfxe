// SPDX-License-Identifier: MPL-2.0

//! Entries given to a phone's Sync program, on the synthetic test program (no firmware byte in git): a session whose
//! network has the Sync service takes them, logs the command and tells the host at once what the service keeps; one
//! without the service drops them, says why, and logs nothing, so no log holds them without the option.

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

/// What a session with the operator's internet, and with its Sync service or without, does with `entries`: the
/// commands it logs, what the service told and the lines it prints.
fn given(service: bool, entries: Vec<SyncEntry>) -> (Vec<Command>, Vec<SyncReport>, Vec<String>) {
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
    s.command(Command::SyncIn { entries });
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

#[test]
fn entries_are_logged_and_told_only_where_the_service_took_them() {
    let one = vec![entry("text/x-vcard")];
    let (logged, told, _) = given(true, one.clone());
    assert_eq!(logged, [Command::SyncIn { entries: one.clone() }]);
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
