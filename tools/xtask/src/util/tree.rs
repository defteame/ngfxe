// SPDX-License-Identifier: MPL-2.0

//! The repository's tree: its root, the work tree a program runs in and the one it was built for, a folder
//! copied, what is read once a process for each root ([`PerRoot`]), the git file sources (the work tree, the
//! index) and their blobs, the submodules a checkout needs, a Git LFS pointer read, and a pattern list matched
//! ([`any_glob`]).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, Result, bail};
use ngfxe_digest::sha256_hex;
use ngfxe_host::roots::{self};
use ngfxe_testkit::glob::glob_match;

use super::process::{git_capture_in, run_capture};

/// A folder copied, whole (its subfolders with it).
///
/// # Errors
/// A folder that cannot be listed or made, a file that cannot be copied.
pub(crate) fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to).with_context(|| format!("cannot create {}", to.display()))?;
    for entry in std::fs::read_dir(from).with_context(|| format!("cannot list {}", from.display()))? {
        let entry = entry?;
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        if entry.file_type()?.is_dir() {
            copy_tree(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst).with_context(|| format!("cannot copy {}", src.display()))?;
        }
    }
    Ok(())
}

/// The workspace root: the host's roots' `repository` (the nearest folder above the host's crate that holds the
/// workspace's `rust-toolchain.toml`).
pub(crate) fn repo_root() -> PathBuf {
    // xtask is never built for others, so the repository is always there
    roots::repository().unwrap_or_default()
}

/// The tree a command runs in: the git work tree at `here` (`git rev-parse --show-toplevel`, a hook's own git
/// variables left out), or its superproject's where `here` is in a submodule (`modules/…`); `None` where `here` is in
/// no work tree, or git cannot be run (nothing to hold the program to).
pub(crate) fn tree_at(here: &Path) -> Option<PathBuf> {
    let out = git_capture_in(
        here,
        &["rev-parse", "--show-superproject-working-tree", "--show-toplevel"],
    )
    .ok()?;
    // the superproject's line first where there is one, then the work tree's own
    out.lines().map(str::trim).find(|l| !l.is_empty()).map(PathBuf::from)
}

/// Whether two paths name one folder, spelt as Windows and git spell it alike: either separator, the verbatim prefix
/// (`\\?\`), a trailing separator, and on Windows any case.
pub(crate) fn same_folder(a: &Path, b: &Path) -> bool {
    fn spelt(p: &Path) -> String {
        let s = p.to_string_lossy().replace('\\', "/");
        let s = s.strip_prefix("//?/").unwrap_or(&s).trim_end_matches('/').to_owned();
        if cfg!(windows) { s.to_lowercase() } else { s }
    }
    spelt(a) == spelt(b)
}

/// The program held to the tree it runs in: every command reads the repository it was built in ([`repo_root`], its
/// `CARGO_MANIFEST_DIR` baked in), and a target folder two worktrees share can hand one the other's build unbuilt, so
/// a command would silently run on the other worktree. Refused, naming both, where the work tree at `here`
/// ([`tree_at`]) is another folder; nothing held where `here` is in none.
pub(crate) fn built_for(built: &Path, here: &Path) -> Result<()> {
    match tree_at(here) {
        Some(tree) if !same_folder(built, &tree) => bail!(
            "this xtask was built for {} but runs in {}: a target folder shared with another worktree kept that \
             worktree's build of ngfxe-host, whose repository every command reads. Run `cargo clean -p ngfxe-host` \
             (or give this worktree a target folder of its own) and run it again",
            built.display(),
            tree.display()
        ),
        _ => Ok(()),
    }
}

/// `<root>/target/validate`: where the gate's steps leave their logs and builds (in the checkout, whatever the target
/// directory is).
pub(crate) fn validate_dir(root: &Path) -> PathBuf {
    root.join("target").join("validate")
}

/// A path with `/` for every separator, as the repository's paths are written.
pub(crate) fn slash(path: &str) -> String {
    path.replace('\\', "/")
}

/// A value read once a process for each repository root (the workspace as cargo reads it, `repo-policy.toml`), so the
/// second check that asks gets the first's answer. Nothing read this way is written by the command afterwards.
pub(crate) struct PerRoot<T>(Mutex<BTreeMap<PathBuf, Arc<T>>>);

