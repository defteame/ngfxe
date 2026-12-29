// SPDX-License-Identifier: MPL-2.0

//! The SGSN: the handset's LLC frames through the BSS, and GPRS mobility management (3GPP TS 24.008 §4.7, §9.4).
//!
//! **LLC.** Unacknowledged operation (44.064 §6.3.5, UI frames), unciphered. The SGSN's N(U) counts up per SAPI and
//! never back: a handset that drops its receive state when its TLLI changes reads any N(U) as new, one that keeps it
//! reads a repeated N(U) as a duplicate (44.064 §8.8.2).
//!
//! **GMM.** ATTACH REQUEST gets ATTACH ACCEPT at once (GPRS only attached, as the cell is network mode II; the cell's
//! routing area; the READY timer the handset asked for; a P-TMSI), and ATTACH COMPLETE registers the handset, with no
//! authentication or identity procedure. DETACH REQUEST gets DETACH ACCEPT unless the handset is switching off;
//! ROUTING AREA UPDATE REQUEST gets ROUTING AREA UPDATE ACCEPT with no new P-TMSI.
//!
//! **Text messages.** The cell carries them on dedicated channels alone. A handset that tries GPRS first is told so at
//! once (24.011 §6.3.1), and sends the message there.

use ngfxe_gsm::ie;
use ngfxe_gsm::l3::{PD_GMM, PD_SMS, gmm};
use ngfxe_gsm::llc;
use ngfxe_gsm::sms::{CP_ACK, CP_DATA, RP_ACK_NET, RP_CAUSE_NOT_IMPLEMENTED, RP_DATA_MS, RP_ERROR_NET, RP_SMMA_MS};

use crate::bss::u32_enum;
use crate::msc::cp_header;
use crate::{Effects, Hex, Vnet, inc, vlog};

/// The P-TMSI the SGSN allocates **\[S\]**; the handset's local TLLI follows from it (23.003 §2.6: 11, then its low 30
/// bits).
pub const PTMSI: u32 = 0xC000_0001;
/// SAPIs the SGSN counts N(U) for.
const SAPIS: usize = 16;
/// Longest L3 message in one UI frame: room for the PDP context accept with its protocol configuration options (24.008
/// §9.5.2).
const L3_MAX: usize = 128;

/// The periodic routing area update timer the SGSN gives, a GPRS timer (24.008 §10.5.7.3): unit 010 (decihours),
/// value 9 — 54 minutes **\[S\]**.
const GMM_T3312: u8 = 0x49;

u32_enum! {
    /// GMM's state for the subscriber.
    GmmState {
        /// Not attached.
        Detached = 0,
        /// ATTACH ACCEPT sent, ATTACH COMPLETE owed.
        Accepted = 1,
        /// Attached.
        Attached = 2,
    }
}

/// The SGSN.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Sgsn {
    /// GMM's state.
    pub gmm: GmmState,
    /// The attached subscriber, `""` if unknown (a fixed NUL-terminated buffer).
    pub imsi: [u8; 16],
    /// The allocated P-TMSI (0: none).
    pub ptmsi: u32,
    /// The TLLI the handset last sent with.
    pub tlli: u32,
    /// The next N(U) to send, per SAPI.
    pub vu: [u16; SAPIS],
    /// LLC frames received.
    pub n_llc_ul: u32,
    /// … that were not unciphered UI frames with a good FCS.
    pub n_llc_bad: u32,
    /// LLC frames sent.
    pub n_llc_dl: u32,
    /// Attaches.
    pub n_attach: u32,
    /// ATTACH COMPLETE messages.
    pub n_attach_complete: u32,
    /// Detaches.
    pub n_detach: u32,
    /// Routing area updates.
    pub n_rau: u32,
    /// Other GMM messages, and messages that are not GMM.
    pub n_gmm_other: u32,
}

fn gmm_name(mt: u8) -> &'static str {
    match mt {
        gmm::ATTACH_REQUEST => "ATTACH REQUEST",
        gmm::ATTACH_COMPLETE => "ATTACH COMPLETE",
        gmm::DETACH_REQUEST => "DETACH REQUEST",
        gmm::RAU_REQUEST => "ROUTING AREA UPDATE REQUEST",
        gmm::STATUS => "GMM STATUS",
        _ => "?",
    }
}

