// SPDX-License-Identifier: MPL-2.0

//! The default scenario tier as the A/B runs it (the stdout and stderr of every default-tier run compared):
//! every (scenario, build) the tier runs, phase by phase, planned and judged by the tier's own runner
//! (`ngfxe_scenarios`: its definitions, golden, selection, snapshot starts, each phase's script, files and command
//! line with every placeholder filled, `job::plan_phase`, and its judge of a phase, `job::judge_phase`) — so the runs
//! are the tier's command lines exactly. What differs from the tier's runner (`ngfxe scenario run`,
//! `ngfxe_scenarios::job::run_job`) is only what the A/B needs:
//!
//! - **both sides are planned once, by this (the candidate's) code**, and run the same command lines, byte for byte,
//!   in the same paths (the run root and the binary's path are the same for both passes, [`crate::ab`]): a change of
//!   the runner is not a difference of the machine;
//! - each phase's stdout, stderr and exit are kept apart (`run.out`, `run.err`, `run.exit`; the tier's `run.txt`
//!   concatenates them), and every file the phase writes stays for the comparison;
//! - the starts are made per pass inside the run root (`scenarios/starts/<build>/`, keyed without the binary's hash,
//!   which the two passes do not share), so each side's runs start from its own boot's snapshot and those snapshots
//!   are compared too;
//! - a job's judge only decides where it stops, as the tier's does; its verdict is written (`phase<n>/verdict.txt`)
//!   and compared like any other output, never gated here. A job that names a file of the device content that is not
//!   here is skipped, as the tier skips it, and its verdict says why.
//!
//! **The host's clock is an input** of one kind of phase: `rtc-offset` moves the `--rtc` file's `saved_unix` to "now
//! minus the offset", and the run advances the RTC by the host time since — the same on both sides only when both open
//! within the same second of their file's write ([`ScnJob::host_clock`]; the A/B retries such a job).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ngfxe_scenarios::defs::{self, Defs};
use ngfxe_scenarios::golden::Golden;
use ngfxe_scenarios::job::{self, Context, Job, Unplanned};
use ngfxe_scenarios::report::Rules;
use ngfxe_scenarios::shards;
use ngfxe_scenarios::start::{self, Ident, Start};

use crate::Error;
use crate::ab::{Prog, run_logged};

/// The definitions and the golden of a checkout (`tests/scenarios/`; the golden's shards, `tests/golden/scenarios/`:
/// `ngfxe_scenarios::shards`).
///
/// # Errors
///
/// A file that does not read or parse.
pub fn load(repo: &Path) -> Result<(Defs, Golden), Error> {
    let d = defs::load_dir(&repo.join("tests").join("scenarios")).map_err(Error::Format)?;
    let g = shards::Place::repo(repo).load().map_err(Error::Format)?;
    Ok((d, g))
}

/// One (scenario, build) run of the tier.
#[derive(Clone, Debug)]
pub struct ScnJob {
    /// The tier's job (its `work` is the unit's directory under the run root).
    pub job: Job,
    /// The scenario's name.
    pub name: String,
    /// The die.
    pub die: PathBuf,
    /// A phase takes the host's clock (`rtc-offset`) — module docs.
    pub host_clock: bool,
    /// The device content its phases' `{device-content}` names, where it is here.
    pub device_content: Option<PathBuf>,
    /// Why it does not run: an option of its names a file of the device content that is not here (the tier skips it
    /// too, `job::device_content_absent`).
    pub skip: Option<String>,
}

/// The tier's jobs on `builds` (name, die), in the definitions' order (`ngfxe scenario run`'s selection, its default:
/// `ngfxe_scenarios::select`): every scenario of the default tier (and the long tier's with `long`) on every build it
/// names that is among `builds`, unless pending there. Each job's work is `root/<scenario>/<build>`. `record`: the jobs
/// run without the golden's expectations, as `ngfxe scenario record` runs them (a golden move's A/B).
/// `device_content`: the device content, where it is here (`job::device_content`).
#[must_use]
pub fn select(
    d: &Defs,
    g: &Golden,
    builds: &[(String, PathBuf)],
    root: &Path,
    (long, record): (bool, bool),
    device_content: Option<&Path>,
) -> Vec<ScnJob> {
    if builds.is_empty() {
        return Vec::new();
    }
    let sel = ngfxe_scenarios::Select::tier(builds.iter().map(|(b, _)| b.clone()).collect(), long);
    ngfxe_scenarios::select(d, g, &sel, root, record)
        .into_iter()
        .filter_map(|job| {
            let (_, die) = builds.iter().find(|(n, _)| *n == job.build)?;
            let s = &d.scenarios[job.scenario];
            Some(ScnJob {
                name: s.name.clone(),
                die: die.clone(),
                host_clock: s.phases.iter().any(|p| p.rtc_offset.is_some()),
                device_content: device_content.map(Path::to_path_buf),
                skip: job::device_content_absent(d, &job, device_content).map(|a| {
                    format!(
                        "skipped: `{a}` is not here (the device content: --device-content, NGFXE_DEVICE_CONTENT, or \
                         ngfxe-assets' device-content/)"
                    )
                }),
                job,
            })
        })
        .collect()
}

