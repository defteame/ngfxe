// SPDX-License-Identifier: MPL-2.0

//! Call control (3GPP TS 24.008 §5): the network side of a speech call between the subscriber and a far end the host
//! plays; one call at a time ([`Vnet::call`]), and a second beside it as `second.rs` has it.
//!
//! | | |
//! |---|---|
//! | to the phone | paged → PAGING RESPONSE → SETUP → CALL CONFIRMED → ASSIGNMENT COMMAND (TCH/F) → ASSIGNMENT COMPLETE; ALERTING (the phone rings), CONNECT (answered) → CONNECT ACKNOWLEDGE: active |
//! | from the phone | CM SERVICE REQUEST → CM SERVICE ACCEPT → SETUP → CALL PROCEEDING and the ASSIGNMENT → ALERTING (the far end rings) → CONNECT, `answer_ms` later → CONNECT ACKNOWLEDGE: active |
//! | clearing | by the phone: DISCONNECT → RELEASE, [`CLEARING_MS`] later → RELEASE COMPLETE; by the far end: DISCONNECT → RELEASE → RELEASE COMPLETE; then CHANNEL RELEASE (44.018 s3.4.13) |
//!
//! The transaction identifier's flag (24.007 §11.2.3.1.3) is set by the side that did not originate the transaction:
//! the network sends flag 0 on a call it set up and flag 1 on the phone's. Message types from the phone carry N(SD) in
//! bit 7 (24.007 §11.2.3.2.3), masked off.

use ngfxe_gsm::ie::{bcd_decode, cstr, strcpy};
use ngfxe_gsm::l3::{PD_CC, cc};
use ngfxe_gsm::ss::{self, Component, op};

use crate::{CStr, Call, CallState, DED, Effects, SmsState, Vnet, farend, inc, vlog, vout};

/// The wait between the phone's DISCONNECT and the network's RELEASE. 24.008 s5.4.3.2 has the network clear the connection
/// and then send RELEASE, and names no time. 3GPP TS 43.005 s3.2.3.5, table 8, has one for the clearing of a connection
/// in the exchange, 250 ms on average at normal load; it is taken here for the answer to the phone.
const CLEARING_MS: u64 = 250;

/// The state names, in the order of [`CallState`].
const STATE_NAME: [&str; 12] = [
    "null",
    "initiated",
    "paging",
    "present",
    "confirmed",
    "received",
    "proceeding",
    "delivered",
    "connect",
    "active",
    "disconnect",
    "release",
];

/// The cause value of a Cause IE whose length octet is at `at` (10.5.4.11: octet 3 coding and location, octet 3a —
/// present when octet 3's extension bit is 0 — the recommendation, then the cause).
fn cause_at(m: &[u8], at: usize) -> u8 {
    let len = m.len();
    if at + 2 >= len || m[at] < 2 {
        return 0;
    }
    let c = at + if m[at + 1] & 0x80 != 0 { 2 } else { 3 };
    if c < len { m[c] & 0x7F } else { 0 }
}

/// DISCONNECT: the cause is mandatory LV right after the type; RELEASE and RELEASE COMPLETE may carry it as TLV
/// 0x08.
fn cause_of(m: &[u8]) -> u8 {
    if m[1] & 0x3F == cc::DISCONNECT {
        return cause_at(m, 2);
    }
    if m.len() > 3 && m[2] == 0x08 {
        return cause_at(m, 3);
    }
    0
}

/// The network's call state value (10.5.4.6) for STATUS.
fn state_value(s: CallState) -> u8 {
    const VALUE: [u8; 12] = [0, 1, 0, 6, 9, 7, 3, 4, 8, 10, 12, 19];
    0xC0 | VALUE[s as usize]
}

/// Whether a SETUP from the phone asks that the far end does not see its number: CLIR invocation (24.008 s9.3.23.2), a
/// type 2 IE.
fn hides_number(m: &[u8]) -> bool {
    let mut k = 2usize;
    while let Some(&iei) = m.get(k) {
        if iei == 0xA2 {
            return true;
        }
        k += match m.get(k + 1) {
            Some(&len) if iei & 0x80 == 0 => 2 + usize::from(len),
            _ => 1,
        };
    }
    false
}

