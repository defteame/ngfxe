// SPDX-License-Identifier: MPL-2.0

//! The SGSN's session management (3GPP TS 24.008 §6.1.3, §9.5) and the GGSN's side of a PDP context (29.061 §11),
//! written from the specifications. A handset activates, modifies and deactivates PDP contexts on LLC SAPI 1 beside
//! GMM; each active context gives its NSAPI an IPv4 address in the operator's network, the LLC SAPI its data rides on,
//! and the operator's DNS server in the protocol configuration options.
//!
//! **Answers.** ACTIVATE PDP CONTEXT REQUEST → ACCEPT at once: the SAPI asked for (3, 5, 9 or 11; any other → 3 \[S\]),
//! [`QOS`], radio priority 4 \[S\], [`pdp_address`] and the PCO the GGSN builds ([`ngfxe_gsm::sm::build_pco`]). A
//! request for an NSAPI already active in the same transaction is a repeat (the MS's T3380 ran out, the accept was
//! lost) and gets the same accept; in another transaction the old context goes (24.008 §6.1.3.1.3's collision rule,
//! the network's side \[S\]). DEACTIVATE PDP CONTEXT REQUEST → ACCEPT, the context gone (unknown transactions
//! accepted too, §6.1.3.4.1). MODIFY PDP CONTEXT REQUEST → ACCEPT, nothing changed. SM STATUS is counted; any other SM
//! message gets SM STATUS, cause 97.
//!
//! **The internet option** (`--net internet=`). The operator's network exists only with `internet=operator` or `host`.
//! With the option off (the default) every ACTIVATE PDP CONTEXT REQUEST gets ACTIVATE PDP CONTEXT REJECT, cause 33
//! "requested service option not subscribed" \[S: what a network without the subscriber's data service answers; the
//! phone's reaction not measured\], and a `NET` line says so. The radio side (two-phase access, the CCCH's downlink
//! assignment) works either way.
//!
//! The MS's requested address is ignored (a dynamic one is given), PAP/CHAP credentials are not checked, and every APN
//! reaches the same operator's network (the APN is kept and shown).

use core::net::Ipv4Addr;

use ngfxe_gsm::sm::{self as msg, ActivateRequest};
use ngfxe_gsm::{l3, llc};
use ngfxe_ipnet::{GATEWAY, NET};

use crate::{Effects, Hex, Internet, Vnet, inc, vlog, vout};

/// NSAPIs a handset can activate: 5..=15 (24.008 §10.5.6.2).
pub(crate) const NSAPI_FIRST: u8 = 5;
/// How many.
pub(crate) const NSAPIS: usize = 11;
/// The longest APN kept, as its dotted text (23.003 §9.1: up to 100 octets; the network keeps what it shows) \[S\].
pub(crate) const APN_MAX: usize = 64;

/// A context's address, `10.64.1.<NSAPI>` in the operator's network ([`ngfxe_ipnet::NET`]) \[S\]: one handset per
/// network, one address per NSAPI.
#[must_use]
pub const fn pdp_address(nsapi: u8) -> [u8; 4] {
    [NET[0], NET[1], 1, nsapi]
}

/// The negotiated QoS (24.008 §10.5.6.5, release-97 octets 3..5) \[S: an operator's best-effort context; the MS takes
/// what it is given\]: delay class 4 (best effort), reliability class 3 (unacknowledged LLC and GTP, acknowledged RLC),
/// peak throughput class 4 (8 kB/s), precedence 2 (normal), mean throughput 31 (best effort).
pub const QOS: [u8; 3] = [0x23, 0x42, 0x1F];
/// The radio priority the accept gives (24.008 §10.5.7.2: 4 the lowest) \[S\].
const RADIO_PRIORITY: u8 = 4;

/// One PDP context, as the SGSN and the GGSN keep it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pdp {
    /// Active.
    pub active: bool,
    /// The MS's transaction identifier.
    pub ti: u8,
    /// The LLC SAPI its data rides on.
    pub sapi: u8,
    /// The handset's address.
    pub addr: [u8; 4],
    /// The APN the MS asked for, as dotted text (empty: none).
    pub apn: [u8; APN_MAX],
    /// Its length.
    pub apn_len: u8,
    /// The accept last sent, for a repeated request (24.008 §9.5.2; at most [`ACCEPT_MAX`] octets).
    pub accept: [u8; ACCEPT_MAX],
    /// Its length.
    pub accept_len: u8,
}

/// The longest accept kept: the fixed part, the PDP address and a PCO of PAP, CHAP and IPCP answers (24.008 §9.5.2).
pub const ACCEPT_MAX: usize = 96;

