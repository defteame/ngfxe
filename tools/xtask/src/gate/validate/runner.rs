// SPDX-License-Identifier: MPL-2.0

//! The gate's runner: a step's outcome; the runner that runs, prints and times a tier's steps or lists them (with the
//! selection, `--resume` and the record written after each step, [`super::record`]); and the kinds of step the tiers
//! share: a command with its log, a check's report, `cargo nextest`, a libtest-mimic binary's summary, the scenario
//! tiers.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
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
    /// (`gui-path`), or the Android app's steps on a machine without its tools: skipped with why, whatever the
    /// profile.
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
    /// The tests it ran, where its output says them ([`tests_counted`]).
    pub(super) tests: Option<u64>,
    /// The row's last count, where this one fell below it under the same conditions ([`record::Count`]).
    pub(super) fell_from: Option<u64>,
}

/// A row that ran fewer tests than its last count: its key, the tests now and then, and HEAD then.
pub(super) struct Fewer {
    pub(super) key: String,
    pub(super) now: u64,
    pub(super) then: u64,
    pub(super) head: String,
}

/// How many tests a step's output says ran: nextest's summaries (`Summary [ 48.971s] 1808 tests run: …`, the tests
/// run, of a cut run those it ran), summed; else every libtest and libtest-mimic result line's passed, failed and
/// ignored tests (the tests its filters chose: an ignored one is a trial without its input, or one no switch turned
/// on), summed over the programs the step ran. `None` where it says neither: a check, a build, a run cut before its
/// first summary.
pub(super) fn tests_counted(text: &str) -> Option<u64> {
    let run: Vec<u64> = text
        .lines()
        .filter_map(nextest_summary)
        .filter_map(|s| {
            let (n, _) = s.split_once(" test")?;
            n.split('/').next()?.trim().parse().ok()
        })
        .collect();
    if !run.is_empty() {
        return Some(run.iter().sum());
    }
    let mut any = false;
    let mut n = 0_u64;
    for c in text.lines().filter_map(libtest_counts) {
        any = true;
        n += u64::from(c.passed.unwrap_or(0)) + u64::from(c.failed.unwrap_or(0)) + u64::from(c.ignored.unwrap_or(0));
    }
    any.then_some(n)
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

/// The machine's heavy-gate slot as a default or long run takes it (`crate::util::slot`): lazily, before the first row
/// of the walk that is not the fast tier's and runs (none taken from the record, none not due), so its fast rows never
/// wait in line; then held to the run's end. A run whose rows are all the fast tier's never takes it.
pub(super) struct LazySlot<'a> {
    /// Takes the slot, waiting in line.
    take: Box<dyn FnMut() -> Result<crate::util::slot::Taken> + 'a>,
    /// The slot, once taken, and since when.
    held: Option<(crate::util::slot::Taken, Instant)>,
}

impl<'a> LazySlot<'a> {
    /// The slot `take` takes, not taken yet.
    pub(super) fn new(take: impl FnMut() -> Result<crate::util::slot::Taken> + 'a) -> LazySlot<'a> {
        LazySlot {
            take: Box::new(take),
            held: None,
        }
    }
}

/// HEAD and the hash of the tree's changes as they are now (`record::tree`'s).
pub(super) type TreeNow<'a> = Box<dyn Fn() -> Result<(String, String)> + 'a>;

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
    c.args(with_timings(args)).envs(envs.iter().copied()).current_dir(root);
    for v in remove {
        c.env_remove(v);
    }
    command_step(root, name, CARGO, c)
}

/// The cargo subcommands that build, after which `--timings` goes: cargo's report of the build, unit by unit, as html
/// (`cargo-timings/` in the target directory, which the runner moves beside the row's log: [`Runner::timings`]).
const TIMED: [&str; 7] = ["check", "clippy", "build", "test", "doc", "run", "rustc"];

/// `args`, a cargo command line, with `--timings` after its subcommand where it builds ([`TIMED`], and `nextest run`);
/// as it is otherwise (`deny`, `metadata`) or where it has the flag.
pub(super) fn with_timings(args: &[String]) -> Vec<String> {
    let at = match args {
        _ if args.iter().any(|a| a == "--timings") => None,
        [n, r, ..] if n == "nextest" && r == "run" => Some(2),
        [c, ..] if TIMED.contains(&c.as_str()) => Some(1),
        _ => None,
    };
    let mut out = args.to_vec();
    if let Some(at) = at {
        out.insert(at, String::from("--timings"));
    }
    out
}

/// The build reports cargo has written in `dir` (`cargo-timing-<time>-<hash>.html`), by name (their time's order).
fn reports_in(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("cargo-timing-") && n.ends_with(".html"))
        .collect()
}

