// SPDX-License-Identifier: MPL-2.0

//! [`TempFileSpill`]: spill extents as temporary files in the cache directory the surface passes. Each extent is a
//! create-new file of its final length, written positionally by its producer and removed when dropped.

use std::fs::{File, OpenOptions};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use ngfxe_bytes::{Cost, IoError, ReadAt};
use ngfxe_fw_core::Error;
use ngfxe_fw_vfs::{SpillExtent, SpillStore};

use crate::file::{host_error, io, pread};

/// Spill extents in a directory.
#[derive(Debug)]
pub struct TempFileSpill {
    dir: PathBuf,
    counter: AtomicU64,
}

impl TempFileSpill {
    /// A store in `dir` (created on first use).
    #[must_use]
    pub fn new(dir: PathBuf) -> Self {
        TempFileSpill {
            dir,
            counter: AtomicU64::new(0),
        }
    }
}

impl SpillStore for TempFileSpill {
    fn alloc(&self, len: u64) -> Result<Box<dyn SpillExtent>, Error> {
        std::fs::create_dir_all(&self.dir).map_err(|e| host_error(&e))?;
        let n = self.counter.fetch_add(1, Ordering::Relaxed);
        let path = self.dir.join(format!("ngfxe-spill-{}-{n}.tmp", std::process::id()));
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| host_error(&e))?;
        file.set_len(len).map_err(|e| host_error(&e))?;
        Ok(Box::new(TempExtent {
            file,
            path,
            len,
            sealed: AtomicBool::new(false),
        }))
    }
}

#[derive(Debug)]
struct TempExtent {
    file: File,
    path: PathBuf,
    len: u64,
    sealed: AtomicBool,
}

impl TempExtent {
    fn write_raw(&self, off: u64, data: &[u8]) -> std::io::Result<usize> {
        #[cfg(windows)]
        {
            std::os::windows::fs::FileExt::seek_write(&self.file, data, off)
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::FileExt::write_at(&self.file, data, off)
        }
    }
}

impl ReadAt for TempExtent {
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

impl SpillExtent for TempExtent {
    fn write_at(&self, off: u64, data: &[u8]) -> Result<(), IoError> {
        if self.sealed.load(Ordering::Acquire) {
            return Err(IoError::Backend {
                code: -1,
                message: "write to a sealed spill extent".into(),
            });
        }
        if off.saturating_add(data.len() as u64) > self.len {
            return Err(IoError::UnexpectedEof {
                offset: off,
                wanted: data.len() as u64,
                len: self.len,
            });
        }
        let mut done = 0usize;
        while done < data.len() {
            let n = self
                .write_raw(off.saturating_add(done as u64), data.get(done..).unwrap_or_default())
                .map_err(|e| io(&e))?;
            if n == 0 {
                return Err(IoError::Backend {
                    code: -1,
                    message: "a spill write made no progress".into(),
                });
            }
            done = done.saturating_add(n);
        }
        Ok(())
    }

    fn seal(&self) {
        self.sealed.store(true, Ordering::Release);
    }
}

impl Drop for TempExtent {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
