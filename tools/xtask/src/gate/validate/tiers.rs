// SPDX-License-Identifier: MPL-2.0

//! The tiers' walk over the steps' table ([`STEPS`]): each tier ([`TIERS`]) is the rows that run in it, in the table's
//! order ([`walk`]); what each kind of row runs ([`run_row`]); the steps written as functions; the firmware tests'
//! filter and the archive tier's; the test targets run by hand ([`ON_DEMAND`]); and what the table tells `check-scopes`
//! (the targets it names, [`test_targets`], and whether a step runs an ignored test, [`covers`]).

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Result;
use ngfxe_testkit::glob::glob_match;

use super::desktop::{cli_build, desktop_build, gateway_build, update_zips};
use super::firmware_profile;
use super::runner::{
    Outcome, Runner, allowed_skips, cargo_step, cargo_step_env, left_out_counted, mimic_outcome, nextest_step,
    nextest_step_env, nextest_step_envs, pinned_tool, report_step, s, skips_judged, tool_step, xtask_step,
};
use super::steps::{Env, Harness, Needs, Row, Run, STEPS, Threads, Trial};
use crate::util::policy;
use crate::util::{process::cargo, process::has_program, tree::validate_dir};

/// The tiers, as `--tier` names them: `fast`; `default` (the fast tier's rows and its own); `long` (the default tier's,
/// the A/B's long twin in its place, then its own); `archive`, the corpus walks ([`archive_step`]); `parity`, `cargo
/// xtask parity ab --base <commit> --long` with every leg, whether or not the branch touches the parity path.
pub(super) const TIERS: [&str; 5] = ["fast", "default", "long", "archive", "parity"];

/// The tier `tier`'s steps, each a step of `r` (run, or listed): the table's rows that run in it
/// ([`super::steps::In::runs_in`]), in the table's order.
///
/// # Errors
/// A tier that is none of [`TIERS`].
pub(super) fn walk(r: &mut Runner<'_>, tier: &str) -> Result<()> {
    anyhow::ensure!(
        TIERS.contains(&tier),
        "validate: unknown tier `{tier}` ({})",
        TIERS.join(", ")
    );
    for row in STEPS {
        if row.tier.runs_in(tier) {
            r.row(row);
        }
    }
    Ok(())
}

/// What the row `row` runs (`builds`: the builds a per-build trial row runs on, `NGFXE_BUILDS` to its child); one of
/// the apps' end-to-end suites with its rows' loud skips judged ([`skips_judged`]: a row skipped fails it unless the
/// run allows that row to skip), any other with the tests it left out counted ([`left_out_counted`]: no pass, a skip).
pub(super) fn run_row(root: &Path, row: &Row, builds: Option<&str>) -> (Outcome, String) {
    match row.run {
        Run::Check(f) => report_step(f(root)),
        Run::SelfTest(f) => report_step(Ok(f())),
        Run::Feature(args, failure) => {
            let res = if row.at_once {
                feature_at_once(root, row.key, args)
            } else {
                cargo_step(root, row.key, &s(args))
            };
            match left_out_counted(res, &allowed_skips(), true) {
                (Outcome::Fail(see), text) => (Outcome::Fail(format!("{failure}; {see}")), text),
                other => other,
            }
        }
        Run::Tool(program, args) => tool_step(root, row.key, program, args),
        Run::Trial(t) if row.gui => skips_judged(run_trial(root, row.key, &t, builds), &allowed_skips()),
        Run::Trial(t) => {
            let absent = matches!(t.harness, Harness::Libtest);
            left_out_counted(run_trial(root, row.key, &t, builds), &allowed_skips(), absent)
        }
        Run::Step(f) => f(root),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// the steps written as functions of the tree (the table's `Run::Step` rows)

pub(super) fn clippy_step(root: &Path) -> (Outcome, String) {
    cargo_step(
        root,
        "clippy",
        &s(&[
            "clippy",
            "--workspace",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
        ]),
    )
}

/// A feature bundle's `cargo test` (`args`, naming its programs with `--test`) with its programs run at once
/// ([`super::steps::Row::at_once`]): one `cargo test --no-run` builds them all; then each runs in a `cargo test` of its
/// own (the build found fresh, cargo's run-time variables and working folder its own), all started together; their
/// output in the row's log `log` in the table's order, after the build's. It passes only if every program passes, its
/// note each program's time against their sum; a build that fails runs none.
pub(super) fn feature_at_once(root: &Path, log: &str, args: &[&str]) -> (Outcome, String) {
    let programs: Vec<&str> = args.windows(2).filter(|w| w[0] == "--test").map(|w| w[1]).collect();
    let mut build = s(args);
    build.insert(1, String::from("--no-run"));
    let (built, mut text) = cargo_step(root, log, &build);
    if !matches!(built, Outcome::Pass) {
        return (built, text);
    }
    let ran: Vec<(&str, std::io::Result<std::process::Output>, f64)> = std::thread::scope(|sc| {
        let runs: Vec<_> = programs
            .iter()
            .map(|p| {
                let a = alone(args, p);
                sc.spawn(move || {
                    let t = std::time::Instant::now();
                    let out = cargo().args(&a).current_dir(root).output();
                    (*p, out, t.elapsed().as_secs_f64())
                })
            })
            .collect();
        runs.into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| ("?", Err(std::io::Error::other("its thread failed")), 0.0))
            })
            .collect()
    });
    let (mut failed, mut times) = (Vec::new(), Vec::new());
    for (p, out, secs) in &ran {
        text.push_str(&format!("\n---- {p} ({secs:.1} s) ----\n"));
        match out {
            Ok(o) => {
                text.push_str(&crate::util::process::merged(o));
                if !o.status.success() {
                    failed.push(format!("{p} ({})", o.status));
                }
            }
            Err(e) => {
                text.push_str(&format!("cannot run cargo: {e}\n"));
                failed.push(format!("{p} (cannot run cargo: {e})"));
            }
        }
        times.push(format!("{p} {secs:.1} s"));
    }
    let path = validate_dir(root).join(format!("{log}.log"));
    let _ = std::fs::write(&path, &text);
    if !failed.is_empty() {
        return (
            Outcome::Fail(format!("{} failed; see {}", failed.join(", "), path.display())),
            text,
        );
    }
    let sum: f64 = ran.iter().map(|(.., secs)| secs).sum();
    (
        Outcome::Noted(format!(
            "{} programs at once: {} (their sum {sum:.0} s)",
            ran.len(),
            times.join(", ")
        )),
        text,
    )
}

/// A feature bundle's command line `args` for its one program `program`: the others' `--test` taken out.
fn alone(args: &[&str], program: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if *a == "--test" {
            if let Some(p) = it.next().filter(|p| **p == program) {
                out.extend(s(&["--test", p]));
            }
        } else {
            out.push((*a).to_owned());
        }
    }
    out
}

/// The unit and device tests: every trial but the firmware trials (the default tier's).
pub(super) fn tests_step(root: &Path) -> (Outcome, String) {
    nextest_step(root, "tests", "default", &["--workspace", "-E", &tests_filter()])
}

/// The `tests` row's filter: every test but the firmware trials.
fn tests_filter() -> String {
    format!("not ({FIRMWARE_TRIALS})")
}

/// The crates with a tier's host of their own: every workspace member that declares the feature `test-host` (a desktop
/// program's dialogs answered from a script, its drags played), by name, sorted -- found from the manifests, so a crate
/// that gains the feature is tested without a list naming it.
pub(super) fn test_host_crates(members: &[crate::util::workspace::Member]) -> Vec<&str> {
    let mut out: Vec<&str> = members
        .iter()
        .filter(|m| m.features.contains_key("test-host"))
        .map(|m| m.name.as_str())
        .collect();
    out.sort_unstable();
    out
}

/// The tiers' hosts' own tests: each crate [`test_host_crates`] finds, tested with its host on (`cargo test --locked -p
/// <crate> --features test-host`); the `tests` row turns no crate's features on. No crate found is a failure.
pub(super) fn test_host_tests_step(root: &Path) -> (Outcome, String) {
    let ws = match crate::util::workspace::load(root) {
        Ok(w) => w,
        Err(e) => return (Outcome::Fail(format!("{e:#}")), String::new()),
    };
    let crates = test_host_crates(&ws.members);
    if crates.is_empty() {
        return (
            Outcome::Fail(
                "no workspace crate declares the feature `test-host`: the row has nothing to test".to_owned(),
            ),
            String::new(),
        );
    }
    let mut text = String::new();
    for c in crates {
        let (o, t) = cargo_step(
            root,
            "test-host-tests",
            &s(&["test", "--locked", "-p", c, "--features", "test-host"]),
        );
        text.push_str(&t);
        if let Outcome::Fail(why) = o {
            return (Outcome::Fail(format!("{c} (--features test-host): {why}")), text);
        }
    }
    left_out_counted((Outcome::Pass, text), &allowed_skips(), true)
}

