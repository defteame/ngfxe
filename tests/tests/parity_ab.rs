// SPDX-License-Identifier: MPL-2.0

//! Negative controls for the Rust-against-Rust A/B on a real die. Both sides run the trial binary's `ngfxe`
//! (`cli_runs`), so they are the same program (the positive control); the differences are planted:
//!
//! 1. Files planted after B's pass. In the `boot` unit, a flipped byte of section `upp.ctsi` is reported as
//!    `upp.ctsi+6` with both bytes and the field `d->mask` (by B's schema), and covered by the move
//!    `expect boot/*/s-2000000.snap#upp.ctsi`; two swapped stdout lines, which no move names, make the unit DIFFERENT.
//!    An `expect` nothing matches (`dr4t/*/s.dr4t`) is reported as a move that did not happen; the untouched `dr4t`
//!    unit is SAME. `--bisect` reruns both sides from before the plant and finds them equal.
//! 2. A real difference: B presses a key A does not (`--b-arg --keys --b-arg 5M:5`); `--bisect` finds the step of the
//!    press, and the first differing snapshot names the first differing field.
//!
//! The legs are short (a 16 M-step boot with 16 points, a 1 M-step DR4T). The die comes from the factory's cache
//! (`NGFXE_CACHE`); without it the trial is skipped. Default tier.

#![allow(clippy::print_stdout)]

use ngfxe_tests::cli_runs;

use std::path::{Path, PathBuf};

use ngfxe_parity::ab::{self, Leg, Move, Plant, Report, ScenarioMode, UnitReport, Verdict};
use ngfxe_parity::scratch::Scratch;
use ngfxe_testkit::corpus::Root;
use ngfxe_testkit::trial::{self, Failed, Trial};

/// The build the controls run on (the scenario tiers' first).
const BUILD: &str = "rh20-0408";

/// The trial's lengths: 16 points of a 16 M-step boot, and 1 M steps of DR4T.
const BOOT: u64 = 16_000_000;
const DR4T: u64 = 1_000_000;

/// The step B's key lands on, and the one before it: the first differing step and the last equal one.
const KEY_STEP: u64 = 5_000_000;

/// The A/B of the trial binary against itself on [`BUILD`], B's arguments and the plants and moves given.
fn ab_of(legs: Vec<Leg>, plants: Vec<Plant>, moves: Vec<Move>, b_args: &[&str]) -> Result<(Report, String), Failed> {
    let exe = std::env::current_exe().map_err(|e| Failed::from(e.to_string()))?;
    let scratch = Scratch::temp("ab-trial").map_err(|e| Failed::from(e.to_string()))?;
    let o = ab::Opts {
        a: exe.clone(),
        b: exe,
        a_label: String::from("the trial binary"),
        b_label: String::from("the trial binary, perturbed"),
        repo: ngfxe_testkit::corpus::repo_root(),
        legs,
        // the build's die from the factory's cache, as `die_or_why` found it
        builds: vec![String::from(BUILD)],
        // one unit at a time: the two trials run side by side inside the job quota
        jobs: 1,
        retries: 0,
        long_scenarios: false,
        device_content: None,
        scenario_mode: ScenarioMode::Tier,
        plants,
        moves,
        bisect: true,
        env: vec![(String::from(cli_runs::CLI_VAR), String::from("1"))],
        b_args: b_args.iter().map(|a| String::from(*a)).collect(),
        boot_steps: BOOT,
        dr4t_steps: DR4T,
    };
    let r = ab::ab(&o, &scratch, &|l: &str| println!("{l}")).map_err(|e| Failed::from(e.to_string()))?;
    let text = ab::table::text(&r);
    print!("{text}");
    Ok((r, text))
}

fn unit(r: &Report, leg: Leg) -> Result<&UnitReport, Failed> {
    r.units
        .iter()
        .find(|u| u.leg == leg)
        .ok_or_else(|| Failed::from(format!("no {} unit", leg.name())))
}

