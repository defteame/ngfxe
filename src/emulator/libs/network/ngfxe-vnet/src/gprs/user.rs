// SPDX-License-Identifier: MPL-2.0

//! A GPRS cell's user plane: everything above the SGSN's GMM, down to the operator's IP network ([`ngfxe_ipnet`]).
//!
//! **State.** Saved in its own section `net.ip` ([`SECTION`], version [`STATE_VERSION`]), registered only with a GPRS
//! cell, so other machines' snapshots have none. A load checks every count and enum against its bound.

mod state;

use crate::gprs::dlassign::DlAssign;
use crate::gprs::sm::Sm;
use crate::gprs::sndcp::Sndcp;

pub use state::{SECTION, STATE_VERSION};

/// The user plane's state.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct UserPlane {
    /// Session management: the PDP contexts.
    pub sm: Sm,
    /// SNDCP: an entity per NSAPI, the downlink queue.
    pub sndcp: Sndcp,
    /// The downlink TBF's assignment on the CCCH.
    pub dl: DlAssign,
    /// The operator's IP network.
    pub ip: ngfxe_ipnet::Network,
    /// Packets the GGSN took from the handsets.
    pub n_ul: u32,
    /// … dropped: not from the context's address.
    pub n_spoofed: u32,
    /// Packets the GGSN gave the handsets.
    pub n_dl: u32,
    /// … dropped: no context has the destination address.
    pub n_no_context: u32,
    /// Single blocks assigned (two-phase access).
    pub n_single_block: u32,
    /// A PACKET UPLINK ASSIGNMENT waits: downlink blocks to go (0: none) …
    pub pua_wait: u8,
    /// … for the MS of this TLLI.
    pub pua_tlli: u32,
    /// The uplink TBF's contention resolution is complete for the MS: a PACKET UPLINK ACK/NACK with its TLLI is sent,
    /// or none is needed (assigned by the TLLI, §7.1.3.3, or on a downlink TBF's PACCH). Until then no downlink TBF is
    /// assigned on its PACCH (§7.1.2.3a).
    pub ul_resolved: bool,
    /// Downlink blocks until the PACKET UPLINK ASSIGNMENT answering a PACKET DOWNLINK ACK/NACK's channel request (0:
    /// none; set to the BSC's reaction time, `gprs::twophase::PUA_AFTER_BLOCKS`).
    pub chreq_wait: u8,
    /// The downlink on more than one timeslot, on a cell with more than one PDCH; none on another, whose saved state
    /// has nothing of it.
    pub multi: Option<super::multislot::Multi>,
}

impl UserPlane {
    /// A user plane for a network named `name` on a machine clocked at `hz`, its IP network offering `services`.
    #[must_use]
    pub fn new(hz: u64, name: &[u8], services: ngfxe_ipnet::Services) -> UserPlane {
        UserPlane {
            sm: Sm::default(),
            sndcp: Sndcp::default(),
            dl: DlAssign::default(),
            ip: ngfxe_ipnet::Network::new(hz, name, services),
            n_ul: 0,
            n_spoofed: 0,
            n_dl: 0,
            n_no_context: 0,
            n_single_block: 0,
            pua_wait: 0,
            pua_tlli: 0,
            ul_resolved: false,
            chreq_wait: 0,
            multi: None,
        }
    }
}

impl crate::Vnet {
    /// The report's user-plane lines (a GPRS cell's).
    pub(crate) fn user_report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let u = &self.user_plane;
        let s = &u.sm;
        write!(
            f,
            "vnet: sm activate={} (again {}) deactivate={} modify={} other={}  contexts",
            s.n_activate, s.n_activate_again, s.n_deactivate, s.n_modify, s.n_sm_other
        )?;
        let mut any = false;
        for (i, p) in s.pdp.iter().enumerate().filter(|(_, p)| p.active) {
            any = true;
            write!(
                f,
                " nsapi {} sapi {} {} apn \"{}\"",
                i + usize::from(crate::gprs::sm::NSAPI_FIRST),
                p.sapi,
                core::net::Ipv4Addr::from(p.addr),
                crate::CStr(&p.apn[..usize::from(p.apn_len)])
            )?;
        }
        writeln!(f, "{}", if any { "" } else { " none" })?;
        let d = &u.sndcp;
        writeln!(
            f,
            "vnet: sndcp ul pdus={} (bad {}) npdus={}  dl npdus={} pdus={} (queued {}, dropped {})  ggsn ul={} (spoofed {}) dl={} (no context {})  ccch assignments={} single blocks={} unanswered={}",
            d.n_ul_pdu,
            d.n_ul_bad,
            d.n_ul_npdu,
            d.n_dl_npdu,
            d.n_dl_pdu,
            d.queue.len(),
            d.n_dl_drop,
            u.n_ul,
            u.n_spoofed,
            u.n_dl,
            u.n_no_context,
            u.dl.n_ia,
            u.n_single_block,
            u.dl.n_unanswered
        )?;
        u.ip.report(f)?;
        // the relay's line, only when it is on
        match u.ip.relay() {
            Some(r) => r.report(f),
            None => Ok(()),
        }
    }
}
