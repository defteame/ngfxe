// SPDX-License-Identifier: MPL-2.0

//! **No build machine's paths in what ships**: a binary carries its build's paths (a panic's location, a crate's
//! `file!()`, `C:\Users\<user>\.cargo\registry\…`), and with them the machine's home and its user's name. Cargo's
//! `trim-paths` is not stable on the pinned toolchain, so xtask **remaps the paths at run time** ([`remap`]) for every
//! build it makes for others: the web modules (`ship::web`) and the desktop's release programs and packages
//! (`ship::desktop`). Remapped, in this order (rustc applies the last that matches): the home → `~`; `CARGO_HOME` →
//! `/cargo`; `RUSTUP_HOME` → `/rustup`; the toolchain's sysroot → `/rustup/toolchain`; the repository → `/ngfxe`; the
//! target directory → `/target`. On Windows' MSVC linker the program's PDB is named by its file name alone
//! (`/PDBALTPATH:%_PDB%`), not the folder it was linked in. The flags join any the caller set
//! (`CARGO_ENCODED_RUSTFLAGS`, else `RUSTFLAGS`). And `NGFXE_FOR_OTHERS` is set at the build, so `ngfxe-host` bakes no
//! repository path into the program (`ngfxe_host::roots::repository` is `None`: a program a person installs looks
//! beside no tree).
//!
//! **The check** ([`scan`], `cargo xtask check-paths [PATH…]`, and the end of `web build` and `desktop --bundle`):
//! every file under the paths given is read for the build machine's home directory — as written, with either
//! separator, in any case — and for the user's name as a path's folder (`\Users\<user>\`, `/home/<user>/`, `\<user>\`,
//! `/<user>/`) and for the repository's path, in UTF-8 and in UTF-16 (a Windows program's resources); one found fails
//! the build, naming the file and its offset. The home and the repository count only as a path's start, not after or
//! before a name's character (`/ngfxe/src/…` is the remapped tree, `src-….js` a chunk), so a short path (a container's
//! `/src`) finds what it should alone. A bare name outside a path is not looked for: it would match the repository's
//! own address and ordinary words. A compressed payload is read as it is: the programs are scanned before they are
//! packed.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

/// The paths of this machine that a build must not keep: each with what it becomes, the most general first.
fn mappings(root: &Path) -> Vec<(PathBuf, &'static str)> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = var("USERPROFILE").or_else(|| var("HOME"));
    let mut m: Vec<(PathBuf, &'static str)> = Vec::new();
    if let Some(h) = &home {
        m.push((h.clone(), "~"));
    }
    if let Some(c) = var("CARGO_HOME").or_else(|| home.as_ref().map(|h| h.join(".cargo"))) {
        m.push((c, "/cargo"));
    }
    if let Some(r) = var("RUSTUP_HOME").or_else(|| home.as_ref().map(|h| h.join(".rustup"))) {
        m.push((r, "/rustup"));
    }
    if let Some(s) = sysroot(root) {
        m.push((s, "/rustup/toolchain"));
    }
    m.push((root.to_path_buf(), "/ngfxe"));
    if let Ok(t) = crate::util::workspace::target_dir(root) {
        m.push((t, "/target"));
    }
    m
}

/// The toolchain's sysroot (`rustc --print sysroot`, the pinned toolchain's in the repository).
fn sysroot(root: &Path) -> Option<PathBuf> {
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let out = Command::new(rustc)
        .args(["--print", "sysroot"])
        .current_dir(root)
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (out.status.success() && !s.is_empty()).then(|| PathBuf::from(s))
}

/// The flags that remap this machine's paths; `msvc_link`: a native build on Windows' MSVC linker.
pub(crate) fn remap_flags(root: &Path, msvc_link: bool) -> Vec<String> {
    let mut flags: Vec<String> = mappings(root)
        .into_iter()
        .map(|(from, to)| format!("--remap-path-prefix={}={to}", from.display()))
        .collect();
    if msvc_link {
        flags.push(String::from("-Clink-arg=/PDBALTPATH:%_PDB%"));
    }
    flags
}

/// `cmd` (a cargo build) made a build for others: this machine's paths remapped, and
/// `NGFXE_FOR_OTHERS` set, so `ngfxe-host` bakes no repository path (`ngfxe_host::roots::repository`); `wasm`, a
/// build for the browser.
pub(crate) fn remap(cmd: &mut Command, root: &Path, wasm: bool) {
    cmd.env(FOR_OTHERS, "1");
    let msvc = !wasm && cfg!(all(windows, target_env = "msvc"));
    let mut flags: Vec<String> = match std::env::var("CARGO_ENCODED_RUSTFLAGS") {
        Ok(v) if !v.is_empty() => v.split('\u{1f}').map(str::to_owned).collect(),
        _ => std::env::var("RUSTFLAGS")
            .ok()
            .map(|v| v.split_whitespace().map(str::to_owned).collect())
            .unwrap_or_default(),
    };
    flags.extend(remap_flags(root, msvc));
    cmd.env_remove("RUSTFLAGS")
        .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\u{1f}"));
}

/// The build-time variable that keeps the repository's path out of a program (`ngfxe_host::roots::FOR_OTHERS_VAR`).
const FOR_OTHERS: &str = "NGFXE_FOR_OTHERS";

/// Where `web` builds when no `--out` is given.
pub(crate) const DEFAULT_OUT: &str = "target/web";

/// One thing [`scan`] looks for: its bytes (lower case), its width (1: UTF-8, 2: UTF-16), whether it counts only as a
/// path's start, and what it is for the report.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Needle {
    bytes: Vec<u8>,
    width: usize,
    bounded: bool,
    what: String,
}

