// SPDX-License-Identifier: MPL-2.0

//! The SGSN's SNDCP (3GPP TS 44.065) in unacknowledged mode, the only mode the handsets use (\[C\]: every PDU they send
//! is an uncompressed SN-UNITDATA PDU on the context's SAPI, with no SNDCP XID before it), so this side proposes and
//! compresses nothing.
//!
//! **Uplink.** Per NSAPI, §6.7.1.2's receive states and §6.7.3's segment numbers in order. The network's LLC loses
//! nothing, so a segment out of order is a repeat or a gap and the N-PDU is discarded (§6.7.4). A whole N-PDU goes to
//! the GGSN. An SN-PDU for an NSAPI with no active context is ignored (§7.2), as is compression the network did not
//! agree to.
//!
//! **Downlink** (§6.9.2). The GGSN's N-PDUs wait in one queue, in order; each gets the NSAPI's Send N-PDU number
//! (modulo 4096) and is cut into SN-UNITDATA PDUs of at most N201-U octets, each one LLC UI frame on the context's
//! SAPI. Before every downlink block the frames refill the RLC's four-frame queue as it has room (`Vnet::sndcp_pump`);
//! this queue in front of it is the flow control the GGSN's bursts need.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use ngfxe_gsm::sndcp::{self as pdu, UnitHeader};

use crate::gprs::DLQ;
use crate::gprs::sm::{NSAPI_FIRST, NSAPIS};
use crate::{Effects, Vnet, inc, vlog};

/// N201-U, the LLC information field's largest size on user-data SAPIs 3, 5, 9 and 11 (44.064 table 9's default; no
/// XID changes it).
pub(crate) const N201_U: usize = 500;
/// The largest N-PDU (an IPv4 packet) this side reassembles or sends \[S\]: the IP MTU the handsets use.
pub(crate) const NPDU_MAX: usize = 1520;
/// N-PDUs waiting for the RLC at most \[S\]; past it the GGSN's packet is dropped and counted.
pub(crate) const QUEUE_MAX: usize = 64;

/// §6.7.1.2's receive states.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[repr(u8)]
pub enum Rx {
    /// Receive First Segment.
    #[default]
    First = 0,
    /// Receive Subsequent Segment.
    Subsequent = 1,
    /// Discard.
    Discard = 2,
}

impl Rx {
    /// The state a saved value names.
    #[must_use]
    pub const fn from_u8(v: u8) -> Option<Rx> {
        match v {
            0 => Some(Rx::First),
            1 => Some(Rx::Subsequent),
            2 => Some(Rx::Discard),
            _ => None,
        }
    }
}

/// One NSAPI's entity.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Entity {
    /// Its PDP context is active.
    pub active: bool,
    /// The context's SAPI.
    pub sapi: u8,
    /// The Send N-PDU number (unacknowledged).
    pub send_npdu: u16,
    /// The receive state.
    pub rx: Rx,
    /// The N-PDU being reassembled: its number …
    pub rx_npdu: u16,
    /// … the segment expected next …
    pub rx_seg: u8,
    /// … and its octets so far.
    pub rx_buf: Vec<u8>,
}

/// SNDCP's state: the entities, the downlink queue and the segment of its head being cut.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Sndcp {
    /// By NSAPI − 5.
    pub ent: [Entity; NSAPIS],
    /// N-PDUs for the handset, oldest first: the NSAPI and the packet.
    pub queue: VecDeque<(u8, Vec<u8>)>,
    /// Octets of the head N-PDU already sent in segments.
    pub head_off: u32,
    /// Its N-PDU number (valid once `head_off` > 0).
    pub head_npdu: u16,
    /// Its next segment number (valid once `head_off` > 0).
    pub head_seg: u8,
    /// SN-PDUs received.
    pub n_ul_pdu: u32,
    /// … ignored (no context, compression, acknowledged mode) or discarded.
    pub n_ul_bad: u32,
    /// N-PDUs reassembled for the GGSN.
    pub n_ul_npdu: u32,
    /// N-PDUs sent.
    pub n_dl_npdu: u32,
    /// SN-PDUs sent.
    pub n_dl_pdu: u32,
    /// N-PDUs dropped: the queue was full, or no context.
    pub n_dl_drop: u32,
}

impl Sndcp {
    fn ent(&mut self, nsapi: u8) -> Option<&mut Entity> {
        let i = usize::from(nsapi.checked_sub(NSAPI_FIRST)?);
        self.ent.get_mut(i)
    }
}

impl Vnet {
    /// A PDP context became active on `nsapi` with LLC SAPI `sapi` (SNSM-ACTIVATE.indication): the entity starts
    /// afresh (§6.9.2: the Send N-PDU number 0; §6.7.1.2: Receive First Segment).
    pub(crate) fn sndcp_activate(&mut self, nsapi: u8, sapi: u8) {
        if let Some(e) = self.user_plane.sndcp.ent(nsapi) {
            *e = Entity {
                active: true,
                sapi,
                ..Entity::default()
            };
        }
    }

    /// The context on `nsapi` is deactivated (SNSM-DEACTIVATE.indication): its entity stops and its queued N-PDUs are
    /// dropped.
    pub(crate) fn sndcp_deactivate(&mut self, nsapi: u8) {
        if let Some(e) = self.user_plane.sndcp.ent(nsapi) {
            *e = Entity::default();
        }
        let s = &mut self.user_plane.sndcp;
        let head_is = s.queue.front().is_some_and(|q| q.0 == nsapi);
        if head_is {
            s.head_off = 0;
        }
        s.queue.retain(|q| q.0 != nsapi);
    }

