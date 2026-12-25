// SPDX-License-Identifier: MPL-2.0

//! RLC/MAC blocks of a PDCH (3GPP TS 44.060): the control messages and RLC data blocks the virtual network sends
//! and reads. The TBFs are kept in the network.
//!
//! Control blocks are 23-octet CS-1 blocks. Data blocks in CS-2, CS-3 and CS-4 are 33, 39 and 53 octets (three of MAC
//! and RLC header, the rest data), the whole octets of 45.003 s5.1's 271, 315 and 431 bits; the bits past the last
//! whole octet are spare (s10.0b.2.1).
//! CHANNEL_CODING_COMMAND sets an uplink TBF's scheme: 00 CS-1, 01 CS-2, 10 CS-3, 11 CS-4 (44.018 s10.5.2.16 as
//! s11.2.29 codes it) \[C:doc\].
//!
//! In control messages CSN.1's 0 and 1 are plain bits and spare padding 0x2B follows the last field (s11), so every
//! optional extension before it is written as an explicit 0.

use crate::PAD;
use crate::csn1::{CsnReader, CsnWriter};

/// A 23-octet CS-1 radio block (45.003 s5.1.1).
pub const BLOCK_BYTES: usize = 23;
/// The GPRS BSN space (44.060 s9.1).
pub const SNS: u32 = 128;
/// The GPRS window size (44.060 s9.1).
pub const WS: u32 = 64;

/// PACKET DOWNLINK ASSIGNMENT (44.060 table 11.2.0.1).
pub const PDA: u8 = 0x02;
/// PACKET UPLINK ACK/NACK.
pub const PUAN: u8 = 0x09;
/// PACKET UPLINK ASSIGNMENT.
pub const PUA: u8 = 0x0A;
/// PACKET DOWNLINK DUMMY CONTROL BLOCK.
pub const DUMMY: u8 = 0x25;
/// PACKET CONTROL ACKNOWLEDGEMENT (44.060 table 11.2.0.2).
pub const PCA: u8 = 0x01;
/// PACKET DOWNLINK ACK/NACK.
pub const PDAN: u8 = 0x02;
/// PACKET UPLINK DUMMY CONTROL BLOCK.
pub const UL_DUMMY: u8 = 0x03;
/// PACKET RESOURCE REQUEST.
pub const PRR: u8 = 0x05;

/// Downlink MAC header of a control block: payload type 01, RRBP, S/P (a poll) and the USF that grants the next
/// uplink block.
#[must_use]
pub const fn ctl_hdr(usf: u8, poll: bool, rrbp: u8) -> u8 {
    0x40 | ((rrbp & 3) << 4) | if poll { 0x08 } else { 0 } | (usf & 7)
}

/// Starts a control block: the MAC header, then the message from octet 2.
fn ctl_start(l2: &mut [u8; BLOCK_BYTES], usf: u8, ty: u8) -> CsnWriter<'_> {
    l2[0] = ctl_hdr(usf, false, 0);
    let mut c = CsnWriter::new(&mut l2[1..], true);
    c.put(u32::from(ty), 6);
    c.put(0, 2); // PAGE_MODE normal
    c
}

/// Packet Timing Advance IE (s12.12): value 0, no timing advance index.
fn timing_advance_0(c: &mut CsnWriter<'_>) {
    c.put(1, 1);
    c.put(0, 6);
    c.put(0, 1);
}

/// PACKET DOWNLINK DUMMY CONTROL BLOCK.
pub fn dummy(l2: &mut [u8; BLOCK_BYTES], usf: u8) {
    let mut c = ctl_start(l2, usf, DUMMY);
    c.put(0, 1); // no persistence levels
}