/// What [`scan`] looks for: this machine's home and user, and the repository the build ran in (`root`).
fn needles(root: &Path) -> Vec<Needle> {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    // (text, a path's start only, what)
    let mut text: Vec<(String, bool, String)> = Vec::new();
    if let Some(h) = var("USERPROFILE").or_else(|| var("HOME")) {
        let h = h.trim_end_matches(['\\', '/']).to_owned();
        if h.len() > 1 {
            text.push((h.replace('/', "\\"), true, String::from("the home directory")));
            text.push((h.replace('\\', "/"), true, String::from("the home directory")));
        }
    }
    if let Some(u) = var("USERNAME").or_else(|| var("USER")) {
        for (form, what) in [
            (format!("\\Users\\{u}\\"), "the user's folder"),
            (format!("/Users/{u}/"), "the user's folder"),
            (format!("/home/{u}/"), "the user's folder"),
            (format!("\\{u}\\"), "the user's name as a folder"),
            (format!("/{u}/"), "the user's name as a folder"),
        ] {
            text.push((form, false, what.to_owned()));
        }
    }
    let repo = root.display().to_string();
    let repo = repo.trim_end_matches(['\\', '/']);
    if repo.len() > 3 {
        text.push((repo.replace('/', "\\"), true, String::from("the repository's path")));
        text.push((repo.replace('\\', "/"), true, String::from("the repository's path")));
    }
    let mut out = Vec::new();
    for (t, bounded, what) in text {
        let lower = t.to_ascii_lowercase();
        out.push(Needle {
            bytes: lower.clone().into_bytes(),
            width: 1,
            bounded,
            what: what.clone(),
        });
        out.push(Needle {
            bytes: lower.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            width: 2,
            bounded,
            what: format!("{what} (UTF-16)"),
        });
    }
    out.sort();
    out.dedup();
    out
}

/// Whether `c` continues a name in a path (a letter, a digit, `.`, `_`, `-`).
fn name_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-')
}

/// The character of `width` bytes at `at` in `hay` (an ASCII one; anything else, or none, is no name's).
fn char_at(hay: &[u8], at: usize, width: usize) -> Option<u8> {
    let c = *hay.get(at)?;
    (width == 1 || hay.get(at + 1) == Some(&0)).then_some(c)
}

/// The first place in `hay` where `n` is — for a bounded one, as a path's start.
fn find_needle(hay: &[u8], n: &Needle) -> Option<usize> {
    let mut from = 0;
    while let Some(k) = find(hay.get(from..)?, &n.bytes) {
        let at = from + k;
        let end = at + n.bytes.len();
        let before = at.checked_sub(n.width).and_then(|b| char_at(hay, b, n.width));
        let after = char_at(hay, end, n.width);
        let starts = before.is_none_or(|c| !name_char(c));
        let ends = after.is_none_or(|c| matches!(c, b'/' | b'\\') || !name_char(c));
        if !n.bounded || (starts && ends) {
            return Some(at);
        }
        from = at + n.width;
    }
    None
}

/// A finding: the file, the offset, what was found.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Finding {
    pub(crate) file: PathBuf,
    pub(crate) offset: usize,
    pub(crate) what: String,
}

/// The first place in `hay` (compared lower-cased, ASCII) where `needle` is.
fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    hay.windows(needle.len())
        .position(|w| w.iter().zip(needle).all(|(a, b)| a.to_ascii_lowercase() == *b))
}

/// Every file under `paths` (a file, or a folder walked), read for the build machine's paths.
///
/// # Errors
/// A path not read.
pub(crate) fn scan(root: &Path, paths: &[PathBuf]) -> Result<(usize, Vec<Finding>)> {
    let needles = needles(root);
    let mut files = Vec::new();
    for p in paths {
        walk(p, &mut files)?;
    }
    let mut found = Vec::new();
    for f in &files {
        let bytes = std::fs::read(f).with_context(|| format!("cannot read {}", f.display()))?;
        for n in &needles {
            if let Some(at) = find_needle(&bytes, n) {
                found.push(Finding {
                    file: f.clone(),
                    offset: at,
                    what: n.what.clone(),
                });
                break;
            }
        }
    }
    Ok((files.len(), found))
}

