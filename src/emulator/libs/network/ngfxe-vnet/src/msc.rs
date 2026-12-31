// SPDX-License-Identifier: MPL-2.0

//! Layer 3 on a dedicated channel: the network side of radio resource management (3GPP TS 44.018), mobility
//! management (24.008) and the short message service (24.011) the virtual cell needs.
//!
//! | procedure | messages |
//! |---|---|
//! | location updating (24.008 s4.4) | REQUEST → \[AUTHENTICATION\] → ACCEPT, then MM INFORMATION (s4.3.6: the network's names, and its time unless `time=off`) and CHANNEL RELEASE (44.018 s3.4.13) |
//! | IMSI detach (24.008 s4.3.4) | the network releases |
//! | short message to the MS | paged (44.018 s3.3.2), PAGING RESPONSE → \[AUTHENTICATION\] → the network sets SAPI 3 up (44.006 s5.4.1) → CP-DATA (RP-DATA, SMS-DELIVER) → the MS's CP-ACK and CP-DATA (RP-ACK) → CP-ACK → the next message held, if any, the same way on the next transaction (24.011 s5.4) → CHANNEL RELEASE (24.011 s5, s6) |
//! | short message from the MS | CM SERVICE REQUEST (type 4) → \[AUTHENTICATION\] → CM SERVICE ACCEPT; the MS sets SAPI 3 up and sends CP-DATA (RP-DATA, SMS-SUBMIT) → CP-ACK, CP-DATA (RP-ACK) → its CP-ACK → CHANNEL RELEASE |
//! | the subscriber's services (24.080; with `services=on`, `services.rs`) | CM SERVICE REQUEST (type 8) → \[AUTHENTICATION\] → CM SERVICE ACCEPT; REGISTER → RELEASE COMPLETE, or the network's question first (FACILITY both ways) → CHANNEL RELEASE |
//! | a service the network lacks, or a second call without `services=on` | CM SERVICE REJECT, then CHANNEL RELEASE unless a call or a message already runs on the channel (24.008 s4.5.1.1) |
//!
//! Messages from the mobile carry N(SD) in bits 7..8 of the MM message type (24.007 §11.2.3.2.3), masked off here.

use ngfxe_gsm::ie::{self, cstr};
use ngfxe_gsm::l3::{PD_CC, PD_GMM, PD_MM, PD_RR, PD_SMS, PD_SS, gmm, mm, rr};
use ngfxe_gsm::lapdm::L3_MAX;
use ngfxe_gsm::llc;
use ngfxe_gsm::sms::{
    self, CP_ACK, CP_DATA, CP_ERROR, RP_ACK_MS, RP_ACK_NET, RP_CAUSE_NO_ROOM, RP_DATA_MS, RP_DATA_NET, RP_ERROR_MS,
    RP_SMMA_MS,
};

use crate::ota::{RP_NOT_READY, refused};
use crate::{CHAN_TCHF, CStr, Call, CallState, Effects, Purpose, SmsState, Vnet, Wait, inc, vlog, vout};

/// The CP header: the transaction identifier (flag in bit 8: set by the side that did not originate the transaction,
/// 24.007 s11.2.3.1.3) and PD 9.
pub(crate) fn cp_header(ti: u8, ty: u8, m: &mut [u8]) -> usize {
    m[0] = (ti << 4) | PD_SMS;
    m[1] = ty;
    2
}

impl Vnet {
    /// `VNET msc: <what>`.
    fn say(&self, fx: &mut Effects, what: &str) {
        vlog!(self, fx, "VNET msc: {what}");
    }

    fn send0(&mut self, di: usize, l3: &[u8]) {
        let _ = self.ded[di].l2[0].send(l3);
    }

    fn send3(&mut self, di: usize, l3: &[u8]) {
        let _ = self.ded[di].l2[1].send(l3);
    }

    /// CHANNEL RELEASE (44.018 §9.1.7, RR cause 0, normal event) on the main signalling link; the MS then disconnects
    /// and the channel is freed. A time the phone has yet to be told of goes before it ([`Self::time_due`]).
    pub(crate) fn rr_release(&mut self, fx: &mut Effects, di: usize) {
        if self.time_due() && self.is_subscriber(di) {
            self.mm_information(fx, di);
            vout!(self, fx, "NET  the phone is told the time");
        }
        self.send0(di, &[PD_RR, rr::CHANNEL_RELEASE, 0x00]);
        self.ded[di].wait = Wait::Release;
        self.ded[di].idle_blocks = 0;
        inc(&mut self.n_release);
        self.say(fx, "CHANNEL RELEASE");
    }

    /// What the connection was made for is over: CHANNEL RELEASE, unless a dialogue about the subscriber's services
    /// runs on it or begins on it now.
    pub(crate) fn rr_done(&mut self, fx: &mut Effects, di: usize) {
        if self.services_go_on(fx, di) {
            self.ded[di].purpose = Purpose::MoService; // whatever it was made for, it is the services' now
        } else {
            self.rr_release(fx, di);
        }
    }

