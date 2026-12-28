// SPDX-License-Identifier: MPL-2.0

//! `gui-path`: **the GUI path**, what the web and desktop end-to-end suites test, and whether a range touches it. The
//! default tier runs those suites (the rows marked `gui`) only where it does, as `parity-path` decides a branch's A/B;
//! a suite not due is skipped with why (`not due: …`), and `NGFXE_GUI_PATH=always` runs them whatever the range.
//!
//! **The closure** (why each part):
//!
//! - **the normal-dependency closure of [`roots`]**: the web modules' packages (`crate::ship::web::modules::MODULES`)
//!   and the two desktop programs (`crate::ship::desktop::{APP, STUDIO}`), from cargo's resolved graph as the parity
//!   path's is (`crate::parity::inputs`), with the files those crates compile in from elsewhere, the workspace's build
//!   inputs and a lock change of a third-party package in the closure. The machine is in it, so a change to the
//!   emulator runs the suites; a crate no module or desktop program links (the lab, the bench, the A/B) is not;
//! - **the files the suites drive or are**, named whole ([`FILES`]): the web workspace, the built-in skins, the suites'
//!   tests and their shared support, and xtask's build of what they drive.
//!
//! `check-scopes` holds each of [`FILES`]' globs to the tree: a glob that matches nothing names nothing.
//!
//! **Not in it**: the rest of xtask (the gate's own code has its own tests: an xtask-only change does not run the
//! suites), the documents, the catalog's data, the other trials, and a crate's tests, benches, examples and Markdown
//! (as for the parity path).

use std::path::Path;

use anyhow::Result;
use ngfxe_testkit::glob::glob_match;

use crate::parity::inputs::{self, Asked, Range, Touch};
use crate::util::workspace::{self, DepKind};

/// The files the GUI path names whole, wherever they are: globs over repository-relative paths.
pub(crate) const FILES: [&str; 32] = [
    // the npm workspace (its packages by product, its root the repository's) and the browser drivers
    "src/emulator/apps/ngfxe-app-ui/**",
    "src/emulator/libs/app/ngfxe-core/**",
    "src/firmware-tools/apps/ngfxe-fw-studio-ui/**",
    "src/shared/libs/ui/ngfxe-ui-kit/**",
    "src/shared/libs/ui/ngfxe-preview/**",
    "src/shared/libs/host/ngfxe-host-web/**",
    "src/firmware-tools/libs/facade/ngfxe-fw-studio-client/**",
    "src/product-catalog/apps/ngfxe-catalog-browser/**",
    "tools/browser/**",
    "package.json",
    "package-lock.json",
    ".npmrc",
    "eslint.config.js",
    ".prettierrc.json",
    crate::checks::skins::skins!("/**"),
    "tests/tests/web_app.rs",
    "tests/tests/web_core.rs",
    "tests/tests/web_studio.rs",
    "tests/tests/web_catalog.rs",
    "tests/tests/web_live.rs",
    "tests/tests/desktop_app.rs",
    "tests/tests/desktop_studio.rs",
    "tests/tests/desktop_update.rs",
    "tests/tests/desktop_core.rs",
    "tests/src/**",
    "tests/Cargo.toml",
    "tools/testkits/ngfxe-trial-builds/src/**",
    "tools/testkits/ngfxe-trial-builds/Cargo.toml",
    "tools/xtask/src/ship/web*.rs",
    "tools/xtask/src/ship/web/**",
    "tools/xtask/src/ship/desktop.rs",
    "tools/xtask/src/gate/validate/desktop.rs",
];

/// The variable that runs the suites whatever the range (`always`).
pub(crate) const VAR: &str = crate::util::env::GUI_PATH;

/// The GUI path's roots: the web modules' packages and the desktop programs, each once (what the desktop
/// programs build, `affected`'s too).
pub(crate) fn roots() -> Vec<&'static str> {
    crate::ship::desktop::packages()
}

/// Whether [`FILES`] names `file`.
fn named(file: &str) -> bool {
    FILES.iter().any(|g| glob_match(g, file))
}

