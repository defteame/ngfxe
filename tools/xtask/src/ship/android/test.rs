// SPDX-License-Identifier: MPL-2.0

//! **The shell without an Android** ([`check`]): the app's file but for its library and its page (the resources, the
//! manifest held to the one expected, the classes against the newest and the oldest Android), and the shell's own tests
//! (`src/emulator/apps/ngfxe-android/tests/java`): the classes that need nothing of Android's, run by the pinned JDK on
//! this computer. `javac` takes from the shell only what the tests name, so a class that begins to need Android fails
//! here.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use super::build::{APP, java, shell};
use crate::util::process::{clean, merged};
use crate::util::report::{Print as _, Report};

/// The program: every test of its class.
const MAIN: &str = "com.ngfxe.ShellTest";

/// `cargo xtask android test`.
///
/// # Errors
/// A tool that is not here, or sources that do not compile.
pub(crate) fn command(root: &Path) -> Result<bool> {
    Ok(check(root)?.print())
}

/// The shell made and its tests run.
///
/// # Errors
/// As [`command`]'s.
pub(crate) fn check(root: &Path) -> Result<Report> {
    let work = crate::util::workspace::target_dir(root)?.join("android-shell-test");
    if work.exists() {
        std::fs::remove_dir_all(&work).with_context(|| format!("cannot empty {}", work.display()))?;
    }
    std::fs::create_dir_all(&work).with_context(|| format!("cannot make {}", work.display()))?;
    let mut r = Report::new("android test");
    for wrong in shell(root, &work)? {
        r.fail(wrong);
    }
    let (said, passed) = tests(root, &work.join("tests"))?;
    if passed {
        r.note(said);
    } else {
        r.fail(said);
    }
    Ok(r)
}

/// The shell's tests, compiled into `to` and run: what they said and whether they passed.
fn tests(root: &Path, to: &Path) -> Result<(String, bool)> {
    let java = java(root)?;
    let app = root.join(APP);
    let tests = app.join("tests").join("java");
    let sources: Vec<PathBuf> = crate::ship::desktop::app_files(&tests)
        .into_iter()
        .map(|(rel, _)| tests.join(rel))
        .collect();
    std::fs::create_dir_all(to).with_context(|| format!("cannot make {}", to.display()))?;
    let mut c = clean(java.join("javac"));
    c.args(["-Xlint:all", "-Werror", "-sourcepath"]).arg(app.join("java"));
    let out = c
        .arg("-d")
        .arg(to)
        .args(&sources)
        .output()
        .context("cannot start javac")?;
    if !out.status.success() {
        bail!("android test: javac failed:\n{}", merged(&out));
    }
    let ran = clean(java.join("java"))
        .arg("-cp")
        .arg(to)
        .arg(MAIN)
        .output()
        .context("cannot start java")?;
    Ok((merged(&ran).trim().to_owned(), ran.status.success()))
}
