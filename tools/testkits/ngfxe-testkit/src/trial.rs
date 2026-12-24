// SPDX-License-Identifier: MPL-2.0

//! Loud skips.
//!
//! Rust has no "skipped" status and an early `return` in a `#[test]` reports `ok`, so trials that need the corpus or
//! the installers are `libtest-mimic` trials in a `harness = false` test target. A trial whose input is absent is
//! registered as *ignored* with the reason in its name (nextest and libtest count it as skipped); with
//! `NGFXE_REQUIRE_CORPUS` set (the firmware tier) it fails instead; forced to run anyway (`--include-ignored`), it
//! fails, because a firmware test that passes without firmware is a bug. A root that is set but broken always fails. A
//! trial that ran zero checks fails.
//!
//! **Which skip a trial takes** (`tests/README.md`, "Loud skips"): a trial over the corpus, a data root or a die, and a
//! trial named at run time (one a build, a file, an input), is one of this module's ([`absent`], [`root_trial`],
//! [`on_die`]). The early return — [`skip`]: a `SKIP` line, then `ok` — is for a `#[test]` of a fixed name whose missing
//! input is a host's tool (Node, a browser, WebView2, openssl, a camera, a CPU feature), in a test a `cargo xtask
//! validate` step runs: the step's line names it and counts the step as skipped, and with `NGFXE_REQUIRE_CORPUS` set the
//! skip fails. The `--ignored` gate tests over each build's die or package keep it for those too (the README says why;
//! [`root_or_skip`]). [`say`] writes such a line, or a trial's report, on stderr past the harness's capture.

use std::fmt::Debug;
use std::process::ExitCode;

pub use libtest_mimic::{Arguments, Conclusion, Failed, Trial};

use crate::corpus::{CacheError, Corpus, Root};

/// Whether absent inputs must fail (the firmware tier): `NGFXE_REQUIRE_CORPUS` on, by the host's rule.
pub use ngfxe_host::roots::require_inputs;

/// Whether a switch is on: set, and not `0` (the host's rule, for a crate that reaches the host through the kit only).
pub use ngfxe_host::roots::flag;

/// Writes `line` to stderr past the test harness's output capture: a trial's line (a loud skip's, a report's) shows in
/// `cargo test`'s output for a passing test too; nextest keeps it in the test's output.
#[allow(
    clippy::disallowed_methods,
    reason = "a trial's own line on stderr, past the harness's capture (the point of a loud skip)"
)]
pub fn say(line: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr().lock(), "{line}");
}

/// Skips the `#[test]` `test` for `reason`, before it returns early: `SKIP <test>: <reason>` on stderr ([`say`]), the one
/// form `cargo xtask validate` reads, or a panic under [`require_inputs`].
///
/// # Panics
///
/// When skips are failures.
pub fn skip(test: &str, reason: &str) {
    assert!(
        !require_inputs(),
        "{test}: input absent ({reason}) and NGFXE_REQUIRE_CORPUS is set"
    );
    say(&format!("SKIP {test}: {reason}"));
}

/// The data root `root`, which holds `rel`, for the `#[test]` `test`; without the root or the file `None` after a
/// [`skip`].
///
/// # Panics
///
/// When the root is set but broken, and when skips are failures.
#[must_use]
pub fn root_or_skip(test: &str, root: Root, rel: &str) -> Option<Corpus> {
    let name = root.canonical();
    let reason = match Corpus::open(root) {
        Ok(Some(c)) if c.has(rel) => return Some(c),
        Ok(Some(_)) => format!("no {rel} under {name}"),
        Ok(None) => format!("{name} is not set"),
        Err(e) => panic!("{test}: {name}: {e}"),
    };
    skip(test, &reason);
    None
}

/// Counts the checks a trial makes; [`Checks::finish`] fails a trial that made none.
#[derive(Debug)]
pub struct Checks {
    name: String,
    ran: usize,
}