/// The first value octet of optional IE `iei` among the IEs from `k`. Type 1 and 2 IEs (IEI bit 8 set) are one octet,
/// the READY timer and the P-TMSI signature TV, the rest TLV.
fn find_tv(p: &[u8], mut k: usize, iei: u8) -> Option<u8> {
    let len = p.len();
    while k < len {
        let t = p[k];
        if t & 0x80 != 0 {
            k += 1;
            continue;
        }
        if t == gmm::IEI_READY_TIMER || t == gmm::IEI_PTMSI_SIGNATURE {
            let w = if t == gmm::IEI_READY_TIMER { 2 } else { 4 };
            if k + w > len {
                return None;
            }
            if t == iei {
                return Some(p[k + 1]);
            }
            k += w;
            continue;
        }
        if k + 2 > len {
            return None;
        }
        k += 2 + usize::from(p[k + 1]);
    }
    None
}

impl Vnet {
    /// An L3 message to the handset on SAPI `sapi`, as a UI frame to the BSS.
    pub(crate) fn send_l3(&mut self, fx: &mut Effects, sapi: u8, m: &[u8]) {
        if m.len() > L3_MAX {
            return;
        }
        let _ = self.llc_send(fx, sapi, m);
    }

    /// An information field of up to N201-U octets (SNDCP's) to the handset on SAPI `sapi`, as a UI frame to the BSS:
    /// false if the RLC's queue refused it.
    pub(crate) fn llc_send(&mut self, fx: &mut Effects, sapi: u8, m: &[u8]) -> bool {
        let mut f = [0u8; 3 + crate::gprs::sndcp::N201_U + 3];
        if m.len() > crate::gprs::sndcp::N201_U {
            return false;
        }
        let g = &mut self.gprs.sgsn;
        let s = usize::from(sapi & 15);
        let nu = g.vu[s];
        g.vu[s] = nu.wrapping_add(1) & 0x1FF;
        let fl = llc::ui(&mut f, sapi, nu, m) as usize;
        inc(&mut g.n_llc_dl);
        let tlli = g.tlli;
        vlog!(
            self,
            fx,
            "VNET sgsn: dl sapi={sapi} N(U)={nu} tlli={tlli:08X}:{}",
            Hex(&f[..fl])
        );
        self.gprs_llc_dl(fx, &f[..fl])
    }

    /// The routing area identification (24.008 §10.5.5.15): the LAI and the RAC.
    fn rai(&self, o: &mut [u8]) {
        let c = &self.cell;
        ie::lai(c.mcc, c.mnc, c.mnc3, c.lac, &mut o[..5]);
        o[5] = c.rac;
    }

