// SPDX-License-Identifier: MPL-2.0

//! The systematic cyclic block codes of 45.003, appended before the convolutional code: the control channels' fire
//! code and the CRCs of the speech, synchronisation, access and packet channels. The decoders use them to detect
//! errors only.
//!
//! Every clause states its code the same way: the bits d(0..K) and parity p(0..r) form the polynomial
//! d(0)D^(K+r−1) + … + d(K−1)D^r + p(0)D^(r−1) + … + p(r−1), which divided by g(D) (degree r) leaves a stated
//! remainder: zero for EFR's CRC, all ones (1 + D + … + D^(r−1)) for every other code here. The parity is therefore
//! d(D)·D^r mod g(D), complemented where the remainder is all ones \[D\].

/// A shortened binary cyclic code in systematic form (45.003's parity and CRC clauses).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Cyclic {
    /// The number of parity bits, the degree of g(D) (at most 63).
    pub r: u8,
    /// g(D) without its D^r term: bit i is the coefficient of D^i.
    pub g: u64,
    /// The remainder is 1 + D + … + D^(r−1), not 0: the parity bits are sent inverted.
    pub ones: bool,
}

/// The product of two polynomials over GF(2) (bit i the coefficient of D^i), for a generator stated as a product.
#[must_use]
pub const fn gf2_mul(a: u64, b: u64) -> u64 {
    let mut p = 0u64;
    let mut i = 0;
    while i < 64 {
        if (b >> i) & 1 != 0 {
            p ^= a << i;
        }
        i += 1;
    }
    p
}

/// A polynomial from its exponents: `poly(&[23, 0])` is D^23 + 1.
#[must_use]
pub const fn poly(exponents: &[u8]) -> u64 {
    let mut p = 0u64;
    let mut i = 0;
    while i < exponents.len() {
        p |= 1 << exponents[i];
        i += 1;
    }
    p
}

/// The fire code's generator, g(D) = (D^23 + 1)(D^17 + D^3 + 1) (§4.1.2), in full: degree 40.
pub const FIRE_G: u64 = gf2_mul(poly(&[23, 0]), poly(&[17, 3, 0]));

/// The fire code of SACCH, BCCH, PCH, AGCH, SDCCH, CBCH, FACCH and PDTCH CS-1: 40 parity bits over a 184-bit
/// block, remainder 1 + D + … + D^39 (§4.1.2).
pub const FIRE: Cyclic = Cyclic {
    r: 40,
    g: FIRE_G & !(1 << 40),
    ones: true,
};

/// The 3-bit CRC over the 50 class-1a bits of TCH/FS and TCH/EFS: g(D) = D^3 + D + 1, remainder 1 + D + D^2
/// (§3.1.2.1).
pub const TCH_FS: Cyclic = Cyclic {
    r: 3,
    g: poly(&[1, 0]),
    ones: true,
};

/// EFR's 8-bit CRC over 65 of its most important bits: g(D) = D^8 + D^4 + D^3 + D^2 + 1, remainder 0 (§3.1.1.1).
pub const EFR: Cyclic = Cyclic {
    r: 8,
    g: poly(&[4, 3, 2, 0]),
    ones: false,
};

/// The 6-bit CRC over class 1a of an AMR speech frame: g(D) = D^6 + D^5 + D^3 + D^2 + D + 1, remainder
/// 1 + D + … + D^5 (§3.9.4.3).
pub const AMR: Cyclic = Cyclic {
    r: 6,
    g: poly(&[5, 3, 2, 1, 0]),
    ones: true,
};

/// The SCH's 10 parity bits: g(D) = D^10 + D^8 + D^6 + D^5 + D^4 + D^2 + 1, remainder 1 + D + … + D^9 (§4.7).
pub const SCH: Cyclic = Cyclic {
    r: 10,
    g: poly(&[8, 6, 5, 4, 2, 0]),
    ones: true,
};

/// The 6 parity bits of an access burst, 8 or 11 information bits: g(D) = D^6 + D^5 + D^3 + D^2 + D + 1,
/// remainder D^5 + D^4 + D^3 + D^2 + D + 1 (§4.6.1, §5.3.2.2), as [`AMR`].
pub const RACH: Cyclic = Cyclic {
    r: 6,
    g: poly(&[5, 3, 2, 1, 0]),
    ones: true,
};

/// The 16-bit block check sequence of PDTCH CS-2, CS-3 and CS-4: g(D) = D^16 + D^12 + D^5 + 1, remainder
/// 1 + D + … + D^15 (§5.1.2.2, §5.1.3.2, §5.1.4.2).
pub const PDTCH: Cyclic = Cyclic {
    r: 16,
    g: poly(&[12, 5, 0]),
    ones: true,
};

impl Cyclic {
    /// All r parity positions set.
    const fn mask(&self) -> u64 {
        u64::MAX >> (64 - self.r as u32)
    }

    /// d(D)·D^r mod g(D) for the bits `d` (d(0) the highest power): bit i of the result is the coefficient of D^i.
    #[must_use]
    pub fn remainder(&self, d: &[u8]) -> u64 {
        let top = 1u64 << (self.r - 1);
        let mut reg = 0u64;
        for &b in d {
            let feedback = u64::from(((reg & top) != 0) as u8 ^ (b & 1));
            reg = (reg << 1) & self.mask();
            if feedback != 0 {
                reg ^= self.g;
            }
        }
        reg
    }

    /// The parity bits p(0..r) of `d` as a word: bit r−1−i is p(i).
    #[must_use]
    pub fn parity_word(&self, d: &[u8]) -> u64 {
        let rem = self.remainder(d);
        if self.ones { rem ^ self.mask() } else { rem }
    }

    /// The parity bits of `d` into `p` (p(0) the coefficient of D^(r−1)).
    ///
    /// # Panics
    ///
    /// If `p` is not r bits long.
    pub fn parity(&self, d: &[u8], p: &mut [u8]) {
        assert_eq!(p.len(), usize::from(self.r), "a parity of {} bits", self.r);
        let w = self.parity_word(d);
        let r = p.len();
        for (i, pi) in p.iter_mut().enumerate() {
            *pi = ((w >> (r - 1 - i)) & 1) as u8;
        }
    }

    /// Whether `p` are the parity bits of `d`.
    #[must_use]
    pub fn check(&self, d: &[u8], p: &[u8]) -> bool {
        p.len() == usize::from(self.r) && self.parity_word(d) == word(p)
    }
}

/// Bits as a word, the first the most significant.
fn word(bits: &[u8]) -> u64 {
    bits.iter().fold(0u64, |w, &b| (w << 1) | u64::from(b & 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// §4.1.2's product expands to D^40 + D^26 + D^23 + D^17 + D^3 + 1.
    #[test]
    fn the_fire_generator_expands() {
        assert_eq!(FIRE_G, poly(&[40, 26, 23, 17, 3, 0]));
    }

    /// An all-zero block has the all-ones parity of every clause with that remainder, and zero parity for EFR's.
    #[test]
    fn a_zero_block_has_the_stated_remainder_as_parity() {
        for code in [FIRE, TCH_FS, AMR, SCH, RACH, PDTCH] {
            assert_eq!(code.parity_word(&[0; 30]), code.mask());
        }
        assert_eq!(EFR.parity_word(&[0; 65]), 0);
    }
}