impl<T> PerRoot<T> {
    pub(crate) const fn new() -> Self {
        PerRoot(Mutex::new(BTreeMap::new()))
    }

    /// The value for `root`: `read`'s the first time, the same one after. An error is not kept: the next call reads
    /// again.
    pub(crate) fn get(&self, root: &Path, read: impl FnOnce() -> Result<T>) -> Result<Arc<T>> {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(v) = held.get(root) {
            return Ok(Arc::clone(v));
        }
        let v = Arc::new(read()?);
        held.insert(root.to_path_buf(), Arc::clone(&v));
        Ok(v)
    }
}

/// Where a check reads files from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    /// Tracked and untracked-but-not-ignored files, as on disk.
    Worktree,
    /// Files added or changed in the index relative to HEAD, as staged (the pre-commit view).
    Staged,
}

impl Source {
    /// `--staged` among a command's arguments: the index; else the working tree.
    pub(crate) fn of(args: &[String]) -> Source {
        if crate::util::args::has(args, "--staged") {
            Source::Staged
        } else {
            Source::Worktree
        }
    }
}

/// One file of a source: its repository path and its bytes.
pub(crate) struct FileEntry {
    pub(crate) path: String,
    pub(crate) data: Vec<u8>,
}

/// The repository paths of a source (without reading contents).
pub(crate) fn paths(root: &Path, source: Source) -> Result<Vec<String>> {
    let out = match source {
        Source::Worktree => run_capture(
            root,
            "git",
            &["ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        )?,
        Source::Staged => {
            let has_head = run_capture(root, "git", &["rev-parse", "--verify", "-q", "HEAD"]).is_ok();
            if has_head {
                run_capture(
                    root,
                    "git",
                    &["diff", "--cached", "--name-only", "-z", "--diff-filter=ACMR"],
                )?
            } else {
                run_capture(root, "git", &["ls-files", "-z", "--cached"])?
            }
        }
    };
    let mut v: Vec<String> = out.split('\0').filter(|s| !s.is_empty()).map(str::to_owned).collect();
    // a required submodule's files are the tree's, each under the submodule's path; an optional one stays its gitlink
    if matches!(source, Source::Worktree) {
        for (sub, _, _) in super::repos::REQUIRED_SUBMODULES {
            if !root.join(sub).join(".git").exists() {
                continue;
            }
            // not the hook's GIT_DIR and index, which name the superproject
            let theirs = git_capture_in(
                &root.join(sub),
                &["ls-files", "-z", "--cached", "--others", "--exclude-standard"],
            )?;
            v.retain(|p| p != sub);
            v.extend(
                theirs
                    .split('\0')
                    .filter(|s| !s.is_empty())
                    .map(|p| format!("{sub}/{p}")),
            );
        }
    }
    v.sort();
    v.dedup();
    Ok(v)
}

/// The files of a source with their bytes. Worktree files that no longer exist on disk are left out.
pub(crate) fn files(root: &Path, source: Source) -> Result<Vec<FileEntry>> {
    files_where(root, source, |_| true)
}

/// [`files`] of the paths `keep` takes, chosen before any is read, so a check of the sources reads only the sources.
pub(crate) fn files_where(root: &Path, source: Source, keep: impl Fn(&str) -> bool) -> Result<Vec<FileEntry>> {
    let list: Vec<String> = paths(root, source)?.into_iter().filter(|p| keep(p)).collect();
    match source {
        Source::Worktree => {
            let mut v = Vec::with_capacity(list.len());
            for p in list {
                let full = root.join(&p);
                if full.is_file() {
                    let data = std::fs::read(&full).with_context(|| format!("cannot read {p}"))?;
                    v.push(FileEntry { path: p, data });
                }
            }
            Ok(v)
        }
        Source::Staged => staged_blobs(root, &list),
    }
}

/// Objects by name — a blob's id, `<rev>:<path>`, `:<path>` for the index — through one `git cat-file --batch`, in
/// order; a name git does not have (or cannot tell from another) is `None`. The one reader of git's objects.
pub(crate) fn cat_file_batch(root: &Path, names: &[String]) -> Result<Vec<Option<Vec<u8>>>> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let mut child = Command::new("git")
        .args(["cat-file", "--batch"])
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .context("cannot run git cat-file")?;
    let mut stdin = child.stdin.take().context("no stdin")?;
    let text: String = names.iter().map(|n| format!("{n}\n")).collect();
    let writer = std::thread::spawn(move || stdin.write_all(text.as_bytes()));
    let stdout = child.stdout.take().context("no stdout")?;
    let mut rd = BufReader::new(stdout);
    let mut out = Vec::with_capacity(names.len());
    for _ in names {
        let mut header = String::new();
        rd.read_line(&mut header)?;
        let h = header.trim_end();
        if h.ends_with(" missing") || h.ends_with(" ambiguous") {
            out.push(None);
            continue;
        }
        let size: usize = h
            .split_whitespace()
            .nth(2)
            .and_then(|s| s.parse().ok())
            .with_context(|| format!("bad cat-file header `{h}`"))?;
        let mut data = vec![0u8; size];
        rd.read_exact(&mut data)?;
        let mut nl = [0u8; 1];
        rd.read_exact(&mut nl)?;
        out.push(Some(data));
    }
    writer.join().map_err(|_| anyhow::anyhow!("writer thread panicked"))??;
    child.wait()?;
    Ok(out)
}

/// Reads blobs by id ([`cat_file_batch`]), in order: every one must be there.
pub(crate) fn read_blobs(root: &Path, ids: &[String]) -> Result<Vec<Vec<u8>>> {
    cat_file_batch(root, ids)?
        .into_iter()
        .zip(ids)
        .map(|(blob, id)| blob.with_context(|| format!("git has no object `{id}`")))
        .collect()
}

/// The mode git gives a submodule's entry (a gitlink: `assets/shell-apps`).
pub(crate) const GITLINK_MODE: &str = "160000";

/// Reads the index blobs of the given paths ([`read_blobs`]); a path the index does not hold, or holds as a
/// submodule, is left out.
fn staged_blobs(root: &Path, list: &[String]) -> Result<Vec<FileEntry>> {
    if list.is_empty() {
        return Ok(Vec::new());
    }
    // path -> blob id from the index
    let index = run_capture(root, "git", &["ls-files", "-z", "-s"])?;
    let mut ids = BTreeMap::new();
    for rec in index.split('\0').filter(|s| !s.is_empty()) {
        let Some((meta, path)) = rec.split_once('\t') else {
            continue;
        };
        let mut it = meta.split_whitespace();
        let (mode, id) = (it.next(), it.next());
        // a submodule's entry (a gitlink) names a commit of another repository, not a blob of this one
        if mode == Some(GITLINK_MODE) {
            continue;
        }
        if let Some(id) = id {
            ids.insert(path.to_owned(), id.to_owned());
        }
    }
    let (paths, wanted): (Vec<String>, Vec<String>) = list
        .iter()
        .filter_map(|p| ids.get(p).map(|id| (p.clone(), id.clone())))
        .unzip();
    let blobs = read_blobs(root, &wanted)?;
    Ok(paths
        .into_iter()
        .zip(blobs)
        .map(|(path, data)| FileEntry { path, data })
        .collect())
}

/// Whether a file's bytes are not text: a NUL in its first 8 KiB, as git judges.
pub(crate) fn binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8192).any(|b| *b == 0)
}

