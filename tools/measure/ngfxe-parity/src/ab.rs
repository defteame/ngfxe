// SPDX-License-Identifier: MPL-2.0

//! Rust against Rust: two `ngfxe` binaries, A built from a base commit and B from its candidate, run the same command
//! lines on the same dies, and **everything they write is compared, byte for byte**. It proves that a change meant to
//! move nothing moved nothing, and that a golden move moved exactly what it names ([`Move`]) and nothing else.
//!
//! # What runs (the legs)
//!
//! | Leg | Per build | Compared |
//! |---|---|---|
//! | `boot` | a 400 M-step boot with `--snapshot-at` its 16 points (25 M, 50 M, … 400 M) | the 16 D4SN files and the end one, whole (header included); stdout, stderr, exit |
//! | `dr4t` | the first 6 M steps with `--trace` | the DR4T trace, record for record; stdout, stderr, exit |
//! | `dsp` | the 400 M-step boot with `--dsp-log --swi-log` | stdout, stderr, exit |
//! | `scenarios` | every default-tier scenario run ([`scenarios`]) | each phase's stdout, stderr, exit and every file it writes (checkpoint frames, `--nor-out`, `--rtc`); the snapshot starts |
//! | `plans` (`--long`) | the snapshot plans' runs ([`plans`]: five plans on eleven builds, the fifty-five) | every run's stdout, stderr, exit, snapshots, screenshots, WAV |
//!
//! # How (one layout, two passes)
//!
//! A pass is one binary running every unit of every leg. **Both passes run in the same paths**: the binary is copied to
//! one place (`<scratch>/bin/ngfxe[.exe]`) and every unit writes under one run root (`<scratch>/run/…`); after pass A
//! the run root is moved aside (`<scratch>/A`), pass B runs in the same paths again, then moves to `<scratch>/B`. So
//! the two sides' command lines are the same bytes, every path a run prints or hashes (the options identity hashes
//! `--camera`'s path) is the same text, and **nothing is normalised**: two trees are compared file for file (`tree`),
//! with only the host-written fields masked (a `--rtc` file's `saved_unix`, a start's timing, the start maker's scratch
//! names). A unit is the work that writes one directory: a leg on a build, a scenario on a build, a plan on a build.
//! Units run [`Opts::jobs`] at a time within a pass, the longest first.
//!
//! # The verdict
//!
//! Every differing file is listed with its first difference, in its own terms; a unit's first differing snapshot also
//! with its first differing field, by the schema the side's own binary writes for it ([`fields`]). A difference a named
//! move covers ([`Opts::moves`]: `--expect`, `--allow`, `--moves FILE`) is a **move**; any other is a failure; an
//! `expect` that nothing matched is a failure too. A unit is SAME, MOVED (it differs only where the moves say) or
//! DIFFERENT; the
//! A/B passes when no unit is DIFFERENT or in error and every `expect` moved. `--bisect` takes a boot that differs to
//! its first differing step (`bisect`). For a golden move whose checkpoints the head re-pinned, `--scenario-mode
//! record` runs the scenarios without the golden's expectations, so the base runs on past a moved screen instead of
//! failing at it, and a checkpoint move names just that screen.
//!
//! A unit whose runs take the host's clock ([`scenarios::ScnJob::host_clock`]) and differ is run again on both sides,
//! up to [`Opts::retries`] times; equal on any attempt is equal (the machines agreed on one input), and the report
//! says it took a retry.
//!
//! # The negative controls
//!
//! [`Plant`]s put a difference into B's files after its pass — a byte of a snapshot section, two lines of a text
//! swapped — and the comparison must name it: `--plant snap:REL:FILE:SECTION:OFFSET`, `--plant swap:REL:FILE:LINE`.
//! [`Opts::b_args`] make the machines themselves part (`--b-arg --keys --b-arg 5M:5`: B presses a key A does not), and
//! the bisection must find the step. The same binary on both sides must compare equal.
//!
//! # The base's pass, made before
//!
//! Pass A is a function of its inputs: A's binary, the run root and the binary's place, the legs and their lengths,
//! the builds and their dies, the scenario files the units are planned from, the variables its runs inherit — and the
//! code of this tool, which its caller keys by the tool's own digest. [`pass_a_inputs`] writes them out as text, each
//! file by its SHA-256; equal inputs make an equal tree. So `cargo xtask parity ab` keeps a base's tree in its cache,
//! keyed by that text, and hands it back for the next A/B on the same base ([`PassA::Made`]): only B runs, in the same
//! paths, and the comparison is the one above. A pass is kept only when every unit of it ran ([`PassA::RunAndSave`]).
//!
//! This module holds the options, plants, units, report, the boot points, pass A's inputs as text and the entry points
//! ([`ab`], [`ab_with`]); each submodule's head says what it does.

