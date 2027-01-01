// SPDX-License-Identifier: MPL-2.0

//! `desktop`: the desktop programs' build (`docs/architecture/apps.md#the-desktop-app`). First the web build (`web
//! build`: the app at `target/web/app`, the studio's page at `target/web/studio`, their modules, the skin packages),
//! then the two Tauri 2 programs, each with its page embedded by its build script (`NGFXE_DESKTOP_APP`, the page's
//! folder; one without the page fails the build): the emulator's desktop app (`ngfxe-desktop`) and the firmware studio
//! (`ngfxe-fw-studio`); `--app` or `--studio` builds one. `--release` builds with `profile.desktop` (a core's panic
//! caught: the phone's state is the person's); `--no-web` embeds the web build as it stands; `--run` starts the
//! emulator (`--run --studio` the studio) with what follows `--`; `--test-host` builds the end-to-end tier's programs
//! instead (`profile.gate`, the feature `test-host`: dialogs answered from the tier's script; never packaged).
//!
//! **Each program built is checked for its page** ([`check_embedded`]): every file its build script embeds (the page,
//! every file it loads, its icon), and in the emulator every built-in skin package's files, found in the program byte
//! for byte. One missing fails the command, so a program without its page is never packaged.
//!
//! **The release's version**: `--version V` (with `--bundle` or `--release`) builds with `NGFXE_RELEASE=V`
//! (`ngfxe_update::release_version`). A program that knows its version checks GitHub for newer releases and updates
//! itself; one built without it never does. `--bundle` always stamps the packages' version.
//!
//! **The counts** (`super::counts`): with `--counts-required`, which the release's workflow gives, a program that would
//! be built without them, or with stale ones, fails the command. Without it the build says so and goes on.
//!
//! `--bundle` (implies `--release` and both programs) makes the release's downloads in `<target>/desktop-packages/`
//! (emptied first; the profile folder `<target>/desktop/` holds debug databases with the build machine's paths). Each
//! name carries no version, so a release's downloads stay at one address; the version is in the packages' metadata and
//! READMEs (the workspace's, or `--version V`):
//!
//! - **each program's portable zip** ([`Program::portable_zip`]): the program in a folder of its name with WebView2's
//!   loader linked in, its `README.txt`, the licence, the notice, the third-party notices of what it carries
//!   (`crate::ship::notices` for the Rust half, then its page's npm packages), and the marker `portable.txt`
//!   (`ngfxe_host::portable`: a portable copy keeps its data in `data\` beside it). The emulator's also carries the
//!   command line, `ngfxe.exe` (PC tools need it: `ngfxe bridge` for a phone in the browser, `ngfxe fbus`, `ngfxe
//!   irda`), and the built-in sounds in `sounds/` (checked against their manifest, `crate::checks::sounds::shipped`;
//!   read by `ngfxe_host::sounds`) and `SOUNDS-CREDITS.txt`, so whoever passes a build on passes the credits with the sounds;
//! - **the Windows installers** ([`Program::setup`]), only where [`INSTALLERS`] or `--installers` says: Tauri's bundler
//!   (`cargo tauri bundle`, the `tauri-cli` of the `tauri` crate's version: `NGFXE_TAURI_CLI`, the target's tools,
//!   `PATH`, or installed on demand) makes an NSIS installer of each program: per user (`installMode: currentUser`),
//!   WebView2's bootstrapper only where the runtime is missing, a Start menu entry, an uninstaller; unsigned. The
//!   emulator's carries the sounds as its zip does. An installed program has no marker and keeps its data in the user's
//!   folders.
//!
//! Neither holds firmware, a die or anything of a phone's: the programs embed their pages' builds (the app with its
//! skins' pictures) and their cores.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde_json::Value;

use super::counts::Laid;

/// The packages' folder under the target directory.
pub(crate) const PACKAGES: &str = "desktop-packages";

/// Whether a release makes and attaches the Windows installers (off: the portable zips alone). `desktop --bundle`
/// makes them and `release downloads` lists them; the release notes and the release workflow follow that list.
pub(crate) const INSTALLERS: bool = false;

const USAGE: &str = "usage: cargo xtask desktop [--app | --studio] [--release] [--no-web] [--test-host] [--bundle \
                     [--installers]] [--version V] [--counts-required] [--run [-- PROGRAM ARGS]]";

/// The phone families the emulator's app and its command line are built with beside the default one: the features of
/// both that add them (their `Cargo.toml`s). The browser app has the same families in modules of their own
/// (`crate::ship::web::modules`), and besides those with no phone in a release yet
/// (`ngfxe_catalogue::held::UNRELEASED`), which it offers by a flag of theirs.
pub(crate) const FAMILIES: &str = "tiku,wd2,upp-omap1";

/// A desktop program: its package (and binary), its crate's folder, the page it embeds, its downloads' names.
#[derive(Clone, Copy)]
pub(crate) struct Program {
    pub(crate) package: &'static str,
    dir: &'static str,
    pub(crate) page: &'static str,
    /// The web build's folder it embeds (`<out>/<site>/`: the emulator's app, the studio's page).
    pub(crate) site: &'static str,
    /// Its downloads' names' stem (`<stem>-windows-x64-portable.zip`, `<stem>-windows-x64-setup.exe`).
    stem: &'static str,
    /// Its web app's npm workspace (the packages it ships are this one's dependencies).
    web: &'static str,
    /// Its portable zip's folder, and its name in the portable marker's words.
    pub(crate) folder: &'static str,
    /// Whether it carries the built-in sounds beside it.
    sounds: bool,
    /// The command line beside it: its package and its program's name.
    cli: Option<(&'static str, &'static str)>,
    /// The features it and its command line are built with, always (comma-separated; empty: none).
    pub(crate) features: &'static str,
}

impl Program {
    /// Its portable zip's name, the same in every release.
    pub(crate) fn portable_zip(&self) -> String {
        format!("{}-windows-x64-portable.zip", self.stem)
    }

    /// Its installer's name, the same in every release.
    pub(crate) fn setup(&self) -> String {
        format!("{}-windows-x64-setup.exe", self.stem)
    }

    /// Its executable's name.
    pub(crate) fn exe(&self) -> String {
        crate::util::tools::exe(self.package)
    }
}

/// The emulator's desktop app.
pub(crate) const APP: Program = Program {
    package: "ngfxe-desktop",
    dir: "src/emulator/apps/ngfxe-desktop",
    page: "index.html",
    site: "app",
    stem: "ngfxe",
    web: "src/emulator/apps/ngfxe-app-ui",
    folder: "ngfxe",
    sounds: true,
    // `ngfxe bridge`, `ngfxe fbus` and `ngfxe irda`, which a person with PC tools needs beside the app or the site
    cli: Some(("ngfxe-cli", "ngfxe")),
    features: FAMILIES,
};

/// The firmware studio's desktop program.
pub(crate) const STUDIO: Program = Program {
    package: "ngfxe-fw-studio",
    dir: "src/firmware-tools/apps/ngfxe-fw-studio",
    page: "index.html",
    site: crate::ship::web::pages::STUDIO_DIR,
    stem: "ngfxe-fw-studio",
    web: "src/firmware-tools/apps/ngfxe-fw-studio-ui",
    folder: "ngfxe-fw-studio",
    sounds: false,
    cli: None,
    features: "",
};

