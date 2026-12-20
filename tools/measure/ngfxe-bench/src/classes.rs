// SPDX-License-Identifier: MPL-2.0

//! `classes`: every speed class (`tools/measure/ngfxe-bench/classes.toml`) as an interleaved A/B of CPU time from the
//! same held snapshot over the same stretch. The table gives the medians and B's speed as a multiple of A's: the median
//! of the rounds' ratios, which a change of the host's load between rounds cannot move ([`AbResult::paired`]), beside
//! the ratio of the two sides' medians. The mode names the sides; there is no default. The held states are `ngfxe
//! run`'s ([`crate::prep`]).
//!
//! With `--wasm DIR` the sides are the Rust machine natively (A, `run`) and the same machine in wasm under Node (B,
//! `js/run.mjs` on the module `cargo xtask bench --wasm` built into DIR, stepped in 1 M-step calls): the early
//! warning, the busy classes against 30 M steps/s, reported rather than gated.
//!
//! With `--browser DIST` the sides are the Rust machine natively (A, `run`) and the web app's core in headless Chrome
//! (B, `js/app.mjs` on the build `cargo xtask web` left in DIST: the app's page, its core's probe). B is the
//! session as the app runs a phone: in the core's dedicated worker, in slices of 1 M steps with a `MessageChannel`
//! yield between them, but unpaced. The busy classes are measured against 26 M steps/s, reported rather than gated.
//! B's CPU time is its renderer processes', so a change of the host's load moves it less than wall time; its wall time
//! is the worker's own.
//!
//! Rust against Rust: **`--aa`** runs this binary on both sides — the A/A calibration, each
//! class's floor at its A/A 5th percentile, written to the floors file ([`crate::calib`]); **`--base EXE`** runs a
//! base commit's `ngfxe-bench` as A against this binary as B, each class's paired median gated at its floor. Every
//! run's deterministic proxy ([`crate::machine::Proxy`]) is read beside its timing: the same in every run of a class
//! under `--aa` (else the machine is not deterministic, a failure), compared count for count under `--base`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::ab::{self, AbResult, Cmd};
use crate::calib::{self, Calibration};
use crate::class_file::{Class, Classes};
use crate::prep;
use ngfxe_trial_builds::held;

/// The absolute floors (on a quiet host), in M steps/s: natively a busy class and an idle one; in wasm under Node a
/// busy class (the early warning).
const FLOOR_BUSY: f64 = 39.0;
const FLOOR_IDLE: f64 = 1000.0;
const FLOOR_WASM_BUSY: f64 = 30.0;
/// The browser's floor: the browser in the worker placement, every busy class.
const FLOOR_BROWSER_BUSY: f64 = 26.0;
/// LLE mode's floors natively, in M steps/s: a busy class at real time (26 M steps a guest second; the call's floor,
/// the others reported against it), a sleeping one at ten times real time.
const FLOOR_LLE_BUSY: f64 = 26.0;
const FLOOR_LLE_IDLE: f64 = 260.0;

/// What `classes` says when no comparison is named.
pub(crate) const NO_COMPARISON: &str = "usage: classes needs a comparison: --aa (the A/A calibration), --base EXE \
     (a base commit's bench against this one), --wasm DIR or --browser DIST";

/// One class's result.
#[derive(Clone, Debug)]
pub(crate) struct Row {
    /// The class.
    pub(crate) class: Class,
    /// Its A/B.
    pub(crate) ab: AbResult,
    /// The option a base's `run` refused when making the class's held state: the class ran on the head alone, not
    /// compared.
    pub(crate) no_base: Option<String>,
    /// The pair the base ran without (`--net time=off`, which a base from before the network's time refuses: its
    /// network gives none), making its own held state and in its runs ([`prep::BaseOwn::MadeWithoutTime`]).
    pub(crate) base_without: Option<String>,
}

/// The wasm side: the module's directory, how Node is started, the steps a call.
#[derive(Clone, Debug)]
pub(crate) struct Wasm {
    /// Where `cargo xtask bench --wasm` put `ngfxe_bench.js` and `ngfxe_bench_bg.wasm`.
    pub(crate) dist: PathBuf,
    /// The Node executable.
    pub(crate) node: PathBuf,
    /// Steps a call from JavaScript (1 M).
    pub(crate) call: u64,
}

/// The browser side: the web build's directory and how Node is started (`js/app.mjs` drives Chrome).
#[derive(Clone, Debug)]
pub(crate) struct Browser {
    /// Where `cargo xtask web` put the web build (the web app in its `app/`).
    pub(crate) dist: PathBuf,
    /// The Node executable.
    pub(crate) node: PathBuf,
}

