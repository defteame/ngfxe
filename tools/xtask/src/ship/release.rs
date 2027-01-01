// SPDX-License-Identifier: MPL-2.0

//! `release …`: **the product's one version**, computed here and nowhere else — a workflow never types one.
//!
//! - **A release** is the maintainer's tag `vX.Y.Z` (plain SemVer: no pre-release, no build metadata, no leading
//!   zero), its version `X.Y.Z`: `release version` on a tag's run (`GITHUB_REF` `refs/tags/vX.Y.Z`, or `--tag`), the
//!   tag pointing at the checked-out commit.
//! - **A build of main** is `A.B.(C+1)-dev.N`: `A.B.C` the highest release tag of the repository (none: `0.0.0`), `N`
//!   the count of commits of the checked-out history. Main is linear, so `N` grows with every push and a newer build
//!   sorts above an older one; the next patch's pre-release sorts above every release made so far, so dev's rule
//!   (`>=0.0.0-0`, the newest build) takes a build after a release, and prod's (`>=0.0.0`, the newest release) never
//!   takes a build. The highest tag, not the newest reachable one: a release made later of an older commit (a fixed
//!   release) is never above main's builds. A shallow clone counts wrong, and is refused.
//! - `release previous --version V`: the release tag just below `V` (by SemVer), the one a release compares with;
//!   nothing when `V` is the first.
//! - `release notes --version V [--previous vP] [--built LIST] [--kept LIST]`: the GitHub Release's notes, written for
//!   the person who downloads: what ngfxe is, the files attached and what each is ([`downloads`] and the Android app's,
//!   which every release builds anew), whether the desktop programs are new in this release or the previous release's
//!   files attached again, and the changes since the previous release (a compare link, where `GITHUB_REPOSITORY` names
//!   the repository). The hosted services (the site, the app, the gateway) are deployed by the same run but are not the
//!   release's files, so the notes leave them out; LIST names the deployables as the workflow's plan does, and only
//!   `desktop` changes the words.
//! - `release downloads`: the desktop files a release attaches ([`downloads`]), a name a line — the release workflow's
//!   list of what its desktop job uploads, what the release attaches, and what a release whose desktop programs are
//!   unchanged attaches again from the previous one (or, where the previous one lacks a name, builds anew).
//! - `release files`: every file a release has ([`files`]), a name a line: what the workflow looks for before it makes the
//!   Release, and once more on GitHub before it publishes it (`deploy/release/complete.mjs`).
//!
//! - `release answers --site URL`: how the app hosted at URL answers for its WebAssembly modules: each content-encoded
//!   or with a length ([`crate::ship::answers`]: why, and what a failure means). Run by hand when a release is checked
//!   on its host.
//!
//! - `release images --zip FILE | --version V`: every flash image of ngfxe's public registry listed and downloaded by a
//!   release's own `ngfxe.exe` and desktop app ([`images`]). Run by hand before a tag and again on what it attaches.
//!
//! - `release update-manifest --version V --dir DIR`: the release's update manifest (`ngfxe-update.json`,
//!   `ngfxe.update/1`: the version, each desktop file's name, size and SHA-256, the files [`downloads`] names as DIR
//!   holds them) and its signature beside it (`.sig`), signed with the key `NGFXE_REGISTRY_KEY` holds (the release
//!   workflow's secret, never a flag, never printed): what the desktop programs check an update against.
//!
//! - `release note-fixed ISSUE... [--go]` ([`fixed`]) and `release close --version V [--go]` ([`mod@close`]): the
//!   issues of what is finished, and of what is released, on GitHub (`docs/guide/releasing.md#after-the-release`). Run
//!   by hand, never by a workflow; each shows what it would do and writes only with `--go`.
//!
//! The publish step's guard (`deploy/publish/guard.mjs`) holds what is pushed to this: a version without a pre-release
//! only from the release workflow's run of its own tag, a pre-release never from a tag's run.

mod close;
mod facts;
mod fixed;
mod hub;
mod images;

