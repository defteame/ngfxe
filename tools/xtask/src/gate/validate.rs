// SPDX-License-Identifier: MPL-2.0

//! `validate` (the gate) and `pre-commit`.
//!
//! | Tier | What it is for | When |
//! |---|---|---|
//! | `fast` | the tree as code: format, clippy, the unit and device tests (no firmware trial but the desktop's content install, `native_content`, which the workspace's build holds and which skips loudly without its die; the die's tests of `stopped_writes`, a phone let go as it starts, and of `fast_start`, whole starts, run in `default`'s `desktop-trials`, in an optimised build), rustdoc, doc tests, the wasm and `no_std` builds, the feature bundles, every repository check, the parity path and the GUI path (each computed, and whether the branch touches it), the web workspace's typecheck, unit tests, lint and format | every push |
//! | `default` | `fast` + the machine on its firmware: the builds without a family, the firmware trials `fast` leaves out, the golden trials, the default scenario tier, the Rust-against-Rust A/B when the branch touches the parity path or adds a moves file, the trials' table's default rows (the replay and live media trials, the translator's lockstep, the host links, the virtual PC, content installed, the app core's and the desktop's core natively, the browser's and WebView2's end-to-end trials where the branch touches what they test, the sampled audit) with the lockstep's wasm half, the Linux leg, the web build and its size, the metrics | every merge |
//! | `long` | `default` (its A/B with the snapshot plans) + the long runs: the long scenario tier, the scenario tiers on the dies laid without a product file, the snapshot starts, the trials' table's long rows (the internet replay, the snapshot plans, the factory's whole build and its desktop half, IrDA, all SingleStepTests, the full audit, the trace replay, the DSP's long trials (the LLE machine's runs, the soaks, the sound, the ladder, GPRS), the dies' trials' long legs, the differential's heavy runs), gnokii and Gammu, `bench --base` (Rust against Rust, every class at its A/A floor), `bench --browser` (reported), the radare2 comparison, how much of the counts still fits the desktop app (on Windows, where they are made), the fuzz smoke, `guard --history` | daily, before a release |
//! | `archive` | the corpus walks: every archive-tier trial of the tools track (the whole BB5 and DCT-3 collections), not the dies' trials | when the collections change |
//! | `parity` | Rust against Rust: `cargo xtask parity ab --base <commit> --long` — every leg, the snapshot plans, the moves files the branch adds — whether or not the branch touches the parity path | a golden move's branch |
//!
//! A tier's steps, in order, are `cargo xtask validate --tier <tier> --list`'s. Every step is a row of one typed table
//! (`steps::STEPS`); a tier is the rows that run in it, in order (`tiers`). The machine's regression baselines are the
//! goldens and the Rust-against-Rust A/B (`CONTRIBUTING.md#golden-moves`).
//!
//! A skipped step (no input, switched off, or not due) is reported as skipped with why, never as a pass. **The
//! firmware profile** (`NGFXE_REQUIRE_CORPUS` set): a step or loud-skip test without its input fails instead. Output
//! goes to `target/validate/<step>.log`, shown on failure; each step's wall-clock, CPU seconds, the host's busy share
//! and the tests it ran go to the record, `target/validate/steps.json`, written after every step (`runner`, `clock`);
//! a row that ran fewer tests than its last count says so loudly (`record`). The line to read is the last: `validate: N
//! passed, M failed, K skipped in T s`.
//!
//! **Resuming** (`record`): `--resume` takes each step the record holds as passed under this run's key (HEAD, the
//! tree's changes, the base, the options, the environment, this program's build) and runs the rest; the last line counts
//! and names those taken. `--from KEY` runs that step and every later one, `--only KEY,…` those steps alone; the last
//! line says what the selection left out.
//!
//! **The apps' end-to-end suites** (rows marked `gui`) run only where `cargo xtask gui-path` says the branch touches
//! what they test, else they are skipped as `not due: …` (`NGFXE_GUI_PATH=always` runs them anyway). A loud skip in one
//! of their tests (`SKIP <test>: <why>`) fails the step unless `NGFXE_ALLOW_SKIPS` names that test
//! (`<binary>::<test>`, comma or space separated, no wildcard); the step's line names each allowed skip and why
//! (`runner::skips_judged`). Any other row that left a test out for want of its input is no pass but a skip, naming it
//! (`runner::left_out_counted`), and so is a scenario tier that left a build out. `--family F`: the rows of F and of
//! none. `--builds covering|all|ID,…`: the builds the per-build rows run on (`sampling`). A test target whose ignored
//! tests no row runs is listed in [`ON_DEMAND`] with why; `check-scopes` holds every other ignored test to a row that
//! runs it ([`covers`]).

