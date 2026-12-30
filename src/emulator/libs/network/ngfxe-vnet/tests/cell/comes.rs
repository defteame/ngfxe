// SPDX-License-Identifier: MPL-2.0

//! A call that comes while the phone is on a channel for something else: set up there (24.008 §4.5.1.3.1, GSM 04.08
//! §4.5.1.3), beside the text on its way, and paged for where the phone doesn't take it so.

use super::messages::{Halfway, PAGING_RESPONSE, with_services};
use super::*;

use ngfxe_vnet::SmsState;

/// The caller.
const FROM: &[u8] = b"+15559876";
/// A text of three parts.
fn long() -> String {
    "Call me when you are there. ".repeat(14)
}

/// The phone with the first part of a message of three whole, its RP-ACK still to come, and a call for it.
fn comes(cell: &VnetCell) -> Halfway {
    let mut h = Halfway::taking(cell, &long());
    assert_eq!(h.texts(), (0, 3));
    assert!(h.t.n.call_to_ms(&mut h.t.fx, FROM));
    assert_eq!(h.t.n.page_left, 0, "it needs no page");
    h
}

/// The SETUP, on the connection the text is on.
fn setup(h: &mut Halfway) {
    let from = h.fn_;
    let l3 = h.hears();
    assert_eq!(l3[..5], [0x03, 0x05, 0x04, 0x01, 0xA0], "SETUP");
    assert!((h.fn_ - from) / 51 <= 2, "at once");
    assert_eq!(h.t.n.call.state, CallState::MtPresent);
}

/// The phone releases the channel it was told to leave.
fn leaves(h: &mut Halfway) {
    assert_eq!(h.hears(), [0x06, 0x0D, 0x00], "CHANNEL RELEASE");
    h.t.ms_send(0, 0x53, &[], h.fn_ + 15); // DISC
    let mut b = [0u8; 23];
    for _ in 0..3 {
        h.fn_ += 51;
        h.t.dl(UmChan::Sdcch, 1, h.t.sub, h.fn_, &mut b);
    }
}

/// The phone is paged for the call and takes it: its SETUP comes on a connection of its own.
fn paged(h: &mut Halfway) {
    assert_eq!(h.t.n.call.state, CallState::MtPaging, "the caller waits");
    assert_eq!(h.t.n.page_left, CALL_PAGE_TRIES);
    roundtrip(&mut h.t);
    let rach = h.fn_ + 51 * 3 + 5;
    h.t.ms_access(0x80, rach, &PAGING_RESPONSE, &mut h.fn_);
    setup(h);
}

/// The next message on the short messages' link.
fn text_link(h: &mut Halfway) -> Vec<u8> {
    h.t.ms_wait(3, &mut h.fn_).unwrap()
}

/// The call is set up beside the first part, gets its traffic channel once that part is over, and the other two come
/// when the call is up.
#[test]
fn a_call_is_set_up_beside_a_text_on_its_way() {
    let mut h = comes(&VnetCell::default());
    setup(&mut h);
    roundtrip(&mut h.t);
    h.sends(0, &[0x83, 0x08]); // CALL CONFIRMED
    h.hears_nothing(6); // no assignment, which would end the text's link
    roundtrip(&mut h.t);
    h.ends_the_text(None);
    assert_eq!(h.texts(), (1, 2), "the first part is delivered");
    assert_eq!(
        text_link(&mut h),
        [0x09, 0x04],
        "its CP-ACK, before the phone leaves the channel"
    );
    h.t.ms_assignment(&mut h.fn_);
    h.sends_on_tch(&[0x83, 0x01]); // ALERTING
    assert_eq!(h.t.n.call.state, CallState::MtReceived);
    assert_eq!(h.t.n.ded.iter().filter(|d| d.active).count(), 1);
    assert!(
        h.t.n.ded.iter().all(|d| d.sms == SmsState::Idle),
        "the text waits while it rings"
    );
    h.sends_on_tch(&[0x83, 0x47]); // CONNECT
    assert_eq!(h.hears(), [0x03, 0x0F]);
    assert_eq!(h.t.n.call.state, CallState::Active);
    assert!(
        h.t.n.ded.iter().any(|d| d.sms == SmsState::MtLink),
        "and goes on in the call"
    );
    assert_eq!(h.texts(), (1, 2));
    roundtrip(&mut h.t);
}