    /// ATTACH REQUEST (24.008 §9.4.1): `[PD][MT][MS network capability LV][attach type | CKSN][DRX parameter 2]
    /// [P-TMSI or IMSI LV][old RAI 6][MS radio access capability LV]` and optional IEs.
    fn attach_request(&mut self, fx: &mut Effects, m: &[u8]) {
        let len = m.len();
        let mut k = 2usize;
        if k >= len {
            return;
        }
        k += 1 + usize::from(m[k]); // MS network capability
        k += 1 + 2; // attach type, DRX
        if k >= len {
            return;
        }
        let mi = k;
        k += 1 + usize::from(m[k]);
        k += 6; // old RAI
        if k >= len || mi + 1 + usize::from(m[mi]) > len {
            return;
        }
        let ra = k + 1..k + 1 + usize::from(m[k]); // MS RA capability
        k = ra.end;
        if let Some(multi) = &mut self.user_plane.multi {
            let class = m.get(ra).and_then(super::multislot::class_of).unwrap_or(0);
            multi.class = class;
            vlog!(self, fx, "VNET sgsn: multislot class {class}");
        }
        let mut imsi = [0u8; 16];
        let mut ptmsi = 0u32;
        let ty = ie::mi_decode(
            &m[mi + 1..mi + 1 + usize::from(m[mi])],
            Some(&mut imsi),
            Some(&mut ptmsi),
        );
        let g = &mut self.gprs.sgsn;
        if ty == 1 {
            g.imsi = imsi;
        } else if ty != 4 || ptmsi != g.ptmsi || g.ptmsi == 0 {
            vlog!(self, fx, "VNET sgsn: attach by an identity it does not know");
        }
        let ready = find_tv(m, k, gmm::IEI_READY_TIMER);

        // ATTACH ACCEPT (§9.4.2): force to standby 0, attach result 1 (GPRS only attached); T3312; radio priority for
        // SMS 4 [S]; the RAI; the READY timer echoed; the P-TMSI (mobile identity type 4).
        let mut a = [0u8; 32];
        let mut o = 0usize;
        a[..5].copy_from_slice(&[PD_GMM, gmm::ATTACH_ACCEPT, 0x01, GMM_T3312, 0x04]);
        o += 5;
        self.rai(&mut a[o..o + 6]);
        o += 6;
        if let Some(r) = ready {
            a[o] = gmm::IEI_READY_TIMER;
            a[o + 1] = r;
            o += 2;
        }
        let g = &mut self.gprs.sgsn;
        g.ptmsi = PTMSI;
        let p = g.ptmsi.to_be_bytes();
        a[o..o + 7].copy_from_slice(&[gmm::IEI_ALLOCATED_PTMSI, 5, 0xF4, p[0], p[1], p[2], p[3]]);
        o += 7;
        g.gmm = GmmState::Accepted;
        inc(&mut g.n_attach);
        let g = self.gprs.sgsn;
        vlog!(
            self,
            fx,
            "VNET sgsn: attach imsi={} -> ATTACH ACCEPT p-tmsi={:08X}",
            crate::CStr(if g.imsi[0] != 0 { &g.imsi } else { b"?" }),
            g.ptmsi
        );
        self.send_l3(fx, llc::SAPI_GMM, &a[..o]);
    }

    pub(crate) fn gmm(&mut self, fx: &mut Effects, m: &[u8]) {
        let len = m.len();
        if len < 2 || m[0] & 0x0F != PD_GMM {
            inc(&mut self.gprs.sgsn.n_gmm_other);
            return;
        }
        vlog!(self, fx, "VNET sgsn: gmm {} (0x{:02X})", gmm_name(m[1]), m[1]);
        match m[1] {
            gmm::ATTACH_REQUEST => self.attach_request(fx, m),
            gmm::ATTACH_COMPLETE => {
                let g = &mut self.gprs.sgsn;
                if g.gmm == GmmState::Accepted {
                    g.gmm = GmmState::Attached;
                    // The handset now uses the allocated P-TMSI's local TLLI (23.003 §2.6: 11, then its low 30 bits),
                    // whatever TLLI the carrying uplink TBF had (one assigned on a downlink TBF's PACCH carries none):
                    // the SGSN and the TBF's later frames take the local one
                    let local = 0xC000_0000 | (g.ptmsi & 0x3FFF_FFFF);
                    g.tlli = local;
                    if self.gprs.ul.active {
                        self.gprs.ul.tlli = local;
                    }
                }
                inc(&mut self.gprs.sgsn.n_attach_complete);
            }
            gmm::DETACH_REQUEST => {
                // §9.4.5.2: [PD][MT][spare | detach type], bit 4 "power switched off": no answer then.
                let off = len > 2 && m[2] & 0x08 != 0;
                let g = &mut self.gprs.sgsn;
                g.gmm = GmmState::Detached;
                inc(&mut g.n_detach);
                self.user_plane.ip.phone_left();
                if !off {
                    self.send_l3(fx, llc::SAPI_GMM, &[PD_GMM, gmm::DETACH_ACCEPT, 0x00]);
                }
            }
            gmm::RAU_REQUEST => {
                // §9.4.15: [PD][MT][force to standby 0 | update result 0 (RA updated)][T3312][RAI]; no new P-TMSI, so
                // no RAU COMPLETE.
                let mut a = [PD_GMM, gmm::RAU_ACCEPT, 0x00, GMM_T3312, 0, 0, 0, 0, 0, 0];
                self.rai(&mut a[4..10]);
                inc(&mut self.gprs.sgsn.n_rau);
                self.send_l3(fx, llc::SAPI_GMM, &a);
            }
            _ => inc(&mut self.gprs.sgsn.n_gmm_other),
        }
    }

