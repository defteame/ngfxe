// SPDX-License-Identifier: MPL-2.0

//! The full-rate speech channel (§3.1): TCH/FS for the full-rate codec (46.010) and TCH/EFS for the enhanced
//! full-rate codec (46.060).
//!
//! Coding (§3.1.2) starts from 260 bits d(0..259) in decreasing subjective importance. The 50 class 1a bits take a
//! 3-bit CRC (§3.1.2.1 a). Class 1 (1a and 1b, 182 bits), the parity and four tail bits go through the rate-1/2 code
//! G0, G1 (378 coded bits, §3.1.2.2); the 78 class 2 bits are sent unprotected. The 456 coded bits are interleaved
//! block-diagonally over eight bursts (§3.1.3; [`DiagonalTx`]) with stealing flags 0 (§3.1.4). Each codec reaches d by
//! its own table: [`fr`] (Table 2) for the full-rate parameters; [`efr`] for EFR, through the preliminary coding of
//! §3.1.1 (an 8-bit CRC and four repeated bits, 244 bits to 260) and Table 6.
//!
//! A decoder corrects class 1, checks class 1a, and passes class 2 through as received: errors there are neither
//! corrected nor detected (§3.1).
//!
//! [`DiagonalTx`]: super::interleave::DiagonalTx

pub mod efr;
pub mod fr;

use super::conv::HALF;
use super::cyclic::TCH_FS;
use super::interleave::CODED;
use super::{Decoded, Failed, Soft};

/// The bits d(0..259) of a speech frame.
pub const BITS: usize = 260;
/// Class 1: the bits the convolutional code protects, d(0..181).
pub const CLASS_1: usize = 182;
/// Class 1a: the bits the CRC checks too, d(0..49).
pub const CLASS_1A: usize = 50;
/// The coded bits of class 1: c(0..377).
pub const CODED_CLASS_1: usize = 378;

/// A speech frame's 456 coded bits c(0..455) from its bits d(0..259) (§3.1.2).
#[must_use]
pub fn encode(d: &[u8; BITS]) -> [u8; CODED] {
    // u(0..184): d(2k) forwards and d(2k+1) backwards around the parity; encode adds the tail u(185..188)
    let mut u = [0u8; 185];
    for k in 0..91 {
        u[k] = d[2 * k];
        u[184 - k] = d[2 * k + 1];
    }
    TCH_FS.parity(&d[..CLASS_1A], &mut u[91..94]);
    let mut c = [0u8; CODED];
    HALF.encode(&u, &mut c[..CODED_CLASS_1]);
    c[CODED_CLASS_1..].copy_from_slice(&d[CLASS_1..]);
    c
}

/// A speech frame's bits d(0..259) from its 456 received coded bits (§3.1.2 undone): class 1 decoded, class 1a
/// checked by the CRC ([`Failed::ClassOneA`]: a bad frame), class 2 as hard decisions.
pub fn decode(c: &[Soft; CODED]) -> Decoded<[u8; BITS]> {
    let mut u = [0u8; 185];
    let distance = HALF.decode(&c[..CODED_CLASS_1], &mut u);
    let mut d = [0u8; BITS];
    for k in 0..91 {
        d[2 * k] = u[k];
        d[2 * k + 1] = u[184 - k];
    }
    for (d, s) in d[CLASS_1..].iter_mut().zip(&c[CODED_CLASS_1..]) {
        *d = s.bit();
    }
    let check = if TCH_FS.check(&d[..CLASS_1A], &u[91..94]) {
        Ok(())
    } else {
        Err(Failed::ClassOneA)
    };
    Decoded::new(d, distance, check)
}
