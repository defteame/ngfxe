// SPDX-License-Identifier: MPL-2.0

//! The coverage table on a real boot (`--coverage`, `--coverage-out`): `ngfxe run` on a tested die, HLE and LLE, is the
//! same machine with and without the table (snapshots, DR4T trace, every printed line but the table's). The table
//! counts the blocks the firmware touched, prints under `--quiet`, and matches its file. Default tier (`--ignored`);
//! needs the cached die (`ngfxe factory build rh20-0408`).

use std::path::Path;

use ngfxe_testkit::scratch::TempDir;
use ngfxe_tests::session::{in_process, sections_differing};

/// The build.
const BUILD: &str = "rh20-0408";
/// Steps to about 15 s of the phone's time: past the boot, the DSP running.
const STEPS: u64 = 400_000_000;

/// `ngfxe run --flash die --mute more…`: its exit and what it printed.
fn run(die: &Path, more: &[String]) -> (u8, String, String) {
    let mut a = vec![
        String::from("run"),
        String::from("--flash"),
        die.display().to_string(),
        String::from("--mute"),
    ];
    a.extend_from_slice(more);
    in_process(&a)
}

/// `text` without the table (from its first line to its last, each a `coverage: ` head or a row), the runs' two folders
/// read as one.
fn without_the_table(text: &str) -> String {
    let mut inside = false;
    let mut out = String::new();
    for l in text.lines() {
        inside = l.starts_with("coverage: ") || (inside && l.starts_with("  "));
        if !inside {
            out.push_str(l);
            out.push('\n');
        }
    }
    out.replace("-armed", "-plain")
}

/// The files and the streams of one run, in `dir`.
struct Ran {
    snapshot: Vec<u8>,
    trace: Vec<u8>,
    out: String,
}

fn one(die: &Path, dsp: &str, dir: &Path, more: &[&str]) -> Ran {
    std::fs::create_dir_all(dir).unwrap();
    let (snap, trace) = (dir.join("end.snap"), dir.join("run.dr4t"));
    let mut args: Vec<String> = ["--dsp", dsp, "--steps", &STEPS.to_string()]
        .into_iter()
        .map(String::from)
        .collect();
    args.extend([
        String::from("--snapshot-out"),
        snap.display().to_string(),
        String::from("--trace"),
        trace.display().to_string(),
    ]);
    args.extend(more.iter().map(|s| (*s).to_owned()));
    let (code, out, err) = run(die, &args);
    assert_eq!(code, 0, "{err}");
    Ran {
        snapshot: std::fs::read(&snap).unwrap(),
        trace: std::fs::read(&trace).unwrap(),
        out,
    }
}

#[test]
#[ignore = "a firmware trial: the default tier's `coverage` step"]
fn the_table_changes_nothing_and_reports_what_it_saw() {
    let Some(die) = ngfxe_tests::selected_die_or_skip("the_table_changes_nothing_and_reports_what_it_saw", BUILD)
    else {
        return;
    };
    let scratch = TempDir::new("coverage").expect("a scratch directory");
    let work = scratch.path();
    for dsp in ["hle", "lle"] {
        let rows = work.join(format!("{dsp}.tsv"));
        let plain = one(&die, dsp, &work.join(format!("{dsp}-plain")), &[]);
        let armed = one(
            &die,
            dsp,
            &work.join(format!("{dsp}-armed")),
            &["--coverage", "--coverage-out", &rows.display().to_string()],
        );
        assert!(
            plain.snapshot == armed.snapshot,
            "{dsp}: the machine moved: {}",
            sections_differing(&plain.snapshot, &armed.snapshot)
        );
        assert!(plain.trace == armed.trace, "{dsp}: the DR4T trace moved");
        assert_eq!(
            without_the_table(&plain.out),
            without_the_table(&armed.out),
            "{dsp}: a line moved"
        );

        // the table: every block the access-control table lists, the boot's blocks touched
        let first = armed.out.lines().find(|l| l.starts_with("coverage: ")).unwrap();
        assert!(first.starts_with("coverage: 22 blocks, "), "{first}");
        assert!(armed.out.contains("\ncoverage: not part of the run's identity"));
        assert!(armed.out.lines().any(|l| l == "coverage: blocks"));
        let rows = std::fs::read_to_string(&rows).unwrap();
        let mut lines = rows.lines();
        assert_eq!(
            lines.next().unwrap(),
            "class\tblock\toffset\tname\trung\treads\twrites\tfirst_pc\tfirst_value"
        );
        // the sleep controller's own register, by its name and its rung, modelled
        assert!(
            lines.any(|l| l.starts_with("modelled\tCTSI\t0x0\tCTSIARR\tL2\t")),
            "{dsp}: no row of the CTSI's first register"
        );
    }
}

/// When asked for, it prints under `--quiet`, unlike the other tables; a report that cannot be written says so and
/// fails.
#[test]
#[ignore = "a firmware trial: the default tier's `coverage` step"]
fn it_is_printed_under_quiet_and_a_bad_path_is_refused() {
    let Some(die) = ngfxe_tests::selected_die_or_skip("it_is_printed_under_quiet_and_a_bad_path_is_refused", BUILD)
    else {
        return;
    };
    let args = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let (code, out, _) = run(&die, &args(&["--steps", "2M", "--quiet", "--coverage"]));
    assert_eq!(code, 0);
    assert!(out.contains("coverage: 22 blocks, "), "{out}");
    assert!(!out.contains("\nsteps "), "the run's tables stay quiet: {out}");

    let (_, out, _) = run(&die, &args(&["--steps", "2M", "--quiet"]));
    assert!(!out.contains("coverage"), "{out}");

    let (code, _, err) = run(
        &die,
        &args(&["--steps", "2M", "--quiet", "--coverage-out", "no-such-folder/c.tsv"]),
    );
    assert_ne!(code, 0);
    assert!(err.contains("cannot create no-such-folder/c.tsv"), "{err}");
}
