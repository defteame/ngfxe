// SPDX-License-Identifier: MPL-2.0

//! The second call: one waiting beside another, on hold and back, a call from the phone beside its call, the two
//! joined or connected, and calls the subscriber diverts or bars.

use super::services::{NUMBER, Phone, about, both_round_trip};
use super::*;

use ngfxe_bts::speech::{Codec, FarForm};
use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_gsm::ss::{self, Ber, Component, code, op};

/// PAGING RESPONSE.
pub(crate) const PR: [u8; 16] = [
    0x06, 0x27, 0x07, 0x03, 0x33, 0x19, 0xA2, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
];
/// CM SERVICE REQUEST, type 1: a call from the phone.
pub(crate) const CSR_CALL: [u8; 16] = [
    0x05, 0x24, 0x71, 0x03, 0x33, 0x19, 0xA2, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
];
/// DISCONNECT's body for normal clearing.
const NORMAL: [u8; 3] = [0x02, 0xE0, 0x90];
const SERVICES: &str = ngfxe_vnet::services::SECTION.name;
/// What version 1 of the services' section saved for [`with_one_held`]'s question: its length and FNV-1a.
const VERSION_1: (usize, u64) = (559, 0x00B1_CC4A_F626_62EA);

impl Phone {
    /// The network tells `from`'s call; the lines it printed.
    pub(crate) fn called_by(&mut self, from: &[u8]) -> Vec<String> {
        self.t.lines();
        assert!(self.t.n.call_to_ms(&mut self.t.fx, from));
        self.t.lines()
    }

    /// A call control message `ty` with `body` on the transaction whose first octet the phone writes as `tr`.
    pub(crate) fn cc(&mut self, tr: u8, ty: u8, body: &[u8]) {
        self.say(&[&[tr << 4 | 0x03, ty][..], body].concat());
    }

    /// The phone's first call, from +15551234, answered: active on the TCH/F, on the network's transaction 0.
    pub(crate) fn in_a_call(&mut self) {
        self.called_by(b"+15551234");
        self.t.ms_access(0x80, self.rach, &PR, &mut self.fn_);
        self.rach += 51 * 40;
        assert_eq!(self.hear()[..2], [0x03, 0x05], "SETUP");
        self.cc(8, 0x08, &[]);
        let mut f = self.fn_;
        self.t.ms_assignment(&mut f);
        self.fn_ = f;
        self.cc(8, 0x01, &[]);
        self.cc(8, 0x07, &[]);
        assert_eq!(self.hear(), [0x03, 0x0F], "CONNECT ACKNOWLEDGE");
    }

    /// A second call, from +15559999, waits beside [`Phone::in_a_call`]'s: the phone sounds the waiting tone.
    fn one_waits(&mut self) {
        let lines = self.called_by(b"+15559999");
        assert!(lines.iter().any(|l| l.contains("+15559999 waits")), "{lines:?}");
        let setup = self.hear();
        // the network's transaction 1, speech, call waiting tone on (10.5.4.23), the caller's number
        assert_eq!(setup[..9], [0x13, 0x05, 0x04, 0x01, 0xA0, 0x34, 0x07, 0x5C, 0x05]);
        self.cc(9, 0x08, &[0x08, 0x02, 0xE0, 0x91]); // CALL CONFIRMED, user busy
        self.cc(9, 0x01, &[]);
        assert_eq!(self.t.n.n_tch_assign, 1, "on the channel the phone has");
    }

    /// The call waiting is answered and the first put on hold.
    fn two_calls(&mut self) {
        self.in_a_call();
        self.one_waits();
        self.cc(8, 0x18, &[]);
        assert_eq!(self.hear(), [0x03, 0x19], "HOLD ACKNOWLEDGE");
        self.cc(9, 0x07, &[]);
        assert_eq!(self.hear(), [0x13, 0x0F]);
        assert_eq!(self.spoken(), "+15559999");
    }

    /// Whom the phone speaks with.
    fn spoken(&self) -> String {
        String::from_utf8(cstr(&self.t.n.call.peer).to_vec()).unwrap()
    }

