// SPDX-License-Identifier: MPL-2.0

//! [`FsSink`]: extraction into a host directory. Files are created with create-new semantics, so nothing is
//! overwritten (an existing name is an error the layout's `.dupN` rule avoids); a target inside a git work tree is
//! refused unless the caller allows it (`Guard::OutputInGitTree`), so tests and tools never write into the checkout by
//! accident.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use ngfxe_fw_core::{Error, Guard};
use ngfxe_fw_vfs::{BundleManifest, ExtractSink, SafePath, SinkWriter};
use ngfxe_host::files::inside_git_tree;

use crate::file::host_error;

/// Options of an [`FsSink`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FsSinkOptions {
    /// Allow a target inside a git work tree (the default refuses it).
    pub allow_git_tree: bool,
}

/// Extraction into a host directory.
#[derive(Debug)]
pub struct FsSink {
    root: PathBuf,
    manifest: Option<BundleManifest>,
}

impl FsSink {
    /// A sink writing below `root` (created when missing).
    ///
    /// # Errors
    /// [`Error::Rejected`] with [`Guard::OutputInGitTree`] for a target inside a git work tree without
    /// `allow_git_tree`; the host's failure creating `root`.
    pub fn new(root: &Path, opts: FsSinkOptions) -> Result<FsSink, Error> {
        if !opts.allow_git_tree && inside_git_tree(root) {
            return Err(Error::Rejected {
                node: None,
                guard: Guard::OutputInGitTree,
            });
        }
        std::fs::create_dir_all(root).map_err(|e| host_error(&e))?;
        Ok(FsSink {
            root: root.to_path_buf(),
            manifest: None,
        })
    }

    fn path(&self, p: &SafePath) -> PathBuf {
        p.components().iter().fold(self.root.clone(), |acc, c| acc.join(c))
    }

    /// The manifest the extraction ended with.
    #[must_use]
    pub fn manifest(&self) -> Option<&BundleManifest> {
        self.manifest.as_ref()
    }
}

struct FsWriter {
    file: Option<File>,
    path: PathBuf,
}

impl SinkWriter for FsWriter {
    fn write(&mut self, data: &[u8]) -> Result<(), Error> {
        match self.file.as_mut() {
            Some(f) => f.write_all(data).map_err(|e| host_error(&e)),
            None => Err(Error::State),
        }
    }

    fn commit(mut self: Box<Self>) -> Result<(), Error> {
        let f = self.file.take().ok_or(Error::State)?;
        f.sync_all().map_err(|e| host_error(&e))
    }
}

impl Drop for FsWriter {
    fn drop(&mut self) {
        // a writer dropped before its commit leaves no partial file behind
        if self.file.take().is_some() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

impl ExtractSink for FsSink {
    fn create_dir(&mut self, p: &SafePath) -> Result<(), Error> {
        std::fs::create_dir_all(self.path(p)).map_err(|e| host_error(&e))
    }

    fn create_file(&mut self, p: &SafePath, _size_hint: u64) -> Result<Box<dyn SinkWriter + '_>, Error> {
        let path = self.path(p);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| host_error(&e))?;
        }
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    Error::Rejected {
                        node: None,
                        guard: Guard::OutputExists,
                    }
                } else {
                    host_error(&e)
                }
            })?;
        Ok(Box::new(FsWriter { file: Some(file), path }))
    }

    fn finish(&mut self, manifest: &BundleManifest) -> Result<(), Error> {
        self.manifest = Some(manifest.clone());
        Ok(())
    }
}
