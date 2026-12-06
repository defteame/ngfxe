// SPDX-License-Identifier: MPL-2.0

//! `corpus manifest|verify`: SHA-256 manifests in the corpus's `SHA256SUMS` form — coreutils binary mode, one line per
//! file, `<64 lower-case hex> *./posix/relative/path`, sorted by path, which `sha256sum -c` checks on any host; the
//! test kit's `sums` reads and writes them (the format's one reader and writer).
//!
//! `manifest` walks a folder in order, passes over symbolic links (counted), leaves out what an `--exclude GLOB`
//! matches (the relative path or the base name, by the test kit's globs) and never hashes the manifest's own file; it
//! never writes inside a git work tree, nor over a file unless `--replace`. `verify` hashes every entry (to the first
//! bad one under `--fast-fail`), names each failed, missing or unreadable file and lists the files the manifest does
//! not cover; a manifest line that is not a SHA-256 line is an error, never skipped. Exit codes, xtask's: 0, 1 (a file
//! failed, is missing or did not read), 2 (the command line, a bad manifest, an output refused, a root that is not a
//! folder), 77 (no corpus to verify; 1 under `NGFXE_REQUIRE_CORPUS`).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ngfxe_digest::Hex;
use ngfxe_host::files::{inside_git_tree, process_tmp, sha256_file, under, write_atomic};
use ngfxe_testkit::glob::glob_match;
use ngfxe_testkit::sums::{self, Sha256Sums, SumError};

use crate::util;

const USAGE: &str = "usage: cargo xtask corpus manifest ROOT -o|--out SUMS [--exclude GLOB]... [--replace]\n       \
                     cargo xtask corpus verify [ROOT] [--sums SUMS] [--fast-fail] [--exclude GLOB]...";

/// The corpus's own manifests, which are never in themselves: passed over by `verify`'s walk.
const OWN: [&str; 2] = ["SHA256SUMS", "SHA256SUMS.*"];

/// How many files the manifest does not cover `verify` names; the rest are counted.
const EXTRA_SHOWN: usize = 20;

/// Why a command stopped short of its verdict.
#[derive(Debug)]
enum Stop {
    /// The command line, a bad or unreadable manifest, an output refused, a root that is not a folder: exit 2.
    Error(String),
    /// No corpus to verify: exit 77, 1 under `NGFXE_REQUIRE_CORPUS`.
    NoCorpus,
}

/// A command's arguments: `manifest`'s and `verify`'s, each taking its own.
#[derive(Debug, Default)]
struct Args {
    root: Option<PathBuf>,
    /// `manifest -o|--out`.
    out: Option<PathBuf>,
    /// `verify --sums`.
    sums: Option<PathBuf>,
    exclude: Vec<String>,
    /// `manifest --replace`.
    replace: bool,
    /// `verify --fast-fail`.
    fast_fail: bool,
}

impl Args {
    fn parse(args: &[String], verify: bool) -> Result<Args, Stop> {
        let mut a = Args::default();
        let mut it = args.iter();
        while let Some(arg) = it.next() {
            let mut value = || {
                it.next()
                    .cloned()
                    .ok_or_else(|| Stop::Error(format!("{arg} needs a value\n{USAGE}")))
            };
            match arg.as_str() {
                "--exclude" => a.exclude.push(value()?),
                "-o" | "--out" if !verify => a.out = Some(PathBuf::from(value()?)),
                "--replace" if !verify => a.replace = true,
                "--sums" if verify => a.sums = Some(PathBuf::from(value()?)),
                "--fast-fail" if verify => a.fast_fail = true,
                s if !s.starts_with('-') && a.root.is_none() => a.root = Some(PathBuf::from(s)),
                _ => return Err(Stop::Error(format!("unexpected argument `{arg}`\n{USAGE}"))),
            }
        }
        Ok(a)
    }
}

