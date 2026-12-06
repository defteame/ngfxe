// SPDX-License-Identifier: MPL-2.0

//! `docker`: the Linux leg of the gate (the `default` tier) — the workspace built, linted (clippy `-D warnings`) and
//! tested on Linux in the `rust:` image of the pinned toolchain ([`crate::util::workspace::TOOLCHAIN`],
//! `rust-toolchain.toml`'s: the images' tags are made from it, and a test holds the Dockerfiles' `FROM rust:` lines to
//! it), `tools/xtask/docker/Dockerfile`'s `linux` stage, by `tools/xtask/docker/linux-leg.sh`. The same image's `fuzz`
//! stage hosts `cargo xtask fuzz` ([`crate::linux::fuzz`]).
//!
//! Before anything, the daemon must answer `docker version` within the engine's probe (`crate::linux::engine`): a host
//! without Docker, or with a daemon that does not answer (Docker Desktop's engine stopped), skips the leg loudly with
//! that reason — a failure instead when `NGFXE_REQUIRE_DOCKER` is set. The tree goes in read-only (`/src`) with the
//! list of its files — tracked, and untracked but not ignored, as the lints see it — and is copied inside, so neither
//! the Windows tree nor its `target/` is touched; the copy is made a git work tree (`git init`), as every checkout is,
//! since the tools' refusals to write inside one are tested on the tree the tests run in. The Linux target directory
//! and the cargo registry are named volumes (`docker volume rm ngfxe-linux-target` reclaims the space). Logs:
//! `target/validate/linux-leg/`, one per step; the report carries `test`'s nextest summary with the tests that failed,
//! and `doc`'s totals. With `NGFXE_JOBS` set, the container gets that many CPUs.
//!
//! No package is left out of the Linux build: every crate builds there, and one that cannot is a finding to fix. The
//! image carries the desktop core's ALSA headers and the Tauri 2 programs' WebKitGTK 4.1, GTK 3 and libsoup 3; it has
//! no display and no GPU. Tests that need firmware or dies skip loudly inside.

use std::path::Path;
use std::time::Instant;

use anyhow::Result;

use super::engine::{build_image, daemon, linux_image, out_dir, require_docker, run_container, write_file_list};
use crate::util::report::Print as _;
use crate::util::report::Report;

/// The leg's steps, in `linux-leg.sh`'s order.
const LEG_STEPS: [&str; 5] = ["copy", "build", "clippy", "test", "doc"];

/// How many failed tests a summary names before it says how many more.
const NAMED_FAILURES: usize = 12;

/// What a step's log says it ran, for the report: `test`'s nextest summary (`1752 tests run: 1752 passed, 915
/// skipped`) with the tests that did not pass, as nextest lists them after it (`FAIL [   0.013s] ( 788/1752)
/// ngfxe-fw-cli::cli name`); `doc`'s totals over its `test result:` lines. `None` for the other steps, or a log that
/// got no further.
fn step_summary(step: &str, log: &str) -> Option<String> {
    match step {
        "test" => {
            let mut lines = log.lines();
            let summary = lines
                .by_ref()
                .find_map(crate::util::process::nextest_summary)?
                .to_owned();
            // `STATUS [ time] (n/N) binary test`: FAIL, TIMEOUT, SIGSEGV, LEAK-FAIL …
            let bad: Vec<&str> = lines
                .filter_map(|l| {
                    let l = l.trim_start();
                    let status = l.split_whitespace().next()?;
                    if !status.chars().all(|c| c.is_ascii_uppercase() || c == '-') {
                        return None;
                    }
                    let after = l.split_once("] (")?.1;
                    after.split_once(") ").map(|p| p.1.trim())
                })
                .collect();
            if bad.is_empty() {
                return Some(summary);
            }
            let mut names = bad.iter().take(NAMED_FAILURES).copied().collect::<Vec<_>>().join("; ");
            if bad.len() > NAMED_FAILURES {
                names.push_str(&format!("; and {} more", bad.len() - NAMED_FAILURES));
            }
            Some(format!("{summary} -- {names}"))
        }
        "doc" => {
            // `test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s`
            let (mut crates, mut passed, mut failed) = (0u32, 0u32, 0u32);
            for c in log.lines().filter_map(crate::util::process::libtest_counts) {
                crates += 1;
                passed += c.passed.unwrap_or(0);
                failed += c.failed.unwrap_or(0);
            }
            (crates > 0).then(|| format!("{passed} doc tests passed, {failed} failed, in {crates} crates"))
        }
        _ => None,
    }
}