    /// The service centre has something to deliver: a text, or the operator's settings.
    pub(crate) fn sms_due(&self) -> bool {
        self.mt_due(0) || self.ota_due()
    }

    /// MM INFORMATION on channel `di` ([`Self::information`]).
    fn mm_information(&mut self, fx: &mut Effects, di: usize) {
        let (m, n) = self.information([PD_MM, mm::INFORMATION]);
        self.send0(di, &m[..n]);
        self.time_told();
        self.say(fx, "MM INFORMATION");
    }

    /// GMM INFORMATION, for a phone with a data connection (24.008 s4.7.12): it needs no channel of its own, and the
    /// connection goes on beside it.
    pub(crate) fn gmm_information(&mut self, fx: &mut Effects) {
        let (m, n) = self.information([PD_GMM, gmm::INFORMATION]);
        self.send_l3(fx, llc::SAPI_GMM, &m[..n]);
        self.time_told();
        self.say(fx, "GMM INFORMATION");
        vout!(self, fx, "NET  the phone is told the time on its data connection");
    }

    /// The message `head` begins and its length, 24.008 s9.2.15a's and s9.4.19's alike: the network's names for the
    /// display, then its time as real networks send it (unless `time=off`): the local time zone (10.5.3.8), the universal
    /// time with the zone (10.5.3.9) and the daylight saving (10.5.3.12), in the IEs' order. The phones measured set their
    /// clock from 10.5.3.9 alone, where their *Auto-update of date and time* is On (or Confirm first, after asking)
    /// **\[C:run\]**.
    fn information(&self, head: [u8; 2]) -> ([u8; L3_MAX], usize) {
        let mut m = [0u8; L3_MAX];
        m[..2].copy_from_slice(&head);
        let mut k = 2;
        k += ie::network_name(0x43, cstr(&self.cell.name_long), &mut m[k..]) as usize;
        k += ie::network_name(0x45, cstr(&self.cell.name_short), &mut m[k..]) as usize;
        if self.cell.time {
            let ((q, dst), now) = (self.zone(), self.seconds());
            k += ie::local_time_zone(q, &mut m[k..]) as usize;
            k += ie::universal_time(now, q, &mut m[k..]) as usize;
            k += ie::daylight_saving(dst, &mut m[k..]) as usize;
        }
        (m, k)
    }

    /// The registered subscriber is on `di`, known there.
    fn is_subscriber(&self, di: usize) -> bool {
        let d = &self.ded[di];
        self.sub.registered && d.has_imsi && cstr(&d.imsi) == cstr(&self.sub.imsi)
    }

    /// 24.008 s9.2.13: the LAI the MS is now registered in; no TMSI (the network keeps paging by IMSI).
    fn lu_accept(&mut self, fx: &mut Effects, di: usize) {
        let mut m = [0u8; 7];
        m[0] = PD_MM;
        m[1] = mm::LU_ACCEPT;
        let c = &self.cell;
        ie::lai(c.mcc, c.mnc, c.mnc3, c.lac, &mut m[2..7]);
        self.send0(di, &m);
        let from_off = !core::mem::replace(&mut self.sub.registered, true);
        if from_off {
            self.mms_registered();
        }
        if self.ded[di].has_imsi {
            let was = core::mem::replace(&mut self.sub.imsi, self.ded[di].imsi);
            // settings asked for before the phone first told its number are signed for none
            if let Some(o) = self.ota.as_deref_mut().filter(|_| was != self.sub.imsi) {
                o.sign_anew(cstr(&was), cstr(&self.sub.imsi));
            }
        }
        inc(&mut self.sub.lu_count);
        inc(&mut self.n_lu_accept);
        self.say(fx, "LOCATION UPDATING ACCEPT");
        self.mm_information(fx, di);
        self.rr_release(fx, di);
        // the operator's settings, the first time: held for now, and what is for the phone's programs with them
        if !self.ota_registered(fx) && from_off && self.programs_held() {
            self.hold_for_programs(fx, true);
        }
        self.texts_first();
        self.sc_alert(fx, "a location update");
        self.page(fx); // anything held for it: page now
    }

    /// AUTHENTICATION REQUEST (24.008 §9.2.2). RAND derives from the attempt, never the host, so runs are
    /// deterministic.
    fn auth_request(&mut self, fx: &mut Effects, di: usize, a3a8: crate::A3A8) {
        let seed = (self.sub.lu_count.wrapping_add(u32::from(self.ded[di].ra))) as u8;
        let d = &mut self.ded[di];
        for (i, r) in d.rand.iter_mut().enumerate() {
            *r = 0xA5 ^ (i as u8).wrapping_mul(17) ^ seed;
        }
        let mut kc = [0u8; 8];
        a3a8(&d.rand, &mut d.sres, &mut kc);
        let mut m = [0u8; 19];
        m[0] = PD_MM;
        m[1] = mm::AUTH_REQ;
        m[2] = 0x00; // CKSN 0
        m[3..19].copy_from_slice(&d.rand);
        self.send0(di, &m);
        self.ded[di].wait = Wait::AuthResp;
        self.say(fx, "AUTHENTICATION REQUEST");
    }

    // --- short messages (24.011) -------------------------------------------------------------------------------