/// The workspace's documentation, `-D warnings`, twice: as the crates stand by default, then with the phone families and
/// the native translators on ([`doc_features`]), whose code the first pass leaves out.
pub(super) fn rustdoc_step(root: &Path) -> (Outcome, String) {
    let ws = match crate::util::workspace::load(root) {
        Ok(w) => w,
        Err(e) => return (Outcome::Fail(format!("{e:#}")), String::new()),
    };
    let features = doc_features(&ws.members);
    if features.is_empty() {
        return (
            Outcome::Fail(format!(
                "{CATALOGUE} has no phone family's feature: half the pass is lost"
            )),
            String::new(),
        );
    }
    let doc = |with: &[&str]| {
        let args = [&["doc", "--workspace", "--no-deps", "--locked"][..], with].concat();
        cargo_step_env(root, "rustdoc", &s(&args), &[("RUSTDOCFLAGS", "-D warnings")])
    };
    let (plain, mut text) = doc(&[]);
    if matches!(plain, Outcome::Fail(_)) {
        return (plain, text);
    }
    let (families, more) = doc(&["--features", &features.join(",")]);
    text.push_str(&more);
    match families {
        Outcome::Fail(why) => (Outcome::Fail(format!("with the phone families: {why}")), text),
        o => (o, text),
    }
}

/// The crate whose features are the phone families.
const CATALOGUE: &str = "ngfxe-catalogue";

/// What the documentation has beside the phone families: the native translators, and the coprocessor's operations, which
/// a family's node turns on in the translators' engine and each crate that reads the engine's code must then have too.
const DOC_WITH: [&str; 2] = ["copr", "xlat-native"];

/// What the second pass of [`rustdoc_step`] turns on, `<crate>/<feature>`, sorted: each phone family and what needs them
/// all (the features of [`CATALOGUE`] that bring a crate of products) and [`DOC_WITH`], in every workspace member that
/// declares it.
fn doc_features(members: &[crate::util::workspace::Member]) -> Vec<String> {
    let catalogue = members.iter().filter(|m| m.name == CATALOGUE);
    let families: BTreeSet<&str> = catalogue
        .flat_map(|m| &m.features)
        .filter(|(_, on)| on.iter().any(|d| d.starts_with("dep:ngfxe-products-")))
        .map(|(f, _)| f.as_str())
        .collect();
    if families.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<String> = members
        .iter()
        .flat_map(|m| m.features.keys().map(move |f| (m, f)))
        .filter(|(_, f)| families.contains(f.as_str()) || DOC_WITH.contains(&f.as_str()))
        .map(|(m, f)| format!("{}/{f}", m.name))
        .collect();
    out.sort_unstable();
    out
}

pub(super) fn doctests_step(root: &Path) -> (Outcome, String) {
    cargo_step(root, "doctests", &s(&["test", "--doc", "--workspace", "--locked"]))
}

/// clippy for `wasm32-unknown-unknown`, `-D warnings`, over the workspace but the crates kept native
/// (`[wasm].native_only`): what a wasm32 build alone compiles (`#[cfg(target_arch = "wasm32")]`: the web core, the
/// browser's endpoints) linted, which the native clippy rows never see. The libraries and binaries; the tests are
/// native. It is also the workspace's wasm32 check (the wasm rule): clippy runs every check rustc does on the same
/// packages and targets, and no code builds otherwise under clippy (`cfg(clippy)` is refused, check-homes'
/// `cfg-clippy`).
pub(super) fn wasm32_clippy_step(root: &Path) -> (Outcome, String) {
    let pol = match policy::load(root) {
        Ok(p) => p,
        Err(e) => return (Outcome::Fail(format!("{e:#}")), String::new()),
    };
    let mut a = s(&[
        "clippy",
        "--locked",
        "--target",
        "wasm32-unknown-unknown",
        "--workspace",
    ]);
    for p in &pol.wasm.native_only {
        a.push("--exclude".to_owned());
        a.push(p.clone());
    }
    a.extend(s(&["--", "-D", "warnings"]));
    cargo_step(root, "wasm32-clippy", &a)
}

/// clippy alone (`[clippy].alone`): each crate whose clippy lint is allowed or expected under a feature, linted by
/// itself (`--no-deps -p`), its library alone -- no `--all-targets`, so no crate's tests turn that feature on -- under
/// each feature set the list gives it, `-D warnings`. The workspace's clippy rows build every target, where a crate's
/// own tests turn on the feature its allow hangs on (proto's, the model's and fw-proto's `ts`): there it is never
/// linted without. Refused first: a crate with such an allow or expect that the list does not name, and a listed one
/// with none ([`feature_gated_clippy_lints`]).
pub(super) fn clippy_alone_step(root: &Path) -> (Outcome, String) {
    let pol = match policy::load(root) {
        Ok(p) => p,
        Err(e) => return (Outcome::Fail(format!("{e:#}")), String::new()),
    };
    let ws = match crate::util::workspace::load(root) {
        Ok(w) => w,
        Err(e) => return (Outcome::Fail(format!("{e:#}")), String::new()),
    };
    let listed: BTreeSet<&str> = pol.clippy.alone.iter().map(|a| a.krate.as_str()).collect();
    let mut gated = BTreeSet::new();
    for m in &ws.members {
        let src = root.join(&m.dir).join("src");
        if walk_rs(&src)
            .iter()
            .any(|f| std::fs::read_to_string(f).is_ok_and(|t| feature_gated_clippy_lints(&t)))
        {
            gated.insert(m.name.as_str());
        }
    }
    let unlisted: Vec<&str> = gated.difference(&listed).copied().collect();
    let stale: Vec<&str> = listed.difference(&gated).copied().collect();
    if !unlisted.is_empty() || !stale.is_empty() {
        return (
            Outcome::Fail(format!(
                "[clippy].alone: a feature-gated clippy allow or expect in a crate the list does not name ({}); a listed \
                 crate with none ({})",
                unlisted.join(", "),
                stale.join(", ")
            )),
            String::new(),
        );
    }
    let mut text = String::new();
    for a in &pol.clippy.alone {
        for set in &a.features {
            let mut args = s(&["clippy", "--locked", "--no-deps", "-p", &a.krate]);
            if !set.is_empty() {
                args.push("--features".to_owned());
                args.push(set.join(","));
            }
            args.extend(s(&["--", "-D", "warnings"]));
            let (o, t) = cargo_step(root, "clippy-alone", &args);
            text.push_str(&t);
            if let Outcome::Fail(why) = o {
                let with = if set.is_empty() {
                    "its defaults".to_owned()
                } else {
                    set.join(",")
                };
                return (Outcome::Fail(format!("{} ({with}): {why}", a.krate)), text);
            }
        }
    }
    (Outcome::Pass, text)
}

/// The `.rs` files under `dir`, every depth (none where it is no folder).
fn walk_rs(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    out
}

/// Whether `text` (a Rust source) allows or expects a clippy lint under a feature: a `cfg_attr(…)` in its code (its
/// comments and strings blanked: [`crate::util::lex::code_only`]) whose predicate names a `feature` and whose
/// attributes `allow` or `expect` a `clippy::` lint. A lint allowed under a target (`target_arch`) or a rustc lint
/// under a feature is not one.
pub(super) fn feature_gated_clippy_lints(text: &str) -> bool {
    let code = crate::util::lex::code_only(text);
    let text = code.as_str();
    let mut at = 0;
    while let Some(i) = text[at..].find("cfg_attr(") {
        let start = at + i + "cfg_attr(".len();
        let mut depth = 1usize;
        let mut end = start;
        for (k, ch) in text[start..].char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = start + k;
                        break;
                    }
                }
                _ => {}
            }
        }
        if end == start {
            return false;
        }
        let body = &text[start..end];
        // the predicate: up to the first comma outside parentheses
        let mut d = 0usize;
        let split = body
            .char_indices()
            .find(|&(_, c)| {
                match c {
                    '(' => d += 1,
                    ')' => d = d.saturating_sub(1),
                    _ => {}
                }
                c == ',' && d == 0
            })
            .map_or(body.len(), |(k, _)| k);
        let (pred, attrs) = body.split_at(split);
        if pred.contains("feature")
            && (attrs.contains("allow(") || attrs.contains("expect("))
            && attrs.contains("clippy::")
        {
            return true;
        }
        at = end;
    }
    false
}

/// The `no_std` crates (`[crates]`' `ns`) for `wasm32v1-none`.
pub(super) fn no_std_step(root: &Path) -> (Outcome, String) {
    let pol = match policy::load(root) {
        Ok(p) => p,
        Err(e) => return (Outcome::Fail(format!("{e:#}")), String::new()),
    };
    let mut a = s(&["check", "--locked", "--target", "wasm32v1-none"]);
    for (k, v) in &pol.crates {
        if v.get(1).is_some_and(|c| c == "ns") {
            a.push("-p".to_owned());
            a.push(k.clone());
        }
    }
    cargo_step(root, "no_std", &a)
}

pub(super) fn deny_step(root: &Path) -> (Outcome, String) {
    match pinned_tool(root, "cargo-deny") {
        Ok(()) => cargo_step(root, "deny", &s(&["deny", "--locked", "check"])),
        Err(not) => (not, String::new()),
    }
}

/// The cargo-fuzz targets' lockfile (`tools/fuzz/ngfxe-fuzz-targets/`, its own workspace) current with the crates
/// ngfxe-fuzz reaches: cargo resolves it offline and refuses a lockfile that would have to change; no build. Only the
/// long tier's fuzz smoke and the Linux leg build it.
pub(super) fn fuzz_lock_step(root: &Path) -> (Outcome, String) {
    let manifest = format!("{}/Cargo.toml", crate::linux::fuzz::TARGETS);
    cargo_step(
        root,
        "fuzz-lock",
        &s(&[
            "metadata",
            "--locked",
            "--offline",
            "--format-version",
            "1",
            "--manifest-path",
            &manifest,
        ]),
    )
}

