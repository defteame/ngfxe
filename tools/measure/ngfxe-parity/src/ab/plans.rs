// SPDX-License-Identifier: MPL-2.0

//! The snapshot plans as the A/B runs them (`ab --long`: the long legs add the snapshot plans): every
//! run the long tier's trial makes of a plan — run A the whole way with its points, its ring, its screenshots and its
//! sound; each point's snapshot restored in a new process and run to the next point; a rewind case's run to the
//! failure with the ring and without it, and the ring's capture replayed with and without a probe — made by one
//! `ngfxe`, every file and stream kept for the comparison. The trial (`tests/tests/snapshot_plans.rs`) judges each
//! binary's restores against itself; the A/B compares two binaries' runs with each other, so it runs the same command
//! lines and judges nothing here.
//!
//! The table and the command lines are [`table`]'s: one table, one builder of each run, two users (the trial reads
//! them from here).

use std::path::{Path, PathBuf};

use crate::Error;
use crate::ab::{Prog, run_logged};

pub mod table;

use table::{
    Capture, Mark, PLANS, Plan, REWIND, RewindCase, RewindRun, base_args, builds, rewind_args, run_a_args, run_b_args,
};

/// A plan or a rewind case, by name.
#[derive(Copy, Clone)]
pub(crate) enum Which {
    /// A plan of points.
    Plan(&'static Plan),
    /// A rewind case.
    Rewind(&'static RewindCase),
}

impl std::fmt::Debug for Which {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.name())
    }
}

impl Which {
    /// Its name.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Which::Plan(p) => p.name,
            Which::Rewind(r) => r.name,
        }
    }

    /// Its scenario script, or none.
    pub(crate) fn scenario(self) -> &'static str {
        match self {
            Which::Plan(p) => p.scenario,
            Which::Rewind(r) => r.scenario,
        }
    }
}

/// Every plan and rewind case, in the trial's order.
pub(crate) fn all() -> Vec<Which> {
    PLANS
        .iter()
        .map(Which::Plan)
        .chain(REWIND.iter().map(Which::Rewind))
        .collect()
}

/// Whether `build` is one the plans run on.
pub(crate) fn runs_on(build: &str) -> bool {
    builds().contains(&build)
}

/// Reads a mark line (the trial's `^snapshot  step (\d+) -> (.+?) \(([\w-]+)\)  audio-samples (\d+)`).
pub(crate) fn mark(line: &str) -> Option<Mark> {
    let rest = line.strip_prefix("snapshot  step ")?;
    let (step, rest) = rest.split_once(" -> ")?;
    let (head, _samples) = rest.rsplit_once(")  audio-samples ")?;
    let (path, why) = head.rsplit_once(" (")?;
    if why.is_empty() || !why.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-') {
        return None;
    }
    Some(Mark {
        step: step.parse().ok()?,
        path: PathBuf::from(path),
        why: why.to_owned(),
    })
}

/// The ring's report of a failure (the trial's `rewound`): `rewind    WHAT at step N: the ring's oldest capture, step C
/// (D steps before), -> PATH`.
pub(crate) fn rewound(line: &str) -> Option<Capture> {
    let rest = line.strip_prefix("rewind    ")?;
    let (head, path) = rest.rsplit_once(", -> ")?;
    let (what_at, cap) = head.split_once(": the ring's oldest capture, step ")?;
    let (_, at) = what_at.rsplit_once(" at step ")?;
    let cap = cap.split_once(' ')?.0;
    Some(Capture {
        at: at.parse().ok()?,
        cap: cap.parse().ok()?,
        path: PathBuf::from(path),
    })
}

fn mkdir(d: &Path) -> Result<PathBuf, Error> {
    std::fs::create_dir_all(d).map_err(|e| Error::io("make", d, &e))?;
    Ok(d.to_path_buf())
}

/// What every run of a plan or a rewind case starts with ([`base_args`]), its files written into `dir`.
fn base(die: &Path, args: &[&str], scenario: &str, recorded: &[String], dir: &Path) -> Result<Vec<String>, Error> {
    base_args(die, args, scenario, recorded, dir).map_err(|e| Error::Run(e.to_string()))
}