    /// The phone hangs up the call on `tr`, which the network writes as `net`.
    fn hangs_up(&mut self, tr: u8, net: u8) {
        self.cc(tr, 0x25, &NORMAL);
        self.t.waits(250);
        assert_eq!(self.hear(), [net << 4 | 0x03, 0x2D], "RELEASE");
        self.cc(tr, 0x2A, &[]);
    }

    /// FACILITY with the operation `what` on `tr`; the answer's component.
    fn facility(&mut self, tr: u8, what: u8) -> Vec<u8> {
        let b = Ber::default().invoke(7, None, what);
        let f = b.done().unwrap();
        self.cc(tr, 0x3A, &[&[f.len() as u8][..], f].concat());
        let l3 = self.hear();
        ss::facility_of(&l3).unwrap_or_else(|| panic!("{l3:02X?}")).to_vec()
    }

    fn channel_released(&mut self) {
        assert_eq!(self.hear(), [0x06, 0x0D, 0x00], "CHANNEL RELEASE");
        assert_eq!(self.t.n.call.state, CallState::Null);
    }

    fn sets(&mut self, what: u8, c: u8, with: &[u8]) {
        self.result(what, &about(c, with));
    }
}

/// A caller waits, is answered with the first call on hold; the two are exchanged, and end one after the other.
#[test]
fn a_waiting_call_is_answered_and_exchanged() {
    let mut p = Phone::new();
    p.two_calls();
    both_round_trip(&mut p.t);

    p.cc(9, 0x18, &[]);
    assert_eq!(p.hear(), [0x13, 0x19]);
    p.cc(8, 0x1C, &[]);
    assert_eq!(p.hear(), [0x03, 0x1D], "RETRIEVE ACKNOWLEDGE");
    assert_eq!(p.spoken(), "+15551234");

    // the call spoken on ends; the one on hold stays, and with it the channel
    p.hangs_up(8, 0);
    assert_eq!(p.spoken(), "+15559999");
    p.cc(9, 0x34, &[]); // STATUS ENQUIRY: active, on hold
    assert_eq!(p.hear(), [0x13, 0x3D, 0x02, 0xE0, 0x9E, 0xCA, 0x24, 0x01, 0x88]);
    p.cc(9, 0x1C, &[]);
    assert_eq!(p.hear(), [0x13, 0x1D]);
    p.t.n.call_hangup(&mut p.t.fx);
    assert_eq!(p.hear(), [0x13, 0x25, 0x02, 0xE0, 0x90], "the far end's DISCONNECT");
    p.cc(9, 0x2D, &[]);
    assert_eq!(p.hear(), [0x13, 0x2A]);
    p.channel_released();
}

/// The host names whose far end hangs up: of two calls the one on hold too, which the network's own choice is not. The
/// status tells both calls and which is on hold; a number no call has is said.
#[test]
fn the_far_end_of_a_number_hangs_up() {
    let mut p = Phone::new();
    p.two_calls();
    let s = p.t.n.status();
    assert_eq!((s.peer, s.held), (&b"+15559999"[..], false));
    let other = s.other.expect("the first call beside it");
    assert_eq!((other.peer, other.held), (&b"+15551234"[..], true));

    p.t.lines();
    p.t.n.call_hangup_of(&mut p.t.fx, b"+15550000");
    assert!(
        p.t.lines()
            .iter()
            .any(|l| l == "NET  no call with +15550000 to hang up")
    );
    p.t.n.call_hangup_of(&mut p.t.fx, b"+15551234");
    assert_eq!(p.hear()[..2], [0x03, 0x25], "DISCONNECT of the call on hold");
    p.cc(8, 0x2D, &[]);
    assert_eq!(p.hear(), [0x03, 0x2A]);
    assert_eq!(p.spoken(), "+15559999");
    assert_eq!(p.t.n.status().other, None);

    p.t.n.call_hangup_of(&mut p.t.fx, b"+15559999");
    assert_eq!(p.hear()[..2], [0x13, 0x25]);
    p.cc(9, 0x2D, &[]);
    assert_eq!(p.hear(), [0x13, 0x2A]);
    p.channel_released();
}

