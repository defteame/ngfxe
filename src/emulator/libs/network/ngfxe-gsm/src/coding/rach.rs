// SPDX-License-Identifier: MPL-2.0

//! The random-access bursts (45.003 §4.6.1, §5.3): 8 information bits (RACH, and the PRACH's packet access burst,
//! §5.3.1) or 11 (the extended packet access burst, §5.3.2), six parity bits coloured with the target cell's BSIC,
//! four tail bits and the rate-1/2 code G0, G1. The result is the access burst's 36 coded bits e(0..35)
//! ([`crate::burst::access`]); the 11-bit form is punctured to fit.
//!
//! The BSIC's bits b(0..5) (b(0) the PLMN colour code's most significant bit, b(5) the BS colour code's least;
//! §4.6.1) colour the parity: C(k) = b(k) + p(k). A receiver takes a burst only if the recomputed parity plus its own
//! BSIC gives the received colour bits; otherwise it refuses the burst with the BSIC the colour names
//! ([`Failed::Colour`]).
//!
//! The information bits are 44.004 §7.4a's physical block, sent by §7.10's rule: the 8-bit block is one octet, d(k)
//! its bit k+1 (least significant first); the 11-bit block is octet 1 (d(0..7), bits 1..8) and bits 1..3 of octet 2
//! (d(8..10)). [`ext_block`] fills the two octets by 44.060's field mapping.
//!
//! The PEO and EC variants of §5.3.2.3 (nine-bit BSIC) and the 30-bit burst of §4.6.2 are left out: no emulated build
//! sends them.

use super::conv::{HALF, depuncture, puncture};
use super::cyclic::RACH;
use super::{Decoded, Failed, Soft, bits_of_octets, octets_of_bits};

/// The coded bits of an access burst, e(0..35).
pub const CODED: usize = 36;

/// The coded bits of the 11-bit burst's 42 that §5.3.2.4 does not transmit.
pub const EXT_PUNCTURED: [u16; 6] = [0, 2, 5, 37, 39, 41];

/// The coded bits of `n` information bits with their coloured parity: u(0..n) = d, u(n..n+6) = C.
fn code(d: &[u8], bsic: u8, c: &mut [u8]) {
    let mut u = [0u8; 17];
    let n = d.len();
    u[..n].copy_from_slice(d);
    let colour = RACH.parity_word(d) ^ u64::from(bsic & 0x3F);
    for k in 0..6 {
        u[n + k] = ((colour >> (5 - k)) & 1) as u8;
    }
    HALF.encode(&u[..n + 6], c);
}

/// Decodes `n` information bits and checks their colour against `bsic`.
fn decode_bits(c: &[Soft], d: &mut [u8], bsic: u8) -> (u16, Result<(), Failed>) {
    let n = d.len();
    let mut u = [0u8; 17];
    let distance = HALF.decode(c, &mut u[..n + 6]);
    d.copy_from_slice(&u[..n]);
    let colour = u[n..n + 6].iter().fold(0u64, |w, &b| (w << 1) | u64::from(b));
    let named = (colour ^ RACH.parity_word(d)) as u8;
    let check = if named == bsic & 0x3F {
        Ok(())
    } else {
        Err(Failed::Colour { bsic: named })
    };
    (distance, check)
}

/// The 36 coded bits of an 8-bit random access (a RACH channel request or a PRACH packet access burst) for the cell
/// with BSIC `bsic` (§4.6.1, §5.3.1).
#[must_use]
pub fn encode(ra: u8, bsic: u8) -> [u8; CODED] {
    let mut d = [0u8; 8];
    bits_of_octets(&[ra], &mut d);
    let mut e = [0u8; CODED];
    code(&d, bsic, &mut e);
    e
}

/// An 8-bit random access from its 36 received coded bits, taken only if its colour is `bsic`'s (§4.6.1).
pub fn decode(e: &[Soft; CODED], bsic: u8) -> Decoded<u8> {
    let mut d = [0u8; 8];
    let (distance, check) = decode_bits(e, &mut d, bsic);
    let mut ra = [0u8; 1];
    octets_of_bits(&d, &mut ra);
    Decoded::new(ra[0], distance, check)
}

/// The 36 coded bits of an 11-bit access burst for the cell with BSIC `bsic` (§5.3.2): the block's two octets
/// (44.004 §7.4a; octet 2's bits 4..8 are not sent) give 42 coded bits, less [`EXT_PUNCTURED`].
#[must_use]
pub fn encode_ext(block: &[u8; 2], bsic: u8) -> [u8; CODED] {
    let mut d = [0u8; 11];
    bits_of_octets(block, &mut d);
    let mut c = [0u8; 42];
    code(&d, bsic, &mut c);
    let mut e = [0u8; CODED];
    puncture(&c, &EXT_PUNCTURED, &mut e);
    e
}

/// An 11-bit access burst from its 36 received coded bits, taken only if its colour is `bsic`'s (§5.3.2).
pub fn decode_ext(e: &[Soft; CODED], bsic: u8) -> Decoded<[u8; 2]> {
    let mut c = [Soft::ERASED; 42];
    depuncture(e, &EXT_PUNCTURED, &mut c);
    let mut d = [0u8; 11];
    let (distance, check) = decode_bits(&c, &mut d, bsic);
    let mut block = [0u8; 2];
    octets_of_bits(&d, &mut block);
    Decoded::new(block, distance, check)
}

/// The physical block of an 11-bit message `value` (its first bit the most significant): the high eight bits in
/// octet 1, the low three in bits 3..1 of octet 2. 44.060 §10.0b.2.1, §10.0b.3.1: "the order of bit values within each
/// octet progressively decreases as the octet number increases", the lowest-numbered bit holding the lowest-order
/// value.
#[must_use]
pub const fn ext_block(value: u16) -> [u8; 2] {
    [((value >> 3) & 0xFF) as u8, (value & 7) as u8]
}

/// The value of an 11-bit message from its physical block, the inverse of [`ext_block`].
#[must_use]
pub const fn ext_value(block: &[u8; 2]) -> u16 {
    ((block[0] as u16) << 3) | (block[1] as u16 & 7)
}