impl Default for Pdp {
    fn default() -> Self {
        Pdp {
            active: false,
            ti: 0,
            sapi: 0,
            addr: [0; 4],
            apn: [0; APN_MAX],
            apn_len: 0,
            accept: [0; ACCEPT_MAX],
            accept_len: 0,
        }
    }
}

/// Session management state: a context per NSAPI, and counters.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Sm {
    /// By NSAPI − 5.
    pub pdp: [Pdp; NSAPIS],
    /// ACTIVATE PDP CONTEXT REQUEST messages.
    pub n_activate: u32,
    /// … repeats answered again.
    pub n_activate_again: u32,
    /// DEACTIVATE PDP CONTEXT REQUEST messages.
    pub n_deactivate: u32,
    /// MODIFY PDP CONTEXT REQUEST messages.
    pub n_modify: u32,
    /// SM STATUS messages, and messages refused.
    pub n_sm_other: u32,
}

impl Sm {
    /// The active context of an NSAPI.
    #[must_use]
    pub fn active(&self, nsapi: u8) -> Option<&Pdp> {
        let i = usize::from(nsapi.checked_sub(NSAPI_FIRST)?);
        self.pdp.get(i).filter(|p| p.active)
    }

    /// Whether a context is active.
    #[must_use]
    pub fn any_active(&self) -> bool {
        self.pdp.iter().any(|p| p.active)
    }

    /// The NSAPI of the active context with address `addr`.
    #[must_use]
    pub(crate) fn nsapi_of(&self, addr: [u8; 4]) -> Option<u8> {
        self.pdp
            .iter()
            .position(|p| p.active && p.addr == addr)
            .map(|i| i as u8 + NSAPI_FIRST)
    }
}

/// The name of an SM message type, for the trace.
fn sm_name(mt: u8) -> &'static str {
    match mt {
        msg::ACTIVATE_REQUEST => "ACTIVATE PDP CONTEXT REQUEST",
        msg::DEACTIVATE_REQUEST => "DEACTIVATE PDP CONTEXT REQUEST",
        msg::MODIFY_REQUEST_MS => "MODIFY PDP CONTEXT REQUEST",
        msg::STATUS => "SM STATUS",
        _ => "?",
    }
}

impl Vnet {
    /// An SM message from the handset (on LLC SAPI 1, 24.007 §11.2.3.1.1).
    pub(crate) fn sm(&mut self, fx: &mut Effects, m: &[u8]) {
        let Some((ti, _)) = msg::ti_of(m) else {
            inc(&mut self.user_plane.sm.n_sm_other);
            return;
        };
        let mt = m.get(1).copied().unwrap_or(0);
        vlog!(self, fx, "VNET sgsn: sm {} (0x{mt:02X}) ti={ti}", sm_name(mt));
        match mt {
            msg::ACTIVATE_REQUEST => match msg::parse_activate_request(m) {
                Some(r) => self.sm_activate(fx, &r),
                None => self.sm_status(fx, ti, msg::CAUSE_INVALID_MANDATORY),
            },
            msg::DEACTIVATE_REQUEST => {
                inc(&mut self.user_plane.sm.n_deactivate);
                for i in 0..NSAPIS {
                    let p = &mut self.user_plane.sm.pdp[i];
                    if p.active && p.ti == ti {
                        *p = Pdp::default();
                        let nsapi = i as u8 + NSAPI_FIRST;
                        self.sndcp_deactivate(nsapi);
                        vout!(self, fx, "NET  PDP context {nsapi} deactivated by the phone");
                    }
                }
                if !self.user_plane.sm.any_active() {
                    self.user_plane.ip.phone_left();
                }
                vlog!(self, fx, "VNET sgsn: -> DEACTIVATE PDP CONTEXT ACCEPT ti={ti}");
                self.send_l3(fx, llc::SAPI_GMM, &[msg::answer_octet(ti), msg::DEACTIVATE_ACCEPT]);
            }
            msg::MODIFY_REQUEST_MS => {
                inc(&mut self.user_plane.sm.n_modify);
                self.send_l3(fx, llc::SAPI_GMM, &[msg::answer_octet(ti), msg::MODIFY_ACCEPT_NET]);
            }
            msg::STATUS => inc(&mut self.user_plane.sm.n_sm_other),
            _ => self.sm_status(fx, ti, msg::CAUSE_MSG_NOT_IMPLEMENTED),
        }
    }

