// SPDX-License-Identifier: MPL-2.0

//! The abort record both cores keep: what the CPU took, where, and why. Its fields, widths and string semantics are
//! fixed: the cores' state sections save it and the parsed report lines print it.

use core::fmt;

/// The size of an abort record's `source`.
pub const SOURCE_LEN: usize = 56;

/// An abort record's 56-byte `source` text, written by [`SourceBuf::set`].
#[derive(Copy, Clone, PartialEq, Eq)]
pub struct SourceBuf(pub [u8; SOURCE_LEN]);

impl Default for SourceBuf {
    fn default() -> Self {
        Self([0; SOURCE_LEN])
    }
}

impl SourceBuf {
    /// Writes `src`: at most 55 bytes (up to its first NUL), then one NUL; the bytes after it are kept.
    pub fn set(&mut self, src: &str) {
        let mut i = 0;
        for &b in src.as_bytes() {
            if b == 0 || i + 1 >= SOURCE_LEN {
                break;
            }
            self.0[i] = b;
            i += 1;
        }
        self.0[i] = 0;
    }

    /// The string up to the first NUL (lossy for non-UTF-8 bytes: the part before them).
    #[must_use]
    pub fn as_str(&self) -> &str {
        let n = self.0.iter().position(|&b| b == 0).unwrap_or(SOURCE_LEN);
        match core::str::from_utf8(&self.0[..n]) {
            Ok(s) => s,
            Err(e) => core::str::from_utf8(&self.0[..e.valid_up_to()]).unwrap_or(""),
        }
    }
}

impl fmt::Debug for SourceBuf {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

/// One data or prefetch abort the CPU took.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct CpuAbort {
    /// The machine step it was taken at.
    pub step: u64,
    /// The aborted instruction's address.
    pub pc: u32,
    /// The refused access (a prefetch: the instruction's address).
    pub addr: u32,
    /// 1, 2 or 4.
    pub size: u8,
    /// A write.
    pub is_write: bool,
    /// A prefetch abort.
    pub prefetch: bool,
    /// The aborted instruction's state.
    pub thumb: bool,
    /// The CPSR mode it ran in.
    pub mode: u8,
    /// Why, as text.
    pub source: SourceBuf,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_semantics() {
        let mut s = SourceBuf::default();
        s.set("a longer source string");
        s.set("short");
        assert_eq!(s.as_str(), "short");
        // the stale tail survives past the NUL, as `set` leaves it
        assert_eq!(&s.0[5..8], b"\0er");
        let long = "x".repeat(80);
        s.set(&long);
        assert_eq!(s.as_str().len(), 55);
        assert_eq!(s.0[55], 0);
    }
}