    /// Sends the head of the queue as an SMS-DELIVER in RP-DATA (24.011 §7.3.1.1); with no text message to send now, the
    /// operator's settings' next part, if any.
    fn sms_mt_send(&mut self, fx: &mut Effects, di: usize) {
        let st = sms::scts_in(self.seconds(), self.zone().0);
        if !self.mt_due(0) && self.ota_send(fx, di, &st) {
            return;
        }
        let mut tpdu = [0u8; 180];
        let tl = self.mt[0].deliver(&st, &mut tpdu);
        if self.mt_due(1) || self.ota_due() {
            tpdu[0] &= !sms::TP_MMS; // more messages wait (23.040 s9.2.3.2)
        }
        self.sms_rp_data(di, &tpdu[..tl]);
        self.say(fx, "CP-DATA (RP-DATA, SMS-DELIVER)");
    }

    /// The next message held, on the connection that delivered one, on the network's next transaction (24.011 s5.4:
    /// short message transfers concatenated on one RR connection); with nothing held, CHANNEL RELEASE. A request of the
    /// phone's that waited for the text goes before the next one, which stays held, and so does a call for the phone.
    fn sms_mt_next(&mut self, fx: &mut Effects, di: usize) {
        if self.request_answered(fx, di) {
            return;
        }
        if self.call_comes(di) {
            if !self.back_to_call(di) {
                self.rr_done(fx, di); // the phone didn't take it here: it is paged
            }
            return;
        }
        if !self.sms_due() {
            if !self.back_to_call(di) {
                self.rr_done(fx, di);
            }
            return;
        }
        let d = &mut self.ded[di];
        if d.chan == CHAN_TCHF {
            d.idle_blocks = 0;
        }
        d.sms_ti = (d.sms_ti + 1) % 7; // the network's transaction identifiers are 0 to 6, flag 0 (24.007 s11.2.3.1.3)
        self.sms_mt_send(fx, di);
    }

    /// RP-DATA to the MS carrying `tpdu`, in CP-DATA on the network's transaction (0 on a new connection, the next for
    /// each further message on it): the service centre as originator, no destination (24.011 §7.3.1.1); then waits for
    /// the MS's CP-ACK.
    pub(crate) fn sms_rp_data(&mut self, di: usize, tpdu: &[u8]) {
        let tl = tpdu.len();
        let mut m = [0u8; L3_MAX];
        self.ded[di].sms_mr = self.rp_ref;
        self.rp_ref = self.rp_ref.wrapping_add(1);
        let mut k = cp_header(self.ded[di].sms_ti, CP_DATA, &mut m);
        let lpos = k;
        k += 1;
        m[k] = RP_DATA_NET;
        k += 1;
        m[k] = self.ded[di].sms_mr;
        k += 1;
        k += sms::rp_addr(cstr(&self.cell.smsc), &mut m[k..]) as usize; // originator
        m[k] = 0x00; // destination
        k += 1;
        m[k] = tl as u8;
        k += 1;
        m[k..k + tl].copy_from_slice(tpdu);
        k += tl;
        m[lpos] = (k - lpos - 1) as u8;
        self.send3(di, &m[..k]);
        self.ded[di].sms = SmsState::MtCpAck;
    }

    /// Delivers what is held on the connection the MS set up in answer to a page.
    fn sms_mt_start(&mut self, fx: &mut Effects, di: usize) {
        if !self.sms_due() {
            self.rr_done(fx, di);
            return;
        }
        self.ded[di].purpose = Purpose::MtSms;
        self.ded[di].sms = SmsState::MtLink;
        self.ded[di].sms_ti = 0x0; // flag 0: the network originates
        if self.ded[di].l2[1].establish() {
            self.say(fx, "SAPI 3: SABM");
        } else {
            self.sms_mt_send(fx, di); // already up
        }
    }

    /// Whether a call is on `di`.
    pub(crate) fn carries_call(&self, di: usize) -> bool {
        let on = |c: &Call| c.state != CallState::Null && c.ded == di as i32;
        on(&self.call) || self.other_call().is_some_and(on)
    }

    /// Sets a waiting call up on `di`, the channel the phone has already: 24.008 s4.5.1.3.1 and GSM 04.08 s4.5.1.3, "If an
    /// RR connection already exists and no MM specific procedure is running, the network may also establish a new
    /// \[mobile terminating\] MM connection by sending a CM message with a new PD/TI combination". So a call that comes
    /// while the phone takes a message of several parts doesn't wait for the last of them. The part on its way goes on
    /// beside the SETUP, on its own link; the others wait for the call. False where no call waits or the channel takes
    /// none: the phone is not known there yet, it registers there, the channel is released or changed, a request of the
    /// phone's waits there, or it is a traffic channel whose call has just ended. Then the phone is paged once the
    /// channel is free.
    pub(crate) fn call_joins(&mut self, fx: &mut Effects, di: usize) -> bool {
        let d = &self.ded[di];
        let known = matches!(
            d.purpose,
            Purpose::MtSms | Purpose::MoSms | Purpose::MtService | Purpose::MoService
        );
        let free = d.wait == Wait::None && !d.disconnected && d.moving_to < 0 && !d.request_waits();
        if self.call.state != CallState::MtPaging || !known || !free || self.on_tch(di) || self.carries_call(di) {
            return false;
        }
        self.ded[di].idle_blocks = 0;
        self.say(fx, "the call is set up on the connection the phone has");
        self.cc_mt_setup(fx, di);
        true
    }

