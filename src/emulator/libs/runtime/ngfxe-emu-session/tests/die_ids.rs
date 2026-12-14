// SPDX-License-Identifier: MPL-2.0

//! Snapshots saved before the UPP8M v3 pair's correction, on the synthetic test program (no firmware byte in git). An
//! earlier version's snapshot of the 6220, the 3220 or the 5140 carries the id its die answered then, the pair's other,
//! and on the 3220's and the 5140's boards the configuration hash of their digest then; this test writes such a
//! snapshot from one of today's by those values alone. It restores, through `--snapshot-in` (the apps' Restore) and
//! the in-session load (their Load snapshot file), with the id it was saved with, saying so; the run goes on as today's
//! does, the id apart; a snapshot taken then restores the same way; a fresh start answers the board's own id. A
//! snapshot of a third id, or of a board outside the five, is refused in today's words; one under the 3220's
//! configuration from before is refused for what is wrong under it (another die, not another machine).

use ngfxe_catalogue::corrections::{DIE_IDS, DieIdBefore, die_id_before};
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::{GuestDuration, Session, SessionInputs};
use ngfxe_emu_testkit::synthetic;

/// What the DSPMIF's id is saved as (a build fact).
const UPP_ID: &str = "the UPP's id";
/// What the identity list names the configuration hash by.
const CONFIG: &str = "the machine configuration";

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

/// The lines a session printed since the last drain.
fn said(s: &mut Session) -> Vec<String> {
    let mut ev = Vec::new();
    s.drain_events(&mut ev);
    ev.into_iter()
        .filter_map(|e| match e {
            Event::Diagnostic(d) => Some(d.line.text),
            _ => None,
        })
        .collect()
}