/// What a SETUP from the phone asks for that this network does not carry: a data call or a fax, by a bearer capability
/// (10.5.4.5) whose octet 3 names another information transfer capability than speech (bits 3 to 1: 0). A call that
/// begins as speech and may turn into a fax names both.
fn beyond_speech(m: &[u8]) -> Option<&'static str> {
    let mut k = 2usize;
    while let Some(&iei) = m.get(k) {
        let Some(&len) = m.get(k + 1).filter(|_| iei & 0x80 == 0) else {
            k += 1; // type 1 or type 2
            continue;
        };
        if iei == 0x04 && len != 0 {
            match m.get(k + 2).map_or(0, |o| o & 7) {
                0 => {}
                3 => return Some("a fax"),
                _ => return Some("a data call"),
            }
        }
        k += 2 + usize::from(len);
    }
    None
}

/// The closed user group a SETUP from the phone is for: the index in its ForwardCUG-Info (24.080, 24.085). `None` with
/// no such request, and with one that only puts aside a group the network would choose.
fn group_of(m: &[u8]) -> Option<u32> {
    let Some(Component::Invoke {
        op: op::FORWARD_CUG_INFO,
        arg,
        ..
    }) = ss::facility_among(m.get(2..)?).and_then(ss::component)
    else {
        return None;
    };
    let index = ss::find(ss::find(arg, 0x30)?, 0x80)?; // SEQUENCE; cug-Index, 0 to 32767
    Some(index.iter().fold(0, |n, &b| n << 8 | u32::from(b)))
}

/// The called party of a SETUP from the phone (24.008 s9.3.23.2): skip the type 1 and 2 IEs, find 0x5E (10.5.4.7)
/// among the TLVs, into `num`.
fn called_party(m: &[u8], num: &mut [u8]) {
    let len = m.len();
    let cap = num.len();
    num[0] = 0;
    let mut k = 2usize;
    while k < len {
        let iei = m[k];
        if iei & 0x80 != 0 {
            k += 1; // type 1 or type 2
            continue;
        }
        if k + 1 >= len || k + 2 + usize::from(m[k + 1]) > len {
            return;
        }
        if iei == 0x5E && m[k + 1] >= 1 {
            let mut j = 0usize;
            if (m[k + 2] >> 4) & 7 == 1 && cap > 1 {
                num[j] = b'+';
                j += 1;
            }
            bcd_decode(&m[k + 3..k + 2 + usize::from(m[k + 1])], &mut num[j..]);
            return;
        }
        k += 2 + usize::from(m[k + 1]);
    }
}

impl Vnet {
    /// `VNET cc: <what> (state <name>)`.
    pub(crate) fn cc_say(&self, fx: &mut Effects, what: &str) {
        vlog!(
            self,
            fx,
            "VNET cc: {what} (state {})",
            STATE_NAME[self.call.state as usize]
        );
    }

    /// The connection carrying the call, if it is in use.
    pub(crate) fn call_ded(&self) -> Option<usize> {
        let i = usize::try_from(self.call.ded).ok().filter(|&i| i < DED)?;
        self.ded[i].active.then_some(i)
    }

    /// A CC message on the call's connection: `[TI flag | TI | PD][type] body`.
    pub(crate) fn cc_send(&mut self, ty: u8, body: &[u8]) {
        let Some(di) = self.call_ded() else { return };
        let mut m = [0u8; 64];
        if body.len() + 2 > m.len() {
            return;
        }
        m[0] = if self.call.mt { 0x00 } else { 0x80 } | ((self.call.ti & 7) << 4) | PD_CC;
        m[1] = ty;
        m[2..2 + body.len()].copy_from_slice(body);
        let _ = self.ded[di].l2[0].send(&m[..2 + body.len()]);
    }

    /// DISCONNECT with a Cause IE, 10.5.4.11: coding standard GSM (11), location user (0).
    pub(crate) fn send_disconnect(&mut self, fx: &mut Effects, cause: u8) {
        self.cc_send(cc::DISCONNECT, &[0x02, 0xE0, 0x80 | cause]);
        self.call.state = CallState::Disconnect;
        self.cc_say(fx, "DISCONNECT");
    }

    /// Ends the call: back to null, the channel released unless another call is on it. A text on its way there is
    /// finished first, and its end releases the channel.
    fn call_done(&mut self, fx: &mut Effects, why: &str) {
        let di = self.call_ded();
        if self.call.active_at != 0 && self.now > self.call.active_at {
            let secs = (self.now - self.call.active_at) as f64 / self.machine_hz as f64;
            vout!(self, fx, "NET  call {why} after {secs:.1} s");
        } else {
            vout!(self, fx, "NET  call {why}");
        }
        self.mailbox_done(fx);
        self.call = Call::NONE;
        if let Some(di) = di
            && self.other_call().is_none()
            && self.ded[di].sms == SmsState::Idle
        {
            self.rr_done(fx, di);
        }
    }