use std::path::Path;

use anyhow::{Context, Result, bail};
use ngfxe_update::Version;

use crate::util::args::{has, value};
use crate::util::process::run_capture;

const USAGE: &str = "usage: cargo xtask release version [--tag vX.Y.Z] | release previous --version V | release notes \
                     --version V [--previous vP] [--built LIST] [--kept LIST] | release downloads | release files | release \
                     update-manifest --version V --dir DIR | release answers --site URL | release images \
                     (--zip FILE|--version V) | release note-fixed ISSUE... [--go] | release close --version V [--go]";

/// `text` as a version with no build metadata (an OCI tag cannot carry `+`); `None` when it is not one.
pub(crate) fn plain(text: &str) -> Option<Version> {
    if text.contains('+') {
        return None;
    }
    Version::parse(text)
}

/// The Android app's version code for `version`'s three numbers and `build`, the number of the build within them: 1 to
/// 49 for early builds, 90 for the release. Android refuses to install a lower code over a higher one, so it only ever
/// grows: a release's repair is the next version. `None` for a number that has no place in it.
pub(crate) fn android_code(version: &Version, build: u32) -> Option<u32> {
    let [x, y, z] = version.core();
    let small = |n: u64| u32::try_from(n).ok().filter(|n| *n < 1000);
    // the most Android takes is 2,100,000,000
    let x = u32::try_from(x).ok().filter(|x| *x <= 20)?;
    if !(matches!(build, 1..=49) || build == ANDROID_RELEASE) {
        return None;
    }
    Some((x * 1_000_000 + small(y)? * 1_000 + small(z)?) * 100 + build)
}

/// [`android_code`]'s `build` for a release.
pub(crate) const ANDROID_RELEASE: u32 = 90;

/// The Android app's file in a release. The installed apps look for it by this name, so it never changes.
pub(crate) const ANDROID_FILE: &str = "ngfxe-android.apk";

/// The release tag `vX.Y.Z` as a version (`Version::of_tag`'s, with no build metadata and no pre-release); `None` for
/// any other name.
pub(crate) fn release_tag(tag: &str) -> Option<Version> {
    if tag.contains('+') {
        return None;
    }
    Version::of_tag(tag).filter(Version::is_release)
}

/// The build of main after the highest release `highest` (none: `0.0.0`), the history's `count` commits.
pub(crate) fn dev(highest: Option<&Version>, count: u64) -> Version {
    let [a, b, c] = highest.map_or([0, 0, 0], Version::core);
    Version::parse(&format!("{a}.{b}.{}-dev.{count}", c + 1)).expect("three numbers and `dev.N` are a version")
}

/// The repository's release tags, as versions, lowest first.
pub(crate) fn releases(root: &Path) -> Result<Vec<Version>> {
    let text = run_capture(root, "git", &["tag", "--list", "v*"])?;
    let mut v: Vec<Version> = text.lines().filter_map(|t| release_tag(t.trim())).collect();
    v.sort();
    v.dedup();
    Ok(v)
}

/// The release just below `v`, of `releases`.
pub(crate) fn previous<'a>(releases: &'a [Version], v: &Version) -> Option<&'a Version> {
    releases.iter().filter(|r| *r < v).max()
}

/// The tag a run is of: `--tag`, else `GITHUB_REF`'s `refs/tags/…`.
fn tag_of_run(given: Option<&str>) -> Option<String> {
    given.map(str::to_owned).or_else(|| {
        std::env::var("GITHUB_REF")
            .ok()
            .and_then(|r| r.strip_prefix("refs/tags/").map(str::to_owned))
    })
}

