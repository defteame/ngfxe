// SPDX-License-Identifier: MPL-2.0

//! `phonetools`: the FBUS cable used by the real tools, gnokii 0.6.31 and Gammu 1.42 in their Docker kit
//! (`tools/xtask/docker/phonetools/`), against `ngfxe run --fbus-tcp` on each tested build. The leg itself is the
//! host-link test `hostlink_tools` (`tests/tests/hostlink_tools.rs`, whose header says what is checked), a test per
//! build.
//!
//! What stays here is orchestration: the Docker probe ([`crate::linux::engine::daemon`]; without an answering daemon
//! the leg is a loud skip, exit 77, a skip in `validate --tier long`, a failure under `NGFXE_REQUIRE_DOCKER`), and the
//! release build of `ngfxe` unless `--exe` names another binary (`NGFXE_LINK_EXE`). `--build` and `--keep` become
//! `NGFXE_LINK_BUILDS` and `NGFXE_LINK_KEEP`, their paths made absolute (the test runs in its package's folder). The
//! target runs whole with `--include-ignored`, and its exit status is the verdict.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};

/// The leg's trial: the trials' package and its test target, run whole, its ignored trials with the rest (what runs
/// it, for `check-scopes`).
pub(crate) const TRIAL: (&str, &str) = ("ngfxe-tests", "hostlink_tools");
/// The command's closing lines ([`command`] prints them).
const OK: &str = "phonetools: ok";
const FAILED: &str = "phonetools: FAILED: ";

/// How the leg ended.
pub(crate) enum Leg {
    /// Every check of every build held.
    Pass,
    /// Some did not: the summary.
    Fail(String),
    /// It could not run: why.
    Skip(String),
}

/// The whole leg: `only`'s builds (all when empty), the emulator `exe` (an `ngfxe` binary, which must be a file;
/// default: `ngfxe`, built in release), the runs' files in `keep` (default: temporary directories, removed); a relative
/// `exe` or `keep` is read against this process's directory. The trial's lines are printed as they come; its exit
/// status is the answer.
pub(crate) fn leg(root: &Path, only: &[String], exe: Option<PathBuf>, keep: Option<PathBuf>) -> Result<Leg> {
    let absolute = |p: PathBuf, what: &str| std::path::absolute(&p).with_context(|| format!("{what} {}", p.display()));
    let exe = exe.map(|e| absolute(e, "--exe")).transpose()?;
    if let Some(e) = exe.as_ref().filter(|e| !e.is_file()) {
        bail!("--exe {} is not a file", e.display());
    }
    let keep = keep.map(|k| absolute(k, "--keep")).transpose()?;
    let version = match crate::linux::engine::daemon() {
        Ok(v) => v,
        Err(why) if crate::linux::engine::require_docker() => {
            return Ok(Leg::Fail(format!("{why}, and NGFXE_REQUIRE_DOCKER is set")));
        }
        Err(why) => return Ok(Leg::Skip(why)),
    };
    println!("phonetools: Docker engine {version}");
    let exe = match exe {
        Some(e) => e,
        None => {
            let st = crate::util::process::cargo()
                .args(["build", "--release", "--locked", "-p", "ngfxe-cli", "--bin", "ngfxe"])
                .current_dir(root)
                .status()?;
            if !st.success() {
                bail!("cannot build ngfxe");
            }
            crate::util::workspace::target_dir(root)?
                .join("release")
                .join(format!("ngfxe{}", std::env::consts::EXE_SUFFIX))
        }
    };
    let mut c = crate::util::process::cargo();
    c.args(["test", "--quiet", "--locked", "-p", TRIAL.0, "--test", TRIAL.1, "--"])
        .args(["--include-ignored", "--test-threads=1"])
        .current_dir(root);
    crate::util::process::hand_corpus(&mut c, root);
    // the trial runs docker itself, and starts none without this: anonymous, as xtask's own docker calls are
    // (`linux::engine::engine`)
    c.env("DOCKER_CONFIG", crate::linux::engine::anonymous_config());
    c.env("NGFXE_LINK_EXE", &exe);
    // the command's own options, never the caller's variables
    if only.is_empty() {
        c.env_remove("NGFXE_LINK_BUILDS");
    } else {
        c.env("NGFXE_LINK_BUILDS", only.join(","));
    }
    if let Some(k) = &keep {
        c.env("NGFXE_LINK_KEEP", k);
    } else {
        c.env_remove("NGFXE_LINK_KEEP");
    }
    let status = c
        .status()
        .with_context(|| format!("cannot run cargo for {}", TRIAL.1))?;
    let ran = if only.is_empty() {
        String::from("every tested build")
    } else {
        only.join(", ")
    };
    Ok(if status.success() {
        Leg::Pass
    } else {
        Leg::Fail(format!(
            "gnokii/Gammu: the trial {} on {ran} failed ({status}): its lines above name the builds and the checks",
            TRIAL.1
        ))
    })
}

/// `cargo xtask phonetools [--build|-b B]... [--exe EXE] [--keep DIR]`: exit 0 passed, 1 failed, 2 usage, 77 skipped.
pub(crate) fn command(root: &Path, rest: &[String]) -> ExitCode {
    let mut only = Vec::new();
    let (mut exe, mut keep) = (None, None);
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match (a.as_str(), it.clone().next()) {
            ("--build" | "-b", Some(v)) => {
                only.push(v.clone());
                it.next();
            }
            ("--exe", Some(v)) => {
                exe = Some(PathBuf::from(v));
                it.next();
            }
            ("--keep", Some(v)) => {
                keep = Some(PathBuf::from(v));
                it.next();
            }
            _ => {
                eprintln!("usage: cargo xtask phonetools [--build|-b B]... [--exe EXE] [--keep DIR]");
                return ExitCode::from(2);
            }
        }
    }
    match leg(root, &only, exe, keep) {
        Ok(Leg::Pass) => {
            println!("{OK}");
            ExitCode::SUCCESS
        }
        Ok(Leg::Fail(why)) => {
            println!("{FAILED}{why}");
            ExitCode::from(1)
        }
        Ok(Leg::Skip(why)) => {
            println!("phonetools: SKIP: {why}");
            ExitCode::from(77)
        }
        Err(e) => {
            eprintln!("phonetools: error: {e:#}");
            ExitCode::from(2)
        }
    }
}
