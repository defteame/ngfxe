// SPDX-License-Identifier: MPL-2.0

//! Which landmark set a run resolves (`docs/formats/signatures.md#which-set-a-run-uses`), on every build's die, the
//! ones on the DSP's own code included:
//!
//! - a session given the built-in choice (`SessionInputs::builtin_signatures`) resolves its build's set, else its
//!   pairing's (`open::dct4::builtin_signatures`: `sig::DCT4`; a build in [`OWN_SETS`] its own), prints the
//!   `landmarks` line with all six (a build in [`KNOWN`] without the ones it names, a known failure), and records the
//!   set's identity (`SetDef::identity`) as its replay header's `Signatures` blob; without it, the `landmarks none`
//!   line (naming the pairing's signature file, where it names one) and no set;
//! - `ngfxe run` without `--signatures` uses the built-in set, prints the same line and logs its identity, and
//!   `ngfxe run --replay` of that log opens again;
//! - `ngfxe run --no-landmarks`: the `landmarks none` line, no set in the log;
//! - a snapshot saved without a set restores in a session with one, as one saved before a build's landmarks were known
//!   does, and the run goes on; one saved with a set is refused where the session has none.
//!
//! Dies from `ngfxe factory`; a build without one is skipped.

#![allow(clippy::print_stderr)]

use std::path::Path;

use ngfxe_emu_proto::api::{BlobKind, Event};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::decode_replay;
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_emu_session::{GuestDuration, Session};
use ngfxe_fw_mcu::sig::{DCT4, DCT4_0620, DCT4_0622, SetDef};
use ngfxe_node_upp::config::DspSetup;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::rig::Rig;
use ngfxe_tests::session::{in_process, sections_differing};

/// The builds whose set leaves landmarks unresolved, each with the ones it misses and why: a known failure, until
/// they resolve (then the build's line has all six, and its row here goes).
const KNOWN: &[(&str, &[&str], &str)] = &[(
    "nhm7-v0620",
    &["assert_fail", "cp15_veneer"],
    "its set leaves the assert handler out, which can return, and catches an assertion at the reset it ends in; this \
     software has no veneer that drains the write buffer",
)];

