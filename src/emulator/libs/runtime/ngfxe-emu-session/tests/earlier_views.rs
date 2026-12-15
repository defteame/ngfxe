// SPDX-License-Identifier: MPL-2.0

//! Snapshots saved before the colour phones showed the whole glass, on the synthetic test program (no firmware byte in
//! git). Up to 0.4.4 a colour phone's snapshot carries the 128 x 128 frame window as its view (the `lcd` section's four
//! facts) and, on a board outside the reference set, the configuration hash of its machine digest then; a 0.4.3
//! snapshot of the 6220, the 3220 or the 5140 also carries the id its die answered before the v3 pair's correction.
//! This test writes such snapshots from one of today's by those values alone, on every board of the five colour
//! phones, as 0.4.3 and as 0.4.4 saved them. Each restores, through `--snapshot-in` (the apps' Restore) and the
//! in-session load (their Load snapshot file), at the step it was saved at; the phone keeps today's view, the glass,
//! and goes on as today's does. A saved view that does not fit the controller's RAM is refused.

use ngfxe_catalogue::CATALOGUE;
use ngfxe_catalogue::corrections::{die_id_before, view_before};
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::snapshot::schema::Schema;
use ngfxe_emu_session::{GuestDuration, Session, SessionInputs};
use ngfxe_emu_testkit::synthetic;

/// What the `lcd` section's four view facts are noted as, in their order.
const VIEW: [&str; 4] = [
    "the visible window's first row",
    "the visible window's first column",
    "the visible window's rows",
    "the visible window's columns",
];
/// The frame window every colour phone showed up to 0.4.4.
const FRAME: [u64; 4] = [2, 2, 128, 128];
/// Today's view: the whole glass.
const GLASS: [u64; 4] = [1, 1, 130, 130];
/// What the DSPMIF's id is saved as (a build fact).
const DIE_ID: &str = "the UPP's id";
/// What the identity list names the configuration hash by.
const CONFIG: &str = "the machine configuration";

/// The colour phones' boards: the 6220's three, the 6610i's, the 3220's, the 5140's and the 7250i's three.
const BOARDS: [&str; 9] = [
    "rh20-0901",
    "rh20-0910",
    "rh20-0913",
    "rm37",
    "rh37-6253",
    "npl5-r1",
    "nhl4jx-1040",
    "nhl4jx-1455",
    "nhl4jx-1465",
];

/// The version that saved a snapshot.
#[derive(Clone, Copy, Debug)]
enum By {
    V043,
    V044,
}

/// `ngfxe run synthetic.img --board BOARD`, interactive, quiet, with the snapshot `restore` (its bytes).
fn options(board: &str, restore: Option<&[u8]>) -> (SessionOptions, SessionInputs) {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    o.board.id = Some(String::from(board));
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
    (o, inputs)
}

fn open(board: &str, restore: Option<&[u8]>) -> Session {
    let (o, i) = options(board, restore);
    Session::open(o, i).unwrap_or_else(|e| panic!("{board}: {:?}", e.lines))
}

/// The file offsets of a snapshot's `fact` rows noted `note`, in order, by its schema.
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

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

/// The view a snapshot of `s` names.
fn view_now(s: &mut Session) -> Vec<u64> {
    let (bytes, schema) = s.schema().expect("the snapshot and its schema");
    VIEW.iter()
        .map(|n| {
            let at = facts(&schema, n);
            assert_eq!(at.len(), 1, "{n}");
            u64_at(&bytes, at[0])
        })
        .collect()
}

/// The configuration hash `board` had when `by` saved it, where it is not today's: 0.4.3's from before the die's
/// correction (the 3220's and the 5140's) or before the glass (the 7250i's), 0.4.4's from before the glass.
fn config_then(board: &str, by: By) -> Option<u64> {
    let b = CATALOGUE.board(board).expect("a registered board");
    let before_ids = die_id_before(board).and_then(|d| d.digest_before.map(|_| d.config_hash_before(b)));
    let before_glass = view_before(board).map(|v| v.config_hash_before(b));
    match by {
        By::V043 => before_ids.or(before_glass),
        By::V044 => before_glass,
    }
}

/// Today's snapshot of `s` on `board` as `by` saved it: the frame window as its view, the configuration hash of then
/// in the header and the identity list, and for 0.4.3 the die's id from before the correction.
fn as_saved(s: &mut Session, board: &str, by: By) -> Vec<u8> {
    let (mut bytes, schema) = s.schema().expect("the snapshot and its schema");
    for (note, value) in VIEW.iter().zip(FRAME) {
        let at = facts(&schema, note);
        assert_eq!(at.len(), 1, "{board}: {note}");
        put(&mut bytes, at[0], value);
    }
    if let (By::V043, Some(d)) = (by, die_id_before(board)) {
        let at = facts(&schema, DIE_ID);
        assert_eq!(at.len(), 1, "{board}: one die id");
        put(&mut bytes, at[0], u64::from(d.before));
    }
    if let Some(c) = config_then(board, by) {
        for at in facts(&schema, CONFIG) {
            put(&mut bytes, at, c);
        }
        put(&mut bytes, 8, c);
    }
    bytes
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
fn an_earlier_snapshot_of_each_colour_phone_restores_on_the_glass() {
    for board in BOARDS {
        for by in [By::V043, By::V044] {
            let mut today = open(board, None);
            let _ = today.run(GuestDuration::Steps(2_000));
            let at = today.steps();
            assert_eq!(view_now(&mut today), GLASS, "{board}: today's view");
            let old = as_saved(&mut today, board, by);
            // restored at the step it was saved at, with today's view
            let mut s = open(board, Some(&old));
            assert_eq!(s.steps(), at, "{board} {by:?}");
            assert_eq!(view_now(&mut s), GLASS, "{board} {by:?}: the glass");
            // the run goes on as today's
            let _ = s.run(GuestDuration::Steps(1_000));
            let _ = today.run(GuestDuration::Steps(1_000));
            // the same run: a 0.4.3 snapshot's die keeps the id it was saved with for the session, the rest is today's
            let (mut later, schema) = s.schema().unwrap();
            if let (By::V043, Some(d)) = (by, die_id_before(board)) {
                put(&mut later, facts(&schema, DIE_ID)[0], u64::from(d.now));
            }
            let (ours, _) = today.schema().unwrap();
            assert!(later == ours, "{board} {by:?}: the same run");
            // a running phone loads it too
            let mut t = open(board, None);
            let _ = t.run(GuestDuration::Steps(500));
            let (restored, lines) = load(&mut t, &old);
            assert!(restored, "{board} {by:?}: {lines:#?}");
            assert_eq!(t.steps(), at, "{board} {by:?}");
        }
    }
}

#[test]
fn a_saved_view_past_the_ram_is_refused() {
    let mut s = open("rh20-0901", None);
    let _ = s.run(GuestDuration::Steps(2_000));
    let (mut bytes, schema) = s.schema().unwrap();
    let at = facts(&schema, VIEW[2]);
    put(&mut bytes, at[0], 132);
    let (o, i) = options("rh20-0901", Some(&bytes));
    let e = Session::open(o, i).err().expect("a view past the RAM is refused");
    let why = e.lines.join("\n");
    assert!(
        why.contains("the visible window 132 x 130 from row 1, column 1 does not fit the controller's 132 x 132 cells"),
        "{why}"
    );
}