mod ab;
mod android;
mod clock;
mod desktop;
mod features;
mod record;
mod runner;
mod sampling;
mod steps;
mod tiers;

use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result, bail};

pub(crate) use features::check_features;
use runner::{Outcome, RunRecord, Runner, Select, StepResult};
use tiers::walk;
pub(crate) use tiers::{FIRMWARE_TRIAL_BINARIES, ON_DEMAND, covers, nextest_filters, test_targets, walked};

use crate::util::report::Print as _;
use crate::{checks::guard, checks::size, checks::spdx};

/// Whether the firmware profile is on: `NGFXE_REQUIRE_CORPUS` set to something other than `0`
/// (`ngfxe_host::roots::require_inputs`).
fn firmware_profile() -> bool {
    ngfxe_host::roots::require_inputs()
}

/// Whether `validate --tier <tier>` takes the machine's heavy-gate slot (`crate::util::slot`): the default and long
/// tiers, before their first row past the fast tier's and to the run's end ([`runner::LazySlot`]); the fast tier and
/// the others never wait.
fn takes_slot(tier: &str) -> bool {
    matches!(tier, "default" | "long")
}

/// The slot a run of `tier` takes lazily, by `take` given what the run is, where the tier takes one ([`takes_slot`]);
/// `None` for `--list` and every other tier. Nothing is taken here.
fn slot_for<'a>(
    tier: &str,
    list: bool,
    mut take: impl FnMut(&str) -> Result<crate::util::slot::Taken> + 'a,
) -> Option<runner::LazySlot<'a>> {
    if list || !takes_slot(tier) {
        return None;
    }
    let what = format!("validate --tier {tier}");
    Some(runner::LazySlot::new(move || take(&what)))
}

/// The gate's temporary folder ([`crate::util::space::gate_tmp`]) made and handed to every program the run starts
/// ([`crate::util::space::TEMP_VARS`]), and said; then a warning for each folder the run fills (the cache, the
/// temporary folder its programs use) that is on a system drive with little free. The hands, withdrawn when dropped;
/// none where the folder would be in a git tree or cannot be made (the programs keep the system's, and the line says
/// why).
fn temporary_folder(target: &Path) -> Vec<crate::util::process::Handed> {
    use crate::util::space;
    let env = &ngfxe_host::roots::process_env;
    let keep = |why: String| {
        println!(
            "validate: the programs it starts keep the system's temporary folder, {}: {why} (set {} to another)",
            std::env::temp_dir().display(),
            crate::util::env::GATE_TMP
        );
    };
    let (hands, used) = match space::gate_tmp(env, target) {
        Err(dir) => {
            keep(format!("{} would be in a git tree", dir.display()));
            (Vec::new(), std::env::temp_dir())
        }
        Ok(dir) => match std::fs::create_dir_all(&dir) {
            Err(e) => {
                keep(format!("{} cannot be made ({e})", dir.display()));
                (Vec::new(), std::env::temp_dir())
            }
            Ok(()) => {
                println!(
                    "validate: the temporary folder of every program it starts: {} ({}; {} names another)",
                    dir.display(),
                    space::TEMP_VARS.join(", "),
                    crate::util::env::GATE_TMP
                );
                let hands = space::TEMP_VARS
                    .iter()
                    .map(|v| crate::util::process::hand(v, dir.display().to_string()))
                    .collect();
                (hands, dir)
            }
        },
    };
    let tmp_low = space::system_drive_low(
        env,
        &crate::util::disk::free_bytes,
        "the temporary folder of the programs it starts",
        &used,
        crate::util::env::GATE_TMP,
    );
    for w in [space::cache_low(), tmp_low].into_iter().flatten() {
        println!("validate: warning: {w}");
    }
    hands
}