fn walk(p: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let md = std::fs::metadata(p).with_context(|| format!("cannot read {}", p.display()))?;
    if md.is_file() {
        out.push(p.to_path_buf());
        return Ok(());
    }
    let mut entries: Vec<PathBuf> = std::fs::read_dir(p)
        .with_context(|| format!("cannot read {}", p.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    entries.sort();
    for e in entries {
        walk(&e, out)?;
    }
    Ok(())
}

/// The check over `paths`, said as `who`'s: whether nothing was found.
///
/// # Errors
/// A path not read.
pub(crate) fn check(who: &str, root: &Path, paths: &[PathBuf]) -> Result<bool> {
    let (n, found) = scan(root, paths)?;
    for f in &found {
        println!(
            "{who}: FAIL {} at byte {} holds {} (the build machine's path: a build for others must not keep it)",
            f.file.display(),
            f.offset,
            f.what
        );
    }
    if found.is_empty() {
        println!("{who}: no build machine's path in {n} file(s)");
    }
    Ok(found.is_empty())
}

/// `cargo xtask check-paths [PATH…]`: the paths given, else the web build's folder and the desktop's
/// packages where they are.
pub(crate) fn command(root: &Path, args: &[String]) -> Result<bool> {
    let paths: Vec<PathBuf> = if args.is_empty() {
        let mut v = vec![root.join(DEFAULT_OUT)];
        if let Ok(t) = crate::util::workspace::target_dir(root) {
            v.push(t.join("desktop"));
        }
        v.into_iter().filter(|p| p.exists()).collect()
    } else {
        args.iter().map(PathBuf::from).collect()
    };
    if paths.is_empty() {
        println!(
            "check-paths: nothing built to read (give PATH…, or build with `cargo xtask web` or `desktop --bundle`)"
        );
        return Ok(true);
    }
    check("check-paths", root, &paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    #[test]
    fn a_path_is_found_in_any_case_and_in_utf16() {
        assert_eq!(find(b"xx C:\\USERS\\Someone\\.cargo", b"c:\\users\\someone\\"), Some(3));
        assert_eq!(find(b"abc", b"abcd"), None);
        let wide: Vec<u8> = "/home/someone/".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut hay = b"..".to_vec();
        hay.extend("/HOME/Someone/x".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(find(&hay, &wide), Some(2));
    }

    /// A container's short paths (`/src`, `/root`) count only as a path's start: the remapped tree and a chunk named
    /// after them are no leak (the local stack's build).
    #[test]
    fn a_short_path_counts_only_where_a_path_starts() {
        let repo = |w: usize| Needle {
            bytes: if w == 1 {
                b"/src".to_vec()
            } else {
                "/src".encode_utf16().flat_map(u16::to_le_bytes).collect()
            },
            width: w,
            bounded: true,
            what: String::new(),
        };
        let n = repo(1);
        for clean in [
            &b"at /ngfxe/src/emulator/x.rs"[..],
            b"./assets/src-0lhO6lIA.js",
            b"/srcs/x",
            b"x/src",
        ] {
            assert_eq!(find_needle(clean, &n), None, "{}", String::from_utf8_lossy(clean));
        }
        for leak in [&b"at /src/emulator/x.rs"[..], b"\"/src\"", b"file:///src/x", b"/src"] {
            assert!(find_needle(leak, &n).is_some(), "{}", String::from_utf8_lossy(leak));
        }
        let wide = |s: &str| -> Vec<u8> { s.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        assert_eq!(find_needle(&wide("/ngfxe/src/a"), &repo(2)), None);
        assert_eq!(find_needle(&wide(" /src/a"), &repo(2)), Some(2));
        // a later true leak is found after an earlier false one
        assert_eq!(find_needle(b"/ngfxe/src/a /src/b", &n), Some(13));
    }

    #[test]
    fn the_flags_remap_the_home_first_and_the_repository_after() {
        let root = crate::util::tree::repo_root();
        let flags = remap_flags(&root, true);
        let at = |to: &str| flags.iter().position(|f| f.ends_with(&format!("={to}")));
        assert!(at("/ngfxe").is_some(), "{flags:?}");
        if let (Some(home), Some(cargo)) = (at("~"), at("/cargo")) {
            assert!(
                home < cargo,
                "the most general first: rustc applies the last that matches"
            );
        }
        assert_eq!(flags.last().map(String::as_str), Some("-Clink-arg=/PDBALTPATH:%_PDB%"));
    }

    #[test]
    fn a_built_file_with_the_home_in_it_fails_and_a_clean_one_passes() {
        let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) else {
            return;
        };
        let scratch = TempDir::new("host-paths").unwrap();
        let dir = scratch.path().to_path_buf();
        let dirty = dir.join("dirty.wasm");
        let clean = dir.join("clean.wasm");
        let mut bytes = b"\0asm panicked at ".to_vec();
        bytes.extend(PathBuf::from(&home).join(".cargo").display().to_string().as_bytes());
        std::fs::write(&dirty, &bytes).unwrap();
        std::fs::write(&clean, b"\0asm panicked at /cargo/registry/src/x.rs").unwrap();
        let (n, found) = scan(&crate::util::tree::repo_root(), std::slice::from_ref(&dir)).unwrap();
        assert_eq!(n, 2);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].file, dirty);
    }
}