    /// The phone never answered the DISCONNECT of a call it hadn't confirmed: the call is over.
    pub(crate) fn call_unanswered(&mut self, fx: &mut Effects) {
        self.call_done(fx, "cleared by the far end");
    }

    fn become_active(&mut self) {
        self.call.state = CallState::Active;
        self.call.active_at = self.now;
        inc(&mut self.n_calls_active);
    }

    // --- to the phone ------------------------------------------------------------------------------------------------

    /// The MS answered paging for the call and is known: SETUP.
    pub(crate) fn cc_mt_setup(&mut self, fx: &mut Effects, di: usize) {
        if self.call.state != CallState::MtPaging {
            self.rr_release(fx, di); // the caller gave up meanwhile
            return;
        }
        self.call.ded = di as i32;
        self.call.ti = 0;
        self.send_setup(fx, false);
    }

    /// SETUP for a call to the phone, one that waits beside another with the waiting tone.
    pub(crate) fn send_setup(&mut self, fx: &mut Effects, waits: bool) {
        // SETUP, 24.008 s9.3.23.1: bearer capability 1 (10.5.4.5: speech, full rate, circuit mode, GSM coding), the
        // signal (10.5.4.23, TV: call waiting tone on), the calling party BCD number (10.5.4.9: international or
        // unknown, ISDN numbering plan).
        let mut b = [0u8; 32];
        let mut k = 0usize;
        b[..3].copy_from_slice(&[0x04, 0x01, 0xA0]);
        k += 3;
        if waits {
            b[k..k + 2].copy_from_slice(&[0x34, 0x07]);
            k += 2;
        }
        let mut num = [0u8; 16];
        let a = ngfxe_gsm::sms::tp_addr(cstr(&self.call.peer), &mut num) as usize;
        if a >= 3 {
            b[k] = 0x5C;
            b[k + 1] = (a - 1) as u8; // TON/NPI and the BCD octets
            k += 2;
            b[k..k + a - 1].copy_from_slice(&num[1..a]);
            k += a - 1;
        }
        self.cc_send(cc::SETUP, &b[..k]);
        self.call.state = CallState::MtPresent;
        self.cc_say(fx, "SETUP");
    }

    // --- from the phone ------------------------------------------------------------------------------------------------

    /// The phone takes back the call it asked for on `di`, before its SETUP.
    pub(crate) fn cc_aborted(&mut self, fx: &mut Effects, di: usize) {
        if self.call.state == CallState::MoInitiated && self.call.ded == di as i32 {
            vout!(self, fx, "NET  the phone gives its call up before it is set up");
            self.call = Call::NONE;
        }
    }

    /// CM service accepted for a call: the MS's SETUP follows.
    pub(crate) fn cc_mo_accepted(&mut self, di: usize) {
        self.call = Call {
            ded: di as i32,
            mt: false,
            state: CallState::MoInitiated,
            ..Call::NONE
        };
    }

