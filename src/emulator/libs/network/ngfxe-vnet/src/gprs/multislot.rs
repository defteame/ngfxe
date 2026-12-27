// SPDX-License-Identifier: MPL-2.0

//! A downlink TBF on more than one timeslot (3GPP TS 44.060 §5.2.4, §8.1; 45.002 annex B), on a cell with more than one
//! PDCH.
//!
//! The handset names its multislot class in the ATTACH REQUEST's MS radio access capability (24.008 §10.5.5.12a). The
//! network gives its downlink as many of the cell's timeslots as the class receives on beside one it sends on
//! (`Multi::downlink`). The uplink, the control blocks and every poll stay on the cell's one timeslot
//! [`VnetCell::pdch_tn`]; the others carry data blocks alone, their USF naming nobody.
//!
//! **When.** A handset works through every block of the timeslots it has, the empty ones too, so a downlink has the
//! uplink's alone while little waits. It gets the others once what waits for the handset (`Vnet::dl_backlog`) is more
//! than `MORE_BLOCKS` on that one timeslot: with its assignment on an uplink TBF's PACCH, or by another assignment on
//! its own PACCH once the handset has answered on it (the CCCH's IMMEDIATE ASSIGNMENT names one timeslot). When nothing
//! has waited for `DRY_MS`, or at once when a file is all there (`FILE`), another assignment takes them back. Neither
//! goes out while the network waits for a polled answer: a handset that changes its timeslots may leave it out. None is
//! taken from a handset that sends or has asked to. After a file the handset is told twice (`BACK_AGAIN`).

use ngfxe_gsm::{rlcmac, tdma};
use ngfxe_um::{BLOCK_BYTES, Cs, PdchBlock, UmBlock};

use super::{Block, DlState, GPRS_RRBP0_FRAMES, GPRS_USF_NONE, Poll, whole_octets};
use crate::{Effects, Vnet, VnetCell, inc, vlog};

/// \[S\] Downlink blocks of the cell's one timeslot from the assignment of more to their first data block: the MS's
/// reaction time (45.010 §6.11.1) with margin.
const MORE_WAIT: u8 = 8;

/// \[S\] What is left of [`MORE_WAIT`] when a handset is told a second time that it has one timeslot again, six blocks
/// after the first, where a file was all there: the 6230 now and then hears nothing for three blocks, and a handset that
/// missed it works through all its timeslots until the delayed release ends \[C:run\].
const BACK_AGAIN: u8 = MORE_WAIT - 5;

/// \[S\] The downlink blocks of one timeslot past which what waits for the handset is given the others: a
/// good two seconds' worth, 5,500 octets in CS-4, so a page of 5 KB with its headers stays on one.
const MORE_BLOCKS: usize = 110;

/// \[S\] How long a downlink TBF has had nothing to send when its further timeslots are taken back: longer than a
/// handset leaves between two segments' acknowledgements, a quarter of the delayed release.
const DRY_MS: u64 = 500;