/// The reports cargo wrote in `dir` while the step `key` ran (those not in `before`) moved into `into`, in the order
/// written: `<key>-timings.html`, then `<key>-timings-2.html`, …, in place of the step's reports of its run before. A
/// report that cannot be moved is left where it is. The names moved to.
fn keep_timings(dir: &Path, before: &BTreeSet<String>, into: &Path, key: &str) -> Vec<String> {
    let made: Vec<String> = reports_in(dir).difference(before).cloned().collect();
    if made.is_empty() {
        return Vec::new();
    }
    let _ = std::fs::create_dir_all(into);
    let stem = format!("{key}-timings");
    let old = |n: &str| {
        n.strip_prefix(stem.as_str())
            .and_then(|r| r.strip_suffix(".html"))
            .is_some_and(|r| {
                r.is_empty()
                    || r.strip_prefix('-')
                        .is_some_and(|d| d.chars().all(|c| c.is_ascii_digit()))
            })
    };
    for e in std::fs::read_dir(into).into_iter().flatten().flatten() {
        if old(&e.file_name().to_string_lossy()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let mut moved = Vec::new();
    for (i, name) in made.iter().enumerate() {
        let to = if i == 0 {
            format!("{stem}.html")
        } else {
            format!("{stem}-{}.html", i + 1)
        };
        let (from, dest) = (dir.join(name), into.join(&to));
        let done = std::fs::rename(&from, &dest).is_ok()
            || (std::fs::copy(&from, &dest).is_ok() && std::fs::remove_file(&from).is_ok());
        if done {
            moved.push(to);
        }
    }
    moved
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
    /// Whether the firmware profile is on (a count's condition, [`record::Count`]).
    pub(super) strict: bool,
    /// The rows' last counts of tests, by key (`counts.json`, read when the run begins; [`record::Count`]).
    counts: BTreeMap<String, record::Count>,
    /// What the step running now counts its tests under ([`record::Count::under`]).
    under: String,
    /// The rows that ran fewer tests than their last counts, in order.
    pub(super) fewer: Vec<Fewer>,
    /// Where cargo writes its build reports (`--timings`: [`with_timings`]), the target directory's `cargo-timings/`:
    /// each step's reports moved beside its log ([`keep_timings`]); `None`, left there.
    pub(super) timings: Option<PathBuf>,
    /// The heavy-gate slot, where the run takes one (the default and long tiers): taken lazily ([`LazySlot`]).
    pub(super) slot: Option<LazySlot<'a>>,
    /// The tree as it is now, to hold it to the run key's when the slot is taken and at the run's end
    /// ([`Self::tree_moved`]); `None`: not held (a listing, a test's run of stubs).
    pub(super) tree: Option<TreeNow<'a>>,
    /// Why the run stopped before the end of its rows (the slot could not be taken, or the tree changed while the run
    /// waited for it), and the rows it then left unrun.
    pub(super) stopped: Option<String>,
    pub(super) not_run: usize,
    /// Why the tree is not the run key's (it changed during the run): the run's passes vouch for no one tree, and its
    /// record is never resumed.
    pub(super) moved: Option<String>,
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
            strict: false,
            counts: BTreeMap::new(),
            under: String::new(),
            fewer: Vec::new(),
            timings: None,
            slot: None,
            tree: None,
            stopped: None,
            not_run: 0,
            moved: None,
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
        self.counts = std::fs::read_to_string(record::counts_path(self.root))
            .map(|t| record::read_counts(&t))
            .unwrap_or_default();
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
                self.step(row.key, &row.name(), false, |_| (Outcome::NotDue(why), String::new()));
                return;
            }
        }
        let builds = if row.per_build { self.builds.clone() } else { None };
        self.under = format!(
            "builds {}; firmware profile {}",
            builds.as_deref().unwrap_or("all"),
            if self.strict { "on" } else { "off" }
        );
        let heavy = row.tier != super::steps::In::Fast;
        self.step(row.key, &row.name(), heavy, |root| {
            super::tiers::run_row(root, row, builds.as_deref())
        });
    }

    /// [`Self::step`], where the selection chooses the step `key`: a step that is no row of the table (the tests').
    #[cfg(test)]
    pub(super) fn run(&mut self, key: &str, name: &str, f: impl FnOnce(&Path) -> (Outcome, String)) {
        if self.chosen(key) {
            self.step(key, name, false, f);
        }
    }

    /// [`Self::run`] for a step past the fast tier's, which takes the slot first (the tests').
    #[cfg(test)]
    pub(super) fn run_heavy(&mut self, key: &str, name: &str, f: impl FnOnce(&Path) -> (Outcome, String)) {
        if self.chosen(key) {
            self.step(key, name, true, f);
        }
    }

    /// Runs `f` as the step `name` (its key `key`), timed — wall-clock, the CPU time of this program and what it
    /// starts, the host's busy share ([`Clock`]) —, then writes the record; or takes its pass from the record
    /// (`--resume`), saying so; or, listing, prints its name and key.
    fn step(&mut self, key: &str, name: &str, heavy: bool, f: impl FnOnce(&Path) -> (Outcome, String)) {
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
                tests: None,
                fell_from: None,
            });
            return;
        }
        if self.stopped.is_some() {
            self.not_run += 1;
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
                tests: k.tests,
                fell_from: None,
            });
            self.save(false, None);
            return;
        }
        if heavy && !self.slot_taken(key) {
            self.not_run += 1;
            return;
        }
        let before = self.clock.as_ref().map(Clock::read).unwrap_or_default();
        let reports = self.timings.as_deref().map(reports_in);
        let t = Instant::now();
        let (outcome, output) = f(self.root);
        let secs = t.elapsed().as_secs_f64();
        if let (Some(dir), Some(reports)) = (&self.timings, &reports) {
            keep_timings(dir, reports, &validate_dir(self.root), key);
        }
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
        let tests = tests_counted(&output);
        let fell_from = tests.and_then(|n| self.counted(key, name, n));
        self.steps.push(StepResult {
            key: key.to_owned(),
            name: name.to_owned(),
            outcome,
            secs,
            cpu,
            load,
            from_record: false,
            ended,
            tests,
            fell_from,
        });
        self.save(false, None);
    }

    /// The step `key` (its name `name`) ran `n` tests: against its last count under the same conditions, a fall said
    /// loudly and kept for the run's end; then its count kept as its last (`counts.json`, written now, so a cut run
    /// keeps the counts it made). The last count, where this one fell below it.
    fn counted(&mut self, key: &str, name: &str, n: u64) -> Option<u64> {
        let head = self
            .record
            .as_ref()
            .and_then(|r| r.key.as_ref().ok())
            .map(|k| k.head.clone())
            .unwrap_or_default();
        let last = self
            .counts
            .get(key)
            .filter(|c| c.under == self.under && n < c.tests)
            .cloned();
        if let Some(c) = &last {
            let at: String = c.head.chars().take(12).collect();
            println!(
                "  FEWER   {name}: {n} {} where its last count was {} (HEAD {at}): a test removed, or no longer \
                 selected",
                if n == 1 { "test ran" } else { "tests ran" },
                c.tests
            );
            self.fewer.push(Fewer {
                key: key.to_owned(),
                now: n,
                then: c.tests,
                head: c.head.clone(),
            });
        }
        self.counts.insert(
            key.to_owned(),
            record::Count {
                tests: n,
                under: self.under.clone(),
                head,
            },
        );
        if self.record.is_some() {
            let path = record::counts_path(self.root);
            if let Err(e) = record::write(&path, &record::counts_doc(&self.counts))
                && !self.unwritten.replace(true)
            {
                println!(
                    "validate: {} could not be written ({e}); the run goes on",
                    path.display()
                );
            }
        }
        last.map(|c| c.tests)
    }

    /// The heavy-gate slot taken before the row `key` runs, where the run takes one and holds none yet: in line, then
    /// the tree held to the run key's — it may have moved during the fast rows or the wait, and the heavy rows would
    /// run on a tree the key does not name. False, the run stopped and the slot let go, where it cannot be taken or the
    /// tree moved.
    fn slot_taken(&mut self, key: &str) -> bool {
        let Some(slot) = self.slot.as_mut() else {
            return true;
        };
        if slot.held.is_some() {
            return true;
        }
        let taken = match (slot.take)() {
            Ok(t) => t,
            Err(e) => {
                self.stop(format!("the heavy-gate slot could not be taken ({e:#})"));
                return false;
            }
        };
        match &taken {
            crate::util::slot::Taken::Held { .. } => {
                println!("validate: slot: taken before `{key}`, the run's first row past the fast tier's")
            }
            crate::util::slot::Taken::Within(h) => println!(
                "validate: slot: within the heavy-gate slot its caller holds ({})",
                h.said(ngfxe_host::clock::unix_now().unwrap_or(0))
            ),
        }
        slot.held = Some((taken, Instant::now()));
        if let Some(why) = self.tree_moved() {
            self.moved = Some(format!("when the slot was taken: {why}"));
            self.stop(format!(
                "the tree changed while the run waited for the heavy-gate slot ({why}): its heavier rows would run on \
                 a tree its key does not name; run it again"
            ));
            return false;
        }
        true
    }

    /// Stops the run before its next row (each left unrun, counted), saying why; the slot let go.
    fn stop(&mut self, why: String) {
        println!("validate: STOPPED: {why}");
        self.stopped = Some(why);
        self.let_slot_go();
    }

    /// Lets the slot go where the run holds it, saying how long it held it.
    pub(super) fn let_slot_go(&mut self) {
        if let Some((taken, since)) = self.slot.as_mut().and_then(|s| s.held.take()) {
            if matches!(taken, crate::util::slot::Taken::Held { .. }) {
                println!("validate: slot: let go after {:.0} s", since.elapsed().as_secs_f64());
            }
            drop(taken);
        }
    }

    /// Why the tree is not this run's key's now — HEAD, or its changes, moved — or `None`: the same, or nothing to tell
    /// by (no reader, no key, or the tree unread now, which is said).
    pub(super) fn tree_moved(&self) -> Option<String> {
        let now = self.tree.as_ref()?;
        let key = self.record.as_ref()?.key.as_ref().ok()?;
        let short = |s: &str| s.chars().take(12).collect::<String>();
        match now() {
            Err(e) => {
                println!("validate: the tree could not be read again ({e:#}): whether it changed is not known");
                None
            }
            Ok((head, _)) if head != key.head => {
                Some(format!("HEAD is {}, the run's {}", short(&head), short(&key.head)))
            }
            Ok((_, diff)) if diff != key.diff_hash => Some(String::from("its changes are not the run's")),
            Ok(_) => None,
        }
    }

    /// The record of `run` as it stands (`complete`: the run ran to its end; `wall`: its wall-clock; `written`: now):
    /// per step its key, name, outcome, wall-clock, CPU seconds (this program and its children) and the host's busy
    /// share (0 to 1, `null` without the clock), its run key, its end, whether it came from the record and the tests it
    /// ran (with the last count it fell from); with the tier, family, builds, run key, the selection and the run's
    /// totals (of the steps it ran).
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
                    "tests": s.tests, "tests_fell_from": s.fell_from,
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
            "stopped": self.stopped,
            "tree_moved": self.moved,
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
/// summary as the step's note; every trial ignored (their inputs absent) a skip with the reasons, and none offered at
/// all a skip too: a row that ran nothing has proved nothing.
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
                (Some(0), _) => (Outcome::Skip(String::from("no trial was offered")), text),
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