/// The parity path's closure and whether the branch touches it (`parity-path`; informational).
pub(super) fn parity_path_step(root: &Path) -> (Outcome, String) {
    match crate::parity::path::gate(root) {
        Ok(note) => (Outcome::Noted(note), String::new()),
        Err(e) => (Outcome::Fail(format!("{e:#}")), String::new()),
    }
}

/// The GUI path's closure and whether the branch touches it (`gui-path`; informational): whether the default tier runs
/// the apps' end-to-end suites.
pub(super) fn gui_path_step(root: &Path) -> (Outcome, String) {
    match crate::parity::gui_path::gate(root) {
        Ok(note) => (Outcome::Noted(note), String::new()),
        Err(e) => (Outcome::Fail(format!("{e:#}")), String::new()),
    }
}

/// The lockstep test's wasm half (`cargo xtask xlat-web gate`).
pub(super) fn xlat_web_step(root: &Path) -> (Outcome, String) {
    let out = match crate::ship::xlat_web::default_out(root) {
        Ok(o) => o,
        Err(e) => return (Outcome::Fail(format!("{e:#}")), String::new()),
    };
    if let Err(e) = crate::ship::xlat_web::build(root, &out) {
        return (Outcome::Fail(format!("{e:#}")), String::new());
    }
    match crate::ship::xlat_web::gate(root, &out) {
        Err(e) => (Outcome::Fail(format!("{e:#}")), String::new()),
        Ok(g) => {
            let text = g.lines.join("\n");
            if g.failed != 0 {
                (Outcome::Fail(g.summary()), text)
            } else if g.ran.is_empty() {
                (Outcome::Skip(g.summary()), text)
            } else {
                (Outcome::Noted(g.summary()), text)
            }
        }
    }
}

/// The speed classes Rust against Rust (`cargo xtask bench --base <commit>`): each class's paired median gated at its
/// A/A floor where this host has measured the floors (`cargo xtask bench --aa`), else reported; the deterministic
/// proxies compared count for count.
pub(super) fn bench_step(root: &Path) -> (Outcome, String) {
    let Some((range, said)) = crate::parity::inputs::default_range(root) else {
        return (
            Outcome::Skip(String::from(
                "no base to measure against (NGFXE_PARITY_BASE, or a `main`)",
            )),
            String::new(),
        );
    };
    let (o, text) = xtask_step(root, "bench", &s(&["bench", "--base", &range.base]));
    let floors = text
        .lines()
        .rev()
        .find(|l| l.starts_with("bench: every class at or above") || l.starts_with("bench: under the A/A"))
        .map(|l| l.trim_start_matches("bench: ").to_owned());
    let unfloored = text.contains("no floors file");
    match (o, floors) {
        (Outcome::Pass, Some(l)) => (Outcome::Noted(format!("{said}: {l}")), text),
        (Outcome::Pass, None) if unfloored => (
            Outcome::Noted(format!("{said}: reported, not gated (no A/A floors of this host)")),
            text,
        ),
        (o, _) => (o, text),
    }
}

/// The speed in the browser (`cargo xtask bench --browser`): the busy classes in the web app's core in headless Chrome,
/// on the default tier's web build, against 26 M steps/s. Reported, not gated: an absolute speed moves with the host's
/// load.
pub(super) fn bench_browser_step(root: &Path) -> (Outcome, String) {
    let dist = validate_dir(root).join("web");
    let why = if !dist.join("app").join("index.html").is_file() {
        Some("no web app in target/validate/web (the default tier's wasm step builds it where Node is)")
    } else if !has_program("node", &["--version"]) {
        Some("no Node on PATH")
    } else {
        None
    };
    if let Some(why) = why {
        return (Outcome::Skip(why.to_owned()), String::new());
    }
    // the program that makes the held states the cache lacks, as `cargo xtask bench` hands it
    let ngfxe = match crate::bench::ngfxe(root) {
        Ok(p) => p.display().to_string(),
        Err(e) => return (Outcome::Fail(format!("the held states' ngfxe: {e:#}")), String::new()),
    };
    let dist = dist.display().to_string();
    let (o, out) = cargo_step(
        root,
        "bench-browser",
        &s(&[
            "run",
            "--quiet",
            "--profile",
            crate::bench::PROFILE,
            "--locked",
            "-p",
            "ngfxe-bench",
            "--",
            "classes",
            "--browser",
            &dist,
            "--reps",
            "3",
            "--ngfxe",
            &ngfxe,
        ]),
    );
    match o {
        Outcome::Pass => {
            let floor = out
                .lines()
                .rev()
                .find(|l| l.starts_with("bench: the browser's worker"))
                .map(|l| l.trim_start_matches("bench: ").to_owned());
            (floor.map_or(Outcome::Pass, Outcome::Noted), out)
        }
        Outcome::Fail(_) if out.contains("no Chrome found") => {
            (Outcome::Skip("no Chrome (NGFXE_CHROME names one)".to_owned()), out)
        }
        other => (other, out),
    }
}

/// The test binaries and tests the fast tier leaves to the default tier: every loud-skip test over a data root
/// (`[NGFXE_…]`, `[NGFXE_LIBRARY]` among them), the corpus binaries (`…corpus`, with the BB5 and DCT-3 `[sample]`
/// tests), the session's landmark tests on the tested builds' boots, the golden tests and the snapshot plans. The
/// collections' whole walks are the archive tier's.
const FIRMWARE_TRIALS: &str =
    "test(/^\\[NGFXE_[A-Z0-9_]+\\]/) | binary_id(/::(.*corpus|session_landmarks|golden_trials|snapshot_plans)$/)";

/// The archive tier's filter (run with `--run-ignored all`): [`FIRMWARE_TRIALS`] less the binaries of the default and
/// long tiers' own switched trials and every trial of the dies' kind, `[NGFXE_CACHE]` (the corpus walks' kinds are the
/// collections': `NGFXE_FIRMWARES`, `NGFXE_BB5_FIRMWARES`, `NGFXE_DCT3_FIRMWARES`, `NGFXE_CORPUS`).
fn archive_filter() -> String {
    format!("({FIRMWARE_TRIALS}) - binary_id(/::(golden_trials|snapshot_plans|factory)$/) - test(/^\\[NGFXE_CACHE\\]/)")
}

/// The filters validate gives nextest, each with the row that gives it: `check-scopes` holds every program each names to
/// the workspace's test programs (`crate::gate::filters`), so a renamed program cannot leave a row selecting less.
pub(crate) fn nextest_filters() -> [(&'static str, String); 3] {
    [
        (
            "validate's tests row (every test but the firmware trials)",
            tests_filter(),
        ),
        (
            "validate's firmware trials (FIRMWARE_TRIALS)",
            FIRMWARE_TRIALS.to_owned(),
        ),
        ("validate's archive tier", archive_filter()),
    ]
}

/// The test binaries [`FIRMWARE_TRIALS`] names (its `binary_id` alternatives, as globs over a binary's name):
/// `check-scopes` holds each to a test target, so a renamed trial cannot leave the default tier's step unnoticed.
pub(crate) const FIRMWARE_TRIAL_BINARIES: [&str; 4] =
    ["*corpus", "session_landmarks", "golden_trials", "snapshot_plans"];

/// The firmware trials the fast tier leaves out. The firmware profile's variable is not passed down — the tools track's
/// trials read it as "walk every archive" too (`require_inputs`), and the walks are the archive tier's — so in the
/// firmware profile a trial without its input is found by its name (`[absent: …]`, the loud skip's) instead, and fails
/// the step. Built in the cargo profile `firmware` (the root manifest's: dev with the DSP's hot path optimised, in
/// `target/firmware`), so everyday test builds do not pay for it — the strict listing too.
pub(super) fn firmware_trials_step(root: &Path) -> (Outcome, String) {
    let res = nextest_step_envs(
        root,
        "firmware-trials",
        "firmware",
        &["--cargo-profile", "firmware", "--workspace", "-E", FIRMWARE_TRIALS],
        &[],
        &[ngfxe_host::roots::REQUIRE_INPUTS_VAR],
    );
    if !firmware_profile() || !matches!(res.0, Outcome::Pass | Outcome::Noted(_) | Outcome::Skip(_)) {
        return res;
    }
    let list = cargo()
        .args([
            "nextest",
            "list",
            "--profile",
            "firmware",
            "--cargo-profile",
            "firmware",
            "--locked",
            "--workspace",
            "--run-ignored",
            "only",
            "-E",
            FIRMWARE_TRIALS,
        ])
        .env(ngfxe_host::roots::REQUIRE_INPUTS_VAR, "0")
        .current_dir(root)
        .output();
    let Ok(o) = list else { return res };
    let text = String::from_utf8_lossy(&o.stdout).into_owned();
    let absent: Vec<&str> = text.lines().filter(|l| l.contains("[absent: ")).collect();
    if absent.is_empty() {
        return res;
    }
    let shown: Vec<&str> = absent.iter().take(3).copied().collect();
    (
        Outcome::Fail(format!(
            "the firmware profile: {} trial(s) without their input ({}{})",
            absent.len(),
            shown.join("; "),
            if absent.len() > 3 { "; …" } else { "" }
        )),
        text,
    )
}

/// Whether `ngfxe factory`'s cache holds any die (`<cache>/dies/<build>/r<N>/final.nor`). Each host-link test picks its
/// own builds and dies (`ngfxe_tests::die`); this asks only whether there is anything to run.
pub(super) fn any_die() -> bool {
    // the trials' own rule: the dies' folder and a build's newest revision (`ngfxe_testkit::corpus`)
    let Ok(dies) = ngfxe_testkit::corpus::dies_root() else {
        return false;
    };
    std::fs::read_dir(&dies)
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| ngfxe_testkit::corpus::newest_die(&dies, &e.file_name().to_string_lossy()).is_some())
}

