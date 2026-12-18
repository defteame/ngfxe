// SPDX-License-Identifier: MPL-2.0

//! The replay trial: a session driven as an app drives one (keys, a key-up for a key not held, a hold, a text message,
//! a plug, a save, keys and a call, a load of the save, keys, a hang-up, an unplug), its replay log written as a
//! frontend writes it. `ngfxe run --replay` (in process) then runs the log to the session's last step: its
//! `--snapshot-out` equals the session's end snapshot byte for byte, header included; its `--log` holds the same
//! records, each command in the same epoch at the same step; the key-up for a key not held is dropped, counted and
//! never logged; the load starts epoch 1.
//!
//! `NGFXE_REPLAY_STEPS`: the session's length (default 60 M steps). `NGFXE_BUILDS` narrows the six builds.
//! `NGFXE_REPLAY_KEEP` keeps each build's log, snapshots and replay files. Default tier (`gate` profile, `--ignored`);
//! skipped for a build whose die the factory's cache lacks.
//!
//! A kept phone's RTC (`--rtc`), on one build of each shipped model: the log pins the state the session started with,
//! and `ngfxe run --replay` starts from it, neither reading nor writing the file the phone kept on after the session,
//! also where the log comes from an exported phone; a new phone's first session, which started with no backup cell,
//! replays with none, the file its end wrote left as it is.

#![allow(clippy::print_stderr)]

use std::path::Path;

use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{PlugAction, PlugAt, RtcState};
use ngfxe_emu_proto::decode_replay;
use ngfxe_emu_spec::count::parse_count_all;
use ngfxe_host::rtc::{BackupCell, RESET};
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::session::{Driven, Logged, in_process, replay_and_hold, sections_differing};

/// The session's length: `NGFXE_REPLAY_STEPS`, or 60 M.
fn steps() -> u64 {
    std::env::var("NGFXE_REPLAY_STEPS")
        .ok()
        .and_then(|v| parse_count_all(v.trim()))
        .unwrap_or(60_000_000)
}

/// The session as a GUI drives it: its log written to `dir/session.ngrl`, the loaded save to `dir/snapshots/`.
#[inline(never)]
fn drive(test: &str, die: &Path, dir: &Path) -> Logged {
    let total = steps();
    let t = total / 12;
    let mut d = Driven::open(test, die, |_, _| {});
    d.run_to(3 * t);
    d.press("5", 1_000_000);
    let seven = d.key("7");
    d.command(Command::Key {
        key: seven,
        down: false,
    }); // not held: dropped, counted, not logged
    let hash = d.key("#");
    d.command(Command::Hold { key: hash, ms: 300 });
    d.run_to(4 * t);
    d.command(Command::SmsIn {
        from: String::from("+15550100"),
        text: String::from("replay trial"),
    });
    d.run_to(4 * t + 3_000_000);
    d.command(Command::Plug {
        what: PlugAt::new("charger-jack", "charger"),
        action: PlugAction::In,
    });
    d.run_to(5 * t);
    d.command(Command::SaveSnapshot);
    let (saved_at, saved) = d.saves.last().cloned().expect("the save's snapshot");
    std::fs::write(dir.join("snapshots").join("save.snap"), &saved).expect("the save kept");
    d.press("1", 2_000_000);
    d.command(Command::CallIn {
        from: String::from("+15550123"),
    });
    d.run_to(6 * t);
    d.command(Command::LoadSnapshot(saved.clone()));
    assert_eq!(d.s.status().epoch, 1, "{test}: the load starts epoch 1");
    assert_eq!(d.s.steps(), saved_at, "{test}: the load goes back to the save's step");
    d.press("2", 1_000_000);
    d.run_to(6 * t);
    d.command(Command::Hangup);
    d.command(Command::Plug {
        what: PlugAt::new("charger-jack", "charger"),
        action: PlugAction::Out,
    });
    d.run_to(7 * t);
    d.press("9", 500_000);
    d.run_to(total);
    d.command(Command::SaveSnapshot);
    let (end_at, end) = d.saves.last().cloned().expect("the end snapshot");
    d.s.end();
    d.drain();
    assert_eq!(
        d.s.dropped_key_ups(),
        1,
        "{test}: the key-up for a key not held is dropped"
    );
    let kinds: Vec<String> = d.records.iter().map(|r| format!("{:?}", r.entry)).collect();
    assert!(
        !kinds
            .iter()
            .any(|k| k.contains("KeyId(") && k.contains(&format!("KeyId({})", seven.0))),
        "{test}: the dropped key-up is not logged: {kinds:?}"
    );
    std::fs::write(dir.join("session.ngrl"), &d.log).expect("the log written");
    Logged {
        records: d.records.clone(),
        end_at,
        end,
    }
}

