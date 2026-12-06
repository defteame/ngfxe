// SPDX-License-Identifier: MPL-2.0

//! Scratch directories outside every git tree (an external tool's outputs go there; snapshots and traces never go into
//! git): [`fresh_dir`], the maker of a fresh one, under the trials' [`TempDir`] and the A/B's run root
//! (`ngfxe_parity::Scratch`).
//!
//! A [`TempDir`] is removed when it is dropped, except where a person would look at what is in it:
//!
//! - **a failed test's**: dropped while its thread panics, or [`TempDir::finish`]ed with an `Err`, it stays and its
//!   path is printed;
//! - **a switch's**: [`TempDir::keep_if`] keeps it, its path printed, when a trial's boolean switch is on
//!   (`NGFXE_INTERNET_KEEP=1`);
//! - **a named folder's**: [`TempDir::in_or_fresh`] makes it inside the folder a trial's path-valued variable names
//!   (`NGFXE_CONTENT_KEEP=DIR`), which the person keeps.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::trial::say;

/// Whether `p` lies inside a git working tree (it or an ancestor holds `.git`): the host's
/// (`ngfxe_host::files::inside_git_tree`).
pub use ngfxe_host::files::inside_git_tree;

/// Why [`fresh_dir`] made no directory.
#[derive(Debug)]
pub enum FreshDirError {
    /// The system's temporary directory lies in a git tree.
    InGitTree(PathBuf),
    /// A candidate could not be made, for another reason than its name being taken.
    Io(PathBuf, std::io::Error),
    /// Every candidate name was taken.
    NoFreeName,
}

impl std::fmt::Display for FreshDirError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FreshDirError::InGitTree(base) => write!(f, "{} is inside a git tree", base.display()),
            FreshDirError::Io(path, e) => write!(f, "{}: {e}", path.display()),
            FreshDirError::NoFreeName => f.write_str("no free temporary directory name"),
        }
    }
}

impl std::error::Error for FreshDirError {}

