// SPDX-License-Identifier: MPL-2.0

//! The gate's runner: a step's outcome; the runner that runs, prints and times a tier's steps or lists them (with the
//! selection, `--resume` and the record written after each step, [`super::record`]); and the kinds of step the tiers
//! share: a command with its log, a check's report, `cargo nextest`, a libtest-mimic binary's summary, the scenario
//! tiers.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use anyhow::Result;

use super::clock::Clock;
use super::record::{self, Kept, Key};
use crate::util::{
    process::CARGO, process::cargo, process::clean, process::has_program, process::libtest_counts, process::merged,
    process::nextest_summary, process::tail_lines, report::Report, tree::validate_dir,
};

pub(super) enum Outcome {
    Pass,
    /// A pass with what it counted (a trial binary's or a scenario tier's summary).
    Noted(String),
    Fail(String),
    /// Skipped for want of an input (a corpus, a die, a tool): a failure in the firmware profile.
    Skip(String),
    /// Turned off by its switch (the operator's: `NGFXE_PARITY_AB=0`): skipped, whatever the profile.
    Off(String),
    /// Not due on this tree: one of the apps' end-to-end suites where the change touches nothing they test
    /// (`gui-path`): skipped with why, whatever the profile.
    NotDue(String),
}

pub(super) struct StepResult {
    /// Its key: the table's row's ([`super::steps::Row::key`]), its id in `steps.json`.
    pub(super) key: String,
    pub(super) name: String,
    pub(super) outcome: Outcome,
    pub(super) secs: f64,
    /// The CPU seconds of this program and what it started meanwhile, where the host has the clock.
    pub(super) cpu: Option<f64>,
    /// The host's busy share meanwhile (0 to 1), where the host has the clock.
    pub(super) load: Option<f64>,
    /// Taken from the record (`--resume`), not run: its clocks and its end are the run's that ran it.
    pub(super) from_record: bool,
    /// When it ended (seconds since 1970), where the host's clock reads.
    pub(super) ended: Option<u64>,
}

/// The steps of a tier a run runs: every one, `--from KEY` (that step and every one after it) or `--only KEY,…` (those
/// alone); a step left out is neither run, nor recorded, nor counted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Select {
    All,
    From(String),
    Only(Vec<String>),
}

impl Select {
    /// As the record says it: `null`, `{"from": KEY}` or `{"only": [KEY, …]}`.
    fn json(&self) -> serde_json::Value {
        match self {
            Select::All => serde_json::Value::Null,
            Select::From(k) => serde_json::json!({ "from": k }),
            Select::Only(ks) => serde_json::json!({ "only": ks }),
        }
    }
}

/// The run as its record says it ([`super::record`]).
pub(super) struct RunRecord {
    /// The tier.
    pub(super) tier: String,
    /// The run key, or why it could not be had (then `--resume` takes nothing, and the record says `null`).
    pub(super) key: Result<Key, String>,
    /// When it started (RFC 3339).
    pub(super) started: String,
    /// Its start, for its wall-clock so far.
    pub(super) t0: Instant,
}

pub(super) fn cargo_step(root: &Path, name: &str, args: &[String]) -> (Outcome, String) {
    cargo_step_env(root, name, args, &[])
}

/// `cargo fmt --check` over the workspace in batches of packages ([`crate::gate::fmt`]), its output to
/// `target/validate/fmt.log`.
pub(super) fn fmt_step(root: &Path) -> (Outcome, String) {
    let log = log_file(root, "fmt");
    match crate::gate::fmt::run(root, true) {
        Err(e) => (Outcome::Fail(format!("cannot run cargo fmt: {e:#}")), String::new()),
        Ok((ok, text)) => {
            let _ = std::fs::write(&log, &text);
            if ok {
                (Outcome::Pass, text)
            } else {
                (
                    Outcome::Fail(format!("see {} (`cargo xtask fmt` formats)", log.display())),
                    text,
                )
            }
        }
    }
}

/// [`cargo_step`] with extra environment variables for the child (a tier's knobs, e.g. `NGFXE_SINGLESTEP_MAX`).
pub(super) fn cargo_step_env(root: &Path, name: &str, args: &[String], envs: &[(&str, &str)]) -> (Outcome, String) {
    cargo_step_envs(root, name, args, envs, &[])
}

/// [`cargo_step_env`] with variables taken out of the child's environment too.
pub(super) fn cargo_step_envs(
    root: &Path,
    name: &str,
    args: &[String],
    envs: &[(&str, &str)],
    remove: &[&str],
) -> (Outcome, String) {
    let mut c = cargo();
    c.args(args).envs(envs.iter().copied()).current_dir(root);
    for v in remove {
        c.env_remove(v);
    }
    command_step(root, name, CARGO, c)
}

/// This program again with `args`, without what `cargo run` set for it ([`clean`]): an xtask step (the A/B, the bench)
/// runs the binary that runs the tier, never a `cargo run --package xtask` that could rebuild it.
pub(super) fn xtask_step(root: &Path, name: &str, args: &[String]) -> (Outcome, String) {
    match std::env::current_exe() {
        Err(e) => (Outcome::Fail(format!("cannot find this program: {e}")), String::new()),
        Ok(exe) => {
            let mut c = clean(exe);
            c.args(args).current_dir(root);
            command_step(root, name, "xtask", c)
        }
    }
}

/// `target/validate/<name>.log`, a space or a slash of `name` an underscore, its folder made: where a step's output
/// goes.
fn log_file(root: &Path, name: &str) -> PathBuf {
    let log_dir = validate_dir(root);
    let _ = std::fs::create_dir_all(&log_dir);
    log_dir.join(format!("{}.log", name.replace([' ', '/'], "_")))
}

/// Runs `c` (`what` names it in an error), its output to `target/validate/<name>.log`.
pub(super) fn command_step(root: &Path, name: &str, what: &str, mut c: Command) -> (Outcome, String) {
    let log = log_file(root, name);
    let out = c.output();
    match out {
        Err(e) => (Outcome::Fail(format!("cannot run {what}: {e}")), String::new()),
        Ok(o) => {
            let text = merged(&o);
            let _ = std::fs::write(&log, &text);
            if o.status.success() {
                (Outcome::Pass, text)
            } else {
                (Outcome::Fail(format!("see {}", log.display())), text)
            }
        }
    }
}

/// An optional tool (typos, taplo) run as [`command_step`] runs a command; a skip where it is not installed, or not
/// at its pinned version ([`pinned_tool`]).
pub(super) fn tool_step(root: &Path, name: &str, program: &str, args: &[&str]) -> (Outcome, String) {
    if let Err(not) = pinned_tool(root, program) {
        return (not, String::new());
    }
    let mut c = Command::new(program);
    c.args(args).current_dir(root);
    command_step(root, name, program, c)
}