/// PACKET UPLINK ACK/NACK (s11.2.28) for uplink TFI `tfi`: coding scheme `cs` (0 CS-1 … 3 CS-4), final ack `fin`,
/// starting sequence number `ssn` (V(R)) and a received block bitmap acknowledging every block before it; with
/// `tlli` ≠ 0, the contention resolution TLLI.
#[allow(clippy::too_many_arguments, reason = "the message's fields, one argument each")]
pub fn puan(l2: &mut [u8; BLOCK_BYTES], usf: u8, tfi: u8, fin: bool, ssn: u8, tlli: u32, cs: u8) {
    let mut c = ctl_start(l2, usf, PUAN);
    c.put(0, 2); // 00
    c.put(u32::from(tfi), 5); // UPLINK_TFI
    c.put(0, 1); // GPRS
    c.put(u32::from(cs & 3), 2); // CHANNEL_CODING_COMMAND
    c.put(u32::from(fin), 1); // FINAL_ACK_INDICATION
    c.put(u32::from(ssn & 0x7F), 7); // STARTING_SEQUENCE_NUMBER
    c.put(0xFFFF_FFFF, 32); // RECEIVED_BLOCK_BITMAP:
    c.put(0xFFFF_FFFF, 32); //   all before SSN
    if tlli != 0 {
        c.put(1, 1);
        c.put(tlli, 32); // CONTENTION_RESOLUTION_TLLI
    } else {
        c.put(0, 1);
    }
    c.put(0, 1); // no Packet Timing Advance
    c.put(0, 1); // no Power Control
    c.put(0, 1); // no Extension Bits
    c.put(0, 1); // no Fixed Allocation
    c.put(0, 1); // no R99 additions
}

/// PACKET DOWNLINK ASSIGNMENT (s11.2.7) on the PACCH, addressed by uplink TFI `ul_tfi`: dynamic MAC mode, RLC
/// acknowledged, the timeslots `slots` (a bit each, TN0 the lowest), timing advance 0, downlink TFI `dl_tfi`.
pub fn pda(l2: &mut [u8; BLOCK_BYTES], usf: u8, ul_tfi: u8, slots: u8, dl_tfi: u8) {
    pda_to(l2, usf, false, ul_tfi, slots, dl_tfi);
}

/// [`pda`] on the PACCH of the downlink TBF `dl_tfi` itself, addressed by it: the TBF goes on, on the timeslots
/// `slots`.
pub fn pda_again(l2: &mut [u8; BLOCK_BYTES], usf: u8, dl_tfi: u8, slots: u8) {
    pda_to(l2, usf, true, dl_tfi, slots, dl_tfi);
}

/// [`pda`], addressed by the downlink (`dl`) or uplink TFI `tfi`.
fn pda_to(l2: &mut [u8; BLOCK_BYTES], usf: u8, dl: bool, tfi: u8, slots: u8, dl_tfi: u8) {
    let mut c = ctl_start(l2, usf, PDA);
    c.put(0, 1); // no persistence levels
    c.put(0, 1); // Global TFI:
    c.put(u32::from(dl), 1); //   the uplink or the downlink TFI
    c.put(u32::from(tfi), 5);
    c.put(0, 1); // GPRS
    c.put(0, 2); // MAC_MODE dynamic
    c.put(0, 1); // RLC_MODE acknowledged
    c.put(0, 1); // CONTROL_ACK
    c.put(u32::from(slots.reverse_bits()), 8); // TIMESLOT_ALLOCATION, TN0 first
    timing_advance_0(&mut c);
    c.put(0, 1); // no P0
    c.put(0, 1); // no Frequency Parameters
    c.put(1, 1);
    c.put(u32::from(dl_tfi), 5); // DOWNLINK_TFI_ASSIGNMENT
    c.put(0, 1); // no Power Control
    c.put(0, 1); // no TBF Starting Time
    c.put(0, 1); // no Measurement Mapping
    c.put(0, 1); // no R99 additions
}

/// PACKET UPLINK ASSIGNMENT (s11.2.29) on the PACCH, addressed by downlink TFI `dl_tfi`: coding scheme `cs` (0 CS-1 …
/// 3 CS-4), timing advance 0, dynamic allocation of uplink TFI `ul_tfi` with USF `ul_usf` on timeslot `tn`.
#[allow(clippy::too_many_arguments, reason = "the message's fields, one argument each")]
pub fn pua(l2: &mut [u8; BLOCK_BYTES], usf: u8, dl_tfi: u8, tn: u8, ul_tfi: u8, ul_usf: u8, cs: u8) {
    let mut c = ctl_start(l2, usf, PUA);
    c.put(0, 1); // no persistence levels
    c.put(0, 1); // Global TFI:
    c.put(1, 1); //   the downlink TFI
    c.put(u32::from(dl_tfi), 5);
    pua_rest(&mut c, tn, ul_tfi, ul_usf, cs);
}

