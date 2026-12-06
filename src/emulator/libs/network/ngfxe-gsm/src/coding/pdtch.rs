// SPDX-License-Identifier: MPL-2.0

//! The GPRS packet data traffic channel's coding schemes CS-1…CS-4 (§5.1.1–§5.1.4), shared by the packet control
//! channels (§5.2).
//!
//! | scheme | RLC/MAC block | coding | stealing flags q(0..7) |
//! |---|---|---|---|
//! | CS-1 | 184 bits, 23 octets | SACCH's: fire code, G0/G1 ([`xcch`]) | 1,1,1,1,1,1,1,1 |
//! | CS-2 | 271 bits, 34 octets | USF precoded to 6 bits, 16-bit BCS, G0/G1, 132 bits punctured | 1,1,0,0,1,0,0,0 |
//! | CS-3 | 315 bits, 40 octets | USF precoded to 6 bits, 16-bit BCS, G0/G1, 220 bits punctured | 0,0,1,0,0,0,0,1 |
//! | CS-4 | 431 bits, 54 octets | USF block-coded to 12 bits, 16-bit BCS, no convolutional code | 0,0,0,1,0,1,1,0 |
//!
//! Every scheme interleaves as the SACCH (§4.1.4), with q(2m), q(2m+1) in hl, hu of burst m. A block's octets are
//! 44.004 §7.6's physical block, d(k) by §7.10. CS-2's last octet holds bits 1..7, CS-3's bits 1..3, CS-4's bits
//! 1..7: the RLC data block's spare bits (44.060 §10.0b.2.1), set to 0 by the sender (§10.1). Bits past the block are
//! not sent and read 0.
//!
//! The first three bits d(0..2) (the USF on the downlink, coded the same way on the uplink, §5.1) give the same first
//! twelve coded bits in every scheme but CS-1: CS-2's and CS-3's six precoded bits through the convolutional code are
//! CS-4's twelve (§5.1; a test checks the tables).

use ngfxe_emu_core::net_options::PdchCoding;

use super::conv::{HALF, depuncture, puncture};
use super::cyclic::PDTCH;
use super::interleave::{BURST, CODED, rectangular_bursts, rectangular_bursts_rx};
use super::{Decoded, Failed, Soft, bits_of_octets, mismatches, octets_of_bits, xcch};

/// A coding scheme of the PDTCH (§5.1.1–§5.1.4).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Cs {
    /// CS-1: the SACCH's coding.
    Cs1,
    /// CS-2.
    Cs2,
    /// CS-3.
    Cs3,
    /// CS-4.
    Cs4,
}

/// The scheme `--net cs=` names.
impl From<PdchCoding> for Cs {
    fn from(c: PdchCoding) -> Cs {
        match c {
            PdchCoding::Cs1 => Cs::Cs1,
            PdchCoding::Cs2 => Cs::Cs2,
            PdchCoding::Cs3 => Cs::Cs3,
            PdchCoding::Cs4 => Cs::Cs4,
        }
    }
}

/// The longest block, CS-4's, in octets.
pub const MAX_OCTETS: usize = 54;

impl Cs {
    /// The four schemes.
    pub const ALL: [Cs; 4] = [Cs::Cs1, Cs::Cs2, Cs::Cs3, Cs::Cs4];

    /// The information bits of a block (§5.1.n.1).
    #[must_use]
    pub const fn bits(self) -> usize {
        match self {
            Cs::Cs1 => 184,
            Cs::Cs2 => 271,
            Cs::Cs3 => 315,
            Cs::Cs4 => 431,
        }
    }

    /// The octets of a block (44.004 §7.6): the bits rounded up.
    #[must_use]
    pub const fn octets(self) -> usize {
        self.bits().div_ceil(8)
    }

    /// The stealing flags q(0..7) that name the scheme (§5.1.1, §5.1.2.5, §5.1.3.5, §5.1.4.5).
    #[must_use]
    pub const fn flags(self) -> [u8; 8] {
        match self {
            Cs::Cs1 => [1, 1, 1, 1, 1, 1, 1, 1],
            Cs::Cs2 => [1, 1, 0, 0, 1, 0, 0, 0],
            Cs::Cs3 => [0, 0, 1, 0, 0, 0, 0, 1],
            Cs::Cs4 => [0, 0, 0, 1, 0, 1, 1, 0],
        }
    }
}

/// CS-2's and CS-3's USF precoding, u'(0..5) for d(0),d(1),d(2) = 000..111 (the table of §5.1.2.2 a): bit 5 is
/// u'(0).
pub const USF_6: [u8; 8] = [
    0b000_000, 0b001_011, 0b010_110, 0b011_101, 0b100_101, 0b101_110, 0b110_011, 0b111_000,
];

