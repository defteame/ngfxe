// SPDX-License-Identifier: MPL-2.0

//! [`Unreadable`]: bytes of a known length that cannot be read.

use crate::{IoError, ReadAt};

/// Bytes whose length is known and whose every read fails: a file a container lists whose bytes it does not hold (one
/// outside the image, one a download lost). A read of nothing, or at or past the end, reads nothing; any other is
/// [`IoError::UnexpectedEof`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unreadable {
    len: u64,
}

impl Unreadable {
    /// `len` bytes that cannot be read.
    #[must_use]
    pub const fn new(len: u64) -> Self {
        Unreadable { len }
    }
}

impl ReadAt for Unreadable {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        if off >= self.len || buf.is_empty() {
            return Ok(0);
        }
        Err(IoError::UnexpectedEof {
            offset: off,
            wanted: buf.len() as u64,
            len: 0,
        })
    }
}