/// The first call is ended to answer the one waiting: no hold, and the channel stays.
#[test]
fn a_waiting_call_follows_the_first() {
    let mut p = Phone::new();
    p.in_a_call();
    p.one_waits();
    p.hangs_up(8, 0);
    assert_eq!(p.spoken(), "+15559999");
    p.cc(9, 0x07, &[]);
    assert_eq!(p.hear(), [0x13, 0x0F]);
    p.hangs_up(9, 1);
    p.channel_released();
}

/// The call waiting is answered while the first is still being cleared: the first gets its RELEASE all the same.
#[test]
fn a_waiting_call_is_answered_before_the_first_is_cleared() {
    let mut p = Phone::new();
    p.in_a_call();
    p.one_waits();
    p.cc(8, 0x25, &NORMAL);
    p.t.waits(100);
    p.cc(9, 0x07, &[]);
    assert_eq!(p.hear(), [0x13, 0x0F], "CONNECT ACKNOWLEDGE");
    assert_eq!(p.spoken(), "+15559999");
    both_round_trip(&mut p.t);
    p.t.waits(150);
    assert_eq!(p.hear(), [0x03, 0x2D], "RELEASE of the first");
    p.cc(8, 0x2A, &[]);
    assert_eq!(p.t.n.status().other, None);
    p.hangs_up(9, 1);
    p.channel_released();
}

/// A call that is gone before its RELEASE is due gets none: the phone's RELEASE COMPLETE came first, or the channel was
/// lost.
#[test]
fn a_call_gone_before_its_release_gets_none() {
    let mut p = Phone::new();
    p.in_a_call();
    p.cc(8, 0x25, &NORMAL);
    p.t.waits(100);
    p.cc(8, 0x2A, &[]);
    p.channel_released();
    p.t.waits(1000);
    assert_eq!(p.hear(), [0u8; 0]);

    let mut p = Phone::new();
    p.in_a_call();
    p.cc(8, 0x25, &NORMAL);
    p.t.waits(100);
    p.t.ms_send(0, 0x53, &[], p.fn_); // DISC
    for _ in 0..12 {
        p.fn_ += 4;
        p.t.dl(UmChan::Facch, 2, 0, p.fn_, &mut [0u8; 23]);
    }
    assert_eq!(p.t.n.call.state, CallState::Null);
    p.t.waits(1000);
    assert_eq!(p.t.n.call.state, CallState::Null);
    assert!(!p.t.n.ded.iter().any(|d| d.active));
}

/// An earlier version's snapshot of a call the phone made and hung up: its RELEASE has gone, and the tick the far end
/// answered at is still with the call. One RELEASE more goes to the phone, and the call ends as ever.
#[test]
fn a_call_an_earlier_version_was_clearing_ends() {
    let mut p = Phone::new();
    p.t.ms_access(0xE0, p.rach, &CSR_CALL, &mut p.fn_);
    assert_eq!(p.hear(), [0x05, 0x21]);
    p.cc(0, 0x05, &[0x04, 0x01, 0xA0, 0x5E, 0x04, 0x81, 0x21, 0x43, 0xF5]);
    assert_eq!(p.hear(), [0x83, 0x02]);
    let mut f = p.fn_;
    p.t.ms_assignment(&mut f);
    p.fn_ = f;
    assert_eq!(p.hear(), [0x83, 0x01], "ALERTING");
    let answered = p.t.n.call.answer_at;
    p.t.waits(3000);
    assert_eq!(p.hear(), [0x83, 0x07], "CONNECT");
    p.cc(0, 0x0F, &[]);
    p.cc(0, 0x25, &NORMAL);
    p.t.waits(250);
    assert_eq!(p.hear(), [0x83, 0x2D], "RELEASE");

    assert!(answered != 0 && answered < p.t.n.now);
    assert_eq!((p.t.n.call.state, p.t.n.call.answer_at), (CallState::Release, 0));
    p.t.n.call.answer_at = answered;
    both_round_trip(&mut p.t);
    p.t.waits(1);
    assert_eq!(p.hear(), [0x83, 0x2D], "once more");
    p.t.waits(1000);
    assert_eq!(p.hear(), [0u8; 0], "and not again");
    // the phone answers both, the second as a call it no longer knows (cause 81)
    p.cc(0, 0x2A, &[]);
    p.cc(0, 0x2A, &[0x08, 0x02, 0xE0, 0xD1]);
    p.channel_released();
    p.t.waits(1000);
    assert_eq!(p.hear(), [0u8; 0]);
}

