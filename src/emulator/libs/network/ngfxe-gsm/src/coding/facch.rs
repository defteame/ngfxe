// SPDX-License-Identifier: MPL-2.0

//! FACCH/F (45.003 §4.2): a 23-octet signalling block stolen from a full-rate traffic channel.
//!
//! Its block and convolutional codes are the SACCH's (§4.2.2, §4.2.3), so [`encode_coded`] is
//! [`xcch::encode_coded`]. Its interleaving and mapping are TCH/FS's, block-diagonal over eight bursts (§4.2.4), with
//! the stealing flags set: hu(B) = 1 on the first four bursts, where the block takes the even bits, and hl(B) = 1 on
//! the last four, where it takes the odd bits (§4.2.5). A TCH's [`DiagonalTx`] takes it as
//! `push(&facch::encode_coded(&block), true)`; the receiver's [`DiagonalRx`] returns the block's 456 bits with its
//! eight flags, and [`stolen`] tells which decoder gets them.
//!
//! [`DiagonalTx`]: super::interleave::DiagonalTx
//! [`DiagonalRx`]: super::interleave::DiagonalRx
//! [`stolen`]: super::interleave::stolen

use super::interleave::CODED;
use super::xcch::{self, OCTETS};
use super::{Decoded, Soft};

/// A FACCH/F block's 456 coded bits (§4.2.1–§4.2.3).
#[must_use]
pub fn encode_coded(block: &[u8; OCTETS]) -> [u8; CODED] {
    xcch::encode_coded(block)
}

/// A FACCH/F block from its 456 received coded bits, checked by the fire code (§4.2.2).
pub fn decode_coded(c: &[Soft; CODED]) -> Decoded<[u8; OCTETS]> {
    xcch::decode_coded(c)
}