/// gnokii and Gammu against `ngfxe run --fbus-tcp` in their Docker kit (`cargo xtask phonetools`).
pub(super) fn phonetools_step(root: &Path) -> (Outcome, String) {
    match crate::phonetools::leg(root, &[], None, None) {
        Ok(crate::phonetools::Leg::Pass) => (Outcome::Pass, String::new()),
        Ok(crate::phonetools::Leg::Fail(why)) => (Outcome::Fail(why), String::new()),
        Ok(crate::phonetools::Leg::Skip(why)) => (Outcome::Skip(why), String::new()),
        Err(e) => (Outcome::Fail(format!("{e:#}")), String::new()),
    }
}

/// The corpus walks: the firmware trials with every archive-tier trial of their binaries — the whole BB5 subset
/// (`NGFXE_BB5_FULL`, whose trials that switch registers unignored), the DCT-3 collection, the installers', codecs' and
/// Data Packages' archive trials — which the other tiers register ignored; not the gate's own ignored trials (the
/// golden trials, the snapshot plans and the factory's whole build are the default and long tiers'), and not the dies' (a trial of the kind
/// `NGFXE_CACHE` reads `ngfxe factory`'s dies, not a collection: its ignored legs are the long tier's rows by their
/// binaries' names, or run by hand, [`ON_DEMAND`]). Hours on the whole BB5 subset; a trial whose collection is absent
/// fails here (forced to run). Built in the cargo profile `firmware`, as the default tier's firmware step builds the
/// same binaries.
pub(super) fn archive_step(root: &Path) -> (Outcome, String) {
    let filter = archive_filter();
    nextest_step_env(
        root,
        "archive",
        "firmware",
        &[
            "--cargo-profile",
            "firmware",
            "--workspace",
            "--run-ignored",
            "all",
            "-E",
            &filter,
        ],
        &[("NGFXE_BB5_FULL", "1")],
    )
}

// ---------------------------------------------------------------------------------------------------------------
// the trials' rows

/// `desktop_core`'s factory build: the long tier's (its own row), not the default tier's.
pub(super) const DESKTOP_FACTORY_BUILD: &str = "a_firmware_image_is_built_from_a_persons_package";
/// `desktop_core`'s build from a person's folder: the long tier's too, as its ignore reason says; the variant build
/// stays the default tier's, as its reason says.
pub(super) const DESKTOP_FOLDER_BUILD: &str = "a_firmware_image_is_built_from_a_persons_folder";
/// `desktop_core`'s build of a version no build registers: the long tier's, as its ignore reason says (as the folder
/// build).
pub(super) const DESKTOP_UNLISTED_BUILD: &str = "a_version_no_build_registers_is_built_on_the_desktop";
/// `web_app`'s build of a version no build registers in the browser: the long tier's, its own row.
pub(super) const WEB_UNLISTED_BUILD: &str = "a_version_no_build_registers_is_built_in_the_browser";

/// The trial row `t` (its log `log`) run: what it needs first, then its test binaries, the outcome read as its harness
/// writes it; `builds`, the builds a per-build row runs on, to the child as `NGFXE_BUILDS`.
fn run_trial(root: &Path, log: &str, t: &Trial, builds: Option<&str>) -> (Outcome, String) {
    let mut program = None;
    match t.needs {
        Needs::Nothing => {}
        Needs::Die => {
            if !any_die() {
                return (
                    Outcome::Skip("no die in ngfxe factory's cache (`ngfxe factory build`)".to_owned()),
                    String::new(),
                );
            }
        }
        Needs::Program(p) => match desktop_build(root, p) {
            Ok(exe) => program = Some(exe.display().to_string()),
            Err(not) => return not,
        },
        Needs::Releases => match update_zips(root) {
            Ok(zips) => program = Some(zips),
            Err(not) => return not,
        },
        Needs::Gateway => match gateway_build(root) {
            Ok(exe) => program = Some(exe.display().to_string()),
            Err(not) => return not,
        },
        Needs::Cli => match cli_build(root) {
            Ok(exe) => program = Some(exe.display().to_string()),
            Err(not) => return not,
        },
    }
    let mut envs: Vec<(&str, String)> = Vec::new();
    for e in t.envs {
        envs.push(match *e {
            Env::Set(k, v) => (k, v.to_owned()),
            Env::WebDist(k) => (k, validate_dir(root).join("web").display().to_string()),
            Env::OwnOr(k, default) => (
                k,
                std::env::var(k)
                    .ok()
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| default.to_owned()),
            ),
            Env::Program(k) => match &program {
                Some(exe) => (k, exe.clone()),
                None => {
                    return (
                        Outcome::Fail(format!("{log}: {k} names a program the row does not build")),
                        String::new(),
                    );
                }
            },
        });
    }
    if let Some(ids) = builds {
        envs.push(("NGFXE_BUILDS", ids.to_owned()));
    }
    let envs: Vec<(&str, &str)> = envs.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let res = cargo_step_env(root, log, &trial_args(t, t.threads.count()), &envs);
    match t.harness {
        Harness::Libtest => res,
        Harness::Mimic => mimic_outcome(res),
    }
}

impl Threads {
    /// The count passed, if any.
    fn count(self) -> Option<usize> {
        let quota = || crate::util::roots::jobs().unwrap_or(1);
        match self {
            Self::Own => None,
            Self::One => Some(1),
            Self::Quota => Some(quota()),
            Self::QuotaUpTo(n) => Some(quota().min(n).max(1)),
            Self::SetOr(n) => Some(crate::util::roots::jobs_set().ok().flatten().unwrap_or(n)),
        }
    }
}

/// The features a package's trials are built with, beyond its own defaults: the desktop's core is one of the driver's;
/// the bench's TIKU machine, which its `same` trial runs, is the bench's `tiku`.
const TRIAL_FEATURES: [(&str, &str); 2] = [("ngfxe-app-driver", "native"), ("ngfxe-bench", "tiku")];

/// The row's cargo arguments, `threads` its thread count: `--` only when something follows it.
fn trial_args(t: &Trial, threads: Option<usize>) -> Vec<String> {
    let mut a = s(&["test", "--profile", "gate", "--locked", "-p", t.package]);
    for (_, f) in TRIAL_FEATURES.iter().filter(|(p, _)| *p == t.package) {
        a.extend(s(&["--features", f]));
    }
    for test in t.tests {
        a.extend(s(&["--test", test]));
    }
    let mut after = s(t.args);
    after.extend(threads.map(|n| format!("--test-threads={n}")));
    if !after.is_empty() {
        a.push("--".to_owned());
        a.extend(after);
    }
    a
}

/// The trials' rows of the table: (key, row).
fn trials() -> impl Iterator<Item = (&'static str, &'static Trial)> {
    STEPS.iter().filter_map(|r| match &r.run {
        Run::Trial(t) => Some((r.key, t)),
        _ => None,
    })
}

/// The test targets the trials' rows run, each once: `check-scopes` holds each to a test target of the workspace, so a
/// renamed trial cannot leave its step unnoticed.
pub(crate) fn trial_binaries() -> BTreeSet<&'static str> {
    trials().flat_map(|(_, t)| t.tests.iter().copied()).collect()
}

/// Every test target a row of the table names (`--test <target>` of a trial's or a feature bundle's command line),
/// with its package where the row says it: what `check-scopes` registers as the steps' targets (the feature bundles'
/// targets among them).
pub(crate) fn test_targets() -> BTreeSet<&'static str> {
    let mut out = trial_binaries();
    for row in STEPS {
        if let Run::Feature(args, _) = row.run {
            out.extend(args.windows(2).filter(|w| w[0] == "--test").map(|w| w[1]));
        }
    }
    out
}

/// Whether a row of the table runs `test` — an ignored test of `package`'s target `target` — and so covers it (the
/// coverage check by trial): a trial row naming the target in the package, run with `--ignored`
/// (or `--include-ignored`), whose filters select the test as libtest selects it — a positional filter a substring of
/// its name (its name with `--exact`), no `--skip` a substring of it (its name with `--exact`). `test` `None` asks of
/// the target whole: a libtest-mimic target's trials are named at run time, and a row naming it covers them (its
/// tier's switch, an `Env::Set`, registers them unignored). A feature bundle's row (a family's trials, built with its
/// feature) covers by the same rule from its command line: its package after `-p`, its targets after `--test`, its
/// test arguments after `--`, which must ask for the ignored tests even of the target whole.
pub(crate) fn covers(package: &str, target: &str, test: Option<&str>) -> bool {
    let by_trial = trials().any(|(_, t)| {
        if t.package != package || !t.tests.contains(&target) {
            return false;
        }
        let Some(name) = test else { return true };
        selects(t.args, name)
    });
    by_trial
        || feature_runs().any(|(p, targets, args)| {
            p == package
                && targets.contains(&target)
                && test.map_or_else(|| selects(args, ""), |name| selects(args, name))
        })
}