impl Checks {
    /// Checks of trial `name`.
    #[must_use]
    pub fn new(name: &str) -> Self {
        Checks {
            name: name.to_owned(),
            ran: 0,
        }
    }

    /// Checks `got == want`.
    ///
    /// # Errors
    /// A [`Failed`] naming the check and both values.
    pub fn eq<T: PartialEq + Debug>(&mut self, what: &str, got: T, want: T) -> Result<(), Failed> {
        self.ran += 1;
        if got == want {
            Ok(())
        } else {
            Err(Failed::from(format!(
                "{}: {what}: got {got:?}, want {want:?}",
                self.name
            )))
        }
    }

    /// Checks a condition.
    ///
    /// # Errors
    /// A [`Failed`] naming the check.
    pub fn ok(&mut self, what: &str, cond: bool) -> Result<(), Failed> {
        self.ran += 1;
        if cond {
            Ok(())
        } else {
            Err(Failed::from(format!("{}: {what}: does not hold", self.name)))
        }
    }

    /// How many checks ran.
    #[must_use]
    pub fn count(&self) -> usize {
        self.ran
    }

    /// Ends the trial.
    ///
    /// # Errors
    /// A [`Failed`] when no check ran.
    pub fn finish(self) -> Result<(), Failed> {
        if self.ran == 0 {
            Err(Failed::from(format!("{}: ran zero checks", self.name)))
        } else {
            Ok(())
        }
    }
}

/// A trial whose input is absent: ignored with the reason in its name, or failing under [`require_inputs`].
#[must_use]
pub fn absent(name: &str, reason: &str) -> Trial {
    let label = format!("{name} [absent: {reason}]");
    if require_inputs() {
        let why = format!("input absent ({reason}) and NGFXE_REQUIRE_CORPUS is set");
        Trial::test(label, move || Err(Failed::from(why)))
    } else {
        Trial::test(label, || {
            Err(Failed::from("input absent, but the trial was forced to run"))
        })
        .with_ignored_flag(true)
    }
}

/// A trial over a die that is not to be had ([`crate::corpus::die_or_why`]'s or [`crate::corpus::dies_root`]'s
/// error): [`absent`] with the resolver's reason, or failed when the cache root is broken (`NGFXE_CACHE` naming no
/// directory), as a broken data root fails.
#[must_use]
pub fn no_die(name: &str, why: &CacheError) -> Trial {
    match why {
        CacheError::Usage(msg) => {
            let msg = msg.clone();
            Trial::test(name, move || Err(Failed::from(msg)))
        }
        CacheError::Unavailable(reason) => absent(name, reason),
    }
}

/// A trial over the die of `build` ([`crate::corpus::die_or_why`]): without it [`no_die`] (absent with the resolver's
/// reason, or failed on a broken cache root); with it `body` runs with a [`Checks`] that must record at least one
/// check, the trial registered ignored when `ignored` (an absent one is ignored or failing on its own terms). Both
/// carry the cache's kind (`[NGFXE_CACHE]` before the name), as a data root's trial carries its root's
/// ([`root_trial`]): the tiers' filters see a die-backed trial whether or not its die is there.
#[must_use]
pub fn on_die<F>(name: &str, build: &str, ignored: bool, body: F) -> Trial
where
    F: FnOnce(&mut Checks) -> Result<(), Failed> + Send + 'static,
{
    let t = match crate::corpus::die_or_why(build) {
        Err(e) => no_die(name, &e),
        Ok(_) => {
            let n = name.to_owned();
            Trial::test(name, move || {
                let mut checks = Checks::new(&n);
                body(&mut checks)?;
                checks.finish()
            })
            .with_ignored_flag(ignored)
        }
    };
    t.with_kind(Root::Cache.canonical())
}