/// The starts the jobs can share (`ngfxe scenario run`'s `starts_for`): each job's start key, and the starts by key
/// (not yet made) that serve at least [`start::START_MIN_RUNS`] runs. `starts_root(build)` is where a build's starts
/// are made; `die_sha` the SHA-256 of each build's die. The binary's hash is left out of the key.
#[must_use]
pub fn starts(
    d: &Defs,
    jobs: &[ScnJob],
    starts_root: impl Fn(&str) -> PathBuf,
    die_sha: &BTreeMap<String, String>,
) -> (Vec<Option<String>>, BTreeMap<String, Start>) {
    let mut all: BTreeMap<String, Start> = BTreeMap::new();
    let mut keys = Vec::with_capacity(jobs.len());
    for j in jobs {
        let ident = Ident {
            ngfxe: String::from("ab"),
            die: die_sha.get(&j.job.build).cloned().unwrap_or_default(),
        };
        let key = start::start_of(d, &j.job, &starts_root(&j.job.build), &ident).map(|st| {
            let e = all.entry(st.key.clone()).or_insert(st);
            e.runs += 1;
            e.key.clone()
        });
        keys.push(key);
    }
    all.retain(|_, st| st.runs >= start::START_MIN_RUNS);
    let keys = keys.into_iter().map(|k| k.filter(|k| all.contains_key(k))).collect();
    (keys, all)
}

/// Writes a phase's verdict (`verdict.txt`): `PASS`, or `STOP` and why the tier's job stops there.
fn verdict(pw: &Path, why: &[String]) -> Result<(), Error> {
    let p = pw.join("verdict.txt");
    let text = if why.is_empty() {
        String::from("PASS\n")
    } else {
        format!("STOP\n{}\n", why.join("\n"))
    };
    std::fs::write(&p, text).map_err(|e| Error::io("write", &p, &e))
}

