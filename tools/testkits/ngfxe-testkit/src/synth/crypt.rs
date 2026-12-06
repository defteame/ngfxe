// SPDX-License-Identifier: MPL-2.0

//! DCT4Crypt, the slow reference: written bit by bit from the measured spec, sharing no code with `ngfxe-fw-crypt`, so
//! a fixture encrypted here and decrypted there proves the product, not an echo of it.
//!
//! The transform, per big-endian halfword at absolute flash address `addr`: `ct = EN(pt ^ k) ^ A(addr)`, where `EN` is
//! the GF(2)-linear map whose column for plaintext bit `i` is `MBIT[i]`, and `A(addr)` XORs `MADDR[i]` for every set
//! address bit `i + 1` (bits 1..24) and `v` for every `(mask, v)` of `MADDR_ADJ` whose mask bits are all set. The
//! inverse used by [`decrypt`] is the exhaustive 65,536-entry table of `EN` inverted by lookup — deliberately naive
//! (the product derives its inverse by Gaussian elimination).
//!
//! Validated by: raw `.fls` → decrypted `.bin` byte-identical on RH-20 04.07/04.08 and RH-30 03.12, and 44 images of
//! prior work; the three anchor installers (RH-20 DP 7.0 and 14.0, RM-37 EMEA_APAC 9.0) re-measure it on the corpus.
//! The constants are algorithm facts, measured; no key value appears here — fixtures draw their keys from a seeded
//! generator.

/// `MBIT`: the column of `EN` for plaintext bit `i`.
const MBIT: [u16; 16] = [
    0x1221, 0xA91A, 0x52A5, 0x0908, 0xA918, 0x1020, 0xFFFF, 0x52A1, 0x0100, 0x1220, 0xAD1A, 0x0900, 0x1000, 0x2908,
    0x5221, 0xA908,
];

/// `MADDR`: the contribution of address bit `i + 1` (bits 14 and 23 contribute nothing linearly).
const MADDR: [u16; 24] = [
    0x0FAE, 0x3E7F, 0xC99F, 0xD6F7, 0xA71B, 0x14C4, 0x52A5, 0xCBB1, 0x4285, 0xEFDF, 0xDFF7, 0x5080, 0xEE9F, 0x0000,
    0x8432, 0x5221, 0x4084, 0xA91A, 0x56E7, 0xB93A, 0x5B21, 0xA818, 0x0000, 0xEFDF,
];

/// `MADDR_ADJ`: `(mask, value)`, XORed in when every bit of `mask` is set in the address.
const MADDR_ADJ: [(u32, u16); 25] = [
    (0x00140, 0x1000),
    (0x00220, 0x52A1),
    (0x00480, 0x1221),
    (0x00600, 0xB928),
    (0x00810, 0x5221),
    (0x00840, 0x1220),
    (0x00900, 0x2008),
    (0x01020, 0x1221),
    (0x01080, 0x0908),
    (0x01100, 0x52A1),
    (0x02020, 0x0100),
    (0x02080, 0xFBBD),
    (0x04010, 0xA91A),
    (0x04040, 0xA908),
    (0x08008, 0x2908),
    (0x09000, 0x1000),
    (0x0A000, 0xBD3A),
    (0x10010, 0xAD1A),
    (0x10040, 0x5221),
    (0x10400, 0x0908),
    (0x20200, 0x53A5),
    (0x40040, 0xA91A),
    (0x44000, 0x1B20),
    (0x80100, 0xA918),
    (0x80_0000, 0xB908),
];

/// `EN(x)`: the XOR of `MBIT[i]` over the set bits `i` of `x`, one bit at a time.
#[must_use]
pub fn en(x: u16) -> u16 {
    let mut out = 0;
    for (i, col) in MBIT.iter().enumerate() {
        if (x >> i) & 1 == 1 {
            out ^= col;
        }
    }
    out
}

