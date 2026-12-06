// SPDX-License-Identifier: MPL-2.0

//! Additive checksums.

/// Adler-32's modulus: the largest prime below 2¹⁶.
const ADLER_MOD: u32 = 65_521;

/// The Adler-32 of `data` (RFC 1950 §8.2): what a zlib stream ends with, over the bytes it inflates to.
#[must_use]
pub fn adler32(data: &[u8]) -> u32 {
    let mut a = Adler32::new();
    a.update(data);
    a.finalize()
}

/// An incremental Adler-32: the checksum of everything fed, in order (a zlib stream's blocks as they are written).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Adler32 {
    /// One plus the bytes, modulo 65,521.
    a: u32,
    /// The sum of every `a`, modulo 65,521.
    b: u32,
}

impl Default for Adler32 {
    fn default() -> Self {
        Self::new()
    }
}

impl Adler32 {
    /// An empty checksum.
    #[must_use]
    pub const fn new() -> Self {
        Adler32 { a: 1, b: 0 }
    }

    /// Feeds `data`.
    pub fn update(&mut self, data: &[u8]) {
        for &x in data {
            // both below the modulus before the add, so neither sum can wrap
            self.a = self.a.wrapping_add(u32::from(x)) % ADLER_MOD;
            self.b = self.b.wrapping_add(self.a) % ADLER_MOD;
        }
    }

    /// The checksum of everything fed: the second sum in the high half, the first in the low.
    #[must_use]
    pub const fn finalize(self) -> u32 {
        (self.b << 16) | self.a
    }
}

/// The sum of the big-endian halfwords of `bytes`, modulo 2¹⁶: the DCT-4 MCU checksum's arithmetic
/// (`docs/formats/hash-folds.md#the-big-endian-halfword-sum`). An odd trailing byte is not summed. Which bytes to pass
/// (the image's closed interval `[0x100, last]`) is the MCU crate's rule.
#[must_use]
pub fn be16_sum(bytes: &[u8]) -> u16 {
    let mut sum: u16 = 0;
    for hw in bytes.chunks_exact(2) {
        if let [hi, lo] = hw {
            sum = sum.wrapping_add(u16::from_be_bytes([*hi, *lo]));
        }
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::{Adler32, adler32, be16_sum};

    #[test]
    fn adler32_vectors() {
        assert_eq!(adler32(b""), 1, "the seed");
        assert_eq!(adler32(b"a"), 0x0062_0062);
        assert_eq!(adler32(b"abc"), 0x024D_0127);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(adler32(b"123456789"), 0x091E_01DE);
        // both sums taken past the modulus
        assert_eq!(adler32(&[0xFF; 5552]), 0xF18F_9B8C);
        let mut a = Adler32::new();
        for _ in 0..16 {
            a.update(&[0xFF; 4096]);
        }
        assert_eq!(a.finalize(), 0x7797_0EF2, "64 KiB of 0xFF");
        let mut a = Adler32::new();
        a.update(b"Wiki");
        a.update(b"");
        a.update(b"pedia");
        assert_eq!(a.finalize(), 0x11E6_0398, "fed in parts");
    }

    #[test]
    fn big_endian_wrapping_and_odd_tails() {
        assert_eq!(be16_sum(&[0x12, 0x34]), 0x1234, "0x1234, never 0x3412");
        assert_eq!(be16_sum(&[0xFF, 0xFF, 0x00, 0x02]), 0x0001, "wraps at 16 bits");
        assert_eq!(be16_sum(&[0x12, 0x34, 0x56]), 0x1234, "the odd byte is not a halfword");
        assert_eq!(be16_sum(&[]), 0);
    }
}