    /// SM STATUS with `cause` in the MS's transaction.
    fn sm_status(&mut self, fx: &mut Effects, ti: u8, cause: u8) {
        inc(&mut self.user_plane.sm.n_sm_other);
        self.send_l3(fx, llc::SAPI_GMM, &[msg::answer_octet(ti), msg::STATUS, cause]);
    }

    fn sm_activate(&mut self, fx: &mut Effects, r: &ActivateRequest<'_>) {
        inc(&mut self.user_plane.sm.n_activate);
        let Some(i) = usize::from(r.nsapi)
            .checked_sub(usize::from(NSAPI_FIRST))
            .filter(|&i| i < NSAPIS)
        else {
            // 24.008 §6.1.3.1.3: an NSAPI the MS may not use — invalid mandatory information
            self.send_l3(
                fx,
                llc::SAPI_GMM,
                &[
                    msg::answer_octet(r.ti),
                    msg::ACTIVATE_REJECT,
                    msg::CAUSE_INVALID_MANDATORY,
                ],
            );
            return;
        };
        if self.cell.internet == Internet::Off {
            vlog!(
                self,
                fx,
                "VNET sgsn: -> ACTIVATE PDP CONTEXT REJECT cause 33: the internet option is off"
            );
            vout!(
                self,
                fx,
                "NET  PDP context {} refused: the operator's internet is off (--net internet=operator turns it on)",
                r.nsapi
            );
            self.send_l3(
                fx,
                llc::SAPI_GMM,
                &[msg::answer_octet(r.ti), msg::ACTIVATE_REJECT, msg::CAUSE_NOT_SUBSCRIBED],
            );
            return;
        }
        let old = self.user_plane.sm.pdp[i];
        if old.active && old.ti == r.ti && old.accept_len != 0 {
            inc(&mut self.user_plane.sm.n_activate_again);
            vlog!(self, fx, "VNET sgsn: the same request again: the accept again");
            let a = old.accept;
            self.send_l3(fx, llc::SAPI_GMM, &a[..usize::from(old.accept_len)]);
            return;
        }
        let sapi = match r.sapi {
            3 | 5 | 9 | 11 => r.sapi,
            _ => llc::SAPI_SNDCP3,
        };
        let addr = pdp_address(r.nsapi);
        let asked = msg::parse_pco(r.pco);
        let mut pco = [0u8; 64];
        let n = if r.pco.is_empty() {
            0
        } else {
            // the DNS server the PCO names is the operator's gateway
            msg::build_pco(&asked, GATEWAY, addr, &mut pco)
        };
        // QoS in the MS's length: release-97 octets 3..5 ours, any later octets as it asked
        let mut qos = [0u8; 20];
        let ql = r.qos.len().clamp(3, qos.len());
        qos[..r.qos.len().min(ql)].copy_from_slice(&r.qos[..r.qos.len().min(ql)]);
        qos[..3].copy_from_slice(&QOS);
        let mut a = [0u8; ACCEPT_MAX];
        let al = msg::build_activate_accept(r.ti, sapi, &qos[..ql], RADIO_PRIORITY, addr, &pco[..n], &mut a);
        let mut p = Pdp {
            active: true,
            ti: r.ti,
            sapi,
            addr,
            accept: a,
            accept_len: al as u8,
            ..Pdp::default()
        };
        p.apn_len = msg::apn_text(r.apn, &mut p.apn) as u8;
        self.user_plane.sm.pdp[i] = p;
        vlog!(
            self,
            fx,
            "VNET sgsn: nsapi {} sapi {} apn \"{}\" -> ACTIVATE PDP CONTEXT ACCEPT {} dns {}",
            r.nsapi,
            sapi,
            crate::CStr(&p.apn[..usize::from(p.apn_len)]),
            Ipv4Addr::from(addr),
            Ipv4Addr::from(GATEWAY)
        );
        vlog!(self, fx, "VNET sgsn: pco asked{}", Hex(r.pco));
        vout!(
            self,
            fx,
            "NET  PDP context {} active: {}, APN \"{}\"",
            r.nsapi,
            Ipv4Addr::from(addr),
            crate::CStr(&p.apn[..usize::from(p.apn_len)])
        );
        if al != 0 {
            self.send_l3(fx, llc::SAPI_GMM, &a[..al]);
        }
        self.sndcp_activate(r.nsapi, sapi);
    }

    /// An L3 message on SAPI 1: GMM or SM by its protocol discriminator.
    pub(crate) fn sapi1(&mut self, fx: &mut Effects, m: &[u8]) {
        if m.first().is_some_and(|&b| b & 0x0F == l3::PD_SM) {
            self.sm(fx, m);
        } else {
            self.gmm(fx, m);
        }
    }
}