    fn on_mo_setup(&mut self, fx: &mut Effects, di: usize, m: &[u8], emergency: bool) {
        if self.call.state != CallState::MoInitiated {
            self.cc_say(fx, "SETUP out of turn");
            return;
        }
        self.call.ti = (m[0] >> 4) & 7;
        if let Some(what) = beyond_speech(m) {
            // refused at once: carried as speech it would ring and be answered, and the phone would wait for a modem
            vout!(
                self,
                fx,
                "NET  the phone starts {what}: this network carries speech alone"
            );
            self.cc_send(cc::RELEASE_COMPLETE, &[0x08, 0x02, 0xE0, 0x80 | cc::CAUSE_NO_BEARER]);
            self.cc_say(fx, "RELEASE COMPLETE");
            return self.call_done(fx, "refused");
        }
        if emergency {
            strcpy(&mut self.call.peer, b"emergency");
        } else {
            called_party(m, &mut self.call.peer);
        }
        vout!(
            self,
            fx,
            "NET  call from the phone to {}{}",
            CStr(if self.call.peer[0] != 0 {
                &self.call.peer
            } else {
                b"(no number)"
            }),
            if hides_number(m) { ", its number hidden" } else { "" }
        );
        if let Some(group) = group_of(m).filter(|_| self.services.is_some() && !emergency) {
            // the subscriber has no such service (22.085), so is in no group
            vout!(
                self,
                fx,
                "NET  the call is for closed user group {group}, and the SIM is in none: refused"
            );
            self.cc_send(cc::RELEASE_COMPLETE, &[0x08, 0x02, 0xE0, 0x80 | cc::CAUSE_NOT_IN_GROUP]);
            self.cc_say(fx, "RELEASE COMPLETE");
            return self.call_done(fx, "refused");
        }
        if !emergency && self.barred_out() {
            self.refuse_barred(fx);
            return self.call_done(fx, "refused");
        }
        // CALL PROCEEDING, then the traffic channel (early assignment).
        self.cc_send(cc::CALL_PROCEEDING, &[]);
        self.call.state = CallState::MoProceeding;
        self.cc_say(fx, "CALL PROCEEDING");
        if self.on_tch(di) {
            self.far_rings(fx); // beside another call
        } else if !self.assign_tch(fx, di) {
            self.send_disconnect(fx, 34); // no circuit available
        }
    }

    /// The connection now runs on the TCH/F `di` (ASSIGNMENT COMPLETE).
    pub(crate) fn cc_assigned(&mut self, fx: &mut Effects, di: usize) {
        self.call.ded = di as i32;
        self.cc_say(fx, "the call is on the TCH/F");
        if self.call.hangup_pending {
            self.call.hangup_pending = false;
            self.send_disconnect(fx, cc::CAUSE_NORMAL_CLEARING);
            return;
        }
        if self.call.state == CallState::MoProceeding {
            self.far_rings(fx);
        }
    }

    /// ALERTING (9.3.1.1): the far end rings, and answers `answer_ms` later; or it is busy.
    fn far_rings(&mut self, fx: &mut Effects) {
        if self.services.is_some() && farend::is_number(&self.call.peer, farend::BUSY_NUMBER) {
            vout!(self, fx, "NET  {} is busy", CStr(&self.call.peer));
            return self.send_disconnect(fx, cc::CAUSE_USER_BUSY);
        }
        self.send_alerting();
        self.call.state = CallState::MoDelivered;
        self.call.answer_at = if self.cell.answer_ms != 0 {
            self.now.wrapping_add(self.ms_ticks(u64::from(self.cell.answer_ms)))
        } else {
            0
        };
        vout!(self, fx, "NET  {} rings", CStr(&self.call.peer));
        self.cc_say(fx, "ALERTING");
    }

    /// The far end's timed action: answering a call from the phone.
    pub(crate) fn far_answers(&mut self, fx: &mut Effects) {
        if self.call.state == CallState::MoDelivered && self.call.answer_at != 0 && self.now >= self.call.answer_at {
            self.cc_send(cc::CONNECT, &[]);
            self.call.state = CallState::ConnectInd;
            vout!(self, fx, "NET  {} answers", CStr(&self.call.peer));
            self.cc_say(fx, "CONNECT");
        }
    }

    // --- clearing ---------------------------------------------------------------------------------------------------

    /// The far end clears the call, whatever state it is in.
    pub(crate) fn far_hangs_up(&mut self, fx: &mut Effects) {
        match self.call.state {
            CallState::Null | CallState::Disconnect | CallState::Release => {} // clearing already
            CallState::MtPaging => {
                self.call = Call::NONE;
                if !self.sms_due() && !self.services_due() {
                    self.page_left = 0;
                }
                vout!(self, fx, "NET  call withdrawn before the phone answered the page");
            }
            _ => {
                vout!(self, fx, "NET  the far end hangs up");
                if let Some(di) = self.call_ded()
                    && self.ded[di].moving_to >= 0
                {
                    self.call.hangup_pending = true; // mid-assignment: when it lands
                    return;
                }
                if let Some(di) = self.call_ded().filter(|&di| !self.on_tch(di)) {
                    self.ded[di].idle_blocks = 0; // the phone's time to answer (`shared_call_waits`)
                }
                self.send_disconnect(fx, cc::CAUSE_NORMAL_CLEARING);
            }
        }
    }