/// One job, phase by phase (`ngfxe_scenarios::job::run_job` with its streams kept apart, module docs), with `exe`;
/// `start`: the job's start, made. Each phase is planned and judged by the tier's runner (`job::plan_phase`,
/// `job::judge_phase`). Stops where the tier's job stops; a job the tier skips writes its first phase's verdict only.
///
/// # Errors
///
/// A phase that cannot be started, a file that cannot be written.
pub fn run(exe: Prog<'_>, d: &Defs, rules: &Rules, sj: &ScnJob, start: Option<&Start>) -> Result<(), Error> {
    let job = &sj.job;
    let _ = std::fs::remove_dir_all(&job.work);
    std::fs::create_dir_all(&job.work).map_err(|e| Error::io("make", &job.work, &e))?;
    let cx = Context {
        defs: d,
        rules,
        exe: exe.exe,
        device_content: sj.device_content.as_deref(),
        // the scenarios that need one are a family's own, in no A/B run
        midlets: None,
    };
    for i in 0..d.scenarios[job.scenario].phases.len() {
        let n = i + 1;
        let pw = job::phase_dir(job, i);
        std::fs::create_dir_all(&pw).map_err(|e| Error::io("make", &pw, &e))?;
        if let Some(why) = &sj.skip {
            return verdict(&pw, std::slice::from_ref(why));
        }
        let plan = job::plan_phase(&cx, job, &sj.die, i, start);
        let cmd = match plan.cmd {
            Ok(cmd) => cmd,
            Err(e @ Unplanned::NoGolden(_)) => return verdict(&pw, &[e.to_string()]),
            Err(Unplanned::Refused(e)) => return verdict(&pw, &[format!("phase {n}: {e}")]),
            Err(Unplanned::Unwritten(e)) => return Err(Error::Run(e)),
        };
        let ran = run_logged(exe, &cmd, &pw, "run")?;
        // the tier's judge of the phase: where the job stops (`ngfxe_scenarios::job::run_job`)
        let ran = job::Ran {
            code: ran.code,
            out: job::decode(&ran.out),
            err: job::decode(&ran.err),
        };
        let (_, why) = job::judge_phase(&cx, job, i, plan.start, &ran);
        verdict(&pw, &why)?;
        if !why.is_empty() {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILDS: &str = "[b1]\ntitle = \"one\"\nmenus = \"u\"\n\n[b2]\ntitle = \"two\"\nmenus = \"u\"\n";

    const SCENARIOS: &str = r#"
[regions]
softkeys = "0,112,128,16"

[scenario.first]
title = "the idle"
script = """
screen idle region={softkeys} settle=100M timeout=1500M
end
"""

[scenario.later]
title = "not on b2"
builds = ["b1"]
pending = { b1 = "not yet" }
script = """
screen idle region={softkeys} settle=100M timeout=1500M
end
"""

[scenario.clock]
title = "the host's clock"
builds = ["b2"]

[[scenario.clock.phase]]
args = ["--rtc", "{work}/rtc.txt"]
script = """
screen idle region={softkeys} settle=100M timeout=1500M
end
"""

[[scenario.clock.phase]]
args = ["--rtc", "{work}/rtc.txt"]
rtc-offset = 61
script = """
screen idle region={softkeys} settle=100M timeout=1500M
end
"""

[scenario.soak]
title = "long"
long = true
script = """
screen idle region={softkeys} settle=100M timeout=1500M
end
"""
"#;

    fn defs() -> Defs {
        let b = defs::load_builds(BUILDS).unwrap();
        defs::load_scenarios(SCENARIOS, b).unwrap()
    }

    #[test]
    fn the_selection_is_the_tiers() {
        let d = defs();
        let g = Golden::default();
        let builds = vec![
            (String::from("b1"), PathBuf::from("die1")),
            (String::from("b2"), PathBuf::from("die2")),
        ];
        let root = Path::new("R");
        let v = select(&d, &g, &builds, root, (false, false), None);
        let names: Vec<(String, String, bool)> = v
            .iter()
            .map(|j| (j.name.clone(), j.job.build.clone(), j.host_clock))
            .collect();
        assert_eq!(
            names,
            [
                (String::from("first"), String::from("b1"), false),
                (String::from("first"), String::from("b2"), false),
                (String::from("clock"), String::from("b2"), true),
            ],
            "pending and long left out, the builds each names, the host's clock flagged"
        );
        assert_eq!(v[1].job.work, root.join("first").join("b2"));
        assert_eq!(v[1].die, PathBuf::from("die2"));
        assert_eq!(
            select(&d, &g, &builds, root, (true, false), None).len(),
            5,
            "--long adds the long tier"
        );
        let only = vec![(String::from("b1"), PathBuf::from("die1"))];
        assert_eq!(
            select(&d, &g, &only, root, (false, false), None).len(),
            1,
            "the builds asked for only"
        );
        assert!(
            select(&d, &g, &builds, root, (false, true), None)
                .iter()
                .all(|j| j.job.record),
            "record mode: no expectations"
        );
    }

    const CONTENT: &str = r#"
[regions]
softkeys = "0,112,128,16"

[scenario.offered]
title = "an application offered over the air"
builds = ["b1"]
args = ["--internet-from", "{defs}/internet", "--ota-offer", "{device-content}/apps/x.jad"]
script = """
screen idle region={softkeys} settle=100M timeout=1500M
end
"""
"#;

    /// A job naming a file of the device content that is not here is skipped, as the tier skips it, and its first
    /// phase's verdict says so; with the file there it runs with the device content its placeholder names.
    #[test]
    fn a_job_without_its_device_content_is_skipped_as_the_tier_skips_it() {
        let dir = std::env::temp_dir().join(format!("ngfxe-parity-content-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let content = dir.join("content");
        std::fs::create_dir_all(content.join("apps")).unwrap();
        let d = defs::load_scenarios(CONTENT, defs::load_builds(BUILDS).unwrap()).unwrap();
        let g = Golden::default();
        let builds = vec![(String::from("b1"), PathBuf::from("die1"))];
        let root = dir.join("run");
        let skipped = select(&d, &g, &builds, &root, (false, true), None);
        assert_eq!(skipped.len(), 1);
        let why = skipped[0].skip.clone().unwrap_or_default();
        assert!(
            why.starts_with("skipped: `{device-content}/apps/x.jad` is not here"),
            "{why}"
        );
        let absent = select(&d, &g, &builds, &root, (false, true), Some(&content));
        assert!(absent[0].skip.is_some(), "the file it names is not there");
        std::fs::write(content.join("apps").join("x.jad"), b"a descriptor").unwrap();
        let here = select(&d, &g, &builds, &root, (false, true), Some(&content));
        assert_eq!(here[0].skip, None);
        assert_eq!(here[0].device_content.as_deref(), Some(content.as_path()));
        // the skipped job runs nothing: its verdict alone
        let exe = Prog {
            exe: &dir.join("no-such-ngfxe"),
            env: &[],
            args: &[],
        };
        run(exe, &d, &Rules::new(), &skipped[0], None).unwrap();
        let phase = skipped[0].job.work.join("phase1");
        assert_eq!(
            std::fs::read_to_string(phase.join("verdict.txt")).unwrap(),
            format!("STOP\n{why}\n")
        );
        assert!(!phase.join("run.cmd").exists(), "nothing ran");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
