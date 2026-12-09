// SPDX-License-Identifier: MPL-2.0

//! `npm`: the web workspace at the repository's root as the gate sees it: its lock ([`LOCK`]), its members
//! ([`members`]) and how npm is run in it ([`run`]).
//!
//! - `npm licences` -- every package each tracked lock ([`LOCKS`]) installs, its licence expression against
//!   `repo-policy.toml [npm]`: the allowed list, plus the licence of each exception whose glob names the package. A
//!   package that is not a dev package is shipped, and only an exception marked `shipped` counts for it. A package
//!   without a licence, or whose expression does not parse, fails. The locks alone are read: no network, no install
//!   (the fast tier's).
//! - `npm ci` -- `npm ci --ignore-scripts` when `node_modules` is missing or older than the lock (no package runs a
//!   script at install).
//! - `npm check` -- `npm ci` as needed, then every workspace's `typecheck` and `test` (tsc, Vitest) and the root's
//!   `test:browser` (node:test); in the fast tier, skipped loudly without Node.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::util::policy;
use crate::util::report::Print as _;
use crate::util::{
    process::has_program, process::merged, process::tail, report::Report, tree::any_glob, tree::validate_dir,
};

const USAGE: &str = "usage: cargo xtask npm licences|ci|check";

/// The workspace's lock, at the repository's root (the npm workspace's folder, beside `Cargo.toml`).
pub(crate) const LOCK: &str = "package-lock.json";

/// Every tracked lock: the workspace's, and the Workers' deploy tool's.
pub(crate) const LOCKS: [&str; 2] = [LOCK, "deploy/workers/package-lock.json"];

/// `npm`, as this host names it (`npm.cmd` on Windows, where a bare `npm` is a shell script).
pub(crate) fn npm() -> &'static str {
    if cfg!(windows) { "npm.cmd" } else { "npm" }
}

/// Whether Node and npm run here.
pub(crate) fn have_node() -> bool {
    has_program("node", &["--version"]) && has_program(npm(), &["--version"])
}

pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    match rest.first().map(String::as_str) {
        Some("licences" | "licenses") => Ok(licences(root)?.print()),
        Some("ci") => {
            ci(root)?;
            Ok(true)
        }
        Some("check") => Ok(check(root)?.print()),
        _ => bail!("{USAGE}"),
    }
}

/// Whether an SPDX licence expression is allowed by `allowed`: an `OR` when either side is, an `AND` when both are,
/// `X WITH E` when `X` is. A malformed expression (an unbalanced parenthesis, a dangling operator, an empty term) is
/// an error.
pub(crate) fn expression_ok(expr: &str, allowed: &BTreeSet<&str>) -> Result<bool, String> {
    let spaced = expr.replace('(', " ( ").replace(')', " ) ");
    let tokens: Vec<&str> = spaced.split_whitespace().collect();
    let mut at = 0;
    let ok = any_of(&tokens, &mut at, allowed)?;
    match tokens.get(at) {
        None => Ok(ok),
        Some(t) => Err(format!("`{t}` after a whole expression")),
    }
}

/// `or := and ('OR' and)*`, from `tokens[*at]` on.
fn any_of(tokens: &[&str], at: &mut usize, allowed: &BTreeSet<&str>) -> Result<bool, String> {
    let mut ok = all_of(tokens, at, allowed)?;
    while tokens.get(*at) == Some(&"OR") {
        *at += 1;
        ok |= all_of(tokens, at, allowed)?;
    }
    Ok(ok)
}

/// `and := term ('AND' term)*`.
fn all_of(tokens: &[&str], at: &mut usize, allowed: &BTreeSet<&str>) -> Result<bool, String> {
    let mut ok = term(tokens, at, allowed)?;
    while tokens.get(*at) == Some(&"AND") {
        *at += 1;
        ok &= term(tokens, at, allowed)?;
    }
    Ok(ok)
}