/// The replay: `ngfxe run --replay`, in process, and what it left held to the session's, its end save included.
#[inline(never)]
fn replay_holds(test: &str, die: &Path, dir: &Path, l: &Logged) {
    replay_and_hold(test, die, dir, l);
    let replayed_save = std::fs::read(dir.join(format!("replay-{}.snap", l.end_at))).expect("the replayed save");
    assert!(replayed_save == l.end, "{test}: the replayed save at the end differs");
}

/// The trial on one build.
fn trial(build: &str, die: &Path) {
    let test = format!("replay_trial::{build}");
    let scratch = TempDir::new(&format!("replay-trial-{build}"))
        .expect("a scratch directory")
        .keep_if("NGFXE_REPLAY_KEEP");
    let dir = scratch.path();
    std::fs::create_dir_all(dir.join("snapshots")).expect("a scratch directory");
    let l = drive(&test, die, dir);
    replay_holds(&test, die, dir, &l);
    say(&format!(
        "{test}: {} records over {} epochs to step {} replayed; the end snapshot ({} bytes) equal, every section; \
         the replay's log equal record for record",
        l.records.len(),
        l.records.last().map_or(0, |r| r.epoch + 1),
        l.end_at,
        l.end.len()
    ));
}

#[test]
#[ignore = "the default tier's replay trial: cargo xtask validate --tier default (gate profile)"]
fn a_logged_session_replays_exactly() {
    let mut ran = 0;
    // the session opens on its default, the stand-in, so only the builds it covers (`TestBuild::first_dsp_generation`)
    for build in ngfxe_tests::builds().trialled().selected().first_dsp_generation().ids() {
        let Some(die) = ngfxe_tests::die_or_skip(&format!("replay_trial::{build}"), build) else {
            continue;
        };
        trial(build, &die);
        ran += 1;
    }
    eprintln!("replay_trial: {ran} build(s) replayed");
}

/// One build of each shipped model, as the SIM card's trial has them (`sim_kept`).
const KEPT_RTC: [&str; 8] = [
    "rh20-0634",
    "rm37-0440",
    "nhl4jx-v0541",
    "rh37-v0622",
    "npl5-v0317",
    "rm30-v0522",
    "rh19-v0631",
    "nhm7-v0620",
];

/// The kept-RTC session's length.
const RTC_STEPS: &str = "20000000";

/// The RTC file's bytes for the cell at `seconds` (the registers' first values), written at `at` (seconds since 1970).
fn rtc_file(seconds: u64, at: i64) -> Vec<u8> {
    let cell = BackupCell { seconds, ..RESET };
    ngfxe_host::rtc::to_native_text(&ngfxe_host::rtc::format(&cell, at))
}

/// `ngfxe run --replay LOG` on `die`, in process, to the session's end, its machine there written to `out` and its own
/// log beside it; held to the session's `end`, byte for byte. Returns the RTC the replay started from, as its own log
/// pins it.
fn replays_to_its_end(test: &str, how: &str, die: &Path, log: &Path, out: &Path, end: &[u8]) -> Option<RtcState> {
    let relog = out.with_extension("ngrl");
    let (code, so, se) = in_process(&[
        "run",
        "--flash",
        &die.display().to_string(),
        "--replay",
        &log.display().to_string(),
        "--steps",
        RTC_STEPS,
        "--snapshot-out",
        &out.display().to_string(),
        "--log",
        &relog.display().to_string(),
        "--quiet",
    ]);
    assert_eq!(code, 0, "{test}: {how}: ngfxe run --replay exited {code}:\n{so}\n{se}");
    let got = std::fs::read(out).expect("the replay's end");
    assert!(
        got == end,
        "{test}: {how}: the replay's machine is not the session's:\n  {}",
        sections_differing(end, &got)
    );
    let (header, _) = decode_replay(&std::fs::read(&relog).expect("the replay's log")).expect("a log");
    header.rtc
}

