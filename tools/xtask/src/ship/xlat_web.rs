// SPDX-License-Identifier: MPL-2.0

//! `xlat-web`: the translator's browser executor over the recorded worlds in a JavaScript engine
//! (`tools/lab/ngfxe-xlat-web`).
//!
//! `build [--out DIR]` makes the harness's module — `ngfxe-xlat-web` for `wasm32-unknown-unknown` in
//! `profile.wasm-machine` (the web core's), through `wasm-bindgen --target web` at the version `Cargo.lock` pins and
//! `wasm-opt -O3` when one is found, by the pipeline that builds the LLE module (`web::wasm_build::build_module`) — and copies its
//! page and drivers (`js/`) beside it,
//! into `<target>/xlat-web/` by default: the page a browser opens (`index.html`: a world picked from the device), the
//! drivers Node, Bun and a browser run (`run.mjs`, `browser.mjs`).
//!
//! `gate` is **the lockstep test's wasm half**: after `build`, every recorded world (`NGFXE_CACHE/xlat-worlds/*.xlw`,
//! outside the tree) through the harness's lockstep test — the interpreter's replay, then the translator's over the
//! wasm executor in lockstep with a shadow interpreter block by block and linked, coverage at least 98 %, a snapshot
//! mid-run byte-identical and the run resumed from it identical — in Node (V8) and in headless Chrome (the page's
//! module worker, as the web app runs its core). Each leg is skipped loudly without the worlds, Node or Chrome. Before
//! them, **the ARM-shaped toy guest** over the browser executor in Node (the guest-neutral engine's proof:
//! `run.mjs toy`, no world needed), **the 80 K preset** over it (a window past page 0: `run.mjs wide`, no world needed).
//! The default tier's step.
//!
//! `worlds [--only NAME,…] [--records N]` **makes the recorded worlds** both lockstep tests replay (this one and
//! `xlat_lockstep`): `ngfxe-lab worlds` (`tools/lab/ngfxe-lab`, built in the `gate` profile) runs LLE mode's machine
//! on each tested build's die to a stretch of each class the translator is held over — a call per codec and family,
//! the search or band scan, the idle screen, the start-up tune — records agent 1 there in LSD1 and writes each world as
//! `NGFXE_CACHE/xlat-worlds/<class>-<build>.xlw` (outside the tree). The machine is deterministic: a world made again
//! is byte-identical. Worlds made another way in that folder keep their names and stay.
//!
//! `run ARGS…` and `browser ARGS…` hand their arguments to `run.mjs` (Node: `gate|ab|warm|entry|toy|wide`; Bun runs the same
//! script) and `browser.mjs` (Chrome or WebKit) on the built directory.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::ship::web;
use crate::util::args::value;
use crate::util::process::has_program;

const USAGE: &str = "usage: cargo xtask xlat-web build [--out DIR] | gate [--out DIR] | worlds [--only NAME,...] \
                     [--records N] | run ARGS... | browser ARGS...";

/// The harness's package and binary.
const PACKAGE: &str = "ngfxe-xlat-web";
/// The harness's module (`ngfxe_xlat_web.js`, `ngfxe_xlat_web_bg.wasm`): its names kept.
const MODULE: web::wasm_build::Module = web::wasm_build::Module {
    package: PACKAGE,
    bin: PACKAGE,
    features: &[],
    profile: "wasm-machine",
    out_name: "ngfxe_xlat_web",
    opt_level: "-O3",
    strip: false,
};

/// Runs `xlat-web` with `rest`.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let out_arg = value(rest, "--out").map(PathBuf::from);
    let out = match out_arg {
        Some(o) => o,
        None => default_out(root)?,
    };
    match rest.first().map(String::as_str) {
        Some("build") => {
            build(root, &out)?;
            Ok(true)
        }
        Some("gate") => {
            build(root, &out)?;
            let g = gate(root, &out)?;
            for line in &g.lines {
                println!("xlat-web: {line}");
            }
            println!("xlat-web: {}", g.summary());
            Ok(g.failed == 0)
        }
        Some("worlds") => worlds(root, &rest[1..]),
        Some(cmd @ ("run" | "browser")) => {
            let script = js_dir(root).join(if cmd == "run" { "run.mjs" } else { "browser.mjs" });
            let status = Command::new("node")
                .arg(&script)
                .arg(&out)
                .args(&rest[1..])
                .current_dir(root)
                .status()
                .context("cannot run node")?;
            Ok(status.success())
        }
        _ => bail!("{USAGE}"),
    }
}