/// The NSIS installer's own configuration over `tauri.conf.json`'s (which keeps `bundle.active` false: a plain
/// `cargo build` of the shell bundles nothing), at the packages' version.
fn bundle_config(version: &str) -> String {
    serde_json::json!({ "version": version, "bundle": { "active": true, "targets": ["nsis"] } }).to_string()
}

/// The emulator's installer's configuration: [`bundle_config`]'s plus the built-in sounds, installed as `sounds/` beside
/// the program, and their credits again as `SOUNDS-CREDITS.txt` from a staged copy, `credits` (the bundler takes a
/// source file once).
fn app_bundle_config(root: &Path, credits: &Path, version: &str) -> String {
    let sounds = format!("{}/", root.join(ngfxe_sounds::DIR).display());
    serde_json::json!({
        "version": version,
        "bundle": {
            "active": true,
            "targets": ["nsis"],
            "resources": {
                sounds: "sounds/",
                credits.display().to_string(): "SOUNDS-CREDITS.txt",
            },
        },
    })
    .to_string()
}

pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let (ours, theirs) = match rest.iter().position(|a| a == "--") {
        Some(i) => (&rest[..i], &rest[i + 1..]),
        None => (rest, &[][..]),
    };
    let (mut release, mut web, mut start, mut bundle, mut test_host) = (false, true, false, false, false);
    let (mut only_app, mut only_studio, mut installers, mut counts) = (false, false, INSTALLERS, false);
    let mut version: Option<String> = None;
    let mut words = ours.iter();
    while let Some(a) = words.next() {
        match a.as_str() {
            "--version" => {
                let v = words.next().context("desktop: --version V")?;
                if crate::ship::release::plain(v).is_none() {
                    bail!("desktop: --version {v:?}: a SemVer version");
                }
                version = Some(v.clone());
            }
            "--app" => only_app = true,
            "--studio" => only_studio = true,
            "--release" => release = true,
            "--no-web" => web = false,
            "--run" => start = true,
            "--bundle" => bundle = true,
            "--installers" => installers = true,
            "--test-host" => test_host = true,
            "--counts-required" => counts = true,
            other => bail!("desktop: unknown option `{other}`\n{USAGE}"),
        }
    }
    if bundle && test_host {
        bail!("desktop: --bundle packages the programs a person runs, never the tier's --test-host ones");
    }
    if only_app && only_studio {
        bail!("desktop: --app or --studio (neither: both)\n{USAGE}");
    }
    if bundle && (only_app || only_studio) {
        bail!("desktop: --bundle packages both programs (the release's downloads)");
    }
    if version.is_some() && !(bundle || release) {
        bail!("desktop: --version names the release's version, stamped in the programs: with --bundle or --release");
    }
    if counts && !(bundle || release) {
        bail!("desktop: --counts-required is of the programs given to others: with --bundle or --release");
    }
    if installers && !INSTALLERS && !bundle {
        bail!("desktop: --installers makes the installers of --bundle");
    }
    let programs: &[Program] = if only_app {
        &[APP]
    } else if only_studio {
        &[STUDIO]
    } else {
        &[APP, STUDIO]
    };
    if web && !crate::ship::web::build::command(root, &["build".to_owned()])? {
        bail!("desktop: the web build failed");
    }
    let (profile, features): (&str, &[&str]) = if test_host {
        ("gate", &["test-host"])
    } else if release || bundle {
        ("desktop", &[])
    } else {
        ("dev", &[])
    };
    // the version the programs know themselves by: a package's always
    let stamp = match (&version, bundle) {
        (Some(v), _) => Some(v.clone()),
        (None, true) => Some(workspace_version(root)?),
        (None, false) => None,
    };
    let mut built = Vec::new();
    for p in programs {
        let site = root.join(crate::checks::host_paths::DEFAULT_OUT).join(p.site);
        let exe = build_program(root, *p, &site, (profile, features), stamp.as_deref(), counts)?;
        println!("desktop: {} (the page of {} embedded)", exe.display(), site.display());
        // the program carries its page, and the app every built-in skin, or nothing goes further
        check_embedded(root, *p, &exe, &site)?;
        built.push((*p, exe));
    }
    // the command line each package carries beside its program
    let mut clis = Vec::new();
    if bundle {
        for (p, (package, bin)) in programs.iter().filter_map(|p| Some((p, p.cli?))) {
            let exe = build_cli(root, (package, bin), p.features, stamp.as_deref(), counts)?;
            println!("desktop: {} (the command line)", exe.display());
            clis.push((package, exe));
        }
    }
    if release || bundle {
        // the programs before any package packs them, then the packages (`crate::checks::host_paths`)
        let exes: Vec<PathBuf> = built
            .iter()
            .map(|(_, e)| e.clone())
            .chain(clis.iter().map(|(_, e)| e.clone()))
            .collect();
        if !crate::checks::host_paths::check("desktop", root, &exes)? {
            bail!("desktop: a program keeps the build machine's paths (above): it is not for others");
        }
    }
    if bundle {
        package(root, &built, &clis, version.as_deref(), installers)?;
        let out = crate::util::workspace::target_dir(root)?.join(PACKAGES);
        if !crate::checks::host_paths::check("desktop", root, &[out])? {
            bail!("desktop: a package keeps the build machine's paths (above): it is not for others");
        }
    }
    if start {
        let which = if only_studio { STUDIO.package } else { APP.package };
        let exe = &built
            .iter()
            .find(|(p, _)| p.package == which)
            .context("the program to run was not built")?
            .1;
        let st = Command::new(exe)
            .args(theirs)
            .status()
            .with_context(|| format!("cannot start {}", exe.display()))?;
        return Ok(st.success());
    }
    Ok(true)
}

/// The program built in `profile` with its features and `features`, its page's build `site` embedded, the release's
/// version `stamp` stamped in, never without the `counts` where they are required: its path.
fn build_program(
    root: &Path,
    program: Program,
    site: &Path,
    (profile, features): (&str, &[&str]),
    stamp: Option<&str>,
    counts: bool,
) -> Result<PathBuf> {
    if !site.join(program.page).is_file() {
        bail!(
            "desktop: no {} at {} to embed (run `cargo xtask web`, or leave out --no-web)",
            program.page,
            site.display()
        );
    }
    let laid = match profile {
        "desktop" => Laid::or_without(root, program.package, None, counts)?,
        _ => None,
    };
    let mut c = crate::util::process::cargo();
    c.current_dir(root).args([
        "build",
        "--locked",
        "-p",
        program.package,
        "--bin",
        program.package,
        "--profile",
        profile,
    ]);
    for f in features.iter().chain([&program.features]).filter(|f| !f.is_empty()) {
        c.args(["--features", *f]);
    }
    if profile == "desktop" {
        // a program for others: the build machine's paths remapped (`crate::checks::host_paths`), laid out by the
        // counts (`super::counts`)
        crate::checks::host_paths::remap(&mut c, root, false, laid.as_ref().map(Laid::flags).unwrap_or_default());
    }
    if let Some(l) = &laid {
        l.wrap(&mut c)?;
    }
    c.env("NGFXE_DESKTOP_APP", site);
    match stamp {
        Some(v) => c.env("NGFXE_RELEASE", v),
        None => c.env_remove("NGFXE_RELEASE"),
    };
    let st = c.status().context("cannot run cargo")?;
    if !st.success() {
        bail!("desktop: {} did not build", program.package);
    }
    if let Some(l) = &laid {
        l.say(program.package, counts)?;
    }
    Ok(crate::util::workspace::target_dir(root)?
        .join(if profile == "dev" { "debug" } else { profile })
        .join(program.exe()))
}

