// SPDX-License-Identifier: MPL-2.0

//! TCH/EFS: the enhanced full-rate codec's 244 bits s(1..244) (46.060, in 45.003 Table 5's order) through §3.1.1's
//! preliminary channel coding (an 8-bit CRC over 65 of the most important bits, and four bits sent three times: 260
//! bits w(1..260)), then by Table 6 into TCH/FS's d(0..259) (§3.1).
//!
//! Bit numbers are the clause's, from 1: s(j) is `s[j − 1]`, w(k) is `w[k − 1]`.
//!
//! **Decoding** takes each repeated bit by majority over its three copies **\[S\]** (45.003 leaves this to the
//! receiver), then checks class 1a by TCH/FS's CRC and the 65 bits by EFR's. A frame failing either is bad.

use super::super::cyclic::EFR;
use super::super::interleave::CODED;
use super::super::{Decoded, Failed, Soft};
use super::BITS;

/// The codec's bits s(1..244).
pub const S_BITS: usize = 244;

/// The 65 bits b(1..65) the CRC covers, as s-numbers: 45.003 §3.1.1.1's table read row by row, left to right.
pub const CRC_BITS: [u8; 65] = [
    39, 40, 41, 42, 43, 44, 48, 87, 45, 2, //
    3, 8, 10, 18, 19, 24, 46, 47, 142, 143, //
    144, 145, 146, 147, 92, 93, 195, 196, 98, 137, //
    148, 94, 197, 149, 150, 95, 198, 4, 5, 11, //
    12, 16, 9, 6, 7, 13, 17, 20, 96, 199, //
    1, 14, 15, 21, 25, 26, 28, 151, 201, 190, //
    240, 88, 138, 191, 241,
];

/// The s-number w(k) carries, k = 1..252 (§3.1.1.3); w(253..260) are the parity bits p(1..8), 0 here.
#[must_use]
pub const fn source(k: u16) -> u16 {
    match k {
        1..=71 => k,
        72 | 73 => 70,
        74..=123 => k - 2,
        124 | 125 => 120,
        126..=178 => k - 4,
        179 | 180 => 173,
        181..=230 => k - 6,
        231 | 232 => 223,
        233..=252 => k - 8,
        _ => 0,
    }
}

/// 45.003 Table 6, "Ordering of enhanced full rate speech parameters for the channel encoder": d(k) = w(`TABLE_6[k]`).
/// Each printed range "wA − wB" is expanded ascending. Three entries are misprinted ("n48", "s125", "s199" for w48,
/// w125, w199) \[D\]; so read, the 260 numbers are 1..260 once each.
#[rustfmt::skip]
pub const TABLE_6: [u16; BITS] = [
    39, 40, 41, 42, 43, 44, 146, 147, 148, 149, 150, 151, 94, 95, 201, 202, 48, 89, 100, 141,
    45, 152, 96, 203, 2, 3, 8, 10, 18, 19, 24, 46, 47, 153, 154, 97, 204, 4, 5, 11,
    12, 16, 9, 6, 7, 13, 17, 20, 98, 205, 1, 14, 15, 21, 25, 26, 28, 155, 207, 196,
    248, 90, 142, 197, 249, 253, 254, 255, 256, 257, 258, 259, 260, 49, 101, 156, 208, 22, 23, 27,
    29, 52, 56, 60, 64, 68, 104, 108, 112, 116, 120, 159, 163, 167, 171, 175, 211, 215, 219, 223,
    227, 91, 143, 198, 250, 50, 102, 157, 209, 30, 31, 32, 33, 34, 35, 36, 99, 206, 53, 57,
    61, 65, 69, 105, 109, 113, 117, 121, 160, 164, 168, 172, 176, 212, 216, 220, 224, 228, 54, 58,
    62, 66, 106, 110, 114, 118, 161, 165, 169, 173, 213, 221, 225, 92, 144, 199, 251, 51, 103, 158,
    210, 93, 145, 200, 252, 55, 59, 63, 67, 107, 111, 115, 119, 162, 166, 170, 174, 214, 222, 226,
    37, 38, 70, 72, 73, 122, 124, 125, 177, 179, 180, 229, 231, 232, 217, 218, 71, 123, 178, 230,
    74, 77, 80, 83, 86, 126, 129, 132, 135, 138, 181, 184, 187, 190, 193, 233, 236, 239, 242, 245,
    75, 78, 81, 84, 87, 127, 130, 133, 136, 139, 182, 185, 188, 191, 194, 234, 237, 240, 243, 246,
    76, 79, 82, 85, 88, 128, 131, 134, 137, 140, 183, 186, 189, 192, 195, 235, 238, 241, 244, 247,
];

/// The CRC's bits b(1..65) of a frame.
fn crc_input(s: &[u8; S_BITS]) -> [u8; 65] {
    core::array::from_fn(|i| s[usize::from(CRC_BITS[i]) - 1])
}

/// The preliminary coding (§3.1.1): w(1..260) from s(1..244), the bits in order with four of them sent three times,
/// and the CRC's parity p(1..8) as w(253..260).
#[must_use]
pub fn w_of_s(s: &[u8; S_BITS]) -> [u8; BITS] {
    let mut w = [0u8; BITS];
    for (i, w) in w.iter_mut().enumerate().take(252) {
        *w = s[usize::from(source(i as u16 + 1)) - 1];
    }
    EFR.parity(&crc_input(s), &mut w[252..]);
    w
}

/// s(1..244) from w(1..260): each repeated bit by majority over its three copies. The parity bits are not read.
#[must_use]
pub fn s_of_w(w: &[u8; BITS]) -> [u8; S_BITS] {
    let mut votes = [0u8; S_BITS];
    let mut copies = [0u8; S_BITS];
    for (i, &b) in w.iter().enumerate().take(252) {
        let j = usize::from(source(i as u16 + 1)) - 1;
        votes[j] += b & 1;
        copies[j] += 1;
    }
    core::array::from_fn(|j| u8::from(2 * votes[j] > copies[j]))
}

/// d(0..259) from w(1..260) by Table 6.
#[must_use]
pub fn d_of_w(w: &[u8; BITS]) -> [u8; BITS] {
    core::array::from_fn(|k| w[usize::from(TABLE_6[k]) - 1])
}

/// w(1..260) from d(0..259), the inverse of [`d_of_w`].
#[must_use]
pub fn w_of_d(d: &[u8; BITS]) -> [u8; BITS] {
    let mut w = [0u8; BITS];
    for (k, &b) in d.iter().enumerate() {
        w[usize::from(TABLE_6[k]) - 1] = b;
    }
    w
}

/// An EFR frame's 456 coded bits from the codec's bits s(1..244) (§3.1.1, then §3.1.2).
#[must_use]
pub fn encode(s: &[u8; S_BITS]) -> [u8; CODED] {
    super::encode(&d_of_w(&w_of_s(s)))
}

/// An EFR frame's bits s(1..244) from its 456 received coded bits, checked by TCH/FS's CRC over class 1a
/// ([`Failed::ClassOneA`], §3.1.2.1) and then EFR's over its 65 bits ([`Failed::EfrCrc`], §3.1.1.1).
pub fn decode(c: &[Soft; CODED]) -> Decoded<[u8; S_BITS]> {
    let mut crc_ok = true;
    let decoded = super::decode(c).map(|d| {
        let w = w_of_d(&d);
        let s = s_of_w(&w);
        crc_ok = EFR.check(&crc_input(&s), &w[252..]);
        s
    });
    decoded.and(if crc_ok { Ok(()) } else { Err(Failed::EfrCrc) })
}