/// The call waiting is turned away, or gives up; the first goes on. A third caller hears the busy tone.
#[test]
fn a_waiting_call_is_turned_away_or_gives_up() {
    let mut p = Phone::new();
    p.in_a_call();
    p.one_waits();
    let lines = p.called_by(b"+15550000");
    assert!(
        lines.iter().any(|l| l.contains("+15550000 hears the busy tone")),
        "{lines:?}"
    );
    p.cc(9, 0x25, &[0x02, 0xE0, 0x91]);
    p.t.waits(250);
    assert_eq!(p.hear(), [0x13, 0x2D]);
    p.cc(9, 0x2A, &[]);
    assert_eq!(p.spoken(), "+15551234");

    p.one_waits();
    p.t.n.call_hangup(&mut p.t.fx);
    assert_eq!(
        p.hear()[..2],
        [0x13, 0x25],
        "the one waiting gives up, not the one spoken with"
    );
    p.cc(9, 0x2D, &[]);
    assert_eq!(p.hear(), [0x13, 0x2A]);
    p.hangs_up(8, 0);
    p.channel_released();
}

/// A call from the phone beside its call on hold: no second channel; then the two joined, one alone again, and the
/// two connected without the phone.
#[test]
fn a_further_call_joined_and_transferred() {
    let mut p = Phone::new();
    p.in_a_call();
    p.cc(8, 0x18, &[]);
    assert_eq!(p.hear(), [0x03, 0x19]);
    p.say(&CSR_CALL);
    assert_eq!(p.hear(), [0x05, 0x21], "CM SERVICE ACCEPT");
    p.cc(0, 0x05, &[0x04, 0x01, 0xA0, 0x5E, 0x04, 0x81, 0x21, 0x43, 0xF5]);
    assert_eq!(p.hear(), [0x83, 0x02], "CALL PROCEEDING");
    assert_eq!(p.hear(), [0x83, 0x01], "ALERTING");
    assert_eq!(p.t.n.n_tch_assign, 1);
    p.t.n.now += 60 * 26_000_000;
    p.t.n.cc_tick(&mut p.t.fx);
    assert_eq!(p.hear(), [0x83, 0x07], "CONNECT");
    p.cc(0, 0x0F, &[]);
    assert_eq!(p.spoken(), "12345");

    let done = |f: &[u8]| matches!(ss::component(f), Some(Component::Result { id: 7, .. }));
    let f = p.facility(0, op::SPLIT_MPTY);
    assert!(
        matches!(ss::component(&f), Some(Component::Error { id: 7, .. })),
        "not joined yet"
    );
    assert!(done(&p.facility(0, op::BUILD_MPTY)));
    both_round_trip(&mut p.t);
    assert!(done(&p.facility(0, op::SPLIT_MPTY)));
    p.cc(8, 0x1C, &[]);
    assert_eq!(
        p.hear(),
        [0x03, 0x1E, 0x02, 0xE0, 0x9D],
        "RETRIEVE REJECT: the other is spoken on"
    );

    p.cc(0, 0x3A, &{
        let b = Ber::default().invoke(7, None, op::EXPLICIT_CT);
        let f = b.done().unwrap();
        [&[f.len() as u8][..], f].concat()
    });
    let l3 = p.hear();
    assert_eq!(l3[..2], [0x83, 0x25], "DISCONNECT with the result");
    assert_eq!(p.hear()[..2], [0x03, 0x25], "and the other call's");
    p.cc(0, 0x2D, &[]);
    assert_eq!(p.hear(), [0x83, 0x2A]);
    p.cc(8, 0x2D, &[]);
    assert_eq!(p.hear(), [0x03, 0x2A]);
    p.channel_released();
}

