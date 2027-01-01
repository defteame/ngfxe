// SPDX-License-Identifier: MPL-2.0

//! **The Android app's tools**: each row of [`FILE`] fetched by its address, held to its size and its SHA-256 before it is
//! unpacked, once, into `<home>/<tool>-<version>/`; a second call finds it by the marker beside it (the file's digest).
//! The home is `NGFXE_ANDROID_HOME`, else `<target>/xtask-tools/android/`; about 4 GB. A file that is in `<home>/files/`
//! already is taken from there where it is the pinned one.
//!
//! `--signing` takes the tools alone that sign a finished file ([`SIGNING`]), and no Rust target.
//!
//! A row may name a licence. Its file is fetched only where the person who runs this names it: `--accept LICENCE`. What
//! is there already asks for nothing.
//!
//! `--sdk DIR` fetches none of those: it takes them from the Android SDK that stands in DIR, as GitHub's Linux runners
//! have one. The row says where Google's installer puts the tool there and which of its files are used ([`InSdk`]). They
//! are held to the row's SHA-256, so they are the archive's own files, and linked into the home. A tool whose row says
//! nothing of an SDK is left out and named: `platform-oldest`, without which `android build` wants `--no-oldest`.
//!
//! The archives are unpacked by the machine's own `unzip` and `tar`, since Google's hold links and programs' marks. And
//! the Rust target is added to the pinned toolchain, which other developers do not need (`rust-toolchain.toml` leaves it
//! out).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::ship::deploy::tools::download;
use crate::util::env::ANDROID_HOME;
use crate::util::process::{clean, merged};

/// The pins, from the repository's root.
pub(crate) const FILE: &str = "deploy/android/tools.toml";

/// The tools that sign a finished file: Google's build tools, for their `apksigner`, and the Java it runs on.
const SIGNING: [&str; 2] = ["build-tools", "jdk"];

/// The Rust target the app's library is built for.
pub(crate) const TARGET: &str = "aarch64-linux-android";

/// [`FILE`].
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pins {
    tools: BTreeMap<String, Tool>,
}

/// A tool: one file for every machine, or one for each.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Tool {
    version: String,
    /// What a person accepts before it is fetched.
    #[serde(default)]
    licence: Option<String>,
    /// The archive's one folder; empty where its files lie loose.
    #[serde(default)]
    top: String,
    #[serde(default)]
    any: Option<Pinned>,
    #[serde(default, rename = "linux-x86_64")]
    linux_x86_64: Option<Pinned>,
    #[serde(default, rename = "macos-aarch64")]
    macos_aarch64: Option<Pinned>,
    #[serde(default)]
    sdk: Option<InSdk>,
}

/// A tool in an SDK on Linux (x86-64).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct InSdk {
    /// Its folder there.
    path: String,
    /// The files and folders of it that are used: all that is linked into the home.
    parts: Vec<String>,
    /// Their SHA-256 ([`digest`]), the same in the archive's files.
    sha256: String,
}

/// One SHA-256 for the files of `parts` below `dir`, links followed: a line for each in the order of their names, its
/// own SHA-256, two spaces and its name, and the SHA-256 of those lines.
fn digest(dir: &Path, parts: &[String]) -> Result<String> {
    fn files(at: &Path, name: &str, out: &mut BTreeMap<String, PathBuf>) -> Result<()> {
        if !at.is_dir() {
            out.insert(name.to_owned(), at.to_path_buf());
            return Ok(());
        }
        for e in std::fs::read_dir(at).with_context(|| format!("cannot read {}", at.display()))? {
            let e = e?;
            let of = format!("{name}/{}", e.file_name().to_string_lossy());
            files(&e.path(), &of, out)?;
        }
        Ok(())
    }
    let mut all = BTreeMap::new();
    for p in parts {
        files(&dir.join(p), p, &mut all)?;
    }
    let mut lines = String::new();
    for (name, at) in all {
        let bytes = std::fs::read(&at).with_context(|| format!("cannot read {}", at.display()))?;
        lines.push_str(&format!("{}  {name}\n", ngfxe_digest::sha256_hex(&bytes)));
    }
    Ok(ngfxe_digest::sha256_hex(lines.as_bytes()).to_string())
}