    /// Whether a call for the phone on `di` was set up beside something else there, not paged for, and has no traffic
    /// channel yet.
    pub(crate) fn call_shares(&self, di: usize) -> bool {
        !self.on_tch(di) && self.ded[di].purpose != Purpose::MtCall
    }

    /// Whether a call for the phone waits, or is being set up on `di`: the next text waits for it.
    fn call_comes(&self, di: usize) -> bool {
        match self.call.state {
            CallState::MtPaging => true,
            CallState::MtPresent | CallState::MtConfirmed | CallState::MtReceived => self.call.ded == di as i32,
            _ => false,
        }
    }

    /// The phone didn't take the call set up beside something else on its channel: it waits again, and the phone is
    /// paged for it once the channel is free.
    pub(crate) fn call_waits_again(&mut self, fx: &mut Effects) {
        self.call.state = CallState::MtPaging;
        self.call.ded = -1;
        self.cc_say(fx, "the phone didn't take the call on this connection");
    }

    /// [`Self::call_waits_again`], and the channel `di` is released if no text is on its way there.
    pub(crate) fn call_anew(&mut self, fx: &mut Effects, di: usize) {
        self.call_waits_again(fx);
        if self.ded[di].sms == SmsState::Idle {
            self.rr_done(fx, di);
        }
    }

    /// What is held for the phone goes beside its call, on the call's own channel, once the call is up and no other text
    /// is on its way there.
    pub(crate) fn text_beside_call(&mut self, fx: &mut Effects) {
        let Some(di) = self.call_ded() else { return };
        let d = &self.ded[di];
        let free = d.sms == SmsState::Idle && d.wait == Wait::None && !d.disconnected && d.moving_to < 0;
        if free && self.on_tch(di) && self.call.state == CallState::Active && self.sms_due() {
            self.ded[di].idle_blocks = 0;
            self.sms_mt_start(fx, di);
        }
    }

    /// The short message on `di` is over. True beside a call, whose channel it stays; else the caller releases it. A call
    /// the phone hasn't confirmed keeps what the channel was made for ([`Self::call_shares`]).
    fn back_to_call(&mut self, di: usize) -> bool {
        self.ded[di].sms = SmsState::Idle;
        let on_call = self.carries_call(di);
        if on_call && (self.on_tch(di) || !self.call.mt) {
            self.ded[di].purpose = if self.call.mt { Purpose::MtCall } else { Purpose::MoCall };
        }
        on_call
    }

    /// The short message on `di` came to nothing, one for the phone still held: the channel is released, but for a
    /// call's.
    pub(crate) fn text_given_up(&mut self, fx: &mut Effects, di: usize) {
        self.say(fx, "the short message is given up");
        if !self.back_to_call(di) {
            self.rr_release(fx, di);
        }
    }

    /// 24.008 s9.2.5: the MM connection for the short message is accepted.
    fn cm_service_accept(&mut self, fx: &mut Effects, di: usize) {
        self.send0(di, &[PD_MM, mm::CM_SERV_ACCEPT]);
        self.ded[di].sms = SmsState::MoData;
        self.say(fx, "CM SERVICE ACCEPT");
    }

    /// The MS is known on `di`. It has one RR connection at a time, so another that is still open for it, neither
    /// released nor the one it is being assigned to or from, ended without a word: the phone restarted on it. That
    /// channel is freed, its call dropped. A message it was taking stays held, and is paged once `di` is over.
    fn only_connection(&mut self, fx: &mut Effects, di: usize) {
        if !self.ded[di].has_imsi {
            return;
        }
        for i in 0..self.ded.len() {
            let (d, o) = (&self.ded[di], &self.ded[i]);
            let moves = d.moving_to == i as i32 || o.moving_to == di as i32;
            if i == di || moves || !o.active || !o.has_imsi || cstr(&o.imsi) != cstr(&d.imsi) {
                continue;
            }
            if o.disconnected || o.wait == Wait::Release {
                continue; // released: its own end is under way
            }
            self.say(fx, "the MS is on another channel: the one before it is lost");
            self.ded_free(fx, i);
        }
    }

    /// Acts on the connection's purpose once the MS is known (and authenticated).
    fn proceed(&mut self, fx: &mut Effects, di: usize) {
        self.only_connection(fx, di);
        match self.ded[di].purpose {
            Purpose::MtSms => self.sms_mt_start(fx, di),
            Purpose::MoSms => self.cm_service_accept(fx, di),
            Purpose::MtCall => self.cc_mt_setup(fx, di),
            Purpose::MoCall => {
                self.cm_service_accept(fx, di);
                self.ded[di].sms = SmsState::Idle;
                self.cc_mo_accepted(di);
            }
            Purpose::MoService => {
                self.cm_service_accept(fx, di);
                self.ded[di].sms = SmsState::Idle;
            }
            Purpose::MtService => self.rr_done(fx, di),
            Purpose::None => self.lu_accept(fx, di),
        }
        self.call_joins(fx, di); // one that came while the phone proved itself
    }