/// A tone key is answered with the key.
#[test]
fn a_tone_key_is_answered() {
    let mut p = Phone::new();
    p.in_a_call();
    p.cc(8, 0x35, &[0x2C, b'5']);
    assert_eq!(p.hear(), [0x03, 0x36, 0x2C, b'5']);
    p.cc(8, 0x31, &[]);
    assert_eq!(p.hear(), [0x03, 0x32]);
}

/// With *all calls* diverted the phone is not paged; *if busy* takes a call while waiting is off.
#[test]
fn diverted_calls_do_not_reach_the_phone() {
    let mut p = Phone::new();
    let to = [&[0x83, 0x01, 0x11, 0x84, 0x06][..], &NUMBER].concat();
    p.sets(op::REGISTER_SS, code::CFU, &to);
    let lines = p.called_by(b"+15550000");
    assert!(
        lines
            .iter()
            .any(|l| l.contains("+15550000 goes on to +15551234 (call divert")),
        "{lines:?}"
    );
    assert_eq!((p.t.n.page_left, p.t.n.call.state), (0, CallState::Null));
    p.sets(op::ERASE_SS, code::CFU, &[]);

    p.sets(op::REGISTER_SS, code::CFB, &to);
    p.sets(op::DEACTIVATE_SS, code::CW, &[]);
    p.in_a_call();
    let lines = p.called_by(b"+15550000");
    assert!(lines.iter().any(|l| l.contains("+15550000 goes on to")), "{lines:?}");
    assert_eq!(p.spoken(), "+15551234");
}

/// *If not answered* takes a call that has rung for the seconds set, not before.
#[test]
fn an_unanswered_call_goes_on() {
    let mut p = Phone::new();
    let to = [&[0x83, 0x01, 0x11, 0x84, 0x06][..], &NUMBER, &[0x85, 0x01, 10]].concat();
    p.sets(op::REGISTER_SS, code::CFNRY, &to);
    p.called_by(b"+15550000");
    p.t.ms_access(0x80, p.rach, &PR, &mut p.fn_);
    p.hear();
    p.cc(8, 0x08, &[]);
    let mut f = p.fn_;
    p.t.ms_assignment(&mut f);
    p.fn_ = f;
    p.cc(8, 0x01, &[]);
    let rung = p.t.n.now;
    p.t.n.now = rung + 9 * 26_000_000;
    p.t.n.cc_tick(&mut p.t.fx);
    assert_eq!(p.t.n.call.state, CallState::MtReceived);
    p.t.n.now = rung + 11 * 26_000_000;
    p.t.n.cc_tick(&mut p.t.fx);
    assert!(p.t.lines().iter().any(|l| l.contains("goes on to +15551234")));
    assert_eq!(p.hear(), [0x03, 0x25, 0x02, 0xE0, 0xE6], "DISCONNECT, cause 102");
}

/// A barred call from the phone is refused with a notice that says why; an incoming one never reaches it.
#[test]
fn barred_calls_are_refused() {
    let mut p = Phone::new();
    for c in [code::BAOC, code::BAIC] {
        p.connect();
        p.register(op::ACTIVATE_SS, &services::sequence(&about(c, &[])));
        p.password(0, b"0000");
        p.end();
    }
    let lines = p.called_by(b"+15550000");
    assert!(lines.iter().any(|l| l.contains("the call is refused")), "{lines:?}");
    assert_eq!(p.t.n.page_left, 0);

    p.t.ms_access(0xE0, p.rach, &CSR_CALL, &mut p.fn_);
    assert_eq!(p.hear(), [0x05, 0x21]);
    p.cc(0, 0x05, &[0x04, 0x01, 0xA0, 0x5E, 0x04, 0x81, 0x21, 0x43, 0xF5]);
    let l3 = p.hear();
    assert_eq!(
        l3[..6],
        [0x83, 0x2A, 0x08, 0x02, 0xE0, 0x95],
        "RELEASE COMPLETE, call rejected"
    );
    assert_eq!(l3[6], 0x1C, "with NotifySS");
    p.channel_released();
}

