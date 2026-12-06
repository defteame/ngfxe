// SPDX-License-Identifier: MPL-2.0

//! The snapshot plans (`ngfxe_parity::ab::plans::table`), run natively: a restored machine is the machine that was
//! saved. For each of three builds and each plan, run A goes the whole way, taking a snapshot at each point
//! (`--snapshot-at`). A new process restores each snapshot and runs to the next point, matching run A over the stretch:
//! the whole machine state at the next point, the stdout lines (for the last stretch the whole end-of-run report, but
//! for the process's own files), every screenshot and the WAV samples. Run A carries a rewind ring the restored runs
//! lack, so taking a capture must change nothing.
//!
//! The plans: `life` (boot, a DMA transfer to the panel, a call, power off and on), `erase` (points inside NOR
//! erases), `scenario` (a scripted user carried in the snapshot). In the rewind cases, `rewind` and `rewind-scenario`,
//! the ring's capture, restored in a new process, reaches the same failure at the same step and machine, also with a
//! probe armed (run `B2`).
//!
//! Each run is `ngfxe run` in a new process (`cli_runs`) on a die from the in-process factory's cache; a build without
//! one is skipped loudly. `NGFXE_SNAPSHOT_PLANS=1` runs the trials (the long tier sets it); unset, they are ignored.

#![allow(clippy::print_stdout)]

use ngfxe_tests::cli_runs;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use cli_runs::ngfxe;
use ngfxe_parity::ab::plans::table::{self as plans, Capture, Mark, PLANS, Plan, REWIND, RewindCase, RewindRun};
use ngfxe_testkit::corpus::Root;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{self, Failed, Trial};
use regex::Regex;

/// The long tier's switch.
const SWITCH: &str = "NGFXE_SNAPSHOT_PLANS";

/// The checker's patterns.
struct Rules {
    mark: Regex,
    unfinished: Regex,
    restored: Regex,
    rewound: Regex,
    own: Regex,
}

impl Rules {
    fn new() -> Rules {
        Rules {
            mark: Regex::new(r"^snapshot  step (\d+) -> (.+?) \(([\w-]+)\)  audio-samples (\d+)").unwrap(),
            unfinished: Regex::new(
                r"(?m)^SCN result FAIL step=\d+ checkpoints=\d+  the run ended at .* before the script did$",
            )
            .unwrap(),
            restored: Regex::new(r"^restored  ").unwrap(),
            rewound: Regex::new(
                r"^rewind    (.+) at step (\d+): the ring's oldest capture, step (\d+) \((\d+) steps before\), -> (.+)$",
            )
            .unwrap(),
            own: Regex::new(r"^(snapshot  |restored  |audio-out |trace     \d+ record|rewind    |          replay it: )")
                .unwrap(),
        }
    }
}

/// A plan's verdict: its notes, and its failures.
#[derive(Default)]
struct Res {
    notes: Vec<String>,
    fails: Vec<String>,
}

impl Res {
    fn fail(&mut self, m: String) {
        self.fails.push(m);
    }
}

fn run(args: &[String], log: &Path) -> Result<(i32, String), Failed> {
    let r = ngfxe(args, None).map_err(Failed::from)?;
    let _ = std::fs::write(log, format!("{}\n--- stderr ---\n{}", r.out, r.err));
    Ok((r.code, r.out))
}

/// The machine's lines: the process's own file lines dropped, the run directory written `<run>`.
fn norm(rules: &Rules, lines: &[&str], run_dir: &Path) -> Vec<String> {
    let d = run_dir.display().to_string();
    let d2 = d.replace('\\', "/");
    lines
        .iter()
        .filter(|l| !rules.own.is_match(l))
        .map(|l| l.replace(&d, "<run>").replace(&d2, "<run>"))
        .collect()
}