/// CS-4's USF block code, u'(0..11) for d(0),d(1),d(2) = 000..111 (the table of §5.1.4.2 a): bit 11 is u'(0).
pub const USF_12: [u16; 8] = [
    0b000_000_000_000,
    0b000_011_011_101,
    0b001_101_110_110,
    0b001_110_101_011,
    0b110_100_001_011,
    0b110_111_010_110,
    0b111_001_111_101,
    0b111_010_100_000,
];

/// CS-2's untransmitted positions among its 588 coded bits (§5.1.2.3): C(3 + 4j) for j = 3..146, except j = 9, 21,
/// 33, …, 141 (132 bits).
pub const CS2_PUNCTURED: [u16; 132] = {
    let mut p = [0u16; 132];
    let mut n = 0;
    let mut j = 3;
    while j <= 146 {
        if !(j >= 9 && (j - 9) % 12 == 0) {
            p[n] = (3 + 4 * j) as u16;
            n += 1;
        }
        j += 1;
    }
    assert!(n == 132, "§5.1.2.3 punctures 132 bits");
    p
};

/// CS-3's untransmitted positions among its 676 coded bits (§5.1.3.3): C(3 + 6j) and C(5 + 6j) for j = 2..111
/// (220 bits).
pub const CS3_PUNCTURED: [u16; 220] = {
    let mut p = [0u16; 220];
    let mut n = 0;
    let mut j = 2;
    while j <= 111 {
        p[n] = (3 + 6 * j) as u16;
        p[n + 1] = (5 + 6 * j) as u16;
        n += 2;
        j += 1;
    }
    p
};

/// The USF bits d(0..2) as a number, d(0) the most significant.
fn usf_index(d: &[u8]) -> usize {
    (usize::from(d[0] & 1) << 2) | (usize::from(d[1] & 1) << 1) | usize::from(d[2] & 1)
}

/// The 12 coded bits of USF value `usf` (0..7) in every scheme but CS-1: CS-4's u'(0..11) (§5.1.4.2 a).
#[must_use]
pub fn usf_code(usf: u8) -> [u8; 12] {
    core::array::from_fn(|i| ((USF_12[usize::from(usf & 7)] >> (11 - i)) & 1) as u8)
}

/// The USF value nearest to the first 12 received coded bits of a CS-2…CS-4 block, and its distance. The code's
/// minimum distance is 5, so two errors are corrected \[D: from the table; a test holds it\].
#[must_use]
pub fn usf_rx(c: &[Soft; 12]) -> (u8, u8) {
    let mut best = (0u8, u8::MAX);
    for usf in 0..8u8 {
        let dist = mismatches(c, usf_code(usf)) as u8;
        if dist < best.1 {
            best = (usf, dist);
        }
    }
    best
}

/// A block's 456 coded bits in scheme `cs` from its [`Cs::octets`] octets; bits past the block are not read
/// (§5.1.1–§5.1.4).
///
/// # Panics
///
/// If `block` is shorter than the scheme's octets.
#[must_use]
pub fn encode_coded(cs: Cs, block: &[u8]) -> [u8; CODED] {
    assert!(block.len() >= cs.octets(), "a {cs:?} block is {} octets", cs.octets());
    if cs == Cs::Cs1 {
        let mut b = [0u8; xcch::OCTETS];
        b.copy_from_slice(&block[..xcch::OCTETS]);
        return xcch::encode_coded(&b);
    }
    let k = cs.bits();
    let mut d = [0u8; 431];
    bits_of_octets(block, &mut d[..k]);
    let mut p = [0u8; 16];
    PDTCH.parity(&d[..k], &mut p);
    let usf = usf_index(&d);
    let mut c = [0u8; CODED];
    if cs == Cs::Cs4 {
        // c(0..11) = u'(0..11), c(12..439) = d(3..430), c(440..455) = p(0..15) (§5.1.4.2)
        c[..12].copy_from_slice(&usf_code(usf as u8));
        c[12..440].copy_from_slice(&d[3..431]);
        c[440..].copy_from_slice(&p);
        return c;
    }
    // u(0..5) = u'(0..5), u(6..k+2) = d(3..k), then the parity; encode adds the tail
    let mut u = [0u8; 334];
    for (i, u) in u.iter_mut().enumerate().take(6) {
        *u = (USF_6[usf] >> (5 - i)) & 1;
    }
    u[6..k + 3].copy_from_slice(&d[3..k]);
    u[k + 3..k + 19].copy_from_slice(&p);
    let n = HALF.coded_len(k + 19);
    let mut full = [0u8; 676];
    HALF.encode(&u[..k + 19], &mut full[..n]);
    let gone: &[u16] = if cs == Cs::Cs2 { &CS2_PUNCTURED } else { &CS3_PUNCTURED };
    puncture(&full[..n], gone, &mut c);
    c
}