/// The command line `bin` of `package`, built with `features` as the programs of a package are, the release's version
/// `stamp` stamped in, never without the `counts` where they are required: its path.
fn build_cli(
    root: &Path,
    (package, bin): (&str, &str),
    features: &str,
    stamp: Option<&str>,
    counts: bool,
) -> Result<PathBuf> {
    let mut c = crate::util::process::cargo();
    c.current_dir(root)
        .args(["build", "--locked", "-p", package, "--bin", bin, "--profile", "desktop"])
        .args(["--features", features]);
    let laid = Laid::or_without(root, bin, None, counts)?;
    crate::checks::host_paths::remap(&mut c, root, false, laid.as_ref().map(Laid::flags).unwrap_or_default());
    if let Some(l) = &laid {
        l.wrap(&mut c)?;
    }
    match stamp {
        Some(v) => c.env("NGFXE_RELEASE", v),
        None => c.env_remove("NGFXE_RELEASE"),
    };
    let st = c.status().context("cannot run cargo")?;
    if !st.success() {
        bail!("desktop: {package} did not build");
    }
    if let Some(l) = &laid {
        l.say(bin, counts)?;
    }
    Ok(crate::util::workspace::target_dir(root)?
        .join("desktop")
        .join(crate::util::tools::exe(bin)))
}

/// Of the skin packages of the web app's build `site`, the files a frontend loads: each package's manifest and what it
/// names, below `skins/`.
pub(crate) fn shipped_skins(site: &Path) -> BTreeSet<String> {
    let mut shipped = BTreeSet::new();
    for (id, dir) in skin_dirs(site) {
        if let Some(files) = shipped_of(&dir) {
            shipped.insert(format!("{id}/{}", ngfxe_skin::v5::MANIFEST));
            shipped.extend(files.into_iter().map(|f| format!("{id}/{f}")));
        }
    }
    shipped
}

/// What `program`'s build script embeds of its page's build `site`, by the script's own rule: each file's path below
/// `site` (`/`-separated) and where it is. The emulator's: every file but the WebAssembly, the sounds' folder, the
/// static host's `_headers`, and of each skin package all but the files its manifest names for a frontend
/// (`ngfxe-desktop`'s `build.rs`); the studio's: every file but the WebAssembly, `_headers` and anything hidden
/// (`ngfxe-fw-studio`'s).
fn embedded_files(program: Program, site: &Path) -> Vec<(String, PathBuf)> {
    let app = program.package == APP.package;
    let shipped = if app { shipped_skins(site) } else { BTreeSet::new() };
    let mut out: Vec<(String, PathBuf)> = app_files(site)
        .into_iter()
        .filter(|(r, _)| {
            if r.to_ascii_lowercase().ends_with(".wasm") || r == "_headers" {
                return false;
            }
            if !app {
                return !r.split('/').any(|s| s.starts_with('.'));
            }
            if r.starts_with("sounds/") {
                return false;
            }
            r.strip_prefix("skins/").is_none_or(|rest| shipped.contains(rest))
        })
        .map(|(r, _)| {
            let p = site.join(&r);
            (r, p)
        })
        .collect();
    out.sort();
    out
}

/// The local files a page's HTML loads by its `src` and `href` attributes (`./assets/index-….js`), as paths below its
/// folder; addresses elsewhere (`https:`, `data:`, an anchor) left out.
fn page_refs(html: &str) -> Vec<String> {
    let mut out = BTreeSet::new();
    for attr in ["src=\"", "href=\""] {
        let mut rest = html;
        while let Some(i) = rest.find(attr) {
            rest = &rest[i + attr.len()..];
            let Some(end) = rest.find('"') else { break };
            let v = &rest[..end];
            let v = v.split(['?', '#']).next().unwrap_or_default();
            if v.is_empty() || v.starts_with("//") || v.contains(':') {
                continue;
            }
            let v = v.trim_start_matches("./").trim_start_matches('/');
            if !v.is_empty() {
                out.insert(v.to_owned());
            }
        }
    }
    out.into_iter().collect()
}

/// Whether `needle` is in `hay`, byte for byte: an anchor of its middle (64 bytes at most) found by the regex
/// engine's literal search (memchr's, built optimised), then the whole of it compared where the anchor is.
fn contains(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    let k = needle.len().min(64);
    let at = (needle.len() - k) / 2;
    let anchor = &needle[at..at + k];
    let mut pattern = String::from("(?-u)");
    for b in anchor {
        pattern.push_str(&format!("\\x{b:02x}"));
    }
    let Ok(re) = regex::bytes::Regex::new(&pattern) else {
        return false;
    };
    re.find_iter(hay).any(|m| {
        m.start()
            .checked_sub(at)
            .and_then(|s| hay.get(s..s + needle.len()))
            .is_some_and(|w| w == needle)
    })
}

/// Whether the program at `exe` carries its page: every file its build script embeds of `site`, and in
/// the emulator every built-in skin package's files (`crate::checks::skins::builtin`), found byte for byte.
///
/// # Errors
/// What is missing, or a file that does not read.
pub(crate) fn check_embedded(root: &Path, program: Program, exe: &Path, site: &Path) -> Result<()> {
    let page = site.join(program.page);
    let html = std::fs::read_to_string(&page).with_context(|| format!("cannot read {}", page.display()))?;
    let files = embedded_files(program, site);
    let names: BTreeSet<&str> = files.iter().map(|(r, _)| r.as_str()).collect();
    let mut missing = Vec::new();
    for r in page_refs(&html) {
        if !names.contains(r.as_str()) {
            missing.push(format!("{r} (the page loads it; its build has none)"));
        }
    }
    let bin = std::fs::read(exe).with_context(|| format!("cannot read {}", exe.display()))?;
    let mut bytes = 0u64;
    for (r, p) in &files {
        let b = std::fs::read(p).with_context(|| format!("cannot read {}", p.display()))?;
        bytes += b.len() as u64;
        if !contains(&bin, &b) {
            missing.push(r.clone());
        }
    }
    let mut skins = 0;
    if program.package == APP.package {
        for b in crate::checks::skins::builtin(root)? {
            skins += 1;
            let f = &b.folder;
            for (name, bytes) in f.shipped().into_iter().filter(|(n, _)| *n != ngfxe_skin::v5::MANIFEST) {
                if !contains(&bin, bytes) {
                    missing.push(format!(
                        "skins/{}/{name} (the built-in skin package's: the web build carries it)",
                        f.package.id
                    ));
                }
            }
        }
    }
    if !missing.is_empty() {
        bail!(
            "desktop: {} does not carry its page ({}): {} file(s) missing: {}",
            exe.display(),
            site.display(),
            missing.len(),
            missing.join(", ")
        );
    }
    let skins = if program.package == APP.package {
        format!(", every built-in skin package's files ({skins} packages)")
    } else {
        String::new()
    };
    println!(
        "desktop: {} carries its page: {} files, {bytes} B, {} among them{skins}",
        program.package,
        files.len(),
        program.page,
    );
    Ok(())
}