/// The call has gone before the phone confirmed it, hung up by its caller or turned away as busy: the text goes on.
#[test]
fn a_text_goes_on_after_a_call_that_came_to_nothing() {
    for busy in [false, true] {
        let mut h = comes(&VnetCell::default());
        setup(&mut h);
        if busy {
            h.sends(0, &[0x83, 0x2A, 0x08, 0x02, 0xE0, 0x91]); // RELEASE COMPLETE, cause 17
        } else {
            h.t.n.call_hangup(&mut h.t.fx);
            assert_eq!(h.hears()[..2], [0x03, 0x25], "DISCONNECT");
            h.sends(0, &[0x83, 0x2D]); // RELEASE
            assert_eq!(h.hears(), [0x03, 0x2A], "RELEASE COMPLETE");
        }
        assert_eq!(h.t.n.call.state, CallState::Null);
        h.hears_nothing(3);
        h.ends_the_text(None);
        assert_eq!(text_link(&mut h), [0x09, 0x04]);
        assert_eq!(
            text_link(&mut h)[..2],
            [0x19, 0x01],
            "the second part, on the same connection"
        );
        assert_eq!(h.t.n.page_left, 0);
        roundtrip(&mut h.t);
    }
}

/// The caller hangs up and the phone never says a word about the call: it is over all the same.
#[test]
fn a_call_hung_up_and_never_answered_is_over() {
    let mut h = comes(&VnetCell::default());
    setup(&mut h);
    h.t.n.call_hangup(&mut h.t.fx);
    assert_eq!(h.hears()[..2], [0x03, 0x25]);
    h.hears_nothing(34);
    assert_eq!(h.t.n.call.state, CallState::Null);
    h.ends_the_text(None);
    assert_eq!(text_link(&mut h), [0x09, 0x04]);
    assert_eq!(text_link(&mut h)[..2], [0x19, 0x01]);
}

/// A phone that refuses the SETUP beside a text (cause 98, not compatible with its state), or leaves it unanswered for 34
/// blocks, 8.0 s: the part on its way ends, then the phone is paged for the call, and the rest of the text comes later.
#[test]
fn a_phone_that_does_not_take_it_beside_a_text_is_paged() {
    for refuses in [true, false] {
        let mut h = comes(&VnetCell::default());
        setup(&mut h);
        if refuses {
            h.sends(0, &[0x83, 0x2A, 0x08, 0x02, 0xE0, 0xE2]);
        } else {
            h.hears_nothing(34);
        }
        assert_eq!(h.t.n.call.state, CallState::MtPaging);
        h.ends_the_text(None);
        assert_eq!(text_link(&mut h), [0x09, 0x04]);
        leaves(&mut h);
        paged(&mut h);
        assert_eq!(h.texts(), (1, 2));
        // paged for it, a refusal is the call's end
        h.sends(0, &[0x83, 0x2A, 0x08, 0x02, 0xE0, 0xE2]);
        assert_eq!(h.t.n.call.state, CallState::Null);
    }
}

/// The text's end is overdue after the phone has confirmed the call: the call gets its channel, the text stays held.
#[test]
fn a_call_waits_for_a_text_eight_seconds_at_most() {
    let mut h = comes(&VnetCell::default());
    setup(&mut h);
    h.sends(0, &[0x83, 0x08]);
    h.hears_nothing(33);
    h.t.ms_assignment(&mut h.fn_);
    assert_eq!(h.texts(), (0, 3));
    assert_eq!(h.t.n.call.state, CallState::MtConfirmed);
}