impl InSdk {
    /// The tool's files in `sdk` as `dir`, with the mark `archive` has: a folder of links to them.
    fn take(&self, sdk: &Path, dir: &Path, archive: &Pinned) -> Result<()> {
        let from = sdk.join(&self.path);
        if !from.is_dir() {
            let beside = from.parent().and_then(|p| std::fs::read_dir(p).ok());
            let mut there: Vec<String> = beside
                .into_iter()
                .flatten()
                .filter_map(|e| Some(e.ok()?.file_name().to_string_lossy().into_owned()))
                .collect();
            there.sort();
            bail!(
                "the SDK in {} has no {}, which {FILE} pins: {}",
                sdk.display(),
                self.path,
                if there.is_empty() {
                    "nothing of that kind".to_owned()
                } else {
                    format!("it has {}", there.join(", "))
                }
            );
        }
        let got = digest(&from, &self.parts)?;
        if got != self.sha256 {
            bail!(
                "the files of {} have SHA-256 {got}, not the {} that {FILE} pins",
                from.display(),
                self.sha256
            );
        }
        let from = from
            .canonicalize()
            .with_context(|| format!("cannot read {}", from.display()))?;
        if dir.exists() {
            std::fs::remove_dir_all(dir).with_context(|| format!("cannot remove {}", dir.display()))?;
        }
        for p in &self.parts {
            let to = dir.join(p);
            std::fs::create_dir_all(to.parent().unwrap_or(dir))?;
            link(&from.join(p), &to).with_context(|| format!("cannot link {}", to.display()))?;
        }
        std::fs::write(dir.join(MARKER), &archive.sha256).with_context(|| format!("cannot mark {}", dir.display()))
    }
}

#[cfg(unix)]
fn link(from: &Path, to: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(from, to)
}

#[cfg(not(unix))]
fn link(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// A file by its address and its bytes.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pinned {
    url: String,
    size: u64,
    sha256: String,
}

impl Tool {
    /// The file this machine takes; none where there is none for it.
    fn here(&self) -> Option<&Pinned> {
        let own = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            self.linux_x86_64.as_ref()
        } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            self.macos_aarch64.as_ref()
        } else {
            return None;
        };
        own.or(self.any.as_ref())
    }

    fn dir(&self, name: &str) -> String {
        format!("{name}-{}", self.version)
    }
}

impl Pinned {
    /// The file's name, its address's last part.
    fn name(&self) -> &str {
        self.url.rsplit('/').next().unwrap_or(&self.url)
    }

    /// Whether `bytes` are the pinned ones, or what is wrong with them.
    fn holds(&self, bytes: &[u8]) -> Result<()> {
        if bytes.len() as u64 != self.size {
            bail!(
                "{} is {} bytes long, not the pinned {}",
                self.url,
                bytes.len(),
                self.size
            );
        }
        let got = ngfxe_digest::sha256_hex(bytes).to_string();
        if got != self.sha256 {
            bail!("{} has SHA-256 {got}, not the pinned {}", self.url, self.sha256);
        }
        Ok(())
    }
}

fn pins(root: &Path) -> Result<Pins> {
    let text = std::fs::read_to_string(root.join(FILE)).with_context(|| format!("cannot read {FILE}"))?;
    toml::from_str(&text).with_context(|| FILE.to_owned())
}

/// The folder the tools are kept in.
pub(crate) fn home(root: &Path) -> Result<PathBuf> {
    match std::env::var_os(ANDROID_HOME).filter(|v| !v.is_empty()) {
        Some(h) => Ok(PathBuf::from(h)),
        None => Ok(crate::util::workspace::target_dir(root)?
            .join("xtask-tools")
            .join("android")),
    }
}

/// The mark in a tool's folder: the digest of the file it was unpacked from, or whose files an SDK had.
const MARKER: &str = ".sha256";

/// Whether `dir` holds what `file` unpacks to.
fn is_there(dir: &Path, file: &Pinned) -> bool {
    std::fs::read_to_string(dir.join(MARKER)).is_ok_and(|m| m.trim() == file.sha256)
}