/// What the desktop programs build: their own packages and the web modules their pages load, each once.
pub(crate) fn packages() -> Vec<&'static str> {
    let mut v = crate::ship::web::module_packages();
    v.extend([APP.package, STUDIO.package]);
    v.sort_unstable();
    v.dedup();
    v
}

/// `cargo-tauri` of the `tauri` crate's version: `NGFXE_TAURI_CLI`, the target directory's tools, `PATH`, or installed
/// on demand into the target directory (`cargo install --locked`), which touches no global state.
fn tauri_cli(root: &Path, target: &Path) -> Result<PathBuf> {
    let version = crate::ship::web::wasm_build::locked_version(root, "tauri")?;
    crate::util::tools::pinned_cargo_tool(
        target,
        &crate::util::tools::CargoTool {
            said: "desktop",
            krate: "tauri-cli",
            version: &version,
            version_spec: &format!("={version}"),
            bin: "cargo-tauri",
            var: crate::util::env::TAURI_CLI,
            probe: &["tauri", "--version"],
            want: &format!("tauri-cli {version}"),
        },
    )
}

/// The installer of `program` from its executable `exe`, by Tauri's bundler over a staging target where the
/// `profile.desktop` build is the "release" binary (the bundler knows only release and debug). Its path in `out`.
fn installer(root: &Path, cli: &Path, program: Program, exe: &Path, version: &str, out: &Path) -> Result<PathBuf> {
    let target = crate::util::workspace::target_dir(root)?;
    let stage = target.join("desktop-bundle").join(program.package);
    let _ = std::fs::remove_dir_all(stage.join("release").join("bundle"));
    std::fs::create_dir_all(stage.join("release")).context("cannot create the bundler's staging folder")?;
    std::fs::copy(
        exe,
        stage
            .join("release")
            .join(exe.file_name().context("the program's name")?),
    )
    .with_context(|| format!("cannot stage {}", program.package))?;
    // the emulator's: the built-in sounds' credits staged for the installer's root
    let config = if program.sounds {
        let credits = stage.join("SOUNDS-CREDITS.txt");
        std::fs::copy(
            root.join(ngfxe_sounds::DIR).join(crate::checks::sounds::CREDITS),
            &credits,
        )
        .context("cannot stage the built-in sounds' credits")?;
        app_bundle_config(root, &credits, version)
    } else {
        bundle_config(version)
    };
    let st = crate::util::process::clean(cli)
        .args(["tauri", "bundle", "--bundles", "nsis", "--ci", "--config", &config])
        .current_dir(root.join(program.dir))
        .env("CARGO_TARGET_DIR", &stage)
        .status()
        .with_context(|| format!("cannot run {}", cli.display()))?;
    if !st.success() {
        bail!(
            "desktop: {}'s installer was not made (cargo tauri bundle)",
            program.package
        );
    }
    let nsis = stage.join("release").join("bundle").join("nsis");
    let made = std::fs::read_dir(&nsis)
        .with_context(|| format!("no installer in {}", nsis.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| p.extension().is_some_and(|e| e == "exe"))
        .with_context(|| format!("no installer in {}", nsis.display()))?;
    // the stable name: a release's downloads at one address (`…/releases/latest/download/<name>`)
    let setup = out.join(program.setup());
    std::fs::copy(&made, &setup).with_context(|| format!("cannot copy {}", made.display()))?;
    Ok(setup)
}

/// What a program's portable zip holds, each file's path in the zip and its bytes: the programs `exes` in its folder (its
/// own, then the command line where it carries one), the marker, its README, the licence, the notice, its third-party
/// notices `notices`, and the emulator's built-in `sounds` (the set's files, by their paths below the set's folder) with
/// their credits.
fn portable_entries(
    program: Program,
    exes: Vec<(String, Vec<u8>)>,
    version: &str,
    licence: &[u8],
    notice: &[u8],
    notices: &str,
    sounds: &[(String, Vec<u8>)],
) -> Vec<(String, Vec<u8>)> {
    let at = |name: &str| format!("{}/{name}", program.folder);
    let readme = if program.sounds {
        app_readme(version)
    } else {
        studio_readme(version)
    };
    let mut v: Vec<_> = exes.into_iter().map(|(name, bytes)| (at(&name), bytes)).collect();
    v.extend([
        (
            at(ngfxe_host::portable::MARKER),
            ngfxe_host::portable::marker_text(program.folder).into_bytes(),
        ),
        (at("README.txt"), readme.into_bytes()),
        (at("LICENSE.txt"), licence.to_vec()),
        (at("NOTICE.txt"), notice.to_vec()),
        (at("THIRD-PARTY-NOTICES.txt"), notices.as_bytes().to_vec()),
    ]);
    if program.sounds {
        let credits = sounds
            .iter()
            .find(|(rel, _)| rel == "CREDITS.md")
            .map(|(_, b)| b.clone())
            .unwrap_or_default();
        v.push((at("SOUNDS-CREDITS.txt"), credits));
        v.extend(sounds.iter().map(|(rel, b)| (at(&format!("sounds/{rel}")), b.clone())));
    }
    v
}

/// The portable zip of `program` at `version` with the programs `exes` in it: its bytes, and its files' paths in it.
pub(crate) fn portable(
    root: &Path,
    program: Program,
    exes: Vec<(String, Vec<u8>)>,
    version: &str,
) -> Result<(Vec<u8>, Vec<String>)> {
    // the built-in sounds, checked against their manifest before the package carries them
    let sounds = if program.sounds {
        crate::checks::sounds::shipped(root)?
    } else {
        Vec::new()
    };
    let licence = std::fs::read(root.join("LICENSE")).context("cannot read LICENSE")?;
    let notice = std::fs::read(root.join("NOTICE")).context("cannot read NOTICE")?;
    let notices = third_party_notices(root, program)?;
    let entries = portable_entries(program, exes, version, &licence, &notice, &notices, &sounds);
    let list: Vec<(&str, &[u8])> = entries.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
    // deflated when smaller, UTF-8 names, stamped 1980-01-01: the same files always zip to the same bytes
    let deflated = ngfxe_zip::Options {
        method: ngfxe_zip::Method::DeflateIfSmaller,
        utf8: true,
    };
    let zip = ngfxe_zip::write(&list, deflated, ngfxe_zip::DosTime::EARLIEST)
        .map_err(|e| anyhow::anyhow!("{}: {e}", program.portable_zip()))?;
    Ok((zip, entries.into_iter().map(|(n, _)| n).collect()))
}

/// The release's downloads, from the programs `built` in `profile.desktop` with their pages embedded, at
/// `version` (none: the workspace's); the installers too with `installers`.
fn package(
    root: &Path,
    built: &[(Program, PathBuf)],
    clis: &[(&'static str, PathBuf)],
    version: Option<&str>,
    installers: bool,
) -> Result<()> {
    let target = crate::util::workspace::target_dir(root)?;
    let version = match version {
        Some(v) => v.to_owned(),
        None => workspace_version(root)?,
    };
    let out = target.join(PACKAGES);
    // the downloads of this run alone (an earlier run's — a combined zip, an installer — never rides along)
    if out.exists() {
        std::fs::remove_dir_all(&out).with_context(|| format!("cannot empty {}", out.display()))?;
    }
    std::fs::create_dir_all(&out).with_context(|| format!("cannot create {}", out.display()))?;
    let cli = if installers {
        Some(tauri_cli(root, &target)?)
    } else {
        None
    };
    let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    for (p, exe) in built {
        let read = |f: &Path| std::fs::read(f).with_context(|| format!("cannot read {}", f.display()));
        let mut exes = vec![(p.exe(), read(exe)?)];
        if let Some((package, bin)) = p.cli {
            let (_, f) = clis
                .iter()
                .find(|(c, _)| *c == package)
                .with_context(|| format!("desktop: {}'s command line was not built", p.package))?;
            exes.push((crate::util::tools::exe(bin), read(f)?));
        }
        let (zip, files) = portable(root, *p, exes, &version)?;
        let to = out.join(p.portable_zip());
        std::fs::write(&to, &zip).with_context(|| format!("cannot write {}", to.display()))?;
        let sounds_in = files.iter().filter(|n| n.contains("/sounds/")).count();
        let named: Vec<&str> = files
            .iter()
            .map(String::as_str)
            .filter(|n| !n.contains("/sounds/"))
            .collect();
        println!(
            "desktop: {} ({} B): {}{}",
            to.display(),
            size(&to),
            named.join(", "),
            if sounds_in == 0 {
                String::new()
            } else {
                format!(", the built-in sounds: {sounds_in} files in {}/sounds/", p.folder)
            }
        );
        if let Some(cli) = &cli {
            let setup = installer(root, cli, *p, exe, &version, &out)?;
            println!(
                "desktop: the installer {} ({} B, NSIS, per user, unsigned)",
                setup.display(),
                size(&setup)
            );
        }
        if p.package == APP.package {
            let site = root.join(crate::checks::host_paths::DEFAULT_OUT).join(p.site);
            let (files, bytes, skins) = embedded(&site);
            println!(
                "desktop: {} {} B, the web app embedded in it: {files} files, {bytes} B (the skin packages' files: {})",
                p.package,
                size(exe),
                skins.join(", ")
            );
        } else {
            println!(
                "desktop: {} {} B, its page embedded in it (the studio's index.html and what it loads)",
                p.package,
                size(exe)
            );
        }
    }
    Ok(())
}

/// The workspace's version (`[workspace.package]`).
pub(crate) fn workspace_version(root: &Path) -> Result<String> {
    let text = std::fs::read_to_string(root.join("Cargo.toml")).context("cannot read Cargo.toml")?;
    let v: toml::Value = toml::from_str(&text).context("Cargo.toml does not parse")?;
    v.get("workspace")
        .and_then(|w| w.get("package"))
        .and_then(|p| p.get("version"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .context("Cargo.toml names no workspace version")
}

/// The files a skin package's folder ships for a frontend (its manifest's `shipped`, and the small copies its cards
/// show), or none when it does not read; the manifest is read in its own stack frame (it is large).
#[inline(never)]
fn shipped_of(dir: &Path) -> Option<Vec<String>> {
    use ngfxe_skin::v5::{CARDS, Folder, MANIFEST};
    let bytes = std::fs::read(dir.join(MANIFEST)).ok()?;
    let (f, _) = Folder::from_files(vec![(MANIFEST.to_owned(), bytes)]).ok()?;
    let mut files: Vec<String> = f.package.shipped().into_iter().map(str::to_owned).collect();
    let cards = f.package.cards();
    files.extend(cards.iter().map(|v| format!("{CARDS}/{}", v.picture.file)));
    Some(files)
}

/// What the shell's build script embeds of the web app ([`embedded_files`]): the files, their bytes, and the skin
/// packages' files.
fn embedded(app: &Path) -> (usize, u64, Vec<String>) {
    let mut bytes = 0;
    let mut skins = Vec::new();
    let files = embedded_files(APP, app);
    for (r, p) in &files {
        bytes += std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        if r.starts_with("skins/") {
            skins.push(r.clone());
        }
    }
    (files.len(), bytes, skins)
}

/// The app's skin packages' folders: each id and its folder.
#[inline(never)]
fn skin_dirs(app: &Path) -> Vec<(String, PathBuf)> {
    std::fs::read_dir(app.join("skins"))
        .map(|rd| {
            rd.flatten()
                .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
                .collect()
        })
        .unwrap_or_default()
}

/// Every file of a page's build: its path below it (`/`-separated) and its size.
#[inline(never)]
pub(crate) fn app_files(app: &Path) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    let mut todo = vec![(app.to_path_buf(), String::new())];
    while let Some((dir, rel)) = todo.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let r = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            let p = e.path();
            if p.is_dir() {
                todo.push((p, r));
            } else {
                out.push((r, e.metadata().map(|m| m.len()).unwrap_or(0)));
            }
        }
    }
    out
}

/// The emulator's portable zip's `README.txt`.
fn app_readme(version: &str) -> String {
    format!(
        "ngfxe {version} -- the desktop app, portable\r\n\
         ================================================\r\n\
         \r\n\
         ngfxe is an open-source emulator of Nokia DCT-4 (and beyond) phones, Symbian included. This is its\r\n\
         desktop app: the web app's interface in Windows' web view (Microsoft Edge WebView2) over the emulator's\r\n\
         native core.\r\n\
         \r\n\
         Run ngfxe-desktop.exe from this folder. It needs only the WebView2 runtime, which Windows 10 and 11\r\n\
         include (if it is missing: https://developer.microsoft.com/microsoft-edge/webview2/).\r\n\
         \r\n\
         Firmware\r\n\
         --------\r\n\
         No firmware is included in the repository. You provide your own: Nokia's Phoenix data package installers\r\n\
         (.exe), opened but never run or installed, or the unpacked firmware files. A registry can also offer\r\n\
         pre-built flash images (below).\r\n\
         \r\n\
         Where it keeps its data\r\n\
         -----------------------\r\n\
         This copy is portable (portable.txt says so): everything it writes (your phones, flash images, settings,\r\n\
         skins, the web view profile) is kept in data\\ here, nothing in your user folders. Move or copy the whole\r\n\
         folder and your phones go with it.\r\n\
         \r\n\
         To keep its data in your user folders instead (%LOCALAPPDATA%\\ngfxe for the phones, %APPDATA%\\ngfxe for\r\n\
         the settings, as an installed copy does), choose it on Home (the storage line at the bottom), or change the\r\n\
         last line of portable.txt to \"data = user\". It takes effect at the next start. If it cannot write its\r\n\
         folder (Program Files, a read-only drive), it says so at start and offers the user folders.\r\n\
         --data DIR keeps everything in another folder.\r\n\
         \r\n\
         Updates\r\n\
         -------\r\n\
         It checks GitHub for a newer version at start and once a day, sending only its name and version (Update\r\n\
         check in the Settings menu turns this off). Update downloads and verifies a newer version and installs it\r\n\
         at the next restart; data\\ and portable.txt are kept.\r\n\
         \r\n\
         PC tools\r\n\
         --------\r\n\
         ngfxe.exe is the command line: ngfxe --help lists its commands. Programs such as gnokii and Gammu talk to a\r\n\
         phone over the port you turn on in its configuration, under PC tools.\r\n\
         \r\n\
         To use PC tools with a phone at app.ngfxe.com, open a terminal in this folder (right-click in it and choose\r\n\
         Open in Terminal), run\r\n\
         \r\n\
         \x20   .\\ngfxe bridge\r\n\
         \r\n\
         and leave the window open. The browser asks whether the site may reach other apps on this device: choose\r\n\
         Allow. The guide: https://github.com/defteame/ngfxe/blob/main/docs/guide/running-ngfxe.md#pc-tools\r\n\
         \r\n\
         The registries\r\n\
         --------------\r\n\
         ngfxe's registry offers pre-built flash images. It is off, and never contacted, until you turn it on: with\r\n\
         Enable in the banner on a phone's model page, or under Registries... in the Settings menu, which also adds,\r\n\
         moves and removes other registries. Flash images are downloaded only when you ask.\r\n\
         \r\n\
         Command line: ngfxe-desktop [IMAGE] [--data DIR | --portable] [--keymap FILE] [--window N]\r\n\
         [--look photo|drawn] [--skin ID] [--views V,...]\r\n\
         \r\n\
         The built-in sounds (the FM radio's stations, a call's far end, the microphone sample) are in sounds\\\r\n\
         beside the program: keep the folder with it. Each piece keeps its own licence, credited in\r\n\
         SOUNDS-CREDITS.txt.\r\n\
         \r\n\
         The firmware studio, which shows what is inside firmware packages, is a separate download\r\n\
         (ngfxe-fw-studio-windows-x64-portable.zip).\r\n\
         \r\n\
         Licence: MPL-2.0 (LICENSE.txt). NOTICE.txt and THIRD-PARTY-NOTICES.txt list what it contains.\r\n"
    )
}

/// The studio's portable zip's `README.txt`.
fn studio_readme(version: &str) -> String {
    format!(
        "ngfxe-fw-studio {version} -- the firmware studio, portable\r\n\
         =========================================================\r\n\
         \r\n\
         ngfxe-fw-studio is ngfxe's firmware studio. It opens firmware packages (Nokia's installers, their packages\r\n\
         and containers, DCT-4 dies) and shows what is inside them, read in place and never sent anywhere. It runs\r\n\
         no phone: the emulator is the desktop app (ngfxe-windows-x64-portable.zip) or the web app.\r\n\
         \r\n\
         Run ngfxe-fw-studio.exe from this folder. It needs only the WebView2 runtime, which Windows 10 and 11\r\n\
         include (if it is missing: https://developer.microsoft.com/microsoft-edge/webview2/).\r\n\
         \r\n\
         No firmware is included. You provide your own: Nokia's Phoenix data package installers (.exe), opened\r\n\
         but never run or installed, or the unpacked firmware files. Open them with File, or drop them on the\r\n\
         window.\r\n\
         \r\n\
         Where it keeps its data\r\n\
         -----------------------\r\n\
         This copy is portable (portable.txt says so): its recent files, window settings and web view profile are\r\n\
         kept in data\\ here, nothing in your user folders. To keep them in your user folders instead\r\n\
         (%APPDATA%\\ngfxe\\studio, as an installed copy does), change the last line of portable.txt to\r\n\
         \"data = user\". It takes effect at the next start. --data DIR keeps them in another folder.\r\n\
         \r\n\
         Updates\r\n\
         -------\r\n\
         It checks GitHub for a newer version at start and once a day, sending only its name and version (Update\r\n\
         check in the Settings menu turns this off). Update downloads and verifies a newer version and installs it\r\n\
         at the next restart; data\\ and portable.txt are kept.\r\n\
         \r\n\
         Command line: ngfxe-fw-studio [PATH[#NODE]...] [--tab details|hex|die] [--data DIR] [--allow-git-tree]\r\n\
         \r\n\
         Licence: MPL-2.0 (LICENSE.txt). NOTICE.txt and THIRD-PARTY-NOTICES.txt list what it contains.\r\n"
    )
}

/// The npm packages a web app ships, and the workspace's own packages it is built from. The first: the lock's paths of
/// every package `workspace` depends on (`dependencies`, `optionalDependencies`, `peerDependencies`; never development
/// ones), transitively, each name resolved as Node resolves it, workspace links followed (`@ngfxe/core`'s dependencies
/// count) and themselves left out. The second: the workspace packages the walk followed, whose code the page carries.
fn npm_walk(lock: &Value, workspace: &str) -> (Vec<String>, Vec<String>) {
    let Some(pk) = lock["packages"].as_object() else {
        return (Vec::new(), Vec::new());
    };
    let parent = |base: &str| -> Option<String> {
        if base.is_empty() {
            return None;
        }
        if let Some(i) = base.rfind("/node_modules/") {
            return Some(base[..i].to_owned());
        }
        if base.starts_with("node_modules/") {
            return Some(String::new());
        }
        Some(base.rfind('/').map_or_else(String::new, |i| base[..i].to_owned()))
    };
    let resolve = |from: &str, name: &str| -> Option<String> {
        let mut base = Some(from.to_owned());
        while let Some(b) = base {
            let at = if b.is_empty() {
                format!("node_modules/{name}")
            } else {
                format!("{b}/node_modules/{name}")
            };
            if pk.contains_key(&at) {
                return Some(at);
            }
            base = parent(&b);
        }
        None
    };
    let mut seen = BTreeSet::new();
    let mut todo = vec![workspace.to_owned()];
    while let Some(path) = todo.pop() {
        if !seen.insert(path.clone()) {
            continue;
        }
        let Some(p) = pk.get(&path) else { continue };
        if p["link"] == true {
            if let Some(to) = p["resolved"].as_str() {
                todo.push(to.to_owned());
            }
            continue;
        }
        for kind in ["dependencies", "optionalDependencies", "peerDependencies"] {
            for name in p[kind].as_object().into_iter().flat_map(|m| m.keys()) {
                if let Some(at) = resolve(&path, name) {
                    todo.push(at);
                }
            }
        }
    }
    let (shipped, own): (Vec<String>, Vec<String>) = seen
        .into_iter()
        .filter(|p| pk.get(p).is_some_and(|x| x["link"] != true))
        .partition(|p| p.contains("node_modules/"));
    (shipped, own)
}

/// The third-party notices of what `program` carries (its zip's `THIRD-PARTY-NOTICES.txt`): its Rust half from
/// [`crate::ship::notices`] — the crates it links on Windows (normal edges, no procedural macro), the code of other projects
/// inside ngfxe's own crates with the notices their licences ask a binary to carry, an MPL-2.0 crate's source, what the
/// toolchain links in (the Rust standard library, the WebView2 SDK's loader) — then the npm packages its page ships
/// ([`npm_walk`]: the page's WebAssembly is not embedded, so no module's crates), each with its licence files' texts,
/// each text once; a package whose folder holds none takes its row of `repo-policy.toml [notices] npm`; what the web
/// build writes into the page's scripts though no dependency names it (Vite's module-preload helper, Rolldown's runtime
/// helpers: [`crate::ship::notices::BUILD_WRITES`]); and the code of other projects in ngfxe's own npm packages the
/// page is built from, each file with its notice — one without fails the build (the pages' own notices are made alike:
/// `@ngfxe/ui-kit`'s `build/notices.ts`).
fn third_party_notices(root: &Path, program: Program) -> Result<String> {
    let carried: Vec<_> = [Some(program.package), program.cli.map(|(package, _)| package)]
        .into_iter()
        .flatten()
        .map(|p| crate::ship::notices::LinkTarget::new(p, "x86_64-pc-windows-msvc", &["--features", program.features]))
        .collect();
    let heading = match program.cli {
        Some((_, bin)) => format!("{} and {}", program.exe(), crate::util::tools::exe(bin)),
        None => program.exe(),
    };
    let rust = crate::ship::notices::render(root, &heading, &carried)?;
    let lock: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join(crate::ship::npm::LOCK)).context("cannot read the npm lock")?,
    )
    .context("the npm lock's JSON")?;
    let lpk = lock["packages"].as_object().context("the npm lock's packages")?;
    if !lpk.contains_key(program.web) {
        bail!("desktop: the npm lock has no workspace {}", program.web);
    }
    // what the page ships: its workspace's dependencies, transitively, and the workspace's own packages it reaches
    let (shipped, own) = npm_walk(&lock, program.web);
    let npm: Vec<(String, &Value)> = shipped
        .into_iter()
        .filter_map(|path| lpk.get(&path).map(|p| (path, p)))
        .collect();
    let mut written: Vec<(String, &Value, &str, Option<&str>)> = Vec::new();
    for (name, what, also) in crate::ship::notices::BUILD_WRITES {
        let path = format!("node_modules/{name}");
        let Some(p) = lpk.get(&path) else {
            bail!("desktop: the npm lock has no {name}, whose code the web build writes into the page");
        };
        written.push((path, p, what, also));
    }
    let mut code = Vec::new();
    for dir in &own {
        code.extend(crate::ship::notices::npm_other_code(root, dir)?);
    }
    let bare: Vec<String> = code
        .iter()
        .filter(|(_, _, notice)| notice.is_none())
        .map(|(path, expr, _)| format!("{path} ({expr})"))
        .collect();
    if !bare.is_empty() {
        bail!(
            "{}: keeps no notice — a fenced `text` block naming the copyright, as the other project's licence asks",
            bare.join(", ")
        );
    }
    let mut texts = crate::ship::notices::Texts::new('N');
    let mut listed = |path: &str, p: &Value, why: &str, also: Option<&str>| -> Result<String> {
        let name = crate::ship::npm::package_of(path);
        let files = crate::ship::notices::licence_files(&root.join(path), also);
        let mut s = format!(
            "- {name} {} -- {}{why}\n",
            p["version"].as_str().unwrap_or(""),
            p["license"].as_str().unwrap_or("(see its licence file)")
        );
        if files.is_empty() {
            let (licence, text, read) = crate::ship::notices::npm_record(root, name)?;
            s.push_str(&format!(
                "  no licence file in its package: {licence} {}{read}\n",
                texts.number(&text)
            ));
        } else {
            let refs: Vec<String> = files.iter().map(|(f, b)| format!("{f} {}", texts.number(b))).collect();
            s.push_str(&format!("  {}\n", refs.join(", ")));
        }
        Ok(s)
    };
    let head = format!("{}: the npm packages its page ships ({})", program.exe(), npm.len());
    let mut s = format!("{head}\n{}\n\n", "=".repeat(head.chars().count()));
    for (path, p) in &npm {
        s.push_str(&listed(path, p, "", None)?);
    }
    s.push_str(&crate::ship::notices::heading(&format!(
        "Written into the page by its build ({})",
        written.len()
    )));
    s.push('\n');
    for (path, p, what, also) in &written {
        s.push_str(&listed(path, p, &format!(": {what}, in the page's scripts"), *also)?);
    }
    s.push_str(&crate::ship::notices::heading(&format!(
        "Code of other projects in ngfxe's own packages ({})",
        code.len()
    )));
    s.push('\n');
    if code.is_empty() {
        s.push_str("(none)\n");
    }
    for (path, expr, notice) in &code {
        let notice = notice.as_deref().unwrap_or_default();
        s.push_str(&format!("- {path} ({expr}): its notice {}\n", texts.number(notice)));
    }
    s.push_str("\nThe licence texts and notices\n-----------------------------\n");
    s.push_str(&texts.render());
    Ok(format!("{rust}\n\n{s}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    #[test]
    fn the_app_is_built_with_every_family_the_browser_has_a_machine_module_of() {
        let mut modules: Vec<String> = crate::ship::web::modules::MODULES
            .iter()
            .filter_map(|m| m.module.out_name.strip_prefix("ngfxe_web_machine_"))
            .map(|m| m.replace('_', "-"))
            .filter(|f| !ngfxe_catalogue::held::UNRELEASED.contains(&f.as_str()))
            .collect();
        modules.sort_unstable();
        let mut built: Vec<&str> = FAMILIES.split(',').collect();
        built.sort_unstable();
        assert!(!modules.is_empty());
        assert_eq!(built, modules, "both list the same phones");
    }

    #[test]
    fn each_portable_zip_holds_its_program_alone() {
        let sounds = vec![
            ("CREDITS.md".to_owned(), b"credits".to_vec()),
            ("sounds.yaml".to_owned(), b"schema: 1\n".to_vec()),
            ("radio/a.opus".to_owned(), b"a".to_vec()),
        ];
        let exe = crate::util::tools::exe;
        let names = |p: Program| -> Vec<String> {
            let exes = [Some(p.exe()), p.cli.map(|(_, bin)| exe(bin))];
            let exes = exes.into_iter().flatten().map(|n| (n, b"MZ".to_vec())).collect();
            portable_entries(p, exes, "1.2.3", b"L", b"N", "T", &sounds)
                .into_iter()
                .map(|(n, _)| n)
                .collect()
        };
        assert_eq!(
            names(APP),
            [
                format!("ngfxe/{}", exe("ngfxe-desktop")),
                format!("ngfxe/{}", exe("ngfxe")),
                "ngfxe/portable.txt".to_owned(),
                "ngfxe/README.txt".to_owned(),
                "ngfxe/LICENSE.txt".to_owned(),
                "ngfxe/NOTICE.txt".to_owned(),
                "ngfxe/THIRD-PARTY-NOTICES.txt".to_owned(),
                "ngfxe/SOUNDS-CREDITS.txt".to_owned(),
                "ngfxe/sounds/CREDITS.md".to_owned(),
                "ngfxe/sounds/sounds.yaml".to_owned(),
                "ngfxe/sounds/radio/a.opus".to_owned(),
            ]
        );
        assert_eq!(
            names(STUDIO),
            [
                format!("ngfxe-fw-studio/{}", exe("ngfxe-fw-studio")),
                "ngfxe-fw-studio/portable.txt".to_owned(),
                "ngfxe-fw-studio/README.txt".to_owned(),
                "ngfxe-fw-studio/LICENSE.txt".to_owned(),
                "ngfxe-fw-studio/NOTICE.txt".to_owned(),
                "ngfxe-fw-studio/THIRD-PARTY-NOTICES.txt".to_owned(),
            ],
            "the studio's zip: no sounds, no emulator"
        );
        // the marker makes each a portable copy, its data beside it
        let marker = portable_entries(STUDIO, Vec::new(), "1.2.3", b"", b"", "", &sounds)
            .into_iter()
            .find(|(n, _)| n.ends_with("portable.txt"))
            .unwrap()
            .1;
        assert_eq!(
            ngfxe_host::portable::setting(&String::from_utf8(marker).unwrap()),
            ngfxe_host::portable::Keep::Beside
        );
        // the names never change; the version is the READMEs'
        assert_eq!(APP.portable_zip(), "ngfxe-windows-x64-portable.zip");
        assert_eq!(STUDIO.portable_zip(), "ngfxe-fw-studio-windows-x64-portable.zip");
        assert_eq!(APP.setup(), "ngfxe-windows-x64-setup.exe");
        assert_eq!(STUDIO.setup(), "ngfxe-fw-studio-windows-x64-setup.exe");
        assert!(app_readme("1.2.3").contains("\n    .\\ngfxe bridge\r\n"));
        assert!(app_readme("1.2.3").contains("ngfxe 1.2.3") && app_readme("1.2.3").contains("data\\"));
        assert!(studio_readme("1.2.3").contains("firmware studio") && !studio_readme("1.2.3").contains("sounds\\"));
    }

    #[test]
    fn a_web_apps_npm_packages_are_its_dependencies_alone() {
        let lock: Value = serde_json::json!({ "packages": {
            "": { "name": "root", "devDependencies": { "vite": "1" } },
            "apps/app": { "dependencies": { "react": "1", "@ngfxe/core": "0" }, "devDependencies": { "vitest": "1" } },
            "apps/studio": { "dependencies": { "react": "1" } },
            "libs/core": { "dependencies": { "zustand": "1" } },
            "node_modules/@ngfxe/core": { "link": true, "resolved": "libs/core" },
            "node_modules/react": { "version": "1", "dependencies": { "scheduler": "1" } },
            "node_modules/react/node_modules/scheduler": { "version": "2" },
            "node_modules/scheduler": { "version": "1" },
            "node_modules/zustand": { "version": "1", "peerDependencies": { "absent": "1" } },
            "node_modules/vite": { "version": "1", "dev": true },
            "node_modules/vitest": { "version": "1", "dev": true },
            "node_modules/unrelated": { "version": "1" },
        }});
        assert_eq!(
            npm_walk(&lock, "apps/app").0,
            [
                "node_modules/react",
                "node_modules/react/node_modules/scheduler",
                "node_modules/zustand"
            ],
            "the nearest copy resolved, a link followed and left out, no development package, nothing unrelated"
        );
        assert_eq!(
            npm_walk(&lock, "apps/studio").0,
            ["node_modules/react", "node_modules/react/node_modules/scheduler"]
        );
        // the workspace's own packages the walk followed: the page's, and the one its link reaches (their code the
        // page's: other projects' in it listed with its notice)
        assert_eq!(npm_walk(&lock, "apps/app").1, ["apps/app", "libs/core"]);
        assert_eq!(npm_walk(&lock, "apps/studio").1, ["apps/studio"]);
    }

    #[test]
    fn a_program_without_its_page_is_refused() {
        let scratch = TempDir::new("xtask-desktop-embedded").unwrap();
        let d = scratch.path();
        let site = d.join("studio");
        std::fs::create_dir_all(site.join("assets")).unwrap();
        std::fs::create_dir_all(site.join(".vite")).unwrap();
        let html = "<!doctype html><script type=\"module\" src=\"./assets/index-AbC.js\"></script>\
                    <link rel=\"stylesheet\" href=\"./assets/index-x.css\"><link rel=\"icon\" href=\"./favicon.svg\">\
                    <a href=\"https://example.org/x\">x</a>";
        std::fs::write(site.join("index.html"), html).unwrap();
        std::fs::write(
            site.join("assets/index-AbC.js"),
            "console.log('the studio, a script of its own');",
        )
        .unwrap();
        std::fs::write(site.join("assets/index-x.css"), "body { color: red }").unwrap();
        std::fs::write(site.join("favicon.svg"), "<svg/>").unwrap();
        std::fs::write(site.join("assets/core_bg.wasm"), b"\0asm").unwrap();
        std::fs::write(site.join(".vite/manifest.json"), "{}").unwrap();
        assert_eq!(
            page_refs(html),
            ["assets/index-AbC.js", "assets/index-x.css", "favicon.svg"]
        );
        let files: Vec<String> = embedded_files(STUDIO, &site).into_iter().map(|(r, _)| r).collect();
        assert_eq!(
            files,
            ["assets/index-AbC.js", "assets/index-x.css", "favicon.svg", "index.html"],
            "no WebAssembly, nothing hidden"
        );
        // a program carrying every file: taken
        let mut exe = b"MZ program".to_vec();
        for f in &files {
            exe.extend(std::fs::read(site.join(f)).unwrap());
            exe.extend(b"\0\0\0\0");
        }
        std::fs::write(d.join("good.exe"), &exe).unwrap();
        check_embedded(d, STUDIO, &d.join("good.exe"), &site).unwrap();
        // a program with no page in it (an empty table): refused, naming what it lacks
        std::fs::write(d.join("empty.exe"), b"MZ This build has no studio page").unwrap();
        let e = check_embedded(d, STUDIO, &d.join("empty.exe"), &site)
            .unwrap_err()
            .to_string();
        assert!(
            e.contains("does not carry its page") && e.contains("index.html") && e.contains("index-AbC.js"),
            "{e}"
        );
        // a build whose page loads a file the build lacks: refused too
        std::fs::remove_file(site.join("assets/index-x.css")).unwrap();
        let e = check_embedded(d, STUDIO, &d.join("good.exe"), &site)
            .unwrap_err()
            .to_string();
        assert!(e.contains("index-x.css (the page loads it"), "{e}");
    }

    #[test]
    fn bytes_are_found_whole_and_only_whole() {
        let hay = b"0123456789abcdefghij".repeat(20);
        assert!(contains(&hay, b"789abc"));
        assert!(contains(&hay, &hay[3..150]));
        assert!(!contains(&hay, b"789abX"));
        let mut long = hay[10..200].to_vec();
        long[5] = b'!';
        assert!(!contains(&hay, &long), "an anchor found, the whole not");
        assert!(contains(&hay, b""));
        assert!(contains(&[0xFF, 0x00, 0x80, 0x5C], &[0x00, 0x80, 0x5C]), "any byte");
    }
}