mod bisect;
mod compare;
pub mod fields;
mod inputs;
mod moves;
mod passes;
mod planning;
pub mod plans;
mod plant;
pub mod scenarios;
pub mod table;
mod tree;

use compare::{compare_unit, explain};
use inputs::{decides_a_run, device_content_files, file_sha256, save_a, scenario_files};
use passes::{move_dir, pass};
use planning::{plan, starts_rel};

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use ngfxe_scenarios::report::Rules;
use ngfxe_scenarios::start::{self, Start};

use crate::Error;
use crate::scratch::Scratch;

pub use moves::Move;

/// A leg of the A/B.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Leg {
    /// 16 points of a 400 M-step boot.
    Boot,
    /// The DR4T trace of the first 6 M steps.
    Dr4t,
    /// `--dsp-log --swi-log` over the boot.
    Dsp,
    /// Every default-tier scenario run.
    Scenarios,
    /// The snapshot plans (`--long`).
    Plans,
}

impl Leg {
    /// Every leg, in the report's order.
    pub const ALL: [Leg; 5] = [Leg::Boot, Leg::Dr4t, Leg::Dsp, Leg::Scenarios, Leg::Plans];

    /// Its name on the command line and in the report.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Leg::Boot => "boot",
            Leg::Dr4t => "dr4t",
            Leg::Dsp => "dsp",
            Leg::Scenarios => "scenarios",
            Leg::Plans => "plans",
        }
    }

    /// What it compares, for the report.
    #[must_use]
    pub const fn what(self) -> &'static str {
        match self {
            Leg::Boot => "16 points of a 400 M-step boot: whole D4SN files, stdout, stderr",
            Leg::Dr4t => "the DR4T trace of the first 6 M steps, stdout, stderr",
            Leg::Dsp => "--dsp-log --swi-log over the 400 M-step boot: stdout, stderr",
            Leg::Scenarios => "every default-tier scenario run: stdout, stderr, the files it writes, the starts",
            Leg::Plans => "the snapshot plans' runs: stdout, stderr, snapshots, screenshots, sound",
        }
    }

    /// The leg a name spells.
    #[must_use]
    pub fn parse(s: &str) -> Option<Leg> {
        Leg::ALL.into_iter().find(|l| l.name() == s)
    }
}

/// The boot leg's points over a boot of `steps`: sixteen, evenly spaced — 25 M, 50 M, … 400 M for [`BOOT_STEPS`].
#[must_use]
pub fn boot_points(steps: u64) -> Vec<u64> {
    (1..=16u64).map(|k| k * (steps / 16)).collect()
}

/// The boot's length, past the idle screen: RH-20 04.08 and 06.34 and RM-37 03.10, 04.10, 04.20 and 04.40 reach it at
/// 326–366 M steps.
pub const BOOT_STEPS: u64 = 400_000_000;
/// The DR4T leg's length (the DR4T trace of the first 6 M steps, compared record for record).
pub const DR4T_STEPS: u64 = 6_000_000;