/// The voice mailbox: a caller diverted to it leaves a message, the phone is told by a short message of the waiting group
/// (23.038 s4), hears it when it calls, and is told that none is left.
#[test]
fn a_diverted_caller_leaves_a_message() {
    let mut p = Phone::new();
    let mailbox = [0x81, 0x55, 0x05, 0x01, 0xF3]; // 5550103
    let to = [&[0x83, 0x01, 0x11, 0x84, 0x05][..], &mailbox].concat();
    p.sets(op::REGISTER_SS, code::CFU, &to);
    let lines = p.called_by(b"+15551231");
    let left = "+15551231 leaves a message in the voice mailbox: 1 new voice message";
    assert!(lines.iter().any(|l| l.ends_with(left)), "{lines:?}");
    p.t.n.pump(&mut p.t.fx, 1);
    assert_eq!((p.t.n.mt_n, p.t.n.page_left), (1, PAGE_TRIES));
    both_round_trip(&mut p.t);
    // the coding of an SMS-DELIVER from a number of seven digits
    let coding = |tpdu: &[u8]| {
        assert_eq!(tpdu[1..7], [0x07, 0x81, 0x55, 0x05, 0x01, 0xF3]);
        tpdu[8]
    };
    let tpdu = p.t.ms_take_sms(p.rach);
    assert_eq!(coding(&tpdu), 0xC8, "voicemail, active, not to be stored");
    p.rach += 51 * 80;
    p.t.n.pump(&mut p.t.fx, 2);
    assert_eq!(p.t.n.mt_n, 0, "told once");

    p.t.ms_access(0xE0, p.rach, &CSR_CALL, &mut p.fn_);
    assert_eq!(p.hear(), [0x05, 0x21]);
    p.cc(0, 0x05, &[&[0x04, 0x01, 0xA0, 0x5E, 0x05][..], &mailbox].concat());
    assert_eq!(p.hear(), [0x83, 0x02]);
    let mut f = p.fn_;
    p.t.ms_assignment(&mut f);
    p.fn_ = f;
    assert_eq!(p.hear()[..2], [0x83, 0x01]);
    let mut wants = Vec::new();
    p.t.n.far_wants(FarForm::Frames(Codec::Fr), &mut wants);
    assert_eq!(wants.len(), 2, "the tones and the caller's tune");
    p.t.n.now += 60 * 26_000_000;
    p.t.n.cc_tick(&mut p.t.fx);
    assert_eq!(p.hear(), [0x83, 0x07]);
    p.cc(0, 0x0F, &[]);
    let from = p.t.n.call.active_at;
    p.t.lines();
    // one second of tones, six of "Keypad tones", one of quiet
    p.t.n.now = from + 7 * 26_000_000;
    p.t.n.pump(&mut p.t.fx, 3);
    assert_eq!(p.t.n.call.state, CallState::Active);
    p.t.n.now = from + 8 * 26_000_000;
    p.t.n.pump(&mut p.t.fx, 4);
    assert_eq!(p.hear()[..2], [0x83, 0x25], "the mailbox hangs up");
    p.cc(0, 0x2D, &[]);
    assert_eq!(p.hear(), [0x83, 0x2A]);
    let lines = p.t.lines();
    assert!(
        lines.iter().any(|l| l.ends_with("1 heard, no new voice messages")),
        "{lines:?}"
    );
    p.t.ms_sms_release(&mut p.fn_);

    p.t.n.pump(&mut p.t.fx, 5);
    let tpdu = p.t.ms_take_sms(p.fn_ + 51 * 40 + 5);
    assert_eq!(coding(&tpdu), 0xC0, "voicemail, none waiting");
    p.t.n.pump(&mut p.t.fx, 6);
    assert_eq!(p.t.n.mt_n, 0);
}

