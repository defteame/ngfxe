// SPDX-License-Identifier: MPL-2.0

//! **The Android app's tools**: each row of [`FILE`] fetched by its address, held to its size and its SHA-256 before it is
//! unpacked, once, into `<home>/<tool>-<version>/`; a second call finds it by the marker beside it (the file's digest).
//! The home is `NGFXE_ANDROID_HOME`, else `<target>/xtask-tools/android/`; about 4 GB. A file that is in `<home>/files/`
//! already is taken from there where it is the pinned one.
//!
//! A row may name a licence. Its file is fetched only where the person who runs this names it: `--accept LICENCE`. What
//! is there already asks for nothing.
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

/// The mark in a tool's folder: the digest of the file it was unpacked from.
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

/// `cargo xtask android setup [--accept LICENCE]`.
///
/// # Errors
/// A machine no file is pinned for, a licence not accepted, a file that is not the pinned one, an archive that does not
/// unpack.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    let mut accepted = BTreeSet::new();
    let mut words = rest.iter();
    while let Some(w) = words.next() {
        match w.as_str() {
            "--accept" => accepted.insert(words.next().context("android setup: --accept LICENCE")?.clone()),
            other => bail!("android setup: unknown option `{other}`"),
        };
    }
    let (pins, home) = (pins(root)?, home(root)?);
    let mut missing = Vec::new();
    for (name, tool) in &pins.tools {
        let file = tool
            .here()
            .with_context(|| format!("{FILE} pins no {name} for this machine: a Mac (arm64) or Linux (x86-64)"))?;
        if !is_there(&home.join(tool.dir(name)), file) {
            missing.push((name, tool, file));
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
    rust_target(root)?;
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

    /// Each row has a file for a Mac and for Linux, from an https address, with a digest and a size; Google's name the
    /// licence.
    #[test]
    fn every_tool_is_pinned_for_both_machines() {
        let pins = of_the_tree();
        assert_eq!(
            pins.tools.keys().map(String::as_str).collect::<Vec<_>>(),
            ["build-tools", "jdk", "ndk", "platform", "platform-oldest", "webkit"]
        );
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