/// A difference put into B's files after its pass: the negative control.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plant {
    /// Flip byte `offset` of section `section` in B's snapshot `rel/file` (XOR 0x01).
    Snap {
        /// The unit's directory, relative to the run root (`boot/<build>`).
        rel: PathBuf,
        /// The snapshot, relative to it.
        file: PathBuf,
        /// The section.
        section: String,
        /// The byte of its payload.
        offset: u64,
    },
    /// Swap lines `line` and `line + 1` (from 1) of B's text file `rel/file`.
    Swap {
        /// The unit's directory.
        rel: PathBuf,
        /// The file, relative to it.
        file: PathBuf,
        /// The first of the two lines.
        line: usize,
    },
}

/// What the A/B is asked.
#[derive(Clone, Debug)]
pub struct Opts {
    /// A's `ngfxe` (the base's).
    pub a: PathBuf,
    /// B's (the candidate's).
    pub b: PathBuf,
    /// A's name in the report (`base 0123abc`).
    pub a_label: String,
    /// B's.
    pub b_label: String,
    /// The checkout whose scenario definitions and golden both sides run (the candidate's).
    pub repo: PathBuf,
    /// The legs.
    pub legs: Vec<Leg>,
    /// The builds (empty: every build of `tests/scenarios/builds.toml`).
    pub builds: Vec<String>,
    /// Units at once within a pass.
    pub jobs: usize,
    /// Attempts more for a unit that takes the host's clock and differs.
    pub retries: usize,
    /// The long scenario tier too (with the scenarios leg).
    pub long_scenarios: bool,
    /// The device content a scenario's `{device-content}` names (`--device-content`; `None`: found as `ngfxe scenario`
    /// finds it, `job::device_content`). A scenario naming a missing file of it is skipped, as the tier skips it.
    pub device_content: Option<PathBuf>,
    /// How the scenario runs are planned: the tier's, or without the golden's expectations.
    pub scenario_mode: ScenarioMode,
    /// The negative controls.
    pub plants: Vec<Plant>,
    /// The moves a golden move names: the differences it expects or allows.
    pub moves: Vec<Move>,
    /// Bisect a boot that differs to its first differing step.
    pub bisect: bool,
    /// Variables every run gets besides the process's own (the scenario starts' makers get only those).
    pub env: Vec<(String, String)>,
    /// Arguments every `ngfxe run` command line of B's ends with, its pass's and its bisection's (not the scenario
    /// starts'): a real divergence, the negative control of [`Opts::bisect`] (`--b-arg`). Empty for a proof.
    pub b_args: Vec<String>,
    /// The boot's length, for the `boot` and `dsp` legs ([`BOOT_STEPS`]; shorter only to try the tool).
    pub boot_steps: u64,
    /// The DR4T leg's length ([`DR4T_STEPS`]).
    pub dr4t_steps: u64,
}

/// Where pass A's tree comes from (module docs: the base's pass, made before).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PassA {
    /// Run it.
    #[default]
    Run,
    /// Run it and, when every unit of it ran, move its tree to this directory after the comparison (a cache's entry in
    /// the making).
    RunAndSave(PathBuf),
    /// Made before with the same inputs ([`pass_a_inputs`]) in the same paths: its tree.
    Made(PathBuf),
}

/// How the scenario leg plans its runs.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ScenarioMode {
    /// As the default tier runs them: every checkpoint with its golden's expectation (the stdout and stderr of every
    /// default-tier run compared).
    Tier,
    /// As `ngfxe scenario record` runs them: no expectation, so a moved screen is met and hashed, not waited for until
    /// its timeout (a golden move's A/B: the base runs on past the checkpoints the head re-pinned).
    Record,
}

/// One unit's work.
#[derive(Clone, Debug)]
enum Work {
    Boot,
    Dr4t,
    Dsp,
    Scenario(Box<scenarios::ScnJob>),
    /// A build's scenario starts: made before its runs, compared like a unit.
    Starts,
    Plan(plans::Which),
}

