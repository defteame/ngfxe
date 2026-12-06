// SPDX-License-Identifier: MPL-2.0

//! The data roots (`docs/guide/running-ngfxe.md#where-things-are-kept`), a handle over one of them, and **the die
//! resolver**: where `ngfxe factory` keeps a build's dies (`<cache>/dies/<build>/r<N>/final.nor`) and which of them a
//! test runs on — the newest factory revision's ([`die_or_why`]). The trials, the crates' tests below them, the A/B and
//! the bench ask here, so a factory revision bump moves them together.
//!
//! Resolution rules — the host's (`ngfxe_host::roots`: the roots, their names and the rule are that crate's,
//! re-exported here): each root is read by its one variable; a root that is set but missing is an error, never a
//! fallback; unset roots default to a path relative to the repository's parent folder, but the cache, whose default is
//! the user's cache directory ([`cache_root`]); none is a fixed machine path, and none is ever inside the repository.

use std::path::{Path, PathBuf};

use crate::sums::{self, Sha256Sums, SumError};

pub use ngfxe_host::roots::{Found, Root, RootError, process_env};

/// The repository root this crate was built in (the host's roots' `repository`: the nearest folder above the host's
/// crate that holds the workspace's `rust-toolchain.toml`).
#[must_use]
pub fn repo_root() -> PathBuf {
    // the kit is built in the tree, never for others: the repository is always there
    ngfxe_host::roots::repository().unwrap_or_default()
}

/// Resolves `root` from the process environment ([`process_env`]: an empty value is unset), its default relative to
/// `repo`'s parent folder (the host's rule: `ngfxe_host::roots::resolve_with`).
///
/// # Errors
/// [`RootError`] when a set variable names no directory.
pub fn resolve_in(root: Root, repo: &Path) -> Result<Option<(PathBuf, Found)>, RootError> {
    ngfxe_host::roots::resolve_with(root, &process_env, repo)
}

/// Resolves `root` from the process environment beside this repository ([`resolve_in`], [`repo_root`]).
///
/// # Errors
/// As [`resolve_in`].
pub fn resolve(root: Root) -> Result<Option<(PathBuf, Found)>, RootError> {
    resolve_in(root, &repo_root())
}

/// Why the cache or a die is not to be had.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CacheError {
    /// `NGFXE_CACHE` names no directory: a broken root, which fails a test, never skips it.
    Usage(String),
    /// There is none: no cache directory can be named, or the cache holds no die of the build (a loud skip).
    Unavailable(String),
}

impl std::fmt::Display for CacheError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CacheError::Usage(s) | CacheError::Unavailable(s) => f.write_str(s),
        }
    }
}

impl std::error::Error for CacheError {}

/// ngfxe's cache, as a program that reads it finds it (`ngfxe_host::roots::existing_cache`): `NGFXE_CACHE`, which
/// must name a directory, else the user's cache directory (`%LOCALAPPDATA%\ngfxe`, `~/Library/Caches/ngfxe`,
/// `$XDG_CACHE_HOME/ngfxe`), whether or not it exists yet.
///
/// # Errors
/// [`CacheError::Usage`] when `NGFXE_CACHE` names no directory; [`CacheError::Unavailable`] when no cache directory can
/// be named (no home to default to).
pub fn cache_root() -> Result<PathBuf, CacheError> {
    ngfxe_host::roots::existing_cache().map_err(|e| match e {
        ngfxe_host::roots::CacheError::Root(_) => CacheError::Usage(e.to_string()),
        ngfxe_host::roots::CacheError::Unset(_) => CacheError::Unavailable(e.to_string()),
    })
}

/// ngfxe's dies: the cache's `dies/` ([`cache_root`]), where it exists.
///
/// # Errors
/// As [`cache_root`]; [`CacheError::Unavailable`] when the cache holds no `dies/`.
pub fn dies_root() -> Result<PathBuf, CacheError> {
    let dies = cache_root()?.join("dies");
    if dies.is_dir() {
        Ok(dies)
    } else {
        Err(CacheError::Unavailable(format!(
            "no dies under {} (`ngfxe factory build` makes them)",
            dies.display()
        )))
    }
}

/// The die of `build` under the dies' tree `dies` (`<dies>/<build>/r<N>/final.nor`, `ngfxe factory`'s cache): its
/// newest revision's that has one, by number — `r10` after `r9` (the host's rule, `ngfxe_host::roots::newest_die`).
/// The one rule of which die a test runs a build on ([`die_or_why`]; no factory revision written as a literal).
#[must_use]
pub fn newest_die(dies: &Path, build: &str) -> Option<PathBuf> {
    ngfxe_host::roots::newest_die(&dies.join(build)).map(|(_, f)| f)
}

/// The die a test runs `build` on: the newest revision's in `ngfxe factory`'s cache ([`cache_root`], [`newest_die`]).
///
/// # Errors
/// As [`cache_root`]; [`CacheError::Unavailable`], with the command that makes one, when the cache holds no die of the
/// build.
pub fn die_or_why(build: &str) -> Result<PathBuf, CacheError> {
    let dies = cache_root()?.join("dies");
    newest_die(&dies, build).ok_or_else(|| {
        CacheError::Unavailable(format!(
            "no die for {build} under {} (build it with `ngfxe factory build {build}`)",
            dies.join(build).display()
        ))
    })
}

/// The die a development program's command line names: `build` itself when it names a file, else that build's die
/// ([`die_or_why`]). The A/B's builds and the bench's `run` take either, as their usages say.
///
/// # Errors
/// As [`die_or_why`], for a `build` that names no file.
pub fn die_or_file(build: &str) -> Result<PathBuf, CacheError> {
    let p = Path::new(build);
    if p.is_file() {
        return Ok(p.to_path_buf());
    }
    die_or_why(build)
}

