// SPDX-License-Identifier: MPL-2.0

//! The Phoenix record sums: two 8-bit rules that differ by exactly one (confusing them rejects every record) and two
//! XOR folds:
//!
//! ```text
//! ones(bytes) = (Σ bytes mod 256) XOR 0xFF       header sums (FlsHeaderSum)
//! twos(bytes) = (−Σ bytes) mod 256 = ones + 1    data sums of 0x14, 0x2E, 0x28 (FlsDataSum, Rec28DataSum)
//! xor16_be    = XOR of the big-endian halfwords   BB5 0x54/0x5D data (Bb5Xor16), never the DCT-4 byte sum
//! Xor32Le     = XOR of the little-endian words    a Bluetooth group's 0x26 image XOR (BtLenXor)
//! ```
//!
//! The "+1" of the data sum is universal (7,512/7,512 containers, the 8310 included), not TriX's "8310 fix". An odd
//! trailing byte of `xor16_be` is the high byte of a final halfword, and a partial word of `Xor32Le` is zero-padded;
//! neither case was measured (the payloads are word multiples), so they are only defined here to stay total.

/// The byte sum mod 256.
#[must_use]
pub fn sum8(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |s, b| s.wrapping_add(*b))
}

/// The one's-complement header sum.
#[must_use]
pub fn ones(bytes: &[u8]) -> u8 {
    sum8(bytes) ^ 0xFF
}

/// The two's-complement data sum.
#[must_use]
pub fn twos(bytes: &[u8]) -> u8 {
    sum8(bytes).wrapping_neg()
}

/// The XOR of the big-endian halfwords.
#[must_use]
pub fn xor16_be(bytes: &[u8]) -> u16 {
    let mut x = 0u16;
    let mut chunks = bytes.chunks_exact(2);
    for c in &mut chunks {
        if let Ok(h) = <[u8; 2]>::try_from(c) {
            x ^= u16::from_be_bytes(h);
        }
    }
    if let [last] = chunks.remainder() {
        x ^= u16::from(*last) << 8;
    }
    x
}

/// The XOR of the little-endian words over several payloads concatenated (a group's `0x20` chunks), without
/// concatenating them: `carry` holds the bytes of a word still open between payloads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Xor32Le {
    x: u32,
    carry: [u8; 4],
    fill: usize,
}

impl Xor32Le {
    /// Folds `bytes` in.
    pub fn update(&mut self, bytes: &[u8]) {
        for &b in bytes {
            if let Some(slot) = self.carry.get_mut(self.fill) {
                *slot = b;
            }
            self.fill = self.fill.saturating_add(1);
            if self.fill == 4 {
                self.x ^= u32::from_le_bytes(self.carry);
                self.fill = 0;
            }
        }
    }

    /// The fold so far (an open word zero-padded).
    #[must_use]
    pub fn value(&self) -> u32 {
        if self.fill == 0 {
            return self.x;
        }
        let mut w = [0u8; 4];
        for (d, s) in w.iter_mut().zip(self.carry.iter().take(self.fill)) {
            *d = *s;
        }
        self.x ^ u32::from_le_bytes(w)
    }
}

#[cfg(test)]
mod tests {
    use super::{Xor32Le, ones, twos, xor16_be};

    /// The XOR of the little-endian 32-bit words in one pass (a partial final word zero-padded): what the streamed
    /// fold must give.
    fn xor32_le(bytes: &[u8]) -> u32 {
        bytes.chunks(4).fold(0, |x, c| {
            let mut w = [0u8; 4];
            w[..c.len()].copy_from_slice(c);
            x ^ u32::from_le_bytes(w)
        })
    }

    #[test]
    fn the_two_byte_sums_differ_by_one() {
        let b = [0x14u8, 0x01, 0x00, 0x00, 0x00];
        assert_eq!(ones(&b), !0x15);
        assert_eq!(twos(&b), 0x15u8.wrapping_neg());
        assert_eq!(twos(&b), ones(&b).wrapping_add(1));
        assert_eq!((ones(&[]), twos(&[])), (0xFF, 0x00));
    }

    #[test]
    fn xor_folds() {
        assert_eq!(xor16_be(&[0x12, 0x34, 0x00, 0x04]), 0x1230);
        assert_eq!(xor16_be(&[0x12]), 0x1200);
        assert_eq!(xor32_le(&[1, 0, 0, 0, 2, 0, 0, 0]), 3);
        assert_eq!(xor32_le(&[1, 2]), 0x0201);
        let mut s = Xor32Le::default();
        s.update(&[1, 0, 0]);
        s.update(&[0, 2, 0, 0, 0, 9]);
        assert_eq!(s.value(), xor32_le(&[1, 0, 0, 0, 2, 0, 0, 0, 9]));
    }
}