/// `validate`'s options, as given.
#[derive(Debug, PartialEq, Eq)]
struct Options {
    /// `--tier` (`fast` when not given).
    tier: String,
    /// `--list`: the steps listed, none run.
    list: bool,
    /// `--family F`.
    family: Option<String>,
    /// `--builds covering|all|ID,...`.
    builds: Option<String>,
    /// `--from KEY`: that step and every one after it.
    from: Option<String>,
    /// `--only KEY,…`: those steps alone.
    only: Option<Vec<String>>,
    /// `--resume`: the record's passes under this run's key taken, not run.
    resume: bool,
}

/// The options of `rest`, or the first that `validate` does not take; `--from` with `--only`, and `--list` with
/// `--resume`, refused.
fn options(rest: &[String]) -> Result<Options> {
    let mut o = Options {
        tier: "fast".to_owned(),
        list: false,
        family: None,
        builds: None,
        from: None,
        only: None,
        resume: false,
    };
    /// The value after `flag`: a step's key, or keys.
    fn key(flag: &str, it: &mut std::slice::Iter<'_, String>) -> Result<String> {
        it.next()
            .filter(|v| !v.is_empty() && !v.starts_with("--"))
            .cloned()
            .with_context(|| format!("validate: {flag} needs a step's key (`--list` says them)"))
    }
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--tier" => o.tier = it.next().cloned().unwrap_or_default(),
            "--list" => o.list = true,
            "--family" => o.family = Some(it.next().cloned().unwrap_or_default()),
            "--builds" => o.builds = Some(it.next().cloned().unwrap_or_default()),
            "--from" => o.from = Some(key("--from", &mut it)?),
            "--only" => {
                let keys: Vec<String> = key("--only", &mut it)?
                    .split(',')
                    .map(str::trim)
                    .filter(|k| !k.is_empty())
                    .map(str::to_owned)
                    .collect();
                if keys.is_empty() {
                    bail!("validate: --only needs a step's key (`--list` says them)");
                }
                o.only = Some(keys);
            }
            "--resume" => o.resume = true,
            other => bail!("validate: unknown option `{other}`"),
        }
    }
    if o.from.is_some() && o.only.is_some() {
        bail!("validate: --from and --only each choose the steps: give one");
    }
    if o.list && o.resume {
        bail!("validate: --list runs nothing, so it resumes nothing: give --list or --resume");
    }
    Ok(o)
}

/// The steps `from` or `only` choose of `keys`, the keys of the tier's steps in order (`of`: the tier, as the refusal
/// names it); a key that is none of them refused, the tier's keys said.
fn selection(of: &str, from: Option<String>, only: Option<Vec<String>>, keys: &[String]) -> Result<Select> {
    let unknown: Vec<String> = from
        .iter()
        .chain(only.iter().flatten())
        .filter(|k| !keys.contains(*k))
        .map(|k| format!("`{k}`"))
        .collect();
    if !unknown.is_empty() {
        bail!(
            "validate: {} {} no step of {of}; its steps' keys, in order: {}",
            unknown.join(", "),
            if unknown.len() == 1 { "is" } else { "are" },
            keys.join(", ")
        );
    }
    Ok(match (from, only) {
        (Some(f), _) => Select::From(f),
        (None, Some(o)) => Select::Only(o),
        (None, None) => Select::All,
    })
}

/// The keys of the tier `tier`'s steps in order (`family`: the rows of that family and of none), listed without a
/// word.
fn tier_keys(root: &Path, tier: &str, family: Option<&str>) -> Result<Vec<String>> {
    let mut r = Runner::new(root, true);
    r.quiet = true;
    r.family = family.map(str::to_owned);
    walk(&mut r, tier)?;
    Ok(r.steps.into_iter().map(|s| s.key).collect())
}