/// A WAV file's PCM bytes: its `data` chunk, as far as the file goes. Not `ngfxe_host::wav::read`, which refuses a
/// chunk that runs past the end (the writer counts a failed write's samples): a run whose sound came out short is still
/// compared stretch by stretch.
fn wav_frames(p: &Path) -> Result<Vec<u8>, String> {
    let b = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
    if b.len() < 12 || &b[..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return Err(format!("{}: not a WAV", p.display()));
    }
    let mut at = 12;
    while at + 8 <= b.len() {
        let id = &b[at..at + 4];
        let n = u32::from_le_bytes([b[at + 4], b[at + 5], b[at + 6], b[at + 7]]) as usize;
        let body = at + 8;
        if id == b"data" {
            return Ok(b[body..(body + n).min(b.len())].to_vec());
        }
        at = body + n + (n & 1);
    }
    Err(format!("{}: no data chunk", p.display()))
}

/// The periodic screenshots `s-<step>.png` of a run's directory, by step.
fn shots(d: &Path) -> BTreeMap<u64, Vec<u8>> {
    let mut out = BTreeMap::new();
    let Ok(rd) = std::fs::read_dir(d) else { return out };
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if let Some(step) = n.strip_prefix("s-").and_then(|x| x.strip_suffix(".png"))
            && let Ok(step) = step.parse::<u64>()
            && let Ok(b) = std::fs::read(e.path())
        {
            out.insert(step, b);
        }
    }
    out
}

/// A step count as `ngfxe run` reads one (`100K`, `20M`, `1G`).
fn count(s: &str) -> u64 {
    ngfxe_emu_spec::count::parse_count_all(s).expect("a step count")
}

/// Where run A printed a snapshot point: its line, and the audio samples written by then.
struct Printed {
    line: usize,
    samples: usize,
}

/// What every run of a plan or a rewind case starts with (`plans::base_args`), its files written into `work`, with the
/// DSP the build's goldens were recorded on.
fn base(build: &str, die: &Path, args: &[&str], scenario: &str, work: &Path) -> Result<Vec<String>, Failed> {
    std::fs::create_dir_all(work).map_err(|e| Failed::from(e.to_string()))?;
    plans::base_args(die, args, scenario, &ngfxe_tests::recorded_dsp(build), work)
        .map_err(|e| Failed::from(e.to_string()))
}