/// A unit: the runs that write one directory.
#[derive(Clone, Debug)]
pub struct Unit {
    /// Its leg.
    pub leg: Leg,
    /// Its build.
    pub build: String,
    /// Its name within the leg (`boot`, a scenario's, a plan's, `starts`).
    pub name: String,
    /// Its directory, relative to the run root.
    pub rel: PathBuf,
    /// Its die.
    pub die: PathBuf,
    /// Its runs take the host's clock.
    pub host_clock: bool,
    work: Work,
}

/// A unit's verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Every file the same on both sides.
    Same,
    /// Files differ, each where a named move says it may.
    Moved,
    /// A file differs, or one side lacks it, where no move names it.
    Differ,
    /// A side could not run it (or the comparison could not read a file).
    Error(String),
}

/// One differing file of a unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDiff {
    /// The file, relative to the unit's directory.
    pub path: PathBuf,
    /// Its first difference, in its own terms.
    pub what: String,
    /// The moves that cover it (their indices in [`Opts::moves`], in order: a snapshot's section moves together, a
    /// file or checkpoint move whole); empty: an unexpected difference.
    pub moved_by: Vec<usize>,
}

/// One unit compared.
#[derive(Clone, Debug)]
pub struct UnitReport {
    /// The unit.
    pub leg: Leg,
    /// Its build.
    pub build: String,
    /// Its name.
    pub name: String,
    /// Its directory, relative to the run root.
    pub rel: PathBuf,
    /// The runs it made (A's).
    pub runs: usize,
    /// The files both sides wrote.
    pub files: usize,
    /// Their bytes (A's).
    pub bytes: u64,
    /// The verdict.
    pub verdict: Verdict,
    /// Every file that differs, in step order.
    pub diffs: Vec<FileDiff>,
    /// The attempts it took (more than 1: it takes the host's clock and differed first).
    pub attempts: usize,
    /// More about the differences: a snapshot's sections beyond its move, a bisection's first differing step.
    pub notes: Vec<String>,
}

/// The A/B, compared.
#[derive(Clone, Debug)]
pub struct Report {
    /// A's label.
    pub a: String,
    /// B's.
    pub b: String,
    /// The builds.
    pub builds: Vec<String>,
    /// The legs.
    pub legs: Vec<Leg>,
    /// Every unit.
    pub units: Vec<UnitReport>,
    /// Wall seconds: pass A, pass B, the comparison (with any retries), the bisection (0 without one).
    pub seconds: [f64; 4],
    /// The named moves.
    pub moves: Vec<Move>,
    /// The files each move covered (a file several moves cover together counts for each).
    pub moved: Vec<usize>,
}

/// What a run did: its exit code (-1 without one) and its two streams, raw.
#[derive(Clone, Debug, Default)]
pub struct Ran {
    /// The exit code.
    pub code: i32,
    /// stdout.
    pub out: Vec<u8>,
    /// stderr.
    pub err: Vec<u8>,
}

/// The program a pass runs: its path and the environment each run gets besides the process's own (a trial binary
/// that is `ngfxe` when a variable says so).
#[derive(Copy, Clone, Debug)]
pub struct Prog<'a> {
    /// The binary.
    pub exe: &'a Path,
    /// Variables every run gets.
    pub env: &'a [(String, String)],
    /// Arguments every `run` command line ends with ([`Opts::b_args`] on B's side; none on A's).
    pub args: &'a [String],
}

