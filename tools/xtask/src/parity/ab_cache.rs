// SPDX-License-Identifier: MPL-2.0

//! **The A/B's base, cached**: `cargo xtask parity ab` keeps what it made of a base — the base's `ngfxe` and its pass's
//! tree — and a second A/B on the same base runs only B and the comparison.
//!
//! **Two kinds of entry**, each keyed by a SHA-256 of a text that names everything that decides it (the text is kept
//! beside the entry as `key.txt`):
//!
//! - **a build** ([`build_key`]): the base commit's tree, the build's command line and profile, the toolchain as the
//!   base's pin resolves it (`rustc -vV`, `cargo -V` in a folder holding the base's `rust-toolchain.toml`), the
//!   variables a build reads (`RUSTFLAGS`, `CARGO_PROFILE_*`, `CARGO_BUILD_*` but the jobs, `CARGO_TARGET_*` but the
//!   directory, the wrappers, `RUSTUP_TOOLCHAIN`, `CARGO_INCREMENTAL`) and every cargo configuration file it can read
//!   outside the tree (`CARGO_HOME`'s, the worktree's ancestors'), each by its SHA-256;
//! - **a pass** ([`pass_key`]): the tool's own version ([`tool_sources`]) and pass A's inputs as the tool writes them
//!   (`ngfxe_parity::ab::pass_a_inputs`: A's binary, the dies and the scenario files by their SHA-256, the run root,
//!   the legs and their lengths, the variables the runs inherit).
//!
//! **The tool's version is its sources, not its binary**: a relink of `ngfxe-ab` gives another binary from the same
//! sources (the linker stamps the binary and its debug file: three builds of one tree, three digests [C:run,
//! 2026-10-12]). Its sources are the crates of `ngfxe-parity`'s normal-dependency closure that are not on the parity
//! path, with the files they compile in from elsewhere, the workspace's build inputs and `Cargo.lock`, each by its
//! SHA-256. The parity path's crates it also links are what the A/B tests: a change of theirs goes into B and would
//! show in the files compared; and an A/B that does not hold with a kept pass runs again with pass A afresh.
//!
//! **A key that cannot be computed is a miss, never a guess**: the A/B then builds and runs its base and keeps
//! nothing. **Where**: `<cache>/ab/` (`NGFXE_CACHE`'s, else the user's cache folder's), outside every git tree:
//! `builds/<key>`, `runs/<key>`, `tmp/` (an entry in the making, renamed into place whole), `work/` (the cached runs'
//! scratch: pass A and the B it is compared with run in the same paths, which the outputs name) and `work.lock`. **The
//! cap** is [`CAP_VAR`] gigabytes (default [`CAP_DEFAULT_GB`]); past it the least recently used entries go first,
//! never one this run used. An entry is checked when found, and one changed since it was made is removed and missed.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use ngfxe_digest::sha256_hex;
use ngfxe_host::clock;
use serde::{Deserialize, Serialize};

use crate::util;

/// The cache's format, in every key, so a change of the layout or of what a key holds misses every older entry. 2: a
/// build's entry holds the base's built-in sounds beside its `ngfxe`, and pass A's inputs name them.
pub(crate) const FORMAT: u32 = 2;
/// The variable setting the cap, in gigabytes (10^9 bytes).
pub(crate) const CAP_VAR: &str = util::env::AB_CACHE_GB;
/// The cap where [`CAP_VAR`] is unset: a few bases' default-tier passes (one is ~1.2 GB) and their builds.
pub(crate) const CAP_DEFAULT_GB: u64 = 12;
/// An entry in the making older than this is a run's that ended without finishing it.
const ABANDONED: Duration = Duration::from_secs(24 * 3600);

/// An entry's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A base's `ngfxe`.
    Build,
    /// A base's pass A: its tree, `A/`.
    Pass,
}