/// A decoded block.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Block {
    /// The scheme.
    pub cs: Cs,
    /// The block in `octets[..cs.octets()]`; the rest are 0.
    pub octets: [u8; MAX_OCTETS],
}

impl Block {
    /// The block's octets.
    #[must_use]
    pub fn as_slice(&self) -> &[u8] {
        &self.octets[..self.cs.octets()]
    }
}

/// A block from its 456 received coded bits in scheme `cs`, checked by its fire code (CS-1) or BCS (CS-2…CS-4,
/// [`Failed::Bcs`]). The USF bits are the nearest codeword; the BCS covers them.
pub fn decode_coded(cs: Cs, c: &[Soft; CODED]) -> Decoded<Block> {
    let mut octets = [0u8; MAX_OCTETS];
    if cs == Cs::Cs1 {
        return xcch::decode_coded(c).map(|b| {
            octets[..xcch::OCTETS].copy_from_slice(&b);
            Block { cs, octets }
        });
    }
    let k = cs.bits();
    let mut d = [0u8; 431];
    let mut p = [0u8; 16];
    let distance;
    if cs == Cs::Cs4 {
        let mut u12 = [Soft::ERASED; 12];
        u12.copy_from_slice(&c[..12]);
        let (usf, dist) = usf_rx(&u12);
        distance = u16::from(dist);
        for (i, b) in d.iter_mut().enumerate().take(3) {
            *b = (usf >> (2 - i)) & 1;
        }
        for (b, s) in d[3..431].iter_mut().zip(&c[12..440]) {
            *b = s.bit();
        }
        for (b, s) in p.iter_mut().zip(&c[440..]) {
            *b = s.bit();
        }
    } else {
        let n = HALF.coded_len(k + 19);
        let gone: &[u16] = if cs == Cs::Cs2 { &CS2_PUNCTURED } else { &CS3_PUNCTURED };
        let mut full = [Soft::ERASED; 676];
        depuncture(c, gone, &mut full[..n]);
        let mut u = [0u8; 334];
        distance = HALF.decode(&full[..n], &mut u[..k + 19]);
        // the USF: the codeword nearest to the decoded u'(0..5)
        let pre = u[..6].iter().fold(0u8, |w, &b| (w << 1) | b);
        let usf = (0..8u8)
            .min_by_key(|&v| (USF_6[usize::from(v)] ^ pre).count_ones())
            .unwrap_or(0);
        for (i, b) in d.iter_mut().enumerate().take(3) {
            *b = (usf >> (2 - i)) & 1;
        }
        d[3..k].copy_from_slice(&u[6..k + 3]);
        p.copy_from_slice(&u[k + 3..k + 19]);
    }
    octets_of_bits(&d[..k], &mut octets[..cs.octets()]);
    let check = if PDTCH.check(&d[..k], &p) {
        Ok(())
    } else {
        Err(Failed::Bcs)
    };
    Decoded::new(Block { cs, octets }, distance, check)
}

/// A block's four bursts in scheme `cs` with the scheme's stealing flags (interleaved as §4.1.4, mapped as §5.1.1,
/// §5.1.2.5, §5.1.3.5, §5.1.4.5).
///
/// # Panics
///
/// If `block` is shorter than the scheme's octets.
#[must_use]
pub fn encode(cs: Cs, block: &[u8]) -> [[u8; BURST]; 4] {
    rectangular_bursts(&encode_coded(cs, block), &cs.flags())
}

/// The scheme nearest to a block's eight received stealing flags, and its distance. The four patterns are at least 5
/// apart, so two flag errors are corrected \[D: from the patterns; a test holds it\].
#[must_use]
pub fn detect(q: &[Soft; 8]) -> (Cs, u8) {
    let mut best = (Cs::Cs1, u8::MAX);
    for cs in Cs::ALL {
        let dist = mismatches(q, cs.flags()) as u8;
        if dist < best.1 {
            best = (cs, dist);
        }
    }
    best
}

/// A block from its four received bursts, in the scheme its stealing flags name ([`detect`]).
pub fn decode(e: &[[Soft; BURST]; 4]) -> Decoded<Block> {
    let (c, q) = rectangular_bursts_rx(e);
    decode_coded(detect(&q).0, &c)
}