    fn identify(&mut self, fx: &mut Effects, di: usize) {
        match self.cell.auth {
            Some(crate::Auc(a3a8)) => self.auth_request(fx, di, a3a8),
            None => self.proceed(fx, di),
        }
    }

    /// LOCATION UPDATING REQUEST, 24.008 s9.2.15: `[PD][MT][CKSN | LU type][LAI 5][classmark 1][MI length][MI …]`.
    fn on_lu_request(&mut self, fx: &mut Effects, di: usize, m: &[u8]) {
        let len = m.len();
        if len < 11 || 10 + usize::from(m[9]) > len {
            self.say(fx, "malformed LU REQUEST");
            return;
        }
        let mut tmsi = 0u32;
        let t = ie::mi_decode(
            &m[10..10 + usize::from(m[9])],
            Some(&mut self.ded[di].imsi),
            Some(&mut tmsi),
        );
        self.ded[di].has_imsi = t == 1;
        vlog!(
            self,
            fx,
            "VNET msc: LOCATION UPDATING REQUEST type {}, identity {}{}",
            m[2] & 0x0F,
            match t {
                1 => "IMSI ",
                4 => "TMSI",
                _ => "?",
            },
            CStr(if t == 1 { &self.ded[di].imsi } else { b"" })
        );
        if m[2] & 3 != mm::LU_PERIODIC {
            self.tries_anew();
        }
        self.ded[di].purpose = Purpose::None;
        self.identify(fx, di);
    }

    /// The identity at `m[mi]` (LV) after a classmark 2 (LV) at `m[cm]`: PAGING RESPONSE (44.018 s9.1.25) and CM
    /// SERVICE REQUEST (24.008 s9.2.9) both carry `[.. CKSN][classmark 2][mobile identity]`.
    fn identity_after_classmark(&mut self, di: usize, m: &[u8], cm: usize) -> bool {
        let len = m.len();
        if cm >= len || cm + 1 + usize::from(m[cm]) >= len {
            return false;
        }
        let mi = cm + 1 + usize::from(m[cm]);
        if mi + 1 + usize::from(m[mi]) > len {
            return false;
        }
        if let Some(s) = self.services.as_deref_mut() {
            s.positions.heard(&m[cm + 1..mi]);
        }
        let mut tmsi = 0u32;
        let v = &m[mi + 1..mi + 1 + usize::from(m[mi])];
        self.ded[di].has_imsi = ie::mi_decode(v, Some(&mut self.ded[di].imsi), Some(&mut tmsi)) == 1;
        true
    }

    /// PAGING RESPONSE: released unless it comes from the subscriber paged.
    fn on_paging_response(&mut self, fx: &mut Effects, di: usize, m: &[u8]) {
        if !self.identity_after_classmark(di, m, 3) {
            self.say(fx, "malformed PAGING RESPONSE");
            return;
        }
        let d = &self.ded[di];
        vlog!(
            self,
            fx,
            "VNET msc: PAGING RESPONSE, identity {}",
            CStr(if d.has_imsi { &d.imsi } else { b"(not an IMSI)" })
        );
        if !d.has_imsi || !self.sub.registered || cstr(&d.imsi) != cstr(&self.sub.imsi) {
            self.rr_release(fx, di);
            return;
        }
        self.page_left = 0;
        self.sc_alert(fx, "a paging response");
        self.ded[di].purpose = if self.call.state == CallState::MtPaging {
            Purpose::MtCall
        } else if (self.services_due() || self.time_due()) && !self.sms_due() {
            Purpose::MtService
        } else {
            Purpose::MtSms
        };
        self.identify(fx, di);
    }

    /// The text on `di` is over, delivered or not, or its time is up: the phone's request that waited for it is acted
    /// on now, as it would have been at once without the text. False if none waited.
    pub(crate) fn request_answered(&mut self, fx: &mut Effects, di: usize) -> bool {
        let d = &mut self.ded[di];
        if !d.request_waits() {
            return false;
        }
        d.sms = SmsState::Idle;
        d.idle_blocks = 0;
        if d.wait == Wait::AuthResp {
            return true; // its identity is being checked already (an emergency call, which doesn't wait)
        }
        if self.carries_call(di) {
            if self.ded[di].purpose == Purpose::MoSms {
                self.cm_service_accept(fx, di);
            } else {
                self.send0(di, &[PD_MM, mm::CM_SERV_ACCEPT]);
                self.say(fx, "CM SERVICE ACCEPT");
                self.back_to_call(di);
            }
            return true;
        }
        if self.ded[di].purpose == Purpose::MoCall && self.call.state != CallState::Null {
            // a call to the phone has come meanwhile: 24.008 10.5.3.6's cause 34, temporarily out of order
            self.send0(di, &[PD_MM, mm::CM_SERV_REJECT, 34]);
            self.say(fx, "CM SERVICE REJECT");
            self.rr_release(fx, di);
        } else {
            self.identify(fx, di);
        }
        true
    }