/// This checkout's version.
pub(crate) fn version(root: &Path, tag: Option<&str>) -> Result<Version> {
    if let Some(tag) = tag_of_run(tag) {
        let v = release_tag(&tag)
            .with_context(|| format!("the tag {tag:?} is no release's: vX.Y.Z, plain SemVer, no leading zero"))?;
        let at = run_capture(root, "git", &["rev-parse", &format!("refs/tags/{tag}^{{commit}}")])?;
        let head = run_capture(root, "git", &["rev-parse", "HEAD"])?;
        if at.trim() != head.trim() {
            bail!("the tag {tag} is not the checked-out commit: its version is not this tree's");
        }
        return Ok(v);
    }
    if run_capture(root, "git", &["rev-parse", "--is-shallow-repository"])?.trim() == "true" {
        bail!("a shallow clone counts its commits wrong: check the history out whole (fetch-depth: 0, with its tags)");
    }
    let count: u64 = run_capture(root, "git", &["rev-list", "--count", "HEAD"])?
        .trim()
        .parse()
        .context("git rev-list --count")?;
    let releases = releases(root)?;
    Ok(dev(releases.last(), count))
}

/// The desktop files a release attaches, each with what it is, their names the same in every release: each program's
/// portable zip, and its installer where `installers` (the release's switch, `crate::ship::desktop::INSTALLERS`) says.
pub(crate) fn downloads_of(installers: bool) -> Vec<(String, &'static str)> {
    use crate::ship::desktop::{APP, STUDIO};
    let mut v = Vec::new();
    if installers {
        v.push((APP.setup(), "the desktop app for Windows (64-bit): its installer"));
    }
    v.push((
        APP.portable_zip(),
        "the desktop app for Windows (64-bit), portable: unzip it and run ngfxe-desktop.exe; its data stays in \
         that folder",
    ));
    if installers {
        v.push((
            STUDIO.setup(),
            "the firmware studio for Windows (64-bit), a tool for firmware packages: its installer",
        ));
    }
    v.push((
        STUDIO.portable_zip(),
        "the firmware studio for Windows (64-bit), portable: shows what is inside firmware packages (it runs no \
         phone); unzip it and run ngfxe-fw-studio.exe",
    ));
    v
}

/// The desktop files this release attaches ([`downloads_of`] at the release's switch).
pub(crate) fn downloads() -> Vec<(String, &'static str)> {
    downloads_of(crate::ship::desktop::INSTALLERS)
}

/// Every file a release has: the desktop files, the Android app, and the desktop files' update manifest with its
/// signature.
pub(crate) fn files() -> Vec<String> {
    let manifest = ngfxe_update::manifest::NAME;
    let more = [
        ANDROID_FILE.to_owned(),
        manifest.to_owned(),
        format!("{manifest}{}", ngfxe_signing::SUFFIX),
    ];
    downloads().into_iter().map(|(f, _)| f).chain(more).collect()
}

/// The release's notes, its files [`downloads`] and the Android app's. `repository` is `owner/name`, for the compare link.
pub(crate) fn notes(
    v: &Version,
    previous: Option<&str>,
    built: &[&str],
    kept: &[&str],
    repository: Option<&str>,
) -> String {
    notes_of(v, previous, built, kept, repository, &downloads())
}

