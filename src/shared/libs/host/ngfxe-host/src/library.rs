// SPDX-License-Identifier: MPL-2.0

//! The firmware library index: where the files the factory makes the registered builds' dies from sit under the two
//! data roots (`NGFXE_FIRMWARES`, the packages as Nokia shipped them; `NGFXE_CORPUS`, the product files and the
//! decrypted images), each by its SHA-256. The catalogue pins each file by its name and digest (`ngfxe-desc`'s
//! `BuildPins`); where a host keeps it is never in a descriptor or in the tree. The index is a data file beside the
//! data roots, written by a command that hashes what the roots hold (`ngfxe library index`, [`scan`] and [`write()`])
//! and read by every program and trial that asks where a pinned file is ([`load`], [`Index::locate`]). It holds no
//! byte of a file, and no row of it is in git.
//!
//! Where it is ([`location_with`]): `NGFXE_LIBRARY` names the file (set but missing is an error, as for a data root);
//! else [`FILE_NAME`] in the folder that holds the corpus root (`NGFXE_CORPUS` or its default), usually beside
//! `ngfxe-corpus/` and `_firmware/`. Absent there, the library is absent: a program asks for a pinned file by its name,
//! and a trial that needs the library skips loudly.
//!
//! The file ([`Index::text`], [`Index::parse`]): UTF-8, a first line naming the format ([`MAGIC`]), a line naming the
//! columns, then one tab-separated row per file: `root` (`firmwares` or `corpus`), `path` (`/`-separated, under the
//! root), `size`, `modified` (whole seconds since 1970; 0 when the host gives none) and `sha256` (lower-case hex). The
//! rows are in the roots' order, then the paths' bytes. A re-index keeps a row's digest where the file's path, size and
//! modification time are unchanged, and hashes the rest.
//!
//! One file may sit under several paths. [`Index::locate`] returns the row with the shortest path, then the first in
//! the paths' byte order. On the reference library this gives the paths the factory's recipes name, so the dies' cache
//! keys stay as recorded; a re-index that finds a shorter copy of a pinned file moves that build's key, and the factory
//! makes the same die again.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::roots::{self, Root, RootError};

/// The variable that names the index file.
pub const VAR: &str = "NGFXE_LIBRARY";

/// The index file's name beside the corpus root.
pub const FILE_NAME: &str = "ngfxe-library.tsv";

/// The index file's first line: the format and its version, then a few words for whoever opens the file.
pub const MAGIC: &str =
    "# ngfxe library index 1 (written by `ngfxe library index`; the person's own data, never in git)";

/// What the first line of an index of this format begins with: the format and its version. A file is known by this
/// prefix alone, so the words after it may change.
const FORMAT: &str = "# ngfxe library index 1 (";

/// The index file's second line: its columns.
const COLUMNS: &str = "root\tpath\tsize\tmodified\tsha256";

/// A data root of the library.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LibraryRoot {
    /// `NGFXE_FIRMWARES`.
    Firmwares,
    /// `NGFXE_CORPUS`.
    Corpus,
}

impl LibraryRoot {
    /// Both, in the index's order.
    pub const ALL: [LibraryRoot; 2] = [LibraryRoot::Firmwares, LibraryRoot::Corpus];

    /// Its name in the index's `root` column.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            LibraryRoot::Firmwares => "firmwares",
            LibraryRoot::Corpus => "corpus",
        }
    }

    /// The root its `root` column names.
    #[must_use]
    pub fn of(name: &str) -> Option<LibraryRoot> {
        LibraryRoot::ALL.into_iter().find(|r| r.name() == name)
    }

    /// The data root it is.
    #[must_use]
    pub const fn root(self) -> Root {
        match self {
            LibraryRoot::Firmwares => Root::Firmwares,
            LibraryRoot::Corpus => Root::Corpus,
        }
    }
}

