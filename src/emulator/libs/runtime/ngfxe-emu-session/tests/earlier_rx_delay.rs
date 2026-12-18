// SPDX-License-Identifier: MPL-2.0

//! Snapshots of the 8310 saved before its HAGAR 5 named its receive delay, on the synthetic test program (no firmware
//! byte in git). Up to 0.4.5 an 8310 snapshot carries the configuration hash of the board's machine digest then
//! (`ngfxe_catalogue::corrections::RX_DELAYS`) and no `mfi.delay` section, the board having no delay line. This test
//! writes such a snapshot from one of today's by those two differences alone. It restores, through `--snapshot-in`
//! (the apps' Restore) and the in-session load (their Load snapshot file), at the step it was saved at, with the line
//! empty, and goes on as today's does. Without the hash from before it is refused.

use ngfxe_catalogue::CATALOGUE;
use ngfxe_catalogue::corrections::rx_delay_before;
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_session::snapshot::schema::Schema;
use ngfxe_emu_session::{GuestDuration, Session, SessionInputs};
use ngfxe_emu_state::d4sn::{File, HEADER_BYTES};
use ngfxe_emu_testkit::synthetic;

/// The 8310's board.
const BOARD: &str = "nhm7-0801";
/// How the delay line's section ends its name (the node's `mfi.delay`): the board names no other so, and the test
/// names no chip.
const DELAY: &str = ".delay";
/// What the identity list names the configuration hash by.
const CONFIG: &str = "the machine configuration";

/// `ngfxe run synthetic.img --board nhm7-0801 --dsp lle`, interactive, quiet, with the snapshot `restore` (its bytes):
/// the delay line is LLE mode's, as the apps run the phone.
fn open(restore: Option<&[u8]>) -> Result<Session, Vec<String>> {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    o.board.id = Some(String::from(BOARD));
    o.machine.dsp = DspChoice::Lle;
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

/// The file offsets of a snapshot's `fact` rows noted `note`, by its schema.
fn facts(schema: &Schema, note: &str) -> Vec<usize> {
    schema
        .rows()
        .iter()
        .filter(|r| r.kind == "fact" && r.note == note)
        .map(|r| usize::try_from(r.at).unwrap())
        .collect()
}

fn put(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

/// The name of the delay line's section in the snapshot `bytes`, if it has one (one at most).
fn delay_of(bytes: &[u8]) -> Option<String> {
    let f = File::parse(bytes, "the snapshot").expect("the snapshot frames");
    let mut names = f
        .sections
        .iter()
        .filter(|s| s.name.ends_with(DELAY))
        .map(|s| s.name.clone());
    let name = names.next();
    assert!(names.next().is_none(), "one delay line");
    name
}

/// `bytes` without the section `name`: its frame (a `u16` name length, the name, a `u32` version, a `u64` length,
/// the payload) cut out, the registry's section count and the header's payload length one section less.
fn without(bytes: &[u8], name: &str) -> Vec<u8> {
    let f = File::parse(bytes, "today").expect("today's snapshot frames");
    let s = f.section(name).expect("today's snapshot has the section");
    let end = usize::try_from(s.start + s.length).unwrap();
    let from = usize::try_from(s.start).unwrap() - (2 + name.len() + 4 + 8);
    let mut out = [&bytes[..from], &bytes[end..]].concat();
    let count = u32::from_le_bytes(out[HEADER_BYTES..HEADER_BYTES + 4].try_into().unwrap());
    out[HEADER_BYTES..HEADER_BYTES + 4].copy_from_slice(&(count - 1).to_le_bytes());
    let payload = (out.len() - HEADER_BYTES) as u64;
    put(&mut out, 56, payload);
    out
}

/// Today's snapshot of `s` as 0.4.5 saved it, or with today's configuration hash (`then` false): no delay line, and
/// the configuration hash of then in the header and the identity list.
fn as_saved(s: &mut Session, then: bool) -> Vec<u8> {
    let (bytes, schema) = s.schema().expect("the snapshot and its schema");
    let mut bytes_then = bytes.clone();
    if then {
        let b = CATALOGUE.board(BOARD).expect("a registered board");
        let c = rx_delay_before(BOARD).expect("the 8310's entry").config_hash_before(b);
        let at = facts(&schema, CONFIG);
        assert!(!at.is_empty(), "the identity list names the configuration");
        for at in at {
            put(&mut bytes_then, at, c);
        }
        put(&mut bytes_then, 8, c);
    }
    let delay = delay_of(&bytes).expect("today's 8310 has the delay line");
    without(&bytes_then, &delay)
}

/// A load of `file` into the running session `s`: whether it restored, and the lines it printed.
fn load(s: &mut Session, file: &[u8]) -> (bool, Vec<String>) {
    s.command(Command::LoadSnapshot(file.to_vec()));
    let mut ev = Vec::new();
    s.drain_events(&mut ev);
    let restored = ev.iter().any(|e| matches!(e, Event::Restored { .. }));
    let lines = ev
        .into_iter()
        .filter_map(|e| match e {
            Event::Diagnostic(d) => Some(d.line.text),
            _ => None,
        })
        .collect();
    (restored, lines)
}

#[test]
fn a_0_4_5_snapshot_of_the_8310_restores_with_the_delay_line_empty() {
    let mut today = open(None).unwrap_or_else(|l| panic!("{l:#?}"));
    let _ = today.run(GuestDuration::Steps(2_000));
    let at = today.steps();
    let (now, _) = today.schema().unwrap();
    assert!(delay_of(&now).is_some(), "today's 8310 has the delay line");
    let old = as_saved(&mut today, true);
    assert!(delay_of(&old).is_none());
    // restored at the step it was saved at
    let mut s = open(Some(&old)).unwrap_or_else(|l| panic!("{l:#?}"));
    assert_eq!(s.steps(), at);
    // the run goes on as today's, the line as today's
    let _ = s.run(GuestDuration::Steps(1_000));
    let _ = today.run(GuestDuration::Steps(1_000));
    let (later, _) = s.schema().unwrap();
    let (ours, _) = today.schema().unwrap();
    assert!(later == ours, "the same run");
    // a running phone loads it too
    let mut t = open(None).unwrap();
    let _ = t.run(GuestDuration::Steps(500));
    let (restored, lines) = load(&mut t, &old);
    assert!(restored, "{lines:#?}");
    assert_eq!(t.steps(), at);
}

#[test]
fn without_the_hash_from_before_a_snapshot_lacking_the_line_still_restores_but_another_machine_is_refused() {
    // the section is optional on its own: today's hash, no line
    let mut today = open(None).unwrap();
    let _ = today.run(GuestDuration::Steps(2_000));
    let bare = as_saved(&mut today, false);
    assert!(open(Some(&bare)).is_ok(), "the line's section is optional");
    // a hash that is neither today's nor 0.4.5's is another machine
    let mut other = as_saved(&mut today, true);
    put(&mut other, 8, 0x0123_4567_89ab_cdef);
    let e = open(Some(&other)).err().expect("another machine is refused");
    assert!(!e.is_empty());
}
