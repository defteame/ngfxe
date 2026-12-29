// SPDX-License-Identifier: MPL-2.0

//! `bench`: `tools/measure/ngfxe-bench`'s binary in the `measure` profile (release with debug info and fat LTO, what
//! ships, in `<target>/measure/`), its arguments as given and its exit code passed through. With no command it runs
//! `classes`: every speed class of `tools/measure/ngfxe-bench/classes.toml` as an interleaved A/B, the comparison named
//! by `--aa`, `--base`, `--wasm` or `--browser` (no default), printing CPU-time medians and B / A. `classes` and
//! `exact` are handed this tree's `ngfxe` (`--ngfxe`, built in the gate profile: [`ngfxe`]) to make the held states the
//! cache lacks.
//!
//! `--wasm` first builds the bench's wasm module by the web build's pipeline (`web::wasm_build::build_module`,
//! `profile.wasm-machine`) into `<target>/bench-wasm/`, then runs the classes natively against it under Node in 1
//! M-step calls (an early warning).
//!
//! `--browser` first makes the web build into `<target>/bench-web/`, then runs the busy classes natively against the
//! web app's core in headless Chrome (`tools/measure/ngfxe-bench/js/app.mjs`: the session in the core's worker,
//! sliced, unpaced; its floor 26 M steps/s).
//!
//! `--base REV` builds REV's `ngfxe-bench` in a temporary worktree (`crate::parity::worktree`) and runs `classes --base
//! <it>`: the base's machine against this tree's, each class gated at its A/A floor (`classes --aa` measures them).
//!
//! A separate binary, as `parity` is: xtask builds on every hook and must not pull the machine into that build, and a
//! measurement needs the optimised profile anyway.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result};
use ngfxe_testkit::scratch::TempDir;

use crate::ship::web;
use crate::util::process::cargo;
use crate::util::workspace;

/// The commands of `ngfxe-bench`; anything else is `classes`' options.
const COMMANDS: [&str; 4] = ["classes", "run", "ab", "exact"];

/// The commands that make held states, which `--ngfxe` hands the program that makes them.
const MAKERS: [&str; 2] = ["classes", "exact"];

/// The profile this tree's `ngfxe-bench` runs in: `<target>/measure/`, never `release/`.
pub(crate) const PROFILE: &str = "measure";

/// This tree's `ngfxe` (`--ngfxe`), with which `classes` and `exact` make the held states the cache lacks: the A/B's
/// gate-profile build (`crate::parity::ab::NGFXE`). A held state is the same whatever the profile, so no measure build
/// is needed.
///
/// # Errors
///
/// The build failed.
pub(crate) fn ngfxe(root: &Path) -> Result<PathBuf> {
    let (package, bin, profile) = crate::parity::ab::NGFXE;
    crate::parity::worktree::cargo_build(root, &workspace::target_dir(root)?, profile, package, bin)
}

/// Runs `ngfxe-bench` with `rest` (`classes` when `rest` names no command; `--wasm` builds the module first and hands
/// `classes` its directory, `--browser` the web build; `--base REV` builds that commit's `ngfxe-bench` in a temporary
/// worktree of its own and hands `classes` the binary: Rust against Rust); its exit code (0 done, 1 a failure or a
/// class under `--gate` or its A/A floor, 2 usage).
pub(crate) fn command(root: &Path, rest: &[String]) -> ExitCode {
    let mut args: Vec<String> = Vec::new();
    if rest.first().is_none_or(|c| !COMMANDS.contains(&c.as_str())) {
        args.push(String::from("classes"));
    }
    // the base's bench, built in a scratch folder dropped (removed) when the run ends
    let mut scratch: Option<TempDir> = None;
    let mut it = rest.iter();
    let mut kept: Vec<String> = Vec::new();
    while let Some(a) = it.next() {
        if a == "--base" {
            let Some(rev) = it.next() else {
                eprintln!("xtask: bench --base needs a revision");
                return ExitCode::from(2);
            };
            let built = TempDir::new("bench-base").map_err(anyhow::Error::msg).and_then(|d| {
                let d = scratch.insert(d);
                crate::parity::worktree::build_at(root, rev, "base", d.path(), ("ngfxe-bench", "ngfxe-bench", "bench"))
            });
            match built {
                Ok(b) => {
                    println!(
                        "xtask: bench --base: the base's ngfxe-bench at {} built in {:.0} s",
                        crate::parity::worktree::short(&b.commit),
                        b.seconds
                    );
                    kept.extend([String::from("--base"), b.exe.display().to_string()]);
                }
                Err(e) => {
                    eprintln!("xtask: bench --base {rev}: {e:#}");
                    return ExitCode::from(1);
                }
            }
        } else {
            kept.push(a.clone());
        }
    }
    run_bench(root, args, &kept)
}