impl Kind {
    fn dir(self) -> &'static str {
        match self {
            Kind::Build => "builds",
            Kind::Pass => "runs",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Kind::Build => "build",
            Kind::Pass => "pass",
        }
    }
}

/// A key: the SHA-256 of its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Key {
    /// The digest, 64 hex digits.
    pub(crate) hex: String,
    /// What it is the digest of.
    pub(crate) text: String,
}

impl Key {
    /// The key of `text`.
    pub(crate) fn of(text: String) -> Key {
        Key {
            hex: sha256_hex(text.as_bytes()).to_string(),
            text,
        }
    }

    /// Its first 12 digits, as the lines say it.
    pub(crate) fn short(&self) -> &str {
        self.hex.get(..12).unwrap_or(&self.hex)
    }

    /// Its entry's directory name: the first 24 digits (paths stay short; the whole key is checked on a find).
    fn dir_name(&self) -> &str {
        self.hex.get(..24).unwrap_or(&self.hex)
    }
}

/// An entry's record: `entry.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Meta {
    key: String,
    kind: String,
    what: String,
    made: u64,
    used: u64,
    files: u64,
    bytes: u64,
}

/// An entry found or made.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    /// Its directory.
    pub(crate) dir: PathBuf,
    /// What it holds, in words.
    pub(crate) what: String,
    /// When it was made (seconds since the Unix epoch).
    pub(crate) made: u64,
    /// Its bytes.
    pub(crate) bytes: u64,
}

/// An entry in the making: a directory under `tmp/`, removed when dropped unless committed.
#[derive(Debug)]
pub(crate) struct Pending {
    /// The directory to fill.
    pub(crate) dir: PathBuf,
}

impl Drop for Pending {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The cached runs' scratch, held: `work/` under `work.lock` while one A/B uses it.
#[derive(Debug)]
pub(crate) struct Work {
    /// The directory.
    pub(crate) dir: PathBuf,
    lock: File,
}

impl Drop for Work {
    /// The lock let go by its own call: closing the file keeps it while a program this process is starting has the
    /// handle too, as every one has until it runs.
    fn drop(&mut self) {
        let _ = self.lock.unlock();
    }
}

/// What an eviction did.
#[derive(Clone, Debug, Default)]
pub(crate) struct Evicted {
    /// The entries left, and their bytes.
    pub(crate) left: (usize, u64),
    /// The entries removed: what each held, its bytes.
    pub(crate) removed: Vec<(String, u64)>,
}

/// The cache: its root (`<cache>/ab`) and its cap in bytes.
#[derive(Clone, Debug)]
pub(crate) struct Cache {
    root: PathBuf,
    cap: u64,
}

impl Cache {
    /// The cache under `NGFXE_CACHE` (else the user's cache directory) with the cap [`CAP_VAR`] says.
    pub(crate) fn open() -> Result<Cache> {
        let cap = match std::env::var(CAP_VAR).ok().filter(|v| !v.trim().is_empty()) {
            None => CAP_DEFAULT_GB,
            Some(v) => v
                .trim()
                .parse::<u64>()
                .with_context(|| format!("{CAP_VAR}=`{v}` is not a number of gigabytes"))?,
        };
        Ok(Cache::at(
            util::roots::cache_root()?.join("ab"),
            cap.saturating_mul(1_000_000_000),
        ))
    }

    /// The cache at `root` with a cap of `cap` bytes.
    pub(crate) fn at(root: PathBuf, cap: u64) -> Cache {
        Cache { root, cap }
    }

    /// Its root.
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// Its cap in bytes.
    pub(crate) fn cap(&self) -> u64 {
        self.cap
    }

    /// Where the cached runs run ([`Cache::work`]'s directory).
    pub(crate) fn work_dir(&self) -> PathBuf {
        self.root.join("work")
    }

    fn entry_dir(&self, kind: Kind, key: &Key) -> PathBuf {
        self.root.join(kind.dir()).join(key.dir_name())
    }

