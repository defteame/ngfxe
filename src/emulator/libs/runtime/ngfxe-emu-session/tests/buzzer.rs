// SPDX-License-Identifier: MPL-2.0

//! The buzzer's sound through the session, on the synthetic test program (no firmware byte in git): the host's choice
//! on a phone whose board describes its buzzer, kept over a loaded snapshot and in none, and no choice on a phone whose
//! board describes none.

use ngfxe_emu_testkit::synthetic;

use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::surface::BuzzerTone;
use ngfxe_emu_session::{GuestDuration, Session, SessionInputs};

/// `ngfxe run synthetic.img --board BOARD`, interactive, quiet.
fn open(board: &str) -> Session {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    o.board.id = Some(String::from(board));
    o.outputs.quiet = true;
    o.run.interactive = true;
    let inputs = SessionInputs {
        image: Some(Ok(synthetic::synthetic_image())),
        ..SessionInputs::default()
    };
    Session::open(o, inputs).unwrap_or_else(|e| panic!("{board}: {:?}", e.lines))
}

/// A snapshot of `s` now.
fn snapshot(s: &mut Session) -> Vec<u8> {
    s.command(Command::SaveSnapshot);
    let mut ev = Vec::new();
    s.drain_events(&mut ev);
    ev.into_iter()
        .find_map(|e| match e {
            Event::Snapshot(t) => Some(t.bytes),
            _ => None,
        })
        .expect("a snapshot")
}

#[test]
fn a_described_buzzer_sounds_as_the_host_chose_and_no_snapshot_holds_it() {
    let mut s = open("nhm7-0801");
    assert_eq!(s.buzzer_tone(), Some(BuzzerTone::Soft), "softer unless told");
    let _ = s.run(GuestDuration::Steps(10_000));
    let softer = snapshot(&mut s);
    assert!(s.set_buzzer_tone(BuzzerTone::Bright));
    assert_eq!(s.buzzer_tone(), Some(BuzzerTone::Bright));
    assert!(snapshot(&mut s) == softer, "the choice is in no snapshot");
    s.command(Command::LoadSnapshot(softer));
    let _ = s.run(GuestDuration::Steps(1_000));
    assert_eq!(s.buzzer_tone(), Some(BuzzerTone::Bright), "a load leaves the choice");
}

#[test]
fn a_phone_without_a_described_buzzer_has_nothing_to_choose() {
    let mut s = open("rm37");
    assert_eq!(s.buzzer_tone(), None);
    assert!(!s.set_buzzer_tone(BuzzerTone::Bright));
    assert_eq!(s.buzzer_tone(), None);
}