/// PACKET UPLINK ASSIGNMENT addressed by TLLI (s11.2.29: `10 < TLLI >`), answering a PACKET RESOURCE REQUEST in
/// two-phase access (s7.1.3.2); otherwise as [`pua`] with CS-1.
pub fn pua_tlli(l2: &mut [u8; BLOCK_BYTES], usf: u8, tlli: u32, tn: u8, ul_tfi: u8, ul_usf: u8) {
    let mut c = ctl_start(l2, usf, PUA);
    c.put(0, 1); // no persistence levels
    c.put(2, 2); // 10: the TLLI
    c.put(tlli, 32);
    pua_rest(&mut c, tn, ul_tfi, ul_usf, 0);
}

/// The part of [`pua`] and [`pua_tlli`] after the address, coding scheme `cs` included.
fn pua_rest(c: &mut CsnWriter<'_>, tn: u8, ul_tfi: u8, ul_usf: u8, cs: u8) {
    c.put(0, 1); // GPRS
    c.put(u32::from(cs & 3), 2); // CHANNEL_CODING_COMMAND
    c.put(0, 1); // TLLI_BLOCK_CHANNEL_CODING
    timing_advance_0(c);
    c.put(0, 1); // no Frequency Parameters
    c.put(1, 2); // 01 Dynamic Allocation
    c.put(0, 1); // EXTENDED_DYNAMIC 0
    c.put(0, 1); // no P0
    c.put(0, 1); // USF_GRANULARITY 1 block
    c.put(1, 1);
    c.put(u32::from(ul_tfi), 5); // UPLINK_TFI_ASSIGNMENT
    c.put(0, 1); // no RLC_DATA_BLOCKS_GRANTED
    c.put(0, 1); // no TBF Starting Time
    c.put(0, 1); // Timeslot Allocation:
    for t in 0..8u8 {
        // USF_TN0..7
        if t == tn & 7 {
            c.put(1, 1);
            c.put(u32::from(ul_usf), 3);
        } else {
            c.put(0, 1);
        }
    }
    c.put(0, 1); // no R99 additions
}

/// Writes a downlink RLC data block (s10.2.1) of `blk.len()` octets (23, 33, 39 or 53 for CS-1 to CS-4): TFI, BSN,
/// FBI, a poll (S/P, RRBP) and the next octets of the LLC frame in `data`, of which `rem` are left. If more than a
/// data field (the block less three octets) is left, the block is full with no length indicator; if less, all `rem`
/// octets follow a length indicator with M 0. Exactly one data field left is the singular case (s10.4.14): with FBI the
/// frame fills the TBF's final block, no length indicator; without, a length indicator of 0 (M 0, E 1) says that the
/// frame goes on, and its last octet is left for the next block. Returns the octets taken.
#[allow(clippy::too_many_arguments, reason = "the block's fields, one argument each")]
pub fn dl_data(
    blk: &mut [u8],
    usf: u8,
    poll: bool,
    rrbp: u8,
    tfi: u8,
    fbi: bool,
    bsn: u8,
    data: &[u8],
    rem: u32,
) -> u32 {
    let n = blk.len();
    let full = (n - 3) as u32;
    blk.fill(PAD);
    blk[0] = ((rrbp & 3) << 4) | if poll { 0x08 } else { 0 } | (usf & 7); // PT 00
    blk[1] = ((tfi & 31) << 1) | u8::from(fbi); // PR 00
    if rem == full && !fbi {
        blk[2] = (bsn & 0x7F) << 1; // E 0
        blk[3] = 0x01; // a length indicator of 0, M 0, E 1
        blk[4..n].copy_from_slice(&data[..n - 4]);
        return full - 1;
    }
    if rem >= full {
        blk[2] = ((bsn & 0x7F) << 1) | 1; // E 1
        blk[3..n].copy_from_slice(&data[..n - 3]);
        return full;
    }
    blk[2] = (bsn & 0x7F) << 1; // E 0
    blk[3] = ((rem as u8) << 2) | 0x01; // M 0, E 1
    blk[4..4 + rem as usize].copy_from_slice(&data[..rem as usize]);
    rem
}

