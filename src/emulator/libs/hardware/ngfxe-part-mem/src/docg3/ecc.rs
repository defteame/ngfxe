// SPDX-License-Identifier: MPL-2.0

//! The chip's two codes: a Hamming code over a page's 7 information bytes, and a BCH code over its 520 (the data, the
//! information and the Hamming byte). The chip computes them as the bytes pass; the software corrects.
//!
//! Both are the ones the 9500's driver corrects by \[C:fw: 05.22 `DiskOnChip.dll`, `0x50062A2C` with its table and
//! `0x500627FC` for the Hamming code, `0x50062834` for the BCH code\]: run on this module's parities, those routines
//! find 1 to 4 flipped bits anywhere in 520 bytes, and any one flipped bit of 8 \[C:run\].

/// The bytes the Hamming code covers.
pub const HAMMING_BYTES: usize = 7;
/// The BCH code's parity bytes.
pub const BCH_BYTES: usize = 7;

/// The BCH code's generator without its highest term: the product of the minimal polynomials of a, a^3, a^5 and a^7
/// over GF(2^14) by x^14 + x^10 + x^6 + x + 1, of degree 56 (4 errors of 14 bits).
const GENERATOR: u64 = 0x0042_74B3_22A2_25B3;
/// The remainder's 56 bits.
const REMAINDER: u64 = (1 << 56) - 1;

/// A BCH remainder as the bytes pass, each from its lowest bit.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Bch(pub u64);

impl Bch {
    /// Takes one byte.
    pub fn take(&mut self, b: u8) {
        for k in 0..8 {
            let out = ((self.0 >> 55) & 1) ^ u64::from((b >> k) & 1);
            self.0 = (self.0 << 1) & REMAINDER;
            if out != 0 {
                self.0 ^= GENERATOR;
            }
        }
    }

    /// The parity: the highest term first, from each byte's lowest bit.
    #[must_use]
    pub fn parity(self) -> [u8; BCH_BYTES] {
        let all = (self.0 << 8).reverse_bits();
        let b = all.to_le_bytes();
        [b[0], b[1], b[2], b[3], b[4], b[5], b[6]]
    }
}

/// The parity of a page's covered bytes.
#[must_use]
pub fn bch(bytes: &[u8]) -> [u8; BCH_BYTES] {
    let mut r = Bch::default();
    for b in bytes {
        r.take(*b);
    }
    r.parity()
}

/// One byte into a Hamming state: a product modulo x^8 + x^6 + x + 1.
#[must_use]
pub const fn hamming_step(state: u8, b: u8) -> u8 {
    let v = state ^ b;
    let (mut out, mut term, mut k) = (0u8, 0x91u8, 0);
    while k < 8 {
        if (v >> k) & 1 != 0 {
            out ^= term;
        }
        term = if term & 0x80 != 0 {
            (term << 1) ^ 0x43
        } else {
            term << 1
        };
        k += 1;
    }
    out
}

/// What the Hamming state is inverted by at its end.
pub const HAMMING_END: u8 = 1;

/// The Hamming byte of the information bytes.
#[must_use]
pub fn hamming(info: &[u8; HAMMING_BYTES]) -> u8 {
    info.iter().fold(0, |s, b| hamming_step(s, *b)) ^ HAMMING_END
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parities whose data the phone's own routines were run on, and an erased page's.
    #[test]
    fn the_parities_are_the_ones_the_phone_s_software_corrects_by() {
        assert_eq!(bch(&[0; 520]), [0; 7]);
        assert_eq!(bch(&[0xFF; 520]), [0x30, 0x8D, 0x03, 0xE4, 0x56, 0x38, 0x46]);
        assert_eq!(hamming(&[0xFF; 7]), 0x31);
        // the routine's table: its entries for 1, 2, 4 and 0x80
        assert_eq!([1, 2, 4, 0x80].map(|b| hamming_step(0, b)), [0x91, 0x61, 0xC2, 0xA1]);
    }

    #[test]
    fn a_flipped_bit_shows_in_both() {
        let mut page = [0x5A_u8; 520];
        let (b, info) = (bch(&page), hamming(&[0x5A; 7]));
        page[100] ^= 0x10;
        assert_ne!(bch(&page), b);
        assert_ne!(hamming(&[0x5A, 0x5A, 0x5B, 0x5A, 0x5A, 0x5A, 0x5A]), info);
    }
}