/// The loud skip a line says: a test without its input prints `SKIP <test>: <why>` (`ngfxe_testkit::trial::skip`) and
/// libtest reports it `ok`. A line indented (a child's own report) is not a row's skip.
fn loud_skip(line: &str) -> Option<RowSkip<'_>> {
    let said = line.strip_prefix("SKIP ")?;
    if said.starts_with(char::is_whitespace) {
        return None;
    }
    said.split_once(": ")
}

/// The trial a line of libtest-mimic's says it ignored for want of its input (`ngfxe_testkit::trial::absent`):
/// `test [<kind>] <name> [absent: <why>] ... ignored`.
fn absent_trial(line: &str) -> Option<RowSkip<'_>> {
    let said = line.strip_prefix("test ")?.strip_suffix("... ignored")?;
    let (name, why) = said.split_once(" [absent: ")?;
    Some((name.trim(), why.trim_end().strip_suffix(']')?))
}

/// The build, or the scenario on a build, a line of `ngfxe scenario run`'s says it left out: `  SKIP <build>: <why>`.
fn scenario_skip(line: &str) -> Option<RowSkip<'_>> {
    line.strip_prefix("  SKIP ")?.split_once(": ")
}

/// An end-to-end suite's outcome with its loud skips judged ([`loud_skip`]): a pass with a skip `allowed`
/// ([`allowed_skips`]) does not name fails, naming each (`1 skip the run does not allow (NGFXE_ALLOW_SKIPS): <test>
/// (<why>)`), and one whose skips are all allowed passes, naming them (`1 allowed skip: <test> (<why>)`). A failure
/// stays one.
pub(super) fn skips_judged(res: (Outcome, String), allowed: &[String]) -> (Outcome, String) {
    let what = format!("skip{{s}} the run does not allow ({ALLOW_SKIPS})");
    judged(res, allowed, loud_skip, &what, Outcome::Fail)
}