/// The die a test runs `build` on ([`die_or_why`]), or `None` whatever the reason: for a trial's own body, whose
/// registration found the die already, and for the tools. A trial registers through [`die_or_why`]
/// ([`crate::trial::on_die`]), which tells a broken cache root (a failure) from an absent die (a loud skip).
#[must_use]
pub fn die(build: &str) -> Option<PathBuf> {
    die_or_why(build).ok()
}

/// Where the library index (`ngfxe_host::library`: a data file beside the data roots, `ngfxe library index`
/// writes it) keeps the file under `root` (the firmwares or the corpus root) whose SHA-256 starts with `prefix` — a
/// golden's sixteen hex digits, or the whole digest: its path under the root. `Ok(None)` without the index, or where it
/// holds no such file (or two digests start so).
///
/// # Errors
/// An index that cannot be read (`NGFXE_LIBRARY` naming no file, a file that is not an index), as a message.
pub fn library_located(root: Root, prefix: &str) -> Result<Option<String>, String> {
    use ngfxe_host::library::LibraryRoot;
    let Some(of) = LibraryRoot::ALL.into_iter().find(|r| r.root() == root) else {
        return Ok(None);
    };
    let Some((index, _)) = ngfxe_host::library::load().map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    Ok(index.locate_prefix(of, prefix).map(|e| e.path.clone()))
}

/// A resolved data root: paths inside it and `SHA256SUMS`-verified reads.
#[derive(Clone, Debug)]
pub struct Corpus {
    root: Root,
    dir: PathBuf,
    found: Found,
}

impl Corpus {
    /// Opens `root` from the environment; `Ok(None)` when it is simply absent.
    ///
    /// # Errors
    /// As [`resolve`].
    pub fn open(root: Root) -> Result<Option<Corpus>, RootError> {
        Ok(resolve(root)?.map(|(dir, found)| Corpus { root, dir, found }))
    }

    /// A handle over an explicit directory (for tests of the handle itself).
    #[must_use]
    pub fn at(root: Root, dir: PathBuf) -> Corpus {
        Corpus {
            root,
            dir,
            found: Found::Default,
        }
    }

    /// Which root.
    #[must_use]
    pub fn root(&self) -> Root {
        self.root
    }

    /// Its directory.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// How it was found.
    #[must_use]
    pub fn found(&self) -> &Found {
        &self.found
    }

    /// The path of `rel` (a `/`-separated path relative to the root).
    #[must_use]
    pub fn path(&self, rel: &str) -> PathBuf {
        rel.split('/')
            .filter(|c| !c.is_empty())
            .fold(self.dir.clone(), |p, c| p.join(c))
    }

    /// Whether `rel` exists.
    #[must_use]
    pub fn has(&self, rel: &str) -> bool {
        self.path(rel).exists()
    }

    /// Reads `rel`.
    ///
    /// # Errors
    /// The I/O error.
    pub fn read(&self, rel: &str) -> std::io::Result<Vec<u8>> {
        std::fs::read(self.path(rel))
    }

    /// The root's `SHA256SUMS`.
    ///
    /// # Errors
    /// When the file is missing or does not parse.
    pub fn sums(&self) -> Result<Sha256Sums, SumError> {
        sums::load(&self.path("SHA256SUMS"))
    }

    /// Reads `rel` and checks it against the root's `SHA256SUMS`: a mismatch fails and names the file.
    ///
    /// # Errors
    /// [`SumError`] on a missing entry, a read failure or a mismatch.
    pub fn read_verified(&self, rel: &str, sums: &Sha256Sums) -> Result<Vec<u8>, SumError> {
        let data = self
            .read(rel)
            .map_err(|e| SumError::Io(rel.to_owned(), e.to_string()))?;
        sums.verify(rel, &data)?;
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::{die_or_file, newest_die};
    use crate::scratch::TempDir;

    #[test]
    fn a_file_is_its_own_die_and_anything_else_a_build_asked_of_the_cache() {
        let scratch = TempDir::new("testkit-die-file").expect("a scratch directory");
        let die = scratch.path().join("final.nor");
        std::fs::write(&die, [0u8; 4]).unwrap();
        assert_eq!(die_or_file(&die.display().to_string()), Ok(die.clone()));
        // a path that names no file is a build's name, asked of the cache: never a die
        let gone = scratch.path().join("gone.nor");
        assert!(die_or_file(&gone.display().to_string()).is_err());
    }

    #[test]
    fn the_newest_revision_with_a_die_is_the_one() {
        let scratch = TempDir::new("testkit-dies").expect("a scratch directory");
        let dies = scratch.path().join("dies");
        let lay = |rev: &str, file: &str| {
            let d = dies.join("toy-v0100").join(rev);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join(file), b"x").unwrap();
        };
        assert_eq!(newest_die(&dies, "toy-v0100"), None, "no directory");
        lay("r3", "final.nor");
        lay("r9", "final.nor");
        lay("r10", "final.nor");
        lay("r11", "stamp.json"); // a revision begun, no die yet
        lay("rx", "final.nor"); // not a revision
        lay("12", "final.nor"); // nor this
        assert_eq!(
            newest_die(&dies, "toy-v0100"),
            Some(dies.join("toy-v0100").join("r10").join("final.nor"))
        );
        assert_eq!(newest_die(&dies, "toy-v0200"), None, "another build");
    }
}
