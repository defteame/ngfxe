// SPDX-License-Identifier: MPL-2.0

//! `ngfxe scenario run` after setup ([`verify_mode`]).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use ngfxe_desc::PmSource;
use ngfxe_host::console::Console;
use ngfxe_host::exit;

use crate::defs::Status;
use crate::job::{Context, Job, JobResult};
use crate::pool::{load_durations, run_pool, save_durations};
use crate::report::{self, Rules};
use crate::setup::Setup;
use crate::start::Start;
use crate::{prune, same, say};

/// `run`: the runs against the golden (with `--snapshot-check`, also a booted twin of each run from a snapshot), a
/// verdict per run (PASS, FAIL, XFAIL, XPASS; [`verdicts`]), the census and the summary.
#[inline(never)]
pub(crate) fn verify_mode(s: &Setup, rules: &Rules, snapshot_check: bool, keep: bool, con: &mut Console) -> u8 {
    let cx = Context {
        defs: &s.d,
        rules,
        exe: &s.exe,
        device_content: s.content.as_deref(),
        midlets: s.midlets.as_deref(),
    };
    let durations = load_durations(&s.dies_root);
    let t0 = Instant::now();
    // --snapshot-check: a booted twin of each run from a snapshot (`same`), both keeping each phase's end state
    let mut all: Vec<Job> = s.todo.clone();
    let mut twins: BTreeMap<usize, usize> = BTreeMap::new();
    if snapshot_check {
        for (i, j) in s.todo.iter().enumerate() {
            if s.starts.contains_key(&i) {
                let mut w = j.work.clone().into_os_string();
                w.push("-boot");
                twins.insert(i, all.len());
                all[i].end_state = true;
                all.push(Job {
                    work: PathBuf::from(w),
                    boot: true,
                    end_state: true,
                    ..j.clone()
                });
            }
        }
    }
    let (res, made) = run_pool(&cx, &all, &s.starts, &s.all_starts, &s.dies, &durations, s.jobs_n, con);
    if !snapshot_check {
        save_durations(&s.dies_root, &s.d, &all, &res);
    }
    let v = verdicts(s, &all, &res, &twins, &made, keep, con);
    prune(&s.work);
    say(con, "");
    let census = report::census_summary(all.iter().zip(&res).filter_map(|(j, r)| {
        r.as_ref().map(|r| {
            (
                (s.d.scenarios[j.scenario].name.clone(), j.build.clone(), j.boot),
                r.phases.as_slice(),
            )
        })
    }));
    for l in &census {
        say(con, l);
    }
    let tally = ["PASS", "FAIL", "XFAIL", "XPASS", "pending", "pend-ok"]
        .iter()
        .filter_map(|k| v.counts.get(k).map(|n| format!("{n} {k}")))
        .collect::<Vec<_>>()
        .join(", ");
    let mut last = format!(
        "\nngfxe scenario: {} run(s) ({tally}; {} checkpoint(s) met) in {:.0} s -- ",
        s.todo.len(),
        v.checkpoints,
        t0.elapsed().as_secs_f64()
    );
    if v.bad == 0 {
        last.push_str("OK");
    } else {
        last.push_str(&format!(
            "{} unexpected result(s); work kept in {}",
            v.bad,
            s.work.display()
        ));
    }
    if !twins.is_empty() {
        last.push_str(&format!("; {} started from a snapshot and also booted: ", twins.len()));
        if v.diff == 0 {
            last.push_str("every one the same, line for line and in its end state");
        } else {
            last.push_str(&format!("{} DIFFER", v.diff));
        }
    }
    say(con, &last);
    if v.bad > 0 || v.diff > 0 {
        exit::FAILURE
    } else {
        exit::OK
    }
}

/// The verdicts' tally.
struct Tally {
    counts: BTreeMap<&'static str, usize>,
    checkpoints: usize,
    bad: usize,
    diff: usize,
}