/// \[S\] The octets past which what one connection brought was a file, not a page or its pictures. Once it is all there
/// and no connection brings more, the further timeslots are taken back without a wait: a handset asks for the rest of a
/// page, but a file it stores, and has the most to do just then.
const FILE: u32 = 30_000;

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

    /// The octets that wait for the handset: the rest of the frames for the RLC, the N-PDUs behind them, and what the
    /// operator's network keeps until the handset has acknowledged what is under way.
    fn dl_backlog(&self) -> usize {
        let (g, s) = (&self.gprs, &self.user_plane.sndcp);
        let frames: usize = g.dlq_len[..g.dlq_n as usize].iter().map(|&n| usize::from(n)).sum();
        let packets: usize = s.queue.iter().map(|q| q.1.len()).sum();
        frames.saturating_sub(g.dl.off as usize)
            + packets.saturating_sub(s.head_off as usize)
            + self.user_plane.ip.unsent()
    }

    /// Whether so much waits for the handset that its downlink gets the further timeslots.
    pub(crate) fn dl_waits_long(&self) -> bool {
        self.dl_backlog() > MORE_BLOCKS * (whole_octets(self.pdch_cs) - 3)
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

    /// The block of the cell's one timeslot in frame `frame`: the wait for the further ones, their assignment to a
    /// downlink TBF on one timeslot whose handset has answered on it, and their taking back.
    pub(crate) fn gprs_more_tick(&mut self, fx: &mut Effects, frame: u32) {
        let Some(mut m) = self.user_plane.multi else {
            return;
        };
        let one = 1 << (self.cell.pdch_tn & 7);
        let brought = self.user_plane.ip.tcp.all_brought(FILE);
        let again = brought && m.slots == one && m.wait == BACK_AGAIN;
        if !again {
            m.wait = m.wait.saturating_sub(1);
            self.user_plane.multi = Some(m);
        }
        let (g, u) = (&self.gprs, &self.user_plane);
        let more = g.dlq_n != 0 && self.dl_waits_long();
        let slots = if more {
            m.downlink(&self.cell)
        } else {
            let idle_at = u.dl.idle_at;
            let file = brought && self.dl_backlog() == 0;
            let least = if file { 0 } else { self.ms_ticks(DRY_MS) };
            let dry = g.dlq_n == 0 && idle_at != 0 && self.now >= idle_at.saturating_add(least);
            let sends = g.ul.active || u.chreq_wait != 0 || u.pua_wait != 0 || g.ctl_n != 0;
            if !dry || sends {
                return;
            }
            one
        };
        let answered = g.dl.v_a != 0 || g.dl.acked != 0;
        let polled = g.poll != Poll::None && tdma::fn_sub(g.poll_fn, frame) <= GPRS_RRBP0_FRAMES as u32;
        if g.dl.state != DlState::Data || (m.slots == slots && !again) || !answered || polled {
            return;
        }
        let g = &mut self.gprs;
        let mut l2 = [0u8; BLOCK_BYTES];
        rlcmac::pda_again(&mut l2, 0, g.dl.tfi, slots);
        if !g.ctl_push(&l2) {
            return;
        }
        inc(&mut g.n_pda);
        if !more && !again {
            g.dl.wait = 0; // the delayed release's next poll, after the handset's reaction time
        }
        let class = m.class;
        m.wait = if again && !more { 0 } else { MORE_WAIT };
        m.slots = slots;
        self.user_plane.multi = Some(m);
        vlog!(
            self,
            fx,
            "VNET gprs: downlink TBF {} on the timeslots {slots:#010b} (multislot class {class})",
            self.gprs.dl.tfi
        );
        if more {
            // a connection has more under way on more timeslots, without waiting for the next acknowledgement
            let now = self.now;
            self.ip_out().poll(now);
            self.ggsn_dl(fx);
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::{format, vec};

    use ngfxe_ipnet::tcp::State;

    use super::*;
    use crate::NetConfig;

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

    /// What waits for the handset counts wherever it waits: in the RLC's frames, in the packets behind them, unsent on
    /// a connection. 110 blocks of one timeslot are not long yet, in any scheme.
    #[test]
    fn what_waits_counts_wherever_it_waits() {
        let cell = VnetCell {
            gprs: true,
            ..VnetCell::default()
        };
        let mut net = Vnet::new(&NetConfig::new(cell.with_pdchs(4), 26_000_000));
        assert_eq!((net.dl_backlog(), net.dl_waits_long()), (0, false));
        (net.gprs.dlq_len[0], net.gprs.dlq_n, net.gprs.dl.off) = (1_000, 1, 400);
        net.user_plane.sndcp.queue.push_back((5, vec![0; 1_000]));
        net.user_plane.sndcp.head_off = 100;
        net.user_plane.ip.tcp.conns[0].send.resize(700, 0);
        assert_eq!((net.dl_backlog(), net.dl_waits_long()), (600 + 900 + 700, false));
        net.user_plane.ip.tcp.conns[0].send.push(0);
        assert!(net.dl_waits_long());
        net.pdch_cs = Cs::Cs4;
        assert!(!net.dl_waits_long());
        net.user_plane.ip.tcp.conns[0].send.resize(4_001, 0);
        assert_eq!((net.dl_backlog(), net.dl_waits_long()), (5_501, true));
    }

    /// A downlink that has run dry gives its further timeslots back, but not while a polled answer is to come, nor from a
    /// handset that sends or has asked to.
    #[test]
    fn no_timeslot_is_taken_in_the_middle_of_an_exchange() {
        const FRAME: u32 = 100;
        let taken = |hold: fn(&mut Vnet)| {
            let cell = VnetCell {
                gprs: true,
                ..VnetCell::default()
            };
            let mut net = Vnet::new(&NetConfig::new(cell.with_pdchs(4), 26_000_000));
            net.user_plane.multi = Some(Multi {
                class: 10,
                slots: 0b0111_1000,
                ..Multi::default()
            });
            (net.gprs.dl.state, net.gprs.dl.v_a, net.gprs.dl.wait) = (DlState::Data, 1, 5);
            net.user_plane.dl.idle_at = 1;
            net.now = 1 + net.ms_ticks(DRY_MS);
            hold(&mut net);
            net.gprs_more_tick(&mut Effects::default(), FRAME);
            let slots = net.user_plane.multi.unwrap().slots;
            let blocks = (net.gprs.ctl_n, net.gprs.dl.wait);
            assert!(slots == 0b0111_1000 || blocks == (1, 0), "{slots:#010b}, {blocks:?}");
            slots == 0b0010_0000
        };
        assert!(taken(|_| {}));
        assert!(taken(|n| (n.gprs.poll, n.gprs.poll_fn) = (Poll::DlAck, FRAME - 1)));
        assert!(!taken(|n| (n.gprs.poll, n.gprs.poll_fn) = (Poll::DlAck, FRAME)));
        assert!(!taken(|n| (n.gprs.poll, n.gprs.poll_fn) = (Poll::DlAck, FRAME + 13)));
        assert!(!taken(|n| n.gprs.ul.active = true));
        assert!(!taken(|n| n.user_plane.chreq_wait = 1));
        assert!(!taken(|n| n.user_plane.pua_wait = 1));
        assert!(!taken(|n| n.gprs.ctl_n = 1));
        assert!(!taken(|n| n.now -= 1));
    }

    /// A file's last octet gives the further timeslots back at once. A page's or a picture's doesn't, nor a file's while
    /// another connection may bring more or a packet waits.
    #[test]
    fn a_file_gives_the_timeslots_back_at_once() {
        let taken = |brought: u32, more: fn(&mut Vnet)| {
            let cell = VnetCell {
                gprs: true,
                ..VnetCell::default()
            };
            let mut net = Vnet::new(&NetConfig::new(cell.with_pdchs(4), 26_000_000));
            net.user_plane.multi = Some(Multi {
                class: 10,
                slots: 0b0111_1000,
                ..Multi::default()
            });
            (net.gprs.dl.state, net.gprs.dl.v_a) = (DlState::Data, 1);
            (net.user_plane.dl.idle_at, net.now) = (1, 1);
            let c = &mut net.user_plane.ip.tcp.conns[0];
            (c.state, c.snd_nxt) = (State::FinWait2, brought);
            more(&mut net);
            net.gprs_more_tick(&mut Effects::default(), 100);
            net.user_plane.multi.unwrap().slots == 0b0010_0000
        };
        assert!(taken(FILE + 1, |_| {}));
        assert!(taken(FILE + 1, |n| n.user_plane.ip.tcp.conns[0].state = State::TimeWait));
        assert!(!taken(FILE, |_| {}));
        assert!(!taken(FILE + 1, |n| n.user_plane.ip.tcp.conns[1].state = State::Established));
        assert!(!taken(FILE + 1, |n| n.user_plane.sndcp.queue = [(5, vec![0; 40])].into()));
        assert!(!taken(FILE + 1, |n| n.user_plane.dl.idle_at = 0));
    }

    /// A handset is told twice that a file's timeslots are gone, the second time once it sends nothing and nothing waits
    /// for it; after a page once.
    #[test]
    fn after_a_file_the_handset_is_told_twice() {
        let told = |brought: u32, busy: u32| {
            let cell = VnetCell {
                gprs: true,
                ..VnetCell::default()
            };
            let mut net = Vnet::new(&NetConfig::new(cell.with_pdchs(4), 26_000_000));
            net.user_plane.multi = Some(Multi {
                class: 10,
                slots: 0b0111_1000,
                ..Multi::default()
            });
            (net.gprs.dl.state, net.gprs.dl.v_a) = (DlState::Data, 1);
            (net.user_plane.dl.idle_at, net.now) = (1, 1 + net.ms_ticks(DRY_MS));
            let c = &mut net.user_plane.ip.tcp.conns[0];
            (c.state, c.snd_nxt) = (State::FinWait2, brought);
            let tick = |block: u32| {
                net.gprs.ul.active = (1..=busy).contains(&block);
                net.user_plane.sndcp.queue = net.gprs.ul.active.then(|| (5, vec![0; 40])).into_iter().collect();
                net.gprs_more_tick(&mut Effects::default(), 100);
                core::mem::take(&mut net.gprs.ctl_n) != 0
            };
            (0..40)
                .map(tick)
                .enumerate()
                .filter_map(|(k, said)| said.then_some(k))
                .collect::<vec::Vec<_>>()
        };
        assert_eq!(told(FILE + 1, 0), [0, 6]);
        assert_eq!(told(FILE + 1, 9), [0, 10]);
        assert_eq!(told(FILE, 0), [0]);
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