/// Whether a tool that judges the tree (typos, taplo, cargo-deny) is installed at its `deploy/tools.toml` `[gate]` pin.
/// Another version's rules could turn an unchanged tree red or green, so another version is a loud skip naming the
/// install line, never a pass. An unreadable pins file is a failure.
pub(super) fn pinned_tool(root: &Path, program: &str) -> Result<(), Outcome> {
    let Some(found) = program_version(program) else {
        return Err(Outcome::Skip(format!("`{program}` is not installed")));
    };
    let pins = crate::ship::deploy::versions::Versions::read(root).map_err(|e| Outcome::Fail(format!("{e:#}")))?;
    against_pin(program, &found, &pins.gate)
}

/// [`pinned_tool`]'s rule for `program` at the version `found`, given `[gate]`'s pins by crate.
fn against_pin(program: &str, found: &str, gate: &BTreeMap<String, String>) -> Result<(), Outcome> {
    let krate = crate::ship::deploy::versions::GATE
        .iter()
        .find(|(p, _)| *p == program)
        .map_or(program, |(_, c)| *c);
    match gate.get(krate) {
        Some(pin) if pin == found => Ok(()),
        Some(pin) => Err(Outcome::Skip(format!(
            "`{program}` is {found}, not the pinned {pin} (deploy/tools.toml [gate]): \
             `cargo install --locked {krate}@{pin}`"
        ))),
        None => Err(Outcome::Fail(format!("deploy/tools.toml's [gate] pins no `{krate}`"))),
    }
}

/// The version `program --version` says (its first line's second word: `typos-cli 1.50.2`), where it runs.
fn program_version(program: &str) -> Option<String> {
    let out = Command::new(program).arg("--version").output().ok()?;
    if !out.status.success() {
        return None;
    }
    crate::util::process::version_word(&String::from_utf8_lossy(&out.stdout)).map(str::to_owned)
}

pub(super) fn report_step(res: Result<Report>) -> (Outcome, String) {
    match res {
        Err(e) => (Outcome::Fail(format!("{e:#}")), String::new()),
        Ok(r) => {
            let mut text = String::new();
            for f in &r.failures {
                text.push_str(&format!("{}: {f}\n", r.name));
            }
            if let Some(why) = r.skipped {
                (Outcome::Skip(why), text)
            } else if r.failures.is_empty() {
                (Outcome::Pass, text)
            } else {
                (Outcome::Fail(format!("{} finding(s)", r.failures.len())), text)
            }
        }
    }
}

/// `check-no-chip-names`: its summary noted and its failures in the step's text; a finding beyond or behind the
/// allow-list fails, as a mistake in the policy does.
pub(super) fn chip_names_step(root: &Path) -> (Outcome, String) {
    match crate::checks::chip_names::check(root) {
        Err(e) => (Outcome::Fail(format!("{e:#}")), String::new()),
        Ok(o) => {
            let mut text = String::new();
            for f in &o.report.failures {
                text.push_str(&format!("check-no-chip-names: {f}\n"));
            }
            if o.report.ok() {
                (Outcome::Noted(o.summary()), text)
            } else {
                (
                    Outcome::Fail(format!(
                        "{} finding(s) beyond or behind the allow-list, {} mistake(s) in [chip_names]",
                        o.findings,
                        o.report.failures.len() - o.findings
                    )),
                    text,
                )
            }
        }
    }
}

pub(super) fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| (*x).to_owned()).collect()
}

pub(super) struct Runner<'a> {
    pub(super) root: &'a Path,
    pub(super) steps: Vec<StepResult>,
    /// `--list`: each step's name printed, none run.
    pub(super) list: bool,
    /// `--family F`: the rows of family F and the rows of none (`None`: every row).
    pub(super) family: Option<String>,
    /// The builds the per-build rows of the trials run on, as `NGFXE_BUILDS` names them to their children
    /// (`--builds`, the covering set once the sampling is on: [`super::sampling`]); `None`: every build.
    pub(super) builds: Option<String>,
    /// Whether the apps' end-to-end suites are due on this tree, and why (`gui-path`; asked once, at the first).
    gui: Option<(bool, String)>,
    /// The clocks of `steps.json` (none when listing).
    clock: Option<Clock>,
    /// A listing that prints nothing (the tier's keys, read before a run to judge `--from` and `--only`).
    pub(super) quiet: bool,
    /// The steps of the tier this run runs (`--from`, `--only`).
    pub(super) select: Select,
    /// Whether `--from`'s step has been reached.
    reached: bool,
    /// The steps of the tier the selection left out.
    pub(super) left_out: usize,
    /// The run's record, written after every step (none when listing: nothing is written).
    record: Option<RunRecord>,
    /// The passes `--resume` takes from the record, by key.
    kept: BTreeMap<String, Kept>,
    /// Seconds since 1970 now: the host's clock (a test's own).
    now: Box<dyn Fn() -> Option<u64>>,
    /// Whether writing the record failed already (said once).
    unwritten: Cell<bool>,
}

impl<'a> Runner<'a> {
    /// A runner over the tree at `root` (`list`: the steps listed, none run).
    pub(super) fn new(root: &'a Path, list: bool) -> Self {
        Runner {
            root,
            steps: Vec::new(),
            list,
            family: None,
            builds: None,
            gui: None,
            clock: (!list).then(Clock::start),
            quiet: false,
            select: Select::All,
            reached: false,
            left_out: 0,
            record: None,
            kept: BTreeMap::new(),
            now: Box::new(ngfxe_host::clock::unix_now),
            unwritten: Cell::new(false),
        }
    }

    /// A runner that runs, without the process's CPU clock and on the clock `now` (a test's).
    #[cfg(test)]
    pub(super) fn on_clock(root: &'a Path, now: impl Fn() -> Option<u64> + 'static) -> Self {
        Runner {
            clock: None,
            now: Box::new(now),
            ..Runner::new(root, true)
        }
        .running()
    }

    /// This runner running, not listing (a test's).
    #[cfg(test)]
    fn running(mut self) -> Self {
        self.list = false;
        self
    }

    /// Starts the run's record (`record`), written from now on after every step; with `resume`, the record the last
    /// run left read first and its passes under this run's key taken ([`record::read`]). The line saying what
    /// `--resume` took (`None` without it).
    pub(super) fn begin(&mut self, record: RunRecord, resume: bool) -> Option<String> {
        let said = resume.then(|| match &record.key {
            Err(why) => format!(
                "validate: --resume: nothing taken from the record: this run's key could not be had ({why}); every \
                 step runs"
            ),
            Ok(key) => {
                let path = record::path(self.root);
                match std::fs::read_to_string(&path) {
                    Err(e) => format!(
                        "validate: --resume: nothing taken: the record {} could not be read ({e}); every step runs",
                        path.display()
                    ),
                    Ok(text) => {
                        let (kept, said) = record::read(&text, &record.tier, key);
                        self.kept = kept;
                        format!("validate: --resume: {said}")
                    }
                }
            }
        });
        self.record = Some(record);
        said
    }