/// A line per run, in (scenario, build) order: its verdict, checkpoints and time, why it failed, and with a twin
/// whether the restored run printed what the booted one did.
#[inline(never)]
fn verdicts(
    s: &Setup,
    all: &[Job],
    res: &[Option<JobResult>],
    twins: &BTreeMap<usize, usize>,
    made: &BTreeMap<String, Start>,
    keep: bool,
    con: &mut Console,
) -> Tally {
    let empty = JobResult {
        why: String::from("the job did not run"),
        ..JobResult::default()
    };
    let mut t = Tally {
        counts: BTreeMap::new(),
        checkpoints: 0,
        bad: 0,
        diff: 0,
    };
    say(con, "");
    let mut order: Vec<usize> = (0..s.todo.len()).collect();
    order.sort_by(|&a, &b| {
        let (ja, jb) = (&s.todo[a], &s.todo[b]);
        (&s.d.scenarios[ja.scenario].name, &ja.build).cmp(&(&s.d.scenarios[jb.scenario].name, &jb.build))
    });
    for i in order {
        let j = &s.todo[i];
        let sc = &s.d.scenarios[j.scenario];
        let twin = twins.get(&i).copied();
        let r = res.get(twin.unwrap_or(i)).and_then(Option::as_ref).unwrap_or(&empty);
        let n = r.checkpoints.len();
        t.checkpoints += n;
        let (v, unexpected) = verdict(j.status, r.ok);
        *t.counts.entry(v).or_insert(0) += 1;
        t.bad += usize::from(unexpected);
        let mut line = format!(
            "  {v:<7} {:<18} {:<10} {n:>3} checkpoint(s) {:>6.1} s{}",
            sc.name,
            j.build,
            r.seconds,
            if r.start.is_some() { "  (from the snapshot)" } else { "" }
        );
        if v == "XPASS" {
            line.push_str(&format!(
                "\n          it PASSES now -- flip its status to passing in tests/scenarios/scenarios.toml (it was: {})",
                j.why
            ));
        } else if !r.ok {
            line.push_str(&format!("\n          {}", r.why));
            if j.status != Status::Passing {
                line.push_str(&format!("\n          known: {}", j.why));
            }
            if s.other_die.contains(&j.build) {
                line.push_str(if s.from == PmSource::Bare {
                    "\n          (the die differs from its pinned digest -- see the note above)"
                } else {
                    "\n          (the die differs from the goldens' -- see the note above)"
                });
            }
        }
        let mut same_ok = true;
        if let Some(tw) = twin {
            let restored = res.get(i).and_then(Option::as_ref).unwrap_or(&empty);
            let st = s.starts.get(&i).and_then(|k| made.get(k)).cloned().unwrap_or_default();
            let booted = res.get(tw).and_then(Option::as_ref).unwrap_or(&empty);
            let (same_run, note) = same::same_runs(booted, restored, &st, &|a, b| same::machine_states(&s.exe, a, b));
            same_ok = same_run;
            t.diff += usize::from(!same_run);
            line.push_str(&format!(
                "\n          restored: {} -- {}",
                if same_run { "SAME" } else { "DIFF" },
                note.replace('\n', "\n          ")
            ));
        }
        say(con, &line);
        if r.ok && same_ok && !keep {
            let _ = std::fs::remove_dir_all(&j.work);
            if let Some(tw) = twin {
                let _ = std::fs::remove_dir_all(&all[tw].work);
            }
        }
    }
    t
}

/// A verdict's width-7 label and whether it is unexpected.
fn verdict(status: Status, ok: bool) -> (&'static str, bool) {
    match status {
        Status::Passing => (if ok { "PASS" } else { "FAIL" }, !ok),
        Status::Failing => (if ok { "XPASS" } else { "XFAIL" }, ok),
        Status::Pending => (if ok { "pend-ok" } else { "pending" }, false),
    }
}