/// One file of the library: a row of the index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The root it is under.
    pub root: LibraryRoot,
    /// Its path under the root, `/`-separated.
    pub path: String,
    /// Its size in bytes.
    pub size: u64,
    /// Its modification time, whole seconds since 1970 (0: the host gave none, and a re-index hashes it again).
    pub modified: u64,
    /// Its SHA-256, lower-case hex.
    pub sha256: String,
}

/// The library's index: its rows in the roots' order, then the paths' bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Index {
    entries: Vec<Entry>,
}

/// Whether `s` is a SHA-256 as the index writes it: 64 lower-case hex digits.
fn is_digest(s: &str) -> bool {
    ngfxe_digest::is_lower_hex(s, 64)
}

impl Index {
    /// The index of `entries`, put in its order.
    #[must_use]
    pub fn new(mut entries: Vec<Entry>) -> Index {
        entries.sort_by(|a, b| (a.root, a.path.as_bytes()).cmp(&(b.root, b.path.as_bytes())));
        Index { entries }
    }

    /// Its rows.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Where the library keeps the file of SHA-256 `sha256` (lower-case hex): of the rows with that digest, the one
    /// with the shortest path, then the first in the paths' byte order.
    #[must_use]
    pub fn locate(&self, sha256: &str) -> Option<&Entry> {
        self.entries
            .iter()
            .filter(|e| e.sha256 == sha256)
            .min_by(|a, b| (a.path.len(), a.root, a.path.as_bytes()).cmp(&(b.path.len(), b.root, b.path.as_bytes())))
    }

    /// [`Index::locate`] by a digest's first hex digits under `root` (a golden that keeps sixteen of them): the row
    /// [`Index::locate`] gives for the one digest under `root` that starts so, `None` when none does or when two do.
    #[must_use]
    pub fn locate_prefix(&self, root: LibraryRoot, prefix: &str) -> Option<&Entry> {
        let mut digests = self
            .entries
            .iter()
            .filter(|e| e.root == root && e.sha256.starts_with(prefix))
            .map(|e| e.sha256.as_str());
        let first = digests.next()?;
        if digests.any(|d| d != first) {
            return None;
        }
        self.entries
            .iter()
            .filter(|e| e.root == root && e.sha256 == first)
            .min_by(|a, b| (a.path.len(), a.path.as_bytes()).cmp(&(b.path.len(), b.path.as_bytes())))
    }

    /// The index as its file holds it.
    #[must_use]
    pub fn text(&self) -> String {
        let mut out = format!("{MAGIC}\n{COLUMNS}\n");
        for e in &self.entries {
            out.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\n",
                e.root.name(),
                e.path,
                e.size,
                e.modified,
                e.sha256
            ));
        }
        out
    }

    /// Reads an index file's text.
    ///
    /// # Errors
    /// The first line that is not the format's: its number and why.
    pub fn parse(text: &str) -> Result<Index, String> {
        let mut lines = text.lines().enumerate();
        match lines.next() {
            Some((_, l)) if l.starts_with(FORMAT) => {}
            _ => return Err(format!("line 1: not an index of this format (`{MAGIC}`)")),
        }
        match lines.next() {
            Some((_, l)) if l.trim_end() == COLUMNS => {}
            _ => return Err(format!("line 2: the columns are `{}`", COLUMNS.replace('\t', " "))),
        }
        let mut entries = Vec::new();
        for (i, l) in lines {
            let n = i.saturating_add(1);
            if l.trim().is_empty() {
                continue;
            }
            let f: Vec<&str> = l.split('\t').collect();
            let [root, path, size, modified, sha256] = f.as_slice() else {
                return Err(format!("line {n}: {} fields, not five", f.len()));
            };
            let root = LibraryRoot::of(root).ok_or_else(|| format!("line {n}: `{root}` is not a root"))?;
            if path.is_empty() || path.contains('\\') {
                return Err(format!("line {n}: `{path}` is not a `/`-separated path"));
            }
            let num = |what: &str, s: &str| s.parse::<u64>().map_err(|_| format!("line {n}: the {what} `{s}`"));
            if !is_digest(sha256) {
                return Err(format!("line {n}: `{sha256}` is not a SHA-256 in lower-case hex"));
            }
            entries.push(Entry {
                root,
                path: (*path).to_owned(),
                size: num("size", size)?,
                modified: num("modification time", modified)?,
                sha256: (*sha256).to_owned(),
            });
        }
        Ok(Index::new(entries))
    }
}