/// What `classes` was asked.
#[derive(Clone, Debug)]
pub(crate) struct Ask {
    /// The classes file.
    pub(crate) file: PathBuf,
    /// Only these classes (empty: all).
    pub(crate) only: Vec<String>,
    /// Rounds of A then B.
    pub(crate) reps: usize,
    /// The ratio every class must reach (`--gate`), if any.
    pub(crate) gate: Option<f64>,
    /// Where to write the table as JSON too.
    pub(crate) json: Option<PathBuf>,
    /// Print every run.
    pub(crate) verbose: bool,
    /// The native machine against its wasm build.
    pub(crate) wasm: Option<Wasm>,
    /// The native machine against the web build's machine worker in headless Chrome.
    pub(crate) browser: Option<Browser>,
    /// A/A: this binary on both sides, the calibration.
    pub(crate) aa: bool,
    /// A: this `ngfxe-bench` (a base commit's), B: this binary.
    pub(crate) base: Option<PathBuf>,
    /// The floors file: written by `--aa`, read by `--base` (default [`floors_path`]).
    pub(crate) floors: Option<PathBuf>,
    /// The built `ngfxe` that makes the held states the cache lacks (`--ngfxe`; [`crate::prep`]).
    pub(crate) ngfxe: Option<PathBuf>,
}

/// Where the floors live by default: `<cache>/bench/aa-floors.json` (a host's measurement, never in git).
///
/// # Errors
///
/// No cache root.
pub(crate) fn floors_path() -> Result<PathBuf, String> {
    Ok(ngfxe_testkit::corpus::cache_root()
        .map_err(|e| e.to_string())?
        .join("bench")
        .join("aa-floors.json"))
}

