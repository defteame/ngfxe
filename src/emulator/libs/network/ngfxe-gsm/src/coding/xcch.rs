// SPDX-License-Identifier: MPL-2.0

//! The channels coded like the SACCH (45.003 §4.1): SACCH, BCCH, PCH, AGCH, NCH and CBCH (§4.4), SDCCH (§4.5), and
//! on a PDCH the CS-1 data block (§5.1.1) and the packet control channels (§5.2).
//!
//! A 23-octet layer-2 block (184 bits, d(0..183) by 44.004 §7.10) gets the fire code's 40 parity bits (§4.1.2 a),
//! four tail bits (§4.1.2 b; here the encoder's termination steps) and the rate-1/2 code G0, G1 (§4.1.3): 456 coded
//! bits, interleaved block-rectangularly over four bursts (§4.1.4) and mapped with both stealing flags 1 (§4.1.5; for
//! CS-1 the flags name the coding scheme, §5.1.1).

use super::conv::HALF;
use super::cyclic::FIRE;
use super::interleave::{BURST, CODED, rectangular_bursts, rectangular_bursts_rx};
use super::{Decoded, Failed, Soft, bits_of_octets, octets_of_bits};

/// The octets of a block (§4.1.1: 184 bits).
pub const OCTETS: usize = 23;
/// The information bits of a block.
pub const BITS: usize = 184;
/// The stealing flags q(0..7) of a SACCH-coded block's four bursts: all 1 (§4.1.5, §5.1.1).
pub const FLAGS: [u8; 8] = [1; 8];

/// A block's 456 coded bits c(0..455) (§4.1.1–§4.1.3).
#[must_use]
pub fn encode_coded(block: &[u8; OCTETS]) -> [u8; CODED] {
    // u(0..223): the information bits and their parity; the tail bits u(224..227) are the termination steps
    let mut u = [0u8; BITS + 40];
    bits_of_octets(block, &mut u[..BITS]);
    let (d, p) = u.split_at_mut(BITS);
    FIRE.parity(d, p);
    let mut c = [0u8; CODED];
    HALF.encode(&u, &mut c);
    c
}

/// The block from its 456 received coded bits: decoded, and checked by the fire code (§4.1.2).
pub fn decode_coded(c: &[Soft; CODED]) -> Decoded<[u8; OCTETS]> {
    let mut u = [0u8; BITS + 40];
    let distance = HALF.decode(c, &mut u);
    let (d, p) = u.split_at(BITS);
    let mut block = [0u8; OCTETS];
    octets_of_bits(d, &mut block);
    let check = if FIRE.check(d, p) { Ok(()) } else { Err(Failed::Fire) };
    Decoded::new(block, distance, check)
}

/// A block's four bursts, e(B,0..115) for B = 0..3 (§4.1.1–§4.1.5).
#[must_use]
pub fn encode(block: &[u8; OCTETS]) -> [[u8; BURST]; 4] {
    rectangular_bursts(&encode_coded(block), &FLAGS)
}

/// The block from its four received bursts (§4.1.4 and §4.1.5 undone, the stealing flags ignored), decoded and
/// checked as [`decode_coded`].
pub fn decode(e: &[[Soft; BURST]; 4]) -> Decoded<[u8; OCTETS]> {
    decode_coded(&rectangular_bursts_rx(e).0)
}