/// An uplink RLC data block as read (s10.2.1, s10.4.14).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct RlcUlData {
    /// The countdown value.
    pub cv: u8,
    /// The TFI.
    pub tfi: u8,
    /// The BSN.
    pub bsn: u8,
    /// The TLLI indicator.
    pub ti: bool,
    /// The TLLI, when `ti`.
    pub tlli: u32,
    /// Number of pieces in the data field.
    pub nseg: u32,
    /// Where each piece starts in the block.
    pub seg_off: [u8; 8],
    /// Each piece's length in octets.
    pub seg_len: [u8; 8],
    /// Whether an LLC frame ends with the piece.
    pub seg_end: [bool; 8],
}

/// Reads an uplink RLC data block of 23, 33, 39 or 53 octets (CS-1 to CS-4; at most 255 are read); `None` if `l2` is
/// not an RLC data block (payload type 00) or is malformed.
#[must_use]
pub fn parse_ul_data(l2: &[u8]) -> Option<RlcUlData> {
    let n = l2.len().min(255) as u32;
    let mut o = RlcUlData::default();
    if n < 3 {
        return None;
    }
    if l2[0] >> 6 != 0 {
        return None;
    }
    o.cv = (l2[0] >> 2) & 15;
    let pi = l2[1] & 0x40 != 0;
    o.tfi = (l2[1] >> 1) & 31;
    o.ti = l2[1] & 1 != 0;
    o.bsn = l2[2] >> 1;
    let mut p = 3u32;
    let mut li = [0u8; 8];
    let mut m = [0u8; 8];
    let mut nli = 0usize;
    if l2[2] & 1 == 0 {
        loop {
            if p >= n || nli >= 8 {
                return None;
            }
            let x = l2[p as usize];
            p += 1;
            li[nli] = x >> 2;
            m[nli] = (x >> 1) & 1;
            nli += 1;
            if x & 1 != 0 {
                break;
            }
        }
    }
    if o.ti {
        if p + 4 > n {
            return None;
        }
        let q = p as usize;
        o.tlli = u32::from_be_bytes([l2[q], l2[q + 1], l2[q + 2], l2[q + 3]]);
        p += 4;
    }
    if pi {
        p += 1; // PFI, E
    }
    if p > n {
        return None;
    }
    if nli == 0 {
        // one piece, the frame goes on
        o.nseg = 1;
        o.seg_off[0] = p as u8;
        o.seg_len[0] = (n - p) as u8;
        return Some(o);
    }
    let mut more = true;
    let mut k = 0usize;
    while k < nli && more {
        if li[k] == 0 {
            // 44.060 s10.4.14: a length indicator of 0 is no boundary (the singular case); the frame continues in the
            // next block
            break;
        }
        if p + u32::from(li[k]) > n {
            return None;
        }
        let s = o.nseg as usize;
        o.seg_off[s] = p as u8;
        o.seg_len[s] = li[k];
        o.seg_end[s] = true;
        o.nseg += 1;
        p += u32::from(li[k]);
        more = m[k] != 0;
        k += 1;
    }
    if more && p < n && o.nseg < 8 {
        // a new frame starts
        let s = o.nseg as usize;
        o.seg_off[s] = p as u8;
        o.seg_len[s] = (n - p) as u8;
        o.nseg += 1;
    }
    Some(o)
}

/// The message type of an uplink control block (payload type 01), or −1 for any other block.
#[must_use]
pub const fn ul_ctl_type(l2: &[u8; BLOCK_BYTES]) -> i32 {
    if l2[0] >> 6 != 1 {
        return -1;
    }
    (l2[1] >> 2) as i32
}