/// The first line of a Git LFS pointer (the spec's v1).
pub(crate) const LFS_VERSION: &str = "version https://git-lfs.github.com/spec/v1";

/// A pointer is a small text file (the spec: under 1024 bytes).
const LFS_POINTER_MAX: usize = 1024;

/// A Git LFS pointer's object: its SHA-256 (lower-case hex) and its size, or `None` when `d` is not a pointer.
pub(crate) fn lfs_pointer(d: &[u8]) -> Option<(String, u64)> {
    if d.len() >= LFS_POINTER_MAX {
        return None;
    }
    let text = std::str::from_utf8(d).ok()?;
    let mut lines = text.lines();
    if lines.next()? != LFS_VERSION {
        return None;
    }
    let (mut oid, mut size) = (None, None);
    for l in lines {
        if let Some(h) = l.strip_prefix("oid sha256:") {
            if !ngfxe_digest::is_lower_hex(h, 64) {
                return None;
            }
            oid = Some(h.to_owned());
        } else if let Some(n) = l.strip_prefix("size ") {
            size = Some(n.parse().ok()?);
        }
    }
    Some((oid?, size?))
}

/// The object git stores for a file: its Git LFS pointer's, or its bytes' SHA-256.
pub(crate) fn object_of(d: &[u8]) -> String {
    lfs_pointer(d).map_or_else(|| sha256_hex(d).to_string(), |(oid, _)| oid)
}