/// What a class's runs' wait-loop lines say ([`crate::machine::Proxy::waitloop`]): a side whose counts are marked
/// compared and differ is a finding; counts that follow the translator's compiler thread are reported as a range, never
/// compared. `None` when no run printed one.
fn waitloop_note(r: &AbResult, sides: &Sides) -> Option<(String, bool)> {
    let side = |name: &str, v: &[Option<(String, bool)>]| -> Option<(String, bool)> {
        let lines: Vec<&(String, bool)> = v.iter().flatten().collect();
        let first = lines.first()?;
        if lines.iter().all(|(_, compared)| *compared) {
            return Some(match lines.iter().position(|l| l.0 != first.0) {
                None => (format!("{name} {}", first.0), false),
                Some(k) => (
                    format!(
                        "{name}'s runs differ -- NOT DETERMINISTIC: run {} printed {}, run 1 {}",
                        k + 1,
                        lines[k].0,
                        first.0
                    ),
                    true,
                ),
            });
        }
        // reported: each count's range over the runs
        let mut ranges: Vec<(String, u64, u64)> = Vec::new();
        for (l, _) in &lines {
            for (k, v) in l.split_whitespace().filter_map(|w| w.split_once('=')) {
                let Ok(v) = v.parse::<u64>() else { continue };
                match ranges.iter_mut().find(|(n, _, _)| n == k) {
                    Some(e) => (e.1, e.2) = (e.1.min(v), e.2.max(v)),
                    None => ranges.push((k.to_owned(), v, v)),
                }
            }
        }
        let text = ranges
            .iter()
            .map(|(k, lo, hi)| {
                if lo == hi {
                    format!("{k}={lo}")
                } else {
                    format!("{k}={lo}..{hi}")
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        Some((
            format!("{name} {text} (reported, not compared: the compiler thread's timing)"),
            false,
        ))
    };
    let (a, b) = (side(sides.a, &r.a_wait), side(sides.b, &r.b_wait));
    let finding = a.as_ref().is_some_and(|x| x.1) || b.as_ref().is_some_and(|x| x.1);
    let parts: Vec<String> = [a, b].into_iter().flatten().map(|x| x.0).collect();
    (!parts.is_empty()).then(|| (format!("wait-loop skip: {}", parts.join("; ")), finding))
}

/// What a class's runs' proxies say: one line, and whether it is a finding (a side whose runs differ
/// from each other: the machine is not deterministic).
fn proxy_note(r: &AbResult, sides: &Sides) -> (String, bool) {
    let one = |v: &[Option<String>]| -> Result<Option<String>, String> {
        let first = v.first().cloned().flatten();
        match v.iter().position(|p| *p != first) {
            None => Ok(first),
            Some(k) => Err(format!(
                "run {} printed {}, run 1 {}",
                k + 1,
                v[k].as_deref().unwrap_or("none"),
                first.as_deref().unwrap_or("none")
            )),
        }
    };
    match (one(&r.a_proxy), one(&r.b_proxy)) {
        (Err(e), _) => (
            format!("proxy: {}'s runs differ -- NOT DETERMINISTIC: {e}", sides.a),
            true,
        ),
        (_, Err(e)) => (
            format!("proxy: {}'s runs differ -- NOT DETERMINISTIC: {e}", sides.b),
            true,
        ),
        (Ok(None), Ok(None)) => (String::from("proxy: none printed"), false),
        (Ok(None), Ok(Some(b))) => (format!("proxy ({}): {b}", sides.b), false),
        (Ok(Some(a)), Ok(None)) => (format!("proxy ({}): {a}; {} prints none", sides.a, sides.b), false),
        (Ok(Some(a)), Ok(Some(b))) if a == b => (
            format!("proxy: the same in all {} runs: {a}", r.a_proxy.len() + r.b_proxy.len()),
            false,
        ),
        (Ok(Some(a)), Ok(Some(b))) => (
            format!(
                "proxy: {} -> {}: {}",
                sides.a,
                sides.b,
                ab::proxy_changes(&a, &b).join(", ")
            ),
            false,
        ),
    }
}

/// How the two sides are named in the table and the JSON.
struct Sides {
    a: &'static str,
    b: &'static str,
    a_key: &'static str,
    b_key: &'static str,
}

const NATIVE_WASM: Sides = Sides {
    a: "native",
    b: "wasm (Node)",
    a_key: "native",
    b_key: "wasm",
};

const NATIVE_BROWSER: Sides = Sides {
    a: "native",
    b: "browser (worker)",
    a_key: "native",
    b_key: "browser",
};

const BASE_HEAD: Sides = Sides {
    a: "base",
    b: "head",
    a_key: "base",
    b_key: "head",
};

const A_A: Sides = Sides {
    a: "A",
    b: "A'",
    a_key: "a",
    b_key: "a2",
};

fn fmt_rate(r: f64) -> String {
    if r.is_nan() {
        String::from("--")
    } else if r >= 1000.0 {
        format!("{r:.0}")
    } else {
        format!("{r:.1}")
    }
}

/// The table (markdown) of `rows`: CPU time's rates and ratios, and the wall's rates beside them (with the
/// translator's compiler thread the process's CPU time counts both threads, and real time is the wall's).
fn table(rows: &[Row], s: &Sides) -> String {
    let mut t = format!(
        "| class | {a}, M steps/s of CPU | {b}, M steps/s of CPU | {b} / {a}, paired | {b} / {a}, medians | {a}, M \
         steps/s of wall | {b}, M steps/s of wall | {a} s (median) | {b} s (median) | runs \
         |\n|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n",
        a = s.a,
        b = s.b
    );
    // a side with no runs has no figure
    let x3 = |v: f64| {
        if v.is_nan() {
            String::from("--")
        } else {
            format!("{v:.3}")
        }
    };
    for r in rows {
        let _ = writeln!(
            t,
            "| {}{}{}{} | {} | {} | **{}** | {} | {} | {} | {} | {} | {} + {} |",
            r.class.name,
            if r.class.sleeping { " (sleeping)" } else { "" },
            r.no_base
                .as_ref()
                .map_or_else(String::new, |o| format!(" (no {}: its run takes no `{o}`)", s.a)),
            r.base_without
                .as_ref()
                .map_or_else(String::new, |o| format!(" ({} without `{o}`)", s.a)),
            fmt_rate(r.ab.a_rate()),
            fmt_rate(r.ab.b_rate()),
            x3(r.ab.paired()),
            x3(r.ab.ratio()),
            fmt_rate(r.ab.a_wall_rate()),
            fmt_rate(r.ab.b_wall_rate()),
            x3(AbResult::cpu_s(&r.ab.a)),
            x3(AbResult::cpu_s(&r.ab.b)),
            r.ab.a.len(),
            r.ab.b.len()
        );
    }
    t
}

/// The table as JSON (`--json FILE`): per class its name, stretch and kind, each side's median rates of CPU time and of
/// the wall (keyed by the side: `base_rate`, `head_wall_rate`, …), the paired and the medians' B / A, and each side's
/// runs' seconds of CPU time (of the wall for a run with no CPU figure) and of the wall. A figure that is no number — a
/// side with no runs, a run of no measurable time — is `null`.
fn json(rows: &[Row], s: &Sides) -> String {
    let cpu_s = |v: &[ab::Sample]| v.iter().map(|x| x.cpu.unwrap_or(x.wall)).collect::<Vec<f64>>();
    let wall_s = |v: &[ab::Sample]| v.iter().map(|x| x.wall).collect::<Vec<f64>>();
    let classes: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            let (a, b) = (s.a_key, s.b_key);
            let mut c = serde_json::Map::new();
            let mut put = |k: String, v: serde_json::Value| {
                c.insert(k, v);
            };
            put("class".into(), r.class.name.clone().into());
            put("steps".into(), r.class.steps.into());
            put("sleeping".into(), r.class.sleeping.into());
            put(format!("{a}_rate"), r.ab.a_rate().into());
            put(format!("{b}_rate"), r.ab.b_rate().into());
            put("paired".into(), r.ab.paired().into());
            put("ratio".into(), r.ab.ratio().into());
            put(format!("{a}_wall_rate"), r.ab.a_wall_rate().into());
            put(format!("{b}_wall_rate"), r.ab.b_wall_rate().into());
            put(format!("{a}_cpu_s"), cpu_s(&r.ab.a).into());
            put(format!("{b}_cpu_s"), cpu_s(&r.ab.b).into());
            put(format!("{a}_wall_s"), wall_s(&r.ab.a).into());
            put(format!("{b}_wall_s"), wall_s(&r.ab.b).into());
            put(format!("no_{a}"), r.no_base.clone().into());
            put(format!("{a}_without"), r.base_without.clone().into());
            serde_json::Value::Object(c)
        })
        .collect();
    let mut text = serde_json::to_string_pretty(&serde_json::json!({ "classes": classes })).unwrap_or_default();
    text.push('\n');
    text
}

/// The classes of `rows` under `floor` M steps/s on side `rate`, among the busy ones (`busy`) or the sleeping ones, of
/// LLE mode (`lle`) or not.
fn under_floor(rows: &[Row], busy: bool, lle: bool, floor: f64, rate: impl Fn(&AbResult) -> f64) -> Vec<String> {
    rows.iter()
        .filter(|r| r.class.sleeping != busy && r.class.lle == lle && rate(&r.ab) < floor)
        .map(|r| format!("{} {}", r.class.name, fmt_rate(rate(&r.ab))))
        .collect()
}

fn floor_line(what: &str, under: &[String]) -> String {
    if under.is_empty() {
        format!("{what}: every class at or above it")
    } else {
        format!("{what}: under it {}", under.join(", "))
    }
}

/// The header of a Rust-against-Rust bench (`--aa`, `--base`): the sides, and the floors a base is gated at.
#[inline(never)]
fn rust_rust_header(ask: &Ask, me: &Path, floors: Option<&calib::Floors>) {
    if ask.aa {
        println!(
            "bench: A/A calibration: A = A' = the Rust machine ({}); {} round(s) a class, CPU time; each class's floor \
             is its A/A 5th percentile",
            me.display(),
            ask.reps
        );
    } else if let Some(base) = &ask.base {
        println!(
            "bench: A = the base's Rust machine ({}), B = this one ({}); {} rep(s) a class, CPU time; {}",
            base.display(),
            me.display(),
            ask.reps,
            match floors {
                Some(f) => format!(
                    "gated at each class's A/A floor (measured on {}, {} CPUs, {})",
                    f.host.name, f.host.cpus, f.host.toolchain
                ),
                None => String::from("no floors file (`classes --aa` makes one): reported, not gated"),
            }
        );
        if let Some(f) = floors {
            let here = calib::Host::here();
            if f.host.name != here.name || f.host.toolchain != here.toolchain {
                println!(
                    "bench: the floors were measured on {} with {}, this is {} with {}: re-measure them here (`classes \
                     --aa`)",
                    f.host.name, f.host.toolchain, here.name, here.toolchain
                );
            }
        }
    }
}

/// `--aa`'s end: each class's calibration from its rounds, the table, the floors file.
#[inline(never)]
fn aa_floors(ask: &Ask, rows: &[Row]) -> Result<(), String> {
    let cals: Vec<Calibration> = rows
        .iter()
        .map(|r| Calibration::of(&r.class.name, &r.ab.ratios()))
        .collect();
    println!("\nbench: the A/A calibration (each class's floor: its 5th percentile)\n");
    print!("{}", calib::table(&cals));
    let path = match &ask.floors {
        Some(p) => p.clone(),
        None => floors_path()?,
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let host = calib::Host::here();
    std::fs::write(&path, calib::to_json(&host, ask.reps, now, &cals))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    println!(
        "bench: the floors are in {} (host {}, {} CPUs, {})",
        path.display(),
        host.name,
        host.cpus,
        host.toolchain
    );
    Ok(())
}

/// `--base`'s gate: each class's paired median against its A/A floor; the classes under it into `under`.
#[inline(never)]
fn floor_gate(f: &calib::Floors, rows: &[Row], under: &mut Vec<String>) {
    let mut unfloored = Vec::new();
    for r in rows.iter().filter(|r| r.no_base.is_none()) {
        match f.floors.get(&r.class.name) {
            Some(fl) if r.ab.paired() < *fl => {
                under.push(format!("{} {:.3} (floor {fl:.3})", r.class.name, r.ab.paired()));
            }
            Some(_) => {}
            None => unfloored.push(r.class.name.clone()),
        }
    }
    if under.is_empty() {
        println!("bench: every class at or above its A/A floor");
    } else {
        println!("bench: under the A/A floor: {}", under.join(", "));
    }
    if !unfloored.is_empty() {
        println!("bench: no floor for {} (not gated)", unfloored.join(", "));
    }
}

/// The header of a bench against the wasm build or the browser build (a Rust-against-Rust one prints
/// [`rust_rust_header`]'s).
#[inline(never)]
fn headers(ask: &Ask, me: &Path) {
    match (&ask.wasm, &ask.browser) {
        (Some(w), _) => println!(
            "bench: A = the Rust machine natively ({}), B = its wasm build under Node ({}, {}; {}-step calls); the \
             held states {}'s; {} rep(s) a class, CPU time",
            me.display(),
            w.node.display(),
            w.dist.display(),
            w.call,
            prep::maker(),
            ask.reps
        ),
        (None, Some(b)) => println!(
            "bench: A = the Rust machine natively ({}), B = the web app's core in headless Chrome ({}, {}; \
             js/app.mjs: the session in the core's worker, sliced, unpaced); the held states {}'s; {} rep(s) \
             a class, CPU time (B's: its renderer processes')",
            me.display(),
            b.node.display(),
            b.dist.display(),
            prep::maker(),
            ask.reps
        ),
        (None, None) => {}
    }
}

/// The absolute floors, reported: the wasm build's, the browser's or the native machine's.
#[inline(never)]
fn absolute_floors(ask: &Ask, rows: &[Row]) {
    if ask.wasm.is_some() {
        println!(
            "bench: {} (the early warning, not a gate)",
            floor_line(
                &format!("wasm under Node, busy classes, {FLOOR_WASM_BUSY} M steps/s"),
                &under_floor(rows, true, false, FLOOR_WASM_BUSY, AbResult::b_rate)
            )
        );
    } else if ask.browser.is_some() {
        println!(
            "bench: {}; {} (the browser's floor: reported, not gated -- this host's load moves it)",
            floor_line(
                &format!("the browser's worker, busy classes, {FLOOR_BROWSER_BUSY} M steps/s of CPU time"),
                &under_floor(rows, true, false, FLOOR_BROWSER_BUSY, AbResult::b_rate)
            ),
            floor_line(
                "of the worker's wall time",
                &under_floor(rows, true, false, FLOOR_BROWSER_BUSY, AbResult::b_wall_rate)
            )
        );
    } else {
        println!(
            "bench: {}; {} (the absolute floors, for a quiet host: this host's numbers only inform)",
            floor_line(
                &format!("Rust, busy classes, {FLOOR_BUSY} M steps/s"),
                &under_floor(rows, true, false, FLOOR_BUSY, AbResult::b_rate)
            ),
            floor_line(
                &format!("sleeping classes, {FLOOR_IDLE} M steps/s"),
                &under_floor(rows, false, false, FLOOR_IDLE, AbResult::b_rate)
            )
        );
        if rows.iter().any(|r| r.class.lle) {
            println!(
                "bench: {}; {}; {} (LLE mode's floors natively: the reference runs are a quiet host's; real time is \
                 the wall's)",
                floor_line(
                    &format!("LLE busy classes, {FLOOR_LLE_BUSY} M steps/s (real time) of CPU time"),
                    &under_floor(rows, true, true, FLOOR_LLE_BUSY, AbResult::b_rate)
                ),
                floor_line(
                    "of the wall's",
                    &under_floor(rows, true, true, FLOOR_LLE_BUSY, AbResult::b_wall_rate)
                ),
                floor_line(
                    &format!("LLE sleeping classes, {FLOOR_LLE_IDLE} M steps/s (ten times real time)"),
                    &under_floor(rows, false, true, FLOOR_LLE_IDLE, AbResult::b_rate)
                )
            );
        }
    }
}

/// `classes`: the table on stdout, `false` when a class is under the gate.
///
/// # Errors
///
/// No comparison named, a die or the classes file unavailable; a held state that cannot be made; a run's failure.
pub(crate) fn classes(ask: &Ask) -> Result<bool, String> {
    let sides = match (&ask.wasm, &ask.browser, &ask.base, ask.aa) {
        (Some(_), _, _, _) => &NATIVE_WASM,
        (None, Some(_), _, _) => &NATIVE_BROWSER,
        (None, None, Some(_), _) => &BASE_HEAD,
        (None, None, None, true) => &A_A,
        (None, None, None, false) => return Err(String::from(NO_COMPARISON)),
    };
    let text = std::fs::read_to_string(&ask.file).map_err(|e| format!("{}: {e}", ask.file.display()))?;
    let all = Classes::parse(&text)?;
    // the browser's floor is for the busy classes: those, unless named
    let chosen: Vec<&Class> = all
        .classes
        .iter()
        .filter(|c| {
            if ask.only.is_empty() {
                ask.browser.is_none() || !c.sleeping
            } else {
                ask.only.contains(&c.name)
            }
        })
        .collect();
    if chosen.is_empty() {
        return Err(format!("no class named {}", ask.only.join(", ")));
    }
    let cache = ngfxe_testkit::corpus::cache_root()
        .map_err(|e| e.to_string())?
        .join("bench");
    std::fs::create_dir_all(&cache).map_err(|e| format!("{}: {e}", cache.display()))?;
    let scene = cache.join("scene.ppm");
    crate::scene::write(&scene)?;
    let me = std::env::current_exe().map_err(|e| format!("this program's path: {e}"))?;
    // the floors a Rust-against-Rust comparison is gated at
    let floors = match (&ask.base, &ask.floors) {
        (None, _) => None,
        (Some(_), Some(f)) => Some(calib::read(f)?),
        (Some(_), None) => {
            let f = floors_path()?;
            if f.is_file() { Some(calib::read(&f)?) } else { None }
        }
    };
    rust_rust_header(ask, &me, floors.as_ref());
    headers(ask, &me);
    let mut rows = Vec::new();
    let mut nondeterministic: Vec<String> = Vec::new();
    // the base dropped `--net time=off` and the line that says so was printed
    let mut told_without = false;
    for c in chosen {
        let die = ngfxe_testkit::corpus::die_or_why(&c.build).map_err(|e| e.to_string())?;
        let mut args = c.args.clone();
        let mut start: Option<(PathBuf, u64)> = None;
        // the state's options as its maker ran them (its own and its preparation's), for a base's own snapshot
        let mut made_with: Vec<String> = Vec::new();
        // the option a base's `run` refused making the state: no A side
        let mut no_base: Option<String> = None;
        // the pair the base ran without
        let mut base_without: Option<String> = None;
        if let Some(h) = &c.held {
            let s = prep::start(&all, h, &die, &cache, &scene, ask.ngfxe.as_deref(), |l| {
                println!("  {l}")
            })?;
            let bytes = std::fs::read(&s.snap).map_err(|e| format!("{}: {e}", s.snap.display()))?;
            let info = ngfxe_emu_state::d4sn::read_header(&bytes, "the held snapshot")
                .map_err(|e| format!("{}: {}", s.snap.display(), e.why))?;
            args.extend(s.args);
            made_with = s.made_with;
            start = Some((s.snap, info.steps));
        }
        let args = held::expand(&args, &scene);
        let keys = c.keys_spec(start.as_ref().map_or(0, |s| s.1));
        let common = common_args(c, &args, start.as_ref().map(|s| s.0.as_path()), &keys);
        let rust = rust_cmd(&me, &c.build, &common);
        let (a, b) = match (&ask.wasm, &ask.browser, &ask.base) {
            (Some(w), _, _) => (Some(rust), node_cmd(w, &die, &common)),
            (None, Some(bw), _) => (Some(rust), browser_cmd(bw, &die, &common)),
            // the base from its own snapshot of the held state, at the same step by the same presses: a base of
            // another machine may not restore this tree's
            (None, None, Some(base)) => {
                let base_common = match &start {
                    Some((snap, _)) => {
                        match prep::base_held_snapshot(base, &c.build, &made_with, snap, |l| println!("  {l}"))? {
                            prep::BaseOwn::Made(own) => Some(common_args(c, &args, Some(&own), &keys)),
                            prep::BaseOwn::MadeWithoutTime(own) => {
                                if !told_without {
                                    told_without = true;
                                    println!(
                                        "  {} {}: runs without `--net time=off`, which it refuses (\"{}\"): a base \
                                         from before the network's time, whose network gives none",
                                        sides.a,
                                        base.display(),
                                        prep::TIME_OFF_REFUSED
                                    );
                                }
                                base_without = Some(String::from("--net time=off"));
                                Some(common_args(c, &prep::without_time_off(&args), Some(&own), &keys))
                            }
                            prep::BaseOwn::Refused(o) => {
                                no_base = Some(o);
                                None
                            }
                        }
                    }
                    None => Some(common.clone()),
                };
                (base_common.map(|bc| rust_cmd(base, &c.build, &bc)), rust)
            }
            (None, None, None) => (Some(rust.clone()), rust),
        };
        println!("class {}: {}", c.name, c.title);
        let log = |l: &str| {
            if ask.verbose {
                println!("{l}");
            }
        };
        let r = match &a {
            Some(a) => ab::interleave(a, &b, ask.reps, log)?,
            None => ab::alone(&b, ask.reps, log)?,
        };
        match &no_base {
            None => println!(
                "  {} {} M/s, {} {} M/s: {:.3} x paired ({:.3} x the medians)",
                sides.a,
                fmt_rate(r.a_rate()),
                sides.b,
                fmt_rate(r.b_rate()),
                r.paired(),
                r.ratio()
            ),
            Some(o) => println!(
                "  no {}: its run takes no `{o}`, so it cannot reach this state; {} {} M/s alone (not compared, not \
                 gated)",
                sides.a,
                sides.b,
                fmt_rate(r.b_rate())
            ),
        }
        let (note, finding) = proxy_note(&r, sides);
        println!("  {note}");
        let wait = waitloop_note(&r, sides);
        if let Some((w, _)) = &wait {
            println!("  {w}");
        }
        if finding || wait.is_some_and(|w| w.1) {
            nondeterministic.push(c.name.clone());
        }
        rows.push(Row {
            class: c.clone(),
            ab: r,
            no_base,
            base_without,
        });
    }
    println!();
    print!("{}", table(&rows, sides));
    if let Some(p) = &ask.json {
        std::fs::write(p, json(&rows, sides)).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    absolute_floors(ask, &rows);
    if ask.aa {
        aa_floors(ask, &rows)?;
    }
    if !nondeterministic.is_empty() {
        println!(
            "bench: the proxy differs between runs of the same binary in {}: the machine is not deterministic",
            nondeterministic.join(", ")
        );
    }
    let alone: Vec<&str> = rows
        .iter()
        .filter(|r| r.no_base.is_some())
        .map(|r| r.class.name.as_str())
        .collect();
    if !alone.is_empty() {
        println!(
            "bench: no {} for {}: its run cannot reach their states (measured on the {} alone, not compared)",
            sides.a,
            alone.join(", "),
            sides.b
        );
    }
    let mut under: Vec<String> = match ask.gate {
        Some(g) => rows
            .iter()
            .filter(|r| r.no_base.is_none() && r.ab.paired() < g)
            .map(|r| format!("{} {:.3}", r.class.name, r.ab.paired()))
            .collect(),
        None => Vec::new(),
    };
    if let Some(f) = &floors {
        floor_gate(f, &rows, &mut under);
    }
    if let Some(g) = ask.gate {
        if under.is_empty() {
            println!("bench: every class at or above {g} x {}", sides.a);
        } else {
            println!("bench: under {g} x {}: {}", sides.a, under.join(", "));
        }
    }
    Ok(under.is_empty() && nondeterministic.is_empty())
}

/// The arguments every side of class `c` takes: the same stretch from the same start, the same options, quiet.
fn common_args(c: &Class, args: &[String], start: Option<&Path>, keys: &str) -> Vec<String> {
    let mut common: Vec<String> = Vec::new();
    if let Some(s) = start {
        common.extend([String::from("--snapshot-in"), s.display().to_string()]);
    }
    common.extend([String::from("--steps"), c.steps.to_string()]);
    common.extend(args.iter().cloned());
    if !keys.is_empty() {
        common.extend([String::from("--keys"), keys.to_owned()]);
    }
    common.push(String::from("--quiet"));
    common
}

/// The Rust machine's `run` (`me`: this binary, or a base commit's) on `build`'s die with `common`. The build goes by
/// name, which every `run` resolves in the same cache to the die `classes` resolved: an older base's `run` takes only a
/// name (`ngfxe_testkit::corpus::die_or_file`).
fn rust_cmd(me: &Path, build: &str, common: &[String]) -> Cmd {
    let mut b = vec![String::from("run"), build.to_owned()];
    b.extend(common.iter().cloned());
    // the DSP the build was recorded on, as the held states' maker runs it
    b.extend(held::recorded_dsp_unless_named(common, build));
    Cmd {
        exe: me.to_path_buf(),
        args: b,
    }
}

/// `run` in the web app's core in a browser: Node on `js/app.mjs`, with `run`'s arguments.
fn browser_cmd(bw: &Browser, die: &Path, common: &[String]) -> Cmd {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("js").join("app.mjs");
    let mut b = vec![
        script.display().to_string(),
        String::from("--dist"),
        bw.dist.display().to_string(),
        String::from("run"),
        die.display().to_string(),
    ];
    b.extend(common.iter().cloned());
    Cmd {
        exe: bw.node.clone(),
        args: b,
    }
}

/// `run` in wasm: Node on `js/run.mjs`, with `run`'s arguments.
fn node_cmd(w: &Wasm, die: &Path, common: &[String]) -> Cmd {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("js").join("run.mjs");
    let mut b = vec![
        script.display().to_string(),
        String::from("--dist"),
        w.dist.display().to_string(),
        String::from("--call"),
        w.call.to_string(),
        String::from("run"),
        die.display().to_string(),
    ];
    b.extend(common.iter().cloned());
    Cmd {
        exe: w.node.clone(),
        args: b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `classes` hands each side's `run` the class's build by its name (`rust_cmd`), which a base commit's `run`
    /// takes whatever its age; and `run` takes a die's file too, as its usage says, and as `--browser`'s and
    /// `--wasm`'s sides are handed it: a `run` that takes only one of the two fails every class.
    #[test]
    fn run_takes_the_build_classes_hands_it_and_a_die_s_file() {
        let cmd = rust_cmd(Path::new("ngfxe-bench"), "a-build", &[String::from("--quiet")]);
        assert_eq!(cmd.args, ["run", "a-build", "--quiet"]);
        let dir = std::env::temp_dir().join(format!("ngfxe-bench-die-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let die = dir.join("final.nor");
        std::fs::write(&die, [0u8; 4]).unwrap();
        let die_of = |p: &Path| ngfxe_testkit::corpus::die_or_file(&p.display().to_string());
        assert_eq!(die_of(&die), Ok(die.clone()));
        // a path that names no file is a build's name, asked of the cache: never a die
        assert!(die_of(&dir.join("gone.nor")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `--json`'s file is JSON whatever the figures: a class's name as written, each side's keys by the side, and a
    /// figure that is no number — the median of a side with no runs (`--reps 0`) — `null`, never `NaN`.
    #[test]
    fn the_json_report_reads_back_with_a_missing_figure_null() {
        let class = Class {
            name: String::from("call \"efr\""),
            title: String::new(),
            build: String::from("b"),
            held: None,
            args: Vec::new(),
            steps: 10,
            keys: Vec::new(),
            repeat: None,
            sleeping: false,
            lle: false,
        };
        let run = ab::Sample {
            steps: 10,
            wall: 0.5,
            cpu: Some(0.25),
        };
        let rows = [Row {
            class,
            ab: AbResult {
                a: vec![run],
                ..AbResult::default()
            },
            no_base: None,
            base_without: None,
        }];
        let text = json(&rows, &BASE_HEAD);
        let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: {text}"));
        let c = &v["classes"][0];
        assert_eq!(c["class"], "call \"efr\"");
        assert_eq!(c["steps"], 10);
        assert_eq!(c["base_cpu_s"], serde_json::json!([0.25]));
        assert_eq!(c["base_wall_s"], serde_json::json!([0.5]));
        assert_eq!(c["head_cpu_s"], serde_json::json!([]));
        assert!(c["head_rate"].is_null() && c["paired"].is_null(), "{text}");
        assert!(c["no_base"].is_null(), "{text}");
        assert!(c["base_without"].is_null(), "{text}");
    }

    /// A class whose held state the base cannot reach ran on the head alone: its row says which option the base's
    /// `run` refused, shows no base figure, and gates nothing.
    #[test]
    fn a_class_the_base_cannot_reach_is_the_head_s_alone() {
        let class = Class {
            name: String::from("call"),
            title: String::new(),
            build: String::from("b"),
            held: Some(String::from("call")),
            args: Vec::new(),
            steps: 10,
            keys: Vec::new(),
            repeat: None,
            sleeping: false,
            lle: false,
        };
        let run = ab::Sample {
            steps: 10,
            wall: 0.5,
            cpu: Some(0.25),
        };
        let rows = [Row {
            class,
            ab: AbResult {
                b: vec![run],
                ..AbResult::default()
            },
            no_base: Some(String::from("--call-in")),
            base_without: None,
        }];
        let t = table(&rows, &BASE_HEAD);
        let row = t.lines().last().unwrap_or_default();
        assert!(
            row.starts_with("| call (no base: its run takes no `--call-in`) | -- | 0.0 | **--** | -- |"),
            "{t}"
        );
        assert!(row.ends_with("| 0 + 1 |"), "{t}");
        let v: serde_json::Value = serde_json::from_str(&json(&rows, &BASE_HEAD)).unwrap();
        assert_eq!(v["classes"][0]["no_base"], "--call-in");
        let floors = calib::Floors {
            host: calib::Host {
                name: String::from("h"),
                cpus: 1,
                toolchain: String::from("t"),
            },
            floors: [(String::from("call"), 0.9)].into_iter().collect(),
        };
        let mut under = Vec::new();
        floor_gate(&floors, &rows, &mut under);
        assert!(under.is_empty(), "{under:?}");
    }

    /// A class whose base ran without `--net time=off` (a base from before the network's time) says so in its row and
    /// in `--json`'s file.
    #[test]
    fn a_class_whose_base_ran_without_the_networks_time_says_so() {
        let class = Class {
            name: String::from("hold"),
            title: String::new(),
            build: String::from("b"),
            held: Some(String::from("hold")),
            args: Vec::new(),
            steps: 10,
            keys: Vec::new(),
            repeat: None,
            sleeping: false,
            lle: false,
        };
        let rows = [Row {
            class,
            ab: AbResult::default(),
            no_base: None,
            base_without: Some(String::from("--net time=off")),
        }];
        let t = table(&rows, &BASE_HEAD);
        let row = t.lines().last().unwrap_or_default();
        assert!(row.starts_with("| hold (base without `--net time=off`) | "), "{t}");
        let v: serde_json::Value = serde_json::from_str(&json(&rows, &BASE_HEAD)).unwrap();
        assert_eq!(v["classes"][0]["base_without"], "--net time=off");
        assert!(v["classes"][0]["no_base"].is_null());
    }
}