/// The folder of the tool `name`, unpacked by the command below.
///
/// # Errors
/// It is not there, or not as [`FILE`] pins it now.
pub(crate) fn unpacked(root: &Path, name: &str) -> Result<PathBuf> {
    let pins = pins(root)?;
    let tool = pins.tools.get(name).with_context(|| format!("{FILE} has no {name}"))?;
    let file = tool
        .here()
        .with_context(|| format!("{FILE} pins no {name} for this machine: a Mac (arm64) or Linux (x86-64)"))?;
    let dir = home(root)?.join(tool.dir(name));
    if !is_there(&dir, file) {
        bail!(
            "no {name} {} in {}: run `cargo xtask android setup`",
            tool.version,
            dir.display()
        );
    }
    Ok(dir)
}

/// Whether tools are pinned for this kind of machine at all ([`Tool::here`]).
pub(crate) const PINNED_HERE: bool = cfg!(any(
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "macos", target_arch = "aarch64")
));

/// What of the command below is not here yet: a tool as [`FILE`] pins it now, or the Rust target.
pub(crate) fn missing(root: &Path) -> Result<Option<String>> {
    for name in pins(root)?.tools.keys() {
        if let Err(not) = unpacked(root, name) {
            return Ok(Some(format!("{not:#}")));
        }
    }
    Ok((!has_rust_target(root)?).then(|| format!("no Rust target {TARGET}: run `cargo xtask android setup`")))
}

/// `cargo xtask android setup [--accept LICENCE | --sdk DIR] [--signing]`.
///
/// # Errors
/// A machine no file is pinned for, a licence not accepted, a file that is not the pinned one, an archive that does not
/// unpack, an SDK without a tool or with another's files.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let (mut accepted, mut sdk, mut signing) = (BTreeSet::new(), None, false);
    let mut words = rest.iter();
    while let Some(w) = words.next() {
        match w.as_str() {
            "--accept" => {
                accepted.insert(words.next().context("android setup: --accept LICENCE")?.clone());
            }
            "--sdk" => sdk = Some(PathBuf::from(words.next().context("android setup: --sdk DIR")?)),
            "--signing" => signing = true,
            other => bail!("android setup: unknown option `{other}`"),
        }
    }
    let (pins, home) = (pins(root)?, home(root)?);
    let mut missing = Vec::new();
    for (name, tool) in &pins.tools {
        if signing && !SIGNING.contains(&name.as_str()) {
            continue;
        }
        let file = tool
            .here()
            .with_context(|| format!("{FILE} pins no {name} for this machine: a Mac (arm64) or Linux (x86-64)"))?;
        let dir = home.join(tool.dir(name));
        if is_there(&dir, file) {
            continue;
        }
        match (&sdk, &tool.licence, &tool.sdk) {
            (Some(sdk), Some(_), Some(of)) => {
                of.take(sdk, &dir, file)
                    .with_context(|| format!("android setup: {name} {}", tool.version))?;
                println!(
                    "android setup: {name} {} ({}, the files of {})",
                    tool.version,
                    dir.display(),
                    sdk.join(&of.path).display()
                );
            }
            (Some(_), Some(licence), None) => println!(
                "android setup: {name} {} left out: it comes under {licence}, and {FILE} names no place for it in an SDK",
                tool.version
            ),
            _ => missing.push((name, tool, file)),
        }
    }
    let asked: BTreeSet<&str> = missing
        .iter()
        .filter_map(|(_, t, _)| t.licence.as_deref())
        .filter(|l| !accepted.contains(*l))
        .collect();
    if let Some(licence) = asked.iter().next() {
        println!("android setup: not here yet:");
        for (name, tool, file) in &missing {
            let under = tool
                .licence
                .as_deref()
                .map(|l| format!(", under {l}"))
                .unwrap_or_default();
            println!(
                "  {name} {}: {} ({:.1} MB{under})",
                tool.version,
                file.url,
                file.size as f64 / 1e6
            );
        }
        bail!(
            "android setup: nothing fetched. Read the licence in https://developer.android.com/studio/terms and say \
             `--accept {licence}`, if you do"
        );
    }
    for (name, tool, file) in missing {
        let dir = home.join(tool.dir(name));
        take(&home, &dir, tool, file).with_context(|| format!("android setup: {name} {}", tool.version))?;
        println!("android setup: {name} {} ({})", tool.version, dir.display());
    }
    if !signing {
        rust_target(root)?;
    }
    println!("android setup: ok ({})", home.display());
    Ok(true)
}