    /// CM SERVICE REQUEST, 24.008 s9.2.9: `[PD][MT][CKSN | type][classmark 2][identity]`.
    ///
    /// **A text on its way to the phone is finished first**, and the request answered then ([`Self::request_answered`]):
    /// the phone keeps the text as soon as it has it whole, and accepted at once the request would take the connection
    /// from its RP-ACK, so the service centre would send the text again. \[S\] 24.008 s4.5.1.1 names no time for the
    /// answer. An emergency call never waits.
    fn on_cm_service_request(&mut self, fx: &mut Effects, di: usize, m: &[u8]) {
        if m.len() < 4 || !self.identity_after_classmark(di, m, 3) {
            self.say(fx, "malformed CM SERVICE REQUEST");
            return;
        }
        let ty = m[2] & 0x0F;
        let d = &self.ded[di];
        vlog!(
            self,
            fx,
            "VNET msc: CM SERVICE REQUEST type {ty}, identity {}",
            CStr(if d.has_imsi { &d.imsi } else { b"(TMSI)" })
        );
        let call = ty == mm::CM_SERV_CALL || ty == mm::CM_SERV_EMERGENCY;
        let service = ty == mm::CM_SERV_SS && self.services.is_some();
        let waits = self.ded[di].takes_text() && ty != mm::CM_SERV_EMERGENCY;
        if service && self.ded[di].purpose != Purpose::None && !waits {
            // beside the call or the text on this connection, whose phone is known (24.008 s4.5.1.1)
            self.send0(di, &[PD_MM, mm::CM_SERV_ACCEPT]);
            self.say(fx, "CM SERVICE ACCEPT");
            return;
        }
        if call && self.may_call_beside(di) {
            self.send0(di, &[PD_MM, mm::CM_SERV_ACCEPT]);
            self.say(fx, "CM SERVICE ACCEPT (a second call)");
            return self.call_beside(di);
        }
        if (ty == mm::CM_SERV_SMS || service) && self.carries_call(di) {
            // beside the call: at once, or when the text on its way is over
            self.ded[di].purpose = if service { Purpose::MoService } else { Purpose::MoSms };
            self.ded[di].idle_blocks = 0;
            if waits {
                self.say(fx, "the request waits for the text on its way");
            } else {
                self.cm_service_accept(fx, di);
            }
            return self.sc_alert(fx, "a CM service request");
        }
        if (ty != mm::CM_SERV_SMS && !call && !service) || (call && self.call.state != CallState::Null) {
            // 24.008 10.5.3.6: cause 32, service option not supported; 34, temporarily out of order (a call is
            // in progress).
            self.send0(di, &[PD_MM, mm::CM_SERV_REJECT, if call { 34 } else { 32 }]);
            self.say(fx, "CM SERVICE REJECT");
            // The channel stays while a call or a message runs on it: the 1600 asks for a supplementary service 35
            // seconds after it starts, on whatever connection it has then [C:run].
            if self.ded[di].purpose == Purpose::None {
                self.rr_release(fx, di);
            }
            return;
        }
        self.ded[di].purpose = match (call, service) {
            (true, _) => Purpose::MoCall,
            (_, true) => Purpose::MoService,
            _ => Purpose::MoSms,
        };
        self.sc_alert(fx, "a CM service request");
        if waits {
            self.ded[di].idle_blocks = 0;
            self.say(fx, "the request waits for the text on its way");
            return;
        }
        self.identify(fx, di);
    }

    /// CM SERVICE ABORT (24.008 s4.5.1.7): the phone takes back its last request, of which nothing has begun yet. The
    /// connection is released, unless a call or a text for the phone goes on there.
    fn on_cm_service_abort(&mut self, fx: &mut Effects, di: usize) {
        self.say(fx, "CM SERVICE ABORT");
        self.cc_aborted(fx, di);
        self.other_aborted(fx, di);
        if self.ded[di].takes_text() {
            self.ded[di].purpose = Purpose::MtSms; // its end releases the channel, or goes back to the call
        } else if !self.back_to_call(di) {
            self.rr_done(fx, di);
        }
    }

    /// ASSIGNMENT COMPLETE on the TCH/F (44.018 §9.1.3): the connection runs there now and its old channel is freed.
    fn on_assignment_complete(&mut self, fx: &mut Effects, di: usize) {
        let me = di as i32;
        self.say(fx, "ASSIGNMENT COMPLETE");
        for i in 0..self.ded.len() {
            let o = &self.ded[i];
            if o.active && o.moving_to == me {
                if self.call.ded == i as i32 {
                    self.call.ded = me;
                }
                self.ded[i].moving_to = -1;
                self.services_moved(i, di);
                self.ded_free(fx, i);
            }
        }
        self.cc_assigned(fx, di);
    }