    /// Whether the selection runs the step `key`; one it leaves out counted.
    fn chosen(&mut self, key: &str) -> bool {
        let chosen = match &self.select {
            Select::All => true,
            Select::From(from) => {
                self.reached |= from == key;
                self.reached
            }
            Select::Only(keys) => keys.iter().any(|k| k == key),
        };
        if !chosen {
            self.left_out += 1;
        }
        chosen
    }

    /// The row `row` of the table ([`super::steps::STEPS`]) as a step: left out when `--family` names another
    /// family, or the selection does not choose it; one of the apps' end-to-end suites not due on this tree
    /// (`gui-path`) a step skipped with why.
    pub(super) fn row(&mut self, row: &'static super::steps::Row) {
        if let (Some(f), Some(of)) = (&self.family, row.family)
            && f != of
        {
            return;
        }
        if !self.chosen(row.key) {
            return;
        }
        if row.gui && !self.list {
            let root = self.root;
            let (due, why) = self
                .gui
                .get_or_insert_with(|| match crate::parity::gui_path::due(root) {
                    Ok(d) => d,
                    Err(e) => (true, format!("gui-path could not judge the branch ({e:#}): run")),
                })
                .clone();
            if !due {
                let why = format!("not due: {why}");
                self.step(row.key, &row.name(), |_| (Outcome::NotDue(why), String::new()));
                return;
            }
        }
        let builds = if row.per_build { self.builds.clone() } else { None };
        self.step(row.key, &row.name(), |root| {
            super::tiers::run_row(root, row, builds.as_deref())
        });
    }

    /// [`Self::step`], where the selection chooses the step `key`: a step that is no row of the table (the tests').
    #[cfg(test)]
    pub(super) fn run(&mut self, key: &str, name: &str, f: impl FnOnce(&Path) -> (Outcome, String)) {
        if self.chosen(key) {
            self.step(key, name, f);
        }
    }

    /// Runs `f` as the step `name` (its key `key`), timed — wall-clock, the CPU time of this program and what it
    /// starts, the host's busy share ([`Clock`]) —, then writes the record; or takes its pass from the record
    /// (`--resume`), saying so; or, listing, prints its name and key.
    fn step(&mut self, key: &str, name: &str, f: impl FnOnce(&Path) -> (Outcome, String)) {
        if self.list {
            if !self.quiet {
                println!("  {name}  [{key}]");
            }
            self.steps.push(StepResult {
                key: key.to_owned(),
                name: name.to_owned(),
                outcome: Outcome::Pass,
                secs: 0.0,
                cpu: None,
                load: None,
                from_record: false,
                ended: None,
            });
            return;
        }
        if let Some(k) = self.kept.remove(key) {
            println!(
                "  record  {name}: passed under this run key, taken from the record ({:.1} s when it ran){}",
                k.secs,
                k.note.as_deref().map_or_else(String::new, |n| format!(": {n}"))
            );
            self.steps.push(StepResult {
                key: key.to_owned(),
                name: name.to_owned(),
                outcome: k.note.map_or(Outcome::Pass, Outcome::Noted),
                secs: k.secs,
                cpu: k.cpu,
                load: k.load,
                from_record: true,
                ended: k.ended,
            });
            self.save(false, None);
            return;
        }
        let before = self.clock.as_ref().map(Clock::read).unwrap_or_default();
        let t = Instant::now();
        let (outcome, output) = f(self.root);
        let secs = t.elapsed().as_secs_f64();
        let after = self.clock.as_ref().map(Clock::read).unwrap_or_default();
        let (cpu, load) = before.to(after);
        let ended = (self.now)();
        match &outcome {
            Outcome::Pass => println!("  ok      {name} ({secs:.1} s)"),
            Outcome::Noted(note) => println!("  ok      {name} ({secs:.1} s): {note}"),
            Outcome::Skip(why) | Outcome::Off(why) | Outcome::NotDue(why) => println!("  skip    {name}: {why}"),
            Outcome::Fail(why) => {
                println!("  FAILED  {name} ({secs:.1} s): {why}");
                for l in tail_lines(&output, 40) {
                    println!("          | {l}");
                }
            }
        }
        self.steps.push(StepResult {
            key: key.to_owned(),
            name: name.to_owned(),
            outcome,
            secs,
            cpu,
            load,
            from_record: false,
            ended,
        });
        self.save(false, None);
    }

    /// The record of `run` as it stands (`complete`: the run ran to its end; `wall`: its wall-clock; `written`: now):
    /// per step its key, name, outcome, wall-clock, CPU seconds (this program and its children) and the host's busy
    /// share (0 to 1, `null` without the clock), its run key, its end and whether it came from the record; with the
    /// tier, family, builds, run key, the selection and the run's totals (of the steps it ran).
    fn document(&self, run: &RunRecord, complete: bool, wall: f64, written: Option<u64>) -> serde_json::Value {
        let key = run.key.as_ref().ok();
        let rows: Vec<serde_json::Value> = self
            .steps
            .iter()
            .map(|s| {
                let (outcome, why) = match &s.outcome {
                    Outcome::Pass => ("pass", None),
                    Outcome::Noted(n) => ("pass", Some(n.as_str())),
                    Outcome::Fail(w) => ("fail", Some(w.as_str())),
                    Outcome::Skip(w) => ("skip", Some(w.as_str())),
                    Outcome::Off(w) => ("off", Some(w.as_str())),
                    Outcome::NotDue(w) => ("not due", Some(w.as_str())),
                };
                serde_json::json!({
                    "key": s.key, "name": s.name, "outcome": outcome, "note": why,
                    "wall_s": round(s.secs), "cpu_s": s.cpu.map(round), "host_busy": s.load.map(round),
                    "run_key": key.map(|k| &k.key), "from_record": s.from_record, "ended_unix": s.ended,
                })
            })
            .collect();
        serde_json::json!({
            "schema": record::SCHEMA,
            "tier": run.tier,
            "family": self.family,
            "builds": self.builds.as_deref().unwrap_or("all"),
            "run_key": key.map(|k| &k.key),
            "head": key.map(|k| &k.head),
            "diff_hash": key.map(|k| &k.diff_hash),
            "selection": self.select.json(),
            "started": run.started,
            "complete": complete,
            "written_unix": written,
            "wall_s": round(wall),
            "cpu_s": self
                .steps
                .iter()
                .filter(|s| !s.from_record)
                .map(|s| s.cpu)
                .sum::<Option<f64>>()
                .map(round),
            "steps": rows,
        })
    }

    /// Writes the record whole ([`record::write`]): `complete`, the run ran to its end; `wall`, its wall-clock (else
    /// the record's own so far). A record that cannot be written is said once, and the run goes on. Its path.
    fn save(&self, complete: bool, wall: Option<f64>) -> PathBuf {
        let path = record::path(self.root);
        let Some(run) = &self.record else {
            return path;
        };
        let wall = wall.unwrap_or_else(|| run.t0.elapsed().as_secs_f64());
        let doc = self.document(run, complete, wall, (self.now)());
        if let Err(e) = record::write(&path, &doc)
            && !self.unwritten.replace(true)
        {
            println!(
                "validate: the record {} could not be written ({e}); the run goes on",
                path.display()
            );
        }
        path
    }