/// `A(addr)`, term by term.
#[must_use]
pub fn a(addr: u32) -> u16 {
    let mut m = 0;
    for (i, v) in MADDR.iter().enumerate() {
        if (addr >> (i + 1)) & 1 == 1 {
            m ^= v;
        }
    }
    for (mask, v) in MADDR_ADJ {
        if addr & mask == mask {
            m ^= v;
        }
    }
    m
}

/// The inverse of [`en`] as an exhaustive table, built by lookup (`table[en(x)] = x`); panics if `EN` were not a
/// bijection.
#[must_use]
pub fn de_table() -> Vec<u16> {
    let mut t = vec![0u16; 1 << 16];
    let mut seen = vec![false; 1 << 16];
    for x in 0..=u16::MAX {
        let y = usize::from(en(x));
        assert!(!seen[y], "EN is not a bijection");
        seen[y] = true;
        t[y] = x;
    }
    t
}

/// Encrypts `buf` in place: the big-endian halfwords of `buf` lie at flash addresses `addr, addr + 2, …` (`addr`
/// even); halfwords whose byte offset is below `from` stay plaintext (the MCU header below `+0x84`), and `holes`
/// (byte ranges of `buf`) stay untouched. A trailing odd byte is left as it is.
///
/// # Panics
/// On an odd `addr`.
pub fn encrypt(buf: &mut [u8], addr: u32, key: u16, from: usize, holes: &[core::ops::Range<usize>]) {
    assert!(addr.is_multiple_of(2), "DCT4Crypt works on halfwords");
    let mut o = 0;
    while o + 1 < buf.len() {
        if o >= from && !holes.iter().any(|h| h.contains(&o)) {
            let pt = u16::from_be_bytes([buf[o], buf[o + 1]]);
            let ct = en(pt ^ key) ^ a(addr + o as u32);
            buf[o..o + 2].copy_from_slice(&ct.to_be_bytes());
        }
        o += 2;
    }
}

/// Decrypts `buf` in place with the exhaustive inverse `de` (from [`de_table`]); the same conventions as
/// [`encrypt`].
///
/// # Panics
/// On an odd `addr`.
pub fn decrypt(buf: &mut [u8], addr: u32, key: u16, from: usize, holes: &[core::ops::Range<usize>], de: &[u16]) {
    assert!(addr.is_multiple_of(2), "DCT4Crypt works on halfwords");
    let mut o = 0;
    while o + 1 < buf.len() {
        if o >= from && !holes.iter().any(|h| h.contains(&o)) {
            let ct = u16::from_be_bytes([buf[o], buf[o + 1]]);
            let pt = de[usize::from(ct ^ a(addr + o as u32))] ^ key;
            buf[o..o + 2].copy_from_slice(&pt.to_be_bytes());
        }
        o += 2;
    }
}

#[cfg(test)]
mod tests {
    use super::{a, de_table, decrypt, en, encrypt};
    use crate::rng::Rng;

    #[test]
    fn en_is_linear_and_invertible() {
        let de = de_table();
        let mut r = Rng::seeded(11);
        for _ in 0..1000 {
            let (x, y) = (r.u16(), r.u16());
            assert_eq!(en(x ^ y), en(x) ^ en(y));
            assert_eq!(de[usize::from(en(x))], x);
        }
        assert_eq!(en(0), 0);
        assert_eq!(a(0), 0);
    }

    #[test]
    fn a_round_trip_restores_the_plaintext_and_keeps_the_header_and_holes() {
        let de = de_table();
        let mut r = Rng::seeded(12);
        let plain = r.bytes(0x400);
        let key = r.u16();
        let mut buf = plain.clone();
        let hole = 0x200..0x240;
        encrypt(&mut buf, 0x0100_0000, key, 0x84, core::slice::from_ref(&hole));
        assert_eq!(buf[..0x84], plain[..0x84]);
        assert_eq!(buf[0x200..0x240], plain[0x200..0x240]);
        assert_ne!(buf[0x84..0x200], plain[0x84..0x200]);
        decrypt(&mut buf, 0x0100_0000, key, 0x84, core::slice::from_ref(&hole), &de);
        assert_eq!(buf, plain);
    }
}