fn planted(die: &Path) -> Result<(), Failed> {
    if !die.is_file() {
        return Err(Failed::from(format!("{} is gone", die.display())));
    }
    let rel = PathBuf::from("boot").join(BUILD);
    let (r, text) = ab_of(
        vec![Leg::Boot, Leg::Dr4t],
        vec![
            Plant::Snap {
                rel: rel.clone(),
                file: PathBuf::from("s-2000000.snap"),
                section: String::from("upp.ctsi"),
                offset: 6,
            },
            Plant::Swap {
                rel,
                file: PathBuf::from("boot.out"),
                line: 2,
            },
        ],
        vec![
            Move::parse(true, "boot/*/s-2000000.snap#upp.ctsi").unwrap(),
            Move::parse(true, "dr4t/*/s.dr4t").unwrap(),
        ],
        &[],
    )?;
    let (boot, dr4t) = (unit(&r, Leg::Boot)?, unit(&r, Leg::Dr4t)?);
    if dr4t.verdict != Verdict::Same || dr4t.files < 5 {
        return Err(Failed::from(format!(
            "the unplanted unit: {:?} over {} file(s) (want SAME over its trace, stdout, stderr, exit, command)",
            dr4t.verdict, dr4t.files
        )));
    }
    if boot.verdict != Verdict::Differ || boot.diffs.len() != 2 {
        return Err(Failed::from(format!(
            "the planted unit: {:?}, {:?}",
            boot.verdict, boot.diffs
        )));
    }
    let (out, snap) = (&boot.diffs[0], &boot.diffs[1]);
    if out.path != Path::new("boot.out") || !out.what.starts_with("line 2: A «") || !out.moved_by.is_empty() {
        return Err(Failed::from(format!("the swapped line, which no move names: {out:?}")));
    }
    if snap.path != Path::new("s-2000000.snap")
        || !snap.what.starts_with("upp.ctsi+6 ")
        || !snap.what.contains("1 section differs")
        || !snap
            .what
            .contains("; the field, by B's schema: upp.ctsi+6: d->mask (u16s): A [0] ")
        || snap.moved_by != [0]
    {
        return Err(Failed::from(format!(
            "the planted byte, which the first move names: {snap:?}"
        )));
    }
    let unmoved: Vec<&str> = r.unmoved().iter().map(|m| m.spelling.as_str()).collect();
    if unmoved != ["expect dr4t/*/s.dr4t"] || r.passed() {
        return Err(Failed::from(format!(
            "the expectation nothing met: {unmoved:?}, passed {}",
            r.passed()
        )));
    }
    let line = "parity ab: DIFFERENT -- 1 of 2 unit(s) differ outside the named moves or failed; 1 expectation(s) did \
                not move: expect dr4t/*/s.dr4t";
    if !text.contains(line) {
        return Err(Failed::from("the line to read does not say both"));
    }
    let not_theirs = "the difference at step 2000000 is not the machines': run again from step 1000000, both sides \
                      agree at 2000000";
    if !boot.notes.iter().any(|n| n.starts_with(not_theirs)) {
        return Err(Failed::from(format!(
            "the bisection of a planted file: {:?}",
            boot.notes
        )));
    }
    Ok(())
}

fn keyed(die: &Path) -> Result<(), Failed> {
    if !die.is_file() {
        return Err(Failed::from(format!("{} is gone", die.display())));
    }
    let (r, _) = ab_of(vec![Leg::Boot], Vec::new(), Vec::new(), &["--keys", "5M:5"])?;
    let boot = unit(&r, Leg::Boot)?;
    let first_snap = boot
        .diffs
        .iter()
        .find(|d| d.path.extension().is_some_and(|x| x == "snap"));
    let cmd = boot.diffs.iter().any(|d| d.path == Path::new("boot.cmd"));
    if boot.verdict != Verdict::Differ
        || !cmd
        || first_snap.map(|d| d.path.as_path()) != Some(Path::new("s-5000000.snap"))
    {
        return Err(Failed::from(format!(
            "B's key: {:?}, first differing snapshot {first_snap:?}, the command line named {cmd}",
            boot.verdict
        )));
    }
    if !first_snap.is_some_and(|d| d.what.contains("; the field, by B's schema: ")) {
        return Err(Failed::from(format!(
            "B's key: the first differing snapshot's field is not named: {first_snap:?}"
        )));
    }
    let want = format!("the first differing step: {KEY_STEP} (equal at {}, ", KEY_STEP - 1);
    if !boot
        .notes
        .iter()
        .any(|n| n.starts_with(&want) && n.contains("; the field, by B's schema: "))
    {
        return Err(Failed::from(format!(
            "the bisection of B's key: {:?} (want {want}…)",
            boot.notes
        )));
    }
    Ok(())
}

fn main() {
    cli_runs::serve();
    let names = [
        "parity ab: planted differences named and judged against the named moves, the rest the same; the bisection \
         says they are not the machines'",
        "parity ab: a key only B presses bisected to the step it lands on",
    ];
    let trials: Vec<Trial> = match ngfxe_testkit::corpus::die_or_why(BUILD) {
        Err(e) => names.iter().map(|n| trial::no_die(n, &e)).collect(),
        Ok(die) => {
            let d2 = die.clone();
            vec![
                Trial::test(names[0], move || planted(&die)),
                Trial::test(names[1], move || keyed(&d2)),
            ]
        }
    };
    trial::run(
        trials
            .into_iter()
            .map(|t| t.with_kind(Root::Cache.canonical()))
            .collect(),
    );
}