/// `term := '(' or ')' | id ['WITH' id]`.
fn term(tokens: &[&str], at: &mut usize, allowed: &BTreeSet<&str>) -> Result<bool, String> {
    fn id<'a>(t: Option<&&'a str>) -> Option<&'a str> {
        t.copied().filter(|t| !matches!(*t, "(" | ")" | "OR" | "AND" | "WITH"))
    }
    if tokens.get(*at) == Some(&"(") {
        *at += 1;
        let ok = any_of(tokens, at, allowed)?;
        if tokens.get(*at) != Some(&")") {
            return Err(String::from("an unclosed parenthesis"));
        }
        *at += 1;
        return Ok(ok);
    }
    let licence = id(tokens.get(*at)).ok_or("an empty term, or an operator without its operand")?;
    *at += 1;
    if tokens.get(*at) == Some(&"WITH") {
        id(tokens.get(*at + 1)).ok_or("`WITH` without its exception")?;
        *at += 2;
    }
    Ok(allowed.contains(licence))
}

/// A package's name from its lock path (`node_modules/@scope/name`, `node_modules/a/node_modules/b`).
pub(crate) fn package_of(path: &str) -> &str {
    path.rsplit_once("node_modules/").map_or(path, |(_, n)| n)
}

pub(crate) fn licences(root: &Path) -> Result<Report> {
    let mut r = Report::new("npm licences");
    let pol = policy::load(root)?;
    for x in &pol.npm.exceptions {
        if x.reason.trim().is_empty() {
            r.fail(format!("[npm] exception `{}` ({}): say why", x.package, x.license));
        }
        if x.license.is_empty() || x.license.contains([' ', '(', ')']) {
            r.fail(format!(
                "[npm] exception `{}` ({}): one licence id",
                x.package, x.license
            ));
        }
    }
    let base: BTreeSet<&str> = pol.npm.licenses.iter().map(String::as_str).collect();
    for lock in LOCKS {
        lock_licences(root, lock, &pol.npm, &base, &mut r)?;
    }
    r.note(format!("allowed: {}", pol.npm.licenses.join(", ")));
    Ok(r)
}

/// [`licences`] for the packages of one lock, into `r`.
fn lock_licences(root: &Path, lock: &str, npm: &policy::Npm, base: &BTreeSet<&str>, r: &mut Report) -> Result<()> {
    let lock_path = root.join(lock);
    let Ok(text) = std::fs::read_to_string(&lock_path) else {
        r.fail(format!("{} cannot be read", lock_path.display()));
        return Ok(());
    };
    let parsed: Value = serde_json::from_str(&text).with_context(|| format!("{lock} does not parse"))?;
    let Some(packages) = parsed["packages"].as_object() else {
        r.fail(format!("{lock} has no `packages` (lockfileVersion 3 is expected)"));
        return Ok(());
    };
    let (mut n, mut shipped, mut excepted) = (0, 0, 0);
    for (path, p) in packages {
        // the workspace itself and its own packages (links) are this repository's
        if path.is_empty() || p["link"].as_bool() == Some(true) || !path.contains("node_modules/") {
            continue;
        }
        n += 1;
        let name = package_of(path);
        let version = p["version"].as_str().unwrap_or("?");
        let licence = p["license"].as_str().unwrap_or("");
        let ships = p["dev"].as_bool() != Some(true);
        shipped += usize::from(ships);
        let matching: Vec<&policy::NpmException> = npm
            .exceptions
            .iter()
            .filter(|x| any_glob(std::slice::from_ref(&x.package), name))
            .collect();
        let with = |shipped_only: bool| {
            let mut allowed = base.clone();
            allowed.extend(
                matching
                    .iter()
                    .filter(|x| x.shipped || !shipped_only)
                    .map(|x| x.license.as_str()),
            );
            expression_ok(licence, &allowed)
        };
        let said = if licence.is_empty() { "(none)" } else { licence };
        match (licence.is_empty(), expression_ok(licence, base), with(ships), with(false)) {
            (false, Err(e), ..) => r.fail(format!(
                "{lock}: {name} {version}: licence `{licence}` does not parse: {e}"
            )),
            (false, Ok(true), ..) => {}
            (false, _, Ok(true), _) => excepted += 1,
            (false, _, _, Ok(true)) => r.fail(format!(
                "{lock}: {name} {version}: licence `{licence}` is shipped (not a dev package), and its exception is \
                 not marked `shipped` (repo-policy.toml [npm])"
            )),
            _ => r.fail(format!(
                "{lock}: {name} {version}: licence `{said}` is neither allowed nor an exception (repo-policy.toml [npm])"
            )),
        }
    }
    r.note(format!(
        "{lock}: {n} packages checked, {shipped} shipped, {excepted} by an exception"
    ));
    Ok(())
}

