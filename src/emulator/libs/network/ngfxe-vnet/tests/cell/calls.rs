// SPDX-License-Identifier: MPL-2.0

//! Calls to and from the handset, and the codec assigned.

use super::*;

use ngfxe_bts::speech::Codec;
use ngfxe_gsm::coding::tch_afs::Mode;

/// The network pages for a call, sets it up, assigns the TCH/F; the phone rings and answers; the far end hangs up.
#[test]
fn test_call_to_ms() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    let mut b = [0u8; 23];
    assert!(t.n.call_to_ms(&mut t.fx, b"+15551234"));
    assert!(!t.n.call_to_ms(&mut t.fx, b"+15559999")); // one at a time
    assert!(t.dl(UmChan::Ccch, 0, 6, 51 * 42 + 36, &mut b));
    assert!(b[2] == 0x21 && b[4] == 8); // paged by IMSI

    const PR: [u8; 16] = [
        0x06, 0x27, 0x07, 0x03, 0x33, 0x19, 0xA2, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
    ];
    let mut fn_ = 0;
    t.ms_access(0x80, 51 * 43 + 5, &PR, &mut fn_);
    // SETUP, TI flag 0: speech, and the caller's number.
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3.len() >= 8 && l3[0] == 0x03 && l3[1] == 0x05);
    assert!(l3[2] == 0x04 && l3[3] == 0x01 && l3[4] == 0xA0);
    assert!(l3[5] == 0x5C && l3[7] == 0x91 && l3[8] == 0x51);
    assert_eq!(t.n.call.state, CallState::MtPresent);
    t.ms_i(0, &[0x83, 0x08], fn_ + 15); // CALL CONFIRMED
    t.ms_assignment(&mut fn_);
    t.ms_i(0, &[0x83, 0x01], fn_); // ALERTING
    assert_eq!(t.n.call.state, CallState::MtReceived);
    t.ms_i(0, &[0x83, 0x47], fn_); // CONNECT, N(SD) 1
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3 == [0x03, 0x0F]); // CONNECT ACKNOWLEDGE
    assert_eq!(t.n.call.state, CallState::Active);
    assert_eq!(t.n.n_calls_active, 1);

    // The far end clears: DISCONNECT (normal clearing), the phone's RELEASE, RELEASE COMPLETE, and the channel goes.
    t.n.call_hangup(&mut t.fx);
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3.len() == 5 && l3[0] == 0x03 && l3[1] == 0x25 && l3[2] == 2 && l3[4] == 0x90);
    t.ms_i(0, &[0x83, 0x2D], fn_);
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3 == [0x03, 0x2A]); // RELEASE COMPLETE
    assert_eq!(t.n.call.state, CallState::Null);
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3.len() == 3 && l3[0] == 0x06 && l3[1] == 0x0D); // CHANNEL RELEASE
    t.ms_send(0, 0x53, &[], fn_); // DISC
    let mut gone = false;
    for _ in 0..12 {
        if gone {
            break;
        }
        fn_ += 4;
        let _ = t.dl(UmChan::Facch, 2, 0, fn_, &mut b);
        gone = !t.n.ded[ngfxe_vnet::SUBCH].active && !t.n.ded[0].active && !t.n.ded[1].active;
    }
    assert!(gone);
    roundtrip(&mut t);
}