/// Runs `prog args` in `dir` (stdin empty) and keeps it there: `<name>.cmd` (the program and each argument, a line
/// each), `<name>.out`, `<name>.err` (raw) and `<name>.exit`. A `run` command line ends with [`Prog::args`].
///
/// # Errors
///
/// The program cannot be started, or a file cannot be written.
pub fn run_logged(prog: Prog<'_>, args: &[String], dir: &Path, name: &str) -> Result<Ran, Error> {
    let exe = prog.exe;
    let extra: &[String] = if args.first().is_some_and(|a| a == "run") {
        prog.args
    } else {
        &[]
    };
    let o = Command::new(exe)
        .args(args)
        .args(extra)
        .envs(prog.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Error::Unavailable(format!("cannot run {}: {e}", exe.display())))?;
    let ran = Ran {
        code: o.status.code().unwrap_or(-1),
        out: o.stdout,
        err: o.stderr,
    };
    let mut cmd = format!("{}\n", exe.display());
    for a in args.iter().chain(extra) {
        cmd.push_str(a);
        cmd.push('\n');
    }
    let w = |ext: &str, bytes: &[u8]| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::write(&p, bytes).map_err(|e| Error::io("write", &p, &e))
    };
    w("cmd", cmd.as_bytes())?;
    w("out", &ran.out)?;
    w("err", &ran.err)?;
    w("exit", format!("{}\n", ran.code).as_bytes())?;
    Ok(ran)
}

/// What a run plans before its passes: the scenario definitions (when loaded), the builds with their dies, the run
/// root and the binary's one place under the scratch's root, and every unit.
struct Planned {
    scn: Option<(ngfxe_scenarios::defs::Defs, ngfxe_scenarios::golden::Golden)>,
    /// The device content, where it is here (with the scenarios leg).
    device_content: Option<PathBuf>,
    builds: Vec<(String, PathBuf)>,
    root: PathBuf,
    bin: PathBuf,
    all: Vec<Unit>,
}

/// Pass A's inputs (module docs: the base's pass, made before), a line each, for a run whose scratch root is
/// `scratch_root`: A's binary, the built-in sounds beside it (their manifest), every die and every scenario file by its
/// SHA-256; the run root, the binary's place, the legs, their lengths, the scenario tier's options, the device content
/// where a scenario unit names it (its place and every file of it by its SHA-256), the variables the runs get
/// ([`Opts::env`]) and inherit, and the units. B is not an input. With the same tool, equal texts make equal trees.
///
/// # Errors
///
/// A's binary, a die or a scenario file that cannot be read; a definition that does not parse.
pub fn pass_a_inputs(o: &Opts, scratch_root: &Path) -> Result<String, Error> {
    use std::fmt::Write as _;
    if !o.a.is_file() {
        return Err(Error::Unavailable(format!("A: {} is not a program", o.a.display())));
    }
    let p = plan(o, scratch_root)?;
    let mut t = String::from("pass A's inputs (ngfxe-ab, format 1)\n");
    let _ = writeln!(t, "a {}", file_sha256(&o.a)?);
    // A's built-in sounds beside it (the pass copies them beside the binary it runs): their manifest, which names
    // every file of the set by its SHA-256 (a base's from before the YAML, `sounds.json`)
    let manifest = o.a.parent().and_then(|d| {
        passes::SOUNDS_MANIFESTS
            .iter()
            .map(|name| d.join(passes::SOUNDS).join(name))
            .find(|m| m.is_file())
    });
    match manifest {
        Some(m) => {
            let _ = writeln!(t, "sounds {}", file_sha256(&m)?);
        }
        None => {
            let _ = writeln!(t, "sounds none");
        }
    }
    let _ = writeln!(t, "run-root {}", p.root.display());
    let _ = writeln!(t, "bin {}", p.bin.display());
    let legs: Vec<&str> = o.legs.iter().map(|l| l.name()).collect();
    let _ = writeln!(t, "legs {}", legs.join(","));
    let _ = writeln!(t, "lengths boot {} dr4t {}", o.boot_steps, o.dr4t_steps);
    let _ = writeln!(t, "scenarios long {} mode {:?}", o.long_scenarios, o.scenario_mode);
    for (k, v) in &o.env {
        let _ = writeln!(t, "env {k}={v}");
    }
    let mut inherited: Vec<(String, String)> = std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.to_string_lossy().into_owned())))
        .filter(|(k, _)| decides_a_run(k))
        .collect();
    inherited.sort();
    for (k, v) in inherited {
        let _ = writeln!(t, "inherited {k}={v}");
    }
    for (b, die) in &p.builds {
        let _ = writeln!(t, "die {b} {} {}", die.display(), file_sha256(die)?);
    }
    if let Some((d, _)) = &p.scn {
        for f in scenario_files(&o.repo)? {
            let rel = f.strip_prefix(&o.repo).unwrap_or(&f);
            let rel: Vec<String> = rel.iter().map(|c| c.to_string_lossy().into_owned()).collect();
            let _ = writeln!(t, "file {} {}", rel.join("/"), file_sha256(&f)?);
        }
        // the device content, where a unit's phases name it: what the runs read of it
        let named = p.all.iter().any(|u| {
            matches!(&u.work, Work::Scenario(j) if !ngfxe_scenarios::job::device_content_named(d, &j.job).is_empty())
        });
        if named {
            match &p.device_content {
                Some(dc) => {
                    let _ = writeln!(t, "device-content {}", dc.display());
                    for f in device_content_files(dc)? {
                        let rel = f.strip_prefix(dc).unwrap_or(&f);
                        let rel: Vec<String> = rel.iter().map(|c| c.to_string_lossy().into_owned()).collect();
                        let _ = writeln!(t, "device-content-file {} {}", rel.join("/"), file_sha256(&f)?);
                    }
                }
                None => {
                    let _ = writeln!(t, "device-content none");
                }
            }
        }
    }
    let mut rels: Vec<String> = p.all.iter().map(|u| u.rel.display().to_string()).collect();
    rels.sort();
    for r in rels {
        let _ = writeln!(t, "unit {r}");
    }
    Ok(t)
}

