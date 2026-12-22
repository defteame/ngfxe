// SPDX-License-Identifier: MPL-2.0

//! The tools xtask runs that cargo does not build into the workspace: a program's file name on this host ([`exe`]),
//! the target directory's tools folder ([`dir`], `<target>/xtask-tools/`), what is unpacked there ([`unpacked`]), how
//! a release's zip is read ([`ZIP`]), and a tool cargo installs at the version a lock pins
//! ([`pinned_cargo_tool`]) -- the web build's wasm-bindgen, the desktop's cargo-tauri; the MIDlets' JDK and ProGuard
//! and the web build's wasm-opt are unpacked ones.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

/// A program's file name on this host (`name.exe` on Windows).
pub(crate) fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// A member's name as the archive has it.
fn as_is(raw: &str) -> Option<String> {
    Some(raw.to_owned())
}

/// How a tool's release zip is read: its SHA-256 already checked, so no bound but the format's; its names as they are;
/// the archive taken as a release's zip is made.
pub(crate) const ZIP: ngfxe_zip::Rules = ngfxe_zip::Rules {
    limits: ngfxe_zip::Limits::total(u64::MAX),
    names: ngfxe_zip::Names::Lossy(as_is),
    form: ngfxe_zip::Form::Loose,
};

/// The target directory's tools folder: what xtask installs or finds unpacked, outside every global place.
pub(crate) fn dir(target: &Path) -> PathBuf {
    target.join("xtask-tools")
}

/// The folders of [`dir`] whose names start with `prefix`, in reverse name order (`version_99` before
/// `version_134`).
pub(crate) fn unpacked(target: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir(target))
        .map(|d| {
            d.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(prefix)))
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found.reverse();
    found
}

/// A tool cargo installs ([`pinned_cargo_tool`]).
pub(crate) struct CargoTool<'a> {
    /// Who asks, the words' prefix (`web`, `desktop`).
    pub(crate) said: &'a str,
    /// The crate `cargo install` takes.
    pub(crate) krate: &'a str,
    /// Its version, as the lock pins it.
    pub(crate) version: &'a str,
    /// The version `cargo install --version` is given (`V`, or `=V` for exactly `V`).
    pub(crate) version_spec: &'a str,
    /// The program it installs.
    pub(crate) bin: &'a str,
    /// The variable that names a program to take first.
    pub(crate) var: &'a str,
    /// The arguments that make it say its version, and the line it says when it is the one.
    pub(crate) probe: &'a [&'a str],
    pub(crate) want: &'a str,
}

/// The tool at its pinned version: the program `var` names, `<target>/xtask-tools/<crate>-<version>/bin/`, `PATH` --
/// the first whose version line is the one --, or installed into that folder by `cargo install --locked` (its build in
/// `<target>/xtask-tools/build`), which touches no global state.
pub(crate) fn pinned_cargo_tool(target: &Path, t: &CargoTool<'_>) -> Result<PathBuf> {
    let home = dir(target).join(format!("{}-{}", t.krate, t.version));
    let local = home.join("bin").join(exe(t.bin));
    let mut candidates = Vec::new();
    if let Ok(p) = std::env::var(t.var) {
        candidates.push(PathBuf::from(p));
    }
    candidates.push(local.clone());
    candidates.push(PathBuf::from(exe(t.bin)));
    let version_of = |p: &Path| -> Option<String> {
        let out = Command::new(p).args(t.probe).output().ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    for c in &candidates {
        if version_of(c).as_deref() == Some(t.want) {
            return Ok(c.clone());
        }
    }
    println!(
        "{}: installing {} {} into {}",
        t.said,
        t.krate,
        t.version,
        home.display()
    );
    let status = crate::util::process::cargo()
        .args(["install", "--locked", t.krate, "--version", t.version_spec, "--root"])
        .arg(&home)
        .env("CARGO_TARGET_DIR", dir(target).join("build"))
        .status()
        .context("cannot run cargo install")?;
    if !status.success() || version_of(&local).as_deref() != Some(t.want) {
        bail!("{}: could not install {} {}", t.said, t.krate, t.version);
    }
    Ok(local)
}

#[cfg(test)]
mod tests {
    use ngfxe_testkit::scratch::TempDir;

    use super::{dir, exe, unpacked};

    /// What is unpacked under the tools folder: the folders a prefix names, in reverse name order, a file never.
    #[test]
    fn the_unpacked_folders_come_in_reverse_name_order() {
        let t = TempDir::new("xtask-tools").expect("a scratch directory");
        for d in [
            "binaryen-version_120",
            "binaryen-version_133",
            "jdk8u402",
            "binaryen-old",
        ] {
            std::fs::create_dir_all(dir(t.path()).join(d)).expect("a folder");
        }
        std::fs::write(dir(t.path()).join("binaryen-zzz.zip"), b"").expect("a file");
        let names: Vec<String> = unpacked(t.path(), "binaryen")
            .iter()
            .map(|p| p.file_name().unwrap_or_default().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["binaryen-version_133", "binaryen-version_120", "binaryen-old"]);
        assert!(unpacked(&t.path().join("none"), "binaryen").is_empty());
        assert!(exe("wasm-opt").starts_with("wasm-opt"));
    }
}