    /// `target/validate/steps.json` ([`super::record`]), written after every step of a run that is not a listing, and
    /// a last time here, complete, with the run's wall-clock `wall`; its path.
    pub(super) fn write_steps(&self, wall: f64) -> PathBuf {
        self.save(true, Some(wall))
    }
}

/// A number of seconds or a share to three decimals.
fn round(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// `cargo nextest run` in a profile with `args` (`--workspace -E …` or `-p …`), or `cargo test` without nextest; the
/// summary line as the step's note, a run whose every test was skipped a skip.
pub(super) fn nextest_step(root: &Path, log: &str, profile: &str, args: &[&str]) -> (Outcome, String) {
    nextest_step_env(root, log, profile, args, &[])
}

/// [`nextest_step`] with the child's extra environment (an archive tier's switch).
pub(super) fn nextest_step_env(
    root: &Path,
    log: &str,
    profile: &str,
    args: &[&str],
    envs: &[(&str, &str)],
) -> (Outcome, String) {
    nextest_step_envs(root, log, profile, args, envs, &[])
}

/// [`nextest_step_env`] with variables taken out of the child's environment.
pub(super) fn nextest_step_envs(
    root: &Path,
    log: &str,
    profile: &str,
    args: &[&str],
    envs: &[(&str, &str)],
    remove: &[&str],
) -> (Outcome, String) {
    if !has_program("cargo-nextest", &["nextest", "--version"]) {
        let mut a = s(&["test", "--locked"]);
        a.extend(
            args.iter()
                .filter(|x| !x.starts_with("-E") && !x.contains("binary_id"))
                // nextest's name for the cargo profile is `cargo test`'s `--profile`
                .map(|x| if *x == "--cargo-profile" { "--profile" } else { *x }.to_owned()),
        );
        return cargo_step_envs(root, log, &a, envs, remove);
    }
    let mut a = s(&["nextest", "run", "--profile", profile, "--locked", "--no-tests=pass"]);
    a.extend(args.iter().map(|x| (*x).to_owned()));
    match cargo_step_envs(root, log, &a, envs, remove) {
        (Outcome::Pass, text) => {
            // the last summary line: `Summary [  48.971s] 1808 tests run: 1808 passed, 3489 skipped`
            let summary = text.lines().rev().find_map(nextest_summary).map(str::to_owned);
            match summary {
                Some(n) if n.starts_with("0 tests run") && n.contains("skipped") => (Outcome::Skip(n), text),
                Some(n) => (Outcome::Noted(n), text),
                None => (Outcome::Pass, text),
            }
        }
        other => other,
    }
}

/// A trial binary's outcome as libtest-mimic writes it (`harness = false`; a run with its tier's switch set): the
/// summary as the step's note; every trial ignored (their inputs absent) a skip with the reasons.
pub(super) fn mimic_outcome(res: (Outcome, String)) -> (Outcome, String) {
    match res {
        (Outcome::Pass, text) => {
            // the last ok line: `test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; …`
            let counts = text
                .lines()
                .rev()
                .find(|l| l.starts_with("test result: ok. "))
                .and_then(libtest_counts)
                .unwrap_or_default();
            match (counts.passed, counts.ignored) {
                (Some(0), Some(i)) if i > 0 => {
                    let why: Vec<&str> = text
                        .lines()
                        .filter(|l| l.contains("[absent: "))
                        .filter_map(|l| l.split("[absent: ").nth(1)?.split(']').next())
                        .collect();
                    (
                        Outcome::Skip(format!(
                            "{i} trial(s) skipped: {}",
                            if why.is_empty() {
                                String::from("their switch is off")
                            } else {
                                why.join("; ")
                            }
                        )),
                        text,
                    )
                }
                (Some(p), i) => (
                    Outcome::Noted(format!("{p} trial(s) passed, {} skipped", i.unwrap_or(0))),
                    text,
                ),
                _ => (Outcome::Pass, text),
            }
        }
        other => other,
    }
}

/// The variable naming the rows of the apps' end-to-end suites a run lets skip ([`skips_judged`]): each row's full
/// name, `<binary>::<test>` as its `SKIP` line says it, separated by commas or spaces; no wildcard — a row allowed is a
/// row named.
pub(super) const ALLOW_SKIPS: &str = crate::util::env::ALLOW_SKIPS;

/// The rows the run lets skip: [`ALLOW_SKIPS`]'s names.
pub(super) fn allowed_skips() -> Vec<String> {
    allowed_in(&std::env::var(ALLOW_SKIPS).unwrap_or_default())
}

/// The names in `list`, separated by commas or white space.
fn allowed_in(list: &str) -> Vec<String> {
    list.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether `allowed` lets the row `test` skip: by its full name, which names its skips on each build too
/// (`<test> (<build>)`, a die's skip in a row that runs on several).
fn allows(allowed: &[String], test: &str) -> bool {
    let row = test.split_once(" (").map_or(test, |(r, _)| r);
    allowed.iter().any(|a| a == test || a == row)
}

/// A row's loud skip as its line says it: the row's name, and why.
type RowSkip<'a> = (&'a str, &'a str);

/// `v`'s skips said after their count and `what` (`{s}` its plural's `s`): each row's name and, in brackets, why.
fn skips_said(what: &str, v: &[&RowSkip<'_>]) -> String {
    let rows: Vec<String> = v.iter().map(|(t, w)| format!("{t} ({w})")).collect();
    let what = what.replace("{s}", if v.len() == 1 { "" } else { "s" });
    format!("{} {what}: {}", v.len(), rows.join("; "))
}

/// An end-to-end suite's outcome with its loud skips judged. A test without its input prints `SKIP <test>: <why>`
/// (`ngfxe_tests::skip::skip`) and libtest reports it `ok`; a pass with a skip `allowed` ([`allowed_skips`]) does not
/// name fails, naming each (`1 skip the run does not allow (NGFXE_ALLOW_SKIPS): <test> (<why>)`), and one whose skips
/// are all allowed passes, naming them (`1 allowed skip: <test> (<why>)`). A failure stays one.
pub(super) fn skips_judged(res: (Outcome, String), allowed: &[String]) -> (Outcome, String) {
    let (outcome, text) = res;
    let note = match &outcome {
        Outcome::Pass => None,
        Outcome::Noted(n) => Some(n.clone()),
        _ => return (outcome, text),
    };
    // each row once, in the order said; a line indented (a child's own report) is not a row's skip
    let mut skips: Vec<RowSkip<'_>> = Vec::new();
    for (test, why) in text
        .lines()
        .filter_map(|l| l.strip_prefix("SKIP "))
        .filter(|l| !l.starts_with(char::is_whitespace))
        .filter_map(|l| l.split_once(": "))
    {
        if !skips.iter().any(|(t, _)| *t == test) {
            skips.push((test, why));
        }
    }
    let (ok, not): (Vec<&RowSkip<'_>>, Vec<&RowSkip<'_>>) = skips.iter().partition(|(t, _)| allows(allowed, t));
    let allowed_said = (!ok.is_empty()).then(|| skips_said("allowed skip{s}", &ok));
    if !not.is_empty() {
        let mut why = skips_said(&format!("skip{{s}} the run does not allow ({ALLOW_SKIPS})"), &not);
        if let Some(a) = allowed_said {
            why = format!("{why}; {a}");
        }
        return (Outcome::Fail(why), text);
    }
    match (note, allowed_said) {
        (_, None) => (outcome, text),
        (None, Some(a)) => (Outcome::Noted(a), text),
        (Some(n), Some(a)) => (Outcome::Noted(format!("{n}; {a}")), text),
    }
}

/// The test MIDlets built (`cargo xtask midlets`) into the target folder the trials offering them read (the internet
/// row's Java cells, the web app's own connections): its last line as the step's note; without a JDK 8 or ProGuard a
/// loud skip, which the firmware profile fails.
pub(super) fn midlets_step(root: &Path) -> (Outcome, String) {
    if let Err(why) = crate::midlets::tools_found(root) {
        return (Outcome::Skip(why), String::new());
    }
    match crate::midlets::build(root, &[]) {
        Ok(lines) => (
            Outcome::Noted(lines.last().cloned().unwrap_or_default()),
            lines.iter().map(|l| format!("{l}\n")).collect(),
        ),
        Err(e) => (Outcome::Fail(format!("{e:#}")), String::new()),
    }
}

/// `ngfxe scenario run ARGS` (the gate profile's binary): its summary line as the step's note; exit 77 (no die could be
/// had) a skip.
pub(super) fn scenario_step(root: &Path, log: &str, args: &[&str]) -> (Outcome, String) {
    let mut a = s(&[
        "run",
        "--quiet",
        "--profile",
        "gate",
        "--locked",
        "-p",
        "ngfxe-cli",
        "--bin",
        "ngfxe",
        "--",
        "scenario",
        "run",
    ]);
    a.extend(args.iter().map(|x| (*x).to_owned()));
    let path = log_file(root, log);
    let out = cargo().args(&a).current_dir(root).output();
    match out {
        Err(e) => (Outcome::Fail(format!("cannot run cargo: {e}")), String::new()),
        Ok(o) => {
            let text = merged(&o);
            let _ = std::fs::write(&path, &text);
            let summary = text
                .lines()
                .rev()
                .find(|l| l.starts_with("ngfxe scenario: "))
                .map(|l| l.trim_start_matches("ngfxe scenario: ").to_owned());
            match (o.status.code(), summary) {
                (Some(0), Some(n)) => (Outcome::Noted(n), text),
                (Some(0), None) => (Outcome::Pass, text),
                (Some(77), n) => (
                    Outcome::Skip(n.unwrap_or_else(|| String::from("no die could be had"))),
                    text,
                ),
                (_, n) => (
                    Outcome::Fail(format!(
                        "{}; see {}",
                        n.unwrap_or_else(|| String::from("the scenario tier did not finish")),
                        path.display()
                    )),
                    text,
                ),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{Outcome, against_pin, allowed_in, skips_judged};

    /// A judge of the tree runs at its pinned version alone: another is a skip that says the line installing the pin,
    /// and a tool the pins do not name is a failure of the pins.
    #[test]
    fn a_judge_runs_at_its_pinned_version_alone() {
        let gate: BTreeMap<String, String> = [("typos-cli", "1.50.2"), ("cargo-deny", "0.20.2")]
            .into_iter()
            .map(|(c, v)| (c.to_owned(), v.to_owned()))
            .collect();
        assert!(against_pin("typos", "1.50.2", &gate).is_ok());
        assert!(against_pin("cargo-deny", "0.20.2", &gate).is_ok());
        match against_pin("typos", "1.51.0", &gate) {
            Err(Outcome::Skip(why)) => assert!(
                why.contains("1.51.0, not the pinned 1.50.2")
                    && why.ends_with("`cargo install --locked typos-cli@1.50.2`"),
                "{why}"
            ),
            _ => panic!("another version is a skip"),
        }
        assert!(matches!(against_pin("taplo", "0.10.0", &gate), Err(Outcome::Fail(_))));
    }

    /// A suite's log: libtest's lines around its rows' loud skips.
    const LOG: &str = "running 3 tests\n\
        SKIP web_app::a_row: Node is not installed\n\
        test web_app::a_row ... ok\n\
        SKIP web_app::the_legs (ab12-0100): no die of ab12-0100 in NGFXE_CACHE/dies\n\
        test web_app::the_legs ... ok\n\
        test web_app::another ... ok\n\
        test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 9.10s\n";

    /// The web suite's row in a stock Firefox, which a host without one skips.
    const FIREFOX: &str = "web_app::the_app_starts_and_boots_the_die_to_idle_in_firefox";

    fn judged(text: &str, allowed: &str) -> Outcome {
        skips_judged((Outcome::Pass, text.to_owned()), &allowed_in(allowed)).0
    }

    /// A host without Firefox runs the web suite with that row allowed by its full name: the step passes and its
    /// line says the allowed skip and why, every time; without the allowance the step fails, saying the same.
    #[test]
    fn a_host_without_firefox_passes_the_web_suite_with_the_skip_said() {
        let log = format!(
            "SKIP {FIREFOX}: no Firefox (NGFXE_FIREFOX names one)\ntest {FIREFOX} ... ok\n\
             test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 52 filtered out; finished in 0.20s\n"
        );
        let Outcome::Noted(n) = judged(&log, FIREFOX) else {
            panic!("the allowed skip was not said")
        };
        assert_eq!(
            n,
            format!("1 allowed skip: {FIREFOX} (no Firefox (NGFXE_FIREFOX names one))")
        );
        let Outcome::Fail(why) = judged(&log, "") else {
            panic!("a row skipped passed")
        };
        assert_eq!(
            why,
            format!(
                "1 skip the run does not allow (NGFXE_ALLOW_SKIPS): {FIREFOX} (no Firefox (NGFXE_FIREFOX names one))"
            )
        );
    }

    /// A suite whose rows all ran passes as it was; one with a row skipped and not allowed fails, naming each row
    /// skipped and why, the rows a die's skip names by their build too, and the skips it allowed after them.
    #[test]
    fn a_suite_with_a_row_skipped_fails_unless_the_run_allows_it() {
        let ran = "test web_app::another ... ok\ntest result: ok. 1 passed; 0 failed\n";
        assert!(matches!(judged(ran, ""), Outcome::Pass));
        let Outcome::Fail(why) = judged(LOG, "") else {
            panic!("a row skipped passed")
        };
        assert_eq!(
            why,
            "2 skips the run does not allow (NGFXE_ALLOW_SKIPS): web_app::a_row (Node is not installed); \
             web_app::the_legs (ab12-0100) (no die of ab12-0100 in NGFXE_CACHE/dies)"
        );
        // one allowed, the other not: the other fails it, the allowed one said after it
        let Outcome::Fail(why) = judged(LOG, "web_app::a_row") else {
            panic!("a row skipped passed")
        };
        assert_eq!(
            why,
            "1 skip the run does not allow (NGFXE_ALLOW_SKIPS): web_app::the_legs (ab12-0100) (no die of ab12-0100 in \
             NGFXE_CACHE/dies); 1 allowed skip: web_app::a_row (Node is not installed)"
        );
    }

    /// A row allowed by its full name — a die's skip by the row it is one build of — leaves the suite passed, its
    /// skips said after what the step noted already. No wildcard: a prefix, `*` or a name with `*` allows nothing.
    #[test]
    fn only_the_rows_named_are_allowed_to_skip() {
        for allowed in ["web_app::a_row, web_app::the_legs", "web_app::the_legs web_app::a_row"] {
            let Outcome::Noted(n) = judged(LOG, allowed) else {
                panic!("{allowed}: the allowed skips failed the suite")
            };
            assert!(
                n.starts_with("2 allowed skips: web_app::a_row (Node is not installed); "),
                "{allowed}: {n}"
            );
        }
        let noted = skips_judged(
            (Outcome::Noted(String::from("3 trial(s) passed")), LOG.to_owned()),
            &allowed_in("web_app::a_row web_app::the_legs"),
        );
        let Outcome::Noted(n) = noted.0 else {
            panic!("not noted")
        };
        assert!(n.starts_with("3 trial(s) passed; 2 allowed skips: "), "{n}");
        for wild in ["web_app::", "web_app::*", "*", "web_app::a_*"] {
            assert!(matches!(judged(LOG, wild), Outcome::Fail(_)), "{wild} allowed a skip");
        }
    }

    /// A failure stays the failure it was; a skip line said twice is one row; a line indented — a child's own report,
    /// `  SKIP   <build> <why>` — or without `: ` is no row's skip.
    #[test]
    fn only_a_rows_own_skip_line_is_read() {
        let failed = skips_judged((Outcome::Fail(String::from("see the log")), LOG.to_owned()), &[]);
        assert!(matches!(failed.0, Outcome::Fail(ref w) if w == "see the log"));
        let twice = format!("{LOG}SKIP web_app::a_row: Node is not installed\n");
        let Outcome::Fail(why) = judged(&twice, "web_app::the_legs") else {
            panic!("a row skipped passed")
        };
        assert!(why.starts_with("1 skip the run does not allow"), "{why}");
        let children = "  SKIP   cd34-0200  installer absent\nSKIP   cd34-0300: a padded name\nSKIP no colon here\n";
        assert!(matches!(judged(children, ""), Outcome::Pass));
    }

    /// The names are separated by commas, spaces or both; none is no name.
    #[test]
    fn the_allowed_names_are_split_on_commas_and_spaces() {
        assert_eq!(allowed_in(" a::b,c::d  e::f\n"), ["a::b", "c::d", "e::f"]);
        assert!(allowed_in(" , ").is_empty());
    }
}

/// The record and `--resume`, `--from` and `--only` over a stub tier of three steps, `a`, `b` and `c`.
#[cfg(test)]
mod resume_tests {
    use std::cell::{Cell, RefCell};
    use std::path::Path;
    use std::time::Instant;

    use ngfxe_testkit::scratch::TempDir;

    use super::{Outcome, RunRecord, Runner, Select};
    use crate::gate::validate::record::{self, Inputs, Key};
    use crate::gate::validate::steps::STEPS;

    /// The inputs of a run of the stub tier, `NGFXE_REGISTRY_KEY` among its variables.
    fn inputs() -> Inputs {
        let mut i = record::tests::inputs();
        i.env.push((
            String::from(crate::util::env::REGISTRY_KEY),
            String::from("s3cr3t-value"),
        ));
        i.env.sort();
        i
    }

    /// What a run of the stub tier did.
    struct Ran {
        /// The steps it ran, in order.
        ran: Vec<String>,
        /// The steps it took from the record.
        from_record: Vec<String>,
        /// Each step's outcome, in order: `pass`, `noted: …`, `fail`, `skip`.
        outcomes: Vec<String>,
        /// What `--resume` said.
        said: Option<String>,
        /// The steps the selection left out.
        left_out: usize,
    }

    /// A run of `steps` of the stub tier `tier` over `root` under the key of `i`, each step ending as `end` says;
    /// `complete`, its record written a last time, complete (else the run was cut after them). Its clock goes 1,000 s
    /// on at every reading, so no pass ends within the window of the record's last write.
    fn run(
        root: &Path,
        tier: &str,
        i: &Inputs,
        (select, resume): (Select, bool),
        (steps, complete): (&[&str], bool),
        end: impl Fn(&str) -> Outcome,
    ) -> Ran {
        let t = Cell::new(1_000_000_u64);
        let mut r = Runner::on_clock(root, move || {
            t.set(t.get() + 1_000);
            Some(t.get())
        });
        r.select = select;
        let said = r.begin(
            RunRecord {
                tier: tier.to_owned(),
                key: Ok(Key::of(i)),
                started: String::from("2026-11-15T18:00:00Z"),
                t0: Instant::now(),
            },
            resume,
        );
        let ran = RefCell::new(Vec::new());
        for k in steps {
            r.run(k, &format!("step {k}"), |_| {
                ran.borrow_mut().push((*k).to_owned());
                (end(k), String::new())
            });
        }
        if complete {
            r.write_steps(1.0);
        }
        Ran {
            ran: ran.into_inner(),
            from_record: r
                .steps
                .iter()
                .filter(|s| s.from_record)
                .map(|s| s.key.clone())
                .collect(),
            outcomes: r
                .steps
                .iter()
                .map(|s| match &s.outcome {
                    Outcome::Pass => String::from("pass"),
                    Outcome::Noted(n) => format!("noted: {n}"),
                    Outcome::Fail(_) => String::from("fail"),
                    Outcome::Skip(_) | Outcome::Off(_) | Outcome::NotDue(_) => String::from("skip"),
                })
                .collect(),
            said,
            left_out: r.left_out,
        }
    }

    const ALL: (&[&str], bool) = (&["a", "b", "c"], true);

    fn pass(_: &str) -> Outcome {
        Outcome::Pass
    }

    fn record_text(root: &Path) -> String {
        std::fs::read_to_string(record::path(root)).unwrap()
    }

    fn record_json(root: &Path) -> serde_json::Value {
        serde_json::from_str(&record_text(root)).unwrap()
    }

    /// A run cut after two passes (`b`'s noted), resumed: `a` and `b` are taken from the record — not run, their
    /// outcomes as recorded, `from_record` in the record — and only `c` runs. Without `--resume` every step runs. The
    /// record holds the run key, never a variable's value.
    #[test]
    fn a_recorded_pass_is_taken_under_resume() {
        let scratch = TempDir::new("xtask-resume-taken").unwrap();
        let root = scratch.path();
        let i = inputs();
        let noted = |k: &str| {
            if k == "b" {
                Outcome::Noted(String::from("2 trial(s) passed, 0 skipped"))
            } else {
                Outcome::Pass
            }
        };
        let cut = run(root, "stub", &i, (Select::All, false), (&["a", "b"], false), noted);
        assert_eq!(cut.ran, ["a", "b"]);
        assert_eq!(record_json(root)["complete"], false);
        let resumed = run(root, "stub", &i, (Select::All, true), ALL, pass);
        assert_eq!(resumed.ran, ["c"], "{:?}", resumed.said);
        assert_eq!(resumed.from_record, ["a", "b"]);
        assert_eq!(
            resumed.outcomes,
            ["pass", "noted: 2 trial(s) passed, 0 skipped", "pass"]
        );
        let said = resumed.said.unwrap_or_default();
        assert!(
            said.starts_with(
                "validate: --resume: the record of the run started 2026-11-15T18:00:00Z (cut after 2 steps) holds 2 \
                 passes under this run's key"
            ),
            "{said}"
        );
        let doc = record_json(root);
        let flags: Vec<(&str, bool)> = doc["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| (s["key"].as_str().unwrap(), s["from_record"].as_bool().unwrap()))
            .collect();
        assert_eq!(flags, [("a", true), ("b", true), ("c", false)]);
        assert_eq!(doc["run_key"], Key::of(&i).key);
        assert!(!record_text(root).contains("s3cr3t"), "a variable's value was written");
        let again = run(root, "stub", &i, (Select::All, false), ALL, pass);
        assert_eq!(again.ran, ["a", "b", "c"], "without --resume every step runs");
        assert!(again.said.is_none());
    }

    /// Each tier's steps (the default tier also per family), run as passes on the stub clock under a fixed run key,
    /// write a `steps.json` whose SHA-256 is pinned in `WANT`; a run resumed over it takes every step from the record,
    /// and its record's SHA-256 is pinned too. A step's key or name changes the digests.
    #[test]
    fn a_tiers_record_and_its_resume_are_the_walks() {
        // each: the tier, its family (`-`: every family), its steps, the record's digest, the resumed record's
        const WANT: [&str; 7] = [
            "fast/- 95 40e8e0d454fd06d8684017f757b90610cdac0d8a927931a5a329017ed479110e 3f3e4dad187fc78a1a213c940754bd354415d701aebf7b06478dc743e5e9d27f",
            "default/- 136 9cfb1500cc821f62c59f6c6585f2a61468368f930a4992cd11f1b51e13082f4b 5233478635eb968d7cfb77456a2b585c4c00a8d3b5076cabf7710fff1b3dbe0d",
            "default/upp 134 d6558e74cd9e3a25edd8e8498ae48cdc657dce6cac25d6d7c4211eda9cf7c2c8 24148cf8542feb973d45f2815e8ba402ebc4ae28f7c964ffab371b75ce09eeea",
            "default/tiku 113 256cea5c82a62dd650bf9cd786dc4e142ee99269bf1abc723d08f72b27d68e86 525f1370e1425c757ab45555f6357d4e6f3c4baadeac87ec34cf654a5a3f8b33",
            "long/- 172 9cd39e124a07eaee0c5fd5b3383eed4fb3e6669aa19ebe4ec2a8e5a68ac5ca0d a7f1932255fe164d4aa64660a40bb43044b743a2bc719d9897237f63fb7e73a9",
            "archive/- 1 5fe67ef4af434c384ac254bdceac5c218da06df802cd0c4be4aa7f1647129204 6df3c312346d5470dfd623e1693102d0d10ebf00cb3f8757fdbc203590f8ae14",
            "parity/- 1 4b4b71cb35a034aa5afb8f040c64a86cb1572950c0bc052a5a13843f3291b1e7 85984d30ee2baa6cedb0a218d0022cf1004f5ed10d8323c89e2d5e4fba87bea0",
        ];
        let i = inputs();
        let digest = |root: &Path| {
            let mut doc = record_json(root);
            for s in doc["steps"].as_array_mut().unwrap() {
                s["wall_s"] = serde_json::json!(0.0);
            }
            let text = serde_json::to_string_pretty(&doc).unwrap();
            ngfxe_digest::Hex(&ngfxe_digest::sha256(text.as_bytes())).to_string()
        };
        let repo = crate::util::tree::repo_root();
        let mut got = Vec::new();
        for (tier, family) in [
            ("fast", None),
            ("default", None),
            ("default", Some("upp")),
            ("default", Some("tiku")),
            ("long", None),
            ("archive", None),
            ("parity", None),
        ] {
            let scratch = TempDir::new("xtask-tier-record").unwrap();
            let root = scratch.path();
            let keys = super::super::tier_keys(&repo, tier, family).unwrap();
            let named: Vec<(String, String)> = keys
                .iter()
                .map(|k| {
                    let row = STEPS.iter().find(|r| r.key == k).expect("a row");
                    (k.clone(), row.name())
                })
                .collect();
            let record = |resume: bool| {
                let t = Cell::new(1_000_000_u64);
                let mut r = Runner::on_clock(root, move || {
                    t.set(t.get() + 1_000);
                    Some(t.get())
                });
                r.family = family.map(str::to_owned);
                r.begin(
                    RunRecord {
                        tier: tier.to_owned(),
                        key: Ok(Key::of(&i)),
                        started: String::from("2026-11-15T18:00:00Z"),
                        t0: Instant::now(),
                    },
                    resume,
                );
                for (k, n) in &named {
                    r.run(k, n, |_| (Outcome::Pass, String::new()));
                }
                r.write_steps(1.0);
                assert!(
                    !resume || r.steps.iter().all(|s| s.from_record),
                    "{tier}: a step not taken from the record"
                );
                digest(root)
            };
            let (ran, resumed) = (record(false), record(true));
            got.push(format!(
                "{tier}/{} {} {ran} {resumed}",
                family.unwrap_or("-"),
                keys.len()
            ));
        }
        assert_eq!(got, WANT, "the records' digests: {got:#?}");
    }

    /// An input of the key changed: what changes, how, and what the line says of it.
    type Change = (&'static str, fn(&mut Inputs), &'static str);

    /// The record's passes are taken under the same key; the same record under a key whose HEAD, tree's changes,
    /// base, tier, a variable (changed or added) or this program's build differs is taken from nowhere: every step
    /// runs, the line saying why.
    #[test]
    fn the_same_pass_reruns_when_an_input_differs() {
        let scratch = TempDir::new("xtask-resume-key").unwrap();
        let root = scratch.path();
        let i = inputs();
        run(root, "stub", &i, (Select::All, false), ALL, pass);
        let text = record_text(root);
        let same = run(root, "stub", &i, (Select::All, true), ALL, pass);
        assert!(same.ran.is_empty(), "the same key: every pass taken ({:?})", same.said);
        let changed: [Change; 7] = [
            (
                "HEAD",
                |i| i.head = "4".repeat(40),
                "HEAD is 444444444444, the record's 111111111111",
            ),
            (
                "the diff hash",
                |i| i.diff_hash = "5".repeat(64),
                "the tree's changes are not the record's",
            ),
            ("the base", |i| i.base = None, "its run key is another"),
            (
                "one variable",
                |i| i.env[0].1 = String::from("v1.0"),
                "its run key is another",
            ),
            (
                "a variable added",
                |i| {
                    i.env
                        .push((String::from(crate::util::env::ALLOW_SKIPS), String::from("a::b")))
                },
                "its run key is another",
            ),
            (
                "this program's build",
                |i| i.build = String::from("2 bytes"),
                "its run key is another",
            ),
            (
                "the tier",
                |i| i.tier = String::from("other"),
                "it is tier `stub`'s, not `other`'s",
            ),
        ];
        for (what, change, why) in changed {
            std::fs::write(record::path(root), &text).unwrap();
            let mut j = i.clone();
            change(&mut j);
            let tier = j.tier.clone();
            let r = run(root, &tier, &j, (Select::All, true), ALL, pass);
            assert_eq!(r.ran, ["a", "b", "c"], "{what}: a pass taken");
            let said = r.said.unwrap_or_default();
            assert!(
                said.starts_with("validate: --resume: nothing taken from the record: ") && said.contains(why),
                "{what}: {said}"
            );
        }
    }

    /// A recorded failure and a recorded skip run again; the pass beside them is taken.
    #[test]
    fn a_recorded_failure_or_skip_reruns() {
        let scratch = TempDir::new("xtask-resume-fail").unwrap();
        let root = scratch.path();
        let i = inputs();
        let ends = |k: &str| match k {
            "a" => Outcome::Pass,
            "b" => Outcome::Fail(String::from("see the log")),
            _ => Outcome::Skip(String::from("no die")),
        };
        run(root, "stub", &i, (Select::All, false), ALL, ends);
        let r = run(root, "stub", &i, (Select::All, true), ALL, pass);
        assert_eq!(r.ran, ["b", "c"], "{:?}", r.said);
        assert_eq!(r.from_record, ["a"]);
        // now all three passed: a resume takes all three
        assert!(run(root, "stub", &i, (Select::All, true), ALL, pass).ran.is_empty());
    }

    /// `--from b` runs `b` and `c`, `--only a,c` runs `a` and `c`: no other step is run, recorded or counted, and the
    /// record says the selection.
    #[test]
    fn from_and_only_choose_exactly_their_steps() {
        let scratch = TempDir::new("xtask-resume-select").unwrap();
        let root = scratch.path();
        let i = inputs();
        let from = run(root, "stub", &i, (Select::From(String::from("b")), false), ALL, pass);
        assert_eq!(
            (from.ran, from.left_out),
            (vec![String::from("b"), String::from("c")], 1)
        );
        let doc = record_json(root);
        assert_eq!(doc["selection"], serde_json::json!({ "from": "b" }));
        assert_eq!(doc["steps"].as_array().map(Vec::len), Some(2));
        let only = run(
            root,
            "stub",
            &i,
            (Select::Only(vec![String::from("a"), String::from("c")]), false),
            ALL,
            pass,
        );
        assert_eq!(
            (only.ran, only.left_out),
            (vec![String::from("a"), String::from("c")], 1)
        );
        assert_eq!(
            record_json(root)["selection"],
            serde_json::json!({ "only": ["a", "c"] })
        );
        // the selection and the record together: `--from b --resume` over the record of `--only a,c` takes `c`
        let both = run(root, "stub", &i, (Select::From(String::from("b")), true), ALL, pass);
        assert_eq!(
            (both.ran, both.from_record),
            (vec![String::from("b")], vec![String::from("c")])
        );
    }

    /// A record cut mid-write (a prefix of a whole one), an empty one, a zero-filled one and one of schema `/1` are no
    /// record: nothing is taken, the line says why. The whole one is taken.
    #[test]
    fn a_cut_record_is_no_record() {
        let scratch = TempDir::new("xtask-resume-cut").unwrap();
        let root = scratch.path();
        let i = inputs();
        run(root, "stub", &i, (Select::All, false), ALL, pass);
        let text = record_text(root);
        let whole = run(root, "stub", &i, (Select::All, true), ALL, pass);
        assert!(
            whole.ran.is_empty(),
            "the whole record: every pass taken ({:?})",
            whole.said
        );
        let half = text.len() / 2;
        let schema1 = text.replace(record::SCHEMA, "ngfxe.validate.steps/1");
        for (what, bytes, why) in [
            (
                "cut mid-write",
                text.as_bytes()[..half].to_vec(),
                "it is not a whole record",
            ),
            ("empty", Vec::new(), "it is not a whole record"),
            ("zero-filled", vec![0; text.len()], "it is not a whole record"),
            (
                "schema /1",
                schema1.into_bytes(),
                "its schema is `ngfxe.validate.steps/1`",
            ),
        ] {
            std::fs::write(record::path(root), bytes).unwrap();
            let r = run(root, "stub", &i, (Select::All, true), ALL, pass);
            assert_eq!(r.ran, ["a", "b", "c"], "{what}: a pass taken");
            let said = r.said.unwrap_or_default();
            assert!(said.contains(why), "{what}: {said}");
        }
    }

    /// The record is whole after each step: while the third runs it is the first two's (the run not complete), written
    /// through its temporary sibling, none left beside it; the run's end writes it complete.
    #[test]
    fn the_record_is_whole_after_each_step() {
        let scratch = TempDir::new("xtask-resume-whole").unwrap();
        let root = scratch.path();
        let seen = RefCell::new(None);
        let i = inputs();
        let mut r = Runner::on_clock(root, || Some(1));
        r.begin(
            RunRecord {
                tier: String::from("stub"),
                key: Ok(Key::of(&i)),
                started: String::from("2026-11-15T18:00:00Z"),
                t0: Instant::now(),
            },
            false,
        );
        r.run("a", "step a", |_| (Outcome::Pass, String::new()));
        r.run("b", "step b", |_| (Outcome::Fail(String::from("see")), String::new()));
        r.run("c", "step c", |root| {
            let doc: serde_json::Value = serde_json::from_str(&record_text(root)).unwrap();
            let keys: Vec<String> = doc["steps"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s["key"].as_str().unwrap().to_owned())
                .collect();
            let tmp = record::path(root).with_file_name("steps.json.tmp");
            *seen.borrow_mut() = Some((keys, doc["complete"].clone(), tmp.exists()));
            (Outcome::Pass, String::new())
        });
        assert_eq!(
            seen.into_inner(),
            Some((
                vec![String::from("a"), String::from("b")],
                serde_json::json!(false),
                false
            ))
        );
        r.write_steps(2.0);
        let doc = record_json(root);
        assert_eq!(doc["complete"], true);
        assert_eq!(doc["steps"].as_array().map(Vec::len), Some(3));
        assert_eq!(doc["schema"], record::SCHEMA);
        assert!(!record::path(root).with_file_name("steps.json.tmp").exists());
    }
}