/// The kept RTC's replay on `build`'s die: the session starts from the phone's file, which a later session then moves
/// on; the log replays to the session's machine byte for byte with the file left as it is, `--rtc` beside `--replay`
/// is refused in words, and the log as an export gives it (the file named without its folders) replays the same in
/// the exported phone's folder, where that name finds the phone's file.
fn rtc_trial(test: &str, build: &str, die: &Path) {
    let scratch = TempDir::new(&format!("replay-trial-rtc-{build}"))
        .expect("a scratch directory")
        .keep_if("NGFXE_REPLAY_KEEP");
    let d = scratch.path();
    let (rtc, log, end) = (d.join("rtc.txt"), d.join("session.ngrl"), d.join("end.snap"));
    // the phone's clock as its last session left it: day 3, 10:00 (the run adds the host's time since it was written)
    std::fs::write(&rtc, rtc_file(3 * 86_400 + 36_000, 1_765_000_000)).expect("the RTC file");
    let (code, so, se) = in_process(&[
        "run",
        "--flash",
        &die.display().to_string(),
        "--rtc",
        &rtc.display().to_string(),
        "--log",
        &log.display().to_string(),
        "--steps",
        RTC_STEPS,
        "--snapshot-out",
        &end.display().to_string(),
        "--quiet",
    ]);
    assert_eq!(code, 0, "{test}: the session exited {code}:\n{so}\n{se}");
    let logged = std::fs::read(&log).expect("the session's log");
    let (header, _) = decode_replay(&logged).expect("a log");
    assert!(
        header.rtc.is_some(),
        "{test}: the log pins the RTC the session started with"
    );
    let end = std::fs::read(&end).expect("the session's end");
    // the phone keeps its clock on after the session: a later session wrote it, a day on
    let moved = rtc_file(4 * 86_400, 1_765_100_000);
    std::fs::write(&rtc, &moved).expect("the RTC file moved on");
    let from = replays_to_its_end(test, "the phone's log", die, &log, &d.join("replay.snap"), &end);
    assert_eq!(from, header.rtc, "{test}: the replay starts from the RTC its log pins");
    assert!(
        std::fs::read(&rtc).expect("the RTC file") == moved,
        "{test}: the replay wrote the phone's RTC file"
    );
    let (code, _, se) = in_process(&[
        "run",
        "--flash",
        &die.display().to_string(),
        "--replay",
        &log.display().to_string(),
        "--rtc",
        &rtc.display().to_string(),
        "--steps",
        RTC_STEPS,
        "--quiet",
    ]);
    assert!(
        code != 0 && se.contains("--rtc may not be given with it"),
        "{test}: --rtc beside --replay: exit {code}: {se}"
    );
    // the phone exported: its log names the RTC file without its folders, so it is replayed in the phone's folder
    let phone = d.join("exported");
    let rel = "replays/1/session.ngrl";
    let given = ngfxe_app_model::travel::given_out(rel, &logged, true).expect("the log goes into an export");
    let (h, _) = decode_replay(&given).expect("an exported log");
    assert_eq!(
        h.options.rtc.file.as_ref().map(|p| p.0.as_str()),
        Some("rtc.txt"),
        "{test}: the export names the RTC file alone"
    );
    std::fs::create_dir_all(phone.join("replays").join("1")).expect("the phone's folder");
    std::fs::write(phone.join(rel), &given).expect("the exported log");
    std::fs::write(phone.join("rtc.txt"), &moved).expect("the exported RTC file");
    let was = std::env::current_dir().expect("the working folder");
    std::env::set_current_dir(&phone).expect("the phone's folder");
    let exported = std::panic::catch_unwind(|| {
        replays_to_its_end(
            test,
            "the exported phone's log",
            die,
            &phone.join(rel),
            &d.join("exported.snap"),
            &end,
        )
    });
    std::env::set_current_dir(was).expect("the working folder again");
    let from = exported.unwrap_or_else(|e| std::panic::resume_unwind(e));
    assert_eq!(
        from, header.rtc,
        "{test}: the exported phone's replay starts from the RTC its log pins"
    );
    assert!(
        std::fs::read(phone.join("rtc.txt")).expect("the exported RTC file") == moved,
        "{test}: the replay wrote the exported phone's RTC file"
    );
    say(&format!(
        "{test}: the session from a kept RTC replayed to its machine, the phone's log and the exported one, the RTC file \
         neither read nor written; --rtc beside --replay refused"
    ));
}

