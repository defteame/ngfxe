// SPDX-License-Identifier: MPL-2.0

//! A downlink TBF on more than one timeslot (3GPP TS 44.060 §5.2.4, §8.1; 45.002 annex B), on a cell with more than one
//! PDCH.
//!
//! The handset names its multislot class in the ATTACH REQUEST's MS radio access capability (24.008 §10.5.5.12a). The
//! network gives its downlink as many of the cell's timeslots as the class receives on beside one it sends on
//! (`Multi::downlink`). The uplink, the control blocks and every poll stay on the cell's one timeslot
//! [`VnetCell::pdch_tn`]; the others carry data blocks alone, their USF naming nobody.
//!
//! A TBF assigned on an uplink TBF's PACCH gets its timeslots at once. The CCCH's IMMEDIATE ASSIGNMENT names one, so such
//! a TBF is assigned again on its own PACCH once the handset has answered on it.

use ngfxe_gsm::rlcmac;
use ngfxe_um::{BLOCK_BYTES, Cs, PdchBlock, UmBlock};

use super::{Block, DlState, GPRS_USF_NONE, whole_octets};
use crate::{Effects, Vnet, VnetCell, inc, vlog};

/// \[S\] Downlink blocks of the cell's one timeslot from the assignment of more to their first data block: the MS's
/// reaction time (45.010 §6.11.1) with margin.
const MORE_WAIT: u8 = 8;

/// The downlink's further timeslots.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Multi {
    /// The handset's GPRS multislot class (45.002 table B.1), 0 while it has named none.
    pub class: u8,
    /// The timeslots of the downlink TBF, a bit each, TN0 the lowest.
    pub slots: u8,
    /// Blocks to wait before the further timeslots carry data.
    pub wait: u8,
    /// Data blocks sent on the further timeslots.
    pub n_blocks: u32,
}

/// What 45.002 table B.1 asks for a handset of a multislot class: the most timeslots it receives on in a frame (Rx), and
/// the fewest free between its last reception and its sending (Ttb).
const fn class_facts(class: u8) -> (u8, u8) {
    match class {
        2 | 3 => (2, 2),
        5 => (2, 1),
        4 | 6 | 7 | 9 => (3, 1),
        8 | 10 | 11 | 12 => (4, 1),
        // class 1, one past 12 or none named
        _ => (1, 2),
    }
}

impl Multi {
    /// The timeslots the handset's downlink takes of the PDCHs of `cell`, a bit each, TN0 the lowest. It sends three
    /// timeslots after the downlink slot of the uplink's number, so the last it receives on is that slot or the next one,
    /// as its class turns round; the others lie before it, and every class of table B.1 then has the time its next
    /// reception asks after sending (Tra).
    pub(crate) const fn downlink(&self, cell: &VnetCell) -> u8 {
        let (rx, ttb) = class_facts(self.class);
        let last = cell.pdch_tn + 2 - ttb;
        let mut slots = 0;
        let mut k = 0;
        while k < rx {
            slots |= 1 << ((last - k) & 7);
            k += 1;
        }
        slots & cell.pdch_mask()
    }
}

/// The GPRS multislot class an MS radio access capability (24.008 §10.5.5.12a, its value part) names for its first access
/// technology that has one.
pub(crate) fn class_of(v: &[u8]) -> Option<u8> {
    let bit = |at: usize| v.get(at / 8).map(|b| u32::from(b >> (7 - at % 8)) & 1);
    let get = |at: usize, n: usize| (0..n).try_fold(0u32, |x, k| Some(x << 1 | bit(at + k)?));
    let mut at = 0;
    loop {
        let ty = get(at, 4)?;
        let len = get(at + 4, 7)? as usize;
        let from = at + 11;
        let end = from + len;
        if ty != 15 {
            let mut p = from + 3; // RF power capability
            if get(p, 1)? == 1 {
                p += 7; // the A5 algorithms
            }
            p += 1;
            p += 4; // ES IND, PS, VGCS, VBS
            if p < end && get(p, 1)? == 1 {
                p += 1;
                if get(p, 1)? == 1 {
                    p += 5; // HSCSD
                }
                p += 1;
                if get(p, 1)? == 1 {
                    return get(p + 1, 5).map(|c| c as u8).filter(|_| p + 6 <= end);
                }
            }
        }
        if get(end, 1)? == 0 {
            return None;
        }
        at = end + 1;
    }
}

impl Vnet {
    /// How many timeslots the handset's downlink has now: those its TBF was last assigned, one without a TBF or in a
    /// cell with one.
    pub(crate) fn dl_slots(&self) -> u8 {
        match &self.user_plane.multi {
            Some(m) if self.gprs.dl.state != DlState::None => m.slots.count_ones().max(1) as u8,
            _ => 1,
        }
    }

    /// The timeslots a new downlink TBF is assigned, a bit each, kept for its blocks: all its handset's class takes
    /// (`whole`), or the uplink's own alone.
    pub(crate) fn begin_dl_slots(&mut self, whole: bool) -> u8 {
        let one = 1 << (self.cell.pdch_tn & 7);
        let Some(m) = &mut self.user_plane.multi else {
            return one;
        };
        m.slots = if whole { m.downlink(&self.cell) } else { one };
        m.wait = 0;
        m.slots
    }