/// The channel is lost before the phone has confirmed the call: it is paged. A call it has confirmed is dropped, as ever.
#[test]
fn a_channel_lost_beside_a_text() {
    for confirmed in [false, true] {
        let mut h = comes(&VnetCell::default());
        setup(&mut h);
        if confirmed {
            h.sends(0, &[0x83, 0x08]);
        }
        h.t.ms_send(0, 0x53, &[], h.fn_ + 15); // DISC on the main link
        let mut b = [0u8; 23];
        for _ in 0..3 {
            h.fn_ += 51;
            h.t.dl(UmChan::Sdcch, 1, h.t.sub, h.fn_, &mut b);
        }
        if confirmed {
            assert_eq!(h.t.n.call.state, CallState::Null);
            assert_eq!(h.t.n.page_left, PAGE_TRIES, "for the text");
        } else {
            paged(&mut h);
        }
    }
}

/// A call that comes while the phone proves who it is waits for that, and is set up then.
#[test]
fn a_call_that_comes_during_the_authentication_is_set_up_after_it() {
    let cell = VnetCell {
        auth: Some(ngfxe_vnet::Auc(a3a8_5a)),
        ..VnetCell::default()
    };
    let mut h = Halfway::answering(&cell, &long());
    assert!(h.t.n.call_to_ms(&mut h.t.fx, FROM));
    assert_eq!((h.t.n.call.state, h.t.n.page_left), (CallState::MtPaging, 0));
    h.proves_itself();
    setup(&mut h);
    // the text's link comes up, and its first part waits for the call
    h.sends(0, &[0x83, 0x08]);
    h.t.ms_assignment(&mut h.fn_);
    assert_eq!(h.texts(), (0, 3));
}

/// A call set up beside a dialogue about the subscriber's services stays on the channel when the dialogue ends, or when
/// the phone takes its request back.
#[test]
fn a_call_beside_a_service_dialogue_outlives_it() {
    for taken_back in [false, true] {
        let mut p = services::Phone::new();
        p.connect();
        assert!(p.t.n.call_to_ms(&mut p.t.fx, FROM));
        assert_eq!(p.hear()[..2], [0x03, 0x05], "SETUP");
        if taken_back {
            p.say(&[0x05, 0x23]); // CM SERVICE ABORT
        } else {
            // interrogateSS of the unconditional divert, answered and over
            p.register(ngfxe_gsm::ss::op::INTERROGATE_SS, &[0x30, 0x03, 0x04, 0x01, 0x21]);
            assert_eq!(p.hear()[1] & 0x3F, 0x2A, "RELEASE COMPLETE");
        }
        p.say(&[0x83, 0x08]); // CALL CONFIRMED
        p.t.ms_assignment(&mut p.fn_);
        assert_eq!(p.t.n.call.state, CallState::MtConfirmed);
    }
}

/// A phone that registers gets its call by a page, as a location update is a specific procedure of its own.
#[test]
fn a_call_that_comes_during_a_registration_is_paged() {
    let mut h = Halfway::taking(&with_services(), &long());
    h.t.ms_restarts(h.fn_ + 51 * 3 + 5);
    h.fn_ += 51 * 40;
    const LUR: [u8; 18] = [
        0x05, 0x08, 0x70, 0x00, 0xF1, 0x10, 0xFF, 0xFE, 0x33, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
    ];
    let rach = h.fn_ + 5;
    h.t.ms_access(0x05, rach, &LUR, &mut h.fn_);
    assert!(h.t.n.call_to_ms(&mut h.t.fx, FROM));
    assert_eq!(h.t.n.call.state, CallState::MtPaging);
    for mt in [0x02, 0x32] {
        assert_eq!(h.hears()[1], mt);
    }
    leaves(&mut h);
    paged(&mut h);
}