/// A call for a closed user group (24.085) is refused at once with cause 87 (user not member of CUG), as the SIM is in
/// none; one that only puts aside a group the network would choose goes on.
#[test]
fn a_call_for_a_closed_user_group_is_refused() {
    // ForwardCUG-Info: the group 1; no preferential group and no outgoing access
    let group: &[u8] = &[0x30, 0x03, 0x80, 0x01, 0x01];
    let none: &[u8] = &[0x30, 0x04, 0x81, 0x00, 0x82, 0x00];
    for (arg, answer) in [
        (group, &[0x83, 0x2A, 0x08, 0x02, 0xE0, 0xD7][..]),
        (none, &[0x83, 0x02][..]),
    ] {
        let mut p = Phone::new();
        p.t.ms_access(0xE0, p.rach, &CSR_CALL, &mut p.fn_);
        assert_eq!(p.hear(), [0x05, 0x21]);
        let invoke = [
            &[
                0xA1,
                6 + arg.len() as u8,
                0x02,
                0x01,
                0x05,
                0x02,
                0x01,
                op::FORWARD_CUG_INFO,
            ][..],
            arg,
        ]
        .concat();
        let setup = [
            &[0x04, 0x01, 0xA0, 0x1C, invoke.len() as u8][..],
            &invoke[..],
            &[0x5E, 0x06],
            &NUMBER,
        ]
        .concat();
        p.cc(0, 0x05, &setup);
        assert_eq!(p.hear(), answer);
    }
}

/// The number that is always busy: the call goes as far as its traffic channel and ends with cause 17 (user busy).
#[test]
fn a_busy_number_is_told_so() {
    let mut p = Phone::new();
    p.t.ms_access(0xE0, p.rach, &CSR_CALL, &mut p.fn_);
    assert_eq!(p.hear(), [0x05, 0x21]);
    p.cc(0, 0x05, &[0x04, 0x01, 0xA0, 0x5E, 0x05, 0x81, 0x55, 0x05, 0x01, 0xF4]);
    assert_eq!(p.hear(), [0x83, 0x02]);
    let mut f = p.fn_;
    p.t.ms_assignment(&mut f);
    p.fn_ = f;
    assert_eq!(p.hear(), [0x83, 0x25, 0x02, 0xE0, 0x91]);
    p.cc(0, 0x2D, &[]);
    assert_eq!(p.hear(), [0x83, 0x2A]);
    assert_eq!(p.t.n.call.state, CallState::Null);
}

/// The services' section with a call waiting, a text the phone has not answered yet and, behind it, a question or
/// another text.
fn with_one_held(ask: bool) -> (Phone, Vec<u8>) {
    let mut p = Phone::new();
    p.in_a_call();
    p.one_waits();
    assert!(p.t.n.ussd_to_ms(&mut p.t.fx, "One moment", false));
    assert!(p.t.n.ussd_to_ms(&mut p.t.fx, "Shall we?", ask));
    let bytes = ngfxe_emu_state::save(SERVICES, p.t.n.services.as_deref_mut().unwrap()).unwrap();
    (p, bytes)
}

/// Version 1 of the section is read as it is: the bytes its code saved here, by their length and FNV-1a, are those saved
/// now, and they load with everything behind the held message in its place.
#[test]
fn the_sections_version_1_loads() {
    let (mut p, bytes) = with_one_held(true);
    assert_eq!((bytes.len(), fnv1a64_of(&bytes)), VERSION_1);
    both_round_trip(&mut p.t);
}

/// The octet of what is held has five values; another is refused, naming the field.
#[test]
fn what_is_held_is_one_octet() {
    let ((_, text), (mut p, mut bytes)) = (with_one_held(false), with_one_held(true));
    let at: Vec<usize> = (0..text.len()).filter(|&i| text[i] != bytes[i]).collect();
    let [at] = at[..] else { panic!("{at:?}") };
    assert_eq!((text.len(), text[at], bytes[at]), (bytes.len(), 0, 1));
    let held = p.t.n.services.as_deref_mut().unwrap();
    for kind in 0..=4 {
        bytes[at] = kind;
        ngfxe_emu_state::load(SERVICES, held, &bytes).unwrap();
        assert_eq!(ngfxe_emu_state::save(SERVICES, held).unwrap(), bytes);
    }
    bytes[at] = 5;
    assert_eq!(
        ngfxe_emu_state::load(SERVICES, held, &bytes).unwrap_err().why,
        "section net.services: field `told.start` reads 5, which is not one of its values"
    );
}