/// The release's notes over the desktop files `files`.
fn notes_of(
    v: &Version,
    previous: Option<&str>,
    built: &[&str],
    kept: &[&str],
    repository: Option<&str>,
    files: &[(String, &str)],
) -> String {
    let mut out = format!("ngfxe {v}\n\n");
    out.push_str(
        "ngfxe is an open-source emulator of Nokia DCT-4 (and beyond) phones, Symbian included. It runs each phone's \
         own firmware in your browser, on your desktop or on your Android device. The DSP is emulated in full (LLE): the phone's own DSP code \
         runs on ngfxe's own emulation of the Lead3 DSP. Calls, text and multimedia messages, push-to-talk and the \
         internet go over an emulated radio link to an emulated operator network.\n\n\
         Use it in your browser at [ngfxe.com](https://ngfxe.com), or download the app for Windows or Android below. No firmware is \
         included in the repository. You provide your own: Nokia's Phoenix data package installers (.exe), opened \
         but never run or installed, or the unpacked firmware files.\n\n",
    );
    out.push_str("## Downloads\n\n| File | What it is |\n|---|---|\n");
    for (file, what) in files {
        out.push_str(&format!("| `{file}` | {what} |\n"));
    }
    out.push_str(&format!(
        "| `{ANDROID_FILE}` | the Android app, for Android 10 or later on 64-bit ARM: download it on the device and open \
         it |\n"
    ));
    out.push_str(
        "\nThe Windows programs are not signed, so Windows may warn before their first run. GitHub shows each file's \
         SHA-256 beside it.\n",
    );
    match (previous, kept.contains(&"desktop"), built.contains(&"desktop")) {
        (Some(p), true, _) => out.push_str(&format!(
            "\nThe desktop programs are unchanged since {p}: the same files, attached again.\n"
        )),
        (Some(p), false, true) => out.push_str(&format!("\nThe desktop programs are new since {p}.\n")),
        _ => {}
    }
    match (previous, repository) {
        (Some(p), Some(r)) => out.push_str(&format!(
            "\n## Changes\n\nEverything since {p}: https://github.com/{r}/compare/{p}...v{v}\n"
        )),
        (None, _) => out.push_str("\nThe first release.\n"),
        (Some(_), None) => {}
    }
    out
}

/// `cargo xtask release …`.
/// The update manifest of release `version` over the desktop files in `dir` ([`downloads`]), signed with `seed`: the
/// manifest's text and its signature file's.
pub(crate) fn signed_update_manifest(
    version: &str,
    dir: &Path,
    seed: &ngfxe_signing::Seed,
) -> Result<(String, String)> {
    let v = Version::parse(version).with_context(|| format!("--version {version}: no version"))?;
    let mut files = Vec::new();
    for (name, _) in downloads() {
        let path = dir.join(&name);
        let bytes = std::fs::read(&path).with_context(|| format!("{}: a release's file", path.display()))?;
        files.push(ngfxe_update::manifest::File {
            name,
            size: bytes.len() as u64,
            sha256: ngfxe_digest::sha256_hex(&bytes).to_string(),
        });
    }
    let text = ngfxe_update::manifest::Manifest::new(&v, files).to_json();
    let sig = seed.sign(text.as_bytes()).to_json();
    Ok((text, sig))
}

/// `release update-manifest`.
fn update_manifest(version: &str, dir: &Path) -> Result<bool> {
    let Some(key) = std::env::var(crate::ship::registry::SECRET)
        .ok()
        .map(|k| k.trim().to_owned())
        .filter(|k| !k.is_empty())
    else {
        bail!(
            "release update-manifest: {} is not set (the release's update manifest is signed by the release workflow: \
             ngfxe's key is filed in its environment by its hosting, a fork's set up by \
             `cargo xtask registry keys --repo ACCOUNT/NAME`)",
            crate::ship::registry::SECRET
        );
    };
    let seed = ngfxe_signing::Seed::parse(&key)
        .map_err(|_| anyhow::anyhow!("release update-manifest: {}: not a key", crate::ship::registry::SECRET))?;
    let (text, sig) = signed_update_manifest(version, dir, &seed)?;
    drop(seed);
    let name = ngfxe_update::manifest::NAME;
    std::fs::write(dir.join(name), &text).with_context(|| format!("{}", dir.join(name).display()))?;
    let sig_name = format!("{name}{}", ngfxe_signing::SUFFIX);
    std::fs::write(dir.join(&sig_name), &sig).with_context(|| format!("{}", dir.join(&sig_name).display()))?;
    println!(
        "release update-manifest: {name} ({} file(s), {version}) and {sig_name}, signed",
        downloads().len()
    );
    Ok(true)
}

/// What a run without `--go` ends with.
const DRY: &str = "nothing was written: --go writes it";

/// Why `what` stopped, said with the way on; the command's exit code is 1.
fn stopped(what: &str, e: &anyhow::Error, go: bool) -> bool {
    println!("{what}: stopped: {e:#}");
    if go {
        println!("{what}: run it again once that is mended: it reads what is done, and does the rest");
    }
    false
}

