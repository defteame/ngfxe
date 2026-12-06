// SPDX-License-Identifier: MPL-2.0

//! `web-app`: the emulator's web UI, `src/emulator/apps/ngfxe-app-ui` (`@ngfxe/app-ui`: React, TypeScript, Vite), in
//! the npm workspace at the repository's root, over the wasm core's client (`@ngfxe/core`).
//!
//! - `web-app check`: `npm ci` as needed (`cargo xtask npm ci`: `--ignore-scripts`, when `node_modules` is missing or
//!   older than the lock), then the app's `npm run check`: TypeScript, ESLint, the CSS lint, Prettier, the pins and
//!   layers, the Vitest unit tests.
//! - `web-app static`: `npm ci` as needed, then the workspace's `npm run static`, the fast tier's step ([`gate`]).
//! - `web-app build [--out DIR]`: the Vite build (`src/emulator/apps/ngfxe-app-ui/dist`, or DIR) and its size. It
//!   needs the core's module in `src/emulator/libs/app/ngfxe-core/wasm/`, which `cargo xtask web` leaves there (and
//!   `web` builds the app too, into `<out>/app/`).
//! - `web-app size DIR`: a built app's files raw, gzip and brotli, its JavaScript apart from the core's against
//!   `BUDGET_BR` in its `scripts/size.mjs` (never raised here). A file that is not whole (all NUL bytes, an empty
//!   module) is refused first ([`not_whole`]): a zero-filled file measures almost nothing.
//! - `web-app` alone: `check`, then `build`.
//!
//! In the gate: [`gate`] is the fast tier's step (the workspace's `npm run static`: one ESLint and one Prettier
//! configuration over every package and `tools/browser/`, the app's CSS lint and pins; the typecheck and unit tests are
//! `cargo xtask npm check`'s); [`size`] is the default tier's on the web build's `app/`, [`studio_size`] on its
//! `studio/`. Without Node and npm each is skipped loudly.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::ship::npm::{ci, have_node, run as run_npm};
use crate::util::report::Print as _;
use crate::util::{process::tail, report::Report};

const USAGE: &str = "usage: cargo xtask web-app [check|static|build|size DIR] [--out DIR]";

/// The app's package, as npm names it.
const APP: &str = "@ngfxe/app-ui";
/// The core's module's glue, where `@ngfxe/core`'s worker imports it (`cargo xtask web` writes it there, under that
/// name).
fn core_glue() -> String {
    format!(
        "{}/{}.js",
        crate::ship::web::modules::CORE_WASM_DIR,
        crate::ship::web::modules::CORE_OUT
    )
}

const NO_NODE: &str = "Node and npm are not installed (the web app's checks; Node 22.18 or later)";

/// Runs a script — one of the app's (`package: Some(APP)`), or the workspace's own, which runs every package's —; its
/// summary lines as notes (a line said by several packages once, with how often), its tail on a failure.
fn script(root: &Path, name: &str, script: &str, package: Option<&str>) -> Result<Report> {
    if !have_node() {
        return Ok(Report::skip(name, NO_NODE));
    }
    let mut r = Report::new(name);
    if let Err(e) = ci(root) {
        r.fail(format!("{e:#}"));
        return Ok(r);
    }
    let mut args = vec!["run", script];
    if let Some(p) = package {
        args.extend(["-w", p]);
    }
    let (ok, text) = run_npm(root, &args, &[])?;
    let mut notes: Vec<(String, usize)> = Vec::new();
    for l in text.lines().map(str::trim) {
        if l.starts_with("Tests ")
            || l.starts_with("Test Files ")
            || l.starts_with("deps:")
            || l.starts_with("lint-css:")
            || l.starts_with("All matched files")
        {
            let line = l.split_whitespace().collect::<Vec<_>>().join(" ");
            match notes.iter_mut().find(|(n, _)| *n == line) {
                Some((_, times)) => *times += 1,
                None => notes.push((line, 1)),
            }
        }
    }
    for (line, times) in notes {
        r.note(if times == 1 {
            line
        } else {
            format!("{line} ({times} runs: the workspace's own files and each package's)")
        });
    }
    if !ok {
        r.fail(format!("npm run {script} failed:\n{}", tail(&text, 40)));
    }
    Ok(r)
}

/// The app's `npm run check`.
pub(crate) fn check(root: &Path) -> Result<Report> {
    script(root, "web-app check", "check", Some(APP))
}

/// The fast tier's step: the workspace's `npm run static` — every package's lint and format check, the
/// workspace's own files', the app's CSS lint and pins.
pub(crate) fn gate(root: &Path) -> Result<Report> {
    script(root, "web static", "static", None)
}

/// The firmware studio's page, an app of its own (its size by its own script and budgets).
const STUDIO: &str = "@ngfxe/fw-studio-ui";

/// The size of the build in `dist` against the budget (`scripts/size.mjs`), into `r`.
fn size_into(root: &Path, dist: &Path, r: &mut Report) -> Result<()> {
    size_of(root, APP, "size: the app's", dist, r)
}