/// The newest modification time of a file, if it has one.
fn mtime(p: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// `npm ci --ignore-scripts` at the root when `node_modules` is missing or older than the lock.
pub(crate) fn ci(root: &Path) -> Result<()> {
    let stamp = root.join("node_modules").join(".package-lock.json");
    let fresh = matches!((mtime(&stamp), mtime(&root.join(LOCK))), (Some(a), Some(b)) if a >= b);
    if fresh {
        return Ok(());
    }
    println!("npm: npm ci --ignore-scripts in {}", root.display());
    let status = crate::util::process::with_hands(&mut Command::new(npm()))
        .args(["ci", "--ignore-scripts", "--no-audit", "--no-fund"])
        .current_dir(root)
        .status()
        .context("cannot run npm")?;
    if !status.success() {
        bail!("npm ci failed in {}", root.display());
    }
    Ok(())
}

/// npm with `args` at the root, these variables set for it (over the shell's): whether it passed, and its output
/// (stdout and stderr merged).
pub(crate) fn run(root: &Path, args: &[&str], vars: &[(&str, &str)]) -> Result<(bool, String)> {
    let out = crate::util::process::with_hands(&mut Command::new(npm()))
        .args(args)
        .envs(vars.iter().copied())
        .current_dir(root)
        .output()
        .with_context(|| format!("cannot run npm {}", args.join(" ")))?;
    Ok((out.status.success(), merged(&out)))
}

/// `npm run SCRIPT --workspaces --if-present` at the root ([`run`]).
pub(crate) fn run_script(root: &Path, script: &str) -> Result<(bool, String)> {
    run_script_with(root, script, &[])
}

/// [`run_script`] with these variables set for it (over the shell's).
pub(crate) fn run_script_with(root: &Path, script: &str, vars: &[(&str, &str)]) -> Result<(bool, String)> {
    run(root, &["run", script, "--workspaces", "--if-present"], vars)
}

/// The workspace's members: folder -> (name, the names it depends on), from the root's `package.json`.
pub(crate) fn members(root: &Path) -> Result<BTreeMap<String, (String, Vec<String>)>> {
    let text = std::fs::read_to_string(root.join("package.json")).context("cannot read package.json")?;
    let top: Value = serde_json::from_str(&text).context("package.json does not parse")?;
    let mut out = BTreeMap::new();
    for w in top["workspaces"].as_array().map_or(&[][..], Vec::as_slice) {
        let Some(dir) = w.as_str() else { continue };
        let Ok(text) = std::fs::read_to_string(root.join(dir).join("package.json")) else {
            continue;
        };
        let p: Value = serde_json::from_str(&text).with_context(|| format!("{dir}/package.json does not parse"))?;
        let mut deps = Vec::new();
        for field in [
            "dependencies",
            "devDependencies",
            "peerDependencies",
            "optionalDependencies",
        ] {
            if let Some(m) = p[field].as_object() {
                deps.extend(m.keys().cloned());
            }
        }
        out.insert(
            dir.trim_end_matches('/').to_owned(),
            (p["name"].as_str().unwrap_or_default().to_owned(), deps),
        );
    }
    Ok(out)
}

/// The variable that stretches the web tests' own timers on a loaded host (the xlat-web browser trials' wait and the
/// driver's slack), set from [`time_scale`] by the npm check as the browser part starts.
pub(crate) const TIME_SCALE: &str = "NGFXE_TEST_TIME_SCALE";

/// Vitest's per-test limit on a host with a core to spare: the app's own.
const VITEST_LIMIT_MS: f64 = 120_000.0;

/// The stretch on a loaded host: Vitest's 120 s to 15 min.
const LOADED_SCALE: f64 = 7.5;

/// The share of a core under which a host counts as loaded (a quiet host's probe reads 0.96 to 1).
const LOADED_BELOW: f64 = 0.95;

/// How many times longer the web tests' time limits run on this host now: [`LOADED_SCALE`] where a thread gets less
/// than [`LOADED_BELOW`] of a core here (`share`, a short spin: `crate::util::load::core_share`), 1 where it gets more
/// or the share is not known. A limit catches a hang, it does not measure speed: on a host other runs load, a test
/// takes longer, and so may its limit. All or nothing, not one over the share: the load moves within a run (0.45 as
/// one started, 0.12 thirteen minutes on), and Chrome's trials slow more than a thread's share says (four times where
/// it read 0.87). A hang on a loaded host is found later, at the longer limit. The checks that measure speed (frame
/// times, real-time ratios) are not stretched: they want a quiet host.
fn time_scale(share: Option<f64>) -> f64 {
    match share {
        Some(s) if s < LOADED_BELOW => LOADED_SCALE,
        _ => 1.0,
    }
}

/// The share of a core a thread gets here now (a 2 s spin) and the stretch it makes ([`time_scale`]): read as each of
/// the check's test runs starts, as the host's load moves in the minutes between them.
fn load_now() -> (Option<f64>, f64) {
    let share = crate::util::load::core_share(std::time::Duration::from_secs(2));
    (share, time_scale(share))
}

/// The line a test run's log starts with: the share it read and the limits it took from it, Vitest's (`vitest`) or the
/// browser trials' own timers.
fn stretch_said(share: Option<f64>, scale: f64, vitest: bool) -> String {
    let read = share.map_or_else(
        || String::from("the share of a core a thread gets here is not known"),
        |s| format!("a thread gets {s:.2} of a core here (a 2 s spin)"),
    );
    if scale > 1.0 {
        let how = if vitest {
            format!("Vitest's --testTimeout {:.0} s", VITEST_LIMIT_MS * scale / 1000.0)
        } else {
            format!("{TIME_SCALE}={scale:.2}")
        };
        format!("npm check: {read}: the tests' limits {scale:.2} times their own ({how})")
    } else {
        format!("npm check: {read}: the tests' own limits")
    }
}

/// Vitest's summary lines (`Tests  29 passed (29)`), for a report's note.
fn vitest_summary(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| l.starts_with("Test Files") || l.starts_with("Tests "))
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

pub(crate) fn check(root: &Path) -> Result<Report> {
    if !have_node() {
        return Ok(Report::skip(
            "npm check",
            "Node and npm are not installed (the web workspace's checks)",
        ));
    }
    let mut r = Report::new("npm check");
    if let Err(e) = ci(root) {
        r.fail(format!("{e:#}"));
        return Ok(r);
    }
    let log_dir = validate_dir(root);
    let _ = std::fs::create_dir_all(&log_dir);
    for script in ["typecheck", "test"] {
        let (ok, text) = if script == "test" {
            // the tests' time limits stretched by the host's load as they start: a slow host makes slow tests, not
            // failed ones
            let (share, scale) = load_now();
            let said = stretch_said(share, scale, true);
            let limit = format!("--testTimeout={:.0}", VITEST_LIMIT_MS * scale);
            let (ok, text) = if scale > 1.0 {
                run(
                    root,
                    &["run", script, "--workspaces", "--if-present", "--", limit.as_str()],
                    &[],
                )?
            } else {
                run_script(root, script)?
            };
            (ok, format!("{said}\n{text}"))
        } else {
            run_script(root, script)?
        };
        let _ = std::fs::write(log_dir.join(format!("npm-{script}.log")), &text);
        if ok {
            for s in vitest_summary(&text) {
                r.note(s);
            }
        } else {
            r.fail(format!(
                "npm run {script} failed (target/validate/npm-{script}.log):\n{}",
                tail(&text, 30)
            ));
        }
    }
    // the root's own node:test suites (the drivers' helpers, the editor and matrix checks; Chrome's cases skip
    // without Chrome), the browser trials' own timers stretched by the load as they start, read again
    let (share, scale) = load_now();
    let said = stretch_said(share, scale, false);
    let scale_s = format!("{scale:.2}");
    let stretch: Vec<(&str, &str)> = if scale > 1.0 {
        vec![(TIME_SCALE, scale_s.as_str())]
    } else {
        Vec::new()
    };
    let (ok, text) = run(root, &["run", "test:browser"], &stretch)?;
    let text = format!("{said}\n{text}");
    let _ = std::fs::write(log_dir.join("npm-test-browser.log"), &text);
    match (ok, node_test_summary(&text)) {
        (true, Ok(s)) => r.note(s),
        (true, Err(why)) => r.fail(format!(
            "npm run test:browser: {why} (target/validate/npm-test-browser.log):\n{}",
            tail(&text, 30)
        )),
        (false, _) => r.fail(format!(
            "npm run test:browser failed (target/validate/npm-test-browser.log):\n{}",
            tail(&text, 30)
        )),
    }
    Ok(r)
}

/// node:test's counts (`# tests 145`, `# pass 145`, …) as one note; `Err` where they are missing or no test ran (the
/// file patterns found none).
fn node_test_summary(text: &str) -> Result<String, &'static str> {
    let count = |what: &str| {
        text.lines()
            .find_map(|l| l.trim().strip_prefix(&format!("# {what} ")).map(str::trim))
            .and_then(|n| n.parse::<u64>().ok())
            .ok_or("no node:test summary")
    };
    let tests = count("tests")?;
    if tests == 0 {
        return Err("no test ran");
    }
    Ok(format!(
        "node:test: {tests} tests, {} passed, {} failed, {} skipped",
        count("pass")?,
        count("fail")?,
        count("skipped")?
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The limits stretch 7.5 times where a thread gets less than 0.95 of a core; not where it gets more, nor where the
    /// share is not known; the logs' line says the share and the limits.
    #[test]
    fn a_loaded_host_stretches_the_web_tests_limits() {
        assert_eq!(time_scale(None), 1.0);
        assert_eq!(time_scale(Some(1.0)), 1.0);
        assert_eq!(time_scale(Some(0.95)), 1.0);
        assert_eq!(time_scale(Some(0.94)), 7.5);
        assert_eq!(time_scale(Some(0.25)), 7.5);
        assert_eq!(time_scale(Some(0.0)), 7.5);
        assert_eq!(
            stretch_said(Some(0.25), 7.5, true),
            "npm check: a thread gets 0.25 of a core here (a 2 s spin): the tests' limits 7.50 times their own \
             (Vitest's --testTimeout 900 s)"
        );
        assert_eq!(
            stretch_said(Some(0.5), 7.5, false),
            "npm check: a thread gets 0.50 of a core here (a 2 s spin): the tests' limits 7.50 times their own \
             (NGFXE_TEST_TIME_SCALE=7.50)"
        );
        assert_eq!(
            stretch_said(Some(0.97), 1.0, true),
            "npm check: a thread gets 0.97 of a core here (a 2 s spin): the tests' own limits"
        );
        assert_eq!(
            stretch_said(None, 1.0, false),
            "npm check: the share of a core a thread gets here is not known: the tests' own limits"
        );
    }

    /// node:test's summary read as one note; none, or one of no test, refused.
    #[test]
    fn a_node_test_summary_is_its_counts_and_none_or_no_test_is_refused() {
        let summary =
            |tests: u64| format!("ok 1 - a\n# tests {tests}\n# suites 0\n# pass {tests}\n# fail 0\n# skipped 0\n");
        assert_eq!(
            node_test_summary(&summary(145)),
            Ok("node:test: 145 tests, 145 passed, 0 failed, 0 skipped".to_owned())
        );
        assert_eq!(node_test_summary(&summary(0)), Err("no test ran"));
        assert_eq!(
            node_test_summary("Could not find 'x/*.test.mjs'\n"),
            Err("no node:test summary")
        );
    }

    #[test]
    fn expressions_read_as_spdx_says() {
        let allowed: BTreeSet<&str> = ["MIT", "Apache-2.0", "ISC"].into_iter().collect();
        let ok = |e: &str| expression_ok(e, &allowed);
        for e in [
            "MIT",
            "(MIT OR CC0-1.0)",
            "MIT AND ISC",
            "Apache-2.0 WITH LLVM-exception",
            "MIT OR (GPL-3.0-only AND Apache-2.0)",
            "((MIT))",
        ] {
            assert_eq!(ok(e), Ok(true), "{e}");
        }
        for e in [
            "MIT AND CC-BY-4.0",
            "MPL-2.0",
            "GPL-3.0-only AND (MIT OR Apache-2.0)",
            "(MIT OR Apache-2.0) AND GPL-3.0-only",
        ] {
            assert_eq!(ok(e), Ok(false), "{e}");
        }
        for e in [
            "",
            "MIT OR",
            "MIT AND (ISC",
            "()",
            "MIT)",
            "OR MIT",
            "MIT WITH",
            "MIT ISC",
        ] {
            assert!(ok(e).is_err(), "{e}: {:?}", ok(e));
        }
        assert_eq!(package_of("node_modules/@scope/name"), "@scope/name");
        assert_eq!(package_of("node_modules/a/node_modules/b"), "b");
    }

    /// Each lock is read and each failure names it; an exception adds its licence to an expression's allowed set, and
    /// a shipped package takes only the exceptions marked `shipped`.
    #[test]
    fn every_lock_is_held_to_the_licences() {
        let t = ngfxe_testkit::scratch::TempDir::new("npm-licences").expect("a scratch directory");
        let lock = |entries: &[(&str, &str, bool)]| {
            let mut packages = serde_json::Map::new();
            packages.insert(String::new(), serde_json::json!({ "name": "root" }));
            for (name, licence, dev) in entries {
                let mut p = serde_json::json!({ "version": "1.0.0", "dev": dev });
                if !licence.is_empty() {
                    p["license"] = serde_json::json!(licence);
                }
                packages.insert(format!("node_modules/{name}"), p);
            }
            serde_json::json!({ "lockfileVersion": 3, "packages": packages }).to_string()
        };
        std::fs::write(
            t.path().join(LOCK),
            lock(&[
                ("a", "MIT", false),
                ("font", "OFL-1.1", false),
                ("lint", "CC-BY-4.0", true),
                ("none", "", true),
                ("bad", "MIT OR", true),
            ]),
        )
        .expect("a lock");
        std::fs::create_dir_all(t.path().join("deploy/workers")).expect("a folder");
        std::fs::write(
            t.path().join(LOCKS[1]),
            lock(&[
                ("@img/sharp-wasm32", "Apache-2.0 AND LGPL-3.0-or-later AND MIT", true),
                ("@img/sharp-win32-x64", "Apache-2.0 AND LGPL-3.0-or-later", true),
                ("x", "GPL-3.0-only", true),
            ]),
        )
        .expect("a lock");
        let exception = |package: &str, license: &str, shipped: bool| policy::NpmException {
            package: package.to_owned(),
            license: license.to_owned(),
            reason: String::from("r"),
            shipped,
        };
        let npm = policy::Npm {
            licenses: vec![String::from("MIT"), String::from("Apache-2.0")],
            exceptions: vec![
                exception("font", "OFL-1.1", false),
                exception("lint", "CC-BY-4.0", false),
                exception("@img/sharp*", "LGPL-3.0-or-later", false),
            ],
        };
        let base: BTreeSet<&str> = ["MIT", "Apache-2.0"].into_iter().collect();
        let mut r = Report::new("t");
        for l in LOCKS {
            lock_licences(t.path(), l, &npm, &base, &mut r).expect("read");
        }
        let failed: Vec<(&str, &str)> = r
            .failures
            .iter()
            .map(|f| {
                let (lock, rest) = f.split_once(": ").expect("a lock first");
                (lock, rest.split(' ').next().unwrap_or_default())
            })
            .collect();
        assert_eq!(
            failed,
            [(LOCK, "bad"), (LOCK, "font"), (LOCK, "none"), (LOCKS[1], "x")],
            "{:?}",
            r.failures
        );
        assert!(r.failures[1].contains("not marked `shipped`"), "{:?}", r.failures);
        // marked shipped, the font passes
        let mut shipped = npm;
        shipped.exceptions[0].shipped = true;
        let mut r = Report::new("t");
        lock_licences(t.path(), LOCK, &shipped, &base, &mut r).expect("read");
        assert_eq!(r.failures.len(), 2, "{:?}", r.failures);
    }
}
