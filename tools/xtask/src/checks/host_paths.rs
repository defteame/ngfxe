// SPDX-License-Identifier: MPL-2.0

//! **No build machine's paths in what ships**: a binary carries its build's paths (a panic's location, a crate's
//! `file!()`, `C:\Users\<user>\.cargo\registry\…`), and with them the machine's home and its user's name. Cargo's
//! `trim-paths` is not stable on the pinned toolchain, so xtask **remaps the paths at run time** ([`remap`],
//! [`remap_android`]) for every build it makes for others: the web modules (`ship::web`), the desktop's release
//! programs and packages (`ship::desktop`) and the Android app's library (`ship::android`). Remapped, in this order
//! (rustc applies the last that matches): the home → `~`; `CARGO_HOME` → `/cargo`; `RUSTUP_HOME` → `/rustup`; the
//! toolchain's sysroot → `/rustup/toolchain`; the Android app's tools → `/android`; the repository → `/ngfxe`; the
//! target directory → `/target`. On Windows' MSVC linker the program's PDB is named by its file name alone
//! (`/PDBALTPATH:%_PDB%`), not the folder it was linked in. The C compiler of the Android library's one C crate is told
//! the same. The flags join any the caller set (`CARGO_ENCODED_RUSTFLAGS`, else `RUSTFLAGS`). And `NGFXE_FOR_OTHERS` is
//! set at the build, so `ngfxe-host` bakes no repository path into the program (`ngfxe_host::roots::repository` is
//! `None`: a program a person installs looks beside no tree).
//!
//! **The check** ([`scan`], `cargo xtask check-paths [PATH…]`, and the end of `web build` and `desktop --bundle`):
//! every file under the paths given is read for the build machine's home directory — as written, with either
//! separator, in any case — and for the user's name as a path's folder (`\Users\<user>\`, `/home/<user>/`, `\<user>\`,
//! `/<user>/`) and for the repository's path, in UTF-8 and in UTF-16 (a Windows program's resources); one found fails
//! the build, naming the file and its offset. The home and the repository count only as a path's start, not after or
//! before a name's character (`/ngfxe/src/…` is the remapped tree, `src-….js` a chunk), so a short path (a container's
//! `/src`) finds what it should alone. A bare name outside a path is not looked for: it would match the repository's
//! own address and ordinary words. A compressed payload is read as it is: the programs are scanned before they are
//! packed. An Android app (`.apk`) is read as it is and then entry by entry, unpacked, since its Java half and its
//! compiled resources are made as it is packed.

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
/// build for the browser; `more`: the compiler's further flags.
pub(crate) fn remap(cmd: &mut Command, root: &Path, wasm: bool, more: Vec<String>) {
    let flags = remap_flags(root, !wasm && cfg!(all(windows, target_env = "msvc")));
    remap_with(cmd, [flags, more].concat());
}

/// [`remap`] for the Android app's library, its tools in `tools`; `cflags`: the variable its C code takes its flags
/// from.
pub(crate) fn remap_android(cmd: &mut Command, root: &Path, tools: &Path, cflags: &str, more: Vec<String>) {
    let mut m = mappings(root);
    // before the repository, whose target directory may hold them
    let at = m.iter().position(|(_, to)| *to == "/ngfxe").unwrap_or(m.len());
    m.insert(at, (tools.to_path_buf(), "/android"));
    let of = |flag: &str| -> Vec<String> {
        m.iter()
            .map(|(from, to)| format!("{flag}={}={to}", from.display()))
            .collect()
    };
    cmd.env(cflags, of("-ffile-prefix-map").join(" "));
    remap_with(cmd, [of("--remap-path-prefix"), more].concat());
}

fn remap_with(cmd: &mut Command, more: Vec<String>) {
    cmd.env(FOR_OTHERS, "1");
    let mut flags: Vec<String> = match std::env::var("CARGO_ENCODED_RUSTFLAGS") {
        Ok(v) if !v.is_empty() => v.split('\u{1f}').map(str::to_owned).collect(),
        _ => std::env::var("RUSTFLAGS")
            .ok()
            .map(|v| v.split_whitespace().map(str::to_owned).collect())
            .unwrap_or_default(),
    };
    flags.extend(more);
    cmd.env_remove("RUSTFLAGS")
        .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\u{1f}"));
}