/// The feature bundles' rows as cargo runs them: the package (`-p`), the test targets (`--test`) and the arguments
/// after `--`.
fn feature_runs() -> impl Iterator<Item = (&'static str, Vec<&'static str>, &'static [&'static str])> {
    STEPS.iter().filter_map(|r| match r.run {
        Run::Feature(args, _) => {
            let package = args.windows(2).find(|w| w[0] == "-p").map(|w| w[1])?;
            let targets = args.windows(2).filter(|w| w[0] == "--test").map(|w| w[1]).collect();
            let after = args.iter().position(|a| *a == "--").map_or(&[][..], |i| &args[i + 1..]);
            Some((package, targets, after))
        }
        _ => None,
    })
}

/// Whether libtest, given `args` after `--`, runs the ignored test `name` (see [`covers`]).
fn selects(args: &[&str], name: &str) -> bool {
    let exact = args.contains(&"--exact");
    let ignored = args.iter().any(|a| *a == "--ignored" || *a == "--include-ignored");
    let (mut filters, mut skips): (Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match *a {
            "--skip" => skips.extend(it.next().copied()),
            a if a.starts_with("--") => {}
            a => filters.push(a),
        }
    }
    let hit = |f: &str| if exact { f == name } else { name.contains(f) };
    ignored && (filters.is_empty() || filters.iter().any(|f| hit(f))) && !skips.iter().any(|s| hit(s))
}

/// The test targets with ignored tests no step runs (all of them, or some legs: a target a step names may be here for
/// its other legs), each run by hand, with why: (`package/test target`, reason). `check-scopes` holds every other
/// ignored test of the workspace to a row that runs it ([`covers`]), and each row here to such a target.
pub(crate) const ON_DEMAND: [(&str, &str); 11] = [
    ("ngfxe-args/flags", "a generator: writes the command line's flag map"),
    (
        "ngfxe-fuzz/fuzz_targets",
        "a generator: writes the cargo-fuzz targets and their manifest from the harnesses' table; its check runs with \
         the crate's tests",
    ),
    (
        "ngfxe-skin/drawn",
        "a generator: writes the tests' drawn package (tests/fixtures/drawn-phone/) again; its checks run with \
         the crate's tests",
    ),
    (
        "ngfxe-cpu-c55x/mutation_heavy",
        "the mutation tests' second slice: the second mutation stage runs it (mutants-heavy.toml)",
    ),
    (
        "ngfxe-cpu-c55x/examples",
        "a listing for the reader: every vector's bytes, disassembly and verdict",
    ),
    (
        "ngfxe-cpu-c55x/n_version",
        "the mutation slice: cargo mutants and tests/faults.rs run it; the fast tier runs its drivers in ngfxe-tests",
    ),
    (
        "ngfxe-um/fixed_same",
        "the noise's radius for all 2^32 words: minutes on every processor of a large machine; the fast tier runs those \
         where the radius steps, those near a power of two, and a stride",
    ),
    (
        "ngfxe-emu-machine/pair",
        "a measurement: what a hand-off between two nodes costs this host, run in release, alone",
    ),
    (
        "ngfxe-fw-facade/wd2",
        "its check of a ROM dump: a developer's own dump, which the test's own variable names",
    ),
    (
        "ngfxe-tests/lle_batch",
        "its speed smoke: this host's numbers; the bench's quiet slot takes the numbers of record",
    ),
    (
        "ngfxe-tests/lle_interleave",
        "its speed smoke: this host's numbers; the bench's quiet slot takes the numbers of record",
    ),
];