/// Any other row's outcome with the tests it left out counted: a pass that left out one the run does not allow
/// ([`allowed_skips`]) is a skip, which the run's last line counts, naming each (`2 tests left out: <test> (<why>); …`).
/// Its loud skips ([`loud_skip`]), and where `absent` the trials ignored for want of their input ([`absent_trial`]): a
/// row whose summary does not say them itself, as [`mimic_outcome`] does.
pub(super) fn left_out_counted(res: (Outcome, String), allowed: &[String], absent: bool) -> (Outcome, String) {
    let skip: fn(&str) -> Option<RowSkip<'_>> = if absent {
        |line| loud_skip(line).or_else(|| absent_trial(line))
    } else {
        loud_skip
    };
    judged(res, allowed, skip, "test{s} left out", Outcome::Skip)
}

/// A pass whose output says skips (`skip`: the one a line says): `left` of those `allowed` does not name, said as
/// `what`, else a pass that names them.
fn judged(
    res: (Outcome, String),
    allowed: &[String],
    skip: fn(&str) -> Option<RowSkip<'_>>,
    what: &str,
    left: fn(String) -> Outcome,
) -> (Outcome, String) {
    let (outcome, text) = res;
    let note = match &outcome {
        Outcome::Pass => None,
        Outcome::Noted(n) => Some(n.clone()),
        _ => return (outcome, text),
    };
    // each row once, in the order said
    let mut skips: Vec<RowSkip<'_>> = Vec::new();
    for (test, why) in text.lines().filter_map(skip) {
        if !skips.iter().any(|(t, _)| *t == test) {
            skips.push((test, why));
        }
    }
    let (ok, not): (Vec<&RowSkip<'_>>, Vec<&RowSkip<'_>>) = skips.iter().partition(|(t, _)| allows(allowed, t));
    let allowed_said = (!ok.is_empty()).then(|| skips_said("allowed skip{s}", &ok));
    if !not.is_empty() {
        let mut why = skips_said(what, &not);
        if let Some(a) = allowed_said {
            why = format!("{why}; {a}");
        }
        return (left(why), text);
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
/// had) a skip, and so is a pass that left a build or a scenario out ([`scenarios_counted`]).
pub(super) fn scenario_step(root: &Path, log: &str, args: &[&str]) -> (Outcome, String) {
    scenarios_counted(scenario_run(root, log, &[], args), &allowed_skips())
}

/// [`scenario_step`] over `family`'s own scenarios (`tests/scenarios/<family>/`), by the command line with that feature:
/// a family in no default bundle.
pub(super) fn family_scenario_step(root: &Path, log: &str, family: &str, args: &[&str]) -> (Outcome, String) {
    let defs = root.join("tests").join("scenarios").join(family).display().to_string();
    let mut a = vec!["--defs", defs.as_str()];
    a.extend(args);
    scenarios_counted(scenario_run(root, log, &["--features", family], &a), &allowed_skips())
}

/// A scenario tier's outcome with the builds and scenarios it left out counted, as [`left_out_counted`] counts a row's
/// tests; its summary's counts are of those it ran.
fn scenarios_counted(res: (Outcome, String), allowed: &[String]) -> (Outcome, String) {
    let ran = match &res.0 {
        Outcome::Noted(n) => format!("; {n}"),
        _ => String::new(),
    };
    match judged(
        res,
        allowed,
        scenario_skip,
        "build{s} or scenario{s} left out",
        Outcome::Skip,
    ) {
        (Outcome::Skip(why), text) if !ran.is_empty() => (Outcome::Skip(format!("{why}{ran}")), text),
        other => other,
    }
}

/// [`scenario_step`]'s run, the command line built with cargo's options `with` (a family's feature).
fn scenario_run(root: &Path, log: &str, with: &[&str], args: &[&str]) -> (Outcome, String) {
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
    ]);
    a.extend(s(with));
    a.extend(s(&["--", "scenario", "run"]));
    a.extend(args.iter().map(|x| (*x).to_owned()));
    let path = log_file(root, log);
    let out = cargo().args(with_timings(&a)).current_dir(root).output();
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

    use super::{Outcome, against_pin, allowed_in, left_out_counted, mimic_outcome, scenarios_counted, skips_judged};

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

    /// A trial binary's row says how many trials passed; one that ran none is a skip, with its trials' reasons or
    /// because it was offered none, and never a pass.
    #[test]
    fn a_trial_row_that_ran_nothing_is_a_skip() {
        let of = |lines: &str, passed: u32, ignored: u32| {
            let text = format!(
                "{lines}test result: ok. {passed} passed; 0 failed; {ignored} ignored; 0 measured; 0 filtered out; \
                 finished in 1.00s\n"
            );
            mimic_outcome((Outcome::Pass, text)).0
        };
        assert!(matches!(of("", 5, 2), Outcome::Noted(n) if n == "5 trial(s) passed, 2 skipped"));
        assert!(
            matches!(of("test [absent: no die] a ... ignored\n", 0, 1), Outcome::Skip(why) if why == "1 trial(s) skipped: no die")
        );
        assert!(matches!(of("", 0, 0), Outcome::Skip(why) if why == "no trial was offered"));
        let failed = (Outcome::Fail(String::from("exit 101")), String::new());
        assert!(matches!(mimic_outcome(failed).0, Outcome::Fail(_)));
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

    /// A row of any other kind that left tests out is no pass: a skip that names each and why, a loud one and, where
    /// the row's summary does not say it, a trial ignored for want of its input; a test ignored for another reason is
    /// none. One the run allows leaves the row passed, and a failure stays one.
    #[test]
    fn a_row_that_left_tests_out_is_counted_as_skipped() {
        let log = "SKIP wd2_factory::the_first: NGFXE_FIRMWARES is not set\n\
            test wd2_factory::the_first ... ok\n\
            test [NGFXE_CACHE] its real die [absent: no die for ab12-0100 (build it with `ngfxe [x]`)]   ... ignored\n\
            test a_generator ... ignored, writes the table\n\
            test result: ok. 1 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 0.10s\n";
        let counted =
            |allowed: &str, absent| left_out_counted((Outcome::Pass, log.to_owned()), &allowed_in(allowed), absent).0;
        let first = "wd2_factory::the_first (NGFXE_FIRMWARES is not set)";
        let Outcome::Skip(why) = counted("", true) else {
            panic!("a row that left tests out passed")
        };
        assert_eq!(
            why,
            format!(
                "2 tests left out: {first}; [NGFXE_CACHE] its real die (no die for ab12-0100 (build it with `ngfxe \
                 [x]`))"
            )
        );
        assert!(matches!(counted("", false), Outcome::Skip(w) if w == format!("1 test left out: {first}")));
        assert!(matches!(
            counted("wd2_factory::the_first", false),
            Outcome::Noted(n) if n == format!("1 allowed skip: {first}")
        ));
        let ran = "test a ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored\n";
        assert!(matches!(
            left_out_counted((Outcome::Pass, ran.to_owned()), &[], true).0,
            Outcome::Pass
        ));
        let failed = left_out_counted((Outcome::Fail(String::from("see")), log.to_owned()), &[], true);
        assert!(matches!(failed.0, Outcome::Fail(w) if w == "see"));
    }

    /// A scenario tier whose every run passed, but which had no die for a build, is a skip that names the build, with
    /// what it did run after it; one that ran everything keeps its summary, and one with no die at all stays its skip.
    #[test]
    fn a_scenario_tier_without_a_die_of_a_build_is_counted_as_skipped() {
        let run = "2 run(s) (2 PASS; 17 checkpoint(s) met) in 37 s -- OK";
        let log = format!("  ab12-0100: made\n  SKIP cd34-0200: no product file\nngfxe scenario: {run}\n");
        let counted = |outcome, text: &str| scenarios_counted((outcome, text.to_owned()), &[]).0;
        assert!(matches!(
            counted(Outcome::Noted(run.to_owned()), &log),
            Outcome::Skip(w) if w == format!("1 build or scenario left out: cd34-0200 (no product file); {run}")
        ));
        let all = format!("  ab12-0100: made\nngfxe scenario: {run}\n");
        assert!(matches!(counted(Outcome::Noted(run.to_owned()), &all), Outcome::Noted(n) if n == run));
        assert!(matches!(
            counted(Outcome::Skip(String::from("no die could be had")), &log),
            Outcome::Skip(w) if w == "no die could be had"
        ));
    }

    /// The names are separated by commas, spaces or both; none is no name.
    #[test]
    fn the_allowed_names_are_split_on_commas_and_spaces() {
        assert_eq!(allowed_in(" a::b,c::d  e::f\n"), ["a::b", "c::d", "e::f"]);
        assert!(allowed_in(" , ").is_empty());
    }

    /// `--timings` goes after a building subcommand, nextest's run among them, before anything the programs are given;
    /// a command that builds nothing, and one with the flag, stay as they are.
    #[test]
    fn a_build_rows_cargo_writes_its_timings() {
        use super::{s, with_timings};
        let timed = |a: &[&str]| with_timings(&s(a)).join(" ");
        assert_eq!(
            timed(&["clippy", "--workspace", "--", "-D", "warnings"]),
            "clippy --timings --workspace -- -D warnings"
        );
        assert_eq!(
            timed(&["nextest", "run", "--profile", "default", "--workspace"]),
            "nextest run --timings --profile default --workspace"
        );
        assert_eq!(
            timed(&[
                "test",
                "--profile",
                "gate",
                "-p",
                "ngfxe-tests",
                "--test",
                "t",
                "--",
                "--ignored"
            ]),
            "test --timings --profile gate -p ngfxe-tests --test t -- --ignored"
        );
        assert_eq!(
            timed(&["run", "--quiet", "-p", "x", "--", "run"]),
            "run --timings --quiet -p x -- run"
        );
        for same in [
            &["deny", "--locked", "check"][..],
            &["metadata", "--locked", "--offline"],
            &["nextest", "list", "--workspace"],
            &["check", "--timings", "--workspace"],
            &[],
        ] {
            assert_eq!(timed(same), same.join(" "), "{same:?}");
        }
    }

    /// The reports a step's cargo wrote are moved beside its log in the order written, in place of the step's
    /// reports of its run before and of none other's; reports there before the step stay where they are.
    #[test]
    fn a_steps_build_reports_are_kept_beside_its_log() {
        use super::{keep_timings, reports_in};
        let scratch = ngfxe_testkit::scratch::TempDir::new("xtask-timings").unwrap();
        let (dir, into) = (scratch.path().join("cargo-timings"), scratch.path().join("validate"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&into).unwrap();
        let write = |p: std::path::PathBuf| std::fs::write(p, "<html>").unwrap();
        write(dir.join("cargo-timing-20261209T100000000Z-aa.html"));
        write(dir.join("cargo-timing.html"));
        for old in [
            "clippy-timings.html",
            "clippy-timings-3.html",
            "clippy-alone-timings.html",
        ] {
            write(into.join(old));
        }
        let before = reports_in(&dir);
        assert_eq!(before.len(), 1, "{before:?}");
        write(dir.join("cargo-timing-20261209T100001000Z-bb.html"));
        write(dir.join("cargo-timing-20261209T100002000Z-cc.html"));
        assert_eq!(
            keep_timings(&dir, &before, &into, "clippy"),
            ["clippy-timings.html", "clippy-timings-2.html"]
        );
        let mut left: Vec<String> = std::fs::read_dir(&into)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "clippy-alone-timings.html",
                "clippy-timings-2.html",
                "clippy-timings.html"
            ]
        );
        assert_eq!(
            reports_in(&dir).into_iter().collect::<Vec<_>>(),
            ["cargo-timing-20261209T100000000Z-aa.html"]
        );
        assert!(
            keep_timings(&dir, &reports_in(&dir), &into, "clippy").is_empty(),
            "nothing new, nothing moved"
        );
    }

    /// A step's tests are nextest's summary's (a cut run's, those it ran), else libtest's result lines' passed, failed
    /// and ignored summed over the programs; a step that says neither counted none.
    #[test]
    fn a_steps_tests_are_its_harnesses_counts() {
        use super::tests_counted;
        let nextest = "    Starting 5999 tests across 640 binaries\n     Summary [ 145.100s] 5999 tests run: 5999 \
                       passed, 3489 skipped\n";
        assert_eq!(tests_counted(nextest), Some(5999));
        assert_eq!(
            tests_counted("     Summary [   5.000s] 50/100 tests run: 49 passed, 1 failed\n"),
            Some(50)
        );
        assert_eq!(
            tests_counted("     Summary [   0.010s] 1 test run: 1 passed\n"),
            Some(1)
        );
        let libtest = "running 3 tests\ntest result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered \
                       out; finished in 1.00s\nrunning 6 tests\ntest result: FAILED. 2 passed; 1 failed; 3 ignored; \
                       0 measured; 9 filtered out; finished in 9.10s\n";
        assert_eq!(tests_counted(libtest), Some(9));
        // a failed test's captured output under nextest: the summary counts, not the program's own line
        assert_eq!(tests_counted(&format!("{libtest}{nextest}")), Some(5999));
        assert_eq!(
            tests_counted("running 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured\n"),
            Some(0)
        );
        assert_eq!(
            tests_counted("    Checking ngfxe-x v0.4.0\n    Finished `dev` profile\n"),
            None
        );
        assert_eq!(tests_counted(""), None);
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

    /// The record's format — its fields, their rounding, `from_record`, a resumed record — pinned by the SHA-256 of the
    /// stub tier's record (`a`, `b` and `c` run as passes on the stub clock under a fixed run key, each step's
    /// wall-clock set to 0) and of the record of a run resumed over it, which takes every step from the record. No row
    /// of the table moves them; each tier's rows are the table's listed rows (`tiers::tests::ROWS`).
    #[test]
    fn the_records_format_is_pinned() {
        const WANT: [&str; 2] = [
            "568a8cee8f345c53d3a59066c7b9f885643ac9ccc595cec2ff1000ca5be7876e",
            "ae98eb2e9d67af35eb1ac8aaab0e387f26894c1654bfaae1ed53f9fdc60ee074",
        ];
        let scratch = TempDir::new("xtask-record-format").unwrap();
        let root = scratch.path();
        let i = inputs();
        let record = |resume: bool| {
            let t = Cell::new(1_000_000_u64);
            let mut r = Runner::on_clock(root, move || {
                t.set(t.get() + 1_000);
                Some(t.get())
            });
            r.begin(
                RunRecord {
                    tier: String::from("stub"),
                    key: Ok(Key::of(&i)),
                    started: String::from("2026-11-15T18:00:00Z"),
                    t0: Instant::now(),
                },
                resume,
            );
            for k in ["a", "b", "c"] {
                r.run(k, &format!("step {k}"), |_| (Outcome::Pass, String::new()));
            }
            r.write_steps(1.0);
            assert!(
                !resume || r.steps.iter().all(|s| s.from_record),
                "a step not taken from the record"
            );
            let mut doc = record_json(root);
            for s in doc["steps"].as_array_mut().unwrap() {
                s["wall_s"] = serde_json::json!(0.0);
            }
            let text = serde_json::to_string_pretty(&doc).unwrap();
            ngfxe_digest::Hex(&ngfxe_digest::sha256(text.as_bytes())).to_string()
        };
        let got = [record(false), record(true)];
        assert_eq!(got, WANT, "the record's digests: {got:#?}");
    }

    /// What a run of the stub tier said of its steps' tests: each step's count, the count each fell from, and the
    /// rows the run's end names.
    struct Counted {
        tests: Vec<Option<u64>>,
        fell_from: Vec<Option<u64>>,
        fewer: Vec<String>,
    }

    /// A run of the stub tier under `i`'s key, its counts' conditions `under`, each step `(key, output)` passing with
    /// that output.
    fn counted(root: &Path, i: &Inputs, under: &str, steps: &[(&str, String)]) -> Counted {
        let mut r = Runner::on_clock(root, || Some(1_000_000));
        r.begin(
            RunRecord {
                tier: String::from("stub"),
                key: Ok(Key::of(i)),
                started: String::from("2026-12-09T12:00:00Z"),
                t0: Instant::now(),
            },
            false,
        );
        r.under = under.to_owned();
        for (k, out) in steps {
            r.run(k, &format!("step {k}"), |_| (Outcome::Pass, out.clone()));
        }
        r.write_steps(1.0);
        Counted {
            tests: r.steps.iter().map(|s| s.tests).collect(),
            fell_from: r.steps.iter().map(|s| s.fell_from).collect(),
            fewer: r
                .fewer
                .iter()
                .map(|f| format!("{} {} {}", f.key, f.now, f.then))
                .collect(),
        }
    }

    /// A row that runs fewer tests than its last count says so, once: the record keeps the fall, the next run compares
    /// with the new count; a row whose conditions differ (another build set, the firmware profile) is not compared; a
    /// run of other rows leaves a row's last count, and a step that counted no tests keeps it too.
    #[test]
    fn a_row_that_runs_fewer_tests_says_so_once() {
        let scratch = TempDir::new("xtask-counts").unwrap();
        let root = scratch.path();
        let i = inputs();
        let nextest = |n: u64| format!("     Summary [   1.000s] {n} tests run: {n} passed, 3 skipped\n");
        let libtest = |p: u64, ig: u64| {
            format!("test result: ok. {p} passed; 0 failed; {ig} ignored; 0 measured; 0 filtered out; finished in 1s\n")
        };
        let off = "builds all; firmware profile off";
        let first = counted(
            root,
            &i,
            off,
            &[
                ("a", nextest(10)),
                ("b", libtest(3, 1) + &libtest(5, 0)),
                ("c", String::new()),
            ],
        );
        assert_eq!(first.tests, [Some(10), Some(9), None]);
        assert!(first.fewer.is_empty() && first.fell_from.iter().all(Option::is_none));
        let fell = counted(
            root,
            &i,
            off,
            &[("a", nextest(9)), ("b", libtest(3, 1) + &libtest(5, 0))],
        );
        assert_eq!(
            (fell.fell_from, fell.fewer),
            (vec![Some(10), None], vec![String::from("a 9 10")])
        );
        let doc = record_json(root);
        assert_eq!(
            (
                doc["steps"][0]["tests"].clone(),
                doc["steps"][0]["tests_fell_from"].clone()
            ),
            (serde_json::json!(9), serde_json::json!(10))
        );
        // said once: the fall is the next run's count
        assert!(counted(root, &i, off, &[("a", nextest(9))]).fewer.is_empty());
        // another row alone, then a step that counts nothing: `a`'s last count stays
        assert_eq!(
            counted(root, &i, off, &[("b", libtest(1, 0)), ("a", String::new())]).fewer,
            ["b 1 9"]
        );
        assert_eq!(counted(root, &i, off, &[("a", nextest(8))]).fewer, ["a 8 9"]);
        // under other conditions: no comparison, and the count is theirs from now on
        let on = "builds all; firmware profile on";
        assert!(counted(root, &i, on, &[("a", nextest(2))]).fewer.is_empty());
        assert_eq!(counted(root, &i, on, &[("a", nextest(1))]).fewer, ["a 1 2"]);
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

/// The heavy-gate slot as a default or long run takes it: lazily, at its first row past the fast tier's; two runs
/// racing for it; the tree held to the run key's when it is taken.
#[cfg(test)]
mod slot_tests {
    use std::cell::Cell;
    use std::path::Path;
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use ngfxe_testkit::scratch::TempDir;

    use super::{LazySlot, Outcome, RunRecord, Runner};
    use crate::gate::validate::record::{self, Key};
    use crate::util::slot::{Holder, Slot};

    /// How long a step of these tests waits for the other run before it fails (a loaded host is slow, never this slow).
    const PATIENCE: Duration = Duration::from_secs(120);

    /// The tree the stub key names: HEAD and the hash of its changes.
    fn same() -> anyhow::Result<(String, String)> {
        let i = record::tests::inputs();
        Ok((i.head, i.diff_hash))
    }

    /// A runner over `root` that runs, its record under the stub key, the slot `slot` taken lazily (each line of the
    /// wait to `say`, its takes counted in `takes`), the tree read by `tree`.
    fn runner<'a>(
        root: &'a Path,
        slot: &'a Slot,
        takes: &'a Cell<usize>,
        mut say: impl FnMut(&str) + 'a,
        tree: impl Fn() -> anyhow::Result<(String, String)> + 'a,
        resume: bool,
    ) -> Runner<'a> {
        let mut r = Runner::on_clock(root, || Some(1_000_000));
        r.begin(
            RunRecord {
                tier: String::from("stub"),
                key: Ok(Key::of(&record::tests::inputs())),
                started: String::from("2026-12-09T12:00:00Z"),
                t0: Instant::now(),
            },
            resume,
        );
        r.slot = Some(LazySlot::new(move || {
            takes.set(takes.get() + 1);
            let me = Holder::here("validate --tier default", Path::new("D:/w"));
            slot.take(&me, None, &mut say)
        }));
        r.tree = Some(Box::new(tree));
        r
    }

    fn pass(_: &Path) -> (Outcome, String) {
        (Outcome::Pass, String::new())
    }

    /// The slot is taken once, before the first row past the fast tier's, and held to the run's end; a run of fast
    /// rows never takes it, nor a run whose heavy rows are all taken from the record.
    #[test]
    fn a_run_takes_the_slot_at_its_first_heavy_row() {
        let scratch = TempDir::new("xtask-slot-lazy").unwrap();
        let root = scratch.path();
        let slot = Slot::at(root.join("slot"), Duration::from_millis(20));
        let takes = Cell::new(0);
        let mut r = runner(root, &slot, &takes, |_| {}, same, false);
        r.run("a", "step a", pass);
        assert_eq!((takes.get(), slot.holder()), (0, None), "a fast row took the slot");
        r.run_heavy("b", "step b", pass);
        r.run_heavy("c", "step c", pass);
        assert_eq!(takes.get(), 1, "taken once");
        assert_eq!(
            slot.holder().map(|h| h.what),
            Some(String::from("validate --tier default"))
        );
        r.let_slot_go();
        r.write_steps(1.0);
        assert_eq!(slot.holder(), None, "let go at the run's end");
        assert_eq!(r.not_run, 0);
        // fast rows alone: never taken
        let fast = Cell::new(0);
        let mut f = runner(root, &slot, &fast, |_| {}, same, false);
        f.run("a", "step a", pass);
        f.run("d", "step d", pass);
        assert_eq!(fast.get(), 0);
        // the heavy rows passed in the record: a resumed run takes them from it and never the slot
        let again = Cell::new(0);
        let mut resumed = runner(root, &slot, &again, |_| {}, same, false);
        resumed.run("a", "step a", pass);
        resumed.run_heavy("b", "step b", pass);
        resumed.let_slot_go();
        resumed.write_steps(1.0);
        let resumed_takes = Cell::new(0);
        let mut third = runner(root, &slot, &resumed_takes, |_| {}, same, true);
        third.run("a", "step a", pass);
        third.run_heavy("b", "step b", pass);
        assert!(third.steps.iter().all(|s| s.from_record));
        assert_eq!(
            resumed_takes.get(),
            0,
            "a heavy row taken from the record took the slot"
        );
    }

    /// Two runs race: both run their fast rows at once, the one that reaches a heavy row first takes the slot, and the
    /// other waits in line at its own first heavy row — its fast row ran while the first held the slot — until the
    /// first lets go at its end; then it takes the slot and runs its heavy row.
    #[test]
    fn two_runs_race_for_the_slot_and_neither_waits_for_its_fast_rows() {
        let scratch = TempDir::new("xtask-slot-race").unwrap();
        let slot = Slot::at(scratch.path().join("slot"), Duration::from_millis(20));
        let (root_a, root_b) = (scratch.path().join("a"), scratch.path().join("b"));
        std::fs::create_dir_all(&root_a).unwrap();
        std::fs::create_dir_all(&root_b).unwrap();
        let events: Arc<Mutex<Vec<(&'static str, Instant)>>> = Arc::new(Mutex::new(Vec::new()));
        let (a_holds, a_holds_rx) = mpsc::channel::<()>();
        let (b_fast, b_fast_rx) = mpsc::channel::<()>();
        let (b_waits, b_waits_rx) = mpsc::channel::<()>();
        let (slot_a, ev_a) = (slot.clone(), Arc::clone(&events));
        let a = std::thread::spawn(move || {
            let takes = Cell::new(0);
            let mut r = runner(&root_a, &slot_a, &takes, |_| {}, same, false);
            r.run("fa", "A's fast row", pass);
            r.run_heavy("ha", "A's heavy row", |_| {
                a_holds.send(()).unwrap();
                b_fast_rx
                    .recv_timeout(PATIENCE)
                    .expect("B's fast row never ran while A held the slot");
                b_waits_rx.recv_timeout(PATIENCE).expect("B never waited in line");
                (Outcome::Pass, String::new())
            });
            ev_a.lock().unwrap().push(("A lets go", Instant::now()));
            r.let_slot_go();
            r.steps.len()
        });
        let (slot_b, ev_b) = (slot.clone(), Arc::clone(&events));
        let b = std::thread::spawn(move || {
            let takes = Cell::new(0);
            let mut told = false;
            let say = move |l: &str| {
                if l.contains("waiting") && !told {
                    told = true;
                    b_waits.send(()).unwrap();
                }
            };
            let mut r = runner(&root_b, &slot_b, &takes, say, same, false);
            r.run("fb", "B's fast row", |_| {
                a_holds_rx.recv_timeout(PATIENCE).expect("A never took the slot");
                b_fast.send(()).unwrap();
                (Outcome::Pass, String::new())
            });
            r.run_heavy("hb", "B's heavy row", |_| {
                ev_b.lock().unwrap().push(("B's heavy row", Instant::now()));
                (Outcome::Pass, String::new())
            });
            r.let_slot_go();
            r.steps.len()
        });
        assert_eq!(a.join().unwrap(), 2);
        assert_eq!(b.join().unwrap(), 2);
        let ev = events.lock().unwrap();
        let at = |what: &str| ev.iter().find(|(w, _)| *w == what).map(|(_, t)| *t).unwrap();
        assert!(at("A lets go") <= at("B's heavy row"), "{ev:?}");
        assert_eq!(slot.holder(), None);
    }

    /// The tree that moved while the run waited for the slot stops it there: its heavy rows are not run, the slot is
    /// let go, and its record — which says why — is resumed by no run. A tree that moves later is found at the end.
    #[test]
    fn a_tree_that_moved_while_the_run_waited_stops_it() {
        let scratch = TempDir::new("xtask-slot-moved").unwrap();
        let root = scratch.path();
        let slot = Slot::at(root.join("slot"), Duration::from_millis(20));
        let takes = Cell::new(0);
        let moved = || Ok(("4".repeat(40), record::tests::inputs().diff_hash));
        let mut r = runner(root, &slot, &takes, |_| {}, moved, false);
        r.run("a", "step a", pass);
        let ran = Cell::new(false);
        r.run_heavy("b", "step b", |_| {
            ran.set(true);
            (Outcome::Pass, String::new())
        });
        r.run_heavy("c", "step c", pass);
        assert!(!ran.get(), "a heavy row ran on a tree its key does not name");
        assert_eq!((r.steps.len(), r.not_run, takes.get()), (1, 2, 1));
        assert!(
            r.stopped.as_deref().is_some_and(|s| s.contains("HEAD is 444444444444")),
            "{:?}",
            r.stopped
        );
        assert_eq!(slot.holder(), None, "the slot let go at the stop");
        r.write_steps(1.0);
        let text = std::fs::read_to_string(record::path(root)).unwrap();
        let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(
            doc["tree_moved"]
                .as_str()
                .is_some_and(|w| w.starts_with("when the slot was taken: "))
        );
        let (kept, said) = record::read(&text, "stub", &Key::of(&record::tests::inputs()));
        assert!(
            kept.is_empty() && said.contains("the tree changed while that run ran"),
            "{said}"
        );
        // a tree whose changes move during a fast run: found when it is read again
        let flipped = Cell::new(false);
        let mut f = runner(
            root,
            &slot,
            &takes,
            |_| {},
            || {
                let i = record::tests::inputs();
                Ok((i.head, if flipped.get() { "9".repeat(64) } else { i.diff_hash }))
            },
            false,
        );
        f.run("a", "step a", |_| {
            flipped.set(true);
            (Outcome::Pass, String::new())
        });
        assert_eq!(f.tree_moved().as_deref(), Some("its changes are not the run's"));
    }
}