    /// The entry of `key`, checked (its whole key, its files and bytes as made) and marked used; `None` when there is
    /// none — and when it does not check, which removes it.
    pub(crate) fn find(&self, kind: Kind, key: &Key) -> Result<Option<Entry>> {
        let dir = self.entry_dir(kind, key);
        let Some(mut meta) = read_meta(&dir) else {
            return Ok(None);
        };
        if meta.key != key.hex || meta.kind != kind.name() || tally(&dir) != (meta.files, meta.bytes) {
            let _ = std::fs::remove_dir_all(&dir);
            return Ok(None);
        }
        meta.used = clock::unix_now().unwrap_or(0).max(meta.used);
        write_meta(&dir, &meta)?;
        Ok(Some(Entry {
            dir,
            what: meta.what,
            made: meta.made,
            bytes: meta.bytes,
        }))
    }

    /// An entry in the making.
    pub(crate) fn begin(&self) -> Result<Pending> {
        let tmp = self.root.join("tmp");
        std::fs::create_dir_all(&tmp).with_context(|| format!("cannot make {}", tmp.display()))?;
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let dir = tmp.join(format!("{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).with_context(|| format!("cannot make {}", dir.display()))?;
        Ok(Pending { dir })
    }

    /// Puts `p` in place as the entry of `key` (an entry there before is replaced): its record and its key's text
    /// written, the directory renamed into place whole.
    pub(crate) fn commit(&self, p: Pending, kind: Kind, key: &Key, what: &str) -> Result<Entry> {
        let (files, bytes) = tally(&p.dir);
        let now = clock::unix_now().unwrap_or(0);
        let meta = Meta {
            key: key.hex.clone(),
            kind: kind.name().to_owned(),
            what: what.to_owned(),
            made: now,
            used: now,
            files,
            bytes,
        };
        write_meta(&p.dir, &meta)?;
        let k = p.dir.join("key.txt");
        std::fs::write(&k, &key.text).with_context(|| format!("cannot write {}", k.display()))?;
        let dir = self.entry_dir(kind, key);
        if let Some(parent) = dir.parent() {
            std::fs::create_dir_all(parent).with_context(|| format!("cannot make {}", parent.display()))?;
        }
        let _ = std::fs::remove_dir_all(&dir);
        // renamed away whole: the pending one's drop finds nothing left to remove
        std::fs::rename(&p.dir, &dir).with_context(|| format!("cannot put {} in place", dir.display()))?;
        drop(p);
        Ok(Entry {
            dir,
            what: what.to_owned(),
            made: now,
            bytes,
        })
    }

    /// Evicts the entries least recently used until the cache is within its cap, never one of `keep`; removes entries
    /// in the making abandoned for a day.
    pub(crate) fn evict(&self, keep: &[&Path]) -> Result<Evicted> {
        self.sweep_abandoned();
        let all = self.entries();
        let mut total: u64 = all.iter().map(|x| x.3).sum();
        let mut out = Evicted::default();
        let mut left = all.len();
        for (_, dir, what, bytes) in all {
            if total <= self.cap {
                break;
            }
            if keep.contains(&dir.as_path()) {
                continue;
            }
            std::fs::remove_dir_all(&dir).with_context(|| format!("cannot evict {}", dir.display()))?;
            total = total.saturating_sub(bytes);
            left -= 1;
            out.removed.push((what, bytes));
        }
        out.left = (left, total);
        Ok(out)
    }

    /// Removes the entries in the making abandoned for [`ABANDONED`].
    fn sweep_abandoned(&self) {
        let Ok(rd) = std::fs::read_dir(self.root.join("tmp")) else {
            return;
        };
        for e in rd.flatten() {
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > ABANDONED);
            if old {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }

    /// Every entry — (last used, its directory, what it holds, its bytes) — the least recently used first.
    fn entries(&self) -> Vec<(u64, PathBuf, String, u64)> {
        let mut all: Vec<(u64, PathBuf, String, u64)> = Vec::new();
        for kind in [Kind::Build, Kind::Pass] {
            let Ok(rd) = std::fs::read_dir(self.root.join(kind.dir())) else {
                continue;
            };
            for e in rd.flatten() {
                let dir = e.path();
                let (used, what, bytes) = match read_meta(&dir) {
                    Some(m) => (m.used, m.what, m.bytes),
                    None => (0, format!("an unreadable entry, {}", dir.display()), tally(&dir).1),
                };
                all.push((used, dir, what, bytes));
            }
        }
        all.sort_by(|x, y| x.0.cmp(&y.0).then_with(|| x.1.cmp(&y.1)));
        all
    }

    /// The cached runs' scratch, held for one A/B; `None` while another holds it.
    pub(crate) fn work(&self) -> Result<Option<Work>> {
        std::fs::create_dir_all(&self.root).with_context(|| format!("cannot make {}", self.root.display()))?;
        let p = self.root.join("work.lock");
        let f = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&p)
            .with_context(|| format!("cannot open {}", p.display()))?;
        match f.try_lock() {
            Ok(()) => Ok(Some(Work {
                dir: self.work_dir(),
                lock: f,
            })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(e).with_context(|| format!("cannot lock {}", p.display())),
        }
    }
}

fn read_meta(dir: &Path) -> Option<Meta> {
    let bytes = std::fs::read(dir.join("entry.json")).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write_meta(dir: &Path, m: &Meta) -> Result<()> {
    let p = dir.join("entry.json");
    let text = serde_json::to_vec_pretty(m).context("cannot write an entry's record")?;
    std::fs::write(&p, text).with_context(|| format!("cannot write {}", p.display()))
}

/// The files under an entry's directory and their bytes, its record and key aside.
fn tally(dir: &Path) -> (u64, u64) {
    fn walk(d: &Path, top: bool, n: &mut (u64, u64)) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                walk(&e.path(), false, n);
            } else if !(top && matches!(e.file_name().to_str(), Some("entry.json" | "key.txt"))) {
                n.0 += 1;
                n.1 += e.metadata().map_or(0, |m| m.len());
            }
        }
    }
    let mut n = (0, 0);
    walk(dir, true, &mut n);
    n
}

/// Whether a variable is one a build reads.
fn build_reads(name: &str) -> bool {
    matches!(
        name,
        "RUSTFLAGS"
            | "CARGO_ENCODED_RUSTFLAGS"
            | "RUSTC"
            | "RUSTC_WRAPPER"
            | "RUSTC_WORKSPACE_WRAPPER"
            | "RUSTC_BOOTSTRAP"
            | "RUSTUP_TOOLCHAIN"
            | "CARGO_INCREMENTAL"
    ) || name.starts_with("CARGO_PROFILE_")
        || name.starts_with("CARGO_UNSTABLE_")
        || (name.starts_with("CARGO_BUILD_") && !matches!(name, "CARGO_BUILD_JOBS" | "CARGO_BUILD_TARGET_DIR"))
        || (name.starts_with("CARGO_TARGET_") && name != "CARGO_TARGET_DIR")
}

/// The cargo configuration files a build in `worktree` reads besides its tree's: each ancestor's `.cargo/config(.toml)`
/// and `CARGO_HOME`'s (else `~/.cargo`), those that are there.
fn configs(worktree: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = worktree.ancestors().skip(1).map(|a| a.join(".cargo")).collect();
    let home = std::env::var_os("CARGO_HOME").map(PathBuf::from).or_else(|| {
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(|h| PathBuf::from(h).join(".cargo"))
    });
    dirs.extend(home);
    let mut out = Vec::new();
    for d in dirs {
        for f in ["config.toml", "config"] {
            let p = d.join(f);
            if p.is_file() && !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// The toolchain as the base's pin resolves it (`rustc -vV`, `cargo -V`): run in a folder of `scratch` that holds the
/// pin, as rustup reads it from the folder a command runs in (the build's worktree holds the same).
fn toolchain(scratch: &Path, pin: Option<&str>) -> Result<(String, String), String> {
    let dir = scratch.join("toolchain");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    if let Some(p) = pin {
        std::fs::write(dir.join("rust-toolchain.toml"), p).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let ask = |mut c: std::process::Command, what: &str| -> Result<String, String> {
        let out = c
            .current_dir(&dir)
            .output()
            .map_err(|e| format!("cannot run `{what}`: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "`{what}` failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    let mut rustc = util::process::clean("rustc");
    rustc.arg("-vV");
    let mut cargo = util::process::cargo();
    cargo.arg("-V");
    let got = ask(rustc, "rustc -vV").and_then(|r| ask(cargo, "cargo -V").map(|c| (r, c)));
    let _ = std::fs::remove_dir_all(&dir);
    got
}

/// The variables a build reads, and the cargo configuration files outside the tree, a line each.
fn build_surroundings(worktree: &Path) -> Result<String, String> {
    use std::fmt::Write as _;
    let mut t = String::new();
    let mut vars: Vec<(String, String)> = std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.to_string_lossy().into_owned())))
        .filter(|(k, _)| build_reads(k))
        .collect();
    vars.sort();
    for (k, v) in vars {
        let _ = writeln!(t, "env {k}={v}");
    }
    for c in configs(worktree) {
        let bytes = std::fs::read(&c).map_err(|e| format!("{}: {e}", c.display()))?;
        let _ = writeln!(t, "config {} {}", c.display(), sha256_hex(&bytes));
    }
    Ok(t)
}

/// The key of the base's build: `commit`'s tree, built as `(package, bin, profile)` in a worktree under
/// `scratch`; `Err` says why it cannot be computed.
pub(crate) fn build_key(
    root: &Path,
    commit: &str,
    scratch: &Path,
    (package, bin, profile): (&str, &str, &str),
) -> Result<Key, String> {
    let tree = util::process::run_capture(root, "git", &["rev-parse", "--verify", &format!("{commit}^{{tree}}")])
        .map_err(|e| format!("the base's tree: {e:#}"))?;
    let pin = util::process::run_capture(root, "git", &["show", &format!("{commit}:rust-toolchain.toml")]).ok();
    let (rustc, cargo) = toolchain(scratch, pin.as_deref())?;
    let surroundings = build_surroundings(&scratch.join("wt-base"))?;
    let pin = pin
        .as_deref()
        .map_or_else(|| String::from("none"), |p| sha256_hex(p.as_bytes()).to_string());
    let rustc: Vec<String> = rustc.lines().map(|l| format!("rustc {l}\n")).collect();
    Ok(Key::of(format!(
        "the base's build (cargo xtask parity ab's cache, format {FORMAT})\ntree {}\nbuild cargo build --locked \
         --profile {profile} -p {package} --bin {bin}\npin {pin}\n{}cargo {cargo}\n{surroundings}",
        tree.trim(),
        rustc.concat()
    )))
}

/// The tool whose sources are its version: the package of `ngfxe-ab`.
const TOOL_PACKAGE: &str = "ngfxe-parity";

/// The tool's version: its own crates — `ngfxe-parity`'s normal-dependency closure less the parity path
/// — each file that reaches their libraries or binaries, the files they compile in from elsewhere, the workspace's
/// build inputs and `Cargo.lock`, a line each with its SHA-256 (the working tree's bytes). `Err` says why it cannot be
/// computed.
pub(crate) fn tool_sources(root: &Path) -> Result<String, String> {
    use crate::parity::inputs::{BUILD_INPUTS, includes, not_built};
    use crate::parity::path::ROOTS;
    use crate::util::workspace::DepKind;
    use std::collections::BTreeSet;
    use std::fmt::Write as _;
    let g = util::workspace::resolved(root).map_err(|e| format!("the workspace's graph: {e:#}"))?;
    let path: BTreeSet<&str> = g
        .closure(&ROOTS, DepKind::normal)
        .map_err(|e| format!("{e:#}"))?
        .iter()
        .filter(|p| p.member)
        .map(|p| p.name.as_str())
        .collect();
    let own: Vec<(&str, &str)> = g
        .closure(&[TOOL_PACKAGE], DepKind::normal)
        .map_err(|e| format!("{e:#}"))?
        .iter()
        .filter(|p| p.member && !path.contains(p.name.as_str()))
        .map(|p| (p.name.as_str(), p.dir.as_str()))
        .collect();
    let files = util::tree::paths(root, util::tree::Source::Worktree)
        .map_err(|e| format!("the working tree's files: {e:#}"))?;
    let mut mine: BTreeSet<String> = files
        .iter()
        .filter(|f| {
            own.iter()
                .any(|(_, dir)| f.strip_prefix(&format!("{dir}/")).is_some_and(|rest| !not_built(rest)))
        })
        .cloned()
        .collect();
    mine.extend(includes(root, &own).map_err(|e| format!("{e:#}"))?.into_keys());
    mine.extend(BUILD_INPUTS.iter().chain(&["Cargo.lock"]).map(|f| (*f).to_owned()));
    let mut t = String::new();
    for (name, _) in &own {
        let _ = writeln!(t, "tool-crate {name}");
    }
    for f in mine {
        match std::fs::read(root.join(&f)) {
            Ok(bytes) => {
                let _ = writeln!(t, "tool-file {f} {}", sha256_hex(&bytes));
            }
            // a build input that is not there (`.cargo/config.toml`) is a line too
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let _ = writeln!(t, "tool-file {f} none");
            }
            Err(e) => return Err(format!("{f}: {e}")),
        }
    }
    Ok(t)
}

/// The key of a base's pass: the tool's sources and the inputs it wrote.
pub(crate) fn pass_key(tool: &str, inputs: &str) -> Key {
    Key::of(format!(
        "pass A of the A/B (cargo xtask parity ab's cache, format {FORMAT})\n{tool}{inputs}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    fn put(c: &Cache, kind: Kind, key: &Key, bytes: usize) -> Entry {
        let p = c.begin().unwrap();
        std::fs::create_dir_all(p.dir.join("A")).unwrap();
        std::fs::write(p.dir.join("A").join("f"), vec![7u8; bytes]).unwrap();
        c.commit(p, kind, key, &format!("{} of {bytes}", kind.name())).unwrap()
    }

    /// Every input of a pass's key moves it: the tool, and each line of the inputs; the format is in it.
    #[test]
    fn each_input_changes_the_key() {
        let inputs = "pass A's inputs (ngfxe-ab, format 1)\na 11\nrun-root R\nlegs boot\ndie b1 D 22\nfile f 33\n";
        let k = pass_key("t1", inputs);
        assert_eq!(k, pass_key("t1", inputs), "a key is a function of its text");
        assert_ne!(k, pass_key("t2", inputs), "the tool");
        for (from, to) in [
            ("a 11", "a 12"),
            ("run-root R", "run-root S"),
            ("legs boot", "legs boot,dr4t"),
            ("die b1 D 22", "die b1 D 23"),
            ("file f 33", "file f 34"),
        ] {
            assert_ne!(k, pass_key("t1", &inputs.replace(from, to)), "{from}");
        }
        assert!(k.text.contains(&format!("format {FORMAT}")));
        assert_eq!(k.hex.len(), 64);
        assert_eq!(k.short().len(), 12);
        // the build's: what a build reads, and only that
        for v in [
            "RUSTFLAGS",
            "CARGO_PROFILE_GATE_LTO",
            "CARGO_BUILD_RUSTFLAGS",
            "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER",
            "RUSTC_WRAPPER",
            "RUSTUP_TOOLCHAIN",
        ] {
            assert!(build_reads(v), "{v}");
        }
        for v in [
            "CARGO_BUILD_JOBS",
            "CARGO_TARGET_DIR",
            "CARGO_HOME",
            "PATH",
            "NGFXE_JOBS",
        ] {
            assert!(!build_reads(v), "{v}");
        }
    }

    /// The tool's version is its own crates' sources: `ngfxe-parity`'s files that reach its binary, what it compiles in
    /// from the trials' folder, the build inputs; never a crate of the parity path, nor a file that is not built.
    #[test]
    fn the_tool_s_version_is_its_own_sources() {
        let t = tool_sources(&util::tree::repo_root()).unwrap();
        for line in [
            "tool-crate ngfxe-parity",
            "tool-file tools/measure/ngfxe-parity/src/ab.rs ",
            "tool-file tools/measure/ngfxe-parity/src/bin/ngfxe-ab.rs ",
            "tool-file tools/measure/ngfxe-parity/Cargo.toml ",
            "tool-file Cargo.lock ",
            "tool-file rust-toolchain.toml ",
        ] {
            assert!(t.contains(line), "{line}\n{t}");
        }
        for not in [
            "tool-crate ngfxe-emu-session",
            "ngfxe-emu-core/src",
            "ngfxe-cpu-arm/src",
            "/tests/parity_ab.rs",
        ] {
            assert!(!t.contains(not), "{not}\n{t}");
        }
        assert!(
            t.lines()
                .all(|l| l.starts_with("tool-crate ") || l.starts_with("tool-file ")),
            "{t}"
        );
    }

    /// The build's key from the repository's own history: a commit's tree and the toolchain; two commits with one tree
    /// share it; another tree does not.
    #[test]
    fn a_build_key_is_the_tree_s_and_the_toolchain_s() {
        let root = util::tree::repo_root();
        let tmp = TempDir::new("ab-cache-build-key").unwrap();
        let scratch = tmp.path();
        let head = util::process::run_capture(&root, "git", &["rev-parse", "HEAD"]).unwrap();
        let k = build_key(&root, head.trim(), scratch, ("ngfxe-cli", "ngfxe", "gate")).unwrap();
        let tree = util::process::run_capture(&root, "git", &["rev-parse", "HEAD^{tree}"]).unwrap();
        assert!(k.text.contains(&format!("tree {}", tree.trim())), "{}", k.text);
        assert!(k.text.contains("rustc release: "), "{}", k.text);
        assert!(
            k.text
                .contains("cargo build --locked --profile gate -p ngfxe-cli --bin ngfxe")
        );
        let again = build_key(&root, head.trim(), scratch, ("ngfxe-cli", "ngfxe", "gate")).unwrap();
        assert_eq!(k, again);
        let other = build_key(&root, "HEAD~1", scratch, ("ngfxe-cli", "ngfxe", "gate"));
        if let Ok(o) = other {
            let t1 = util::process::run_capture(&root, "git", &["rev-parse", "HEAD~1^{tree}"]).unwrap();
            assert_eq!(o == k, t1.trim() == tree.trim());
        }
        assert!(
            build_key(&root, "no-such-commit-gt2", scratch, ("ngfxe-cli", "ngfxe", "gate")).is_err(),
            "a key that cannot be computed is no key"
        );
    }

    /// A miss, a hit, a damaged entry missed and removed, an entry replaced.
    #[test]
    fn a_hit_and_a_miss() {
        let tmp = TempDir::new("ab-cache-hit").unwrap();
        let root = tmp.path();
        let c = Cache::at(root.to_path_buf(), 1_000_000);
        let k = Key::of(String::from("one"));
        assert!(c.find(Kind::Pass, &k).unwrap().is_none(), "a miss");
        let e = put(&c, Kind::Pass, &k, 100);
        assert_eq!(e.bytes, 100);
        let hit = c.find(Kind::Pass, &k).unwrap().expect("a hit");
        assert_eq!(hit.dir, e.dir);
        assert!(hit.dir.join("A").join("f").is_file());
        assert!(c.find(Kind::Build, &k).unwrap().is_none(), "a kind is its own");
        assert!(std::fs::read_to_string(e.dir.join("key.txt")).unwrap() == "one");
        // another key with the same first 24 digits is not this entry: the whole key is checked
        let mut twin = k.clone();
        twin.hex
            .replace_range(63.., if k.hex.ends_with('0') { "1" } else { "0" });
        assert!(c.find(Kind::Pass, &twin).unwrap().is_none());
        assert!(
            c.find(Kind::Pass, &k).unwrap().is_none(),
            "a key that does not match removes the entry"
        );
        // a damaged entry: missed and removed
        let e = put(&c, Kind::Pass, &k, 100);
        std::fs::write(e.dir.join("A").join("f"), b"short").unwrap();
        assert!(c.find(Kind::Pass, &k).unwrap().is_none());
        assert!(!e.dir.exists());
        // put again: replaced whole
        put(&c, Kind::Pass, &k, 10);
        put(&c, Kind::Pass, &k, 20);
        assert_eq!(c.find(Kind::Pass, &k).unwrap().unwrap().bytes, 20);
        assert_eq!(
            std::fs::read_dir(root.join("tmp")).unwrap().count(),
            0,
            "nothing left in the making"
        );
        // an entry in the making that is dropped leaves nothing
        let p = c.begin().unwrap();
        let d = p.dir.clone();
        drop(p);
        assert!(!d.exists());
    }

    /// Past the cap, the entries least recently used go first; never one the run keeps.
    #[test]
    fn eviction_takes_the_oldest_use_first() {
        let tmp = TempDir::new("ab-cache-evict").unwrap();
        let root = tmp.path();
        let c = Cache::at(root.to_path_buf(), 250);
        let keys: Vec<Key> = (0..4).map(|i| Key::of(format!("k{i}"))).collect();
        let mut entries = Vec::new();
        for (i, k) in keys.iter().enumerate() {
            let e = put(&c, if i == 0 { Kind::Build } else { Kind::Pass }, k, 100);
            // used at distinct times: k0 the oldest, k3 the newest
            let mut m = read_meta(&e.dir).unwrap();
            m.used = 1_000 + i as u64;
            write_meta(&e.dir, &m).unwrap();
            entries.push(e);
        }
        // k1 kept by the run: k0 and k2 go (the oldest uses), k1 and k3 stay
        let ev = c.evict(&[entries[1].dir.as_path()]).unwrap();
        assert_eq!(ev.removed.len(), 2, "{ev:?}");
        assert_eq!(ev.left, (2, 200));
        assert!(!entries[0].dir.exists() && !entries[2].dir.exists());
        assert!(entries[1].dir.exists() && entries[3].dir.exists());
        // within the cap: nothing goes
        assert!(c.evict(&[]).unwrap().removed.is_empty());
        // a use moves an entry to the back: k1 used again, then the cap lowered — k3 goes first
        assert!(c.find(Kind::Pass, &keys[1]).unwrap().is_some());
        let c2 = Cache::at(root.to_path_buf(), 150);
        let ev = c2.evict(&[]).unwrap();
        assert_eq!(ev.removed.len(), 1);
        assert!(entries[1].dir.exists() && !entries[3].dir.exists());
    }

    /// The work directory is one A/B's at a time.
    #[test]
    fn the_work_directory_is_held() {
        let tmp = TempDir::new("ab-cache-work").unwrap();
        let root = tmp.path();
        let c = Cache::at(root.to_path_buf(), 1);
        let w = c.work().unwrap().expect("free");
        assert_eq!(w.dir, root.join("work"));
        assert!(c.work().unwrap().is_none(), "held");
        // a second handle of the lock's file, as a program being started has one
        let _second = w.lock.try_clone().unwrap();
        drop(w);
        assert!(c.work().unwrap().is_some(), "free again");
    }
}