/// `cargo xtask corpus manifest|verify …`: xtask's exit codes.
pub(crate) fn command(repo: &Path, rest: &[String]) -> ExitCode {
    let done = match rest.split_first() {
        Some((verb, args)) if verb == "manifest" => Args::parse(args, false).and_then(|a| manifest(&a)),
        Some((verb, args)) if verb == "verify" => Args::parse(args, true).and_then(|a| verify(repo, &a)),
        _ => Err(Stop::Error(USAGE.to_owned())),
    };
    match done {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(Stop::Error(why)) => {
            eprintln!("corpus: {why}");
            ExitCode::from(2)
        }
        Err(Stop::NoCorpus) => {
            eprintln!("corpus: no corpus (NGFXE_CORPUS, or ngfxe-corpus beside the repository)");
            ExitCode::from(if ngfxe_host::roots::require_inputs() { 1 } else { 77 })
        }
    }
}

/// `manifest ROOT -o SUMS`: its lines printed; whether every file was hashed.
fn manifest(a: &Args) -> Result<bool, Stop> {
    let (Some(root), Some(out)) = (&a.root, &a.out) else {
        return Err(Stop::Error(USAGE.to_owned()));
    };
    let w = write_manifest(root, out, &a.exclude, a.replace).map_err(Stop::Error)?;
    for e in &w.errors {
        eprintln!("  UNREADABLE  {e}");
    }
    if let Some(first) = w.links.first() {
        eprintln!(
            "corpus: {} entries skipped (symbolic links); first: {first}",
            w.links.len()
        );
    }
    println!(
        "wrote {}: {} entries, {} bytes, {} errors",
        out.display(),
        w.entries,
        w.bytes,
        w.errors.len()
    );
    Ok(w.errors.is_empty())
}

/// `verify [ROOT] [--sums SUMS]`: its lines printed; whether every entry is as its manifest says.
fn verify(repo: &Path, a: &Args) -> Result<bool, Stop> {
    let root = match &a.root {
        Some(r) => r.clone(),
        None => util::roots::corpus_root(repo)
            .map_err(|e| Stop::Error(format!("{e:#}")))?
            .ok_or(Stop::NoCorpus)?,
    };
    if !root.is_dir() {
        return Err(Stop::Error(format!("root is not a directory: {}", root.display())));
    }
    let sums_path = a.sums.clone().unwrap_or_else(|| root.join("SHA256SUMS"));
    let sums = read_sums(&sums_path).map_err(Stop::Error)?;
    let mut exclude: Vec<String> = OWN.iter().map(|s| (*s).to_owned()).collect();
    exclude.extend(rel_under(&root, &sums_path));
    exclude.extend(a.exclude.iter().cloned());
    let c = check(&root, &sums, a.fast_fail, &exclude);
    for l in c.lines() {
        println!("{l}");
    }
    Ok(c.passed())
}

/// A manifest read whole, or a line saying why not: where it does not read, or which line is not a SHA-256 line.
fn read_sums(path: &Path) -> Result<Sha256Sums, String> {
    sums::load(path).map_err(|e| match e {
        SumError::BadLine(n, why) => format!("{}: manifest line {n}: {why}", path.display()),
        other => format!("cannot read manifest {other}"),
    })
}

/// Whether `rel` (a relative `/`-separated path) or its base name matches one of `exclude`.
fn excluded(rel: &str, exclude: &[String]) -> bool {
    let base = rel.rsplit('/').next().unwrap_or(rel);
    exclude.iter().any(|p| glob_match(p, rel) || glob_match(p, base))
}

/// A walk's files, `(relative /-separated path, host path)`, and the entries it passed over.
type Walked = (Vec<(String, PathBuf)>, Vec<String>);