/// The TLLI of a PACKET RESOURCE REQUEST (s11.2.16:
/// `{ 0 | 1 < ACCESS_TYPE : bit (2) > } { 0 < Global TFI > | 1 < TLLI : bit (32) > }`); `None` for another message or
/// one naming the MS by a TFI.
#[must_use]
pub fn parse_prr_tlli(l2: &[u8; BLOCK_BYTES]) -> Option<u32> {
    if ul_ctl_type(l2) != i32::from(PRR) {
        return None;
    }
    let mut c = CsnReader::new(&l2[1..]);
    let _ = c.get(6); // MESSAGE_TYPE
    if c.get(1) != 0 {
        let _ = c.get(2); // ACCESS_TYPE
    }
    if c.get(1) == 0 {
        return None; // a Global TFI
    }
    let tlli = c.get(32);
    (!c.over).then_some(tlli)
}

/// A PACKET DOWNLINK ACK/NACK as read.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Pdan {
    /// The downlink TFI.
    pub tfi: u8,
    /// The final ack indicator.
    pub fin: bool,
    /// The starting sequence number.
    pub ssn: u8,
    /// The received block bitmap (s12.3): bit `n - 1` is the block with BSN `(SSN - n) mod 128`, 1 if received.
    pub rbb: u64,
    /// A Channel Request Description follows: the MS asks for an uplink TBF.
    pub chreq: bool,
}