/// [`command`] after `--base`: `args` so far, then `rest`.
fn run_bench(root: &Path, mut args: Vec<String>, rest: &[String]) -> ExitCode {
    for a in rest {
        if a == "--wasm" {
            match build_wasm(root) {
                Ok(dist) => args.extend([String::from("--wasm"), dist.display().to_string()]),
                Err(e) => {
                    eprintln!("xtask: bench --wasm: {e:#}");
                    return ExitCode::from(1);
                }
            }
        } else if a == "--browser" {
            let dist = match workspace::target_dir(root) {
                Ok(t) => t.join("bench-web"),
                Err(e) => {
                    eprintln!("xtask: bench --browser: {e:#}");
                    return ExitCode::from(1);
                }
            };
            let out = [String::from("build"), String::from("--out"), dist.display().to_string()];
            match web::build::command(root, &out) {
                Ok(true) => args.extend([String::from("--browser"), dist.display().to_string()]),
                Ok(false) => {
                    eprintln!("xtask: bench --browser: the web build's graph checks failed");
                    return ExitCode::from(1);
                }
                Err(e) => {
                    eprintln!("xtask: bench --browser: {e:#}");
                    return ExitCode::from(1);
                }
            }
        } else {
            args.push(a.clone());
        }
    }
    // the held states' program: this tree's `ngfxe`, unless one is named
    if args.first().is_some_and(|c| MAKERS.contains(&c.as_str())) && !args.iter().any(|a| a == "--ngfxe") {
        match ngfxe(root) {
            Ok(exe) => args.extend([String::from("--ngfxe"), exe.display().to_string()]),
            Err(e) => {
                eprintln!("xtask: bench: the held states' ngfxe: {e:#}");
                return ExitCode::from(1);
            }
        }
    }
    let status = cargo()
        .args([
            "run",
            "--quiet",
            "--profile",
            PROFILE,
            "--locked",
            "-p",
            "ngfxe-bench",
            "--",
        ])
        .args(&args)
        .current_dir(root)
        .status();
    match status {
        Ok(s) => ExitCode::from(crate::util::process::exit_code(s)),
        Err(e) => {
            eprintln!("xtask: error: cannot run cargo for ngfxe-bench: {e}");
            ExitCode::from(2)
        }
    }
}

/// The bench's wasm module: LLE mode in it, as the web core's LLE module has it (the LLE classes run in wasm too); a
/// harness, its names kept.
const WASM_MODULE: web::wasm_build::Module = web::wasm_build::Module {
    package: "ngfxe-bench",
    bin: "ngfxe-bench",
    features: &["--features", "dsp-lle,upp-omap1"],
    profile: "wasm-machine",
    out_name: "ngfxe_bench",
    opt_level: "-O3",
    strip: false,
};

/// The bench's wasm module in `<target>/bench-wasm/`: `ngfxe_bench.js` and `ngfxe_bench_bg.wasm`.
fn build_wasm(root: &Path) -> Result<PathBuf> {
    let target = workspace::target_dir(root)?;
    let tools = web::wasm_build::Tools::find(root, &target, true)?;
    if let Some(l) = tools.unchecked_wasm_opt() {
        println!("bench: {l}");
    }
    let dist = target.join("bench-wasm");
    web::wasm_build::build_module(root, &target, &WASM_MODULE, &dist, &tools)?;
    let version = &tools.version;
    match &tools.wasm_opt {
        Some((_, v)) => println!(
            "bench: the wasm module through wasm-bindgen {version} and {v} {}",
            WASM_MODULE.opt_level
        ),
        None => println!(
            "bench: the wasm module through wasm-bindgen {version}; no wasm-opt (NGFXE_WASM_OPT, PATH, \
             <target>/xtask-tools): as rustc left it"
        ),
    }
    // the page and its worker beside the module: a static folder a browser — an iPhone's Safari — opens to run a class
    // in its worker, the die and the held state picked from the device; the translator's second worker and its hook,
    // which the worker imports
    let js = root.join("tools").join("measure").join("ngfxe-bench").join("js");
    for f in [
        "index.html",
        "worker.mjs",
        "maker.mjs",
        "maker-hook.mjs",
        "maker-ring.mjs",
    ] {
        std::fs::copy(js.join(f), dist.join(f)).with_context(|| format!("cannot copy {f} into {}", dist.display()))?;
    }
    Ok(dist)
}
