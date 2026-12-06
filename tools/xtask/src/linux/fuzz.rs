// SPDX-License-Identifier: MPL-2.0

//! `fuzz`: the fuzz smoke (the `long` tier's): every cargo-fuzz target of `tools/fuzz/ngfxe-fuzz-targets/` (a thin
//! `fuzz_target!` per parser entry point over `ngfxe-fuzz`'s harness of the same name) run for N seconds by libFuzzer,
//! debug assertions on, a crash's input kept; the report gives each target's executions and, for one that stopped, the
//! first line of why.
//!
//! cargo-fuzz needs a nightly and is Linux- and macOS-first, so the targets run where it works: natively on a
//! non-Windows host where `cargo +$NGFXE_FUZZ_TOOLCHAIN fuzz` answers (default `nightly`; `--host` tries it anywhere),
//! else in `tools/xtask/docker/Dockerfile`'s `fuzz` stage (the pinned nightly and cargo-fuzz; `tools/xtask/docker/fuzz.sh`);
//! otherwise the step is a loud skip naming both reasons. The corpora grow in `target/fuzz-corpus/` or the
//! `ngfxe-fuzz-corpus` volume, never in the tree. The same harnesses run on stable in every `fast` tier as
//! `ngfxe-fuzz`'s smoke test, so they cannot rot where libFuzzer never runs.

use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result, bail};

use crate::linux::engine::{self, StepLine};
use crate::util::report::Print as _;
use crate::util::{process::cargo, process::merged, process::runs, report::Report};

/// Seconds per target when neither `--secs` nor `NGFXE_FUZZ_SECS` says otherwise.
const DEFAULT_SECS: u64 = 30;

/// The cargo-fuzz targets' package, a workspace of its own beside its harness (cargo-fuzz's default `fuzz/` is no
/// folder of the tree, so every `cargo fuzz` is told where they are).
pub(crate) const TARGETS: &str = "tools/fuzz/ngfxe-fuzz-targets";