/// The A/B, its files in `scratch`; `log` gets the progress.
///
/// # Errors
///
/// A die or a definition that cannot be had, a binary that cannot be copied; a unit that fails is reported, not an
/// error.
pub fn ab(o: &Opts, scratch: &Scratch, log: &(dyn Fn(&str) + Sync)) -> Result<Report, Error> {
    ab_with(o, &PassA::Run, scratch, log)
}

/// [`ab`] with pass A's tree from `a_from` (module docs: the base's pass, made before).
///
/// # Errors
///
/// As [`ab`]; and a tree made before that is not there.
pub fn ab_with(o: &Opts, a_from: &PassA, scratch: &Scratch, log: &(dyn Fn(&str) + Sync)) -> Result<Report, Error> {
    for (side, p) in [("A", &o.a), ("B", &o.b)] {
        if !p.is_file() {
            return Err(Error::Unavailable(format!("{side}: {} is not a program", p.display())));
        }
    }
    let p = plan(o, scratch.root())?;
    let (builds, root, bin, all) = (&p.builds, &p.root, &p.bin, &p.all);
    let scn_for_units = p.scn.as_ref();
    let (tree_a, tree_b) = (scratch.root().join("A"), scratch.root().join("B"));
    let real: Vec<Unit> = all
        .iter()
        .filter(|u| !matches!(u.work, Work::Starts))
        .cloned()
        .collect();
    log(&format!(
        "parity ab: A = {} ({}), B = {} ({}); {} build(s), legs {}; {} unit(s), {} at a time; runs under {}",
        o.a_label,
        o.a.display(),
        o.b_label,
        o.b.display(),
        builds.len(),
        o.legs.iter().map(|l| l.name()).collect::<Vec<_>>().join(","),
        real.len(),
        o.jobs,
        root.display()
    ));
    let t0 = Instant::now();
    let lengths = (o.boot_steps, o.dr4t_steps);
    let (ra, tree_a) = match a_from {
        PassA::Made(dir) => {
            if !dir.is_dir() {
                return Err(Error::Unavailable(format!(
                    "A's pass made before: {} is not there",
                    dir.display()
                )));
            }
            log(&format!("  A  made before with the same inputs: {}", dir.display()));
            (BTreeMap::new(), dir.clone())
        }
        PassA::Run | PassA::RunAndSave(_) => {
            let ra = pass(o.side_a(), bin, lengths, root, &real, scn_for_units, o.jobs, "A", log)?;
            move_dir(root, &tree_a)?;
            (ra, tree_a)
        }
    };
    let t1 = Instant::now();
    let rb = pass(o.side_b(), bin, lengths, root, &real, scn_for_units, o.jobs, "B", log)?;
    move_dir(root, &tree_b)?;
    let t2 = Instant::now();
    for p in &o.plants {
        p.apply(&tree_b)?;
        log(&format!("  planted in B: {p:?}"));
    }
    let namer = fields::Namer {
        a: o.side_a(),
        b: o.side_b(),
        run_root: root.clone(),
        dir: scratch.root().join("schemas"),
    };
    let mut reports: Vec<UnitReport> = all
        .iter()
        .map(|u| {
            let ea = ra.get(&u.rel).and_then(|r| r.as_ref().err());
            let eb = rb.get(&u.rel).and_then(|r| r.as_ref().err());
            compare_unit(u, (&tree_a, &tree_b), [ea, eb], &o.moves, Some(&namer))
        })
        .collect();
    // a unit that takes the host's clock and differs: again, both sides, up to `retries` times
    for (u, r) in all.iter().zip(reports.iter_mut()) {
        if !(u.host_clock && r.verdict == Verdict::Differ) {
            continue;
        }
        for attempt in 2..=o.retries + 1 {
            log(&format!(
                "  {} {} {}: takes the host's clock and differs; attempt {attempt}",
                u.leg.name(),
                u.build,
                u.name
            ));
            let (xa, xb) = (
                scratch.root().join(format!("A{attempt}")),
                scratch.root().join(format!("B{attempt}")),
            );
            let one = std::slice::from_ref(u);
            let ea = pass(o.side_a(), bin, lengths, root, one, scn_for_units, 1, "A", log)?;
            move_dir(root, &xa)?;
            let eb = pass(o.side_b(), bin, lengths, root, one, scn_for_units, 1, "B", log)?;
            move_dir(root, &xb)?;
            let again = compare_unit(
                u,
                (&xa, &xb),
                [
                    ea.get(&u.rel).and_then(|r| r.as_ref().err()),
                    eb.get(&u.rel).and_then(|r| r.as_ref().err()),
                ],
                &o.moves,
                Some(&namer),
            );
            let first = r.diffs.first().cloned();
            *r = UnitReport {
                attempts: attempt,
                ..again
            };
            if let Some(d) = first {
                r.notes
                    .push(format!("attempt 1 differed at {}: {}", d.path.display(), d.what));
            }
            if !scratch.kept() {
                let _ = std::fs::remove_dir_all(&xa);
                let _ = std::fs::remove_dir_all(&xb);
            }
            if r.verdict != Verdict::Differ {
                break;
            }
        }
    }
    let t3 = Instant::now();
    if o.bisect {
        explain(o, builds, all, &mut reports, (&tree_a, &tree_b), scratch, log);
    }
    let t4 = Instant::now();
    if let PassA::RunAndSave(to) = a_from {
        save_a(&ra, &tree_a, to, log);
    }
    let moved: Vec<usize> = (0..o.moves.len())
        .map(|i| {
            reports
                .iter()
                .flat_map(|u| &u.diffs)
                .filter(|d| d.moved_by.contains(&i))
                .count()
        })
        .collect();
    Ok(Report {
        a: o.a_label.clone(),
        b: o.b_label.clone(),
        builds: builds.iter().map(|(b, _)| b.clone()).collect(),
        legs: o.legs.clone(),
        units: reports,
        seconds: [
            t1.duration_since(t0).as_secs_f64(),
            t2.duration_since(t1).as_secs_f64(),
            t3.duration_since(t2).as_secs_f64(),
            if o.bisect {
                t4.duration_since(t3).as_secs_f64()
            } else {
                0.0
            },
        ],
        moves: o.moves.clone(),
        moved,
    })
}

#[cfg(test)]
mod tests;