    /// A CP message on SAPI 7 (24.011 §5.3.2.2). Text messages over GPRS are not activated: an RP-DATA on a transaction
    /// of the handset's gets RP-ERROR with cause 69, and the relay layer stays idle (§6.3.1), so the handset turns to
    /// the circuit-switched domain (§2.6). An RP-SMMA is taken here too and gets RP-ACK: cause 69 is a permanent one
    /// for it (table 8.4, part 3), after which the handset would not say again that it has room (§6.3.3.1.2). Its CP-ACK
    /// of the answer, and anything else, needs none.
    fn sms_over_gprs(&mut self, fx: &mut Effects, m: &[u8]) {
        let &[head, CP_DATA, len, mti, mr, ..] = m else { return };
        let own = head & 0x8F == PD_SMS; // the transaction flag 0: the sender's own
        let whole = len >= 2 && 3 + usize::from(len) <= m.len();
        if !own || !whole || !matches!(mti & 7, RP_DATA_MS | RP_SMMA_MS) {
            return;
        }
        let room = mti & 7 == RP_SMMA_MS;
        if !room {
            vlog!(
                self,
                fx,
                "VNET sgsn: a text message over GPRS: RP-ERROR, cause {RP_CAUSE_NOT_IMPLEMENTED}"
            );
        }
        let ti = (head >> 4) ^ 0x8;
        let mut a = [0u8; 7];
        let k = cp_header(ti, CP_ACK, &mut a);
        self.send_l3(fx, llc::SAPI_SMS, &a[..k]);
        let k = cp_header(ti, CP_DATA, &mut a);
        let answer: &[u8] = if room {
            &[2, RP_ACK_NET, mr]
        } else {
            &[4, RP_ERROR_NET, mr, 1, RP_CAUSE_NOT_IMPLEMENTED]
        };
        a[k..k + answer.len()].copy_from_slice(answer);
        self.send_l3(fx, llc::SAPI_SMS, &a[..k + answer.len()]);
        if room {
            self.sc_room(fx);
        }
    }

    /// A whole LLC frame from the handset with TLLI `tlli`, assembled from its RLC data blocks.
    pub(crate) fn sgsn_llc_ul(&mut self, fx: &mut Effects, tlli: u32, frame: &[u8]) {
        vlog!(self, fx, "VNET sgsn: ul tlli={tlli:08X}:{}", Hex(frame));
        // the handset seen on GPRS: the SGSN's ready-for-SM
        self.sc_alert(fx, "GPRS");
        let Some(u) = llc::parse_ui(frame) else {
            inc(&mut self.gprs.sgsn.n_llc_bad);
            vlog!(self, fx, "VNET sgsn: not an unciphered UI frame with a good FCS");
            return;
        };
        let g = &mut self.gprs.sgsn;
        inc(&mut g.n_llc_ul);
        g.tlli = tlli;
        match u.sapi {
            llc::SAPI_GMM => self.sapi1(fx, u.info),
            llc::SAPI_SMS => self.sms_over_gprs(fx, u.info),
            _ => self.sndcp_ul(fx, u.sapi, u.info),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_tv_walks_the_optional_ies() {
        // a type-1 IE, a TLV, the P-TMSI signature (TV, 4), then the READY timer
        let p = [0x00, 0x00, 0x91, 0x33, 0x01, 0xAA, 0x19, 1, 2, 3, 0x17, 0x2A];
        assert_eq!(find_tv(&p, 2, gmm::IEI_READY_TIMER), Some(0x2A));
        assert_eq!(find_tv(&p, 2, gmm::IEI_PTMSI_SIGNATURE), Some(1));
        assert_eq!(find_tv(&p[..11], 2, gmm::IEI_READY_TIMER), None, "cut short");
        assert_eq!(find_tv(&p, 20, gmm::IEI_READY_TIMER), None, "past the end");
    }
}