/// `file` fetched, held to its pin and unpacked as `dir`.
fn take(home: &Path, dir: &Path, tool: &Tool, file: &Pinned) -> Result<()> {
    let files = home.join("files");
    std::fs::create_dir_all(&files).with_context(|| format!("cannot make {}", files.display()))?;
    let archive = files.join(file.name());
    if !std::fs::read(&archive).is_ok_and(|b| file.holds(&b).is_ok()) {
        let part = files.join(format!("{}.part", file.name()));
        file.holds(&download(&file.url, &part)?).context("nothing unpacked")?;
        std::fs::rename(&part, &archive).with_context(|| format!("cannot name {}", archive.display()))?;
    }
    // beside its place first, so that a folder with the mark is whole
    let mut half = dir.as_os_str().to_owned();
    half.push(".part");
    let half = PathBuf::from(half);
    for old in [half.as_path(), dir] {
        if old.exists() {
            std::fs::remove_dir_all(old).with_context(|| format!("cannot remove {}", old.display()))?;
        }
    }
    std::fs::create_dir_all(&half)?;
    let mut c = if file.url.ends_with(".tar.gz") {
        let mut c = clean("tar");
        c.arg("-xzf").arg(&archive).arg("-C").arg(&half);
        c
    } else {
        let mut c = clean("unzip");
        c.arg("-q").arg(&archive).arg("-d").arg(&half);
        c
    };
    let out = c.output().context("cannot run unzip or tar")?;
    if !out.status.success() {
        bail!("{} does not unpack: {}", archive.display(), merged(&out));
    }
    let inner = half.join(&tool.top);
    std::fs::write(inner.join(MARKER), &file.sha256)
        .with_context(|| format!("no folder `{}` in {}", tool.top, archive.display()))?;
    std::fs::rename(&inner, dir).with_context(|| format!("cannot name {}", dir.display()))?;
    if half.exists() {
        std::fs::remove_dir_all(&half)?;
    }
    Ok(())
}

fn rustup(root: &Path, args: &[&str]) -> Result<std::process::Output> {
    clean("rustup")
        .args(args)
        .current_dir(root)
        .output()
        .context("cannot run rustup")
}

/// Whether the repository's toolchain has the Rust target.
fn has_rust_target(root: &Path) -> Result<bool> {
    let there = rustup(root, &["target", "list", "--installed"])?;
    Ok(String::from_utf8_lossy(&there.stdout)
        .lines()
        .any(|l| l.trim() == TARGET))
}