/// One plan on one build.
fn check_plan(rules: &Rules, build: &str, die: &Path, plan: &Plan, work: &Path) -> Result<Res, Failed> {
    let mut res = Res::default();
    let base = base(build, die, plan.args, plan.scenario, work)?;

    // --- A: the whole way, with a rewind ring the restored runs lack
    let da = work.join("A");
    let _ = std::fs::create_dir_all(&da);
    let (rc, out_a) = run(&plans::run_a_args(plan, &base, &da), &work.join("A.log"))?;
    if rc != 0 {
        res.fail(format!("run A exited {rc} (see {})", work.join("A.log").display()));
        return Ok(res);
    }
    let lines_a: Vec<&str> = out_a.lines().collect();
    if !plan.ring.is_empty() && lines_a.iter().any(|l| rules.rewound.is_match(l)) {
        res.fail(String::from(
            "run A reported a failure to rewind from -- the plan, not the snapshot, needs looking at",
        ));
    }
    let (mut marks, mut printed) = (Vec::new(), Vec::new());
    for (i, l) in lines_a.iter().enumerate() {
        if let Some(m) = rules.mark.captures(l)
            && &m[3] != "end"
        {
            marks.push(Mark {
                step: m[1].parse().unwrap_or(0),
                path: PathBuf::from(&m[2]),
                why: m[3].to_owned(),
            });
            printed.push(Printed {
                line: i,
                samples: m[4].parse().unwrap_or(0),
            });
        }
    }
    for ev in plan.need {
        if !marks.iter().any(|m| m.why == *ev) {
            res.fail(format!(
                "the plan's '{ev}' never happened in run A -- the plan, not the snapshot, needs looking at"
            ));
        }
    }
    if marks.is_empty() {
        res.fail(String::from("run A took no snapshot"));
        return Ok(res);
    }
    res.notes.push(format!(
        "points: {}",
        marks
            .iter()
            .map(|m| format!("{} ({})", m.step, m.why))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    let frames_a = wav_frames(&da.join("A.wav")).map_err(Failed::from)?;
    let shots_a = shots(&da);
    let a_end = da.join("A.snap");

    // --- B_k: each snapshot, restored in a new process, to the next point
    for k in 0..marks.len() {
        let (n0, why, k0) = (marks[k].step, &marks[k].why, printed[k].samples);
        let last = k + 1 == marks.len();
        // the next point (a stretch that ends with the phone switching off runs on past it: `plans::run_b_args`)
        let n1 = if last { plan.steps } else { marks[k + 1].step };
        let db = work.join(format!("B{k}"));
        let _ = std::fs::create_dir_all(&db);
        let log = work.join(format!("B{k}.log"));
        let (rc, out_b) = run(&plans::run_b_args(plan, &base, &marks, k, &db), &log)?;
        let tag = format!(
            "from {n0} ({why}) to {}",
            if last { String::from("the end") } else { n1.to_string() }
        );
        // a stretch that stops before the scenario's end fails it: the budget, not the machine
        if rc != 0 && !(rc == 1 && !last && !plan.scenario.is_empty() && rules.unfinished.is_match(&out_b)) {
            res.fail(format!("{tag}: the restored run exited {rc} (see {})", log.display()));
            continue;
        }
        let lb: Vec<&str> = out_b.lines().collect();
        let Some(r0) = lb.iter().position(|l| rules.restored.is_match(l)) else {
            res.fail(format!("{tag}: the restored run printed no 'restored' line"));
            continue;
        };
        let (seg_a, seg_b): (&[&str], &[&str]) = if last {
            (&lines_a[printed[k].line + 1..], &lb[r0 + 1..])
        } else {
            let Some(j1) = (r0 + 1..lb.len()).find(|&j| rules.mark.is_match(lb[j])) else {
                res.fail(format!("{tag}: the restored run took no snapshot at {n1}"));
                continue;
            };
            (&lines_a[printed[k].line + 1..printed[k + 1].line], &lb[r0 + 1..j1])
        };
        let mut errs = Vec::new();
        let (na, nb) = (norm(rules, seg_a, &da), norm(rules, seg_b, &db));
        if na != nb {
            let n = na.len().max(nb.len());
            if let Some(j) = (0..n).find(|&j| na.get(j) != nb.get(j)) {
                let x = na.get(j).map_or("<end>", String::as_str);
                let y = nb.get(j).map_or("<end>", String::as_str);
                errs.push(format!(
                    "{tag}: stdout differs at line {} of the stretch:\n        saved run    {}\n        restored run {}",
                    j + 1,
                    x.chars().take(160).collect::<String>(),
                    y.chars().take(160).collect::<String>()
                ));
            }
        }
        // the machine's whole state at the next point
        let (sa, sb) = if last {
            (a_end.clone(), db.join("B.snap"))
        } else {
            (marks[k + 1].path.clone(), db.join(format!("B-{n1}.snap")))
        };
        if !sb.is_file() {
            errs.push(format!(
                "{tag}: no snapshot {}",
                sb.file_name().unwrap_or_default().to_string_lossy()
            ));
        } else if std::fs::read(&sa).ok() != std::fs::read(&sb).ok() {
            errs.push(format!(
                "{tag}: the machine differs at {n1} ({} != {})",
                sa.file_name().unwrap_or_default().to_string_lossy(),
                sb.file_name().unwrap_or_default().to_string_lossy()
            ));
        }
        // the sound of the stretch
        let fb = wav_frames(&db.join("B.wav")).unwrap_or_default();
        let k1 = if last {
            frames_a.len() / 2
        } else {
            printed[k + 1].samples
        };
        let want = frames_a.get(2 * k0..2 * k1).unwrap_or(&[]);
        if fb.get(..want.len()) != Some(want) || (last && fb != want) {
            errs.push(format!("{tag}: the sound differs (samples {k0}..{k1})"));
        }
        // the screen of the stretch
        let sb_ = shots(&db);
        if let Some(st) = shots_a
            .iter()
            .find(|(st, png)| n0 < **st && **st <= n1 && sb_.get(*st) != Some(*png))
            .map(|(st, _)| *st)
        {
            errs.push(format!("{tag}: the screenshot at step {st} differs"));
        }
        if last && std::fs::read(da.join("s")).ok() != std::fs::read(db.join("s")).ok() {
            errs.push(format!("{tag}: the last screenshot differs"));
        }
        if errs.is_empty() {
            res.notes.push(format!(
                "ok  {n0} -> {}: state, stdout, sound, screen",
                if last { String::from("end") } else { n1.to_string() }
            ));
        }
        for e in errs {
            res.fail(e);
        }
    }
    Ok(res)
}

/// One rewind case on one build: a failure writes a capture that replays it, with and without a probe, and run C,
/// without the ring, ends in run A's machine.
fn check_rewind(rules: &Rules, build: &str, die: &Path, case: &RewindCase, work: &Path) -> Result<Res, Failed> {
    let mut res = Res::default();
    let base = base(build, die, case.args, case.scenario, work)?;
    let dir = |r: RewindRun<'_>| {
        let d = work.join(r.name());
        let _ = std::fs::create_dir_all(&d);
        d
    };
    let (da, dc) = (dir(RewindRun::A), dir(RewindRun::C));
    let (every, slots) = {
        let (e, s) = case.ring.split_once(':').unwrap();
        (count(e), count(s))
    };

    // --- A: with the ring, to the failure
    let (rc, out_a) = run(&plans::rewind_args(case, &base, RewindRun::A, &da), &work.join("A.log"))?;
    if rc != case.rc {
        res.fail(format!(
            "run A exited {rc}, not {} (see {})",
            case.rc,
            work.join("A.log").display()
        ));
        return Ok(res);
    }
    let lines_a: Vec<&str> = out_a.lines().collect();
    let Some(m) = lines_a.iter().find_map(|l| rules.rewound.captures(l)) else {
        res.fail(String::from(
            "run A wrote no capture: the run did not fail, or the ring said nothing",
        ));
        return Ok(res);
    };
    let what = m[1].to_owned();
    let capture = Capture {
        at: m[2].parse::<u64>().unwrap_or(0),
        cap: m[3].parse::<u64>().unwrap_or(0),
        path: PathBuf::from(&m[5]),
    };
    let (at, cap) = (capture.at, capture.cap);
    res.notes
        .push(format!("{what} at step {at}; the ring's oldest capture: step {cap}"));
    if !case.what.is_empty() && what != case.what {
        res.fail(format!("the ring named '{what}', not '{}'", case.what));
    }
    if cap == 0 || at - cap > slots * every {
        res.fail(format!(
            "the capture at {cap} is not the oldest of a {slots}-slot ring every {every} steps before step {at}"
        ));
    }
    let end_a = std::fs::read(da.join("end.snap")).unwrap_or_default();

    // --- C: without the ring -- the same run, to the same machine
    let (rc, out_c) = run(&plans::rewind_args(case, &base, RewindRun::C, &dc), &work.join("C.log"))?;
    if rc == case.rc {
        if std::fs::read(dc.join("end.snap")).unwrap_or_default() != end_a {
            res.fail(String::from(
                "the ring changed the machine: runs with and without it end apart",
            ));
        }
        let lc: Vec<&str> = out_c.lines().collect();
        if norm(rules, &lines_a, &da) != norm(rules, &lc, &dc) {
            res.fail(String::from("the ring changed what the run printed"));
        }
    } else {
        res.fail(format!(
            "run C exited {rc}, not {} (see {})",
            case.rc,
            work.join("C.log").display()
        ));
    }

    // --- B: the capture, restored in a new process, to the failure; B2: the same with a probe armed
    for r in [RewindRun::B(&capture), RewindRun::B2(&capture)] {
        let (k, d) = (r.name(), dir(r));
        let log = work.join(format!("{k}.log"));
        let (rc, out_b) = run(&plans::rewind_args(case, &base, r, &d), &log)?;
        if rc != case.rc {
            res.fail(format!(
                "replay {k} exited {rc}, not {} (see {})",
                case.rc,
                log.display()
            ));
            continue;
        }
        if std::fs::read(d.join("end.snap")).unwrap_or_default() != end_a {
            res.fail(format!("replay {k} did not end in run A's machine at step {at}"));
        }
        if k == "B" {
            let lb: Vec<&str> = out_b.lines().collect();
            let Some(r0) = lb.iter().position(|l| rules.restored.is_match(l)) else {
                res.fail(String::from("replay B printed no 'restored' line"));
                continue;
            };
            let nb = norm(rules, &lb[r0 + 1..], &d);
            let na = norm(rules, &lines_a, &da);
            if nb.is_empty() || na.len() < nb.len() || na[na.len() - nb.len()..] != nb[..] {
                res.fail(String::from(
                    "replay B did not print what run A printed from the capture on",
                ));
            }
        }
    }
    if res.fails.is_empty() {
        res.notes.push(format!(
            "ok  replayed {} steps to the failure, with and without a probe; the ring changes nothing",
            at - cap
        ));
    }
    Ok(res)
}

fn main() {
    cli_runs::serve();
    let on = trial::archive_tier(SWITCH);
    let label = |b: &str, plan: &str| {
        let n = format!("snapshot plan {b} {plan}");
        if on {
            n
        } else {
            format!("{n} [long tier: {SWITCH}=1 or --include-ignored]")
        }
    };
    let mut trials = Vec::new();
    let names: Vec<&str> = PLANS
        .iter()
        .map(|p| p.name)
        .chain(REWIND.iter().map(|r| r.name))
        .collect();
    for b in plans::builds() {
        let die = ngfxe_testkit::corpus::die_or_why(b);
        for plan in names.clone() {
            let name = label(b, plan);
            let t = match &die {
                Err(e) => trial::no_die(&name, e),
                Ok(die) => {
                    let (die, n) = (die.clone(), name.clone());
                    Trial::test(name, move || {
                        let rules = Rules::new();
                        let work = TempDir::new(&format!("trial-snap-{b}-{plan}")).map_err(Failed::from)?;
                        let res = match PLANS.iter().find(|p| p.name == plan) {
                            Some(p) => check_plan(&rules, b, &die, p, work.path()),
                            None => {
                                let case = REWIND.iter().find(|r| r.name == plan).unwrap();
                                check_rewind(&rules, b, &die, case, work.path())
                            }
                        };
                        let res = match res {
                            Ok(res) => res,
                            Err(e) => return work.finish(Err(e)),
                        };
                        // one report per plan, whole (the plans run side by side)
                        let mut report = vec![format!(
                            "{} {b} {plan}",
                            if res.fails.is_empty() { "PASS" } else { "FAIL" }
                        )];
                        report.extend(res.notes.iter().map(|n| format!("    {n}")));
                        report.extend(res.fails.iter().map(|f| format!("    FAIL {f}")));
                        println!("{}", report.join("\n"));
                        let r = if res.fails.is_empty() {
                            Ok(())
                        } else {
                            Err(Failed::from(format!(
                                "{n}: {} (work kept in {})",
                                res.fails.join(" | "),
                                work.path().display()
                            )))
                        };
                        work.finish(r)
                    })
                    .with_ignored_flag(!on)
                }
            };
            trials.push(t.with_kind(Root::Cache.canonical()));
        }
    }
    trial::run_within_jobs(trials);
}