/// Whether the firmware trials' or the archive tier's filter runs `target`'s ignored trials (its binary one of
/// [`FIRMWARE_TRIAL_BINARIES`]: the archive tier runs them with `--run-ignored all`).
pub(crate) fn walked(target: &str) -> bool {
    FIRMWARE_TRIAL_BINARIES.iter().any(|b| glob_match(b, target))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::{
        FIRMWARE_TRIAL_BINARIES, FIRMWARE_TRIALS, ON_DEMAND, Runner, TIERS, alone, archive_filter, covers,
        doc_features, feature_gated_clippy_lints, feature_runs, selects, test_host_crates, trial_args, trials, walk,
    };
    use crate::gate::validate::steps::{Harness, In, Run, STEPS};
    use crate::util::workspace::Member;

    /// The crates with a tier's host of their own: a member that declares `test-host` is found, whatever it turns on;
    /// one without the feature, one whose feature turns another crate's `test-host` on, and one with no features at all
    /// are not; sorted by name.
    #[test]
    fn a_crate_that_declares_test_host_is_found_and_nothing_else() {
        let member = |name: &str, features: &[(&str, &[&str])]| Member {
            name: name.to_owned(),
            features: features
                .iter()
                .map(|(f, on)| ((*f).to_owned(), on.iter().map(|s| (*s).to_owned()).collect()))
                .collect(),
            ..Member::default()
        };
        let ws = [
            member("ngfxe-zeta", &[("test-host", &["windows/Win32_Foundation"])]),
            member("ngfxe-plain", &[("ts", &[])]),
            member("ngfxe-user", &[("e2e", &["ngfxe-zeta/test-host"])]),
            member("ngfxe-alpha", &[("default", &[]), ("test-host", &[])]),
            member("ngfxe-none", &[]),
        ];
        assert_eq!(test_host_crates(&ws), ["ngfxe-alpha", "ngfxe-zeta"]);
        assert!(test_host_crates(&ws[1..3]).is_empty());
        assert!(test_host_crates(&[]).is_empty());
    }

    /// The documentation's second pass finds the phone families by the crates of products they bring, and turns each on
    /// where it is declared; in the workspace itself it has what the families' clippy rows have.
    #[test]
    fn the_documentation_is_made_with_every_phone_family() {
        let member = |name: &str, features: &[(&str, &[&str])]| Member {
            name: name.to_owned(),
            features: features
                .iter()
                .map(|(f, on)| ((*f).to_owned(), on.iter().map(|s| (*s).to_owned()).collect()))
                .collect(),
            ..Member::default()
        };
        let app = member("ngfxe-app", &[("fam", &["ngfxe-catalogue/fam"]), ("ts", &[])]);
        let node = member("ngfxe-node", &[("xlat-native", &["dep:ngfxe-xlat"])]);
        let engine = member("ngfxe-xlat", &[("copr", &[]), ("ops", &[])]);
        let catalogue = member(
            "ngfxe-catalogue",
            &[("fam", &["dep:ngfxe-products-fam"]), ("std", &["ngfxe-desc/std"])],
        );
        assert_eq!(
            doc_features(&[node.clone(), catalogue, engine, app.clone()]),
            [
                "ngfxe-app/fam",
                "ngfxe-catalogue/fam",
                "ngfxe-node/xlat-native",
                "ngfxe-xlat/copr"
            ]
        );
        assert!(doc_features(&[node, app]).is_empty(), "no catalogue, no families");
        let ws = crate::util::workspace::load(&crate::util::tree::repo_root()).unwrap();
        let on = doc_features(&ws.members);
        for key in ["features-tiku-clippy", "features-wd2-clippy"] {
            let args = STEPS.iter().find_map(|r| match r.run {
                Run::Feature(args, _) if r.key == key => Some(args),
                _ => None,
            });
            let row = args.unwrap().windows(2).find(|w| w[0] == "--features").unwrap()[1];
            for f in row.split(',') {
                assert!(on.iter().any(|o| o == f), "{key} has {f}, the documentation doesn't");
            }
        }
    }

    /// A family's clippy row turns the family's feature on in every crate that declares it, as the manifests have them,
    /// and a row of several families does so for each: a crate that gains the feature and is left out of its row would
    /// be linted without it.
    #[test]
    fn the_clippy_row_of_a_family_names_every_crate_with_its_feature() {
        let ws = crate::util::workspace::load(&crate::util::tree::repo_root()).unwrap();
        for (key, families) in [
            ("features-tiku-clippy", &["tiku"][..]),
            ("features-wd2-clippy", &["wd2", "upp-omap1"]),
            ("features-tiku-wd2-clippy", &["tiku", "wd2"]),
        ] {
            let args = STEPS
                .iter()
                .find_map(|r| match r.run {
                    Run::Feature(args, _) if r.key == key => Some(args),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("no feature row {key}"));
            let on = args.windows(2).find(|w| w[0] == "--features").expect("a feature list")[1];
            let mut on: Vec<String> = on.split(',').map(str::to_owned).collect();
            on.sort_unstable();
            let mut declared: Vec<String> = families
                .iter()
                .flat_map(|f| {
                    let with = ws.members.iter().filter(|m| m.features.contains_key(*f));
                    with.map(move |m| format!("{}/{f}", m.name))
                })
                .collect();
            declared.sort_unstable();
            assert_eq!(on, declared, "{key}");
        }
    }

    /// Every trial that only a family's feature builds is run by a row: a test target of the trials' manifest whose
    /// `required-features` name the family is named by a row that turns it on. No row would tell that one no longer
    /// builds or fails.
    #[test]
    fn every_trial_of_a_family_is_named_by_a_row() {
        let manifest = crate::util::tree::repo_root().join("tests/Cargo.toml");
        let manifest: toml::Table = toml::from_str(&std::fs::read_to_string(manifest).unwrap()).unwrap();
        let runs = |target: &str, family: &str| {
            STEPS.iter().any(|r| match r.run {
                Run::Feature(args, _) => {
                    args.windows(2).any(|w| w == ["--test", target])
                        && args
                            .windows(2)
                            .any(|w| w[0] == "--features" && w[1].split(',').any(|f| f == family))
                }
                _ => false,
            })
        };
        let (mut seen, mut unnamed) = (0, Vec::new());
        for t in manifest["test"].as_array().expect("the trials") {
            let name = t["name"].as_str().expect("a name");
            let needs = t.get("required-features").and_then(toml::Value::as_array);
            for f in needs.into_iter().flatten().filter_map(toml::Value::as_str) {
                if matches!(f, "tiku" | "wd2") {
                    seen += 1;
                    if !runs(name, f) {
                        unnamed.push(name);
                    }
                }
            }
        }
        assert!(seen > 0, "no trial needs a family's feature");
        assert!(unnamed.is_empty(), "no row runs {unnamed:?}");
    }

    /// A clippy lint allowed or expected under a feature is found, wherever its predicate and its lints are written;
    /// one allowed under a target, a rustc lint under a feature and a derive under a feature are not.
    #[test]
    fn a_feature_gated_clippy_allow_is_found_and_nothing_else() {
        let found = [
            "#![cfg_attr(\n    feature = \"ts\",\n    allow(\n        clippy::large_stack_frames,\n        reason = \"x\"\n    )\n)]",
            "#[cfg_attr(all(feature = \"node-upp\", feature = \"node-tiku\"), expect(clippy::large_enum_variant, reason = \"y\"))]",
            "fn f() {}\n#[cfg_attr(not(feature = \"a\"), allow(clippy::too_many_lines))]\nfn g() {}",
        ];
        for t in found {
            assert!(feature_gated_clippy_lints(t), "{t}");
        }
        let not = [
            "#![cfg_attr(target_arch = \"wasm32\", expect(clippy::arc_with_non_send_sync, reason = \"a feature of the web\"))]",
            "#![cfg_attr(not(any(feature = \"node-upp\", feature = \"node-tiku\")), allow(unused_variables, reason = \"z\"))]",
            "#[cfg_attr(feature = \"ts\", derive(ts_rs::TS))]\npub struct S;",
            "// clippy:: allow( feature\nfn h() {}",
            "// #[cfg_attr(feature = \"ts\", allow(clippy::large_stack_frames))]\nfn i() {}",
            "const T: &str = \"#![cfg_attr(feature = \\\"ts\\\", allow(clippy::large_stack_frames))]\";",
        ];
        for t in not {
            assert!(!feature_gated_clippy_lints(t), "{t}");
        }
    }

    /// The binaries `check-scopes` holds to test targets are the filter's own alternatives, in its order.
    #[test]
    fn the_firmware_trials_binaries_are_the_filters() {
        let alts: Vec<String> = FIRMWARE_TRIAL_BINARIES.iter().map(|b| b.replace('*', ".*")).collect();
        let want = format!("binary_id(/::({})$/)", alts.join("|"));
        assert!(
            FIRMWARE_TRIALS.contains(&want),
            "{FIRMWARE_TRIALS} does not name {want}"
        );
    }

    /// The archive tier walks the firmware trials but the dies' kind and the gate's own switched binaries.
    #[test]
    fn the_archive_tier_walks_the_collections_not_the_dies() {
        let f = archive_filter();
        assert!(f.starts_with(&format!("({FIRMWARE_TRIALS}) - ")), "{f}");
        assert!(f.ends_with(r"- test(/^\[NGFXE_CACHE\]/)"), "{f}");
    }

    /// Each row run by hand is `package/target` with a reason (`check-scopes` holds them to the tree).
    #[test]
    fn a_row_run_by_hand_names_its_package_and_says_why() {
        for (row, why) in ON_DEMAND {
            let (p, t) = row.split_once('/').unwrap_or_default();
            assert!(p.starts_with("ngfxe-") && !t.is_empty() && !t.contains('/'), "{row}");
            assert!(why.len() > 10, "{row}: {why}");
        }
    }

    /// The table's keys are unique (a log and a `steps.json` row each), a tier lists each name once, the long tier is
    /// the default tier's rows with the A/B's long twin in its place and the long rows after, and every trial row runs
    /// in the default or the long tier exactly once.
    #[test]
    fn the_table_is_one_row_a_step() {
        let keys: BTreeSet<&str> = STEPS.iter().map(|r| r.key).collect();
        assert_eq!(keys.len(), STEPS.len(), "a key twice");
        let listed = |tier: &str| {
            let mut r = Runner::new(Path::new("."), true);
            walk(&mut r, tier).unwrap();
            r.steps.iter().map(|s| s.key.clone()).collect::<Vec<_>>()
        };
        for tier in TIERS {
            let l = listed(tier);
            let unique: BTreeSet<&String> = l.iter().collect();
            assert_eq!(unique.len(), l.len(), "{tier}: a step twice");
            let want: Vec<String> = STEPS
                .iter()
                .filter(|r| r.tier.runs_in(tier))
                .map(|r| r.key.to_owned())
                .collect();
            assert_eq!(l, want, "{tier}: the table's rows in order");
        }
        let (default, long) = (listed("default"), listed("long"));
        let twin = default.iter().position(|k| k == "parity-ab").expect("the A/B");
        assert_eq!(long[twin], "parity-ab-long");
        assert_eq!(default[..twin], long[..twin]);
        assert_eq!(default[twin + 1..], long[twin + 1..default.len()]);
        for (key, t) in trials() {
            let runs = long.iter().filter(|k| *k == key).count();
            assert_eq!(runs, 1, "`{key}` is run {runs} times");
            assert!(!t.tests.is_empty(), "`{key}` runs no test target");
        }
        // a trial row is never the fast tier's (its binaries are the gate profile's firmware trials)
        assert!(
            STEPS
                .iter()
                .all(|r| !matches!(r.run, Run::Trial(_)) || r.tier != In::Fast)
        );
    }

    /// Every row of the table in order, a line each: its key, the tiers it runs in (its `In`: `fast`, `default`,
    /// `default-only`, `long-twin`, `long`, `archive`, `parity`) and its family where it has one. A change that adds,
    /// moves or drops a row, or gives one another tier or family, changes this list too, a line a row, so two changes
    /// that add rows at different places merge as text.
    const ROWS: &str = "
check-commits fast
fmt fast
clippy fast
clippy-wasm32 fast
clippy-alone fast
android-library fast
android-shell fast
tests fast
tests-test-host fast
rustdoc fast
doctests fast
no_std fast
features-all fast
features-catalogue fast
features-xlat-without-copr fast
features-assembly-without-lle fast
features-assembly-with-tiku fast
features-factory-with-tiku fast
features-tiku-trials fast
features-tiku-tables fast
features-shell-with-tiku fast
features-tiku-scenarios fast
features-tiku-alike fast
features-model-names-with-tiku fast
features-chip-names-with-tiku fast
features-skins-with-tiku fast
features-catalogue-with-tiku fast
features-assembly-with-wd2 fast
features-assembly-wd2-lle fast
features-factory-with-wd2 fast
features-wd2-tables fast
features-wd2-trials fast
features-session-with-wd2 fast
features-wd2-identify-trial fast
features-wd2-scenarios fast
features-shell-with-wd2 fast
features-wd2-alike fast
features-model-names-with-wd2 fast
features-chip-names-with-wd2 fast
features-skins-with-wd2 fast
features-skins-with-upp-omap1 fast
features-debt-with-upp-omap1 fast
features-catalogue-with-wd2 fast
features-catalogue-with-tiku-wd2 fast
features-catalogue-with-upp-omap1 fast
features-cli-images fast
features-tiku-clippy fast
features-apps-with-upp-omap1 fast
features-camera-settings fast
features-board-flash fast
features-wd2-clippy fast
features-tiku-wd2-clippy fast
features-desktop-test-host-clippy fast
check-layers-self-test fast
check-layers fast
check-unused-deps-self-test fast
check-unused-deps fast
check-compositions-self-test fast
check-compositions fast
check-copies-self-test fast
check-copies fast
check-errors-self-test fast
check-errors fast
check-homes-self-test fast
check-homes fast
check-fuzz-or-lint-self-test fast
check-fuzz-or-lint fast
check-twins-self-test fast
check-twins fast
check-scopes-self-test fast
check-scopes fast
check-no-model-names-self-test fast
check-no-model-names fast
check-no-chip-names-self-test fast
check-no-chip-names fast
check-reexports-self-test fast
check-reexports fast
check-no-globals-self-test fast
check-no-globals fast
check-unsafe-self-test fast
check-unsafe fast
check-view-orders-self-test fast
check-view-orders fast
check-flags-self-test fast
check-flags fast
check-listings fast
check-registry fast
check-skin-schema fast
check-headless-self-test fast
check-headless fast
check-residue-self-test fast
check-residue fast
check-citations-self-test fast
check-citations fast
check-send-self-test fast
check-send fast
check-debt-self-test fast
check-debt fast
check-facts-self-test fast
check-facts fast
metrics-self-test fast
gen-products fast
gen-signatures fast
gen-census fast
gen-ts fast
gen-flag-map fast
gen-crates fast
gen-env fast
gen-thanks fast
catalog-check fast
gen-emulation fast
npm-licences fast
npm-check fast
notices-check fast
check-spdx fast
check-size fast
guard-self-test fast
guard fast
check-docs fast
skins-check fast
sounds-check fast
assets-attribution fast
counts-check fast
clippy-conf fast
parity-path fast
gui-path fast
web-static fast
typos fast
taplo fast
deny fast
fuzz-lock fast
features-assembly-no-family default
features-toy-family default
features-family-no-node default upp
features-tiku-alone default tiku
features-tiku-boot default tiku
features-tiku-content default tiku
features-tiku-radio default tiku
features-tiku-app-stop default tiku
features-wd2-alone default wd2
features-upp-omap1-alone default upp-omap1
features-wd2-factory default wd2
features-upp-omap1-factory default upp-omap1
features-upp-omap1-phones default upp-omap1
features-upp-omap1-use default upp-omap1
features-wd2-identify default wd2
features-tiku-variants default tiku
features-wd2-variants default wd2
features-wd2-mcu-boot default wd2
features-wd2-boot default wd2
fw-wd2-trials default
features-driver-alone default
firmware-trials default
golden-trials default upp
scenarios-default default upp
scenarios-tiku default tiku
scenarios-wd2 default wd2
midlets default
features-tiku-load default tiku
phone-media default upp
nor-dump default
internet default upp
features-wd2-internet default wd2
operator-settings default upp
left-alone default upp
parity-ab default-only
parity-ab-long long-twin
replay-trial default upp
live-media default upp
xlat-lockstep default upp
xlat-web default upp
hostlink-fbus default upp
session-links default upp
virtual-pc default upp
content-install default upp
sim-kept default upp
start-again default upp
personal-data default upp
phone-files default upp
cover default upp
coverage default upp
accessory default upp
headset default upp
web-dsp default upp
desktop-trials default upp
linux-leg default
deploy-check default
web-build default
desktop-core default upp
web-themes default
web-core default upp
web-sounds default
web-app-size default
studio-size default
web-app-browser default upp
web-studio-browser default
web-catalog-browser default
desktop-app default upp
desktop-update default
desktop-studio default
web-live default upp
metrics default
audit-sampled default upp
features-tiku-radio-long long tiku
features-tiku-infrared-long long tiku
features-tiku-devices-long long tiku
features-tiku-dsps long tiku
features-tiku-idle long tiku
features-tiku-panel long tiku
features-tiku-selftest-parts long tiku
features-tiku-music-clips long tiku
features-tiku-clock long tiku
features-tiku-usb long tiku
features-tiku-sync long tiku
features-upp-omap1-use-long long upp-omap1
bench-same long tiku
scenarios-long long upp
scenarios-tiku-long long tiku
scenarios-wd2-long long wd2
scenarios-bare long upp
scenarios-bare-long long upp
internet-replay long upp
poc-link long upp
scenarios-starts long upp
snapshot-plans long upp
factory-build long upp
desktop-core-factory long upp
web-app-unlisted long upp
hostlink-irda long upp
upp-modem long upp
phonetools long upp
singlestep-all long
audit-full long upp
bench long
bench-browser long
radare2-compare long
c55x-replay-boots long upp
lle-liveness-determinism long upp
lle-soaks long upp
lle-sound long upp
volume long upp
dsp-amr long upp
lle-ladder long upp
lle-gprs long upp
features-wd2-liveness long wd2
features-wd2-network long wd2
features-operator-settings long
features-left-alone long
features-wd2-internet-long long wd2
features-wd2-profile long wd2
features-wd2-alarm long wd2
features-wd2-clock long wd2
features-wd2-panel long wd2
features-wd2-card long wd2
features-wd2-flash long wd2
features-wd2-files long wd2
features-wd2-recorder long wd2
features-wd2-camera long wd2
features-wd2-infrared long wd2
features-wd2-bluetooth long wd2
features-wd2-headset long wd2
features-wd2-usb long wd2
features-wd2-sync long wd2
features-wd2-app-card long wd2
features-wd2-mrouter long wd2
features-wd2-modem long wd2
features-wd2-battery long wd2
features-wd2-restart long wd2
features-wd2-sim long wd2
long-sounds-variants long
long-lle-codecs long upp
long-lle-shadow long upp
long-lle-batch long upp
long-lle-interleave long upp
long-lle-rf long upp
long-lle-search long upp
long-lle-speech long upp
long-hle-speech long upp
long-hle-audio long upp
differential-heavy long
timer-stores-heavy long wd2
two-cores-heavy long tiku
counts-fit long
fuzz-smoke long
guard-history long
archive archive
parity-tier-ab parity
";

    /// The rows of [`ROWS`]: key, tiers, family.
    fn listed() -> Vec<(&'static str, &'static str, Option<&'static str>)> {
        ROWS.lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| {
                let mut w = l.split_whitespace();
                (w.next().unwrap_or_default(), w.next().unwrap_or_default(), w.next())
            })
            .collect()
    }

    /// The table is [`ROWS`], row for row; on a difference the test prints the list to put in its place.
    #[test]
    fn the_table_is_the_listed_rows() {
        let now: Vec<String> = STEPS
            .iter()
            .map(|r| {
                let tiers = match r.tier {
                    In::Fast => "fast",
                    In::Default => "default",
                    In::DefaultOnly => "default-only",
                    In::LongTwin => "long-twin",
                    In::Long => "long",
                    In::Archive => "archive",
                    In::Parity => "parity",
                };
                match r.family {
                    Some(f) => format!("{} {tiers} {f}", r.key),
                    None => format!("{} {tiers}", r.key),
                }
            })
            .collect();
        let want: Vec<String> = ROWS
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(str::to_owned)
            .collect();
        assert!(
            now == want,
            "the table is not ROWS; ROWS as the table is:\n{}",
            now.join("\n")
        );
    }

    /// Each tier walks the rows [`ROWS`] lists for it, in order, and the default tier with a family the rows of that
    /// family and of none: a fast row runs in the fast, default and long tiers, a default row in the default and
    /// long, the A/B's default row in the default tier and its twin in the long, a long row in the long tier.
    #[test]
    fn each_tier_walks_the_listed_rows() {
        let runs_in = |tiers: &str, tier: &str| match tiers {
            "fast" => matches!(tier, "fast" | "default" | "long"),
            "default" => matches!(tier, "default" | "long"),
            "default-only" => tier == "default",
            "long-twin" | "long" => tier == "long",
            "archive" => tier == "archive",
            "parity" => tier == "parity",
            other => panic!("`{other}` names no tiers"),
        };
        let rows = listed();
        let repo = crate::util::tree::repo_root();
        for (tier, family) in [
            ("fast", None),
            ("default", None),
            ("default", Some("upp")),
            ("default", Some("tiku")),
            ("default", Some("wd2")),
            ("default", Some("upp-omap1")),
            ("long", None),
            ("archive", None),
            ("parity", None),
        ] {
            let want: Vec<&str> = rows
                .iter()
                .filter(|(_, tiers, f)| runs_in(tiers, tier) && (family.is_none() || f.is_none() || *f == family))
                .map(|(k, ..)| *k)
                .collect();
            let got = super::super::tier_keys(&repo, tier, family).unwrap();
            assert_eq!(got, want, "tier `{tier}`, family {family:?}");
        }
    }

    /// The tiku boot row alone runs its programs at once: a feature bundle of several programs that gives them no
    /// thread count; each program's `cargo test` is the row's with the other programs' `--test` taken out.
    #[test]
    fn the_tiku_boot_rows_programs_run_at_once_each_its_own_cargo_test() {
        let at_once: Vec<&str> = STEPS.iter().filter(|r| r.at_once).map(|r| r.key).collect();
        assert_eq!(at_once, ["features-tiku-boot"]);
        let row = STEPS.iter().find(|r| r.at_once).unwrap();
        let Run::Feature(args, _) = row.run else {
            panic!("not a feature bundle")
        };
        assert!(!args.iter().any(|a| a.starts_with("--test-threads")), "{args:?}");
        let alone_of = |p: &str| alone(args, p).join(" ");
        assert_eq!(
            alone_of("tiku_bringup"),
            "test --profile gate -p ngfxe-tests --features tiku --test tiku_bringup --locked"
        );
        for p in ["tiku_boot", "tiku_first_boot"] {
            assert_eq!(alone_of(p).matches("--test ").count(), 1, "{p}");
            assert!(alone_of(p).contains(&format!("--test {p} ")), "{p}");
        }
    }

    /// Four rows' command lines, the thread count given.
    #[test]
    fn a_rows_command_line_is_the_steps() {
        let args = |key: &str, threads: Option<usize>| {
            let t = trials().find(|(k, _)| *k == key).expect("a row").1;
            trial_args(t, threads).join(" ")
        };
        assert_eq!(
            args("golden-trials", Some(3)),
            "test --profile gate --locked -p ngfxe-tests --test golden_trials -- --test-threads=3"
        );
        assert_eq!(
            args("desktop-core", Some(2)),
            "test --profile gate --locked -p ngfxe-tests --test desktop_core -- --ignored --skip \
             a_firmware_image_is_built_from_a_persons_package --skip a_firmware_image_is_built_from_a_persons_folder \
             --skip a_version_no_build_registers_is_built_on_the_desktop --test-threads=2"
        );
        assert_eq!(
            args("singlestep-all", None),
            "test --profile gate --locked -p ngfxe-cpu-arm --test singlestep"
        );
        assert_eq!(
            args("differential-heavy", None),
            "test --profile gate --locked -p ngfxe-tests --test c55x_decode --test c55x_rows --test c55x_sequences \
             --test c55x_modes -- --ignored"
        );
        assert_eq!(
            args("audit-sampled", Some(6)),
            "test --profile gate --locked -p ngfxe-tests --test audit_boots -- --ignored sampled --test-threads=6"
        );
    }

    /// A row read as libtest-mimic's gives its binary at most one filter: that harness refuses a second, where libtest
    /// takes any number.
    #[test]
    fn a_mimic_row_gives_one_filter() {
        for (key, t) in trials().filter(|(_, t)| t.harness == Harness::Mimic) {
            let mut filters = 0;
            let mut args = t.args.iter();
            while let Some(a) = args.next() {
                if *a == "--skip" {
                    args.next();
                } else if !a.starts_with("--") {
                    filters += 1;
                }
            }
            assert!(filters <= 1, "`{key}` gives {filters} filters");
        }
    }

    /// The per-build rows' tests that run every build they take whatever `NGFXE_BUILDS` says: `--builds` and the
    /// covering set do not narrow them.
    const NOT_NARROWED: [&str; 15] = [
        "c55x_replay",
        "factory",
        "golden_trials",
        "hostlink_fbus",
        "hostlink_irda",
        "lle_batch",
        "lle_gprs",
        "lle_interleave",
        "lle_ladder",
        "lle_rf",
        "lle_runs",
        "lle_shadow",
        "poc_link",
        "snapshot_plans",
        "xlat_lockstep",
    ];

    /// A per-build row's trials narrow by the builds the row sends them (`NGFXE_BUILDS`: `Builds::selected`, or
    /// `selected_die_or_skip`, in the trial's source), but those [`NOT_NARROWED`] names; a trial that narrows leaves
    /// that list.
    #[test]
    fn a_per_build_rows_trials_narrow_by_the_builds_it_sends() {
        let dir = crate::util::tree::repo_root().join("tests").join("tests");
        let narrows = |target: &str| {
            let src = std::fs::read_to_string(dir.join(format!("{target}.rs")))
                .or_else(|_| std::fs::read_to_string(dir.join(target).join("main.rs")))
                .unwrap_or_else(|e| panic!("{target}'s source: {e}"));
            src.contains(".selected()") || src.contains("selected_die_or_skip(")
        };
        let mut seen = BTreeSet::new();
        for s in STEPS.iter().filter(|s| s.per_build) {
            let Run::Trial(t) = &s.run else { continue };
            assert_eq!(
                t.package, "ngfxe-tests",
                "`{}`: a per-build row of another package",
                s.key
            );
            for &target in t.tests {
                seen.insert(target);
                if NOT_NARROWED.contains(&target) {
                    assert!(
                        !narrows(target),
                        "`{target}` narrows by NGFXE_BUILDS: it leaves NOT_NARROWED"
                    );
                } else {
                    assert!(
                        narrows(target),
                        "`{}` sends NGFXE_BUILDS to `{target}`, whose trials do not read it (`Builds::selected`)",
                        s.key
                    );
                }
            }
        }
        for target in NOT_NARROWED {
            assert!(seen.contains(target), "`{target}` is no per-build row's");
        }
    }

    /// The coverage by trial: `desktop_core`'s factory build is the long tier's row's (`--exact`), its other ignored
    /// tests the default tier's (`--skip` it); the audit's filters pick its legs by the trials' names (libtest-mimic
    /// matches a filter as libtest does, within the name); a target no row names is run by none; a libtest-mimic
    /// target is covered whole by the row naming it.
    #[test]
    fn a_rows_filters_select_the_ignored_tests_libtest_would() {
        let factory = super::DESKTOP_FACTORY_BUILD;
        assert!(covers("ngfxe-tests", "desktop_core", Some(factory)));
        assert!(covers("ngfxe-tests", "desktop_core", Some(super::DESKTOP_FOLDER_BUILD)));
        // a version no build registers, built on the desktop and in the browser: the long tier's rows
        assert!(covers(
            "ngfxe-tests",
            "desktop_core",
            Some(super::DESKTOP_UNLISTED_BUILD)
        ));
        assert!(covers("ngfxe-tests", "web_app", Some(super::WEB_UNLISTED_BUILD)));
        let long_only = |key: &str, test: &str| {
            let t = trials().find(|(k, _)| *k == key).expect("a row").1;
            selects(t.args, test)
        };
        assert!(
            !long_only("desktop-core", super::DESKTOP_UNLISTED_BUILD),
            "the default row skips it"
        );
        assert!(
            long_only("desktop-core-factory", super::DESKTOP_UNLISTED_BUILD),
            "the long row runs it"
        );
        assert!(
            !long_only("web-app-browser", super::WEB_UNLISTED_BUILD),
            "the default row skips it"
        );
        assert!(
            long_only("web-app-unlisted", super::WEB_UNLISTED_BUILD),
            "the long row runs it"
        );
        assert!(long_only(
            "web-app-browser",
            "a_phone_is_built_in_the_browser_from_the_installer_alone"
        ));
        assert!(covers(
            "ngfxe-tests",
            "desktop_core",
            Some("a_variant_is_built_on_the_desktop")
        ));
        assert!(covers(
            "ngfxe-tests",
            "desktop_core",
            Some("a_persons_package_is_identified")
        ));
        // a family's trials, built with its feature: the long tier's rows ask for the 6230's ignored trials on the
        // network and its Bluetooth trial; the default tier's run them unignored only
        assert!(covers("ngfxe-tests", "tiku_radio", None));
        assert!(covers(
            "ngfxe-tests",
            "tiku_radio",
            Some("tiku: a Java app over the air")
        ));
        assert!(covers("ngfxe-tests", "tiku_devices", Some("tiku: the Bluetooth chip")));
        assert!(
            !covers("ngfxe-tests", "tiku_boot", None),
            "no row asks for its ignored tests"
        );
        // the audit's trials, named at run time: `<leg> <build>`
        assert!(covers("ngfxe-tests", "audit_boots", Some("sampled ab12-0100")));
        assert!(covers(
            "ngfxe-tests",
            "audit_boots",
            Some("sampled: a late due is named ab12-0100")
        ));
        assert!(covers("ngfxe-tests", "audit_boots", Some("full ab12-0100")));
        assert!(covers("ngfxe-tests", "audit_boots", Some("full_lle ab12-0100")));
        assert!(!covers(
            "ngfxe-tests",
            "audit_boots",
            Some("an audit no row names ab12-0100")
        ));
        assert!(!covers("ngfxe-tests", "no_such_trial", None));
        assert!(
            !covers("ngfxe-other", "desktop_core", None),
            "another package's target of that name"
        );
        assert!(covers("ngfxe-tests", "golden_trials", None));
        // a family's firmware legs, run by its feature bundle's row with --include-ignored, not by its fast row
        assert!(covers("ngfxe-tests", "wd2_factory", Some("a firmware leg")));
        let fast = feature_runs()
            .filter(|(p, tests, _)| *p == "ngfxe-tests" && tests.contains(&"wd2_factory"))
            .filter(|(_, _, after)| !selects(after, "a firmware leg"))
            .count();
        assert_eq!(fast, 1, "the fast row runs its synthetic leg alone");
        assert!(
            !covers("ngfxe-emu-factory", "wd2_factory", None),
            "another package's target"
        );
        assert!(covers("ngfxe-tests", "wd2_identify", Some("a firmware leg")));
        // a libtest-mimic target, judged whole: its trials are named at run time
        assert!(covers("ngfxe-tests", "wd2_mcu_boot", None));
        assert!(covers("ngfxe-tests", "wd2_boot", None));
        assert!(covers("ngfxe-tests", "wd2_internet", None));
        assert!(covers("ngfxe-tests", "wd2_restart", None));
        // these rows run their trials unignored: none asks for ignored tests
        for t in [
            "wd2_liveness",
            "wd2_network",
            "wd2_profile",
            "wd2_alarm",
            "wd2_clock",
            "wd2_panel",
            "wd2_card",
            "wd2_flash",
            "wd2_files",
            "wd2_recorder",
            "wd2_battery",
            "wd2_camera",
            "wd2_infrared",
            "wd2_bluetooth",
            "wd2_headset",
            "wd2_mrouter",
            "wd2_usb",
            "wd2_sync",
            "tiku_usb",
            "wd2_modem",
            "tiku_sync",
            "omap1_desk",
            "omap1_calls",
            "omap1_radio",
        ] {
            assert!(
                !covers("ngfxe-tests", t, None),
                "{t}: no row asks for its ignored tests"
            );
        }
        // libtest's rules, alone
        assert!(selects(&["--ignored"], "x"));
        assert!(
            !selects(&[], "x"),
            "not run with --ignored: an ignored test does not run"
        );
        assert!(selects(&["--include-ignored", "a"], "xay"));
        assert!(!selects(&["--ignored", "--skip", "a"], "xay"));
        assert!(selects(&["--ignored", "--exact", "x"], "x"));
        assert!(!selects(&["--ignored", "--exact", "x"], "xy"));
        assert!(
            selects(&["--ignored", "--exact", "--skip", "x"], "xy"),
            "--exact skips the name only"
        );
    }
}
