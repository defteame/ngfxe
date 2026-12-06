// SPDX-License-Identifier: MPL-2.0

//! [`ByteStream`]: bytes read once, in order, from the start: a trace too long to hold whole.

use alloc::string::String;

/// Bytes read in order from the start (a file in a host, a buffer in a test), where [`crate::ReadAt`] reads at an
/// offset. The DR4T comparison and the LST1 reader take one.
pub trait ByteStream {
    /// Reads the next bytes into `out`, returning how many; 0 at the end.
    ///
    /// # Errors
    ///
    /// Whatever the stream cannot deliver, in its words.
    fn read(&mut self, out: &mut [u8]) -> Result<usize, String>;
}

impl ByteStream for &[u8] {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, String> {
        let n = out.len().min(self.len());
        let (Some((head, rest)), Some(to)) = (self.split_at_checked(n), out.get_mut(..n)) else {
            return Ok(0);
        };
        to.copy_from_slice(head);
        *self = rest;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slice_is_read_in_order_to_its_end() {
        let mut s: &[u8] = b"abcdefg";
        let mut out = [0u8; 3];
        assert_eq!(s.read(&mut out), Ok(3));
        assert_eq!(&out, b"abc");
        assert_eq!(s.read(&mut out), Ok(3));
        assert_eq!(&out, b"def");
        assert_eq!(s.read(&mut out), Ok(1), "short only at the end");
        assert_eq!(out[0], b'g');
        assert_eq!(s.read(&mut out), Ok(0));
        assert_eq!(s.read(&mut []), Ok(0));
        assert!(s.is_empty());
    }
}
