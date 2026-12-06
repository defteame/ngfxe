// SPDX-License-Identifier: MPL-2.0

//! Host files as sources: positional reads, so concurrent readers never share a cursor; opening a host file as a
//! session root.

use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use ngfxe_bytes::{Cost, IoError, ReadAt, Source};
use ngfxe_fw_core::{Error, NodeId, OpCtx};
use ngfxe_fw_vfs::Session;

/// A host file read positionally. Its length is fixed at open: a file that changes underneath reads as it is now,
/// within that length.
#[derive(Debug)]
pub struct FileSource {
    file: File,
    len: u64,
}

pub(crate) fn io(e: &std::io::Error) -> IoError {
    IoError::Backend {
        code: e.raw_os_error().unwrap_or(-1),
        message: e.kind().to_string().into_boxed_str(),
    }
}

pub(crate) fn host_error(e: &std::io::Error) -> Error {
    Error::Io(io(e))
}

/// Reads up to `buf.len()` bytes of `file` at `off` without moving a cursor another reader shares (`seek_read` on
/// Windows, `pread` on Unix), again when the read is interrupted.
pub(crate) fn pread(file: &File, off: u64, buf: &mut [u8]) -> std::io::Result<usize> {
    loop {
        #[cfg(windows)]
        let r = std::os::windows::fs::FileExt::seek_read(file, buf, off);
        #[cfg(unix)]
        let r = std::os::unix::fs::FileExt::read_at(file, buf, off);
        match r {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            r => return r,
        }
    }
}

impl FileSource {
    /// Opens `path` for reading.
    ///
    /// # Errors
    /// The host's failure as [`Error::Io`].
    pub fn open(path: &Path) -> Result<FileSource, Error> {
        let file = File::open(path).map_err(|e| host_error(&e))?;
        let len = file.metadata().map_err(|e| host_error(&e))?.len();
        Ok(FileSource { file, len })
    }

    /// Opens `path` as a shared [`Source`].
    ///
    /// # Errors
    /// As [`FileSource::open`].
    pub fn source(path: &Path) -> Result<Source, Error> {
        Ok(Arc::new(FileSource::open(path)?))
    }
}

impl ReadAt for FileSource {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        if off >= self.len {
            return Ok(0);
        }
        let n = usize::try_from(self.len.saturating_sub(off)).map_or(buf.len(), |r| r.min(buf.len()));
        pread(&self.file, off, buf.get_mut(..n).unwrap_or_default()).map_err(|e| io(&e))
    }

    fn cost(&self) -> Cost {
        Cost::Local
    }
}

/// Opens a host file as a session root named by its path (private: shown locally, never exported).
///
/// # Errors
/// The host's failure; [`Error::InvalidArg`] when a root of that name is open.
pub fn open_path(session: &Session, path: &Path, ctx: &OpCtx<'_>) -> Result<NodeId, Error> {
    let src = FileSource::source(path)?;
    session.open_source(src, &path.display().to_string(), ctx)
}