/// `release close`.
fn close(root: &Path, v: &Version, go: bool) -> Result<bool> {
    const WHAT: &str = "release close";
    let slug = facts::slug(root)?;
    let mut hub = hub::Gh;
    let mut gh = hub::Github::new(&mut hub, &slug);
    let mut run = || -> Result<()> {
        let release = close::published(&mut gh, &v.to_string())?;
        let facts = facts::Facts::of(root, v)?;
        let plan = close::plan(&mut gh, &facts, release)?;
        for l in plan.said(&facts) {
            println!("{l}");
        }
        if go {
            close::carry_out(&mut gh, &facts, &plan, &mut |l| println!("{WHAT}: {l}"))?;
        }
        println!("{WHAT}: {}", if go { "done" } else { DRY });
        Ok(())
    };
    Ok(match run() {
        Ok(()) => true,
        Err(e) => stopped(WHAT, &e, go),
    })
}

/// `release note-fixed`: the phones judged as main has them, where the work is.
fn note_fixed(root: &Path, issues: &[u64], go: bool) -> Result<bool> {
    const WHAT: &str = "release note-fixed";
    let slug = facts::slug(root)?;
    let rev = ["origin/main", "main"]
        .into_iter()
        .find(|r| run_capture(root, "git", &["rev-parse", "--verify", "--quiet", r]).is_ok())
        .unwrap_or("HEAD");
    let phones = facts::Phones::at(root, rev)?;
    let mut hub = hub::Gh;
    let mut gh = hub::Github::new(&mut hub, &slug);
    let done = fixed::run(&mut gh, &phones, issues, go, &mut |l| println!("{WHAT}: {l}"));
    if !go && done.is_ok() {
        println!("{WHAT}: {DRY}");
    }
    Ok(match done {
        Ok(whole) => whole,
        Err(e) => stopped(WHAT, &e, go),
    })
}

/// The issues `args` name (`114`, `#114`), beside `--go`.
fn issues_of(args: &[String]) -> Option<Vec<u64>> {
    let numbers: Option<Vec<u64>> = args
        .iter()
        .filter(|a| *a != "--go")
        .map(|a| a.strip_prefix('#').unwrap_or(a).parse().ok().filter(|n| *n > 0))
        .collect();
    numbers.filter(|n| !n.is_empty())
}

