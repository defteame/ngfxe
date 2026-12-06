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

#![allow(clippy::print_stderr)]

use std::path::Path;

use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{PlugAction, PlugAt};
use ngfxe_emu_spec::count::parse_count_all;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::session::{Driven, Logged, replay_and_hold};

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
