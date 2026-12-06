// SPDX-License-Identifier: MPL-2.0

//! Deliberately naive re-derivations of the checksums whose optimised forms are risky: property tests compare the
//! product's fast forms against these. Written from the measured formulas, bit by bit or byte by byte.

/// The MS-CAB checksum fold (libmspack's rule): XOR of the little-endian 32-bit words of `data`, the 1–3 tail bytes
/// folded big-endian-first (`b0<<16 | b1<<8 | b2`, `b0<<8 | b1`, `b0`), starting from `seed`.
#[must_use]
pub fn cab_checksum(data: &[u8], seed: u32) -> u32 {
    let mut c = seed;
    let words = data.len() / 4;
    for i in 0..words {
        let w = &data[i * 4..i * 4 + 4];
        c ^= u32::from_le_bytes([w[0], w[1], w[2], w[3]]);
    }
    let tail = &data[words * 4..];
    let ul = match tail {
        [b0, b1, b2] => (u32::from(*b0) << 16) | (u32::from(*b1) << 8) | u32::from(*b2),
        [b0, b1] => (u32::from(*b0) << 8) | u32::from(*b1),
        [b0] => u32::from(*b0),
        _ => 0,
    };
    c ^ ul
}

/// A CFDATA block's stored checksum: the fold of the data, then of `cbData ‖ cbUncomp` as one LE word (a stored 0 means
/// "not present").
#[must_use]
pub fn cfdata_csum(data: &[u8], cb_uncomp: u16) -> u32 {
    let inner = cab_checksum(data, 0);
    let cb_data = u16::try_from(data.len()).unwrap_or(u16::MAX);
    let mut hdr = [0u8; 4];
    hdr[..2].copy_from_slice(&cb_data.to_le_bytes());
    hdr[2..].copy_from_slice(&cb_uncomp.to_le_bytes());
    cab_checksum(&hdr, inner)
}

/// The inclusive MCU checksum: the sum of the big-endian halfwords at `0x100, 0x102, …, last-1` of a decrypted flat
/// image (index 0 = the flash base), modulo 2^16. `image.len()` is even.
#[must_use]
pub fn mcu_checksum(image: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let mut o = 0x100;
    while o + 1 < image.len() {
        let hw = (u32::from(image[o]) << 8) | u32::from(image[o + 1]);
        sum = (sum + hw) & 0xFFFF;
        o += 2;
    }
    sum as u16
}

/// The Phoenix header sum: the one's complement of the byte sum.
#[must_use]
pub fn ones(bytes: &[u8]) -> u8 {
    let mut s: u8 = 0;
    for b in bytes {
        s = s.wrapping_add(*b);
    }
    s ^ 0xFF
}

/// The Phoenix data sum: the two's complement of the byte sum, `ones + 1`.
#[must_use]
pub fn twos(bytes: &[u8]) -> u8 {
    ones(bytes).wrapping_add(1)
}

/// CRC-32 (IEEE 802.3, reflected, polynomial `0xEDB88320`), bit by bit.
#[must_use]
pub fn crc32(data: &[u8]) -> u32 {
    let mut c: u32 = 0xFFFF_FFFF;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

/// The FileManager CRC of a UCP entry, bit by bit: a 32-bit accumulator seeded `0xFFFF`; per byte the CCITT (poly
/// `0x1021`, MSB first) remainder of `(acc >> 24) ^ byte` is XORed into `acc << 8`; the result is the low 16 bits. No
/// table.
#[must_use]
pub fn fman_crc(data: &[u8]) -> u16 {
    let mut acc: u32 = 0xFFFF;
    for &b in data {
        let mut r = (((acc >> 24) ^ u32::from(b)) & 0xFF) << 8;
        for _ in 0..8 {
            r = if r & 0x8000 != 0 { (r << 1) ^ 0x1021 } else { r << 1 };
        }
        acc = (acc << 8) ^ (r & 0xFFFF);
    }
    (acc & 0xFFFF) as u16
}

/// A PPM chunk's checksum: the sum of the 32-bit words of `chunk[4..]` in the window's byte order (`big_endian`),
/// modulo 2^32; a trailing partial word is zero-padded.
#[must_use]
pub fn ppm_chunk_sum(chunk_from_len: &[u8], big_endian: bool) -> u32 {
    let mut s: u32 = 0;
    for w in chunk_from_len.chunks(4) {
        let mut b = [0u8; 4];
        b[..w.len()].copy_from_slice(w);
        let v = if big_endian {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        };
        s = s.wrapping_add(v);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::{cab_checksum, crc32, fman_crc, mcu_checksum, ones, ppm_chunk_sum, twos};

    #[test]
    fn fman_crc_and_chunk_sums() {
        assert_eq!(fman_crc(b""), 0xFFFF);
        assert_eq!(fman_crc(&[0x00]), 0xFF00);
        assert_eq!(ppm_chunk_sum(&[0, 0, 0, 1, 0, 0, 0, 2], true), 3);
        assert_eq!(ppm_chunk_sum(&[1, 0, 0, 0, 2], false), 3);
    }

    #[test]
    fn crc32_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32fast::hash(b"abc"), crc32(b"abc"));
    }

    #[test]
    fn sums() {
        assert_eq!(ones(&[1, 2, 3]), !6);
        assert_eq!(twos(&[1, 2, 3]), 6u8.wrapping_neg());
        assert_eq!(cab_checksum(&[1, 0, 0, 0, 0xAA], 0), 1 ^ 0xAA);
        assert_eq!(cab_checksum(&[0xAA, 0xBB, 0xCC], 0), 0x00AA_BBCC);
        let mut img = vec![0u8; 0x104];
        img[0x100] = 0x12;
        img[0x101] = 0x34;
        img[0x102] = 0xFF;
        img[0x103] = 0xFF;
        assert_eq!(mcu_checksum(&img), 0x1233);
    }
}
