// SPDX-License-Identifier: MPL-2.0

//! The full-rate codec's frame (46.010) in the channel coder's order: 45.003 Table 2, "Subjective importance of encoded
//! bits for the full rate speech TCH".
//!
//! The codec delivers 76 parameters (46.010 Table 1.1: eight log-area ratios, then per sub-frame the LTP lag, LTP gain,
//! RPE grid position, block amplitude and 13 RPE pulses). Table 2 names each d(k) by parameter number and bit index
//! (bit 0 the least significant), row by row; a row lists the parameters whose bit of that index comes next, in order.
//! [`TABLE_2`] holds the rows as printed, [`IMPORTANCE`] their expansion. A frame is its parameter values, which
//! Table 2 names without ambiguity (46.010's serial frame b1..b260 is not used).

use super::super::interleave::CODED;
use super::super::{Decoded, Soft};
use super::BITS;

/// The parameters of a full-rate frame (46.010 Table 1.1).
pub const PARAMS: usize = 76;

/// The width in bits of each parameter, parameter 1 first (46.010 Table 1.1).
pub const WIDTHS: [u8; PARAMS] = {
    let mut w = [0u8; PARAMS];
    let lar = [6, 6, 5, 5, 4, 4, 3, 3];
    let mut i = 0;
    while i < 8 {
        w[i] = lar[i];
        i += 1;
    }
    let mut sub = 0;
    while sub < 4 {
        let base = 8 + 17 * sub;
        w[base] = 7; // LTP lag
        w[base + 1] = 2; // LTP gain
        w[base + 2] = 2; // RPE grid position
        w[base + 3] = 6; // block amplitude
        let mut p = 4;
        while p < 17 {
            w[base + p] = 3; // RPE pulses
            p += 1;
        }
        sub += 1;
    }
    w
};

/// A row's parameters: a list in its order, or an inclusive range (Table 2 writes "13..25").
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Params {
    /// Parameters in the order listed.
    List(&'static [u8]),
    /// Parameters `first..=last`.
    Range(u8, u8),
}

use Params::{List, Range};

/// 45.003 Table 2 as printed: (parameters, bit index), row by row, with comments marking importance classes 1..6.
/// d(0..49) are class 1a, d(50..181) class 1b, d(182..259) class 2.
pub const TABLE_2: [(Params, u8); 54] = [
    // importance class 1: d0, d1..d4
    (List(&[1]), 5),
    (List(&[12, 29, 46, 63]), 5),
    // 2
    (List(&[1]), 4),
    (List(&[2]), 5),
    (List(&[3]), 4),
    // 3
    (List(&[1]), 3),
    (List(&[2]), 4),
    (List(&[3]), 3),
    (List(&[4]), 4),
    (List(&[9, 26, 43, 60]), 6),
    (List(&[12, 29, 46, 63]), 4),
    (List(&[2, 5, 6]), 3),
    (List(&[9, 26, 43, 60]), 5),
    (List(&[9, 26, 43, 60]), 4),
    (List(&[9, 26, 43, 60]), 3),
    (List(&[9, 26, 43, 60]), 2),
    // 4: class 1a ends at d49, with the LTP lags' bit 1
    (List(&[12, 29, 46, 63]), 3),
    (List(&[1]), 2),
    (List(&[4]), 3),
    (List(&[7]), 2),
    (List(&[9, 26, 43, 60]), 1),
    (List(&[5, 6]), 2),
    (List(&[10, 27, 44, 61]), 1),
    (List(&[9, 26, 43, 60]), 0),
    (List(&[11, 28, 45, 62]), 1),
    // 5: class 1 ends at d181, with the RPE pulses 64..67's bit 1
    (List(&[1]), 1),
    (List(&[2, 3, 8, 4]), 2),
    (List(&[5, 7]), 1),
    (List(&[10, 27, 44, 61]), 0),
    (List(&[12, 29, 46, 63]), 2),
    (Range(13, 25), 2),
    (Range(30, 42), 2),
    (Range(47, 59), 2),
    (Range(64, 76), 2),
    (List(&[11, 28, 45, 62]), 0),
    (List(&[12, 29, 46, 63]), 1),
    (Range(13, 25), 1),
    (Range(30, 42), 1),
    (Range(47, 59), 1),
    (Range(64, 67), 1),
    (Range(68, 76), 1),
    // 6
    (List(&[1]), 0),
    (List(&[2, 3, 6]), 1),
    (List(&[7]), 0),
    (List(&[8]), 1),
    (List(&[8, 3]), 0),
    (List(&[4]), 1),
    (List(&[4, 5]), 0),
    (List(&[12, 29, 46, 63]), 0),
    (Range(13, 25), 0),
    (Range(30, 42), 0),
    (Range(47, 59), 0),
    (Range(64, 76), 0),
    (List(&[2, 6]), 0),
];

/// d(k) as (parameter number 1..76, bit index): [`TABLE_2`] expanded.
pub const IMPORTANCE: [(u8, u8); BITS] = {
    let mut out = [(0u8, 0u8); BITS];
    let mut k = 0;
    let mut row = 0;
    while row < TABLE_2.len() {
        let bit = TABLE_2[row].1;
        match TABLE_2[row].0 {
            List(list) => {
                let mut i = 0;
                while i < list.len() {
                    out[k] = (list[i], bit);
                    k += 1;
                    i += 1;
                }
            }
            Range(first, last) => {
                let mut p = first;
                while p <= last {
                    out[k] = (p, bit);
                    k += 1;
                    p += 1;
                }
            }
        }
        row += 1;
    }
    assert!(k == BITS, "Table 2 names 260 bits");
    out
};

/// The bits d(0..259) of a frame's parameters by Table 2 (a parameter's bits above its width are not read).
#[must_use]
pub fn d_of_params(params: &[u16; PARAMS]) -> [u8; BITS] {
    core::array::from_fn(|k| {
        let (p, bit) = IMPORTANCE[k];
        ((params[usize::from(p) - 1] >> bit) & 1) as u8
    })
}

/// The parameters of a frame from its bits d(0..259), Table 2 read back.
#[must_use]
pub fn params_of_d(d: &[u8; BITS]) -> [u16; PARAMS] {
    let mut params = [0u16; PARAMS];
    for (&(p, bit), &b) in IMPORTANCE.iter().zip(d) {
        params[usize::from(p) - 1] |= u16::from(b & 1) << bit;
    }
    params
}

/// A full-rate frame's 456 coded bits from its parameters (§3.1: Table 2, then §3.1.2).
#[must_use]
pub fn encode(params: &[u16; PARAMS]) -> [u8; CODED] {
    super::encode(&d_of_params(params))
}

/// A full-rate frame's parameters from its 456 received coded bits; the frame is bad if class 1a fails its CRC
/// (§3.1.2.1).
pub fn decode(c: &[Soft; CODED]) -> Decoded<[u16; PARAMS]> {
    super::decode(c).map(|d| params_of_d(&d))
}
