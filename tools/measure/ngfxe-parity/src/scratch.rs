// SPDX-License-Identifier: MPL-2.0

//! The scratch directory: where the runs write their snapshots and traces — outside every git tree (snapshots and
//! traces never go into git), removed with everything in it when the work is done unless it is to be kept.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use ngfxe_testkit::scratch::{FreshDirError, fresh_dir, inside_git_tree};

use crate::Error;

/// A scratch directory.
#[derive(Debug)]
pub struct Scratch {
    root: PathBuf,
    keep: bool,
    next: AtomicU32,
}

impl Scratch {
    /// A fresh directory `ngfxe-parity-<tag>-…` under the system's temporary directory (the test kit's
    /// [`fresh_dir`], the trials' maker too), removed on drop.
    ///
    /// # Errors
    ///
    /// When it would lie in a git tree or cannot be made.
    pub fn temp(tag: &str) -> Result<Scratch, Error> {
        match fresh_dir(&format!("parity-{tag}")) {
            Ok(root) => Ok(Scratch {
                root,
                keep: false,
                next: AtomicU32::new(0),
            }),
            Err(FreshDirError::InGitTree(base)) => Err(Error::Usage(format!(
                "the temporary directory {} is inside a git tree",
                base.display()
            ))),
            Err(FreshDirError::Io(root, e)) => Err(Error::io("make", &root, &e)),
            Err(FreshDirError::NoFreeName) => Err(Error::Run("no free temporary directory name".into())),
        }
    }

    /// `dir` itself, kept after the work (created if missing; refused inside a git tree).
    ///
    /// # Errors
    ///
    /// When it lies in a git tree or cannot be made.
    pub fn keep_in(dir: &Path) -> Result<Scratch, Error> {
        Scratch::made(dir, true)
    }

    /// `dir` itself, emptied first and removed after the work: runs in the same paths every time (the A/B's base
    /// cached — a base's pass made in an earlier run is compared with this run's only when both ran under the same run
    /// root); refused inside a git tree.
    ///
    /// # Errors
    ///
    /// When it lies in a git tree or cannot be made.
    pub fn at(dir: &Path) -> Result<Scratch, Error> {
        let _ = std::fs::remove_dir_all(dir);
        Scratch::made(dir, false)
    }

    /// `dir`, made where it is missing and refused inside a git tree.
    fn made(dir: &Path, keep: bool) -> Result<Scratch, Error> {
        std::fs::create_dir_all(dir).map_err(|e| Error::io("make", dir, &e))?;
        let abs = dir.canonicalize().map_err(|e| Error::io("resolve", dir, &e))?;
        if inside_git_tree(&abs) {
            return Err(Error::Usage(format!(
                "{} is inside a git tree: snapshots and traces never go into git",
                dir.display()
            )));
        }
        Ok(Scratch {
            root: dir.to_path_buf(),
            keep,
            next: AtomicU32::new(0),
        })
    }

    /// The directory.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Whether it is kept.
    #[must_use]
    pub fn kept(&self) -> bool {
        self.keep
    }

    /// A fresh subdirectory `<nn>-<name>` (numbered in the order asked).
    ///
    /// # Errors
    ///
    /// When it cannot be made.
    pub fn dir(&self, name: &str) -> Result<PathBuf, Error> {
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        let d = self.root.join(format!("{n:03}-{name}"));
        std::fs::create_dir_all(&d).map_err(|e| Error::io("make", &d, &e))?;
        Ok(d)
    }

    /// Removes a subdirectory no longer needed (kept scratch keeps everything).
    pub fn drop_dir(&self, dir: &Path) {
        if !self.keep && dir.starts_with(&self.root) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}