/// The targets: `tools/fuzz/ngfxe-fuzz-targets/fuzz_targets/*.rs`, sorted.
pub(crate) fn targets(root: &Path) -> Result<Vec<String>> {
    let dir = root.join(TARGETS).join("fuzz_targets");
    let mut v: Vec<String> = std::fs::read_dir(&dir)
        .with_context(|| format!("cannot list {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    v.sort();
    Ok(v)
}

fn toolchain() -> String {
    std::env::var(crate::util::env::FUZZ_TOOLCHAIN)
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "nightly".to_owned())
}

/// Why cargo-fuzz does not run natively here, or `None` when it does.
fn native_unavailable(force: bool) -> Option<String> {
    if cfg!(windows) && !force {
        return Some("cargo-fuzz is Linux- and macOS-first (`--host` tries it on Windows)".to_owned());
    }
    let tc = format!("+{}", toolchain());
    if runs(cargo().args([tc.as_str(), "fuzz", "--version"])) {
        None
    } else {
        Some(format!(
            "`cargo {tc} fuzz` does not run here (cargo-fuzz and a nightly: `cargo install cargo-fuzz`, `rustup \
             toolchain install nightly`; NGFXE_FUZZ_TOOLCHAIN names the nightly)"
        ))
    }
}

fn verdicts(r: &mut Report, targets: &[String], steps: &[StepLine], logs: &Path) {
    if let Some(s) = steps.iter().find(|s| s.name == "seeds" && s.rc != 0) {
        r.fail(format!(
            "the seeds were not written (rc={}): see {}",
            s.rc,
            logs.display()
        ));
    }
    match steps.iter().find(|s| s.name == "build") {
        Some(b) if b.rc != 0 => {
            r.fail(format!(
                "the targets do not build (rc={}): see {}",
                b.rc,
                logs.join("fuzz-build.log").display()
            ));
            return;
        }
        Some(b) => r.note(format!("the targets built in {} s", b.secs)),
        None => {}
    }
    for t in targets {
        let log = logs.join(format!("fuzz-{t}.log"));
        let (execs, finding) = std::fs::read(&log)
            .map(|b| libfuzzer_log(&String::from_utf8_lossy(&b)))
            .unwrap_or_default();
        let execs = execs.map_or_else(String::new, |n| format!(", {n} executions"));
        match steps.iter().find(|s| &s.name == t) {
            None => r.fail(format!("{t}: never ran (see {})", logs.display())),
            Some(s) if s.rc == 0 => r.note(format!("{t}: {} s{execs}, no crash", s.secs)),
            Some(s) => r.fail(format!(
                "{t}: libFuzzer stopped with rc={} after {} s{execs} — {} (see {}; the input in {})",
                s.rc,
                s.secs,
                finding.as_deref().unwrap_or("a crash, a leak or a timeout"),
                log.display(),
                logs.join("artifacts").join(t).display()
            )),
        }
    }
}

/// What libFuzzer's log of one target says: the inputs it ran (`-print_final_stats`' `stat::number_of_executed_units`)
/// and the first line of what stopped it — a sanitizer's or libFuzzer's `ERROR:` line (a crash, an allocation over
/// the limit, a leak, a timeout, an out-of-memory) or a panic's.
fn libfuzzer_log(text: &str) -> (Option<u64>, Option<String>) {
    let execs = text.lines().find_map(|l| {
        l.trim()
            .strip_prefix("stat::number_of_executed_units:")
            .and_then(|n| n.trim().parse().ok())
    });
    let finding = text.lines().find_map(|l| {
        // `==15716==ERROR: AddressSanitizer: requested allocation size …`, `==7== ERROR: libFuzzer: timeout after …`
        let error = l.find("ERROR: ").map(|at| l[at + 7..].trim());
        let panic = l.contains("panicked at").then(|| l.trim());
        error.or(panic).map(|s| s.chars().take(200).collect::<String>())
    });
    (execs, finding)
}

/// The targets run natively (cargo-fuzz on this host).
fn native(root: &Path, targets: &[String], secs: u64, echo: bool) -> Result<Report> {
    let mut r = Report::new("fuzz smoke");
    let logs = engine::out_dir(root, "fuzz")?;
    let tc = format!("+{}", toolchain());
    let mut steps = Vec::new();
    let corpora = root.join("target").join("fuzz-corpus");
    let t0 = Instant::now();
    let seeded = cargo()
        .args([
            "run",
            "--quiet",
            "--locked",
            "-p",
            "ngfxe-fuzz",
            "--bin",
            "ngfxe-fuzz-seeds",
            "--",
        ])
        .arg(&corpora)
        .args(targets)
        .current_dir(root)
        .output()
        .context("cannot run ngfxe-fuzz-seeds")?;
    steps.push(StepLine {
        name: "seeds".to_owned(),
        rc: seeded.status.code().unwrap_or(-1),
        secs: t0.elapsed().as_secs(),
    });
    let t0 = Instant::now();
    let build = cargo()
        .args([
            tc.as_str(),
            "fuzz",
            "build",
            "--fuzz-dir",
            TARGETS,
            "--debug-assertions",
        ])
        .current_dir(root)
        .output()
        .context("cannot run cargo fuzz build")?;
    let _ = std::fs::write(logs.join("fuzz-build.log"), merged(&build));
    steps.push(StepLine {
        name: "build".to_owned(),
        rc: build.status.code().unwrap_or(-1),
        secs: t0.elapsed().as_secs(),
    });
    if build.status.success() {
        for t in targets {
            let corpus = corpora.join(t);
            std::fs::create_dir_all(&corpus).with_context(|| format!("cannot create {}", corpus.display()))?;
            let t1 = Instant::now();
            let out = cargo()
                .args([
                    tc.as_str(),
                    "fuzz",
                    "run",
                    "--fuzz-dir",
                    TARGETS,
                    "--debug-assertions",
                    t.as_str(),
                ])
                .arg(&corpus)
                .args([
                    "--",
                    &format!("-max_total_time={secs}"),
                    "-rss_limit_mb=2048",
                    "-timeout=20",
                    "-print_final_stats=1",
                ])
                .current_dir(root)
                .output()
                .with_context(|| format!("cannot run cargo fuzz run {t}"))?;
            let _ = std::fs::write(logs.join(format!("fuzz-{t}.log")), merged(&out));
            let s = StepLine {
                name: t.clone(),
                rc: out.status.code().unwrap_or(-1),
                secs: t1.elapsed().as_secs(),
            };
            if echo {
                println!("fuzz: {:<24} rc={} ({} s)", s.name, s.rc, s.secs);
            }
            steps.push(s);
        }
    }
    r.note(format!("cargo-fuzz on this host ({tc})"));
    verdicts(&mut r, targets, &steps, &logs);
    Ok(r)
}

/// The targets run in the Docker image's `fuzz` stage.
fn in_docker(root: &Path, targets: &[String], secs: u64, echo: bool, version: &str) -> Result<Report> {
    let mut r = Report::new("fuzz smoke");
    let logs = engine::out_dir(root, "fuzz")?;
    let image = engine::fuzz_image();
    r.note(format!("in Docker {version}, {image}"));
    if echo {
        println!(
            "fuzz: building {image} (tools/xtask/docker/Dockerfile, stage fuzz); logs in {}",
            logs.display()
        );
    }
    if let Err(e) = engine::build_image(root, "fuzz", &image, &logs.join("image.log")) {
        r.fail(e);
        return Ok(r);
    }
    engine::write_file_list(root, &logs)?;
    let mut args = vec![secs.to_string()];
    args.extend(targets.iter().cloned());
    let (steps, _) = match engine::run_container(
        root,
        &image,
        "fuzz.sh",
        &args,
        &logs,
        &[
            ("ngfxe-fuzz-target", "/target"),
            ("ngfxe-cargo-registry", "/usr/local/cargo/registry"),
            ("ngfxe-fuzz-corpus", "/corpus"),
        ],
        |s| {
            if echo {
                println!("fuzz: {:<24} rc={} ({} s)", s.name, s.rc, s.secs);
            }
        },
    ) {
        Ok(x) => x,
        Err(e) => {
            r.fail(e);
            return Ok(r);
        }
    };
    if steps.iter().any(|s| s.name == "copy" && s.rc != 0) {
        r.fail(format!(
            "copying the tree failed (see {})",
            logs.join("container.log").display()
        ));
    }
    verdicts(&mut r, targets, &steps, &logs);
    Ok(r)
}

fn smoke(root: &Path, secs: u64, only: &[String], force_host: bool, echo: bool) -> Result<Report> {
    let mut all = targets(root)?;
    if all.is_empty() {
        let mut r = Report::new("fuzz smoke");
        r.fail("tools/fuzz/ngfxe-fuzz-targets/fuzz_targets holds no target");
        return Ok(r);
    }
    if !only.is_empty() {
        let unknown: Vec<&String> = only.iter().filter(|o| !all.contains(o)).collect();
        if !unknown.is_empty() {
            bail!("fuzz: no target {unknown:?} (the targets: {})", all.join(", "));
        }
        all.retain(|t| only.contains(t));
    }
    let Some(why_not_native) = native_unavailable(force_host) else {
        return native(root, &all, secs, echo);
    };
    match engine::daemon() {
        Ok(version) => in_docker(root, &all, secs, echo, &version),
        Err(why_not_docker) => {
            // what can still be proved here: the targets compile (stable; libFuzzer's C++ included)
            let t = Instant::now();
            let logs = engine::out_dir(root, "fuzz")?;
            let check = cargo()
                .args(["check", "--locked", "--bins", "--manifest-path"])
                .arg(root.join(TARGETS).join("Cargo.toml"))
                .current_dir(root)
                .output()
                .context("cannot run cargo check on tools/fuzz/ngfxe-fuzz-targets/")?;
            let _ = std::fs::write(logs.join("fuzz-check.log"), merged(&check));
            if !check.status.success() {
                let mut r = Report::new("fuzz smoke");
                r.fail(format!(
                    "the cargo-fuzz targets do not compile (see {})",
                    logs.join("fuzz-check.log").display()
                ));
                return Ok(r);
            }
            let why = format!(
                "{} targets compiled (cargo check of tools/fuzz/ngfxe-fuzz-targets/, {:.0} s) but not run: {why_not_native}; and \
                 {why_not_docker} (ngfxe-fuzz's stable smoke ran the harnesses in the fast tier)",
                all.len(),
                t.elapsed().as_secs_f64()
            );
            if engine::require_docker() {
                let mut r = Report::new("fuzz smoke");
                r.fail(format!("{why}; NGFXE_REQUIRE_DOCKER is set"));
                Ok(r)
            } else {
                Ok(Report::skip("fuzz smoke", &why))
            }
        }
    }
}

fn secs_from_env() -> u64 {
    std::env::var(crate::util::env::FUZZ_SECS)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .filter(|n| *n > 0)
        .unwrap_or(DEFAULT_SECS)
}

/// The `long` tier's step: every target for `NGFXE_FUZZ_SECS` (default 30) seconds.
pub(crate) fn gate(root: &Path) -> Result<Report> {
    smoke(root, secs_from_env(), &[], false, false)
}

const USAGE: &str = "usage: cargo xtask fuzz [--secs N] [--only A,B] [--host] [--list]";

/// `cargo xtask fuzz …`.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let mut secs = secs_from_env();
    let mut only: Vec<String> = Vec::new();
    let mut host = false;
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--list" => {
                for t in targets(root)? {
                    println!("{t}");
                }
                return Ok(true);
            }
            "--secs" => {
                secs = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .filter(|n| *n > 0)
                    .with_context(|| USAGE.to_owned())?;
            }
            "--only" => only.extend(
                it.next()
                    .with_context(|| USAGE.to_owned())?
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
            ),
            "--host" => host = true,
            other => bail!("fuzz: unknown option `{other}`\n{USAGE}"),
        }
    }
    Ok(smoke(root, secs, &only, host, true)?.print())
}

