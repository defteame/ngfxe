// SPDX-License-Identifier: MPL-2.0

//! **The shell's own tests** (`src/emulator/apps/ngfxe-android/tests/java`): the classes that need nothing of Android's,
//! run by the pinned JDK on this computer. `javac` takes from the shell only what the tests name, so a class that begins
//! to need Android fails here.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use super::build::{APP, java};
use crate::util::process::{clean, merged};

/// The program: every test of its class.
const MAIN: &str = "com.ngfxe.ShellTest";

/// `cargo xtask android test`.
///
/// # Errors
/// No JDK here, or sources that do not compile.
pub(crate) fn command(root: &Path) -> Result<bool> {
    let java = java(root)?;
    let app = root.join(APP);
    let tests = app.join("tests").join("java");
    let sources: Vec<PathBuf> = crate::ship::desktop::app_files(&tests)
        .into_iter()
        .map(|(rel, _)| tests.join(rel))
        .collect();
    let to = crate::util::workspace::target_dir(root)?.join("android-shell-test");
    if to.exists() {
        std::fs::remove_dir_all(&to).with_context(|| format!("cannot empty {}", to.display()))?;
    }
    std::fs::create_dir_all(&to).with_context(|| format!("cannot make {}", to.display()))?;
    let mut c = clean(java.join("javac"));
    c.args(["-Xlint:all", "-Werror", "-sourcepath"]).arg(app.join("java"));
    let out = c
        .arg("-d")
        .arg(&to)
        .args(&sources)
        .output()
        .context("cannot start javac")?;
    if !out.status.success() {
        bail!("android test: javac failed:\n{}", merged(&out));
    }
    let run = clean(java.join("java"))
        .arg("-cp")
        .arg(&to)
        .arg(MAIN)
        .status()
        .context("cannot start java")?;
    println!("android test: {}", if run.success() { "passed" } else { "failed" });
    Ok(run.success())
}