    /// The RELEASE that answers the phone's DISCONNECT, once the connection is cleared ([`CLEARING_MS`]). While the
    /// phone is on its way to the TCH/F it waits: what is sent on the channel it leaves doesn't reach it, and between
    /// the ASSIGNMENT COMMAND and its answer nothing but that procedure's messages is sent (44.018 s3.4.3.1).
    pub(crate) fn releases(&mut self, fx: &mut Effects) {
        let moves = self.call_ded().is_some_and(|di| self.ded[di].moving_to >= 0);
        if self.call.state == CallState::Release
            && self.call.answer_at != 0
            && self.now >= self.call.answer_at
            && !moves
        {
            self.cc_send(cc::RELEASE, &[]); // 9.3.18: no cause needed in answer to a DISCONNECT
            self.call.answer_at = 0;
            self.cc_say(fx, "DISCONNECT -> RELEASE");
        }
    }

    /// The connection carrying the call is gone (released or lost).
    pub(crate) fn cc_lost(&mut self, fx: &mut Effects) {
        if self.call.state == CallState::Null {
            return;
        }
        vout!(self, fx, "NET  call dropped: the channel carrying it was released");
        self.mailbox_done(fx);
        self.call = Call::NONE;
        self.calls_lost();
    }

    // --- messages from the phone -----------------------------------------------------------------------------------------