/// A service the network lacks, asked for on the channel of a call (the 1600 asks for a supplementary service 35
/// seconds after it starts, on whatever connection it has then): refused, and the call goes on there.
#[test]
fn a_service_refused_during_a_call_leaves_the_call_up() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    let mut b = [0u8; 23];
    assert!(t.n.call_to_ms(&mut t.fx, b"+15551234"));
    assert!(t.dl(UmChan::Ccch, 0, 6, 51 * 42 + 36, &mut b));
    const PR: [u8; 16] = [
        0x06, 0x27, 0x07, 0x03, 0x33, 0x19, 0xA2, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
    ];
    let mut fn_ = 0;
    t.ms_access(0x80, 51 * 43 + 5, &PR, &mut fn_);
    let _setup = t.ms_wait(0, &mut fn_).unwrap();
    t.ms_i(0, &[0x83, 0x08], fn_ + 15); // CALL CONFIRMED
    t.ms_assignment(&mut fn_);
    t.ms_i(0, &[0x83, 0x01], fn_); // ALERTING
    t.ms_i(0, &[0x83, 0x47], fn_); // CONNECT, N(SD) 1
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3 == [0x03, 0x0F]); // CONNECT ACKNOWLEDGE
    assert_eq!(t.n.call.state, CallState::Active);

    // CM SERVICE REQUEST, N(SD) 1: supplementary service activation, the 1600's own classmark 2, the IMSI.
    const SS: [u8; 16] = [
        0x05, 0x64, 0x78, 0x03, 0x33, 0x19, 0x81, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
    ];
    t.ms_i(0, &SS, fn_);
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3 == [0x05, 0x22, 32]); // CM SERVICE REJECT: service option not supported
    assert_eq!(t.n.call.state, CallState::Active);
    // The next word on the channel is the far end's DISCONNECT, not a CHANNEL RELEASE.
    t.n.call_hangup(&mut t.fx);
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3.len() == 5 && l3[0] == 0x03 && l3[1] == 0x25, "{l3:02X?}");
}

/// The TCH/F assignment names the codec LLE mode's air settings set: speech full rate version 2 for enhanced full rate,
/// version 3 with a one-mode MultiRate configuration for adaptive multi-rate. HLE mode keeps version 1
/// (`test_call_to_ms`).
#[test]
fn test_call_to_ms_assigns_the_codec() {
    for (codec, mode, set) in [
        (Codec::Efr, 0x21u8, None),
        (Codec::Amr(Mode::Afs12_2), 0x41, Some(0x80u8)),
        (Codec::Amr(Mode::Afs5_9), 0x41, Some(0x04)),
    ] {
        assert_eq!((codec.channel_mode(), codec.amr_set()), (mode, set), "{codec:?}");
        let mut t = T::fresh(None);
        t.n.codec = codec;
        t.register_ms(false, true);
        let mut b = [0u8; 23];
        assert!(t.n.call_to_ms(&mut t.fx, b"+15551234"));
        assert!(t.dl(UmChan::Ccch, 0, 6, 51 * 42 + 36, &mut b));
        const PR: [u8; 16] = [
            0x06, 0x27, 0x07, 0x03, 0x33, 0x19, 0xA2, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
        ];
        let mut fn_ = 0;
        t.ms_access(0x80, 51 * 43 + 5, &PR, &mut fn_);
        let _setup = t.ms_wait(0, &mut fn_).unwrap();
        t.ms_i(0, &[0x83, 0x08], fn_ + 15); // CALL CONFIRMED
        t.ms_assignment(&mut fn_);
        assert_eq!(t.n.n_tch_assign, 1);
    }
}

/// The phone starts a data call: refused at once with cause 65 (bearer service not implemented), no traffic channel
/// given; the next call, of speech, goes on as ever.
#[test]
fn a_data_call_from_the_phone_is_refused_at_once() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    const CSR: [u8; 16] = [
        0x05, 0x24, 0x71, 0x03, 0x33, 0x19, 0xA2, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
    ];
    let mut fn_ = 0;
    t.ms_access(0xE0, 51 * 70 + 5, &CSR, &mut fn_);
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3 == [0x05, 0x21]); // CM SERVICE ACCEPT
    t.ms_i(
        0,
        &[
            0x03, 0x45, 0x04, 0x07, 0xA2, 0xB8, 0x81, 0x21, 0x15, 0x63, 0x80, 0x5E, 0x04, 0x81, 0x21, 0x43, 0xF5,
        ],
        fn_ + 15,
    );
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3 == [0x83, 0x2A, 0x08, 0x02, 0xE0, 0xC1], "{l3:02X?}"); // RELEASE COMPLETE
    assert_eq!((t.n.call.state, t.n.n_tch_assign), (CallState::Null, 0));
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3.len() == 3 && l3[..2] == [0x06, 0x0D], "{l3:02X?}"); // CHANNEL RELEASE
    roundtrip(&mut t);
}