/// A trial over files of a data root: absent root or files → [`absent`]; a broken root → failed; otherwise `body`
/// runs with the root and a [`Checks`] that must record at least one check.
#[must_use]
pub fn root_trial<F>(name: &str, root: Root, needs: &[&str], body: F) -> Trial
where
    F: FnOnce(&Corpus, &mut Checks) -> Result<(), Failed> + Send + 'static,
{
    match Corpus::open(root) {
        Err(e) => {
            let msg = e.to_string();
            Trial::test(name, move || Err(Failed::from(msg)))
        }
        Ok(None) => absent(name, root.canonical()),
        Ok(Some(c)) => {
            if let Some(missing) = needs.iter().find(|r| !c.has(r)) {
                return absent(name, &format!("{} lacks {missing}", root.canonical()));
            }
            let n = name.to_owned();
            Trial::test(name, move || {
                let mut checks = Checks::new(&n);
                body(&c, &mut checks)?;
                checks.finish()
            })
            .with_kind(root.canonical())
        }
    }
}

/// Runs `trials` as a test binary's `main` and exits with the harness's status.
pub fn run(trials: Vec<Trial>) -> ! {
    let args = Arguments::from_args();
    libtest_mimic::run(&args, trials).exit()
}

/// The job quota firmware trials obey: `NGFXE_JOBS`, else the machine's cores. A value that is not a positive number
/// counts as unset.
#[must_use]
pub fn jobs() -> usize {
    ngfxe_host::roots::jobs()
        .ok()
        .flatten()
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, std::num::NonZero::get))
}

/// Runs `trials` like [`run`], but at most [`jobs`] at a time unless the command line says otherwise
/// (`--test-threads`): trials that each decode a whole firmware package stay inside the job quota.
pub fn run_within_jobs(trials: Vec<Trial>) -> ! {
    libtest_mimic::run(&within_jobs(Arguments::from_args()), trials).exit()
}

/// Runs `trials` under `args`, a program's own command line parsed by it (the lab's, an instrument's runs), at most
/// [`jobs`] at a time unless they say otherwise (`--test-threads`), as [`run_within_jobs`]: the harness's status as the
/// program's exit code.
#[must_use]
pub fn run_args_within_jobs(args: Arguments, trials: Vec<Trial>) -> ExitCode {
    libtest_mimic::run(&within_jobs(args), trials).exit_code()
}

/// `args` with the job quota ([`jobs`]) where they name no `--test-threads`.
fn within_jobs(mut args: Arguments) -> Arguments {
    if args.test_threads.is_none() {
        args.test_threads = Some(jobs());
    }
    args
}

/// Whether an archive tier runs: its own switch `var` is set to something other than `0`, or every loud skip must
/// fail ([`require_inputs`]). Otherwise its trials are registered ignored, so that `--include-ignored` runs them.
#[must_use]
pub fn archive_tier(var: &str) -> bool {
    require_inputs() || flag(var)
}

#[cfg(test)]
mod tests {
    use super::{CacheError, Checks, no_die, on_die};

    #[test]
    fn a_die_trial_carries_the_cache_s_kind_and_a_broken_cache_root_fails() {
        let t = on_die("t", "no-such-build-v0000", false, |c| c.ok("ran", true));
        assert_eq!(t.kind(), "NGFXE_CACHE", "without its die too");
        let broken = no_die(
            "t",
            &CacheError::Usage("`NGFXE_CACHE` is set to Z:/gone but that is not a directory".into()),
        );
        assert_eq!((broken.name(), broken.has_ignored_flag()), ("t", false));
        let absent = no_die("t", &CacheError::Unavailable("no die for x".into()));
        assert_eq!(absent.name(), "t [absent: no die for x]");
    }

    #[test]
    fn zero_checks_fail_and_failures_name_the_check() {
        assert!(Checks::new("t").finish().is_err());
        let mut c = Checks::new("t");
        c.eq("size", 3, 3).unwrap();
        let e = c.eq("sha", "a", "b").unwrap_err();
        assert!(format!("{e:?}").contains("sha"));
        assert!(c.ok("cond", false).is_err());
        assert_eq!(c.count(), 3);
        assert!(c.finish().is_ok());
    }
}
