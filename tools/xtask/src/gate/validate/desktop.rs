// SPDX-License-Identifier: MPL-2.0

//! The desktop tier: the desktop programs built with the tier's host over the web build, which their
//! end-to-end trials in WebView2 (the trials' table's rows `desktop-app` and `desktop-studio`) then drive; and the
//! emulator's app of two releases, which the row `desktop-update` updates from one to the other.

use std::path::{Path, PathBuf};

use super::runner::{Outcome, cargo_step_env, s};
use crate::ship::desktop::{APP, Program, STUDIO};
use crate::util::tree::validate_dir;

/// A desktop program of the desktop tier: the program (`cargo xtask desktop`'s) and how the tier builds it.
pub(super) struct TierProgram {
    /// The program: its package (and binary) and the page of the web build it embeds.
    program: Program,
    /// Whether the build names the binary (`--bin <package>`: the studio's; the emulator's shell is built without).
    bin: bool,
    /// What a skip says is missing when the web build has no `program.page`.
    missing: &'static str,
    /// The build's log.
    log: &'static str,
}

/// The emulator's desktop app, the trial `tests/tests/desktop_app.rs`'s.
pub(super) const DESKTOP_APP: TierProgram = TierProgram {
    program: APP,
    bin: false,
    missing: "no web build",
    log: "desktop-shell",
};

/// The firmware studio's program, the trial `tests/tests/desktop_studio.rs`'s.
pub(super) const DESKTOP_STUDIO: TierProgram = TierProgram {
    program: STUDIO,
    bin: true,
    missing: "no web build with the studio's page",
    log: "desktop-studio-program",
};

/// The hosted site's relay, `ngfxe-gateway`, built in `profile.gate` for the web tier's trials that drive the app
/// through a local gateway: its path, or the step's outcome when the build fails.
pub(super) fn gateway_build(root: &Path) -> Result<PathBuf, (Outcome, String)> {
    let build = s(&[
        "build",
        "--locked",
        "-p",
        "ngfxe-gateway",
        "--bin",
        "ngfxe-gateway",
        "--profile",
        "gate",
    ]);
    let (built, text) = cargo_step_env(root, "gateway-program", &build, &[]);
    if !matches!(built, Outcome::Pass) {
        return Err((built, text));
    }
    match crate::util::workspace::target_dir(root) {
        Ok(t) => Ok(t
            .join("gate")
            .join(format!("ngfxe-gateway{}", std::env::consts::EXE_SUFFIX))),
        Err(e) => Err((Outcome::Fail(format!("{e:#}")), String::new())),
    }
}

/// The command line, `ngfxe`, built in `profile.gate` with the feature `tiku` for the trials that hold another
/// program's runs to its (`ngfxe-bench`'s `same`): its path, or the step's outcome when the build fails.
pub(super) fn cli_build(root: &Path) -> Result<PathBuf, (Outcome, String)> {
    let build = s(&[
        "build",
        "--locked",
        "-p",
        "ngfxe-cli",
        "--bin",
        "ngfxe",
        "--profile",
        "gate",
        "--features",
        "tiku",
    ]);
    let (built, text) = cargo_step_env(root, "cli-program", &build, &[]);
    if !matches!(built, Outcome::Pass) {
        return Err((built, text));
    }
    match crate::util::workspace::target_dir(root) {
        Ok(t) => Ok(t.join("gate").join(format!("ngfxe{}", std::env::consts::EXE_SUFFIX))),
        Err(e) => Err((Outcome::Fail(format!("{e:#}")), String::new())),
    }
}

/// The program of `p` built as its package has it (`program.features`), with the tier's host (`profile.gate`, the
/// feature `test-host`), over the web build `crate::ship::web::build::gate` made: its path, or the step's outcome when
/// there is none -- only on Windows (WebView2); without the web build (or its page), skipped loudly; a build that fails,
/// failed.
pub(super) fn desktop_build(root: &Path, p: &TierProgram) -> Result<PathBuf, (Outcome, String)> {
    built(root, p, p.log, &["test-host", p.program.features], None)
}

/// The versions the update's trial runs from and to.
const UPDATE: [&str; 2] = ["0.0.1", "0.0.2"];

/// The emulator's desktop app of the two releases [`UPDATE`] names, for the trial `tests/tests/desktop_update.rs`:
/// built as a release's is but for its profile (no tier's host, its version stamped in), each in its portable zip
/// `<version>.zip`: the two paths, a comma between, or the step's outcome where one is not made.
pub(super) fn update_zips(root: &Path) -> Result<String, (Outcome, String)> {
    let dir = validate_dir(root).join("update");
    let failed = |e: String| (Outcome::Fail(e), String::new());
    // an earlier run's never stand in for this one's
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| failed(format!("{}: {e}", dir.display())))?;
    }
    std::fs::create_dir_all(&dir).map_err(|e| failed(format!("{}: {e}", dir.display())))?;
    let mut zips = Vec::new();
    for v in UPDATE {
        let to = dir.join(format!("{v}.zip"));
        let log = format!("desktop-update-{v}");
        let exe = built(root, &DESKTOP_APP, &log, &[APP.features], Some(v))?;
        let name = exe.file_name().unwrap_or_default().to_string_lossy().into_owned();
        std::fs::read(&exe)
            .map_err(anyhow::Error::from)
            .and_then(|b| crate::ship::desktop::portable(root, APP, vec![(name, b)], v))
            .and_then(|(zip, _)| Ok(std::fs::write(&to, zip)?))
            .map_err(|e| failed(format!("{v}'s portable zip: {e:#}")))?;
        zips.push(to.display().to_string());
    }
    Ok(zips.join(","))
}

/// The program of `p` built in `profile.gate` with `features` over the web build, `release` its version stamped in; its
/// log `log`.
fn built(
    root: &Path,
    p: &TierProgram,
    log: &str,
    features: &[&str],
    release: Option<&str>,
) -> Result<PathBuf, (Outcome, String)> {
    if !cfg!(windows) {
        return Err((
            Outcome::Skip("the desktop tier drives WebView2: Windows only".to_owned()),
            String::new(),
        ));
    }
    // its own page's folder of the build: the emulator's app's `app/`, the firmware studio's `studio/`
    let app = validate_dir(root).join("web").join(p.program.site);
    if !app.join(p.program.page).is_file() {
        return Err((
            Outcome::Skip(format!(
                "{} at {} (the wasm build step makes it)",
                p.missing,
                app.display()
            )),
            String::new(),
        ));
    }
    let app_s = app.display().to_string();
    let package = p.program.package;
    let mut build = s(&["build", "--locked", "-p", package]);
    if p.bin {
        build.extend(s(&["--bin", package]));
    }
    build.extend(s(&["--profile", "gate"]));
    for f in features {
        build.extend(s(&["--features", f]));
    }
    let mut envs = vec![("NGFXE_DESKTOP_APP", app_s.as_str())];
    envs.extend(release.map(|v| ("NGFXE_RELEASE", v)));
    let (built, text) = cargo_step_env(root, log, &build, &envs);
    if !matches!(built, Outcome::Pass) {
        return Err((built, text));
    }
    match crate::util::workspace::target_dir(root) {
        Ok(t) => Ok(t
            .join("gate")
            .join(format!("{package}{}", std::env::consts::EXE_SUFFIX))),
        Err(e) => Err((Outcome::Fail(format!("{e:#}")), String::new())),
    }
}