/// The leg itself: the image, the file list, the container; a report with one note or finding per step.
fn leg(root: &Path, echo: bool) -> Result<Report> {
    let mut r = Report::new("Linux leg");
    let version = match daemon() {
        Ok(v) => v,
        Err(why) => {
            if require_docker() {
                r.fail(format!("{why}, and NGFXE_REQUIRE_DOCKER is set"));
                return Ok(r);
            }
            return Ok(Report::skip("Linux leg", &why));
        }
    };
    let out = out_dir(root, "linux-leg")?;
    let say = |s: &str| {
        if echo {
            println!("docker: {s}");
        }
    };
    say(&format!("Docker {version}; logs in {}", out.display()));
    r.note(format!("Docker {version}"));
    let t = Instant::now();
    let image = linux_image();
    say(&format!(
        "building {image} (tools/xtask/docker/Dockerfile, stage linux)"
    ));
    if let Err(e) = build_image(root, "linux", &image, &out.join("image.log")) {
        r.fail(e);
        return Ok(r);
    }
    r.note(format!("image {image} ready in {:.0} s", t.elapsed().as_secs_f64()));
    let n = write_file_list(root, &out)?;
    say(&format!("{n} files of the working tree go in"));
    let (steps, ok) = match run_container(
        root,
        &image,
        "linux-leg.sh",
        &[],
        &out,
        &[
            ("ngfxe-linux-target", "/target"),
            ("ngfxe-cargo-registry", "/usr/local/cargo/registry"),
        ],
        |s| say(&format!("{:<7} rc={} ({} s)", s.name, s.rc, s.secs)),
    ) {
        Ok(x) => x,
        Err(e) => {
            r.fail(e);
            return Ok(r);
        }
    };
    for want in LEG_STEPS {
        let log = out.join(format!("{want}.log"));
        match steps.iter().find(|s| s.name == want) {
            None => r.fail(format!(
                "{want}: never reported (see {})",
                out.join("container.log").display()
            )),
            Some(s) => {
                let said = std::fs::read(&log)
                    .ok()
                    .and_then(|b| step_summary(want, &String::from_utf8_lossy(&b)))
                    .map_or_else(String::new, |x| format!(": {x}"));
                if s.rc == 0 {
                    r.note(format!("{want}: ok in {} s{said}", s.secs));
                } else {
                    r.fail(format!(
                        "{want}: rc={} after {} s{said} (see {})",
                        s.rc,
                        s.secs,
                        log.display()
                    ));
                }
            }
        }
    }
    if !ok && r.failures.is_empty() {
        r.fail(format!(
            "the container failed (see {})",
            out.join("container.log").display()
        ));
    }
    Ok(r)
}

/// The `default` tier's step.
pub(crate) fn gate(root: &Path) -> Result<Report> {
    leg(root, false)
}

/// `cargo xtask docker [--probe]`: the Linux leg, its steps printed as they finish; `--probe` only asks the daemon.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let mut probe = false;
    for a in rest {
        match a.as_str() {
            "--probe" => probe = true,
            other => anyhow::bail!("docker: unknown option `{other}` (usage: cargo xtask docker [--probe])"),
        }
    }
    if probe {
        return Ok(match daemon() {
            Ok(v) => {
                println!("docker: the daemon answers: Docker {v}");
                true
            }
            Err(why) => {
                println!("docker: {why}");
                false
            }
        });
    }
    Ok(leg(root, true)?.print())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_summaries() {
        let test = "        PASS [   0.004s] (   1/1752) a::b one\n\
                    ────────────\n     Summary [  60.566s] 1752 tests run: 1750 passed, 2 failed, 915 skipped\n\
                    \x20       FAIL [   0.013s] ( 788/1752) ngfxe-fw-cli::cli ngfxe-fw: manifest create|verify\n\
                    \x20    TIMEOUT [  60.052s] (1752/1752) ngfxe-cli::peers what_a_phone_sends\n\
                    error: test run failed\n";
        assert_eq!(
            step_summary("test", test).as_deref(),
            Some(
                "1752 tests run: 1750 passed, 2 failed, 915 skipped -- ngfxe-fw-cli::cli ngfxe-fw: manifest \
                 create|verify; ngfxe-cli::peers what_a_phone_sends"
            )
        );
        assert_eq!(
            step_summary("test", "     Summary [   9.1s] 3 tests run: 3 passed, 1 skipped\n").as_deref(),
            Some("3 tests run: 3 passed, 1 skipped")
        );
        assert_eq!(
            step_summary("test", "   Compiling a v0.1.0\nerror: could not compile\n"),
            None
        );
        let doc = "   Doc-tests a\n\nrunning 1 test\ntest src/lib.rs - f (line 3) ... ok\n\n\
                   test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.1s\n\
                   \n   Doc-tests b\n\nrunning 0 tests\n\n\
                   test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
        assert_eq!(
            step_summary("doc", doc).as_deref(),
            Some("1 doc tests passed, 0 failed, in 2 crates")
        );
        assert_eq!(step_summary("build", "Finished"), None);
    }
}