/// `worlds ARGS…`: `ngfxe-lab worlds` in the `gate` profile, its worlds into the gates' folder.
fn worlds(root: &Path, args: &[String]) -> Result<bool> {
    let out = crate::util::roots::cache_root()?.join("xlat-worlds");
    let status = crate::util::process::cargo()
        .args([
            "run",
            "--locked",
            "--profile",
            "gate",
            "-p",
            "ngfxe-lab",
            "--",
            "worlds",
            "--out",
        ])
        .arg(&out)
        .args(args)
        .current_dir(root)
        .status()
        .context("cannot run cargo")?;
    Ok(status.success())
}

/// `<target>/xlat-web`.
pub(crate) fn default_out(root: &Path) -> Result<PathBuf> {
    Ok(crate::util::workspace::target_dir(root)?.join("xlat-web"))
}

fn js_dir(root: &Path) -> PathBuf {
    root.join("tools").join("lab").join(PACKAGE).join("js")
}

/// Builds the harness's module and copies its page and drivers into `out`.
pub(crate) fn build(root: &Path, out: &Path) -> Result<()> {
    let target = crate::util::workspace::target_dir(root)?;
    let tools = web::wasm_build::Tools::find(root, &target, true)?;
    if let Some(l) = tools.unchecked_wasm_opt() {
        println!("xlat-web: {l}");
    }
    web::wasm_build::build_module(root, &target, &MODULE, out, &tools).context("xlat-web")?;
    match &tools.wasm_opt {
        Some((_, v)) => println!("xlat-web: {v} {}", MODULE.opt_level),
        None => {
            println!("xlat-web: no wasm-opt (NGFXE_WASM_OPT, <target>/xtask-tools): the module as wasm-bindgen left it")
        }
    }
    for e in std::fs::read_dir(js_dir(root)).context("cannot list the harness's js/")? {
        let p = e?.path();
        if p.is_file() {
            let name = p.file_name().context("a file without a name")?;
            std::fs::copy(&p, out.join(name)).with_context(|| format!("cannot copy {}", p.display()))?;
        }
    }
    println!("xlat-web: built into {}", out.display());
    Ok(())
}

/// What the lockstep test found.
pub(crate) struct Gate {
    /// The worlds' files.
    pub(crate) worlds: usize,
    /// The legs that ran, and those skipped (and why).
    pub(crate) ran: Vec<&'static str>,
    pub(crate) skipped: Vec<String>,
    /// Worlds that failed, over every leg.
    pub(crate) failed: usize,
    /// Each world's line, by leg.
    pub(crate) lines: Vec<String>,
    /// The toy guest's leg: whether it ran, and passed.
    pub(crate) toy: Option<bool>,
    /// The 80 K preset's leg: whether it ran, and passed.
    pub(crate) wide: Option<bool>,
}

impl Gate {
    pub(crate) fn summary(&self) -> String {
        format!(
            "the lockstep test's wasm half: {} world(s); {} ({} failed){}{}{}",
            self.worlds,
            if self.ran.is_empty() {
                String::from("no leg ran")
            } else {
                self.ran.join(" and ")
            },
            self.failed,
            match self.toy {
                Some(true) => "; the toy guest in Node: exact",
                Some(false) => "; the toy guest in Node: FAILED",
                None => "",
            },
            match self.wide {
                Some(true) => "; the 80 K preset in Node: exact",
                Some(false) => "; the 80 K preset in Node: FAILED",
                None => "",
            },
            if self.skipped.is_empty() {
                String::new()
            } else {
                format!("; skipped: {}", self.skipped.join("; "))
            }
        )
    }
}

/// The worlds' folder: `NGFXE_CACHE/xlat-worlds`.
fn worlds_dir() -> Option<PathBuf> {
    let d = crate::util::roots::cache_root().ok()?.join("xlat-worlds");
    let any = std::fs::read_dir(&d)
        .ok()?
        .filter_map(Result::ok)
        .any(|e| e.path().extension().is_some_and(|x| x == "xlw"));
    any.then_some(d)
}