/// What the last line counts.
struct Counts<'a> {
    passed: usize,
    /// The keys of the passes taken from the record (`--resume`).
    from_record: Vec<&'a str>,
    failed: usize,
    skipped: usize,
    wall: f64,
    /// The slowest step this run ran.
    slowest: f64,
    /// The steps run, and those the selection left out.
    ran: usize,
    left_out: usize,
    /// The steps a stop left unrun, and why the run stopped.
    not_run: usize,
    stopped: Option<&'a str>,
    /// Whether the tree changed during the run.
    moved: bool,
}

/// `n` steps, in words.
fn steps_word(n: usize) -> String {
    format!("{n} step{}", if n == 1 { "" } else { "s" })
}

/// The run's last line: `validate: N passed, M failed, K skipped in T s (slowest step S s)`; the passes taken from the
/// record counted and named (`N passed (R from the record: KEY, …)`); what `--from` or `--only` left out after it; a
/// stop, with the steps it left unrun and why; and a tree that changed during the run, which makes it no pass.
fn last_line(c: &Counts<'_>, select: &Select) -> String {
    let record = if c.from_record.is_empty() {
        String::new()
    } else {
        format!(
            " ({} from the record: {})",
            c.from_record.len(),
            c.from_record.join(", ")
        )
    };
    let selected = match select {
        Select::All => String::new(),
        Select::From(k) => format!("; --from {k}: {} before it not run", steps_word(c.left_out)),
        Select::Only(_) => format!(
            "; --only: {} of the tier's {} run",
            c.ran,
            steps_word(c.ran + c.left_out + c.not_run)
        ),
    };
    let stopped = c.stopped.map_or_else(String::new, |why| {
        format!("; stopped, {} not run: {why}", steps_word(c.not_run))
    });
    let moved = if c.moved {
        "; the tree changed during the run: not a pass"
    } else {
        ""
    };
    format!(
        "validate: {} passed{record}, {} failed, {} skipped in {:.0} s (slowest step {:.0} s){selected}{stopped}{moved}",
        c.passed, c.failed, c.skipped, c.wall, c.slowest
    )
}

pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let Options {
        tier,
        list,
        family,
        builds,
        from,
        only,
        resume,
    } = options(rest)?;
    if let Some(f) = &family
        && !ngfxe_catalogue::CATALOGUE.families.iter().any(|x| x.name == f)
    {
        bail!("validate: --family `{f}` is no family of the catalogue");
    }
    // `--from` and `--only` judged against the tier's keys before anything waits or runs
    let select = if from.is_some() || only.is_some() {
        let keys = tier_keys(root, &tier, family.as_deref())?;
        let of = match &family {
            Some(f) => format!("tier `{tier}` with --family {f}"),
            None => format!("tier `{tier}`"),
        };
        selection(&of, from, only, &keys)?
    } else {
        Select::All
    };
    let (chosen, said) = match &builds {
        Some(b) => sampling::parse(b, family.as_deref())?,
        None => sampling::default_builds(family.as_deref()),
    };
    let t0 = Instant::now();
    let strict = firmware_profile();
    println!(
        "validate: tier `{tier}`{}",
        if list {
            ": its steps in order (--list: none run)"
        } else if strict {
            " (the firmware profile: a skip for want of an input fails)"
        } else {
            ""
        }
    );
    // the target directory, beside which what the run starts writes its temporary files
    let target = crate::util::workspace::target_dir(root).unwrap_or_else(|_| root.join("target"));
    let _temp = if list { Vec::new() } else { temporary_folder(&target) };
    // a tier that waits for the slot checks the data roots the environment names before it joins the line
    // (`crate::util::preflight`): a root set to a folder that does not exist is refused now, not after the wait
    if !list && takes_slot(&tier) {
        let mut missing = crate::util::preflight::Missing::default();
        crate::util::preflight::roots(&ngfxe_host::roots::process_env, &mut missing);
        if !missing.is_empty() {
            bail!("validate --tier {tier}: {}", missing.refusal());
        }
    }
    let mut r = Runner::new(root, list);
    // the slot, where the tier takes one: before its first row past the fast tier's, the tree then held to the key
    r.slot = slot_for(&tier, list, |what| {
        crate::util::slot::take_machine(root, what, &mut |l| println!("validate: slot: {l}"))
    });
    if !list || builds.is_some() || family.is_some() {
        println!(
            "validate: the per-build trial rows on {said}{}",
            family
                .as_deref()
                .map_or_else(String::new, |f| format!("; the rows of family {f} and of none"))
        );
    }
    r.family = family;
    r.builds = chosen;
    r.select = select;
    r.strict = strict;
    if !list {
        r.timings = Some(target.join("cargo-timings"));
    }
    if !list {
        // the record, written after every step from now on, under this run's key (with `--resume`: the last run's
        // passes under it taken)
        let key = record::this_run(root, &tier, r.family.as_deref(), r.builds.as_deref());
        let started = ngfxe_host::clock::unix_now()
            .map_or_else(|| String::from("unknown"), |s| ngfxe_host::clock::Utc(s).to_string());
        let run = RunRecord {
            tier: tier.clone(),
            key,
            started,
            t0,
        };
        if let Some(said) = r.begin(run, resume) {
            println!("{said}");
        }
        r.tree = Some(Box::new(|| record::tree(root)));
    }
    walk(&mut r, &tier)?;
    if list {
        println!("validate: tier `{tier}`: {} step(s)", r.steps.len());
        return Ok(true);
    }
    // the tree held to the run key's once more at the run's end: a run whose tree changed vouches for no one tree
    if r.moved.is_none()
        && let Some(why) = r.tree_moved()
    {
        println!(
            "validate: the tree changed during the run ({why}): its passes vouch for no one tree, and its record is not \
             resumed"
        );
        r.moved = Some(format!("at the run's end: {why}"));
    }
    r.let_slot_go();
    if strict {
        // the firmware profile: a step skipped for want of an input is a failure
        for st in &mut r.steps {
            if let Outcome::Skip(why) = &st.outcome {
                let why = format!("skipped in the firmware profile: {why}");
                println!("  FAILED  {}: {why}", st.name);
                st.outcome = Outcome::Fail(why);
            }
        }
    }
    let passed = r
        .steps
        .iter()
        .filter(|s| matches!(s.outcome, Outcome::Pass | Outcome::Noted(_)))
        .count();
    let failed: Vec<&StepResult> = r
        .steps
        .iter()
        .filter(|s| matches!(s.outcome, Outcome::Fail(_)))
        .collect();
    let skipped = r
        .steps
        .iter()
        .filter(|s| matches!(s.outcome, Outcome::Skip(_) | Outcome::Off(_) | Outcome::NotDue(_)))
        .count();
    // the slowest step this run ran: one taken from the record cost it nothing
    let slowest = r
        .steps
        .iter()
        .filter(|s| !s.from_record)
        .map(|s| s.secs)
        .fold(0.0_f64, f64::max);
    if !failed.is_empty() {
        println!(
            "failed: {}",
            failed.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")
        );
    }
    if !r.fewer.is_empty() {
        let said: Vec<String> = r
            .fewer
            .iter()
            .map(|f| {
                format!(
                    "{} {} ({} at {})",
                    f.key,
                    f.now,
                    f.then,
                    f.head.chars().take(12).collect::<String>()
                )
            })
            .collect();
        println!(
            "validate: FEWER tests than at the rows' last counts (a test removed, or no longer selected): {}",
            said.join(", ")
        );
    }
    let wall = t0.elapsed().as_secs_f64();
    println!(
        "validate: each step's wall-clock, CPU time, tests and the host's load in {}",
        r.write_steps(wall).display()
    );
    // the first step's warning once more, where the last line is read
    if r.steps.iter().any(|s| s.key == steps::COMMITS)
        && let Some(w) = crate::checks::commits::again(root)
    {
        println!("validate: warning: {w}");
    }
    let counts = Counts {
        passed,
        from_record: r
            .steps
            .iter()
            .filter(|s| s.from_record)
            .map(|s| s.key.as_str())
            .collect(),
        failed: failed.len(),
        skipped,
        wall,
        slowest,
        ran: r.steps.len(),
        left_out: r.left_out,
        not_run: r.not_run,
        stopped: r.stopped.as_deref(),
        moved: r.moved.is_some(),
    };
    println!("{}", last_line(&counts, &r.select));
    Ok(failed.is_empty() && r.stopped.is_none() && r.moved.is_none())
}