/// The phone calls 12345 and has its CALL PROCEEDING; the ASSIGNMENT COMMAND is on its way to it.
fn calls_out(t: &mut T, fn_: &mut u32) {
    t.register_ms(false, true);
    asks_for_a_call(t, 51 * 70 + 5, fn_);
    const SETUP: [u8; 11] = [0x03, 0x45, 0x04, 0x01, 0xA0, 0x5E, 0x04, 0x81, 0x21, 0x43, 0xF5];
    t.ms_i(0, &SETUP, *fn_ + 15);
    assert_eq!(t.ms_wait(0, fn_).unwrap(), [0x83, 0x02]); // CALL PROCEEDING
}

/// The phone asks for a call in frame `rach`, and the network accepts.
fn asks_for_a_call(t: &mut T, rach: u32, fn_: &mut u32) {
    const CSR: [u8; 16] = [
        0x05, 0x24, 0x71, 0x03, 0x33, 0x19, 0xA2, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
    ];
    t.ms_access(0xE0, rach, &CSR, fn_);
    assert_eq!(t.ms_wait(0, fn_).unwrap(), [0x05, 0x21]); // CM SERVICE ACCEPT
    assert_eq!(t.n.call.state, CallState::MoInitiated);
}

/// The phone's DISCONNECT, normal call clearing: on a call of its own, N(SD) 1.
const HANGS_UP: [u8; 5] = [0x03, 0x65, 0x02, 0xE0, 0x90];

/// The phone hangs up as the network moves it to the traffic channel. The RELEASE waits until it is there: on the
/// channel it leaves it would be lost, and the phone would show the call for the 30 s of its T305.
#[test]
fn a_phone_that_hangs_up_on_its_way_to_the_traffic_channel_is_answered_there() {
    let mut t = T::fresh(None);
    let mut fn_ = 0;
    calls_out(&mut t, &mut fn_);
    t.ms_i(0, &HANGS_UP, fn_ + 15);
    assert_eq!(t.n.call.state, CallState::Release);
    t.waits(400);
    t.ms_assignment(&mut fn_);
    t.waits(5);
    assert_eq!(t.ms_wait(0, &mut fn_).unwrap(), [0x83, 0x2D]); // RELEASE
    t.ms_i(0, &[0x03, 0x2A], fn_); // RELEASE COMPLETE
    assert_eq!(t.n.call.state, CallState::Null);
    assert_eq!(t.ms_wait(0, &mut fn_).unwrap()[..2], [0x06, 0x0D]); // CHANNEL RELEASE
    roundtrip(&mut t);
}

/// The same, but the phone doesn't reach the traffic channel and comes back: it is answered where it is.
#[test]
fn a_phone_that_hangs_up_and_fails_to_move_is_answered_where_it_is() {
    let mut t = T::fresh(None);
    let mut fn_ = 0;
    calls_out(&mut t, &mut fn_);
    t.ms_i(0, &HANGS_UP, fn_ + 15);
    t.waits(400);
    assert_eq!(t.ms_wait(0, &mut fn_).unwrap()[..2], [0x06, 0x2E]); // ASSIGNMENT COMMAND
    t.ms_i(0, &[0x06, 0x2F, 0x6F], fn_ + 15); // ASSIGNMENT FAILURE
    t.waits(5);
    assert_eq!(t.ms_wait(0, &mut fn_).unwrap(), [0x83, 0x2D]); // RELEASE
    t.ms_i(0, &[0x03, 0x2A], fn_ + 15); // RELEASE COMPLETE
    assert_eq!(t.n.call.state, CallState::Null);
    assert_eq!(t.ms_wait(0, &mut fn_).unwrap()[..2], [0x06, 0x0D]); // CHANNEL RELEASE
}