/// A snapshot's bytes and the file offset of each `fact` row noted `note`.
fn with_facts(s: &mut Session, note: &str) -> (Vec<u8>, Vec<usize>) {
    let (bytes, schema) = s.schema().expect("the snapshot and its schema");
    let at = schema
        .rows()
        .iter()
        .filter(|r| r.kind == "fact" && r.note == note)
        .map(|r| usize::try_from(r.at).unwrap())
        .collect();
    (bytes, at)
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

/// The id the die of `s` answers, as its snapshot now carries it.
fn id_now(s: &mut Session) -> u64 {
    let (file, at) = with_facts(s, UPP_ID);
    assert_eq!(at.len(), 1, "one die id");
    u64_at(&file, at[0])
}

/// The session's snapshot now, as an earlier version saved it: the die's id `id` (the board's before the correction
/// unless given), and the configuration hash `config` in the header and the identity list where given.
fn as_saved(s: &mut Session, id: u16, config: Option<u64>) -> Vec<u8> {
    let (mut bytes, at) = with_facts(s, UPP_ID);
    assert_eq!(at.len(), 1, "one die id");
    bytes[at[0]..at[0] + 8].copy_from_slice(&u64::from(id).to_le_bytes());
    if let Some(c) = config {
        let (_, rows) = with_facts(s, CONFIG);
        assert!(rows.len() <= 1, "{rows:?}");
        for r in rows {
            bytes[r..r + 8].copy_from_slice(&c.to_le_bytes());
        }
        bytes[8..16].copy_from_slice(&c.to_le_bytes());
    }
    bytes
}

/// The board's configuration hash before the correction, where it differs from today's.
fn config_before(d: &DieIdBefore) -> Option<u64> {
    d.digest_before.map(|_| {
        let board = ngfxe_catalogue::CATALOGUE.board(d.board).expect("a registered board");
        d.config_hash_before(board)
    })
}

/// The line a restore from `--snapshot-in` prints for a snapshot taken with the id from before.
fn restored_line(path: &str, d: &DieIdBefore) -> String {
    format!(
        "restored  {path}: taken when this phone's chip answered id 0x{:04X}, before ngfxe corrected it to 0x{:04X}: \
         restored with 0x{:04X}, which it keeps until it is next started afresh",
        d.before, d.now, d.before
    )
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

/// The snapshot's bytes with the die's id (at `id_at`) put back to `now`: what is left to differ from a run of today's.
fn as_today(file: &[u8], id_at: usize, now: u16) -> Vec<u8> {
    let mut b = file.to_vec();
    b[id_at..id_at + 8].copy_from_slice(&u64::from(now).to_le_bytes());
    b
}

#[test]
fn an_earlier_snapshot_restores_with_its_id_through_snapshot_in() {
    for d in DIE_IDS {
        let mut today = open(d.board, None);
        let _ = today.run(GuestDuration::Steps(2_000));
        let at = today.steps();
        assert_eq!(id_now(&mut today), u64::from(d.now), "{}: today's id", d.board);
        let old = as_saved(&mut today, d.before, config_before(&d));
        // restored, saying so, at the step it was saved at, the die answering the id it was saved with
        let mut s = open(d.board, Some(&old));
        let lines = said(&mut s);
        assert!(
            lines.contains(&restored_line("before.snap", &d)),
            "{}: {lines:#?}",
            d.board
        );
        assert_eq!(s.steps(), at, "{}", d.board);
        // the run goes on as today's: after as many steps, the two differ in the die's id alone (and the header's
        // configuration hash, the session's own again)
        let _ = s.run(GuestDuration::Steps(1_000));
        let _ = today.run(GuestDuration::Steps(1_000));
        let (later, id_at) = with_facts(&mut s, UPP_ID);
        assert_eq!(
            u64_at(&later, id_at[0]),
            u64::from(d.before),
            "{}: the id kept",
            d.board
        );
        let (ours, _) = today.schema().unwrap();
        assert!(as_today(&later, id_at[0], d.now) == ours, "{}: the same run", d.board);
        // a snapshot taken then restores the same way
        let mut again = open(d.board, Some(&later));
        assert!(
            said(&mut again).contains(&restored_line("before.snap", &d)),
            "{}",
            d.board
        );
        assert_eq!(again.steps(), s.steps(), "{}", d.board);
        // a fresh start answers the board's own id
        let mut fresh = open(d.board, None);
        assert_eq!(id_now(&mut fresh), u64::from(d.now), "{}: a fresh start", d.board);
    }
}

#[test]
fn an_earlier_snapshot_loads_with_its_id_and_a_later_one_takes_the_id_back() {
    for d in DIE_IDS {
        let mut then = open(d.board, None);
        let _ = then.run(GuestDuration::Steps(2_000));
        let at = then.steps();
        let old = as_saved(&mut then, d.before, config_before(&d));
        let (today, _) = then.schema().unwrap();
        // a running phone loads it: restored, with the line, at its step
        let mut s = open(d.board, None);
        let _ = s.run(GuestDuration::Steps(500));
        let _ = said(&mut s);
        let (restored, lines) = load(&mut s, &old);
        assert!(restored, "{}: {lines:#?}", d.board);
        assert!(
            lines.contains(&restored_line("the snapshot", &d)),
            "{}: {lines:#?}",
            d.board
        );
        assert_eq!(s.steps(), at, "{}", d.board);
        assert_eq!(id_now(&mut s), u64::from(d.before), "{}", d.board);
        // a snapshot of today's loads into it with the board's own id back
        let (restored, lines) = load(&mut s, &today);
        assert!(restored, "{}: {lines:#?}", d.board);
        let own = format!(
            "restored  the snapshot: taken with this phone's chip answering its own id 0x{:04X}: restored with it",
            d.now
        );
        assert!(lines.contains(&own), "{}: {lines:#?}", d.board);
        assert_eq!(id_now(&mut s), u64::from(d.now), "{}", d.board);
        // and today's into today's says nothing of ids
        let (restored, lines) = load(&mut s, &today);
        assert!(restored, "{}", d.board);
        assert!(!lines.iter().any(|l| l.contains("chip")), "{}: {lines:#?}", d.board);
    }
}

#[test]
fn a_third_id_or_another_board_is_refused_in_todays_words() {
    // a third id on one of the five
    let d = die_id_before("rh20-0913").unwrap();
    let mut s = open(d.board, None);
    let _ = s.run(GuestDuration::Steps(2_000));
    let third = as_saved(&mut s, 0x1135, None);
    let (o, i) = options(d.board, Some(&third));
    let e = Session::open(o, i).err().expect("a third id is refused");
    let why = e.lines.join("\n");
    assert!(
        why.contains("the UPP's id is 4405 (0x1135) in the snapshot and 4400 (0x1130) in this machine"),
        "{why}"
    );
    let mut s = open(d.board, None);
    let (restored, lines) = load(&mut s, &third);
    assert!(!restored, "{lines:#?}");
    assert!(
        lines
            .iter()
            .any(|l| l.contains("(0x1135) in the snapshot and 4400 (0x1130)")),
        "{lines:#?}"
    );
    // the id from before with the configuration hash from before, on a board outside the five (the 6610i's)
    let mut s = open("rm37", None);
    let _ = s.run(GuestDuration::Steps(2_000));
    let other = as_saved(&mut s, 0x1121, None);
    let (o, i) = options("rm37", Some(&other));
    let e = Session::open(o, i)
        .err()
        .expect("a board outside the five keeps its refusal");
    assert!(
        e.lines
            .join("\n")
            .contains("(0x1121) in the snapshot and 4384 (0x1120)"),
        "{:?}",
        e.lines
    );
    // the 3220's: tried under its configuration from before, a refusal names what is wrong there. Today's id under
    // the hash from before: the id; the id and the hash from before, on another die: the die, not another machine
    let d = die_id_before("rh37-6253").unwrap();
    let mut s = open(d.board, None);
    let _ = s.run(GuestDuration::Steps(2_000));
    let mixed = as_saved(&mut s, d.now, config_before(d));
    let (o, i) = options(d.board, Some(&mixed));
    let e = Session::open(o, i)
        .err()
        .expect("today's id under the hash from before");
    assert!(
        e.lines
            .join("\n")
            .contains("the UPP's id is 4400 (0x1130) in the snapshot and 4401 (0x1131) in this machine"),
        "{:?}",
        e.lines
    );
    let mut elsewhere = as_saved(&mut s, d.before, config_before(d));
    // the header's die identity (bytes 32..40) another die's
    elsewhere[32] ^= 1;
    let (o, i) = options(d.board, Some(&elsewhere));
    let e = Session::open(o, i).err().expect("another die's snapshot");
    let why = e.lines.join("\n");
    assert!(why.contains("a different die"), "{why}");
    assert!(!why.contains("a different machine"), "{why}");
    let mut s = open(d.board, None);
    let (restored, lines) = load(&mut s, &elsewhere);
    assert!(!restored, "{lines:#?}");
    assert!(lines.iter().any(|l| l.contains("a different die")), "{lines:#?}");
}