/// What `r` changes of the GUI path (of the working tree at `root`).
///
/// # Errors
/// The graph, or git, could not be read.
pub(crate) fn touch(root: &Path, r: &Range, said: &str) -> Result<Touch> {
    let g = workspace::resolved(root)?;
    inputs::touch_with(root, &g, &roots(), &named, r, said)
}

/// One line for a touch, in the GUI path's words.
pub(crate) fn line(t: &Touch) -> String {
    if !t.touches() {
        return format!(
            "{}: {} file(s) changed, none in what the end-to-end suites test",
            t.range, t.files
        );
    }
    let mut parts: Vec<String> = Vec::new();
    if !t.crates.is_empty() {
        parts.push(format!(
            "{} file(s) in {} crate(s) of the apps' closure: {}",
            t.crates.values().map(Vec::len).sum::<usize>(),
            t.crates.len(),
            t.crates.keys().cloned().collect::<Vec<_>>().join(", ")
        ));
    }
    if !t.also.is_empty() {
        parts.push(format!(
            "{} file(s) of the suites' own: {}",
            t.also.len(),
            shown(&t.also)
        ));
    }
    if !t.inputs.is_empty() {
        parts.push(format!("build inputs {}", t.inputs.join(", ")));
    }
    if !t.lock.is_empty() {
        parts.push(format!("Cargo.lock for {}", t.lock.join(", ")));
    }
    format!("{}: TOUCHES the GUI path: {}", t.range, parts.join("; "))
}

/// The first few of `files`, and how many more.
fn shown(files: &[String]) -> String {
    let mut s = files.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    if files.len() > 3 {
        s.push_str(&format!(" and {} more", files.len() - 3));
    }
    s
}

/// Whether the default tier runs the end-to-end suites on this tree, and why, in one line: `NGFXE_GUI_PATH=always`,
/// else whether the branch (`parity-path`'s range) touches the GUI path. With no base to judge against they run.
///
/// # Errors
/// The graph, or git, could not be read.
pub(crate) fn due(root: &Path) -> Result<(bool, String)> {
    if std::env::var(VAR).is_ok_and(|v| v.trim() == "always") {
        return Ok((true, format!("{VAR}=always")));
    }
    let Some((r, said)) = inputs::default_range(root) else {
        return Ok((true, String::from("no base to judge the branch against: run")));
    };
    let t = touch(root, &r, &said)?;
    Ok((t.touches(), line(&t)))
}

/// The fast tier's step: the closure's count and whether the branch touches it — what the default tier then runs.
/// Informational: it never fails on a touch.
///
/// # Errors
/// The graph, or git, could not be read.
pub(crate) fn gate(root: &Path) -> Result<String> {
    let g = workspace::resolved(root)?;
    let ws = g
        .closure(&roots(), DepKind::normal)?
        .iter()
        .filter(|p| p.member)
        .count();
    let (run, why) = due(root)?;
    Ok(format!(
        "{ws} crates and {} named files; {why} -- the default tier's end-to-end suites {}",
        FILES.len(),
        if run { "run" } else { "are not due" }
    ))
}