/// The build-time variable that keeps the repository's path out of a program (`ngfxe_host::roots::FOR_OTHERS_VAR`).
const FOR_OTHERS: &str = "NGFXE_FOR_OTHERS";

/// Where `web` builds when no `--out` is given.
pub(crate) const DEFAULT_OUT: &str = "target/web";

/// One thing [`scan`] looks for: its bytes (folded byte by byte to ASCII lower case, as the files read are), its width
/// (1: UTF-8, 2: UTF-16), whether it counts only as a path's start, and what it is for the report.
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
    needles_of(texts(
        var("USERPROFILE").or_else(|| var("HOME")).as_deref(),
        var("USERNAME").or_else(|| var("USER")).as_deref(),
        &root.display().to_string(),
    ))
}

/// The texts [`needles`] looks for — (text, a path's start only, what) — for a home, a user's name and a repository's
/// path.
fn texts(home: Option<&str>, user: Option<&str>, repo: &str) -> Vec<(String, bool, String)> {
    let mut text: Vec<(String, bool, String)> = Vec::new();
    if let Some(h) = home {
        let h = h.trim_end_matches(['\\', '/']).to_owned();
        if h.len() > 1 {
            text.push((h.replace('/', "\\"), true, String::from("the home directory")));
            text.push((h.replace('\\', "/"), true, String::from("the home directory")));
        }
    }
    if let Some(u) = user {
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
    let repo = repo.trim_end_matches(['\\', '/']);
    if repo.len() > 3 {
        text.push((repo.replace('/', "\\"), true, String::from("the repository's path")));
        text.push((repo.replace('\\', "/"), true, String::from("the repository's path")));
    }
    text
}

/// The needles of `text` (text, a path's start only, what): each in UTF-8 and in UTF-16, its bytes folded as a file's
/// are. The folding is byte by byte after the encoding, so a UTF-16 unit with a byte in `A`-`Z` (a CJK character, a
/// Cyrillic `с`, U+0441) still meets the file's folded copy.
fn needles_of(text: Vec<(String, bool, String)>) -> Vec<Needle> {
    let mut out = Vec::new();
    for (t, bounded, what) in text {
        let lower = t.to_ascii_lowercase();
        out.push(Needle {
            bytes: lower.clone().into_bytes().to_ascii_lowercase(),
            width: 1,
            bounded,
            what: what.clone(),
        });
        out.push(Needle {
            bytes: lower
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .map(|b| b.to_ascii_lowercase())
                .collect(),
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

/// The first place in `hay` where `n` is — for a bounded one, as a path's start — where `next(from)` is the first place
/// at or after `from` that holds `n`'s bytes (compared folded). A place that is no path's start is passed by one
/// character, so a later, overlapping one is still seen.
fn find_needle(hay: &[u8], n: &Needle, next: impl Fn(usize) -> Option<usize>) -> Option<usize> {
    let mut from = 0;
    while let Some(at) = next(from) {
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

/// The first of `needles` in `hay`, in their order, and where; `finders` searches each needle's bytes (memmem, a
/// substring search that finds every place, overlapping ones too) in one folded copy of the file. The folding is
/// ASCII's, byte by byte, as each needle's bytes are; the boundaries are read in `hay` itself, the same characters for
/// [`name_char`] either way.
fn first_in<'n>(hay: &[u8], needles: &'n [Needle], finders: &[memchr::memmem::Finder<'_>]) -> Option<(usize, &'n str)> {
    let lower = hay.to_ascii_lowercase();
    needles.iter().zip(finders).find_map(|(n, finder)| {
        let next = |from: usize| {
            if n.bytes.is_empty() {
                return None;
            }
            lower.get(from..).and_then(|rest| finder.find(rest)).map(|k| from + k)
        };
        find_needle(hay, n, next).map(|at| (at, n.what.as_str()))
    })
}

/// Words no build for others may hold, each with what it is: what is found is said by its kind alone.
pub(crate) struct Words(Vec<Needle>);

impl Words {
    /// What the machine is called and the address its commits carry.
    pub(crate) fn of_this_machine(root: &Path) -> Words {
        let said =
            |program: &str, args: &[&str]| crate::util::process::run_capture(root, program, args).unwrap_or_default();
        let name = said("hostname", &[]);
        let name = name.trim().trim_end_matches(".local").to_owned();
        let address = said("git", &["config", "user.email"]).trim().to_owned();
        Words::of([("the machine's name", name), ("the address of its commits", address)])
    }

    pub(crate) fn of<S: Into<String>>(words: impl IntoIterator<Item = (&'static str, S)>) -> Words {
        let words = words.into_iter().map(|(what, w)| (w.into(), false, what.to_owned()));
        // a short or common word is in every program
        Words(needles_of(
            words.filter(|(w, _, _)| w.len() > 5 && w != "localhost").collect(),
        ))
    }

    /// The kind of the first of them that `bytes` hold, in any case, in UTF-8 or UTF-16.
    pub(crate) fn first_in(&self, bytes: &[u8]) -> Option<&str> {
        let finders: Vec<_> = self.0.iter().map(|n| memchr::memmem::Finder::new(&n.bytes)).collect();
        first_in(bytes, &self.0, &finders).map(|(_, what)| what)
    }
}

/// A finding: the file, the offset, what was found.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Finding {
    pub(crate) file: PathBuf,
    pub(crate) offset: usize,
    pub(crate) what: String,
}

/// Every file under `paths` (a file, or a folder walked), read for the build machine's paths.
///
/// # Errors
/// A path not read.
pub(crate) fn scan(root: &Path, paths: &[PathBuf]) -> Result<(usize, Vec<Finding>)> {
    scan_for(&needles(root), paths)
}

/// [`scan`] for `needles`: each file read once and named by the first needle found in it.
fn scan_for(needles: &[Needle], paths: &[PathBuf]) -> Result<(usize, Vec<Finding>)> {
    let mut files = Vec::new();
    for p in paths {
        walk(p, &mut files)?;
    }
    let finders: Vec<memchr::memmem::Finder<'_>> =
        needles.iter().map(|n| memchr::memmem::Finder::new(&n.bytes)).collect();
    let mut found = Vec::new();
    for f in &files {
        let bytes = std::fs::read(f).with_context(|| format!("cannot read {}", f.display()))?;
        if let Some((offset, what)) = first_in(&bytes, needles, &finders) {
            found.push(Finding {
                file: f.clone(),
                offset,
                what: what.to_owned(),
            });
        }
        if f.extension().is_some_and(|e| e.eq_ignore_ascii_case("apk")) {
            let of = || format!("{}: its entries", f.display());
            let entries = ngfxe_zip::members(&bytes, &crate::util::tools::ZIP).with_context(of)?;
            for (name, bytes) in entries {
                if let Some((offset, what)) = first_in(&bytes, needles, &finders) {
                    found.push(Finding {
                        file: f.join(name),
                        offset,
                        what: what.to_owned(),
                    });
                }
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
    use ngfxe_testkit::rng::Rng;
    use ngfxe_testkit::scratch::TempDir;

    /// The search the scan made before memmem, kept as the oracle: the first place in `hay` (compared lower-cased,
    /// ASCII) where `needle` is.
    fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
        if needle.is_empty() || hay.len() < needle.len() {
            return None;
        }
        hay.windows(needle.len())
            .position(|w| w.iter().zip(needle).all(|(a, b)| a.to_ascii_lowercase() == *b))
    }

    /// [`first_in`] through the oracle's search, the loop and the boundaries the scan's own.
    fn oracle_first<'n>(hay: &[u8], needles: &'n [Needle]) -> Option<(usize, &'n str)> {
        needles.iter().find_map(|n| {
            let next = |from: usize| hay.get(from..).and_then(|rest| find(rest, &n.bytes)).map(|k| from + k);
            find_needle(hay, n, next).map(|at| (at, n.what.as_str()))
        })
    }

    /// The scan's own search for one needle.
    fn found(hay: &[u8], n: &Needle) -> Option<usize> {
        let finders = [memchr::memmem::Finder::new(&n.bytes)];
        first_in(hay, std::slice::from_ref(n), &finders).map(|(at, _)| at)
    }

    /// `s` in UTF-16, little-endian.
    fn wide(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn a_path_is_found_in_any_case_and_in_utf16() {
        assert_eq!(find(b"xx C:\\USERS\\Someone\\.cargo", b"c:\\users\\someone\\"), Some(3));
        assert_eq!(find(b"abc", b"abcd"), None);
        let mut hay = b"..".to_vec();
        hay.extend(wide("/HOME/Someone/x"));
        assert_eq!(find(&hay, &wide("/home/someone/")), Some(2));
        // the scan's own search finds the same
        let n = |bytes: Vec<u8>, width: usize| Needle {
            bytes,
            width,
            bounded: false,
            what: String::new(),
        };
        assert_eq!(
            found(
                b"xx C:\\USERS\\Someone\\.cargo",
                &n(b"c:\\users\\someone\\".to_vec(), 1)
            ),
            Some(3)
        );
        assert_eq!(found(b"abc", &n(b"abcd".to_vec(), 1)), None);
        assert_eq!(found(&hay, &n(wide("/home/someone/"), 2)), Some(2));
    }

    /// A container's short paths (`/src`, `/root`) count only as a path's start: the remapped tree and a chunk named
    /// after them are no leak (the local stack's build).
    #[test]
    fn a_short_path_counts_only_where_a_path_starts() {
        let repo = |w: usize| Needle {
            bytes: if w == 1 { b"/src".to_vec() } else { wide("/src") },
            width: w,
            bounded: true,
            what: String::new(),
        };
        let n = repo(1);
        let both = |hay: &[u8], n: &Needle| {
            let at = found(hay, n);
            assert_eq!(at, oracle_first(hay, std::slice::from_ref(n)).map(|(at, _)| at));
            at
        };
        for clean in [
            &b"at /ngfxe/src/emulator/x.rs"[..],
            b"./assets/src-0lhO6lIA.js",
            b"/srcs/x",
            b"x/src",
        ] {
            assert_eq!(both(clean, &n), None, "{}", String::from_utf8_lossy(clean));
        }
        for leak in [&b"at /src/emulator/x.rs"[..], b"\"/src\"", b"file:///src/x", b"/src"] {
            assert!(both(leak, &n).is_some(), "{}", String::from_utf8_lossy(leak));
        }
        assert_eq!(both(&wide("/ngfxe/src/a"), &repo(2)), None);
        assert_eq!(both(&wide(" /src/a"), &repo(2)), Some(2));
        // a later true leak is found after an earlier false one
        assert_eq!(both(b"/ngfxe/src/a /src/b", &n), Some(13));
    }

    /// The needles as they were made before their UTF-16 bytes were folded: the text folded, then encoded.
    fn needles_folded_before_encoding(text: Vec<(String, bool, String)>) -> Vec<Needle> {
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
                bytes: wide(&lower),
                width: 2,
                bounded,
                what: format!("{what} (UTF-16)"),
            });
        }
        out.sort();
        out.dedup();
        out
    }

    /// A user's name that is not ASCII is found in UTF-8 and in UTF-16, at an even and an odd offset. In UTF-16 a CJK
    /// character (李, U+674E) or a Cyrillic `с` (U+0441) holds a byte in `A`-`Z`, which a file's folded copy never
    /// holds: the needles folded the same way meet it; those folded before their encoding missed it (and the oracle
    /// alone, given the same needles, cannot tell).
    #[test]
    fn a_user_name_beyond_ascii_is_found_in_utf8_and_utf16() {
        for (user, missed_before) in [("李明", true), ("Лиса", true), ("José", false)] {
            let texts = texts(None, Some(user), "/x");
            let needles = needles_of(texts.clone());
            let before = needles_folded_before_encoding(texts);
            let finders: Vec<memchr::memmem::Finder<'_>> =
                needles.iter().map(|n| memchr::memmem::Finder::new(&n.bytes)).collect();
            for pad in [0, 1] {
                for utf16 in [false, true] {
                    let text = format!("at /HOME/{user}/x.rs");
                    let mut hay = vec![b'.'; pad];
                    hay.extend(if utf16 { wide(&text) } else { text.into_bytes() });
                    let at = first_in(&hay, &needles, &finders);
                    assert!(
                        at.is_some_and(|(_, w)| w.ends_with("(UTF-16)") == utf16),
                        "{user}, UTF-16 {utf16}, offset {pad}: {at:?}"
                    );
                    assert_eq!(at, oracle_first(&hay, &needles), "{user}: the oracle, the same needles");
                    assert_eq!(
                        oracle_first(&hay, &before).is_none(),
                        utf16 && missed_before,
                        "{user}, UTF-16 {utf16}: the needles of before"
                    );
                }
            }
        }
    }

    /// The scan's search against the oracle's over generated files: planted needles in mixed case, UTF-8 and UTF-16
    /// at even and odd offsets, names' characters around them (bounded false positives), overlapping and
    /// self-overlapping needles, needles at the very start and end, bytes beyond ASCII beside them. The same findings,
    /// file by file, the same offsets.
    #[test]
    fn the_scan_finds_what_the_oracle_finds() {
        const PIECES: [&str; 22] = [
            "/", "\\", ".", "_", "-", "a", "A", "x", "X", "s", "S", "q", "0", "9", " ", "\"", "é", "с", "李", "aXa",
            "/a/a", "ss",
        ];
        fn text(rng: &mut Rng, lo: u64, hi: u64) -> String {
            let n = rng.range(lo, hi);
            let mut s = String::new();
            for _ in 0..n {
                s.push_str(PIECES[rng.below(PIECES.len() as u64) as usize]);
            }
            s
        }
        let mut rng = Rng::salted(0x5CA7_9A75, 1);
        let mut compared = 0;
        let mut hits = 0;
        // findings by width and offset (UTF-8 even, odd; UTF-16 even, odd), and of the self-overlapping needles
        let mut kinds = [0usize; 4];
        let mut fixed = 0;
        let scratch = TempDir::new("host-paths-oracle").unwrap();
        for case in 0..2000 {
            // a needle set: generated texts, and some that overlap themselves, each bounded or not
            let mut texts: Vec<(String, bool, String)> = Vec::new();
            for i in 0..rng.range(1, 5) {
                let t = text(&mut rng, 1, 4);
                texts.push((t, rng.chance(50), format!("n{i}")));
            }
            for fixed in ["aXa", "/a/a", "ss", "\\s\\"] {
                if rng.chance(30) {
                    texts.push((fixed.to_owned(), rng.chance(50), format!("fixed {fixed}")));
                }
            }
            let needles = needles_of(texts.clone());
            let finders: Vec<memchr::memmem::Finder<'_>> =
                needles.iter().map(|n| memchr::memmem::Finder::new(&n.bytes)).collect();
            // a file: noise, and the needles' texts planted, each in a random case and width
            let mut hay: Vec<u8> = Vec::new();
            if rng.chance(20) {
                hay.extend(texts[0].0.as_bytes());
            }
            for _ in 0..rng.range(0, 7) {
                hay.extend(text(&mut rng, 0, 5).as_bytes());
                if rng.chance(30) {
                    hay.push(rng.u8());
                }
                let t = texts[rng.below(texts.len() as u64) as usize].0.clone();
                let mut cased = String::new();
                for c in t.chars() {
                    cased.push(if rng.chance(50) { c.to_ascii_uppercase() } else { c });
                }
                if rng.chance(40) {
                    hay.extend(wide(&cased));
                } else {
                    hay.extend(cased.as_bytes());
                }
            }
            if rng.chance(20) {
                hay.extend(wide(&texts[texts.len() - 1].0));
            }
            let new = first_in(&hay, &needles, &finders);
            assert_eq!(
                new,
                oracle_first(&hay, &needles),
                "case {case}: {texts:?} in {:?}",
                String::from_utf8_lossy(&hay)
            );
            compared += 1;
            hits += usize::from(new.is_some());
            if let Some((at, what)) = new {
                let utf16 = what.ends_with("(UTF-16)");
                kinds[usize::from(utf16) * 2 + at % 2] += 1;
                fixed += usize::from(what.starts_with("fixed "));
            }
            if case % 200 == 0 {
                // the scan itself over files, against the oracle file by file
                let dir = scratch.path().join(format!("c{case}"));
                std::fs::create_dir_all(&dir).unwrap();
                let mut expected = Vec::new();
                for k in 0..4 {
                    let f = dir.join(format!("f{k}.bin"));
                    let bytes: Vec<u8> = hay.iter().skip(k).copied().chain(rng.bytes(k)).collect();
                    std::fs::write(&f, &bytes).unwrap();
                    if let Some((offset, what)) = oracle_first(&bytes, &needles) {
                        expected.push(Finding {
                            file: f,
                            offset,
                            what: what.to_owned(),
                        });
                    }
                }
                let (n, got) = scan_for(&needles, std::slice::from_ref(&dir)).unwrap();
                assert_eq!(n, 4);
                assert_eq!(got, expected, "case {case}");
            }
        }
        assert_eq!(compared, 2000);
        assert!(
            kinds.iter().all(|&k| k >= 20) && fixed >= 20,
            "too few of a kind: {kinds:?}, {fixed}"
        );
        assert!(
            hits > 500 && hits < 2000,
            "the files find something often, not always: {hits}"
        );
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

    /// A path in a compressed entry of an app is found, and the entry named; a clean entry is not.
    #[test]
    fn an_app_is_read_entry_by_entry() {
        let root = crate::util::tree::repo_root();
        let planted = format!("made in {} by a test; ", root.display()).repeat(40);
        let app = ngfxe_zip::write(
            &[("classes.dex", planted.as_bytes()), ("assets/a.js", b"a page's file")],
            ngfxe_zip::Options {
                method: ngfxe_zip::Method::DeflateIfSmaller,
                utf8: true,
            },
            ngfxe_zip::DosTime::EARLIEST,
        )
        .unwrap();
        let scratch = TempDir::new("host-paths-app").unwrap();
        for (name, found_in) in [("app.apk", vec!["app.apk/classes.dex"]), ("app.zip", vec![])] {
            let file = scratch.path().join(name);
            std::fs::write(&file, &app).unwrap();
            let (_, found) = scan(&root, std::slice::from_ref(&file)).unwrap();
            let named: Vec<PathBuf> = found.into_iter().map(|f| f.file).collect();
            let wanted: Vec<PathBuf> = found_in.iter().map(|f| scratch.path().join(f)).collect();
            assert_eq!(named, wanted, "{name}");
        }
    }

    /// The Android library's build is told of every path of this machine's, its tools' too, in Rust and in C.
    #[test]
    fn the_android_build_remaps_its_tools_as_well() {
        let root = crate::util::tree::repo_root();
        let mut c = crate::util::process::cargo();
        remap_android(&mut c, &root, Path::new("/some/tools"), "CFLAGS_x", Vec::new());
        let var = |k: &str| {
            c.get_envs()
                .find(|(n, _)| *n == k)
                .and_then(|(_, v)| v)
                .map(|v| v.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let (rust, native) = (var("CARGO_ENCODED_RUSTFLAGS"), var("CFLAGS_x"));
        for (from, to) in [
            (root.display().to_string(), "/ngfxe"),
            ("/some/tools".to_owned(), "/android"),
        ] {
            assert!(rust.contains(&format!("--remap-path-prefix={from}={to}")), "{rust}");
            assert!(native.contains(&format!("-ffile-prefix-map={from}={to}")), "{native}");
        }
        assert!(!rust.contains("PDBALTPATH"), "no flag of another linker's: {rust}");
        assert_eq!(var(FOR_OTHERS), "1");
    }
}
