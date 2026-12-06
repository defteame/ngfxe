// SPDX-License-Identifier: MPL-2.0

//! FNV-1a, 64-bit and 32-bit (`docs/formats/hash-folds.md#fnv-1a-64-over-bytes`).
//!
//! The 64-bit form: one byte at a time, `h = (h ^ b) * prime` modulo 2⁶⁴, from the offset basis. Words fold as their
//! bytes in the order each fold defines (the word forms below name theirs; a snapshot's large facts fold as bytes,
//! [`fnv1a64_of`]), so a fold is host-independent. Every form is a `const fn`, so a constant can hold a hash (the
//! catalogue's configuration hash).

/// The FNV-1a-64 offset basis.
pub const FNV1A64_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
/// The FNV-1a-64 prime.
pub const FNV1A64_PRIME: u64 = 0x0000_0100_0000_01B3;
/// The FNV-1a-32 offset basis.
pub const FNV1A32_OFFSET: u32 = 0x811C_9DC5;
/// The FNV-1a-32 prime.
pub const FNV1A32_PRIME: u32 = 0x0100_0193;

/// One byte into a 64-bit hash.
#[inline]
#[must_use]
pub const fn fnv1a64_byte(h: u64, b: u8) -> u64 {
    (h ^ b as u64).wrapping_mul(FNV1A64_PRIME)
}

/// Bytes into a 64-bit hash, continuing from `h` ([`FNV1A64_OFFSET`] to start).
#[must_use]
pub const fn fnv1a64(mut h: u64, mut bytes: &[u8]) -> u64 {
    while let [b, rest @ ..] = bytes {
        h = fnv1a64_byte(h, *b);
        bytes = rest;
    }
    h
}

/// Bytes into a 64-bit hash from the offset basis: `fnv1a64(FNV1A64_OFFSET, bytes)`.
#[inline]
#[must_use]
pub const fn fnv1a64_of(bytes: &[u8]) -> u64 {
    fnv1a64(FNV1A64_OFFSET, bytes)
}

/// A 16-bit word folded least-significant byte first (the HLE's layout digest of a build's DSP tables).
#[inline]
#[must_use]
pub const fn fnv1a64_u16_le(h: u64, v: u16) -> u64 {
    let b = v.to_le_bytes();
    fnv1a64_byte(fnv1a64_byte(h, b[0]), b[1])
}

/// A 32-bit word folded least-significant byte first, whatever the host or guest order: the translator's copies'
/// digest of a block's code, each halfword a word.
#[inline]
#[must_use]
pub const fn fnv1a64_u32_le(h: u64, v: u32) -> u64 {
    let b = v.to_le_bytes();
    fnv1a64_byte(fnv1a64_byte(fnv1a64_byte(fnv1a64_byte(h, b[0]), b[1]), b[2]), b[3])
}

/// A 32-bit word folded most-significant byte first (the boot guard's,
/// `docs/formats/hash-folds.md#the-boot-guard-fold`).
#[inline]
#[must_use]
pub const fn fnv1a64_u32_be(h: u64, v: u32) -> u64 {
    let b = v.to_be_bytes();
    fnv1a64_byte(fnv1a64_byte(fnv1a64_byte(fnv1a64_byte(h, b[0]), b[1]), b[2]), b[3])
}

/// Bytes into a 32-bit FNV-1a hash, continuing from `h` ([`FNV1A32_OFFSET`] to start): the DCT-3 firmware id over the
/// 32-byte version window.
#[must_use]
pub const fn fnv1a32(mut h: u32, mut bytes: &[u8]) -> u32 {
    while let [b, rest @ ..] = bytes {
        h = (h ^ *b as u32).wrapping_mul(FNV1A32_PRIME);
        bytes = rest;
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reference_vectors() {
        // the FNV reference vectors (Fowler/Noll/Vo): "", "a", "foobar"
        assert_eq!(fnv1a64(FNV1A64_OFFSET, b""), 0xCBF2_9CE4_8422_2325);
        assert_eq!(fnv1a64(FNV1A64_OFFSET, b"a"), 0xAF63_DC4C_8601_EC8C);
        assert_eq!(fnv1a64(FNV1A64_OFFSET, b"foobar"), 0x8594_4171_F739_67E8);
        assert_eq!(fnv1a32(FNV1A32_OFFSET, b""), 0x811C_9DC5);
        assert_eq!(fnv1a32(FNV1A32_OFFSET, b"a"), 0xE40C_292C);
        assert_eq!(fnv1a32(FNV1A32_OFFSET, b"foobar"), 0xBF9C_F968);
    }

    #[test]
    fn words_fold_as_their_bytes_in_the_named_order() {
        let w = 0x1122_3344u32;
        assert_eq!(
            fnv1a64_u32_le(FNV1A64_OFFSET, w),
            fnv1a64(FNV1A64_OFFSET, &[0x44, 0x33, 0x22, 0x11])
        );
        assert_eq!(
            fnv1a64_u32_be(FNV1A64_OFFSET, w),
            fnv1a64(FNV1A64_OFFSET, &[0x11, 0x22, 0x33, 0x44])
        );
        assert_eq!(
            fnv1a64_u16_le(FNV1A64_OFFSET, 0x1122),
            fnv1a64(FNV1A64_OFFSET, &[0x22, 0x11])
        );
    }

    #[test]
    fn a_constant_folds_where_it_is_evaluated() {
        const FOOBAR: u64 = fnv1a64_of(b"foobar");
        const FOOBAR32: u32 = fnv1a32(FNV1A32_OFFSET, b"foobar");
        assert_eq!(FOOBAR, 0x8594_4171_F739_67E8);
        assert_eq!(FOOBAR32, 0xBF9C_F968);
    }
}