/// Why the index could not be had.
#[derive(Debug)]
pub enum LibraryError {
    /// The corpus root, beside which the index is, could not be resolved.
    Root(RootError),
    /// `NGFXE_LIBRARY` is set but names no file.
    SetButMissing(PathBuf),
    /// The file could not be read.
    Read(PathBuf, std::io::Error),
    /// The file is not an index.
    Parse(PathBuf, String),
}

impl fmt::Display for LibraryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LibraryError::Root(e) => write!(f, "cannot locate the library index beside the corpus root: {e}"),
            LibraryError::SetButMissing(p) => write!(f, "`{VAR}` is set to {} but that is not a file", p.display()),
            LibraryError::Read(p, e) => write!(f, "cannot read the library index {}: {e}", p.display()),
            LibraryError::Parse(p, why) => write!(f, "the library index {}: {why}", p.display()),
        }
    }
}

impl std::error::Error for LibraryError {}

/// Where the index file is, through `get` (a variable's value; empty is unset) and the repository `repo`
/// (the corpus root's default is beside it): the path, and whether `NGFXE_LIBRARY` named it.
///
/// # Errors
/// [`LibraryError::Root`] when the corpus root's variables are broken.
pub fn location_with(get: &dyn Fn(&str) -> Option<OsString>, repo: &Path) -> Result<(PathBuf, bool), LibraryError> {
    if let Some(p) = get(VAR).filter(|v| !v.is_empty()) {
        return Ok((PathBuf::from(p), true));
    }
    let corpus = roots::resolve_with(Root::Corpus, get, repo).map_err(LibraryError::Root)?;
    let beside = match corpus {
        Some((dir, _)) => dir.parent().map(Path::to_path_buf),
        // no corpus root: where its default would be, the repository's parent folder
        None => repo.parent().map(Path::to_path_buf),
    };
    Ok((beside.unwrap_or_default().join(FILE_NAME), false))
}

/// [`location_with`] from this process's environment and [`roots::repository`].
///
/// # Errors
/// As [`location_with`].
pub fn location() -> Result<(PathBuf, bool), LibraryError> {
    location_with(&roots::process_env, &tree())
}

/// The repository, or none (a program built for others: [`roots::repository`]).
fn tree() -> PathBuf {
    roots::repository().unwrap_or_default()
}

/// The index read from where it is, with its path: `Ok(None)` when it is absent where no variable named it.
///
/// # Errors
/// [`LibraryError`]: a broken corpus root, `NGFXE_LIBRARY` naming no file, a file that cannot be read or is not an
/// index.
pub fn load_with(
    get: &dyn Fn(&str) -> Option<OsString>,
    repo: &Path,
) -> Result<Option<(Index, PathBuf)>, LibraryError> {
    let (path, named) = location_with(get, repo)?;
    if !path.is_file() {
        return if named {
            Err(LibraryError::SetButMissing(path))
        } else {
            Ok(None)
        };
    }
    let text = std::fs::read_to_string(&path).map_err(|e| LibraryError::Read(path.clone(), e))?;
    let index = Index::parse(&text).map_err(|why| LibraryError::Parse(path.clone(), why))?;
    Ok(Some((index, path)))
}