/// Every file under `root` but those `exclude` matches, `(relative /-separated path, host path)`, sorted by the
/// relative path; second, the symbolic links passed over (and any entry whose kind does not read).
fn walk(root: &Path, exclude: &[String]) -> Result<Walked, String> {
    let mut files = Vec::new();
    let mut passed = Vec::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, rel)) = stack.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .filter_map(Result::ok)
            .collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for e in entries {
            let name = e.file_name().to_string_lossy().into_owned();
            let r = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            if excluded(&r, exclude) {
                continue;
            }
            match e.file_type() {
                Ok(t) if t.is_symlink() => passed.push(r),
                Ok(t) if t.is_dir() => stack.push((e.path(), r)),
                Ok(_) => files.push((r, e.path())),
                Err(_) => passed.push(r),
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok((files, passed))
}

/// Where `path` lies under `root`, `/`-separated, both taken canonically (`path` itself need not exist yet).
fn rel_under(root: &Path, path: &Path) -> Option<String> {
    let root = root.canonicalize().ok()?;
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let at = dir.canonicalize().ok()?.join(path.file_name()?);
    Some(at.strip_prefix(&root).ok()?.to_string_lossy().replace('\\', "/"))
}

/// What `manifest` wrote.
#[derive(Debug)]
struct Written {
    /// The lines written.
    entries: usize,
    /// Their files' bytes.
    bytes: u64,
    /// The files that did not read, each with why.
    errors: Vec<String>,
    /// The symbolic links passed over.
    links: Vec<String>,
}

/// Hashes every file under `root` into the manifest `out`: never itself or its temporary, wherever it
/// sits in the tree.
fn write_manifest(root: &Path, out: &Path, exclude: &[String], replace: bool) -> Result<Written, String> {
    if !root.is_dir() {
        return Err(format!("root is not a directory: {}", root.display()));
    }
    let mut exclude = exclude.to_vec();
    if let Some(rel) = rel_under(root, out) {
        exclude.push(format!("{rel}.tmp-*"));
        exclude.push(rel);
    }
    let (files, links) = walk(root, &exclude)?;
    let mut text = String::new();
    let mut bytes = 0u64;
    let mut errors = Vec::new();
    for (rel, p) in &files {
        match sha256_file(p) {
            Ok(d) => {
                bytes = bytes.saturating_add(std::fs::metadata(p).map_or(0, |m| m.len()));
                text.push_str(&sums::line(rel, &d));
                text.push('\n');
            }
            Err(e) => errors.push(format!("{rel}: {e}")),
        }
    }
    write(out, text.as_bytes(), replace)?;
    Ok(Written {
        entries: files.len().saturating_sub(errors.len()),
        bytes,
        errors,
        links,
    })
}

/// Writes the manifest: never inside a git work tree, never over a file unless `replace`; through the temporary
/// sibling `out.tmp-<pid>` and a rename.
fn write(out: &Path, bytes: &[u8], replace: bool) -> Result<(), String> {
    let dir = out
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if inside_git_tree(dir) {
        return Err(format!(
            "refusing to write {}: it is inside a git work tree",
            out.display()
        ));
    }
    if out.exists() && !replace {
        return Err(format!("{} exists (--replace to replace it)", out.display()));
    }
    write_atomic(out, &process_tmp(out), bytes).map_err(|e| e.to_string())
}

/// What `verify` found.
#[derive(Debug, Default)]
struct Checked {
    /// The manifest's entries.
    entries: usize,
    ok: usize,
    failed: usize,
    missing: usize,
    unreadable: usize,
    /// A line (or three) for each entry that is not as listed, in the manifest's order.
    failures: Vec<String>,
    /// The files under the root the manifest does not cover.
    extra: Vec<String>,
    /// Stopped at the first bad entry (`--fast-fail`).
    stopped: bool,
}

impl Checked {
    fn bad(&self) -> usize {
        self.failed + self.missing + self.unreadable
    }

    fn passed(&self) -> bool {
        self.bad() == 0
    }

    /// What `verify` prints: each failure, the first extra files, then the counts.
    fn lines(&self) -> Vec<String> {
        let mut out = self.failures.clone();
        out.extend(self.extra.iter().take(EXTRA_SHOWN).map(|e| format!("EXTRA    ./{e}")));
        if self.extra.len() > EXTRA_SHOWN {
            out.push(format!("... and {} more", self.extra.len() - EXTRA_SHOWN));
        }
        let mut summary = format!(
            "{} OK, {} FAILED, {} MISSING, {} UNREADABLE, {} EXTRA",
            self.ok,
            self.failed,
            self.missing,
            self.unreadable,
            self.extra.len()
        );
        if self.stopped {
            summary.push_str(&format!(
                "  [fast-fail: stopped after {} of {}]",
                self.ok + self.bad(),
                self.entries
            ));
        }
        out.push(summary);
        out
    }
}

/// Hashes `root`'s files against `sums`, entry by entry in path order (to the first bad one when `fast_fail`), and
/// walks `root` for the files `sums` does not cover (`exclude` passed over).
fn check(root: &Path, sums: &Sha256Sums, fast_fail: bool, exclude: &[String]) -> Checked {
    let mut c = Checked {
        entries: sums.len(),
        ..Checked::default()
    };
    for (rel, want) in sums.entries() {
        let p = under(root, rel);
        if !p.is_file() {
            c.missing += 1;
            c.failures.push(format!("MISSING  ./{rel}"));
        } else {
            match sha256_file(&p) {
                Ok(got) if &got == want => c.ok += 1,
                Ok(got) => {
                    c.failed += 1;
                    c.failures.push(format!(
                        "FAILED   ./{rel}\n    want {}\n    got  {}",
                        Hex(want),
                        Hex(&got)
                    ));
                }
                Err(e) => {
                    c.unreadable += 1;
                    c.failures.push(format!("UNREADABLE ./{rel}: {e}"));
                }
            }
        }
        if fast_fail && !c.passed() {
            break;
        }
    }
    c.stopped = fast_fail && !c.passed();
    let known: BTreeSet<&str> = sums.entries().map(|(r, _)| r).collect();
    if let Ok((seen, _)) = walk(root, exclude) {
        c.extra = seen
            .into_iter()
            .map(|(r, _)| r)
            .filter(|r| !known.contains(r.as_str()))
            .collect();
    }
    c
}

#[cfg(test)]
mod tests {
    use ngfxe_digest::sha256_hex;
    use ngfxe_testkit::scratch::TempDir;
    use ngfxe_testkit::sums::Sha256Sums;

    use super::{Args, Stop, check, read_sums, write_manifest};
    use crate::util;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| (*s).to_owned()).collect()
    }

    /// A tree of three files in two folders.
    fn tree(t: &TempDir) -> std::path::PathBuf {
        let root = t.path().join("tree");
        std::fs::create_dir_all(root.join("b/c")).unwrap();
        std::fs::write(root.join("a.bin"), b"alpha").unwrap();
        std::fs::write(root.join("b/c/z.txt"), b"zulu").unwrap();
        std::fs::write(root.join("b/y.dat"), b"yankee").unwrap();
        root
    }

    #[test]
    fn a_manifest_is_the_trees_files_sorted_in_the_corpus_form() {
        let t = TempDir::new("xtask-corpus-manifest").unwrap();
        let root = tree(&t);
        let sums = t.path().join("SUMS");
        let w = write_manifest(&root, &sums, &[], false).unwrap();
        assert_eq!((w.entries, w.bytes, w.errors.len()), (3, 15, 0));
        let text = std::fs::read_to_string(&sums).unwrap();
        let want = format!(
            "{} *./a.bin\n{} *./b/c/z.txt\n{} *./b/y.dat\n",
            sha256_hex(b"alpha"),
            sha256_hex(b"zulu"),
            sha256_hex(b"yankee")
        );
        assert_eq!(text, want);
        assert_eq!(
            Sha256Sums::parse(&text).unwrap().len(),
            3,
            "the test kit's reader reads it"
        );
        let e = write_manifest(&root, &sums, &[], false).unwrap_err();
        assert!(e.ends_with("exists (--replace to replace it)"), "{e}");
        write_manifest(&root, &sums, &[], true).unwrap();
        // the manifest inside the tree is not in itself; an excluded base name or folder is left out
        let inside = root.join("SHA256SUMS");
        write_manifest(&root, &inside, &["*.dat".to_owned()], false).unwrap();
        let text = std::fs::read_to_string(&inside).unwrap();
        assert!(text.contains("./a.bin") && text.contains("./b/c/z.txt"), "{text}");
        assert!(!text.contains("SHA256SUMS") && !text.contains("y.dat"), "{text}");
        let w = write_manifest(&root, &t.path().join("S2"), &["b/**".to_owned()], false).unwrap();
        assert_eq!(w.entries, 2, "a.bin and SHA256SUMS");
        assert!(write_manifest(&t.path().join("none"), &t.path().join("S3"), &[], false).is_err());
    }

    #[test]
    fn a_manifest_is_never_written_inside_a_git_work_tree() {
        let t = TempDir::new("xtask-corpus-git").unwrap();
        let root = tree(&t);
        let inside = util::tree::repo_root().join("target").join("xtask-corpus-refused.sums");
        let e = write_manifest(&root, &inside, &[], false).unwrap_err();
        assert!(e.contains("git work tree"), "{e}");
        assert!(!inside.exists(), "nothing written");
    }

    #[test]
    fn verify_names_a_changed_a_missing_and_an_extra_file() {
        let t = TempDir::new("xtask-corpus-verify").unwrap();
        let root = tree(&t);
        let path = t.path().join("SUMS");
        write_manifest(&root, &path, &[], false).unwrap();
        let sums = read_sums(&path).unwrap();
        let c = check(&root, &sums, false, &[]);
        assert!(c.passed());
        assert_eq!(c.lines(), ["3 OK, 0 FAILED, 0 MISSING, 0 UNREADABLE, 0 EXTRA"]);
        std::fs::write(root.join("b/y.dat"), b"yankeE").unwrap();
        let c = check(&root, &sums, false, &[]);
        assert!(!c.passed());
        let printed = c.lines().join("\n");
        assert!(
            printed.contains(&format!("FAILED   ./b/y.dat\n    want {}", sha256_hex(b"yankee")))
                && printed.ends_with("2 OK, 1 FAILED, 0 MISSING, 0 UNREADABLE, 0 EXTRA"),
            "{printed}"
        );
        std::fs::remove_file(root.join("a.bin")).unwrap();
        std::fs::write(root.join("new.bin"), b"x").unwrap();
        let printed = check(&root, &sums, false, &[]).lines().join("\n");
        assert!(
            printed.contains("MISSING  ./a.bin") && printed.contains("EXTRA    ./new.bin"),
            "{printed}"
        );
        assert!(
            !check(&root, &sums, false, &["new.*".to_owned()])
                .lines()
                .join("\n")
                .contains("EXTRA    ./new.bin"),
            "an excluded file is no extra"
        );
        let c = check(&root, &sums, true, &[]);
        assert!(c.stopped && c.lines().last().unwrap().ends_with("[fast-fail: stopped after 1 of 3]"));
    }

    #[test]
    fn a_manifest_line_that_is_not_a_sha256_line_is_an_error() {
        let t = TempDir::new("xtask-corpus-bad").unwrap();
        let path = t.path().join("SUMS");
        std::fs::write(&path, format!("{} *./a\nnot a line\n", "0".repeat(64))).unwrap();
        let e = read_sums(&path).unwrap_err();
        assert!(e.ends_with("SUMS: manifest line 2: not a sha256 line"), "{e}");
        let e = read_sums(&t.path().join("absent")).unwrap_err();
        assert!(e.starts_with("cannot read manifest "), "{e}");
    }

    #[test]
    fn each_verb_takes_its_own_arguments() {
        let a = Args::parse(&args(&["R", "-o", "S", "--exclude", "*.x", "--replace"]), false).unwrap();
        assert_eq!(
            (a.root.unwrap(), a.out.unwrap(), a.exclude, a.replace),
            ("R".into(), "S".into(), vec!["*.x".to_owned()], true)
        );
        let a = Args::parse(&args(&["--sums", "S", "--fast-fail"]), true).unwrap();
        assert!(a.root.is_none() && a.fast_fail && a.sums.is_some());
        for (rest, verify) in [
            (&["--fast-fail"][..], false),
            (&["-o", "S"][..], true),
            (&["A", "B"][..], true),
            (&["--sums"][..], true),
        ] {
            assert!(
                matches!(Args::parse(&args(rest), verify), Err(Stop::Error(_))),
                "{rest:?}"
            );
        }
    }
}