/// A leg of `run.mjs` no world feeds, in Node: `kind`'s JSON line read back, its lines kept under `who`, whether it passed.
fn node_leg(root: &Path, out: &Path, kind: &str, who: &str, g: &mut Gate) -> Result<bool> {
    let o = crate::util::process::with_hands(&mut Command::new("node"))
        .arg(js_dir(root).join("run.mjs"))
        .arg(out)
        .arg(kind)
        .current_dir(root)
        .output()
        .context("cannot run node")?;
    let text = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    let v = text
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .find(|v| v["kind"] == kind);
    let ok = v.as_ref().is_some_and(|v| v["ok"].as_bool() == Some(true)) && o.status.success();
    if !ok {
        g.failed += 1;
    }
    match &v {
        Some(v) if ok => {
            for l in v["lines"].as_array().into_iter().flatten().filter_map(|x| x.as_str()) {
                g.lines.push(format!("Node (V8) {who}, {l}"));
            }
        }
        Some(v) => g.lines.push(format!(
            "Node (V8) {who} FAILED -- {}",
            v["failed"].as_str().unwrap_or("?")
        )),
        None => g.lines.push(format!(
            "Node (V8) {who} gave no answer, exit {:?}; its output's tail:\n{}",
            o.status.code(),
            text.lines()
                .rev()
                .take(12)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("\n")
        )),
    }
    Ok(ok)
}

/// The gate's legs over the built `out`.
pub(crate) fn gate(root: &Path, out: &Path) -> Result<Gate> {
    let mut g = Gate {
        worlds: 0,
        ran: Vec::new(),
        skipped: Vec::new(),
        failed: 0,
        lines: Vec::new(),
        toy: None,
        wide: None,
    };
    // the ARM-shaped toy guest over the browser executor (the guest-neutral engine's proof) and the 80 K preset over it:
    // Node, no world needed
    if has_program("node", &["--version"]) {
        g.toy = Some(node_leg(root, out, "toy", "the toy guest", &mut g)?);
        g.wide = Some(node_leg(root, out, "wide", "the 80 K preset", &mut g)?);
    }
    let Some(worlds) = worlds_dir() else {
        g.skipped.push(String::from(
            "no recorded worlds in NGFXE_CACHE/xlat-worlds (`cargo xtask xlat-web worlds` makes them from the dies)",
        ));
        return Ok(g);
    };
    g.worlds = std::fs::read_dir(&worlds)?
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "xlw"))
        .count();
    if !has_program("node", &["--version"]) {
        g.skipped.push(String::from("no Node on PATH"));
        return Ok(g);
    }
    for (leg, script) in [("Node (V8)", "run.mjs"), ("headless Chrome", "browser.mjs")] {
        let o = crate::util::process::with_hands(&mut Command::new("node"))
            .arg(js_dir(root).join(script))
            .arg(out)
            .arg("gate")
            .arg(&worlds)
            .current_dir(root)
            .output()
            .context("cannot run node")?;
        let text = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
        if leg == "headless Chrome" && text.contains("no Chrome found") {
            g.skipped
                .push(String::from("no Chrome for its leg (NGFXE_CHROME names one)"));
            continue;
        }
        g.ran.push(leg);
        let mut seen = 0;
        for l in text.lines() {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(l) else {
                continue;
            };
            if v["kind"] == "gate" {
                seen += 1;
                let ok = v["ok"].as_bool() == Some(true);
                if !ok {
                    g.failed += 1;
                }
                let lines: Vec<&str> = v["lines"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|x| x.as_str()).collect())
                    .unwrap_or_default();
                g.lines.push(format!(
                    "{leg} {}: {} in {:.1} s{}",
                    v["file"].as_str().unwrap_or("?"),
                    if ok { "ok" } else { "FAILED" },
                    v["s"].as_f64().unwrap_or(0.0),
                    if ok {
                        format!(" -- {}", lines.get(2).copied().unwrap_or_default())
                    } else {
                        format!(" -- {}", v["failed"].as_str().unwrap_or("?"))
                    }
                ));
            }
        }
        if seen < g.worlds || !o.status.success() {
            if seen < g.worlds {
                g.failed += g.worlds - seen;
            }
            g.lines.push(format!(
                "{leg}: {seen} of {} world(s) reported, exit {:?}; its output's tail:\n{}",
                g.worlds,
                o.status.code(),
                text.lines()
                    .rev()
                    .take(12)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join("\n")
            ));
        }
    }
    Ok(g)
}