/// A kept phone's session replays on the RTC its log pins, on one build of each shipped model. The replay runs in
/// the exported phone's folder for a while (the process's working folder), so the trial runs alone, as the default
/// tier runs this file (one thread).
#[test]
#[ignore = "the default tier's replay trial: cargo xtask validate --tier default (gate profile)"]
fn a_kept_phones_session_replays_on_the_rtc_its_log_pins() {
    let mut ran = 0;
    for build in KEPT_RTC {
        let test = format!("replay_trial::rtc::{build}");
        let Some(die) = ngfxe_tests::selected_die_or_skip(&test, build) else {
            continue;
        };
        rtc_trial(&test, build, &die);
        ran += 1;
    }
    eprintln!("replay_trial: the kept RTC replayed on {ran} build(s)");
}

/// A new phone's first session on `build`'s die: `--rtc` names a file that is not there yet, so the session starts with
/// no backup cell and its log pins none; the session's end writes the file. The log replays to the session's machine
/// byte for byte, starting with no cell (its own log pins none), and the file's bytes stay as the session wrote them.
fn new_cell_trial(test: &str, build: &str, die: &Path) {
    let scratch = TempDir::new(&format!("replay-trial-new-cell-{build}"))
        .expect("a scratch directory")
        .keep_if("NGFXE_REPLAY_KEEP");
    let d = scratch.path();
    let (rtc, log, end) = (d.join("rtc.txt"), d.join("session.ngrl"), d.join("end.snap"));
    let (code, so, se) = in_process(&[
        "run",
        "--flash",
        &die.display().to_string(),
        "--rtc",
        &rtc.display().to_string(),
        "--log",
        &log.display().to_string(),
        "--steps",
        RTC_STEPS,
        "--snapshot-out",
        &end.display().to_string(),
        "--quiet",
    ]);
    assert_eq!(code, 0, "{test}: the session exited {code}:\n{so}\n{se}");
    let (header, _) = decode_replay(&std::fs::read(&log).expect("the session's log")).expect("a log");
    assert_eq!(
        header.rtc, None,
        "{test}: the log pins no RTC: the session started with no backup cell"
    );
    let written = std::fs::read(&rtc).expect("the RTC file the session's end wrote");
    let end = std::fs::read(&end).expect("the session's end");
    let from = replays_to_its_end(test, "the first session's log", die, &log, &d.join("replay.snap"), &end);
    assert_eq!(from, None, "{test}: the replay starts with no backup cell");
    assert!(
        std::fs::read(&rtc).expect("the RTC file") == written,
        "{test}: the replay wrote the RTC file the session's end wrote"
    );
    say(&format!(
        "{test}: the first session, from no backup cell, replayed to its machine with none; the RTC file its end \
         wrote neither read nor written"
    ));
}

/// A new phone's first session replays with no backup cell, as it started, on one build of each shipped model.
#[test]
#[ignore = "the default tier's replay trial: cargo xtask validate --tier default (gate profile)"]
fn a_new_phones_first_session_replays_with_no_backup_cell() {
    let mut ran = 0;
    for build in KEPT_RTC {
        let test = format!("replay_trial::new_cell::{build}");
        let Some(die) = ngfxe_tests::selected_die_or_skip(&test, build) else {
            continue;
        };
        new_cell_trial(&test, build, &die);
        ran += 1;
    }
    eprintln!("replay_trial: the first session with no backup cell replayed on {ran} build(s)");
}