/// A plan's runs (the trial's `check_plan`, its command lines only) into `dir`, its script `scenario`
/// ([`table::script_on`]).
///
/// # Errors
///
/// A run that cannot be started, a file that cannot be written.
pub(crate) fn run_plan(
    exe: Prog<'_>,
    die: &Path,
    recorded: &[String],
    plan: &Plan,
    scenario: &str,
    dir: &Path,
) -> Result<(), Error> {
    mkdir(dir)?;
    let base = base(die, plan.args, scenario, recorded, dir)?;
    // run A: the whole way, with a rewind ring the restored runs lack
    let da = mkdir(&dir.join("A"))?;
    let ran = run_logged(exe, &run_a_args(plan, &base, &da), dir, "A")?;
    if ran.code != 0 {
        return Ok(());
    }
    let out = String::from_utf8_lossy(&ran.out);
    let marks: Vec<Mark> = out.lines().filter_map(mark).filter(|m| m.why != "end").collect();
    // B_k: each snapshot, restored in a new process, to the next point
    for k in 0..marks.len() {
        let db = mkdir(&dir.join(format!("B{k}")))?;
        run_logged(exe, &run_b_args(plan, &base, &marks, k, &db), dir, &format!("B{k}"))?;
    }
    Ok(())
}

/// A rewind case's runs (the trial's `check_rewind`, its command lines only) into `dir`, its script `scenario`
/// ([`table::script_on`]).
///
/// # Errors
///
/// A run that cannot be started, a file that cannot be written.
pub(crate) fn run_rewind(
    exe: Prog<'_>,
    die: &Path,
    recorded: &[String],
    case: &RewindCase,
    scenario: &str,
    dir: &Path,
) -> Result<(), Error> {
    mkdir(dir)?;
    let base = base(die, case.args, scenario, recorded, dir)?;
    let (da, dc) = (mkdir(&dir.join("A"))?, mkdir(&dir.join("C"))?);
    // A: with the ring, to the failure
    let ran = run_logged(exe, &rewind_args(case, &base, RewindRun::A, &da), dir, "A")?;
    // C: without the ring -- the same run
    run_logged(exe, &rewind_args(case, &base, RewindRun::C, &dc), dir, "C")?;
    let out = String::from_utf8_lossy(&ran.out);
    let Some(capture) = out.lines().find_map(rewound) else {
        return Ok(());
    };
    // B and B2: the capture, restored in a new process, to the failure; B2 with a probe armed
    for r in [RewindRun::B(&capture), RewindRun::B2(&capture)] {
        let d = mkdir(&dir.join(r.name()))?;
        run_logged(exe, &rewind_args(case, &base, r, &d), dir, r.name())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_run_lines_are_read_as_the_trial_reads_them() {
        let m = mark(r"snapshot  step 100000123 -> C:\w\A-100000123.snap (dma)  audio-samples 4410").unwrap();
        assert_eq!(
            m,
            Mark {
                step: 100_000_123,
                path: PathBuf::from(r"C:\w\A-100000123.snap"),
                why: String::from("dma"),
            }
        );
        assert_eq!(mark("snapshot  step 5 -> x (y z)  audio-samples 1"), None);
        let r = rewound(
            r"rewind    scenario failed at step 1520000000: the ring's oldest capture, step 1440000000 (80000000 steps before), -> C:\w\rw-1440000000.snap",
        )
        .unwrap();
        assert_eq!(
            r,
            Capture {
                at: 1_520_000_000,
                cap: 1_440_000_000,
                path: PathBuf::from(r"C:\w\rw-1440000000.snap"),
            }
        );
    }

    #[test]
    fn the_table_is_the_trials() {
        assert_eq!(all().len(), 5);
        assert_eq!(builds().len(), 11, "fifty-five plans: five on eleven builds");
        assert!(all().iter().all(|w| !w.name().is_empty()));
    }
}
