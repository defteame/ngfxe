// SPDX-License-Identifier: MPL-2.0

//! The host services a session is given: the spill store's traits and their host-free default, `MemorySpill`.
//! `ngfxe-fw-host` implements them natively; the library never touches files, clocks or threads itself (the host
//! boundary).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use ngfxe_bytes::{Cost, IoError, MaybeSendSync, ReadAt};
use ngfxe_fw_core::Error;

/// Backing store for large materialisations (one extent of the final length per stream).
pub trait SpillStore: MaybeSendSync {
    /// An extent of exactly `len` bytes.
    ///
    /// # Errors
    /// [`Error::NoMem`] when its memory cannot be had (never a trap), or the host's failure.
    fn alloc(&self, len: u64) -> Result<Box<dyn SpillExtent>, Error>;
}

/// One spilled extent: written once by one producer, read positionally by anyone.
pub trait SpillExtent: ReadAt {
    /// Writes `data` at `off` (inside the extent).
    ///
    /// # Errors
    /// The host's failure, or a write past the extent.
    fn write_at(&self, off: u64, data: &[u8]) -> Result<(), IoError>;
    /// Read-only from here on.
    fn seal(&self);
}

/// The default spill store: memory.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct MemorySpill;

impl SpillStore for MemorySpill {
    fn alloc(&self, len: u64) -> Result<Box<dyn SpillExtent>, Error> {
        let n = usize::try_from(len).map_err(|_| Error::NoMem { wanted: len })?;
        let mut v = Vec::new();
        v.try_reserve_exact(n).map_err(|_| Error::NoMem { wanted: len })?;
        v.resize(n, 0);
        Ok(Box::new(MemoryExtent {
            bytes: Mutex::new(v),
            sealed: AtomicBool::new(false),
        }))
    }
}

/// A [`MemorySpill`] extent.
#[derive(Debug)]
struct MemoryExtent {
    bytes: Mutex<Vec<u8>>,
    sealed: AtomicBool,
}

impl ReadAt for MemoryExtent {
    fn len(&self) -> u64 {
        self.bytes.lock().unwrap_or_else(PoisonError::into_inner).len() as u64
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        let bytes = self.bytes.lock().unwrap_or_else(PoisonError::into_inner);
        let start = usize::try_from(off).unwrap_or(usize::MAX).min(bytes.len());
        let src = bytes.get(start..).unwrap_or_default();
        let n = src.len().min(buf.len());
        if let (Some(d), Some(s)) = (buf.get_mut(..n), src.get(..n)) {
            d.copy_from_slice(s);
        }
        Ok(n)
    }

    fn cost(&self) -> Cost {
        Cost::Memory
    }
}

impl SpillExtent for MemoryExtent {
    fn write_at(&self, off: u64, data: &[u8]) -> Result<(), IoError> {
        if self.sealed.load(Ordering::Acquire) {
            return Err(IoError::Backend {
                code: -1,
                message: "write to a sealed spill extent".into(),
            });
        }
        let mut bytes = self.bytes.lock().unwrap_or_else(PoisonError::into_inner);
        let len = bytes.len() as u64;
        let start = usize::try_from(off).unwrap_or(usize::MAX);
        match start.checked_add(data.len()).and_then(|end| bytes.get_mut(start..end)) {
            Some(dst) => {
                dst.copy_from_slice(data);
                Ok(())
            }
            None => Err(IoError::UnexpectedEof {
                offset: off,
                wanted: data.len() as u64,
                len,
            }),
        }
    }

    fn seal(&self) {
        self.sealed.store(true, Ordering::Release);
    }
}

/// The services a session is created with. The other host service is passed per operation: an
/// [`ExtractSink`](crate::ExtractSink) to `extract`.
#[derive(Clone)]
pub struct HostServices {
    /// Large materialisations.
    pub spill: Arc<dyn SpillStore>,
}

impl Default for HostServices {
    /// The host-free default: spill to memory.
    fn default() -> Self {
        HostServices {
            spill: Arc::new(MemorySpill),
        }
    }
}

impl std::fmt::Debug for HostServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostServices").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::{MemorySpill, SpillStore};

    #[test]
    fn memory_spill_writes_reads_and_seals() {
        let s = MemorySpill;
        let e = s.alloc(60).unwrap();
        e.write_at(10, b"abc").unwrap();
        assert!(e.write_at(59, b"xy").is_err());
        let mut b = [0u8; 4];
        assert_eq!(e.read_at(9, &mut b).unwrap(), 4);
        assert_eq!(&b, b"\0abc");
        e.seal();
        assert!(e.write_at(0, b"z").is_err());
        assert_eq!(e.len(), 60);
    }
}