/// [`load_with`] from this process's environment and [`roots::repository`].
///
/// # Errors
/// As [`load_with`].
pub fn load() -> Result<Option<(Index, PathBuf)>, LibraryError> {
    if roots::repository().is_none() && std::env::var_os(VAR).is_none_or(|v| v.is_empty()) {
        // a program built for others: no index beside a tree, only one a variable names
        return Ok(None);
    }
    load_with(&roots::process_env, &tree())
}

/// What a scan did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scanned {
    /// The files indexed.
    pub files: usize,
    /// Of them, the ones hashed (the rest kept their digest from the index before).
    pub hashed: usize,
    /// The bytes hashed.
    pub bytes_hashed: u64,
    /// The paths left out, each with why (a name that is not UTF-8, a tab or a line break in it, a link).
    pub skipped: Vec<String>,
}

/// The files under `dir`, recursively, each with its path under it (`/`-separated), or why one is left out.
fn walk(dir: &Path, rel: &str, out: &mut Vec<(String, PathBuf)>, skipped: &mut Vec<String>) -> std::io::Result<()> {
    let mut entries: Vec<std::fs::DirEntry> = std::fs::read_dir(dir)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for e in entries {
        let name = e.file_name();
        let Some(name) = name.to_str() else {
            skipped.push(format!("{rel}{}: a name that is not UTF-8", name.to_string_lossy()));
            continue;
        };
        let here = format!("{rel}{name}");
        if name.contains(['\t', '\n', '\r']) {
            skipped.push(format!("{here}: a tab or a line break in its name"));
            continue;
        }
        let kind = e.file_type()?;
        if kind.is_symlink() {
            skipped.push(format!("{here}: a link"));
        } else if kind.is_dir() {
            walk(&e.path(), &format!("{here}/"), out, skipped)?;
        } else if kind.is_file() {
            out.push((here, e.path()));
        }
    }
    Ok(())
}

/// The index of what `roots` hold (each root with its directory), every file hashed but those whose path, size and
/// modification time are a row of `previous` (their digest kept); `say` is told each file before it is hashed, with its
/// size.
///
/// # Errors
/// A directory or a file that cannot be read.
pub fn scan(
    roots: &[(LibraryRoot, PathBuf)],
    previous: Option<&Index>,
    say: &mut dyn FnMut(LibraryRoot, &str, u64),
) -> std::io::Result<(Index, Scanned)> {
    let mut done = Scanned::default();
    let mut entries = Vec::new();
    for (root, dir) in roots {
        let mut files = Vec::new();
        walk(dir, "", &mut files, &mut done.skipped)?;
        for (path, at) in files {
            let meta = std::fs::metadata(&at)?;
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            let size = meta.len();
            let kept = previous.and_then(|p| {
                p.entries.iter().find(|e| {
                    e.root == *root && e.path == path && e.size == size && e.modified == modified && modified != 0
                })
            });
            let sha256 = match kept {
                Some(e) => e.sha256.clone(),
                None => {
                    say(*root, &path, size);
                    done.hashed = done.hashed.saturating_add(1);
                    done.bytes_hashed = done.bytes_hashed.saturating_add(size);
                    ngfxe_digest::Hex(&crate::files::sha256_file(&at)?).to_string()
                }
            };
            entries.push(Entry {
                root: *root,
                path,
                size,
                modified,
                sha256,
            });
        }
    }
    done.files = entries.len();
    Ok((Index::new(entries), done))
}