/// A fresh directory `ngfxe-<tag>-<pid>-<thread>-<nanos>-<n>` under the system's temporary directory, outside every
/// git tree (made with `create_dir`, so two callers never share one).
///
/// # Errors
/// When the temporary directory lies in a git tree, a candidate cannot be made, or no name is free.
pub fn fresh_dir(tag: &str) -> Result<PathBuf, FreshDirError> {
    let base = std::env::temp_dir();
    if inside_git_tree(&base) {
        return Err(FreshDirError::InGitTree(base));
    }
    let thread = format!("{:?}", std::thread::current().id())
        .chars()
        .filter(char::is_ascii_digit)
        .collect::<String>();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    for n in 0..1000u32 {
        let path = base.join(format!("ngfxe-{tag}-{}-{thread}-{nanos}-{n}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(FreshDirError::Io(path, e)),
        }
    }
    Err(FreshDirError::NoFreeName)
}

/// What a [`TempDir`]'s drop does with its directory.
#[derive(Debug, PartialEq, Eq)]
enum Keep {
    /// Removes it, unless the thread is panicking.
    No,
    /// Leaves it and says its path: the test failed ([`TempDir::finish`]).
    Failed,
    /// Leaves it and says its path: the switch named is on ([`TempDir::keep_if`]).
    Switch(String),
    /// Leaves it: the folder a variable named ([`TempDir::in_or_fresh`]).
    Named,
}

/// A temporary directory outside every git tree, removed with everything in it on drop — kept, its path printed, when
/// the test failed (the module's docs).
#[derive(Debug)]
pub struct TempDir {
    path: PathBuf,
    keep: Keep,
}

impl TempDir {
    /// A fresh directory ([`fresh_dir`]) under the system temporary directory.
    ///
    /// # Errors
    /// When the directory lies in a git tree or cannot be created.
    pub fn new(tag: &str) -> Result<TempDir, String> {
        let path = fresh_dir(tag).map_err(|e| e.to_string())?;
        Ok(TempDir { path, keep: Keep::No })
    }

    /// The directory kept on drop, its path printed, when the switch `var` is on (`ngfxe_host::roots::flag`: set, and
    /// not `0`): a trial's `NGFXE_…_KEEP`.
    #[must_use]
    pub fn keep_if(self, var: &str) -> TempDir {
        let on = ngfxe_host::roots::flag(var);
        self.keep_when(var, on)
    }

    fn keep_when(mut self, var: &str, on: bool) -> TempDir {
        if on && self.keep == Keep::No {
            self.keep = Keep::Switch(var.to_owned());
        }
        self
    }

    /// `rel` (a `/`-separated path) inside the folder the variable `var` names, emptied and made, and kept; a fresh
    /// [`TempDir::new`]`(tag)` when `var` is unset or empty: a trial's `NGFXE_…_KEEP=DIR`.
    ///
    /// # Errors
    /// When `var`'s folder lies in a git tree (a run's files hold what the phone wrote), `rel` names no folder inside it
    /// (empty, or with a `.` or `..` part), or the directory cannot be made.
    pub fn in_or_fresh(var: &str, rel: &str, tag: &str) -> Result<TempDir, String> {
        TempDir::in_or_fresh_of(var, crate::corpus::process_env(var), rel, tag)
    }

    fn in_or_fresh_of(var: &str, value: Option<OsString>, rel: &str, tag: &str) -> Result<TempDir, String> {
        let Some(root) = value.map(PathBuf::from) else {
            return TempDir::new(tag);
        };
        let root = std::path::absolute(&root).unwrap_or(root);
        if inside_git_tree(&root) {
            return Err(format!(
                "{var}={} is inside a git tree (a run's files hold what the phone wrote)",
                root.display()
            ));
        }
        let parts: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
        if parts.is_empty() || parts.iter().any(|s| *s == "." || *s == "..") {
            return Err(format!("{var}: `{rel}` names no folder inside {}", root.display()));
        }
        let path = parts.iter().fold(root, |p, s| p.join(s));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(TempDir {
            path,
            keep: Keep::Named,
        })
    }

    /// The directory.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the drop leaves the directory whatever the test's end: a switch's, or a named folder's.
    #[must_use]
    pub fn kept(&self) -> bool {
        matches!(self.keep, Keep::Switch(_) | Keep::Named)
    }

    /// Ends the directory with a trial's outcome, `r`, which it returns: an `Err` leaves it and says its path, as a
    /// panic does, for a trial that fails by returning one; `Ok` removes it unless it is kept.
    ///
    /// # Errors
    /// `r`'s.
    pub fn finish<T, E>(mut self, r: Result<T, E>) -> Result<T, E> {
        if r.is_err() && self.keep == Keep::No {
            self.keep = Keep::Failed;
        }
        r
    }

    /// Writes `data` to `name` inside the directory and returns its path.
    ///
    /// # Errors
    /// The I/O error, as text.
    pub fn write(&self, name: &str, data: &[u8]) -> Result<PathBuf, String> {
        let p = self.path.join(name);
        fs::write(&p, data).map_err(|e| format!("{}: {e}", p.display()))?;
        Ok(p)
    }

    /// Reads `rel` inside the directory.
    ///
    /// # Errors
    /// The I/O error, as text.
    pub fn read(&self, rel: &str) -> Result<Vec<u8>, String> {
        let p = rel
            .split(['/', '\\'])
            .filter(|c| !c.is_empty())
            .fold(self.path.clone(), |p, c| p.join(c));
        fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        match &self.keep {
            Keep::Named => {}
            Keep::Switch(var) => say(&format!("{var}: kept {}", self.path.display())),
            Keep::Failed => say(&format!("kept {} (the test failed)", self.path.display())),
            Keep::No if std::thread::panicking() => say(&format!("kept {} (the test failed)", self.path.display())),
            Keep::No => {
                let _ = fs::remove_dir_all(&self.path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{TempDir, fresh_dir, inside_git_tree};

    #[test]
    fn temp_dirs_live_outside_git_and_vanish() {
        let t = TempDir::new("scratch-test").unwrap();
        assert!(!inside_git_tree(t.path()));
        assert!(!t.kept());
        let p = t.write("x.bin", b"abc").unwrap();
        assert_eq!(t.read("x.bin").unwrap(), b"abc");
        let dir = t.path().to_path_buf();
        drop(t);
        assert!(!dir.exists() && !p.exists());
    }

    #[test]
    fn two_fresh_dirs_are_two() {
        let (a, b) = (fresh_dir("scratch-twice").unwrap(), fresh_dir("scratch-twice").unwrap());
        assert_ne!(a, b);
        assert!(a.is_dir() && b.is_dir());
        let _ = (std::fs::remove_dir(&a), std::fs::remove_dir(&b));
    }

    #[test]
    fn a_failed_tests_dir_stays() {
        // a panic's unwinding drops it
        let t = TempDir::new("scratch-panic").unwrap();
        let dir = t.path().to_path_buf();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _held = t;
            panic!("a panic this test makes on purpose");
        }));
        assert!(r.is_err() && dir.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
        // an Err finished with
        let t = TempDir::new("scratch-err").unwrap();
        let dir = t.path().to_path_buf();
        assert_eq!(t.finish(Err::<(), _>("failed")), Err("failed"));
        assert!(dir.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
        // an Ok removes it
        let t = TempDir::new("scratch-ok").unwrap();
        let dir = t.path().to_path_buf();
        assert_eq!(t.finish(Ok::<_, ()>(7)), Ok(7));
        assert!(!dir.exists());
    }

    #[test]
    fn a_switch_on_keeps_the_dir() {
        let t = TempDir::new("scratch-switch")
            .unwrap()
            .keep_when("NGFXE_SCRATCH_KEEP", true);
        assert!(t.kept());
        let dir = t.path().to_path_buf();
        drop(t);
        assert!(dir.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
        let t = TempDir::new("scratch-switch-off")
            .unwrap()
            .keep_when("NGFXE_SCRATCH_KEEP", false);
        let dir = t.path().to_path_buf();
        drop(t);
        assert!(!dir.exists());
    }

    #[test]
    fn a_named_folder_is_emptied_made_and_kept() {
        let root = TempDir::new("scratch-named").unwrap();
        let value = Some(root.path().as_os_str().to_owned());
        let stale = root.path().join("a").join("b");
        std::fs::create_dir_all(&stale).unwrap();
        std::fs::write(stale.join("old"), b"x").unwrap();
        let t = TempDir::in_or_fresh_of("NGFXE_SCRATCH_DIR", value.clone(), "a/b", "unused").unwrap();
        assert_eq!(t.path(), stale);
        assert!(t.kept() && t.path().is_dir() && !stale.join("old").exists());
        drop(t);
        assert!(stale.is_dir());
        // nothing that would empty the named folder itself, or leave it
        for rel in ["", "/", "a/..", "./a"] {
            assert!(
                TempDir::in_or_fresh_of("NGFXE_SCRATCH_DIR", value.clone(), rel, "unused").is_err(),
                "{rel}"
            );
        }
        assert!(root.path().is_dir());
        // unset: a fresh one, removed
        let t = TempDir::in_or_fresh_of("NGFXE_SCRATCH_DIR", None, "a/b", "scratch-unnamed").unwrap();
        assert!(!t.kept() && t.path() != stale);
        let dir = t.path().to_path_buf();
        drop(t);
        assert!(!dir.exists());
    }

    #[test]
    fn a_named_folder_in_a_git_tree_is_refused() {
        let here = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        if !inside_git_tree(&here) {
            return; // a source tree without git
        }
        let e = TempDir::in_or_fresh_of("NGFXE_SCRATCH_DIR", Some(here.into_os_string()), "x", "unused").unwrap_err();
        assert!(e.contains("inside a git tree"), "{e}");
    }
}
