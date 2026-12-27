// SPDX-License-Identifier: MPL-2.0

//! Snapshots saved before the bus to the power chip kept whether its data register holds data no write has sent, on
//! the synthetic test program (no firmware byte in git). Up to 0.4.6 the bus's section is version 1 and lacks that one
//! value. This test writes such a snapshot from one of today's by that alone, in HLE mode, on every board the mode is
//! offered on: an LLE snapshot names its machine's behaviour number, which another version's has not. It restores,
//! through `--snapshot-in` (the apps' Restore) and the in-session load (their Load snapshot file), at the step it was
//! saved at, and goes on as today's does. A version before it is refused.

use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_session::{GuestDuration, Session, SessionInputs};
use ngfxe_emu_state::d4sn::{File, HEADER_BYTES};
use ngfxe_emu_testkit::synthetic;

/// The 6220's boards and the 6610i's.
const BOARDS: [&str; 4] = ["rh20-0901", "rh20-0910", "rh20-0913", "rm37"];
/// How the bus's section ends its name (the test names no chip).
const BUS: &str = ".cbus";
/// Where the value stands in it: after the five registers.
const HELD: usize = 10;

/// `ngfxe run synthetic.img --board BOARD --dsp hle`, interactive, quiet, with the snapshot `restore` (its bytes).
fn open(board: &str, restore: Option<&[u8]>) -> Result<Session, Vec<String>> {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    o.board.id = Some(String::from(board));
    o.machine.dsp = DspChoice::Hle;
    o.outputs.quiet = true;
    o.run.interactive = true;
    let mut inputs = SessionInputs {
        image: Some(Ok(synthetic::synthetic_image())),
        ..SessionInputs::default()
    };
    if let Some(bytes) = restore {
        o.snapshots.restore = Some(HostPath(String::from("before.snap")));
        inputs.restore = Some(Ok(bytes.to_vec()));
    }
    Session::open(o, inputs).map_err(|e| e.lines)
}

/// Today's snapshot of `s` with the bus's section as version `version` saved it: without the value, its frame (the
/// name, a `u32` version, a `u64` length, the payload) and the header's payload length telling so.
fn as_saved(s: &mut Session, version: u32) -> Vec<u8> {
    let (mut bytes, _) = s.schema().expect("the snapshot and its schema");
    let (start, length) = {
        let f = File::parse(&bytes, "today").expect("today's snapshot frames");
        let bus = f
            .sections
            .iter()
            .find(|s| s.name.ends_with(BUS))
            .expect("the bus's section");
        assert_eq!(bus.version, 2);
        (usize::try_from(bus.start).unwrap(), bus.length)
    };
    bytes.remove(start + HELD);
    bytes[start - 8..start].copy_from_slice(&(length - 1).to_le_bytes());
    bytes[start - 12..start - 8].copy_from_slice(&version.to_le_bytes());
    let payload = (bytes.len() - HEADER_BYTES) as u64;
    bytes[56..64].copy_from_slice(&payload.to_le_bytes());
    bytes
}

#[test]
fn a_0_4_6_snapshot_in_hle_mode_restores() {
    for board in BOARDS {
        let mut today = open(board, None).unwrap_or_else(|l| panic!("{board}: {l:#?}"));
        let _ = today.run(GuestDuration::Steps(2_000));
        let at = today.steps();
        let old = as_saved(&mut today, 1);
        // restored at the step it was saved at
        let mut s = open(board, Some(&old)).unwrap_or_else(|l| panic!("{board}: {l:#?}"));
        assert_eq!(s.steps(), at, "{board}");
        // the run goes on as today's, the value apart
        let _ = s.run(GuestDuration::Steps(1_000));
        let _ = today.run(GuestDuration::Steps(1_000));
        assert!(as_saved(&mut s, 1) == as_saved(&mut today, 1), "{board}: the same run");
        // a running phone loads it too
        let mut t = open(board, None).unwrap();
        let _ = t.run(GuestDuration::Steps(500));
        t.command(Command::LoadSnapshot(old));
        let mut ev = Vec::new();
        t.drain_events(&mut ev);
        assert!(ev.iter().any(|e| matches!(e, Event::Restored { .. })), "{board}");
        assert_eq!(t.steps(), at, "{board}");
    }
}

#[test]
fn a_version_no_program_saved_is_refused() {
    let mut today = open(BOARDS[0], None).unwrap();
    let _ = today.run(GuestDuration::Steps(2_000));
    let lines = open(BOARDS[0], Some(&as_saved(&mut today, 0))).err().expect("refused");
    assert!(
        lines[0].contains("was saved by version 0 of its model; this build's is 2"),
        "{}",
        lines[0]
    );
}