    /// The downlink block of a further PDCH: a data block without a poll while the TBF has this timeslot and more than
    /// its last block to send, else a dummy control block.
    pub(crate) fn gprs_more_block(&mut self, fx: &mut Effects, b: &UmBlock, blk: &mut PdchBlock, data: Cs) -> bool {
        let bit = 1u8 << (b.tn & 7);
        if self.cell.pdch_mask() & bit == 0 {
            return false;
        }
        let Some(m) = &mut self.user_plane.multi else {
            return false;
        };
        let g = &mut self.gprs;
        inc(&mut g.n_dl);
        let mut what = None;
        if m.slots & bit != 0 && m.wait == 0 && g.dl.state == DlState::Data {
            let left = u32::from(g.dlq_len[0]).wrapping_sub(g.dl.off);
            let full = whole_octets(data) as u32 - 3;
            // a block that ends the TBF or empties the queue is polled, so it goes on the uplink's timeslot
            let last = left == full || (left < full && g.dlq_n == 1);
            if g.dl.nacked.count_ones() > 1 {
                g.dl_again_block(GPRS_USF_NONE, blk);
                what = Some("data, again");
            } else if g.dl.nacked == 0 && g.dlq_n != 0 && !g.dl.stalled() && !last {
                blk.cs = data;
                g.dl_data_block(GPRS_USF_NONE, data, 0, &mut blk.octets[..whole_octets(data)]);
                what = Some("data");
            }
        }
        match what {
            Some(what) => {
                inc(&mut m.n_blocks);
                vlog!(self, fx, "{}", Block("dl", b, blk.as_slice(), &what));
            }
            None => {
                let mut l2 = [0u8; BLOCK_BYTES];
                rlcmac::dummy(&mut l2, GPRS_USF_NONE);
                blk.octets[..BLOCK_BYTES].copy_from_slice(&l2);
            }
        }
        true
    }

    /// A block of the cell's one timeslot has passed: the wait for the further ones, and their assignment to a downlink
    /// TBF on one timeslot whose handset has answered on it.
    pub(crate) fn gprs_more_tick(&mut self, fx: &mut Effects) {
        let Some(m) = &mut self.user_plane.multi else {
            return;
        };
        m.wait = m.wait.saturating_sub(1);
        let slots = m.downlink(&self.cell);
        let g = &mut self.gprs;
        let answered = g.dl.v_a != 0 || g.dl.acked != 0;
        if g.dl.state != DlState::Data || m.slots == slots || !answered || g.dlq_n < 2 {
            return;
        }
        let mut l2 = [0u8; BLOCK_BYTES];
        rlcmac::pda_again(&mut l2, 0, g.dl.tfi, slots);
        if !g.ctl_push(&l2) {
            return;
        }
        inc(&mut g.n_pda);
        m.slots = slots;
        m.wait = MORE_WAIT;
        let class = m.class;
        vlog!(
            self,
            fx,
            "VNET gprs: downlink TBF {} on the timeslots {slots:#010b} (multislot class {class})",
            self.gprs.dl.tfi
        );
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;

    /// 45.002 table B.1, classes 1 to 12: Rx, Tx, Sum, Ttb, Tra.
    const TABLE: [(u8, u8, u8, u8, u8); 12] = [
        (1, 1, 2, 2, 4),
        (2, 1, 3, 2, 3),
        (2, 2, 3, 2, 3),
        (3, 1, 4, 1, 3),
        (2, 2, 4, 1, 3),
        (3, 2, 4, 1, 3),
        (3, 3, 4, 1, 3),
        (4, 1, 5, 1, 2),
        (3, 2, 5, 1, 2),
        (4, 2, 5, 1, 2),
        (4, 3, 5, 1, 2),
        (4, 4, 5, 1, 2),
    ];

    /// In every cell each class's downlink keeps to its row of the table: no more timeslots than it receives on, beside
    /// the one it sends on; time to turn round before it sends and before it receives again. With four timeslots it gets
    /// all it can take.
    #[test]
    fn every_class_keeps_to_its_row_of_the_table() {
        for pdchs in 1..=4 {
            let cell = VnetCell::default().with_pdchs(pdchs);
            for (class, &(rx, _, sum, ttb, tra)) in (1u8..).zip(&TABLE) {
                let m = Multi {
                    class,
                    ..Multi::default()
                };
                let slots = m.downlink(&cell);
                let what = format!("{pdchs} timeslots, class {class}: {slots:#010b}");
                assert_eq!(slots & !cell.pdch_mask(), 0, "{what}");
                assert_ne!(slots >> cell.pdch_tn & 1, 0, "{what}: the uplink's own");
                let n = slots.count_ones();
                assert!(n <= u32::from(rx) && n < u32::from(sum), "{what}");
                if pdchs == 4 {
                    assert_eq!(n, u32::from(rx), "{what}");
                }
                // in timeslots from the frame's start: the first it receives on, the end of the last, its sending
                let (first, end) = (slots.trailing_zeros(), 8 - slots.leading_zeros());
                let send = u32::from(cell.pdch_tn) + 3;
                assert!(send >= end + u32::from(ttb), "{what}");
                assert!(first + 8 >= send + 1 + u32::from(tra), "{what}");
            }
        }
    }

    /// The class of a radio access capability's first technology that names one, and none of a value cut short.
    #[test]
    fn the_class_is_read_from_the_radio_access_capability() {
        // the 7610's and the 6600's (\[C:run\]) and the one of `tests/pdch_cs.rs`
        for v in [
            &[0x14, 0xF7, 0x82, 0x30, 0xCC, 0x02, 0x26, 0x3C, 0xA0, 0x40][..],
            &[0x13, 0xD7, 0x82, 0x33, 0x4C, 0x4C, 0x49, 0x40],
            &[0x15, 0xF3, 0x82, 0x33, 0x4C, 0x22, 0x32, 0x26, 0x44, 0xA1, 0x90],
        ] {
            assert_eq!(class_of(v), Some(6), "{v:02X?}");
            assert_eq!(class_of(&v[..3]), None);
        }
        assert_eq!(class_of(&[]), None);
    }
}