/// The builds whose product file names a set of their own; every other build resolves its pairing's, the DCT-4
/// set.
const OWN_SETS: &[(&str, &SetDef<'static>)] = &[
    ("nhm7-v0620", &DCT4_0620),
    ("rh37-v0622", &DCT4_0622),
    ("rm30-v0522", &DCT4_0622),
];

/// The identity of the set `build` resolves.
fn set_identity(build: &str) -> [u8; 32] {
    OWN_SETS
        .iter()
        .find(|(b, _)| *b == build)
        .map_or_else(|| DCT4.identity(), |(_, set)| set.identity())
}

/// The landmarks the built-in set has.
const SET_SIZE: usize = 6;

/// The line without a set: naming the pairing's signature file, where it names one.
fn none_line(build: &str) -> String {
    let file = ngfxe_catalogue::CATALOGUE
        .build(build)
        .and_then(|(p, _)| p.pairings.iter().find_map(|x| x.landmarks_path));
    match file {
        Some(f) => format!("landmarks none (--signatures not given; this firmware's: {f}) -- panic interception OFF"),
        None => String::from("landmarks none (--signatures not given) -- panic interception OFF"),
    }
}

/// The two the emulator intercepts, whose addresses a snapshot holds.
const WATCHED: [&str; 2] = ["assert_fail", "hw_reset_generate"];

/// The address of the landmark `name` in the built-in set's line; 0: not found.
fn address(test: &str, line: &str, name: &str) -> u32 {
    line.split_whitespace()
        .find_map(|w| w.strip_prefix(&format!("{name}=0x")))
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .unwrap_or_else(|| panic!("{test}: no {name} in the built-in set's line: {line}"))
}

/// The built-in set's line on `build`: all six resolved, or as [`KNOWN`] says; the two the emulator intercepts each
/// found or not as that says.
fn holds(test: &str, build: &str, line: &str) {
    let (missed, why): (&[&str], &str) = KNOWN
        .iter()
        .find(|(b, ..)| *b == build)
        .map_or((&[], ""), |(_, m, w)| (m, w));
    let count = format!("landmarks {}/{SET_SIZE} resolved  ", SET_SIZE - missed.len());
    assert!(line.starts_with(&count), "{test}: the built-in set: {line}");
    if !why.is_empty() {
        say(&format!("{test}: a known failure, {}: {why}", missed.join(" and ")));
    }
    for name in WATCHED {
        let at = address(test, line, name);
        assert_eq!(
            at == 0,
            missed.contains(&name),
            "{test}: {name}=0x{at:08X} in the built-in set's line: {line}"
        );
    }
}

fn landmarks_line(text: &str) -> String {
    text.lines()
        .find(|l| l.starts_with("landmarks "))
        .unwrap_or("(no landmarks line)")
        .to_owned()
}

/// Whether `build`'s goldens were recorded on the DSP's own code: its sessions and rigs run it (the stand-in admits
/// no program of the later DSP generation).
fn own_code(build: &str) -> bool {
    ngfxe_tests::builds()
        .get(build)
        .is_some_and(|b| b.recorded_on_own_code())
}

/// Opens a session on `die`: its `landmarks` line and its replay header's landmark blob.
fn session(test: &str, build: &str, die: &Path, builtin: bool) -> (String, Option<[u8; 32]>) {
    let mut s = ngfxe_tests::session::open(die, |o, i| {
        i.builtin_signatures = builtin;
        if own_code(build) {
            o.machine.dsp = DspChoice::Lle;
        }
    })
    .unwrap_or_else(|e| panic!("{test}: {}", e.message().unwrap_or_default()));
    let mut events = Vec::new();
    s.drain_events(&mut events);
    let text: String = events
        .iter()
        .filter_map(|e| match e {
            Event::Diagnostic(d) => Some(format!("{}\n", d.line.text)),
            _ => None,
        })
        .collect();
    let blob = s
        .replay_header()
        .blobs
        .iter()
        .find(|(k, _)| *k == BlobKind::Signatures)
        .map(|(_, h)| *h);
    (landmarks_line(&text), blob)
}

/// The `landmarks` line of a `Rig` machine on `die`, with the built-in set and without.
fn rig_lines(test: &str, build: &str, die: &Path) -> [String; 2] {
    let image = std::fs::read(die).expect("the die");
    [true, false].map(|landmarks| {
        Rig {
            landmarks,
            dsp: if own_code(build) { DspSetup::Lle } else { DspSetup::Hle },
            ..Rig::plain()
        }
        .machine(&image)
        .unwrap_or_else(|e| panic!("{test}: the rig's machine does not assemble: {e}"))
        .landmarks_line()
    })
}

/// An app's session on `die` (its snapshots name the die) with the built-in set or without, from the snapshot `restore`
/// where given: the session, or the refusal's lines.
fn restored(build: &str, die: &Path, builtin: bool, restore: Option<Vec<u8>>) -> Result<Session, String> {
    ngfxe_tests::session::open(die, |o, i| {
        o.run.interactive = true;
        i.builtin_signatures = builtin;
        if own_code(build) {
            o.machine.dsp = DspChoice::Lle;
        }
        if let Some(bytes) = restore {
            o.snapshots.restore = Some(HostPath(String::from("before.snap")));
            i.restore = Some(Ok(bytes));
        }
    })
    .map_err(|e| e.message().unwrap_or_default().to_owned())
}

/// Snapshots across a set: saved without one, a snapshot restores in a session that has one, which goes on as the
/// session without it does; saved with one that finds a watched routine (`found`), it is refused in a session without.
fn across_a_set(test: &str, build: &str, die: &Path, found: bool) {
    const RUN: GuestDuration = GuestDuration::Steps(100_000);
    let save = |s: &mut Session| s.schema().unwrap_or_else(|e| panic!("{test}: no snapshot: {e}")).0;
    let mut without = restored(build, die, false, None).unwrap_or_else(|e| panic!("{test}: {e}"));
    let _ = without.run(RUN);
    let bytes = save(&mut without);
    let mut with = restored(build, die, true, Some(bytes))
        .unwrap_or_else(|e| panic!("{test}: a snapshot saved without the set: {e}"));
    assert_eq!(with.steps(), without.steps(), "{test}: restored at its step");
    let known = save(&mut with);
    let _ = (with.run(RUN), without.run(RUN));
    let differing = sections_differing(&save(&mut without), &save(&mut with));
    assert!(
        differing.lines().all(|l| l.trim_start().starts_with("panic+")),
        "{test}: the run goes on as without the set, the landmarks apart:\n  {differing}"
    );
    match restored(build, die, false, Some(known)) {
        Ok(_) => assert!(!found, "{test}: a snapshot saved with the set restored without it"),
        Err(e) => assert!(found && e.contains("landmark (--signatures) is "), "{test}: {e}"),
    }
}

fn trial(build: &str) {
    let test = format!("session_landmarks::{build}");
    let Some(die) = ngfxe_tests::selected_die_or_skip(&test, build) else {
        return;
    };
    let die_s = die.display().to_string();

    // the session, through the API
    let (line, blob) = session(&test, build, &die, true);
    holds(&test, build, &line);
    assert_eq!(
        blob,
        Some(set_identity(build)),
        "{test}: the header records the set's identity"
    );
    let (none, no_blob) = session(&test, build, &die, false);
    assert_eq!(
        none,
        none_line(build),
        "{test}: without a set, the `landmarks none` line"
    );
    assert_eq!(no_blob, None, "{test}: without a set, no landmark blob");

    let found = WATCHED.iter().any(|name| address(&test, &line, name) != 0);
    across_a_set(&test, build, &die, found);

    // the rig's `landmarks` is the session's built-in choice: the same lines with the set and without (`lle_rig`
    // checks the rig's other fields on a program no set serves)
    assert_eq!(
        rig_lines(&test, build, &die),
        [line.clone(), none],
        "{test}: the rig's landmarks, with the set and without, are the session's"
    );

    // ngfxe run
    let scratch = TempDir::new(&format!("session-landmarks-{build}")).expect("a scratch directory");
    let dir = scratch.path();
    let log = dir.join("run.ngrl").display().to_string();
    let (code, out, err) = in_process(&["run", "--flash", &die_s, "--steps", "0", "--log", &log]);
    assert_eq!(code, 0, "{test}: ngfxe run exited {code}:\n{out}\n{err}");
    assert_eq!(
        landmarks_line(&out),
        line,
        "{test}: ngfxe run's landmarks are the session's"
    );
    let (header, _) = decode_replay(&std::fs::read(&log).expect("the log")).expect("a replay log");
    assert!(
        header.blobs.contains(&(BlobKind::Signatures, set_identity(build))),
        "{test}: ngfxe run logs the set's identity: {:?}",
        header.blobs
    );
    let (code, out, err) = in_process(&["run", "--flash", &die_s, "--replay", &log, "--steps", "0"]);
    assert_eq!(code, 0, "{test}: ngfxe run --replay exited {code}:\n{out}\n{err}");
    assert_eq!(landmarks_line(&out), line, "{test}: the replay resolves the same set");

    // ngfxe run --no-landmarks
    let bare = dir.join("bare.ngrl").display().to_string();
    let (code, out, err) = in_process(&[
        "run",
        "--no-landmarks",
        "--flash",
        &die_s,
        "--steps",
        "0",
        "--log",
        &bare,
    ]);
    assert_eq!(code, 0, "{test}: ngfxe run --no-landmarks exited {code}:\n{out}\n{err}");
    assert_eq!(
        landmarks_line(&out),
        none_line(build),
        "{test}: --no-landmarks is the run without a set"
    );
    let (header, _) = decode_replay(&std::fs::read(&bare).expect("the log")).expect("a replay log");
    assert!(
        !header.blobs.iter().any(|(k, _)| *k == BlobKind::Signatures),
        "{test}: --no-landmarks logs no set: {:?}",
        header.blobs
    );
    say(&format!("{test}: {line}"));
}

#[test]
fn nhl4jx_v0541() {
    trial("nhl4jx-v0541");
}

#[test]
fn nhm7_v0620() {
    trial("nhm7-v0620");
}

#[test]
fn npl5_v0317() {
    trial("npl5-v0317");
}

#[test]
fn rh19_v0310() {
    trial("rh19-v0310");
}

#[test]
fn rh19_v0631() {
    trial("rh19-v0631");
}

#[test]
fn rh20_0408() {
    trial("rh20-0408");
}

#[test]
fn rh20_0634() {
    trial("rh20-0634");
}

#[test]
fn rh37_v0622() {
    trial("rh37-v0622");
}

#[test]
fn rm30_v0522() {
    trial("rm30-v0522");
}

#[test]
fn rm37_0310() {
    trial("rm37-0310");
}

#[test]
fn rm37_0410() {
    trial("rm37-0410");
}

#[test]
fn rm37_0420() {
    trial("rm37-0420");
}

#[test]
fn rm37_0440() {
    trial("rm37-0440");
}