/// Reads a PACKET DOWNLINK ACK/NACK (s11.2.6) as `(fields, whole)`, `whole` false when the message is cut short (the
/// missing bits read as 0); `None` for any other block.
#[must_use]
pub fn parse_pdan(l2: &[u8; BLOCK_BYTES]) -> Option<(Pdan, bool)> {
    if ul_ctl_type(l2) != PDAN as i32 {
        return None;
    }
    let mut c = CsnReader::new(&l2[1..]);
    let _ = c.get(6); // MESSAGE_TYPE
    let tfi = c.get(5) as u8;
    let fin = c.get(1) != 0;
    let ssn = c.get(7) as u8;
    let rbb = (u64::from(c.get(32)) << 32) | u64::from(c.get(32)); // RECEIVED_BLOCK_BITMAP
    let chreq = c.get(1) != 0;
    Some((
        Pdan {
            tfi,
            fin,
            ssn,
            rbb,
            chreq,
        },
        !c.over,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The handset's uplink RLC data blocks of the ATTACH REQUEST (TFI 3, CS-1, the TLLI in each for contention
    /// resolution); `PCA_BLK` and `PDAN_BLK` are its answers to polls.
    const UL_BLK: [[u8; 23]; 3] = [
        [
            0x08, 0x07, 0x01, 0x7C, 0x00, 0x00, 0x08, 0x01, 0xC0, 0x01, 0x08, 0x01, 0x02, 0xE5, 0x40, 0x71, 0x07, 0x02,
            0x08, 0x09, 0x10, 0x10, 0x10,
        ],
        [
            0x04, 0x07, 0x03, 0x7C, 0x00, 0x00, 0x08, 0x32, 0x54, 0x76, 0x98, 0x00, 0xF0, 0x00, 0x00, 0xFF, 0x00, 0x0B,
            0x15, 0xF3, 0x82, 0x33, 0x4C,
        ],
        [
            0x00, 0x07, 0x04, 0x2D, 0x7C, 0x00, 0x00, 0x08, 0x22, 0x32, 0x26, 0x44, 0xA1, 0x90, 0x17, 0x16, 0xC4, 0x60,
            0x2B, 0x2B, 0x2B, 0x2B, 0x2B,
        ],
    ];
    const PCA_BLK: [u8; 23] = [
        0x40, 0x05, 0xF0, 0x00, 0x00, 0x23, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B, 0x2B,
        0x2B, 0x2B, 0x2B, 0x2B, 0x2B,
    ];
    const PDAN_BLK: [u8; 23] = [
        0x40, 0x08, 0x30, 0x5F, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xE0, 0x00, 0x00, 0x13, 0x2B, 0x2B, 0x2B,
        0x2B, 0x2B, 0x2B, 0x2B, 0x2B,
    ];

    /// Reads the handset's uplink blocks and writes the downlink control messages and data blocks it acted on.
    #[test]
    fn rlcmac_blocks() {
        // Uplink data blocks: header, TLLI and pieces; the third block ends the frame after 11 octets.
        let d = parse_ul_data(&UL_BLK[0]).unwrap();
        assert!(d.cv == 2 && d.tfi == 3 && d.bsn == 0 && d.ti && d.tlli == 0x7C00_0008);
        assert!(d.nseg == 1 && d.seg_off[0] == 7 && d.seg_len[0] == 16 && !d.seg_end[0]);
        let d = parse_ul_data(&UL_BLK[2]).unwrap();
        assert!(d.cv == 0 && d.bsn == 2 && d.nseg == 1 && d.seg_off[0] == 8);
        assert!(d.seg_len[0] == 11 && d.seg_end[0]);
        assert_eq!(parse_ul_data(&PCA_BLK), None);
        assert_eq!(ul_ctl_type(&PCA_BLK), i32::from(PCA));
        let (p, whole) = parse_pdan(&PDAN_BLK).unwrap();
        assert!(whole && p.tfi == 1 && p.fin && p.ssn == 2 && p.rbb == u64::MAX && !p.chreq);

        // Downlink messages the handset acted on: the contention-resolution ack, the downlink assignment and an
        // uplink assignment.
        let mut b = [0u8; 23];
        let puan_cr = [
            0x45u8, 0x24, 0x06, 0x00, 0x7F, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xEF, 0x80, 0x00, 0x01, 0x00,
        ];
        puan(&mut b, 5, 3, false, 1, 0x7C00_0008, 0);
        assert!(b[..17] == puan_cr && b[17] == 0x2B && b[22] == 0x2B);
        let mut c = CsnReader::new(&b[1..]);
        assert_eq!(c.get(6), u32::from(PUAN));
        assert_eq!(c.get(2 + 2 + 5 + 1 + 2), 3 << 3); // TFI 3
        assert_eq!(c.get(1 + 7), 1); // SSN 1
        let _ = c.get(32);
        let _ = c.get(32);
        assert_eq!(c.get(1), 1);
        assert_eq!(c.get(32), 0x7C00_0008);
        let pda_want = [0x45u8, 0x08, 0x03, 0x00, 0x84, 0x01, 0x08];
        pda(&mut b, 5, 3, 1 << 3, 1);
        assert!(b[..7] == pda_want && b[7] == 0x2B);
        // The same assignment of three timeslots, TN3 to TN5, and one addressed by the downlink TFI 1.
        pda(&mut b, 5, 3, 0b0011_1000, 1);
        assert!(b[..4] == pda_want[..4] && b[4..7] == [0xE4, 0x01, 0x08]);
        pda_again(&mut b, 5, 1, 0b0011_1000);
        let mut u = CsnReader::new(&b[1..]);
        assert_eq!(u.get(6), u32::from(PDA));
        assert_eq!(u.get(2 + 1 + 1 + 1 + 5), 1 << 5 | 1); // the downlink TFI 1
        assert_eq!(u.get(1 + 2 + 1 + 1), 0);
        assert_eq!(u.get(8), 0b0001_1100); // TN0 first
        pua(&mut b, 7, 1, 3, 3, 5, 0);
        let mut u = CsnReader::new(&b[1..]);
        assert_eq!(u.get(6), u32::from(PUA));
        assert_eq!(u.get(2 + 1 + 2 + 5), 0x21); // DL TFI 1
        assert!(b[0] == 0x47 && !u.over);

        // Downlink data: 20 octets and no length indicator while the frame goes on or ends the TBF exactly; a length
        // indicator where it ends.
        let f26 = [
            0x41u8, 0xC0, 0x01, 0x08, 0x02, 0x01, 0x49, 0x04, 0x00, 0xF1, 0x10, 0x00, 0x01, 0x01, 0x17, 0x16, 0x18,
            0x05, 0xF4, 0xC0, 0x00, 0x00, 0x01, 0x40, 0x53, 0xA6,
        ];
        assert_eq!(dl_data(&mut b, 7, false, 0, 1, false, 0, &f26, 26), 20);
        assert!(b[0] == 0x07 && b[1] == 0x02 && b[2] == 0x01 && b[3..23] == f26[..20]);
        assert_eq!(dl_data(&mut b, 7, true, 0, 1, true, 1, &f26[20..], 6), 6);
        assert!(b[0] == 0x0F && b[1] == 0x03 && b[2] == 0x02 && b[3] == 0x19);
        assert!(b[4..10] == f26[20..26] && b[10] == 0x2B);
        assert_eq!(dl_data(&mut b, 7, true, 0, 1, true, 2, &f26, 20), 20);
        assert!(b[1] == 0x03 && b[2] == 0x05);

        // The singular case (44.060 s10.4.14): the frame fills the data field and the TBF goes on, so a length
        // indicator of 0 (M 0, E 1: 0x01) stands before 19 octets, and the 20th goes into the next block.
        assert_eq!(dl_data(&mut b, 7, false, 0, 1, false, 3, &f26, 20), 19);
        assert!(b[1] == 0x02 && b[2] == 0x06 && b[3] == 0x01 && b[4..23] == f26[..19]);
        assert_eq!(dl_data(&mut b, 7, true, 0, 1, false, 4, &f26[19..], 1), 1);
        assert!(b[1] == 0x02 && b[2] == 0x08 && b[3] == 0x05 && b[4] == f26[19] && b[5] == 0x2B);
    }

    #[test]
    fn the_dummy_block() {
        let mut b = [0u8; 23];
        dummy(&mut b, 7);
        assert!(b[0] == 0x47 && b[1] == 0x94 && b[2] == 0x2B);
    }

    /// RM-37 03.10's PACKET RESOURCE REQUEST (two-phase access) yields its TLLI; the PACKET UPLINK ASSIGNMENT by TLLI
    /// matches the PACCH one after the address.
    #[test]
    fn a_resource_request_and_its_assignment_by_tlli() {
        let prr = [
            0x40, 0x16, 0x70, 0x00, 0x00, 0x00, 0x62, 0x7A, 0x70, 0x46, 0x69, 0x89, 0x89, 0x28, 0x13, 0x40, 0x00, 0x18,
            0x80, 0x0B, 0x2B, 0x2B, 0x2B,
        ];
        assert_eq!(parse_prr_tlli(&prr), Some(0xC000_0001));
        assert_eq!(parse_prr_tlli(&[0x2B; BLOCK_BYTES]), None);
        let (mut a, mut b) = ([0u8; BLOCK_BYTES], [0u8; BLOCK_BYTES]);
        pua_tlli(&mut a, 7, 0xC000_0001, 3, 3, 5);
        pua(&mut b, 7, 1, 3, 3, 5, 0);
        assert_eq!(a[0], b[0]);
        let mut r = CsnReader::new(&a[1..]);
        assert_eq!(
            (r.get(6), r.get(2), r.get(1), r.get(2), r.get(32)),
            (u32::from(PUA), 0, 0, 2, 0xC000_0001)
        );
        // after the address, the two match bit for bit
        let (mut ra, mut rb) = (CsnReader::new(&a[1..]), CsnReader::new(&b[1..]));
        let _ = (ra.get(6 + 2 + 1 + 2 + 32), rb.get(6 + 2 + 1 + 2 + 5));
        // GPRS 1, CS 2, TLLI coding 1, timing advance 8, frequency 1, dynamic 2 + 1, P0 1, granularity 1, the TFI's 6,
        // RLC blocks 1, starting time 1, the timeslot allocation 1 + 3 x 1 + 4 + 4 x 1, R99 1
        for _ in 0..39 {
            assert_eq!(ra.get(1), rb.get(1));
        }
    }
}