    /// A CC message from the MS on the connection `di`, about [`Vnet::call`].
    pub(crate) fn cc_l3(&mut self, fx: &mut Effects, di: usize, m: &[u8]) {
        if m.len() < 2 {
            return;
        }
        let mt = m[1] & 0x3F;
        let s = self.call.state;
        match mt {
            cc::SETUP | cc::EMERGENCY_SETUP => return self.on_mo_setup(fx, di, m, mt == cc::EMERGENCY_SETUP),
            cc::CALL_CONFIRMED if s == CallState::MtPresent => {
                self.call.state = CallState::MtConfirmed;
                self.cc_say(fx, "CALL CONFIRMED");
                if self.call_shares(di) {
                    self.ded[di].idle_blocks = 0; // the traffic channel once the text is over (`shared_call_waits`)
                } else if !self.on_tch(di) && !self.assign_tch(fx, di) {
                    self.send_disconnect(fx, 34);
                }
                return;
            }
            cc::ALERTING if s == CallState::MtConfirmed || s == CallState::MtPresent => {
                self.call.state = CallState::MtReceived;
                self.rings();
                vout!(self, fx, "NET  the phone rings (call from {})", CStr(&self.call.peer));
                self.cc_say(fx, "ALERTING");
                return;
            }
            cc::CONNECT if s == CallState::MtReceived || s == CallState::MtConfirmed => {
                self.cc_send(cc::CONNECT_ACK, &[]);
                self.become_active();
                vout!(self, fx, "NET  the phone answers: call active");
                self.far_say(fx);
                self.cc_say(fx, "CONNECT -> CONNECT ACKNOWLEDGE");
                return self.text_beside_call(fx);
            }
            cc::CONNECT_ACK if s == CallState::ConnectInd => {
                self.become_active();
                vout!(self, fx, "NET  call active");
                self.far_say(fx);
                self.cc_say(fx, "CONNECT ACKNOWLEDGE");
                return self.text_beside_call(fx);
            }
            cc::DISCONNECT => {
                let cause = cause_of(m);
                vout!(self, fx, "NET  the phone hangs up (cause {cause})");
                self.turned_away(fx, cause);
                self.call.state = CallState::Release;
                self.call.answer_at = self.now.wrapping_add(self.ms_ticks(CLEARING_MS));
                return;
            }
            cc::RELEASE => {
                self.cc_send(cc::RELEASE_COMPLETE, &[]);
                self.cc_say(fx, "RELEASE -> RELEASE COMPLETE");
                self.call_done(
                    fx,
                    if self.call.state == CallState::Disconnect {
                        "cleared by the far end"
                    } else {
                        "released by the phone"
                    },
                );
                return;
            }
            cc::RELEASE_COMPLETE => {
                self.cc_say(fx, "RELEASE COMPLETE");
                let meant = matches!(cause_of(m), cc::CAUSE_USER_BUSY | cc::CAUSE_REJECTED);
                if s == CallState::MtPresent && self.call_shares(di) && !meant {
                    return self.call_anew(fx, di);
                }
                if self.call.state != CallState::Release {
                    vout!(self, fx, "NET  the phone refuses the call (cause {})", cause_of(m));
                    self.turned_away(fx, cause_of(m));
                }
                self.call_done(
                    fx,
                    if self.call.state == CallState::Release {
                        "cleared by the phone"
                    } else {
                        "refused"
                    },
                );
                return;
            }
            cc::STATUS_ENQUIRY => {
                // STATUS, 9.3.27: cause 30 (response to STATUS ENQUIRY), call state.
                let mut buf = [0x02, 0xE0, 0x80 | 30, state_value(self.call.state), 0, 0, 0];
                let aux = self.aux_states();
                buf[4..].copy_from_slice(&aux.unwrap_or_default());
                self.cc_send(cc::STATUS, &buf[..if aux.is_some() { 7 } else { 4 }]);
                return;
            }
            cc::HOLD | cc::RETRIEVE | cc::FACILITY | cc::START_DTMF | cc::STOP_DTMF if self.services.is_some() => {
                return self.cc_beside(fx, m);
            }
            cc::STATUS => return self.cc_say(fx, "STATUS"),
            _ => {}
        }
        vlog!(
            self,
            fx,
            "VNET cc: message 0x{mt:02X} in state {}, ignored",
            STATE_NAME[self.call.state as usize]
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn causes_are_read_as_c_reads_them() {
        assert_eq!(cause_of(&[0x03, 0x25, 0x02, 0xE0, 0x90]), 16);
        assert_eq!(cause_of(&[0x03, 0x25, 0x03, 0x60, 0x80, 0x91]), 17, "octet 3a present");
        assert_eq!(cause_of(&[0x03, 0x2D, 0x08, 0x02, 0xE0, 0x9F]), 31);
        assert_eq!(cause_of(&[0x03, 0x2D]), 0);
        assert_eq!(state_value(CallState::Active), 0xCA);
    }

    #[test]
    fn a_hidden_number_is_asked_for_by_its_ie() {
        // bearer capability, the called party, then CLIR invocation; and suppression (0xA1) in its place
        let mut m = [0x03, 0x45, 0x04, 0x01, 0xA0, 0x5E, 0x04, 0x81, 0x21, 0x43, 0xF5, 0xA2];
        assert!(hides_number(&m));
        m[11] = 0xA1;
        assert!(!hides_number(&m));
        // the same octet inside another IE is none
        assert!(!hides_number(&[0x03, 0x45, 0x04, 0x01, 0xA2]));
    }

    #[test]
    fn a_data_call_and_a_fax_are_told_from_speech() {
        // the called party after each
        let ask = |bearer: &[u8]| beyond_speech(&[&[0x03, 0x45][..], bearer, &[0x5E, 0x02, 0x81, 0x21]].concat());
        assert_eq!(ask(&[]), None);
        assert_eq!(ask(&[0x04, 0x01, 0xA0]), None);
        assert_eq!(
            ask(&[0x04, 0x04, 0x60, 0x02, 0x00, 0x81]),
            None,
            "speech with its codecs"
        );
        // 9.6 kbit/s to a modem (3.1 kHz audio), to ISDN (unrestricted), a fax
        assert_eq!(
            ask(&[0x04, 0x07, 0xA2, 0xB8, 0x81, 0x21, 0x15, 0x63, 0x80]),
            Some("a data call")
        );
        assert_eq!(ask(&[0x04, 0x01, 0xA1]), Some("a data call"));
        assert_eq!(ask(&[0x04, 0x01, 0xA3]), Some("a fax"));
        // speech and fax by turns: the repeat indicator, then both
        assert_eq!(ask(&[0xD1, 0x04, 0x01, 0xA0, 0x04, 0x01, 0xA3]), Some("a fax"));
        assert_eq!(beyond_speech(&[0x03, 0x45, 0x04]), None);
    }

    #[test]
    fn the_called_party_is_found_among_the_ies() {
        let mut num = [0x55u8; 22];
        called_party(
            &[0x03, 0x45, 0x04, 0x01, 0xA0, 0x5E, 0x04, 0x81, 0x21, 0x43, 0xF5],
            &mut num,
        );
        assert_eq!(cstr(&num), b"12345");
        called_party(&[0x03, 0x45, 0xA1, 0x5E, 0x02, 0x91, 0x21], &mut num);
        assert_eq!(cstr(&num), b"+12");
        called_party(&[0x03, 0x45, 0x04, 0x09], &mut num);
        assert_eq!(num[0], 0);
    }
}