/// The Rust target added to the repository's toolchain where it is not there.
fn rust_target(root: &Path) -> Result<()> {
    if has_rust_target(root)? {
        return Ok(());
    }
    let out = rustup(root, &["target", "add", TARGET])?;
    if !out.status.success() {
        bail!("rustup target add {TARGET}: {}", merged(&out));
    }
    println!("android setup: the Rust target {TARGET} added");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of_the_tree() -> Pins {
        pins(&crate::util::tree::repo_root()).unwrap()
    }

    /// An SDK's files are linked where they are the pinned ones, and nothing else of it is; another's are refused.
    #[cfg(unix)]
    #[test]
    fn a_tool_out_of_an_sdk_is_held_to_its_files() {
        let scratch = ngfxe_testkit::scratch::TempDir::new("android-sdk").unwrap();
        let (sdk, dir) = (scratch.path().join("sdk"), scratch.path().join("home/tool-1"));
        let at = sdk.join("tools/1.0");
        std::fs::create_dir_all(at.join("lib/deep")).unwrap();
        for (name, text) in [("run", "a"), ("lib/deep/b", "b"), ("package.xml", "the installer's")] {
            std::fs::write(at.join(name), text).unwrap();
        }
        std::os::unix::fs::symlink("deep/b", at.join("lib/c")).unwrap();
        let parts = ["run", "lib"].map(str::to_owned).to_vec();
        let lines = [("b", "lib/c"), ("b", "lib/deep/b"), ("a", "run")]
            .map(|(text, name)| format!("{}  {name}\n", ngfxe_digest::sha256_hex(text.as_bytes())))
            .concat();
        let mut tool = InSdk {
            path: "tools/1.0".into(),
            parts,
            sha256: ngfxe_digest::sha256_hex(lines.as_bytes()).to_string(),
        };
        let archive = Pinned {
            url: "https://example.org/tool.zip".into(),
            size: 1,
            sha256: "the archive's".into(),
        };
        // twice: an older folder gives way
        for _ in 0..2 {
            tool.take(&sdk, &dir, &archive).unwrap();
        }
        assert!(is_there(&dir, &archive));
        assert_eq!(std::fs::read(dir.join("lib/c")).unwrap(), b"b");
        assert!(!dir.join("package.xml").exists());

        std::fs::write(at.join("lib/deep/b"), "B").unwrap();
        let why = format!("{:#}", tool.take(&sdk, &dir, &archive).unwrap_err());
        assert!(why.contains("not the") && why.contains(&tool.sha256), "{why}");
        tool.path = "tools/2.0".into();
        let why = format!("{:#}", tool.take(&sdk, &dir, &archive).unwrap_err());
        assert!(why.contains("has no tools/2.0") && why.contains("it has 1.0"), "{why}");
    }

    /// Each row has a file for a Mac and for Linux, from an https address, with a digest and a size; Google's name the
    /// licence. All of Google's but one are in an SDK too, by the very version, and only they are.
    #[test]
    fn every_tool_is_pinned_for_both_machines() {
        let pins = of_the_tree();
        assert_eq!(
            pins.tools.keys().map(String::as_str).collect::<Vec<_>>(),
            ["build-tools", "jdk", "ndk", "platform", "platform-oldest", "webkit"]
        );
        assert!(SIGNING.iter().all(|s| pins.tools.contains_key(*s)));
        for (name, t) in &pins.tools {
            assert_eq!(
                t.sdk.is_some(),
                t.licence.is_some() && name != "platform-oldest",
                "{name}"
            );
            if let Some(s) = &t.sdk {
                assert!(s.path.ends_with(&t.version), "{name}: {}", s.path);
                assert!(!s.parts.is_empty() && s.sha256.len() == 64, "{name}");
            }
        }
        for (name, t) in &pins.tools {
            let files: Vec<&Pinned> = match &t.any {
                Some(f) => vec![f],
                None => vec![
                    t.linux_x86_64.as_ref().expect("Linux"),
                    t.macos_aarch64.as_ref().expect("a Mac"),
                ],
            };
            for f in files {
                assert!(f.url.starts_with("https://"), "{name}: {}", f.url);
                assert!(
                    f.sha256.len() == 64 && f.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
                    "{name}: {}",
                    f.sha256
                );
                assert!(f.size > 0, "{name}");
                let sdk = f.url.starts_with("https://dl.google.com/android/repository/");
                assert_eq!(t.licence.as_deref(), sdk.then_some("android-sdk-license"), "{name}");
            }
        }
    }

    /// A file one byte off its pin is refused, whether the byte is changed or missing.
    #[test]
    fn a_file_that_is_not_the_pinned_one_is_refused() {
        let good = b"a tool's archive".to_vec();
        let pin = Pinned {
            url: "https://example.org/tool.zip".to_owned(),
            size: good.len() as u64,
            sha256: ngfxe_digest::sha256_hex(&good).to_string(),
        };
        assert_eq!(pin.name(), "tool.zip");
        pin.holds(&good).unwrap();
        let mut other = good.clone();
        other[3] ^= 1;
        assert!(pin.holds(&other).unwrap_err().to_string().contains("not the pinned"));
        assert!(pin.holds(&good[1..]).unwrap_err().to_string().contains("bytes long"));
    }
}