    /// An LLC UI frame's information field on a user-data SAPI (LL-UNITDATA.indication).
    pub(crate) fn sndcp_ul(&mut self, fx: &mut Effects, sapi: u8, info: &[u8]) {
        inc(&mut self.user_plane.sndcp.n_ul_pdu);
        let Some(h) = pdu::parse_unitdata(info) else {
            inc(&mut self.user_plane.sndcp.n_ul_bad);
            vlog!(self, fx, "VNET sndcp: sapi {sapi}: not an SN-UNITDATA PDU");
            return;
        };
        let i = usize::from(h.nsapi.wrapping_sub(NSAPI_FIRST));
        if self
            .user_plane
            .sndcp
            .ent
            .get(i)
            .is_none_or(|e| !e.active || e.sapi != sapi)
        {
            inc(&mut self.user_plane.sndcp.n_ul_bad);
            vlog!(self, fx, "VNET sndcp: nsapi {} on sapi {sapi}: no context", h.nsapi);
            return;
        }
        let data = &info[h.data_at..];
        let e = &mut self.user_plane.sndcp.ent[i];
        let ok = match (e.rx, h.first) {
            // a first segment; in Receive Subsequent Segment the unfinished N-PDU is dropped (§6.7.1.1's case of the
            // same N-PDU's first segment again needs a repeat, which this lossless LLC never makes)
            (Rx::First | Rx::Subsequent, true) => {
                let fresh = h.dcomp == 0 && h.pcomp == 0 && h.segment == 0;
                if fresh {
                    e.rx_buf.clear();
                    e.rx_npdu = h.npdu;
                    e.rx_seg = 0;
                }
                fresh
            }
            (Rx::Subsequent, false) => h.npdu == e.rx_npdu && h.segment == e.rx_seg,
            (Rx::First, false) | (Rx::Discard, _) => false,
        };
        let mut done = false;
        let bad = if ok && e.rx_buf.len() + data.len() <= NPDU_MAX {
            e.rx_buf.extend_from_slice(data);
            e.rx_seg = (e.rx_seg + 1) & 0x0F;
            e.rx = if h.more { Rx::Subsequent } else { Rx::First };
            done = !h.more;
            false
        } else {
            // §6.7.4: discarded; its last segment (M = 0) returns to Receive First Segment
            e.rx_buf.clear();
            e.rx = if h.more { Rx::Discard } else { Rx::First };
            true
        };
        if bad {
            inc(&mut self.user_plane.sndcp.n_ul_bad);
        }
        if done {
            let npdu = core::mem::take(&mut self.user_plane.sndcp.ent[i].rx_buf);
            inc(&mut self.user_plane.sndcp.n_ul_npdu);
            self.ggsn_ul(fx, h.nsapi, &npdu);
        }
    }

    /// An N-PDU from the GGSN for `nsapi` (SN-UNITDATA.request): queued for the RLC.
    pub(crate) fn sndcp_dl(&mut self, nsapi: u8, npdu: Vec<u8>) {
        let s = &mut self.user_plane.sndcp;
        let ok = s.ent(nsapi).is_some_and(|e| e.active);
        if !ok || npdu.is_empty() || npdu.len() > NPDU_MAX || s.queue.len() >= QUEUE_MAX {
            inc(&mut s.n_dl_drop);
            return;
        }
        s.queue.push_back((nsapi, npdu));
    }

    /// Moves SN-PDUs into the RLC's queue while it has room: the head N-PDU segment by segment.
    pub(crate) fn sndcp_pump(&mut self, fx: &mut Effects) {
        while (self.gprs.dlq_n as usize) < DLQ {
            let s = &mut self.user_plane.sndcp;
            let Some(nsapi) = s.queue.front().map(|q| q.0) else {
                return;
            };
            let Some(sapi) = s.ent(nsapi).filter(|e| e.active).map(|e| e.sapi) else {
                s.queue.pop_front();
                s.head_off = 0;
                continue;
            };
            let first = s.head_off == 0;
            if first {
                let i = usize::from(nsapi - NSAPI_FIRST);
                let n = s.ent[i].send_npdu;
                s.ent[i].send_npdu = (n + 1) & 0x0FFF;
                s.head_npdu = n;
                s.head_seg = 0;
            }
            let npdu = &s.queue.front().expect("checked above").1;
            let at = s.head_off as usize;
            let room = N201_U - if first { 4 } else { 3 };
            let len = (npdu.len() - at).min(room);
            let more = at + len < npdu.len();
            let h = UnitHeader {
                first,
                more,
                nsapi,
                segment: s.head_seg,
                npdu: s.head_npdu,
                ..UnitHeader::default()
            };
            let mut f = [0u8; N201_U];
            let hl = pdu::write_unitdata(&h, &mut f);
            f[hl..hl + len].copy_from_slice(&npdu[at..at + len]);
            s.head_seg = (s.head_seg + 1) & 0x0F;
            inc(&mut s.n_dl_pdu);
            if more {
                s.head_off += len as u32;
            } else {
                s.head_off = 0;
                s.queue.pop_front();
                inc(&mut s.n_dl_npdu);
            }
            if !self.llc_send(fx, sapi, &f[..hl + len]) {
                return;
            }
        }
    }
}
