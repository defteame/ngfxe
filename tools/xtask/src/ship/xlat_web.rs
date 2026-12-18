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
//! them, the legs no world feeds, each block and step of their programs held to a shadow interpreter: **the ARM-shaped
//! toy guest** over the browser executor in Node (the guest-neutral engine's proof: `run.mjs toy`), **the 80 K preset**
//! over it (a window past page 0: `run.mjs wide`), and in Node and in headless Chrome's worker (`browser.mjs`) **the
//! hardware extensions' bundles** (the coprocessor called from the generated code: `copr`) and the front end's **MMRs
//! read through a pointer in soft-dual packets** (`mmr`) and **conditional single repeats** (`rptcc`).
//! The default tier's step.
//!
//! `worlds [--only NAME,…] [--records N]` **makes the recorded worlds** both lockstep tests replay (this one and
//! `xlat_lockstep`): `ngfxe-lab worlds` (`tools/lab/ngfxe-lab`, built in the `gate` profile) runs LLE mode's machine
//! on each tested build's die to a stretch of each class the translator is held over — a call per codec and family,
//! the search or band scan, the idle screen, the start-up tune — records agent 1 there in LSD1 and writes each world as
//! `NGFXE_CACHE/xlat-worlds/<class>-<build>.xlw` (outside the tree). The machine is deterministic: a world made again
//! is byte-identical. Worlds made another way in that folder keep their names and stay.
//!
//! `run ARGS…` and `browser ARGS…` hand their arguments to `run.mjs` (Node: `gate|ab|warm|entry|toy|wide|copr|mmr|rptcc`;
//! Bun runs the same script) and `browser.mjs` (Chrome or WebKit: the same) on the built directory.

use std::fmt::Write as _;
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
    /// The legs no world feeds that ran: what each holds, its engine, whether it passed.
    pub(crate) programs: Vec<(&'static str, &'static str, bool)>,
}

impl Gate {
    pub(crate) fn summary(&self) -> String {
        format!(
            "the lockstep test's wasm half: {} world(s); {} ({} failed){}{}",
            self.worlds,
            if self.ran.is_empty() {
                String::from("no leg ran")
            } else {
                self.ran.join(" and ")
            },
            self.failed,
            self.programs_said(),
            if self.skipped.is_empty() {
                String::new()
            } else {
                format!("; skipped: {}", self.skipped.join("; "))
            }
        )
    }