/// The hook's checks: the guard, SPDX, size and citations over the staged files; Prettier over the staged web files,
/// each from its own package's folder (`prettier`); and fmt over the working tree.
pub(crate) fn pre_commit(root: &Path) -> Result<bool> {
    let mut ok = true;
    ok &= guard::check(root, crate::util::tree::Source::Staged)?.print();
    ok &= spdx::check_spdx(root, crate::util::tree::Source::Staged)?.print();
    ok &= size::check_size(root, crate::util::tree::Source::Staged)?.print();
    ok &= crate::checks::citations::judge(root, crate::util::tree::Source::Staged)?.print();
    ok &= crate::gate::prettier::check_staged(root)?.print();
    let (fmt_ok, text) = crate::gate::fmt::run(root, true)?;
    if fmt_ok {
        println!("fmt: ok");
    } else {
        print!("{text}");
        println!("fmt: FAILED (run `cargo xtask fmt`)");
        ok = false;
    }
    if !ok {
        println!("pre-commit: refused");
    }
    Ok(ok)
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use ngfxe_testkit::scratch::TempDir;

    use super::{Counts, Options, Select, last_line, options, selection, slot_for, takes_slot};
    use crate::util::slot::{Holder, Slot};

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|a| (*a).to_owned()).collect()
    }

    /// The fast tier (and `--list`, and every tier but default and long) never takes the slot: it does not touch a
    /// held one. The default and long tiers take it lazily: nothing is taken when the run begins, and the run's rows
    /// take it at its first heavy row (`runner::slot_tests`).
    #[test]
    fn the_fast_tier_never_waits() {
        let scratch = TempDir::new("slot-fast").unwrap();
        let slot = Slot::at(scratch.path().to_path_buf(), Duration::from_millis(20));
        let me = |what: &str| Holder::here(what, Path::new("D:/w"));
        let _held = slot.take(&me("parity ab --base main"), None, &mut |_| {}).unwrap();
        let t0 = Instant::now();
        for (tier, list) in [
            ("fast", false),
            ("archive", false),
            ("parity", false),
            ("default", true),
            ("long", true),
        ] {
            let got = slot_for(tier, list, |_| panic!("{tier} takes the slot"));
            assert!(got.is_none(), "{tier} takes the slot");
        }
        for tier in ["default", "long"] {
            let asked = std::cell::Cell::new(false);
            let lazy = slot_for(tier, false, |what| {
                asked.set(true);
                slot.take(&me(what), None, &mut |_| {})
            });
            assert!(
                lazy.is_some() && !asked.get(),
                "{tier}: the slot is taken late, not when the run begins"
            );
        }
        assert!(t0.elapsed() < Duration::from_secs(1));
        assert!(takes_slot("default") && takes_slot("long") && !takes_slot("fast"));
    }

    #[test]
    fn the_options_are_read() {
        let o = options(&args(&[
            "--tier", "default", "--list", "--family", "tiku", "--builds", "all",
        ]));
        assert_eq!(
            o.ok(),
            Some(Options {
                tier: "default".to_owned(),
                list: true,
                family: Some("tiku".to_owned()),
                builds: Some("all".to_owned()),
                from: None,
                only: None,
                resume: false,
            })
        );
        assert_eq!(options(&[]).ok().map(|o| o.tier).as_deref(), Some("fast"));
        assert!(options(&args(&["--no-such-option"])).is_err());
        // the long tier is `--tier long`: no alias
        assert!(options(&args(&["--long"])).is_err());
    }

    /// The error's text, or a panic saying what passed.
    fn refusal<T: std::fmt::Debug>(r: anyhow::Result<T>) -> String {
        match r {
            Ok(v) => panic!("not refused: {v:?}"),
            Err(e) => e.to_string(),
        }
    }

    /// `--from KEY`, `--only KEY,…` and `--resume` are read; the two selections together, `--list` with `--resume` and
    /// a selection without a key are refused; a key that is no step of the tier is refused in words, the tier's keys
    /// said in order.
    #[test]
    fn from_and_only_are_read_and_an_unknown_key_refused() {
        let o = options(&args(&["--only", "a, c", "--resume"])).unwrap();
        assert_eq!(
            (o.only.clone(), o.from.clone(), o.resume),
            (Some(vec![String::from("a"), String::from("c")]), None, true)
        );
        assert_eq!(options(&args(&["--from", "b"])).unwrap().from.as_deref(), Some("b"));
        assert_eq!(
            refusal(options(&args(&["--from", "a", "--only", "b"]))),
            "validate: --from and --only each choose the steps: give one"
        );
        assert_eq!(
            refusal(options(&args(&["--list", "--resume"]))),
            "validate: --list runs nothing, so it resumes nothing: give --list or --resume"
        );
        for no_key in [
            &["--from"][..],
            &["--from", "--resume"],
            &["--only", ""],
            &["--only", " , "],
        ] {
            assert_eq!(
                refusal(options(&args(no_key))),
                format!("validate: {} needs a step's key (`--list` says them)", no_key[0])
            );
        }
        let keys: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
        assert_eq!(
            selection("tier `stub`", Some(String::from("b")), None, &keys).unwrap(),
            Select::From(String::from("b"))
        );
        assert_eq!(
            selection("tier `stub`", None, Some(keys[..1].to_vec()), &keys).unwrap(),
            Select::Only(vec![String::from("a")])
        );
        assert_eq!(
            refusal(selection("tier `stub`", Some(String::from("zz")), None, &keys)),
            "validate: `zz` is no step of tier `stub`; its steps' keys, in order: a, b, c"
        );
        assert_eq!(
            refusal(selection(
                "tier `stub`",
                None,
                Some(vec![String::from("a"), String::from("y"), String::from("z")]),
                &keys
            )),
            "validate: `y`, `z` are no step of tier `stub`; its steps' keys, in order: a, b, c"
        );
    }

    /// The last line without `--resume` or a selection is the plain one; a resumed run's counts and names the passes
    /// taken from the record; a selection's says what it left out.
    #[test]
    fn the_last_line_names_the_steps_from_the_record() {
        let counts = |from_record: Vec<&'static str>, left_out| Counts {
            passed: 3,
            from_record,
            failed: 1,
            skipped: 0,
            wall: 12.4,
            slowest: 4.2,
            ran: 4,
            left_out,
            not_run: 0,
            stopped: None,
            moved: false,
        };
        assert_eq!(
            last_line(&counts(vec![], 0), &Select::All),
            "validate: 3 passed, 1 failed, 0 skipped in 12 s (slowest step 4 s)"
        );
        assert_eq!(
            last_line(&counts(vec!["fmt", "clippy"], 0), &Select::All),
            "validate: 3 passed (2 from the record: fmt, clippy), 1 failed, 0 skipped in 12 s (slowest step 4 s)"
        );
        assert_eq!(
            last_line(&counts(vec![], 1), &Select::From(String::from("tests"))),
            "validate: 3 passed, 1 failed, 0 skipped in 12 s (slowest step 4 s); --from tests: 1 step before it not run"
        );
        assert_eq!(
            last_line(&counts(vec!["fmt"], 77), &Select::Only(vec![String::from("x")])),
            "validate: 3 passed (1 from the record: fmt), 1 failed, 0 skipped in 12 s (slowest step 4 s); --only: 4 of \
             the tier's 81 steps run"
        );
        // a stop: the steps it left unrun counted in the tier's, and why; a tree that moved: no pass
        let stopped = Counts {
            not_run: 2,
            stopped: Some("the tree changed while the run waited for the heavy-gate slot"),
            moved: true,
            ..counts(vec![], 77)
        };
        assert_eq!(
            last_line(&stopped, &Select::Only(vec![String::from("x")])),
            "validate: 3 passed, 1 failed, 0 skipped in 12 s (slowest step 4 s); --only: 4 of the tier's 83 steps run; \
             stopped, 2 steps not run: the tree changed while the run waited for the heavy-gate slot; the tree changed \
             during the run: not a pass"
        );
    }
}