/// The phone asks for a call and takes it back before its SETUP (24.008 s4.5.1.7): the channel is released at once,
/// not after the 10 s of the phone's T3240, and no call is left behind.
#[test]
fn a_call_taken_back_before_its_setup_is_over_at_once() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    let mut fn_ = 0;
    asks_for_a_call(&mut t, 51 * 70 + 5, &mut fn_);
    t.ms_i(0, &[0x05, 0x63], fn_ + 15); // CM SERVICE ABORT, N(SD) 1
    assert_eq!(t.n.call.state, CallState::Null);
    assert_eq!(t.ms_wait(0, &mut fn_).unwrap()[..2], [0x06, 0x0D]); // CHANNEL RELEASE
    roundtrip(&mut t);
}

/// The phone calls: service accepted, SETUP, CALL PROCEEDING, the TCH/F; the far end rings and answers after
/// `answer_ms`; the phone hangs up.
#[test]
fn test_call_from_ms() {
    let c = VnetCell {
        answer_ms: 2000,
        ..VnetCell::default()
    };
    let mut t = T::fresh(Some(&c));
    t.register_ms(false, true);
    const CSR: [u8; 16] = [
        0x05, 0x24, 0x71, 0x03, 0x33, 0x19, 0xA2, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
    ];
    let mut fn_ = 0;
    t.ms_access(0xE0, 51 * 70 + 5, &CSR, &mut fn_);
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3 == [0x05, 0x21]); // CM SERVICE ACCEPT
    assert_eq!(t.n.call.state, CallState::MoInitiated);
    // SETUP, TI 0 flag 0: bearer speech, called party 12345 (unknown).
    t.ms_i(
        0,
        &[0x03, 0x45, 0x04, 0x01, 0xA0, 0x5E, 0x04, 0x81, 0x21, 0x43, 0xF5],
        fn_ + 15,
    );
    assert_eq!(cstr(&t.n.call.peer), b"12345");
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3 == [0x83, 0x02]); // CALL PROCEEDING
    t.ms_assignment(&mut fn_);
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3 == [0x83, 0x01]); // ALERTING: it rings
    assert_eq!(t.n.call.state, CallState::MoDelivered);
    // Nothing before the far end answers; then CONNECT.
    t.n.cc_tick(&mut t.fx);
    assert_eq!(t.n.call.state, CallState::MoDelivered);
    let later = t.n.now + 2 * 26_000_000;
    let _ = t.n.clock(later);
    t.n.cc_tick(&mut t.fx);
    assert_eq!(t.n.call.state, CallState::ConnectInd);
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3 == [0x83, 0x07]); // CONNECT
    t.ms_i(0, &[0x03, 0x0F], fn_);
    assert_eq!(t.n.call.state, CallState::Active);

    // The phone hangs up: DISCONNECT, 250 ms, RELEASE (once), RELEASE COMPLETE. The time left is saved with the call.
    t.ms_i(0, &[0x03, 0x25, 0x02, 0xE0, 0x90], fn_);
    assert_eq!(t.n.call.state, CallState::Release);
    t.waits(249);
    assert_eq!(t.ms_wait(0, &mut fn_).unwrap(), [0u8; 0], "nothing yet");
    roundtrip(&mut t);
    t.waits(1);
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3 == [0x83, 0x2D]); // RELEASE
    t.waits(1000);
    assert_eq!(t.ms_wait(0, &mut fn_).unwrap(), [0u8; 0], "no second one");
    t.ms_i(0, &[0x03, 0x6A], fn_); // RELEASE COMPLETE, N(SD)
    assert_eq!(t.n.call.state, CallState::Null);
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3.len() == 3 && l3[0] == 0x06 && l3[1] == 0x0D); // CHANNEL RELEASE
    roundtrip(&mut t);
}