/// The size of `package`'s build in `dist` against its budgets (its `scripts/size.mjs`), into `r`: its summary line,
/// the one that starts with `summary`.
fn size_of(root: &Path, package: &str, summary: &str, dist: &Path, r: &mut Report) -> Result<()> {
    let dist_s = dist.to_string_lossy().into_owned();
    let (ok, text) = run_npm(root, &["run", "size", "-w", package, "--", &dist_s], &[])?;
    for l in text.lines().filter(|l| l.starts_with("size: ")) {
        println!("{l}");
    }
    match text.lines().rev().find(|l| l.starts_with(summary)) {
        Some(l) => r.note(l.trim_start_matches("size: ").to_owned()),
        None => r.fail(format!("no size for {}:\n{}", dist.display(), tail(&text, 10))),
    }
    if !ok {
        r.fail(format!(
            "{package}'s build is over a budget, or the build is missing: see the size lines"
        ));
    }
    Ok(())
}

/// The kinds of file a page loads as code or markup: empty, it is no module.
const MODULES: [&str; 5] = ["js", "mjs", "css", "wasm", "html"];

/// The files of the built site at `dist` that are not whole, each named with why: one of all NUL bytes, and a module
/// ([`MODULES`]) that is empty. A size check only measures what it is given, and a file a cut zero-filled compresses to
/// almost nothing, so a zeroed build passed its budgets; it is refused instead, whatever the gate's record says. A
/// file is read until its first byte that is not NUL.
fn not_whole(dist: &Path) -> Vec<String> {
    fn nul_only(path: &Path) -> std::io::Result<bool> {
        let mut f = std::fs::File::open(path)?;
        let mut buf = vec![0_u8; 1 << 16];
        loop {
            let n = std::io::Read::read(&mut f, &mut buf)?;
            match buf.get(..n) {
                None | Some([]) => return Ok(true),
                Some(piece) if piece.iter().any(|b| *b != 0) => return Ok(false),
                Some(_) => {}
            }
        }
    }
    fn walk(dir: &Path, dist: &Path, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
        paths.sort();
        for p in paths {
            let name = p.strip_prefix(dist).unwrap_or(&p).to_string_lossy().replace('\\', "/");
            if p.is_dir() {
                walk(&p, dist, out);
                continue;
            }
            let module = p
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| MODULES.contains(&x));
            let why = match (std::fs::metadata(&p).map(|m| m.len()), nul_only(&p)) {
                (Ok(0), _) if module => Some(String::from("an empty module")),
                (Ok(0), _) => None,
                (Ok(len), Ok(true)) => Some(format!("{len} B, all NUL bytes")),
                (Ok(_), Ok(false)) => None,
                (Err(e), _) | (_, Err(e)) => Some(format!("cannot be read: {e}")),
            };
            if let Some(why) = why {
                out.push(format!(
                    "{name}: {why} -- not a whole build (a cut zeroes files written just before it): build again \
                     (`cargo xtask web`)"
                ));
            }
        }
    }
    let mut out = Vec::new();
    walk(dist, dist, &mut out);
    out
}

/// Whether `r` refused the site at `dist` for a file of it that is not whole ([`not_whole`]), naming each.
fn refused_not_whole(dist: &Path, r: &mut Report) -> bool {
    let files = not_whole(dist);
    let refused = !files.is_empty();
    for f in files {
        r.fail(f);
    }
    refused
}

/// The firmware studio's page in the web build (`<out>/studio`, `cargo xtask web`'s) against its budgets: the default
/// tier's step beside the app's. A page with a file that is not whole is refused before it is measured, Node or none
/// ([`not_whole`]).
pub(crate) fn studio_size(root: &Path, dist: &Path) -> Result<Report> {
    let mut r = Report::new("studio size");
    if refused_not_whole(dist, &mut r) {
        return Ok(r);
    }
    if !have_node() {
        return Ok(Report::skip("studio size", NO_NODE));
    }
    if !dist.join("index.html").is_file() {
        r.fail(format!(
            "no studio page build in {} (`cargo xtask web` builds it into <out>/studio)",
            dist.display()
        ));
        return Ok(r);
    }
    size_of(root, STUDIO, "size: the studio's page", dist, &mut r)?;
    Ok(r)
}

/// `web-app size DIR`. A build with a file that is not whole is refused before it is measured, Node or
/// none ([`not_whole`]).
pub(crate) fn size(root: &Path, dist: &Path) -> Result<Report> {
    let mut r = Report::new("web-app size");
    if refused_not_whole(dist, &mut r) {
        return Ok(r);
    }
    if !have_node() {
        return Ok(Report::skip("web-app size", NO_NODE));
    }
    if !dist.join("index.html").is_file() {
        r.fail(format!(
            "no web app build in {} (`cargo xtask web` builds it into <out>/app)",
            dist.display()
        ));
        return Ok(r);
    }
    size_into(root, dist, &mut r)?;
    Ok(r)
}