pub(crate) fn command(root: &Path, args: &[String]) -> Result<bool> {
    match args.split_first() {
        Some((c, rest)) if c == "close" => {
            let v = value(rest, "--version").context(USAGE)?;
            let v = plain(v)
                .filter(Version::is_release)
                .with_context(|| format!("--version {v:?}: a release's version"))?;
            close(root, &v, has(rest, "--go"))
        }
        Some((c, rest)) if c == "note-fixed" => note_fixed(root, &issues_of(rest).context(USAGE)?, has(rest, "--go")),
        Some((c, rest)) if c == "version" => {
            println!("{}", version(root, value(rest, "--tag"))?);
            Ok(true)
        }
        Some((c, rest)) if c == "previous" => {
            let v = value(rest, "--version").context(USAGE)?;
            let v = plain(v).with_context(|| format!("--version {v:?}: a SemVer version"))?;
            if let Some(p) = previous(&releases(root)?, &v) {
                println!("v{p}");
            }
            Ok(true)
        }
        Some((c, rest)) if c == "update-manifest" => {
            let (Some(v), Some(dir)) = (value(rest, "--version"), value(rest, "--dir")) else {
                bail!("{USAGE}");
            };
            update_manifest(v, Path::new(dir))
        }
        Some((c, rest)) if c == "answers" => {
            let site = value(rest, "--site").context(USAGE)?;
            crate::ship::answers::run(site)
        }
        Some((c, rest)) if c == "images" => match (value(rest, "--zip"), value(rest, "--version")) {
            (Some(f), None) => images::run(root, &images::Of::File(Path::new(f))),
            (None, Some(v)) => {
                let v = plain(v)
                    .filter(Version::is_release)
                    .with_context(|| format!("--version {v:?}: a release's version"))?;
                images::run(root, &images::Of::Release(&v))
            }
            _ => bail!("{USAGE}"),
        },
        Some((c, rest)) if c == "downloads" && rest.is_empty() => {
            for (file, _) in downloads() {
                println!("{file}");
            }
            Ok(true)
        }
        Some((c, rest)) if c == "files" && rest.is_empty() => {
            for file in files() {
                println!("{file}");
            }
            Ok(true)
        }
        Some((c, rest)) if c == "notes" => {
            let v = value(rest, "--version").context(USAGE)?;
            let v = plain(v)
                .filter(Version::is_release)
                .with_context(|| format!("--version {v:?}: a release's version"))?;
            let list = |n: &str| value(rest, n).unwrap_or_default();
            let (built, kept) = (list("--built"), list("--kept"));
            let split = |s: &str| -> Vec<String> {
                s.split([',', ' '])
                    .filter(|x| !x.is_empty())
                    .map(str::to_owned)
                    .collect()
            };
            let (built, kept) = (split(built), split(kept));
            print!(
                "{}",
                notes(
                    &v,
                    value(rest, "--previous").filter(|p| !p.is_empty()),
                    &built.iter().map(String::as_str).collect::<Vec<_>>(),
                    &kept.iter().map(String::as_str).collect::<Vec<_>>(),
                    std::env::var("GITHUB_REPOSITORY")
                        .ok()
                        .filter(|r| !r.is_empty())
                        .as_deref(),
                )
            );
            Ok(true)
        }
        _ => bail!("{USAGE}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    #[test]
    fn a_version_code_grows_with_the_version_and_the_build() {
        let code = |v: &str, build| android_code(&plain(v).unwrap(), build);
        assert_eq!(code("0.4.7", ANDROID_RELEASE), Some(400_790));
        let in_order = [
            ("0.4.7", 1),
            ("0.4.7", 49),
            ("0.4.7", 90),
            ("0.4.8", 1),
            ("0.5.0", 1),
            ("1.0.0", 1),
            ("20.999.999", 90),
        ];
        let codes: Vec<u32> = in_order.iter().map(|(v, b)| code(v, *b).unwrap()).collect();
        assert!(
            codes.is_sorted_by(|a, b| a < b) && codes[6] <= 2_100_000_000,
            "{codes:?}"
        );
        for (v, build) in [
            ("0.4.7", 0),
            ("0.4.7", 50),
            ("0.4.7", 91),
            ("0.1000.0", 1),
            ("0.0.1000", 1),
            ("21.0.0", 1),
        ] {
            assert_eq!(code(v, build), None, "{v} {build}");
        }
    }

    #[test]
    fn the_update_manifest_names_each_desktop_file_and_its_signature_verifies() {
        let scratch = TempDir::new("update-manifest").unwrap();
        let dir = scratch.path();
        for (i, (name, _)) in downloads().iter().enumerate() {
            std::fs::write(dir.join(name), vec![u8::try_from(i).unwrap(); 100 + i]).unwrap();
        }
        let seed = ngfxe_signing::Seed::from_bytes([3; 32]);
        let (text, sig) = signed_update_manifest("0.2.0", dir, &seed).unwrap();
        let m = ngfxe_update::manifest::Manifest::verified(text.as_bytes(), sig.as_bytes(), &[seed.public()]).unwrap();
        assert_eq!(m.version, "0.2.0");
        assert_eq!(m.files.len(), downloads().len());
        for (i, (name, _)) in downloads().iter().enumerate() {
            let bytes = vec![u8::try_from(i).unwrap(); 100 + i];
            let (size, sha) = m.file(name).unwrap();
            assert_eq!(size, bytes.len() as u64);
            assert_eq!(sha, ngfxe_digest::sha256(&bytes));
        }
        assert!(signed_update_manifest("not a version", dir, &seed).is_err());
    }

    /// Each `release` command this module's usage names has its entry in xtask's usage (`cargo xtask help`, and what
    /// `cargo xtask release --help` prints): the release workflow's `update-manifest` among them.
    #[test]
    fn every_release_command_has_its_entry_in_the_usage() {
        let all = crate::commands::usage();
        let commands: Vec<&str> = USAGE
            .strip_prefix("usage: cargo xtask ")
            .expect("the usage's head")
            .split(" | ")
            .map(|c| c.split_whitespace().nth(1).expect("a release command"))
            .collect();
        assert_eq!(
            commands,
            [
                "version",
                "previous",
                "notes",
                "downloads",
                "files",
                "update-manifest",
                "answers",
                "images",
                "note-fixed",
                "close"
            ]
        );
        for c in commands {
            assert!(
                all.contains(&format!("\n  release {c}")),
                "`release {c}` has no entry in xtask's usage"
            );
        }
    }

    #[test]
    fn the_issues_are_numbers() {
        let of = |a: &[&str]| issues_of(&a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        assert_eq!(of(&["114", "--go", "#7"]), Some(vec![114, 7]));
        for bad in [&["--go"][..], &[], &["the", "114"], &["0"], &["-1"]] {
            assert_eq!(of(bad), None, "{bad:?}");
        }
    }

    fn v(t: &str) -> Version {
        plain(t).unwrap()
    }

    #[test]
    fn versions_parse_as_semver_writes_them_with_no_build_metadata() {
        for good in ["0.0.1", "1.2.3", "0.4.1-dev.17", "1.0.0-rc.1", "10.20.30-alpha-1.x"] {
            assert_eq!(v(good).to_string(), good);
        }
        for bad in [
            "",
            "1.2",
            "1.2.3.4",
            "01.2.3",
            "1.2.3-",
            "1.2.3-01",
            "1.2.3+b",
            "1.2.3-rc.1+b",
            "v1.2.3",
            "1.2.3-a..b",
        ] {
            assert!(plain(bad).is_none(), "{bad}");
        }
        assert!(release_tag("v1.2.3").is_some());
        assert!(
            release_tag("v1.2.3-rc.1").is_none(),
            "a release tag carries no pre-release"
        );
        assert!(release_tag("v1.2.3+b").is_none(), "nor build metadata");
        assert!(release_tag("1.2.3").is_none() && release_tag("vx").is_none());
    }

    #[test]
    fn a_build_of_main_sorts_above_every_release_and_below_the_next() {
        let rel = [v("0.3.0"), v("0.4.0"), v("0.3.1")];
        let mut sorted = rel.to_vec();
        sorted.sort();
        let highest = sorted.last();
        let a = dev(highest, 120);
        let b = dev(highest, 121);
        assert_eq!(a.to_string(), "0.4.1-dev.120");
        assert!(a < b, "a newer build above an older one");
        assert!(dev(highest, 9) < dev(highest, 10), "the count compared as a number");
        assert!(rel.iter().all(|r| *r < a), "dev's rule takes it over every release");
        assert!(!a.is_release(), "prod's rule (no pre-release) never takes it");
        assert!(a < v("0.4.1") && a < v("0.5.0"), "the next release above it");
        assert_eq!(dev(None, 7).to_string(), "0.0.1-dev.7", "before any release");
        // a fixed release of an older commit, numbered above: the builds of main stay above it
        assert!(dev(Some(&v("0.4.2")), 121) > v("0.4.2"));
    }

    #[test]
    fn the_notes_are_about_the_downloads() {
        let n = notes(
            &v("0.3.0"),
            Some("v0.2.1"),
            &["app"],
            &["gateway", "desktop"],
            Some("owner/ngfxe"),
        );
        assert!(n.starts_with("ngfxe 0.3.0\n"));
        for (file, _) in downloads() {
            assert!(n.contains(&format!("| `{file}` |")), "{file} listed");
        }
        assert!(n.contains("\n| `ngfxe-android.apk` | the Android app"), "{n}");
        assert_eq!(
            n.matches("\n| `").count(),
            downloads().len() + 1,
            "a row a file, no other"
        );
        assert!(n.contains("unchanged since v0.2.1: the same files, attached again"));
        assert!(n.contains("https://github.com/owner/ngfxe/compare/v0.2.1...v0.3.0"));
        for hosted in ["gateway", "GHCR", "app.ngfxe.com", "Deployable", "relabelled"] {
            assert!(
                !n.contains(hosted),
                "the hosted services are not the release's files: {hosted}"
            );
        }
        let built = notes(&v("0.3.0"), Some("v0.2.1"), &["desktop"], &[], None);
        assert!(built.contains("new since v0.2.1") && !built.contains("## Changes"));
        let first = notes(&v("0.1.0"), None, &["gateway", "desktop"], &[], Some("owner/ngfxe"));
        assert!(first.contains("The first release") && !first.contains("compare"));
    }

    #[test]
    fn the_downloads_are_the_two_portable_zips_and_the_installers_behind_one_switch() {
        let names = |installers| -> Vec<String> { downloads_of(installers).into_iter().map(|(f, _)| f).collect() };
        assert_eq!(
            names(false),
            [
                "ngfxe-windows-x64-portable.zip",
                "ngfxe-fw-studio-windows-x64-portable.zip"
            ]
        );
        assert_eq!(
            names(true),
            [
                "ngfxe-windows-x64-setup.exe",
                "ngfxe-windows-x64-portable.zip",
                "ngfxe-fw-studio-windows-x64-setup.exe",
                "ngfxe-fw-studio-windows-x64-portable.zip"
            ]
        );
        assert_eq!(
            downloads().len(),
            if crate::ship::desktop::INSTALLERS { 4 } else { 2 },
            "the release's switch"
        );
        assert_eq!(
            files()[downloads().len()..],
            ["ngfxe-android.apk", "ngfxe-update.json", "ngfxe-update.json.sig"]
        );
        // the studio said plainly: the firmware studio, a tool for firmware packages
        for (file, what) in downloads_of(true) {
            if file.contains("fw-studio") {
                assert!(
                    what.starts_with("the firmware studio") && what.contains("firmware packages"),
                    "{what}"
                );
            } else {
                assert!(what.starts_with("the desktop app"), "{what}");
            }
        }
        let four = notes_of(&v("0.3.0"), None, &["desktop"], &[], None, &downloads_of(true));
        assert_eq!(four.matches("\n| `").count(), 4 + 1);
        assert!(four.contains("| `ngfxe-fw-studio-windows-x64-setup.exe` | the firmware studio"));
    }

    /// The Android app's file is the one the app looks for and the pages link to.
    #[test]
    fn the_android_file_has_one_name() {
        let root = crate::util::tree::repo_root();
        for (at, says) in [
            ("src/emulator/apps/ngfxe-android/src/program.rs", "const FILE: &str = "),
            (
                "src/shared/libs/ui/ngfxe-brand/src/project.ts",
                "export const ANDROID_APK = ",
            ),
        ] {
            let text = std::fs::read_to_string(root.join(at)).unwrap();
            assert!(text.contains(&format!("{says}\"{ANDROID_FILE}\";")), "{at}");
        }
    }

    #[test]
    fn a_release_compares_with_the_one_just_below() {
        let rel = [v("0.1.0"), v("0.2.0"), v("0.2.1"), v("0.3.0")];
        assert_eq!(
            previous(&rel, &v("0.3.0")).map(ToString::to_string).as_deref(),
            Some("0.2.1")
        );
        assert_eq!(
            previous(&rel, &v("0.2.1")).map(ToString::to_string).as_deref(),
            Some("0.2.0")
        );
        assert_eq!(
            previous(&rel, &v("0.1.0")),
            None,
            "the first release compares with nothing"
        );
    }
}