/// Whether any pattern matches the repository path (the test kit's globs: [`glob_match`]).
pub(crate) fn any_glob(patterns: &[String], path: &str) -> bool {
    patterns.iter().any(|p| glob_match(p, path))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{PerRoot, built_for, repo_root, same_folder, tree_at};

    #[test]
    fn a_value_is_read_once_a_root_and_an_error_is_not_kept() {
        let once: PerRoot<u32> = PerRoot::new();
        let (a, b) = (Path::new("a"), Path::new("b"));
        assert!(once.get(a, || anyhow::bail!("not yet")).is_err());
        assert_eq!(*once.get(a, || Ok(1)).unwrap(), 1);
        assert_eq!(*once.get(a, || Ok(2)).unwrap(), 1, "the first reader's");
        assert_eq!(*once.get(b, || Ok(3)).unwrap(), 3, "another root, its own");
    }

    /// One folder however Windows and git spell it: either separator, the verbatim prefix, a trailing separator, any
    /// case (on Windows); two worktrees' folders never one.
    #[test]
    fn one_folder_however_it_is_spelt() {
        let p = |s: &str| Path::new(s).to_path_buf();
        assert!(same_folder(&p("C:/work/ngfxe"), &p("C:/work/ngfxe/")));
        assert!(same_folder(&p(r"C:\work\ngfxe"), &p("C:/work/ngfxe")));
        assert!(same_folder(&p(r"\\?\C:\work\ngfxe"), &p("C:/work/ngfxe")));
        assert!(same_folder(&p(r"\\?\C:\work\ngfxe\"), &p("C:/work/ngfxe")));
        assert_eq!(same_folder(&p("c:/Work/NGFXE"), &p("C:/work/ngfxe")), cfg!(windows));
        assert!(!same_folder(&p("C:/work/ngfxe"), &p("C:/work/ngfxe-b")));
        assert!(!same_folder(&p("C:/work/ngfxe-b"), &p("C:/work/ngfxe")));
    }

    /// The program runs in its own tree (from its root or a folder below), is refused in another work tree (naming both
    /// folders and what to do), and runs where there is no work tree.
    #[test]
    fn a_program_built_for_another_tree_is_refused_in_words() {
        let root = repo_root();
        assert!(built_for(&root, &root).is_ok());
        assert!(built_for(&root, &root.join("tools").join("xtask").join("src")).is_ok());
        let tree = tree_at(&root).expect("the repository's own work tree");
        assert!(
            same_folder(&tree, &root),
            "{} against {}",
            tree.display(),
            root.display()
        );
        // another work tree: a repository made for the test
        let other = ngfxe_testkit::scratch::TempDir::new("xtask-built-for").unwrap();
        crate::util::process::run_capture(other.path(), "git", &["init", "-q"]).unwrap();
        let there = tree_at(other.path()).expect("the test's own work tree");
        let why = built_for(&root, other.path()).unwrap_err().to_string();
        assert!(
            why.starts_with(&format!(
                "this xtask was built for {} but runs in {}",
                root.display(),
                there.display()
            )),
            "{why}"
        );
        assert!(why.contains("Run `cargo clean -p ngfxe-host`"), "{why}");
        // no work tree at all: nothing to hold the program to
        let none = ngfxe_testkit::scratch::TempDir::new("xtask-built-for-none").unwrap();
        if tree_at(none.path()).is_none() {
            assert!(built_for(&root, none.path()).is_ok());
        }
    }
}