/// The production build into `out` (the app's `dist/` when none) and its size against the budget.
pub(crate) fn build(root: &Path, out: Option<&Path>) -> Result<Report> {
    if !have_node() {
        return Ok(Report::skip("web-app build", NO_NODE));
    }
    let mut r = Report::new("web-app build");
    let glue = core_glue();
    if !root.join(&glue).is_file() {
        r.fail(format!(
            "{glue} is missing: the core's module, which `@ngfxe/core`'s worker imports, is made by `cargo xtask \
             web` (which also builds this app into <out>/app, the skin packages in it)"
        ));
        return Ok(r);
    }
    if let Err(e) = ci(root) {
        r.fail(format!("{e:#}"));
        return Ok(r);
    }
    let dist = out.map_or_else(|| root.join("src/emulator/apps/ngfxe-app-ui/dist"), Path::to_path_buf);
    let dist_s = dist.to_string_lossy().into_owned();
    let (ok, text) = run_npm(
        root,
        &["run", "build", "-w", APP, "--", "--outDir", &dist_s, "--emptyOutDir"],
        &[],
    )?;
    if !ok {
        r.fail(format!("the build failed:\n{}", tail(&text, 40)));
        return Ok(r);
    }
    size_into(root, &dist, &mut r)?;
    r.note(format!("built into {}", dist.display()));
    Ok(r)
}

pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let mut what = "all";
    let mut out: Option<PathBuf> = None;
    let mut dir: Option<PathBuf> = None;
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "check" | "static" | "build" if what == "all" => what = a.as_str(),
            "size" if what == "all" => {
                what = "size";
                dir = Some(PathBuf::from(it.next().context(USAGE)?));
            }
            "--out" => out = Some(PathBuf::from(it.next().context(USAGE)?)),
            other => bail!("web-app: unknown option `{other}`\n{USAGE}"),
        }
    }
    match what {
        "check" => Ok(check(root)?.print()),
        "static" => Ok(gate(root)?.print()),
        "build" => Ok(build(root, out.as_deref())?.print()),
        "size" => Ok(size(root, dir.as_deref().unwrap_or(Path::new(".")))?.print()),
        _ => {
            let c = check(root)?.print();
            let b = build(root, out.as_deref())?.print();
            Ok(c && b)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ngfxe_testkit::scratch::TempDir;

    use super::{not_whole, size, studio_size};
    use crate::util::{report::Report, tree::repo_root};

    /// A built site at `dir`, whole: a page, a script, a stylesheet, a module, and an empty file that is no module.
    fn site(dir: &Path) {
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(
            dir.join("index.html"),
            "<!doctype html><script src=assets/index-a1.js></script>",
        )
        .unwrap();
        std::fs::write(dir.join("assets/index-a1.js"), "console.log(1);").unwrap();
        std::fs::write(dir.join("assets/index-a1.css"), "a{color:red}").unwrap();
        // NUL bytes up to the last, which is not: whole
        let mut wasm = vec![0_u8; 100_000];
        wasm[99_999] = 1;
        std::fs::write(dir.join("assets/core-b2.wasm"), wasm).unwrap();
        std::fs::write(dir.join(".nojekyll"), "").unwrap();
    }

    /// The failures' file names (what precedes `: `).
    fn named(r: &Report) -> Vec<&str> {
        r.failures.iter().filter_map(|f| f.split(": ").next()).collect()
    }

    /// web-app-size and studio-size refuse a site with a module zeroed — all NUL bytes, or empty — naming each file,
    /// before they measure it (a zero-filled module measured almost nothing, and the site passed its budgets).
    #[test]
    fn the_size_checks_refuse_a_zeroed_module_naming_it() {
        let root = repo_root();
        for (check, f) in [
            ("web-app size", size as fn(&Path, &Path) -> anyhow::Result<Report>),
            ("studio size", studio_size),
        ] {
            let scratch = TempDir::new("xtask-zeroed-site").unwrap();
            let dir = scratch.path();
            site(dir);
            std::fs::write(dir.join("assets/worker-c3.js"), vec![0_u8; 70_000]).unwrap();
            std::fs::write(dir.join("assets/lazy-d4.css"), "").unwrap();
            let r = f(&root, dir).unwrap();
            assert_eq!(
                named(&r),
                ["assets/lazy-d4.css", "assets/worker-c3.js"],
                "{check}: {:?}",
                r.failures
            );
            assert!(r.failures[0].starts_with("assets/lazy-d4.css: an empty module -- not a whole build"));
            assert!(r.failures[1].starts_with("assets/worker-c3.js: 70000 B, all NUL bytes -- not a whole build"));
        }
    }

    /// A whole site has no file that is not whole: an empty file that is no module, and one whose NUL bytes end before
    /// its last, are whole.
    #[test]
    fn a_whole_site_is_whole() {
        let scratch = TempDir::new("xtask-whole-site").unwrap();
        site(scratch.path());
        assert!(not_whole(scratch.path()).is_empty());
    }
}