    /// ASSIGNMENT FAILURE on the old channel (§9.1.4): the MS is back, and the call cannot proceed without a TCH/F.
    fn on_assignment_failure(&mut self, fx: &mut Effects, di: usize) {
        self.say(fx, "ASSIGNMENT FAILURE");
        let to = self.ded[di].moving_to;
        if to >= 0 {
            self.ded[di].moving_to = -1;
            let t = &mut self.ded[to as usize];
            if t.active {
                t.clear();
            }
        }
        self.call_hangup(fx);
    }

    /// The RP layer of a CP-DATA from the MS.
    fn on_rp_from_ms(&mut self, fx: &mut Effects, di: usize, rp: &[u8]) {
        let len = rp.len();
        if len < 2 {
            return;
        }
        let mti = rp[0] & 7;
        let state = self.ded[di].sms;
        if mti == RP_ACK_MS && state == SmsState::MtRpAck {
            // Delivered: the MS's RP-ACK, acknowledged at CP.
            let mut m = [0u8; 2];
            let k = cp_header(self.ded[di].sms_ti, CP_ACK, &mut m);
            self.send3(di, &m[..k]);
            if !self.ota_answered(fx, di, true, 0) {
                inc(&mut self.n_sms_mt);
                vout!(
                    self,
                    fx,
                    "NET  {} delivered to the phone (from {}{})",
                    self.mt[0].what(),
                    CStr(&self.mt[0].from),
                    self.mt[0].which()
                );
                self.mt_pop();
                self.room_again();
            }
            self.sms_mt_next(fx, di);
            return;
        }
        if mti == RP_ERROR_MS && state == SmsState::MtRpAck {
            let mut m = [0u8; 2];
            let k = cp_header(self.ded[di].sms_ti, CP_ACK, &mut m);
            self.send3(di, &m[..k]);
            let cause = if len >= 4 { rp[3] & 0x7F } else { 0 };
            if !self.ota_answered(fx, di, false, cause) {
                let (what, which) = (self.mt[0].what(), self.mt[0].which());
                // one for a program that the phone never takes gets 111 as well: that goes at once
                let keeps = cause == RP_CAUSE_NO_ROOM || cause == RP_NOT_READY && !self.mt[0].for_program();
                if keeps && self.mt_n != 0 && self.keep(false, cause) {
                    let (why, until) = (refused(cause), self.kept_until());
                    vout!(self, fx, "NET  {what} {why} (RP cause {cause}{which}); {until}");
                } else {
                    vout!(self, fx, "NET  {what} refused by the phone (RP cause {cause}); dropped");
                    self.text_dropped();
                    self.mt_drop();
                }
            }
            if self.request_answered(fx, di) {
                return;
            }
            if self.back_to_call(di) {
                self.page(fx); // what else is held
            } else {
                self.rr_release(fx, di);
            }
            return;
        }
        if mti == RP_SMMA_MS && state == SmsState::MoData {
            // 24.011 s7.3.2: [MTI][MR], acknowledged as a text of the phone's is
            self.ded[di].sms_mr = rp[1];
            self.sc_room(fx);
            self.rp_ack(fx, di);
            return;
        }
        if mti == RP_DATA_MS && state == SmsState::MoData {
            // 24.011 s7.3.1.2: [MTI][MR][originator: 0][destination: the service centre][user data: the
            // SMS-SUBMIT].
            let mut smsc = [0u8; sms::ADDR_MAX + 2];
            let mut k = 2usize;
            if k >= len || rp[k] != 0 {
                self.say(fx, "RP-DATA with an originator");
                return;
            }
            k += 1;
            let a = sms::addr_decode(&rp[k..], false, &mut smsc) as usize;
            if a == 0 || k + a >= len || k + a + 1 + usize::from(rp[k + a]) > len {
                self.say(fx, "malformed RP-DATA");
                return;
            }
            k += a;
            let sub = sms::submit_decode(&rp[k + 1..k + 1 + usize::from(rp[k])]);
            self.ded[di].sms_mr = rp[1];
            inc(&mut self.n_sms_mo);
            if let Some(sub) = sub {
                self.sms_from_ms(fx, &smsc, &sub);
                self.sms_report(fx, &sub);
            } else {
                vout!(
                    self,
                    fx,
                    "NET  sms from the phone via {}: not an SMS-SUBMIT",
                    CStr(&smsc)
                );
            }
            self.rp_ack(fx, di);
            return;
        }
        vlog!(self, fx, "VNET msc: RP MTI {mti} in state {}, ignored", state as u32);
    }

    /// CP-ACK, then the service centre's RP-ACK in CP-DATA, for what the phone sent on `di`.
    fn rp_ack(&mut self, fx: &mut Effects, di: usize) {
        let ti = self.ded[di].sms_ti;
        let mut m = [0u8; 8];
        let k = cp_header(ti, CP_ACK, &mut m);
        self.send3(di, &m[..k]);
        let mut j = cp_header(ti, CP_DATA, &mut m);
        m[j] = 2;
        m[j + 1] = RP_ACK_NET;
        m[j + 2] = self.ded[di].sms_mr;
        j += 3;
        self.send3(di, &m[..j]);
        self.ded[di].sms = SmsState::MoCpAck;
        self.say(fx, "CP-ACK, CP-DATA (RP-ACK)");
    }