/// Writes `index` as the whole of `path`, through a temporary beside it ([`crate::files::write_atomic`]).
///
/// # Errors
/// The write's step that failed.
pub fn write(path: &Path, index: &Index) -> Result<(), crate::files::AtomicError> {
    crate::files::write_atomic(path, &crate::files::process_tmp(path), index.text().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(root: LibraryRoot, path: &str, sha: char) -> Entry {
        Entry {
            root,
            path: path.to_owned(),
            size: 3,
            modified: 1_700_000_000,
            sha256: sha.to_string().repeat(64),
        }
    }

    #[test]
    fn the_text_reads_back_and_its_rows_are_in_order() {
        let i = Index::new(vec![
            entry(LibraryRoot::Corpus, "b/x.pm", 'b'),
            entry(LibraryRoot::Firmwares, "Z/y.exe", 'a'),
            entry(LibraryRoot::Firmwares, "A/y.exe", 'c'),
        ]);
        let paths: Vec<&str> = i.entries().iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, ["A/y.exe", "Z/y.exe", "b/x.pm"]);
        let text = i.text();
        assert!(text.starts_with(MAGIC));
        assert_eq!(Index::parse(&text), Ok(i));
    }

    #[test]
    fn an_index_written_with_other_words_after_the_format_reads() {
        let i = Index::new(vec![entry(LibraryRoot::Corpus, "a", 'a')]);
        let earlier = i.text().replacen(
            MAGIC,
            "# ngfxe library index 1 (written by `ngfxe library index`; other words, never in git)",
            1,
        );
        assert_ne!(earlier, i.text());
        assert_eq!(Index::parse(&earlier), Ok(i));
    }

    #[test]
    fn a_line_not_of_the_format_is_refused_with_its_number() {
        let good = Index::new(vec![entry(LibraryRoot::Corpus, "a", 'a')]).text();
        assert!(Index::parse("").is_err());
        assert!(Index::parse(&good.replacen(MAGIC, "# another", 1)).is_err());
        assert!(Index::parse(&good.replacen(MAGIC, "# ngfxe library index 2 (a later format)", 1)).is_err());
        for (bad, why) in [
            ("corpus\ta\t3\t1", "4 fields"),
            ("elsewhere\ta\t3\t1\t", "not a root"),
            ("corpus\ta\\b\t3\t1\t", "not a `/`-separated path"),
            ("corpus\ta\tx\t1\t", "the size"),
            ("corpus\ta\t3\t1\tABC", "not a SHA-256"),
        ] {
            let line = if bad.ends_with('\t') {
                format!("{bad}{}", "a".repeat(64))
            } else {
                bad.to_owned()
            };
            let e = Index::parse(&format!("{good}{line}\n")).unwrap_err();
            assert!(e.starts_with("line 4: ") && e.contains(why), "{bad}: {e}");
        }
    }

    #[test]
    fn a_file_under_two_names_is_located_by_its_shortest_then_first_path() {
        let i = Index::new(vec![
            entry(LibraryRoot::Firmwares, "P/AB-1_408=1234.exe", 'a'),
            entry(LibraryRoot::Firmwares, "P/ab1_408.exe", 'a'),
            entry(LibraryRoot::Corpus, "images/plain-siblings/ab1-04.08.bin", 'b'),
            entry(LibraryRoot::Corpus, "images/plain/dec_0408.bin", 'b'),
            entry(LibraryRoot::Corpus, "images/plain/dec_0409.bin", 'c'),
            entry(LibraryRoot::Corpus, "images/plain/dec_0407.bin", 'c'),
        ]);
        assert_eq!(
            i.locate(&"a".repeat(64)).map(|e| e.path.as_str()),
            Some("P/ab1_408.exe")
        );
        assert_eq!(
            i.locate(&"b".repeat(64)).map(|e| e.path.as_str()),
            Some("images/plain/dec_0408.bin")
        );
        assert_eq!(
            i.locate(&"c".repeat(64)).map(|e| e.path.as_str()),
            Some("images/plain/dec_0407.bin"),
            "the same length: the first in byte order"
        );
        assert_eq!(i.locate(&"d".repeat(64)), None);
        assert_eq!(
            i.locate_prefix(LibraryRoot::Corpus, "bbbb").map(|e| e.path.as_str()),
            Some("images/plain/dec_0408.bin")
        );
        assert_eq!(i.locate_prefix(LibraryRoot::Firmwares, "bbbb"), None, "another root");
        let two = Index::new(vec![
            entry(LibraryRoot::Corpus, "x", 'a'),
            Entry {
                sha256: format!("aaaa{}", "f".repeat(60)),
                ..entry(LibraryRoot::Corpus, "y", 'a')
            },
        ]);
        assert_eq!(
            two.locate_prefix(LibraryRoot::Corpus, "aaaa"),
            None,
            "two digests start so"
        );
    }

    #[test]
    fn the_index_is_where_the_variable_says_else_beside_the_corpus_root() {
        let dir = std::env::temp_dir().join(format!("ngfxe-library-{}", std::process::id()));
        let corpus = dir.join("data").join("ngfxe-corpus");
        std::fs::create_dir_all(&corpus).unwrap();
        let repo = dir.join("checkout").join("ngfxe");
        let c = corpus.display().to_string();
        let env = |pairs: Vec<(&'static str, String)>| {
            move |n: &str| pairs.iter().find(|(k, _)| *k == n).map(|(_, v)| OsString::from(v))
        };
        // beside the corpus root its variable names
        let get = env(vec![("NGFXE_CORPUS", c.clone())]);
        let (at, named) = location_with(&get, &repo).unwrap();
        assert_eq!((at.clone(), named), (dir.join("data").join(FILE_NAME), false));
        assert!(
            load_with(&get, &repo).unwrap().is_none(),
            "absent where no variable named it"
        );
        // written, read back
        let i = Index::new(vec![entry(LibraryRoot::Corpus, "product-files/x.pm", 'e')]);
        write(&at, &i).unwrap();
        assert_eq!(load_with(&get, &repo).unwrap(), Some((i, at.clone())));
        // the variable wins; set but missing is an error
        let other = dir.join("elsewhere.tsv");
        let get = env(vec![("NGFXE_CORPUS", c), (VAR, other.display().to_string())]);
        assert_eq!(location_with(&get, &repo).unwrap(), (other.clone(), true));
        assert!(matches!(load_with(&get, &repo), Err(LibraryError::SetButMissing(p)) if p == other));
        // a file that is not an index
        std::fs::write(&other, "not an index").unwrap();
        assert!(matches!(load_with(&get, &repo), Err(LibraryError::Parse(..))));
        // no corpus root: where its default would be
        let get = env(vec![]);
        assert_eq!(
            location_with(&get, &repo).unwrap(),
            (dir.join("checkout").join(FILE_NAME), false)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_scan_hashes_what_is_there_and_keeps_what_did_not_change() {
        let dir = std::env::temp_dir().join(format!("ngfxe-library-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let fw = dir.join("fw");
        let corpus = dir.join("corpus");
        std::fs::create_dir_all(fw.join("P Q")).unwrap();
        std::fs::create_dir_all(&corpus).unwrap();
        std::fs::write(fw.join("P Q").join("a.exe"), b"abc").unwrap();
        std::fs::write(corpus.join("b.pm"), b"").unwrap();
        let roots = [
            (LibraryRoot::Firmwares, fw.clone()),
            (LibraryRoot::Corpus, corpus.clone()),
        ];
        let mut told = Vec::new();
        let (i, done) = scan(&roots, None, &mut |r, p, n| told.push((r, p.to_owned(), n))).unwrap();
        assert_eq!((done.files, done.hashed, done.bytes_hashed), (2, 2, 3));
        assert_eq!(told.len(), 2);
        let a = i
            .locate("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
            .unwrap();
        assert_eq!(
            (a.root, a.path.as_str(), a.size),
            (LibraryRoot::Firmwares, "P Q/a.exe", 3)
        );
        let empty = i
            .locate("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
            .unwrap();
        assert_eq!((empty.root, empty.path.as_str()), (LibraryRoot::Corpus, "b.pm"));
        // again over the index: nothing hashed where nothing changed
        let (j, again) = scan(&roots, Some(&i), &mut |_, _, _| {}).unwrap();
        assert_eq!((again.files, again.hashed), (2, 0));
        assert_eq!(j, i);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
