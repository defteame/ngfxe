// SPDX-License-Identifier: MPL-2.0

//! [`Memory`]: bytes in memory, shared.

use alloc::sync::Arc;
use alloc::vec::Vec;

use crate::{Cost, IoError, ReadAt, Source};

/// Bytes in memory, shared (`Arc<[u8]>`). Reads copy; [`ReadAt::as_slice`] is the zero-copy path.
#[derive(Clone, Debug)]
pub struct Memory {
    bytes: Arc<[u8]>,
}

impl Memory {
    /// Takes ownership of `data`.
    #[must_use]
    pub fn new(data: Vec<u8>) -> Self {
        Memory { bytes: Arc::from(data) }
    }

    /// Shares `data`.
    #[must_use]
    pub fn from_arc(data: Arc<[u8]>) -> Self {
        Memory { bytes: data }
    }

    /// `data` as a [`Source`].
    #[must_use]
    pub fn source(data: Vec<u8>) -> Source {
        Arc::new(Memory::new(data))
    }

    /// The bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl ReadAt for Memory {
    fn len(&self) -> u64 {
        self.bytes().len() as u64
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        let data = self.bytes();
        let Ok(start) = usize::try_from(off) else {
            return Ok(0);
        };
        let Some(rest) = data.get(start..) else {
            return Ok(0);
        };
        let n = rest.len().min(buf.len());
        if let (Some(dst), Some(src)) = (buf.get_mut(..n), rest.get(..n)) {
            dst.copy_from_slice(src);
        }
        Ok(n)
    }

    fn as_slice(&self) -> Option<&[u8]> {
        Some(self.bytes())
    }

    fn cost(&self) -> Cost {
        Cost::Memory
    }
}