    /// A CP message on SAPI 3 (24.011 s7.2).
    fn on_cp(&mut self, fx: &mut Effects, di: usize, m: &[u8]) {
        let len = m.len();
        let ty = m[1];
        if ty == CP_ACK {
            match self.ded[di].sms {
                SmsState::MtCpAck => {
                    self.ded[di].sms = SmsState::MtRpAck;
                    self.say(fx, "CP-ACK");
                }
                SmsState::MoCpAck => {
                    self.say(fx, "CP-ACK: the short message is through");
                    if self.back_to_call(di) {
                        self.page(fx); // what is held for the phone
                    } else {
                        self.rr_done(fx, di);
                    }
                }
                _ => {}
            }
            return;
        }
        if ty == CP_DATA && len >= 3 && 3 + usize::from(m[2]) <= len {
            // The MS's transaction flag is the complement of what we answer with: on its own transaction (MO) we
            // set the flag.
            if self.ded[di].sms == SmsState::MoData {
                self.ded[di].sms_ti = (m[0] >> 4) ^ 0x8;
            }
            self.on_rp_from_ms(fx, di, &m[3..3 + usize::from(m[2])]);
            return;
        }
        if ty == CP_ERROR {
            vout!(
                self,
                fx,
                "NET  sms: CP-ERROR from the phone (cause {})",
                if len >= 3 { m[2] } else { 0 }
            );
            if self.request_answered(fx, di) {
                return;
            }
            if !self.back_to_call(di) {
                self.rr_release(fx, di);
            }
        }
    }

    /// The link the network asked for on `sapi` is up (UA), or was refused or taken down.
    pub(crate) fn msc_link(&mut self, fx: &mut Effects, di: usize, sapi: u8, up: bool) {
        if sapi == 3 && !up && self.request_answered(fx, di) {
            return;
        }
        if sapi != 3 || self.ded[di].sms != SmsState::MtLink {
            return;
        }
        if up && self.call_comes(di) {
            if !self.back_to_call(di) {
                self.rr_done(fx, di);
            }
        } else if up {
            self.sms_mt_send(fx, di);
        } else {
            self.say(fx, "SAPI 3 refused (DM)");
            if !self.back_to_call(di) {
                self.rr_release(fx, di);
            }
        }
    }

    /// An L3 message on `sapi` of `di`, in the SABM that set the link up (a connection's initial message) or after it.
    pub(crate) fn msc_l3(&mut self, fx: &mut Effects, di: usize, sapi: u8, l3: &[u8]) {
        if l3.len() < 2 {
            return;
        }
        let pd = l3[0] & 0x0F;
        let mt = l3[1] & 0x3F;
        if sapi == 3 {
            if pd == PD_SMS {
                self.on_cp(fx, di, l3);
            }
            return;
        }
        if sapi != 0 {
            return;
        }
        match pd {
            PD_MM => match mt {
                mm::LU_REQUEST => return self.on_lu_request(fx, di, l3),
                mm::CM_SERV_REQ => return self.on_cm_service_request(fx, di, l3),
                mm::CM_SERV_ABORT => return self.on_cm_service_abort(fx, di),
                mm::AUTH_RESP => {
                    let d = &self.ded[di];
                    if d.wait == Wait::AuthResp && l3.len() >= 6 && l3[2..6] == d.sres {
                        self.ded[di].wait = Wait::None;
                        self.say(fx, "AUTHENTICATION RESPONSE: SRES matches");
                        self.proceed(fx, di);
                    } else {
                        self.say(fx, "AUTHENTICATION RESPONSE: SRES wrong -- rejected");
                        self.send0(di, &[PD_MM, mm::AUTH_REJECT]);
                        self.rr_release(fx, di);
                    }
                    return;
                }
                mm::IMSI_DETACH_IND => {
                    self.sub.registered = false;
                    self.say(fx, "IMSI DETACH INDICATION");
                    self.rr_release(fx, di);
                    return;
                }
                mm::TMSI_REALLOC_CMPL => return self.say(fx, "TMSI REALLOCATION COMPLETE"),
                _ => {}
            },
            PD_RR => match mt {
                rr::CLASSMARK_CHANGE => return self.say(fx, "CLASSMARK CHANGE"),
                rr::PAGING_RESPONSE => return self.on_paging_response(fx, di, l3),
                rr::ASSIGNMENT_COMPLETE => return self.on_assignment_complete(fx, di),
                rr::ASSIGNMENT_FAILURE => return self.on_assignment_failure(fx, di),
                _ => {}
            },
            PD_CC => return self.calls_l3(fx, di, l3),
            PD_SS if self.services.is_some() => return self.services_l3(fx, di, l3),
            _ => {}
        }
        vlog!(self, fx, "VNET msc: unhandled PD {pd} MT 0x{mt:02X}");
    }

    /// The MS disconnected the main signalling link: freed once our UA has gone out.
    pub(crate) fn msc_released(&mut self, fx: &mut Effects, di: usize) {
        self.say(fx, "main signalling link released by the MS");
        self.ded[di].disconnected = true;
    }
}
