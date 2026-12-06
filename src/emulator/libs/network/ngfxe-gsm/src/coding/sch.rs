// SPDX-License-Identifier: MPL-2.0

//! The synchronization channel (45.003 §4.7): 25 information bits (the BSIC and the reduced frame number, 44.018
//! §9.1.30a), ten parity bits, four tail bits and the rate-1/2 code G0, G1 give 78 coded bits e(0..77), carried on
//! either side of a synchronization burst's extended training sequence ([`crate::burst`]).
//!
//! §4.7 takes the bit order from 44.018, whose figure 9.1.30a.1 lays the 25 bits out in four octets:
//! - octet 1: the BSIC in bits 8..3, T1's two high bits in bits 2..1;
//! - octet 2: T1's middle eight bits;
//! - octet 3: T1's low bit in bit 8, T2 in bits 7..3, T3''s two high bits in bits 2..1;
//! - octet 4: T3''s low bit alone.
//!
//! A field spanning octets has its high-order part in the lower-numbered octet (44.018 §10.1). 44.004 §7.10 sends bit
//! m of octet n as d(8(n−1)+m−1), so d(0) is T1's bit 9, d(2..7) the BSIC from its least significant bit and d(24)
//! T3''s bit 0 \[D\].

use super::conv::HALF;
use super::cyclic::SCH;
use super::{Decoded, Failed, Soft, bits_of_octets, octets_of_bits};
use crate::burst::Rfn;

/// The information bits d(0..24).
pub const BITS: usize = 25;
/// The coded bits e(0..77).
pub const CODED: usize = 78;

/// The SCH information (44.018 §9.1.30a): the BSIC and the reduced TDMA frame number.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct SchInfo {
    /// BSIC: the PLMN colour code (NCC) in bits 5..3, the BS colour code (BCC) in bits 2..0 (45.002 §3.3.2.2.1).
    pub bsic: u8,
    /// T1, T2, T3'.
    pub rfn: Rfn,
}

impl SchInfo {
    /// The SCH information of a cell with this BSIC in frame `fn_`, if that frame carries the SCH.
    #[must_use]
    pub const fn at(bsic: u8, fn_: u32) -> Option<SchInfo> {
        match Rfn::of_frame(fn_) {
            Some(rfn) => Some(SchInfo { bsic, rfn }),
            None => None,
        }
    }

    /// The four octets of 44.018 figure 9.1.30a.1 (25 bits: octet 4 holds one, in bit 1).
    #[must_use]
    pub const fn octets(&self) -> [u8; 4] {
        let t1 = self.rfn.t1;
        let t3p = self.rfn.t3p;
        [
            ((self.bsic & 0x3F) << 2) | ((t1 >> 9) & 3) as u8,
            ((t1 >> 1) & 0xFF) as u8,
            ((t1 & 1) << 7) as u8 | ((self.rfn.t2 & 0x1F) << 2) | ((t3p >> 1) & 3),
            t3p & 1,
        ]
    }

    /// The information from the four octets.
    #[must_use]
    pub const fn from_octets(o: &[u8; 4]) -> SchInfo {
        SchInfo {
            bsic: o[0] >> 2,
            rfn: Rfn {
                t1: ((o[0] as u16 & 3) << 9) | ((o[1] as u16) << 1) | (o[2] as u16 >> 7),
                t2: (o[2] >> 2) & 0x1F,
                t3p: ((o[2] & 3) << 1) | (o[3] & 1),
            },
        }
    }

    /// The information bits d(0..24).
    #[must_use]
    pub fn bits(&self) -> [u8; BITS] {
        let mut d = [0u8; BITS];
        bits_of_octets(&self.octets(), &mut d);
        d
    }

    /// The information from its bits d(0..24).
    #[must_use]
    pub fn from_bits(d: &[u8; BITS]) -> SchInfo {
        let mut o = [0u8; 4];
        octets_of_bits(d, &mut o);
        SchInfo::from_octets(&o)
    }
}

/// The SCH's 78 coded bits e(0..77) (§4.7).
#[must_use]
pub fn encode(info: &SchInfo) -> [u8; CODED] {
    // u(0..34): the information bits and their parity; the tail bits u(35..38) are the termination steps
    let mut u = [0u8; BITS + 10];
    u[..BITS].copy_from_slice(&info.bits());
    let (d, p) = u.split_at_mut(BITS);
    SCH.parity(d, p);
    let mut e = [0u8; CODED];
    HALF.encode(&u, &mut e);
    e
}

/// The information from an SCH's 78 received coded bits, checked by its ten parity bits (§4.7).
pub fn decode(e: &[Soft; CODED]) -> Decoded<SchInfo> {
    let mut u = [0u8; BITS + 10];
    let distance = HALF.decode(e, &mut u);
    let (d, p) = u.split_at(BITS);
    let mut bits = [0u8; BITS];
    bits.copy_from_slice(d);
    let check = if SCH.check(d, p) {
        Ok(())
    } else {
        Err(Failed::SchParity)
    };
    Decoded::new(SchInfo::from_bits(&bits), distance, check)
}