/// `cargo xtask gui-path [A..B | --base REV [--head REV]] [--list]`.
///
/// # Errors
/// A bad argument, a revision git does not know, or a graph that cannot be read.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let asked = Asked::parse("gui-path", false, rest)?;
    let r = asked.range(root, false)?;
    let g = workspace::resolved(root)?;
    let closure = g.closure(&roots(), DepKind::normal)?;
    println!(
        "gui-path: {} workspace crate(s) (the normal-dependency closure of {}) and {} named file glob(s)",
        closure.iter().filter(|p| p.member).count(),
        roots().join(", "),
        FILES.len()
    );
    if asked.list {
        for p in closure.iter().filter(|p| p.member) {
            println!("  {:<24} {}", p.name, p.dir);
        }
        for g in FILES {
            println!("  {g} (named whole)");
        }
    }
    let Some((r, said)) = r else {
        println!("gui-path: no range to judge (no `main` to take a merge base from; give A..B or --base REV)");
        return Ok(true);
    };
    let t = inputs::touch_with(root, &g, &roots(), &named, &r, &said)?;
    println!("gui-path: {}", line(&t));
    for (c, files) in &t.crates {
        for f in files {
            println!("  {c}: {f}");
        }
    }
    for f in &t.also {
        println!("  (named): {f}");
    }
    println!(
        "gui-path: the default tier's end-to-end suites {}",
        if t.touches() {
            "run"
        } else {
            "are not due (NGFXE_GUI_PATH=always runs them)"
        }
    );
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::{FILES, named, roots};

    /// The roots are the web modules' packages and the desktop programs, and the named files are the suites' own.
    #[test]
    fn the_roots_and_the_named_files() {
        let r = roots();
        for p in [
            "ngfxe-app-driver",
            "ngfxe-web-pc",
            "ngfxe-web-factory",
            "ngfxe-fw-studio",
            "ngfxe-desktop",
        ] {
            assert!(r.contains(&p), "{p}: {r:?}");
        }
        for (f, want) in [
            ("src/emulator/apps/ngfxe-app-ui/src/main.ts", true),
            ("package-lock.json", true),
            ("tools/browser/cdp.mjs", true),
            ("tests/tests/web_app.rs", true),
            ("tests/tests/desktop_core.rs", true),
            ("tests/src/web.rs", true),
            ("tools/testkits/ngfxe-trial-builds/src/held/make.rs", true),
            ("tools/testkits/ngfxe-trial-builds/README.md", false),
            ("tools/xtask/src/ship/web.rs", true),
            ("tools/xtask/src/ship/web/wasm_build.rs", true),
            ("tools/xtask/src/ship/web_app.rs", true),
            ("tools/xtask/src/gate/validate/desktop.rs", true),
            ("tools/xtask/src/ship/desktop.rs", true),
            ("modules/ngfxe-assets/skins/x/manifest.json", true),
            ("tools/xtask/src/gate/scopes.rs", false),
            ("tools/xtask/src/gate/validate/tiers.rs", false),
            ("docs/README.md", false),
            ("tests/tests/lle_soak.rs", false),
        ] {
            assert_eq!(named(f), want, "{f}");
        }
        assert!(FILES.iter().all(|g| !g.starts_with('/')));
    }

    /// The negative controls on this workspace's own graph (the placement the range's files get, `inputs::placed`):
    /// a change to the web app runs the suites, and so does one to a crate of the apps' closure (the app driver, the
    /// machine under it, the studio's tools crate) or to a suite's own trial; an xtask-only change, a document, another
    /// trial and a crate's own tests do not.
    #[test]
    fn a_web_change_runs_the_suites_and_an_xtask_change_does_not() {
        let ws = crate::util::tree::repo_root();
        let g = crate::util::workspace::resolved(&ws).expect("the workspace's graph");
        let no_lock = || -> anyhow::Result<(String, String)> { anyhow::bail!("no lock in these ranges") };
        for (file, want) in [
            ("src/emulator/apps/ngfxe-app-ui/src/main.ts", true),
            ("package-lock.json", true),
            ("src/emulator/libs/app/ngfxe-app-driver/src/lib.rs", true),
            ("src/emulator/libs/runtime/ngfxe-emu-session/src/lib.rs", true),
            ("src/firmware-tools/apps/ngfxe-fw-studio/src/main.rs", true),
            ("tests/tests/web_app.rs", true),
            ("Cargo.toml", true),
            ("tools/xtask/src/gate/scopes.rs", false),
            ("tools/xtask/src/gate/validate/tiers.rs", false),
            ("docs/README.md", false),
            ("tests/tests/lle_soak.rs", false),
            ("src/emulator/libs/runtime/ngfxe-emu-session/tests/x.rs", false),
        ] {
            let t = crate::parity::inputs::placed(&ws, &g, &roots(), &named, &[file.to_owned()], &no_lock, "test")
                .expect("placed");
            assert_eq!(t.touches(), want, "{file}: {}", super::line(&t));
        }
    }
}