#[cfg(test)]
mod tests {
    use super::libfuzzer_log;

    #[test]
    fn a_targets_log_gives_its_executions_and_what_stopped_it() {
        let crashed = "#12408\tNEW    cov: 4744 ft: 7909 corp: 458/266Kb lim: 3072 exec/s: 4136 rss: 485Mb\n\
                       ==15716==ERROR: AddressSanitizer: requested allocation size 0x1224489122448989 exceeds maximum\n\
                       \x20   #0 0x5e650848d974 in malloc ??:?\n\
                       stat::number_of_executed_units: 12439\nstat::average_exec_per_sec:     4146\n\
                       Error: Fuzz target exited with exit status: 1\n";
        assert_eq!(
            libfuzzer_log(crashed),
            (
                Some(12439),
                Some(String::from(
                    "AddressSanitizer: requested allocation size 0x1224489122448989 exceeds maximum"
                ))
            )
        );
        let clean = "Done 43210 runs in 31 second(s)\nstat::number_of_executed_units: 43210\n";
        assert_eq!(libfuzzer_log(clean), (Some(43210), None));
        let panicked = "thread '<unnamed>' panicked at crates/x/src/lib.rs:7:9:\nindex out of bounds\n\
                        ==9== ERROR: libFuzzer: deadly signal\n";
        assert_eq!(
            libfuzzer_log(panicked).1.as_deref(),
            Some("thread '<unnamed>' panicked at crates/x/src/lib.rs:7:9:")
        );
        assert_eq!(libfuzzer_log(""), (None, None));
    }
}