    /// The legs no world feeds, each with the engines it ran in: "; the toy guest in Node: exact; the hardware
    /// extensions in Node and headless Chrome: exact", a failure named with its engine.
    fn programs_said(&self) -> String {
        let mut out = String::new();
        let mut seen: Vec<&str> = Vec::new();
        for &(who, _, _) in &self.programs {
            if seen.contains(&who) {
                continue;
            }
            seen.push(who);
            let runs: Vec<_> = self.programs.iter().filter(|p| p.0 == who).collect();
            let engines: Vec<&str> = runs.iter().map(|p| p.1).collect();
            let failed: Vec<&str> = runs.iter().filter(|p| !p.2).map(|p| p.1).collect();
            let _ = write!(
                out,
                "; {who} in {}: {}",
                engines.join(" and "),
                if failed.is_empty() {
                    String::from("exact")
                } else {
                    format!("FAILED in {}", failed.join(" and "))
                }
            );
        }
        out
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

/// The legs no world feeds: the leg (`run.mjs`'s and `browser.mjs`'s command), what it holds, and whether headless
/// Chrome runs it too (Node runs them all).
const PROGRAMS: [(&str, &str, bool); 5] = [
    ("toy", "the toy guest", false),
    ("wide", "the 80 K preset", false),
    ("copr", "the hardware extensions", true),
    ("mmr", "MMRs through a pointer", true),
    ("rptcc", "conditional repeats", true),
];

/// Node, and headless Chrome's worker: the engine's name in the lines and the driver that runs a leg in it.
const NODE: (&str, &str) = ("Node (V8)", "run.mjs");
const CHROME: (&str, &str) = ("headless Chrome", "browser.mjs");

/// Chrome not found for its legs: said once among the skipped.
fn no_chrome(g: &mut Gate) {
    let said = String::from("no Chrome for its legs (NGFXE_CHROME names one)");
    if !g.skipped.contains(&said) {
        g.skipped.push(said);
    }
}

/// A leg no world feeds in `engine` (`run.mjs` in Node, `browser.mjs` in headless Chrome): `kind`'s JSON line read back,
/// its lines kept under `who`, the leg recorded with whether it passed. None where Chrome is not found (said once in
/// the skipped).
fn program_leg(
    root: &Path,
    out: &Path,
    (engine, script): (&'static str, &str),
    (kind, who): (&str, &'static str),
    g: &mut Gate,
) -> Result<Option<bool>> {
    let o = crate::util::process::with_hands(&mut Command::new("node"))
        .arg(js_dir(root).join(script))
        .arg(out)
        .arg(kind)
        .current_dir(root)
        .output()
        .context("cannot run node")?;
    let text = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    if engine == CHROME.0 && text.contains("no Chrome found") {
        no_chrome(g);
        return Ok(None);
    }
    let v = text
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .find(|v| v["kind"] == kind);
    let ok = v.as_ref().is_some_and(|v| v["ok"].as_bool() == Some(true)) && o.status.success();
    if !ok {
        g.failed += 1;
    }
    g.programs.push((who, engine, ok));
    match &v {
        Some(v) if ok => {
            for l in v["lines"].as_array().into_iter().flatten().filter_map(|x| x.as_str()) {
                g.lines.push(format!("{engine} {who}, {l}"));
            }
        }
        Some(v) => g.lines.push(format!(
            "{engine} {who} FAILED -- {}",
            v["failed"].as_str().unwrap_or("?")
        )),
        None => g.lines.push(format!(
            "{engine} {who} gave no answer, exit {:?}; its output's tail:\n{}",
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
    Ok(Some(ok))
}

/// A driver's `gate-overrun` line as one line: the world not reported within the bound, and each request still in
/// flight with its status, its bytes so far and its length (a body that stops partway names itself).
fn overrun_said(leg: &str, over: &serde_json::Value) -> String {
    let flight: Vec<String> = over["network"]["in_flight"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            format!(
                "{} (from the {}, status {}, {} byte(s) of {})",
                r["url"].as_str().unwrap_or("?"),
                r["from"].as_str().unwrap_or("?"),
                r["status"]
                    .as_u64()
                    .map_or_else(|| String::from("none"), |s| s.to_string()),
                r["bytes"].as_u64().unwrap_or(0),
                r["length"]
                    .as_u64()
                    .map_or_else(|| String::from("no length"), |n| n.to_string()),
            )
        })
        .collect();
    format!(
        "{leg}: {} not reported within {} s; in flight then: {}",
        over["world"].as_str().unwrap_or("a world"),
        over["bound_ms"].as_u64().unwrap_or(0) / 1000,
        if flight.is_empty() {
            String::from("nothing")
        } else {
            flight.join(", ")
        }
    )
}

/// The gate's legs over the built `out`.
pub(crate) fn gate(root: &Path, out: &Path) -> Result<Gate> {
    let mut g = Gate {
        worlds: 0,
        ran: Vec::new(),
        skipped: Vec::new(),
        failed: 0,
        lines: Vec::new(),
        programs: Vec::new(),
    };
    // the legs no world feeds: the ARM-shaped toy guest over the browser executor (the guest-neutral engine's proof),
    // the 80 K preset, the hardware extensions' bundles and the front end's legs over it, in Node; those last three in
    // headless Chrome's worker too
    if has_program("node", &["--version"]) {
        for (kind, who, _) in PROGRAMS {
            program_leg(root, out, NODE, (kind, who), &mut g)?;
        }
        for (kind, who, _) in PROGRAMS.into_iter().filter(|p| p.2) {
            if program_leg(root, out, CHROME, (kind, who), &mut g)?.is_none() {
                break;
            }
        }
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
    for (leg, script) in [NODE, CHROME] {
        let o = crate::util::process::with_hands(&mut Command::new("node"))
            .arg(js_dir(root).join(script))
            .arg(out)
            .arg("gate")
            .arg(&worlds)
            .current_dir(root)
            .output()
            .context("cannot run node")?;
        let text = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
        if leg == CHROME.0 && text.contains("no Chrome found") {
            no_chrome(&mut g);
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
            // a world the driver cut at its bound: which, and what was in flight then, before the output's tail
            if let Some(over) = text
                .lines()
                .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
                .find(|v| v["kind"] == "gate-overrun")
            {
                g.lines.push(overrun_said(leg, &over));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_overrun_names_its_world_and_what_was_in_flight() {
        let url = "http://127.0.0.1:1/w/call-4.xlw";
        let over = serde_json::json!({
            "kind": "gate-overrun",
            "world": "call-4.xlw",
            "bound_ms": 300_000,
            "network": { "in_flight": [
                { "url": url, "from": "worker", "status": 200, "bytes": 4_194_304, "length": null },
            ] },
        });
        assert_eq!(
            overrun_said("headless Chrome", &over),
            format!(
                "{}{url}{}",
                "headless Chrome: call-4.xlw not reported within 300 s; in flight then: ",
                " (from the worker, status 200, 4194304 byte(s) of no length)"
            )
        );
        let quiet = serde_json::json!({
            "kind": "gate-overrun",
            "world": "w.xlw",
            "bound_ms": 60_000,
            "network": { "in_flight": [] },
        });
        assert_eq!(
            overrun_said("headless Chrome", &quiet),
            "headless Chrome: w.xlw not reported within 60 s; in flight then: nothing"
        );
    }
}
