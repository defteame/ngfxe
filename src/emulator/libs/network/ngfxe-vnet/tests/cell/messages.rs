// SPDX-License-Identifier: MPL-2.0

//! Text messages to and from the handset.

use super::*;

#[test]
fn test_sms_to_ms() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    let mut b = [0u8; 23];
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi there"));
    // IMSI ...789 mod 16 = 5: paged in CCCH block 1 + 5 of even multiframes only; every other block is the fill.
    assert!(t.dl(UmChan::Ccch, 0, 6, 51 * 41 + 36, &mut b));
    assert_eq!(b[4], 0x01);
    assert!(t.dl(UmChan::Ccch, 0, 5, 51 * 42 + 32, &mut b));
    assert_eq!(b[4], 0x01);
    assert!(t.dl(UmChan::Ccch, 0, 6, 51 * 42 + 36, &mut b));
    assert!(b[0] == 0x31 && b[1] == 0x06 && b[2] == 0x21 && b[4] == 8);
    assert!(b[5] == 0x09 && b[12] == 0x98); // the IMSI
    assert_eq!(t.n.n_page, 1);

    // PAGING RESPONSE: CKSN 7, classmark 2, the IMSI.
    const PR: [u8; 16] = [
        0x06, 0x27, 0x07, 0x03, 0x33, 0x19, 0xA2, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
    ];
    let mut fn_ = 0;
    t.ms_access(0x80, 51 * 43 + 5, &PR, &mut fn_);
    assert_eq!(t.n.page_left, 0);
    // The network sets up SAPI 3, then sends CP-DATA with RP-DATA (network to MS) carrying the SMS-DELIVER.
    assert_eq!(t.ms_wait(3, &mut fn_), Err(()), "the network's SABM on SAPI 3");
    let l3 = t.ms_wait(3, &mut fn_).unwrap();
    let n = l3.len();
    assert!(n > 30 && l3[0] == 0x09 && l3[1] == 0x01 && usize::from(l3[2]) == n - 3);
    assert_eq!(l3[3], 0x01); // RP-DATA n->ms
    let mut num = [0u8; 24];
    let oa = sms::addr_decode(&l3[5..], false, &mut num) as usize;
    assert_eq!(cstr(&num), b"+15550100"); // the SMSC
    assert_eq!(l3[5 + oa], 0); // no destination
    let tp = &l3[5 + oa + 2..];
    assert_eq!(tp[0], 0x04); // SMS-DELIVER
    assert_eq!(sms::addr_decode(&tp[1..8], true, &mut num), 6);
    assert_eq!(cstr(&num), b"+15551234");
    let mut text = [0u8; 20];
    assert_eq!(tp[16], 8);
    ie::gsm7_unpack(&tp[17..], 0, 8, &mut text);
    assert_eq!(cstr(&text), b"Hi there");
    // CP-ACK, then RP-ACK in CP-DATA (TI flag set: the network's transaction).
    t.ms_i(3, &[0x89, 0x04], fn_ + 15);
    fn_ += 51;
    let rpack = [0x89, 0x01, 0x02, 0x02, l3[4]];
    t.ms_i(3, &rpack, fn_ + 15);
    let l3 = t.ms_wait(3, &mut fn_).unwrap();
    assert!(l3 == [0x09, 0x04]); // CP-ACK
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3.len() == 3 && l3[0] == 0x06 && l3[1] == 0x0D); // CHANNEL RELEASE
    assert_eq!(t.n.n_sms_mt, 1);
    assert_eq!(t.n.mt_n, 0);
    roundtrip(&mut t);
}

#[test]
fn test_sms_from_ms() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    // CM SERVICE REQUEST, short message service, classmark 2, the IMSI.
    const CSR: [u8; 16] = [
        0x05, 0x24, 0x74, 0x03, 0x33, 0x19, 0xA2, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
    ];
    let mut fn_ = 0;
    t.ms_access(0xE0, 51 * 50 + 5, &CSR, &mut fn_);
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3 == [0x05, 0x21]); // CM SERVICE ACCEPT
    // The MS sets up SAPI 3 and sends RP-DATA (MS to network) carrying an SMS-SUBMIT to 12345, "Test", in two
    // segments.
    let mut b = [0u8; 23];
    t.ms_send(3, 0x3F, &[], fn_ + 15);
    fn_ += 51;
    assert!(t.dl(UmChan::Sdcch, 1, 0, fn_, &mut b));
    assert!(b[0] == 0x0D && b[1] == 0x73); // UA on SAPI 3
    t.ms[1] = MsLink::new();
    const CPDATA: [u8; 28] = [
        0x09, 0x01, 0x19, // CP-DATA, TI 0
        0x00, 0x2A, 0x00, 0x05, 0x91, 0x51, 0x55, 0x10, 0x00, // RP-DATA, MR 0x2A, SMSC
        0x0F, 0x11, 0x07, 0x05, 0x81, 0x21, 0x43, 0xF5, 0x00, 0x00, 0xA7, 0x04, 0xD4, 0xF2, 0x9C, 0x0E,
    ];
    let mut off = 0;
    while off < CPDATA.len() {
        let seg = (CPDATA.len() - off).min(20);
        let mut f = [0x2Bu8; 23];
        f[0] = 0x0D;
        f[1] = (t.ms[1].vr << 5) | (t.ms[1].vs << 1);
        f[2] = ((seg as u8) << 2) | if off + seg < CPDATA.len() { 0x02 } else { 0 } | 0x01;
        f[3..3 + seg].copy_from_slice(&CPDATA[off..off + seg]);
        t.ul(UmChan::Sdcch, 1, 0, fn_ + 15, &f);
        t.ms[1].vs = (t.ms[1].vs + 1) & 7;
        fn_ += 51;
        off += 20;
    }
    assert_eq!(t.n.n_sms_mo, 1);
    // CP-ACK and the service centre's RP-ACK, both with the TI flag set.
    let l3 = t.ms_wait(3, &mut fn_).unwrap();
    assert!(l3 == [0x89, 0x04]);
    let l3 = t.ms_wait(3, &mut fn_).unwrap();
    assert!(l3 == [0x89, 0x01, 2, 0x03, 0x2A]);
    t.ms_i(3, &[0x09, 0x04], fn_ + 15);
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3.len() == 3 && l3[0] == 0x06 && l3[1] == 0x0D); // CHANNEL RELEASE

    roundtrip(&mut t);

    // A service the network does not offer (supplementary service activation) is refused: cause 32.
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    const SS: [u8; 16] = [
        0x05, 0x24, 0x78, 0x03, 0x33, 0x19, 0xA2, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
    ];
    t.ms_access(0xE0, 51 * 60 + 5, &SS, &mut fn_);
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3[0] == 0x05 && l3[1] == 0x22 && l3[2] == 32);
    roundtrip(&mut t);
}

/// Reads the subscriber's paging block (CCCH block 6 of the even multiframes) `n` times from multiframe `mf`, the page
/// in each, never answering; returns the next multiframe after them.
fn pages_unanswered(t: &mut T, mf: u32, n: u32) -> u32 {
    let mut b = [0u8; 23];
    for i in 0..n {
        assert!(t.dl(UmChan::Ccch, 0, 6, 51 * (mf + 2 * i) + 36, &mut b));
        assert!(b[0] == 0x31 && b[1] == 0x06 && b[2] == 0x21 && b[4] == 8, "the page");
    }
    mf + 2 * n
}

/// A page heard eight times and never answered marks the subscriber not reachable (TS 23.040's MNRF); the service
/// centre retries after 30 s, 60 s and 120 s of the network's clock, not a step before, then holds the message until
/// the phone is next seen.
#[test]
fn an_unanswered_page_is_tried_again_by_the_service_centre() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    let hz = 26_000_000u64;
    let mut now = 1_000 * hz;
    let _ = t.n.clock(now);
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi"));
    assert_eq!(t.n.page_left, PAGE_TRIES);
    let mut mf = 42;
    for (k, s) in SC_RETRY_S.iter().enumerate() {
        mf = pages_unanswered(&mut t, mf, PAGE_TRIES);
        assert_eq!(t.n.page_left, 0);
        assert!(t.n.mnrf, "marked not reachable");
        assert_eq!(t.n.sc_retry_at, now + s * hz, "the service centre's try {} due", k + 1);
        t.n.pump(&mut t.fx, now + s * hz - 1);
        assert_eq!(t.n.page_left, 0, "not a step before its time");
        now += s * hz;
        let _ = t.n.clock(now);
        t.n.pump(&mut t.fx, now);
        assert_eq!(
            t.n.page_left,
            PAGE_TRIES,
            "the service centre's try {}: paged again",
            k + 1
        );
        assert_eq!(t.n.sc_tries, k as u32 + 1);
        assert_eq!(t.n.sc_retry_at, 0);
    }
    // after the third try: held until the phone is next seen
    pages_unanswered(&mut t, mf, PAGE_TRIES);
    assert!(t.n.mnrf && t.n.sc_retry_at == 0 && t.n.page_left == 0);
    t.n.pump(&mut t.fx, now + 1_000 * hz);
    assert_eq!(t.n.page_left, 0, "no fourth try");
    assert_eq!(t.n.mt_n, 1, "the message held");
    roundtrip(&mut t);
}

/// A call is paged for longer than a message, as long as the paging cycles of 15 s, also where a message's page is out
/// already; then it is given up, and counted.
#[test]
fn a_call_is_paged_for_fifteen_seconds() {
    assert_eq!(CALL_PAGE_TRIES, 31);
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    assert!(t.n.call_to_ms(&mut t.fx, b"+15551234"));
    let mf = pages_unanswered(&mut t, 42, CALL_PAGE_TRIES - 1);
    assert_eq!((t.n.call.state, t.n.status().calls_lost), (CallState::MtPaging, 0));
    let mf = pages_unanswered(&mut t, mf, 1);
    assert_eq!((t.n.call.state, t.n.status().calls_lost), (CallState::Null, 1));
    assert_eq!(t.n.page_left, 0);

    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi"));
    let mf = pages_unanswered(&mut t, mf, 3);
    assert_eq!(t.n.page_left, PAGE_TRIES - 3);
    assert!(t.n.call_to_ms(&mut t.fx, b"+15551234"));
    pages_unanswered(&mut t, mf, CALL_PAGE_TRIES);
    assert_eq!((t.n.call.state, t.n.status().calls_lost), (CallState::Null, 2));
    assert!(t.n.mnrf, "and the message waits for the service centre");
    roundtrip(&mut t);
}

/// The phone's next contact on the circuit side (here a CM SERVICE REQUEST to send a message) alerts the service
/// centre: the subscriber is unmarked, the retries reset, and the held message paged for once the channel is released.
#[test]
fn the_phones_next_contact_alerts_the_service_centre() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    let _ = t.n.clock(1_000 * 26_000_000);
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi"));
    pages_unanswered(&mut t, 42, PAGE_TRIES);
    assert!(t.n.mnrf && t.n.sc_retry_at != 0);
    // `test_sms_from_ms`'s CM SERVICE REQUEST.
    const CSR: [u8; 16] = [
        0x05, 0x24, 0x74, 0x03, 0x33, 0x19, 0xA2, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
    ];
    let mut fn_ = 0;
    t.ms_access(0xE0, 51 * 80 + 5, &CSR, &mut fn_);
    let l3 = t.ms_wait(0, &mut fn_).unwrap();
    assert!(l3 == [0x05, 0x21]); // CM SERVICE ACCEPT
    assert!(!t.n.mnrf, "the service centre alerted");
    assert_eq!((t.n.sc_retry_at, t.n.sc_tries), (0, 0));
    assert_eq!(t.n.mt_n, 1, "the message still held, for the page after this channel");
    roundtrip(&mut t);
}

/// What an SMS-DELIVER from +15551234 carries: its text, and the header of a longer text's part. Whether more
/// messages wait ([`more`]) is the caller's to check.
pub(super) fn delivered(tpdu: &[u8]) -> (String, Option<[u8; 6]>) {
    assert_eq!(tpdu[0] & !(0x40 | sms::TP_MMS), 0x00, "SMS-DELIVER");
    let mut num = [0u8; 24];
    let a = sms::addr_decode(&tpdu[1..], true, &mut num) as usize;
    assert_eq!(cstr(&num), b"+15551234");
    let header = (tpdu[0] & 0x40 != 0).then(|| tpdu[a + 11..a + 17].try_into().unwrap());
    // read as the phone's own messages are, an SMS-SUBMIT with the same address, protocol, coding and user data
    let mut submit = vec![0x01 | (tpdu[0] & 0x40), 0];
    submit.extend_from_slice(&tpdu[1..a + 3]);
    submit.extend_from_slice(&tpdu[a + 10..]);
    let s = sms::submit_decode(&submit).unwrap();
    (String::from_utf8(cstr(&s.text).to_vec()).unwrap(), header)
}

/// Whether an SMS-DELIVER says more messages wait: TP-More-Messages-to-Send clear (23.040 s9.2.3.2).
fn more(tpdu: &[u8]) -> bool {
    tpdu[0] & sms::TP_MMS == 0
}

/// A text of more than one message goes in parts, all on one connection, each on the network's next transaction with
/// TP-More-Messages-to-Send clear on all but the last, and each under the standard's header (23.040 s9.2.3.24.1): the
/// text's reference, its parts and this one's number. The next text has another reference.
#[test]
fn a_long_text_goes_in_parts() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    let plain: String = ('a'..='z').cycle().take(310).collect();
    let other: String = "Їжак 😀 ".chars().cycle().take(100).collect();
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", &plain));
    assert_eq!(t.n.mt_n, 3, "153, 153 and 4 characters");
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", &other));
    assert_eq!(t.n.mt_n, 5, "114 units of UCS-2: 67 and the rest");
    // the parts held are saved and restored like any message
    let mut twin = Vnet::new(&NetConfig::new(t.n.cell, 26_000_000));
    round_trip_bytes(ngfxe_vnet::SECTION.name, &mut t.n, &mut twin);
    assert_eq!(twin.mt, t.n.mt);

    let mut tpdus = t.ms_take_batch(51 * 43 + 5, 5).into_iter();
    let mut references = Vec::new();
    for (text, of) in [(&plain, 3), (&other, 2)] {
        let mut whole = String::new();
        let mut reference = None;
        for seq in 1..=of {
            let tpdu = tpdus.next().unwrap();
            assert_eq!(more(&tpdu), tpdus.len() > 0, "more messages wait but after the last");
            let (part, header) = delivered(&tpdu);
            let [len, iei, n, r, parts, at] = header.unwrap();
            assert_eq!((len, iei, n, parts, at), (5, 0x00, 3, of, seq));
            assert_eq!(*reference.get_or_insert(r), r, "one reference for the text");
            whole.push_str(&part);
        }
        assert_eq!(whole, *text);
        references.push(reference);
    }
    assert_ne!(references[0], references[1]);
    assert_eq!((t.n.mt_n, t.n.n_sms_mt), (0, 5));
    roundtrip(&mut t);
}

/// A text for a port (23.040 s9.2.3.24.4): each of its messages names the port, a text of one message by itself and a
/// longer one's parts before their place in it. It comes from the same port. Port 0 is none.
#[test]
fn a_text_for_a_port_names_it() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    let long: String = ('a'..='z').cycle().take(153).collect();
    assert!(t.n.port_to_ms(&mut t.fx, b"+15551234", 5000, "Hi"));
    assert!(t.n.port_to_ms(&mut t.fx, b"+15551234", 5001, &long));
    assert_eq!(t.n.mt_n, 3, "one, and 146 characters and the rest");
    assert!(!t.n.port_to_ms(&mut t.fx, b"+15551234", 0, "Hi"));
    assert_eq!(t.n.mt_n, 3);
    let tpdus = t.ms_take_batch(51 * 43 + 5, 3);
    // TP-UDL and TP-UD after TP-OA (one octet, eight for the number), TP-PID, TP-DCS and TP-SCTS
    let ud = |i: usize| {
        assert_eq!(tpdus[i][0] & 0x40, 0x40, "TP-UDHI");
        &tpdus[i][17..]
    };
    assert_eq!(ud(0)[..9], [0x06, 0x05, 0x04, 0x13, 0x88, 0x13, 0x88, 0xC8, 0x34]);
    for (i, seq) in [(1, 1), (2, 2)] {
        assert_eq!(
            ud(i)[..10],
            [0x0B, 0x05, 0x04, 0x13, 0x89, 0x13, 0x89, 0x00, 0x03, ud(1)[9]]
        );
        assert_eq!(ud(i)[10..12], [2, seq]);
    }
    roundtrip(&mut t);
}

/// A phone that loses what is for its programs until they are up ([`Handset::port_wait_s`]): what the service centre
/// holds for them when the phone registers from off waits that long, with what comes for them meanwhile, and a text for
/// the phone's user goes at once. A push asked for meanwhile does not end the wait, and a page that goes unanswered is
/// tried again at its end. A save during it loads into a network built the same way, which pages at the same pump.
/// Nothing for them, no wait: the service centre's state stays as it is. A phone that loses nothing is sent all at
/// once.
///
/// [`Handset::port_wait_s`]: ngfxe_vnet::Handset::port_wait_s
#[test]
fn what_came_for_a_program_while_the_phone_was_off_waits_until_it_is_up() {
    let hz = 26_000_000u64;
    let mut t = T::with(&programs_up_after(0, false));
    assert!(card(&mut t) && push(&mut t));
    t.register_ms(false, true);
    assert_eq!(
        (t.n.page_left, t.n.sc_retry_at),
        (PAGE_TRIES, 0),
        "it loses none: all at once"
    );

    // nothing held: no wait, until something comes for a program before they are up; after that it goes at once
    for (at, begins) in [(0, true), (14, true), (15, false)] {
        for comes in [card, push] {
            let mut t = T::with(&programs_up_after(15, false));
            assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi"));
            t.register_ms(false, true);
            assert_eq!((t.n.page_left, t.n.sc_retry_at, t.n.sc_tries), (PAGE_TRIES, 0, 0));
            t.ms_take_sms(51 * 43 + 5);
            let _ = t.n.clock(at * hz);
            assert_eq!(t.n.status().programs_wait, begins, "{at} s after it registered");
            assert!(comes(&mut t));
            let want = if begins { (0, 15 * hz) } else { (PAGE_TRIES, 0) };
            assert_eq!((t.n.page_left, t.n.sc_retry_at), want, "{at} s after it registered");
            if begins {
                t.n.pump(&mut t.fx, 15 * hz - 1);
                assert_eq!(t.n.page_left, 0);
                t.n.pump(&mut t.fx, 15 * hz);
                assert_eq!((t.n.page_left, t.n.sc_retry_at, t.n.sc_tries), (PAGE_TRIES, 0, 0));
            }
            roundtrip_with(&mut t, 15);
        }
    }

    // a text's page unanswered meanwhile: the wait's end is its next try
    let mut t = T::with(&programs_up_after(15, false));
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi") && push(&mut t));
    t.register_ms(false, true);
    let up = t.n.sc_retry_at;
    assert_eq!((t.n.page_left, up), (PAGE_TRIES, 15 * hz), "for the text");
    pages_unanswered(&mut t, 42, PAGE_TRIES);
    assert_eq!((t.n.page_left, t.n.mnrf, t.n.sc_retry_at), (0, false, up));
    t.n.pump(&mut t.fx, up);
    assert_eq!((t.n.page_left, t.n.sc_tries), (PAGE_TRIES, 0));

    let mut t = T::with(&programs_up_after(15, false));
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi"));
    assert!(card(&mut t) && push(&mut t));
    t.register_ms(false, true);
    assert_eq!(
        t.ms_take_sms(51 * 43 + 5)[0],
        0x04,
        "the text for its user, and no more yet"
    );
    assert!(push(&mut t) && card(&mut t));
    assert_eq!((t.n.mt_n, t.n.page_left, t.n.sc_retry_at), (2, 0, 15 * hz));

    // off in the middle of it, and on again: the wait begins anew
    t.n.sub.registered = false;
    let at = 40 * hz;
    let _ = t.n.clock(at);
    t.n.pump(&mut t.fx, at);
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (0, 0), "not paged while it is off");
    t.location_update(90);
    let up = at + 15 * hz;
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (0, up));

    let mut twin = Vnet::new(&programs_up_after(15, false));
    let sn = ngfxe_emu_state::save(ngfxe_vnet::SECTION.name, &mut t.n).unwrap();
    let sa = ngfxe_emu_state::save(ngfxe_vnet::ota::state::SECTION.name, t.n.ota.as_deref_mut().unwrap()).unwrap();
    ngfxe_emu_state::load(ngfxe_vnet::SECTION.name, &mut twin, &sn).unwrap();
    ngfxe_emu_state::load(
        ngfxe_vnet::ota::state::SECTION.name,
        twin.ota.as_deref_mut().unwrap(),
        &sa,
    )
    .unwrap();
    for n in [&mut twin, &mut t.n] {
        n.pump(&mut t.fx, up - 1);
        assert_eq!(n.page_left, 0, "not a step before its time");
        n.pump(&mut t.fx, up);
        assert_eq!((n.page_left, n.sc_retry_at, n.sc_tries), (PAGE_TRIES, 0, 0));
    }
    let _ = t.n.clock(up);
    let held = t.n.mt_n + t.n.ota.as_deref().unwrap().q_n;
    let tpdus = t.ms_take_batch(51 * 143 + 5, held as u8);
    assert!(
        tpdus.iter().rev().skip(1).all(|m| m[0] == 0x40),
        "all on one connection"
    );
    assert_eq!((t.n.mt_n, t.n.ota.as_deref().unwrap().q_n, t.n.page_left), (0, 0, 0));

    // on, and only its location told: no wait
    t.location_update(190);
    assert_eq!(t.n.sc_retry_at, 0);
    assert!(card(&mut t));
    assert_eq!(t.n.page_left, PAGE_TRIES);
    roundtrip(&mut t);
}

/// The operator's settings after the first registration keep their own wait on a phone that loses what is for its
/// programs until they are up, and what comes for them in that wait goes out with the settings; on any other phone it
/// ends the wait, as before. One marked not reachable that registers again is sent nothing for its programs before they
/// are up either.
#[test]
fn what_comes_for_a_program_in_the_welcome_s_wait_goes_with_the_settings() {
    let hz = 26_000_000u64;
    for (wait, left) in [(15, 0), (0, PAGE_TRIES)] {
        let mut t = T::with(&programs_up_after(wait, true));
        t.register_ms(false, true);
        assert_eq!((t.n.page_left, t.n.sc_retry_at, t.n.sc_tries), (0, 15 * hz, 0));
        assert!(push(&mut t));
        assert_eq!(t.n.page_left, left, "a wait of {wait} s");
        if wait != 0 {
            assert!(card(&mut t));
            assert_eq!((t.n.page_left, t.n.sc_retry_at), (0, 15 * hz));
            assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi"));
            assert_eq!(
                (t.n.page_left, t.n.sc_retry_at),
                (PAGE_TRIES, 15 * hz),
                "at once, before the card"
            );
            assert_eq!(delivered(&t.ms_take_sms(51 * 43 + 5)), (String::from("Hi"), None));
            assert_eq!((t.n.mt_n, t.n.page_left), (1, 0));
            t.n.pump(&mut t.fx, 15 * hz);
            assert_eq!((t.n.page_left, t.n.sc_retry_at), (PAGE_TRIES, 0));
        }
    }

    // a card that came before the first registration waits with the settings, and as long as they do
    let mut t = T::with(&programs_up_after(5, true));
    assert!(card(&mut t));
    t.register_ms(false, true);
    assert_eq!((t.n.page_left, t.n.sc_retry_at, t.n.sc_tries), (0, 15 * hz, 0));

    let mut t = T::with(&programs_up_after(15, false));
    t.register_ms(false, true);
    let _ = t.n.clock(20 * hz);
    assert!(card(&mut t));
    pages_unanswered(&mut t, 42, PAGE_TRIES);
    assert!(t.n.mnrf, "its battery taken out");
    t.n.sub.registered = false;
    t.location_update(90);
    assert_eq!((t.n.mnrf, t.n.page_left, t.n.sc_retry_at), (false, 0, 35 * hz));
    t.n.pump(&mut t.fx, 35 * hz);
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (PAGE_TRIES, 0));
}

/// A phone whose programs are up later than the operator sends its first settings gets those when they are up, and the
/// log says that they are held until then. So is what is sent for its programs meanwhile, by hand too, and all of it
/// goes in its order. The texts for its user go at once, in theirs. Off and on again before that, the wait begins anew.
#[test]
fn the_first_settings_wait_for_programs_that_take_longer() {
    let hz = 26_000_000u64;
    let held = "NET  what is for the phone's programs is held until they are up";
    let mut t = T::with(&NetConfig {
        lines: Lines {
            trace: false,
            host: true,
        },
        ..programs_up_after(70, true)
    });
    t.register_ms(false, true);
    let settings = t.n.ota.as_deref().unwrap().q_n;
    assert!(settings != 0);
    assert_eq!((t.n.page_left, t.n.sc_retry_at, t.n.sc_tries), (0, 70 * hz, 0));
    assert_eq!(t.lines().last().unwrap(), &format!("{held}, 70 s from now"));
    let _ = t.n.clock(30 * hz);
    t.n.pump(&mut t.fx, 30 * hz);
    assert!(card(&mut t) && push(&mut t));
    assert!(t.n.settings_to_ms(&mut t.fx, None));
    let lines = t.lines();
    assert_eq!(
        lines.iter().filter(|l| **l == format!("{held}, 40 s from now")).count(),
        3,
        "{lines:#?}"
    );
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (0, 70 * hz));
    for text in ["One", "Two"] {
        assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", text));
    }
    let texts = t.ms_take_batch(51 * 43 + 5, 2);
    assert_eq!(texts.iter().map(|m| delivered(m).0).collect::<Vec<_>>(), ["One", "Two"]);
    assert_eq!((t.n.mt_n, t.n.page_left, t.n.sc_retry_at), (1, 0, 70 * hz));
    roundtrip_with(&mut t, 70);

    // off, and on again 60 s after the first time
    t.n.sub.registered = false;
    assert!(
        !t.n.status().programs_wait,
        "nothing waits for the programs of a phone that is off"
    );
    let _ = t.n.clock(60 * hz);
    t.location_update(143);
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (0, 130 * hz));
    t.n.pump(&mut t.fx, 130 * hz - 1);
    assert_eq!(t.n.page_left, 0);
    let _ = t.n.clock(130 * hz);
    t.lines();
    t.n.pump(&mut t.fx, 130 * hz);
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (PAGE_TRIES, 0));
    assert_eq!(
        t.lines(),
        ["NET  what is held for the phone's programs goes out, 70 s after it registered"]
    );
    let all = 1 + t.n.ota.as_deref().unwrap().q_n as u8;
    t.ms_take_batch(51 * 243 + 5, all);
    assert_eq!((t.n.mt_n, t.n.ota.as_deref().unwrap().q_n, t.n.page_left), (0, 0, 0));

    // left on: the settings go out by themselves at the wait's end
    let mut t = T::with(&programs_up_after(70, true));
    t.register_ms(false, true);
    t.n.pump(&mut t.fx, 70 * hz - 1);
    assert_eq!(t.n.page_left, 0);
    t.n.pump(&mut t.fx, 70 * hz);
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (PAGE_TRIES, 0));
}

/// A new phone's programs may take longer than on its later starts ([`Handset::first_settings_s`]): the settings the
/// operator sends by itself wait that long after the first registration, and whatever else is for its programs goes
/// behind them, what was held before the phone registered too. Each kind keeps its order, and the texts for its user go
/// at once. Switched off and on again before it has had them, the phone gets that wait anew; once it has, or where the
/// operator sends none by itself, only the shorter one counts. A save during the wait goes on in a network built alike.
///
/// [`Handset::first_settings_s`]: ngfxe_vnet::Handset::first_settings_s
#[test]
fn a_new_phone_s_first_settings_wait_longer_and_go_first() {
    let hz = 26_000_000u64;
    let from = |t: &mut T, s: u64| {
        let _ = t.n.clock(s * hz);
        t.n.pump(&mut t.fx, s * hz);
    };
    let new_phone = |settings| {
        let mut c = programs_up_after(45, settings);
        c.handset.first_settings_s = 120;
        c
    };
    // what goes on one connection, from the page in multiframe `mf`
    let taken = |t: &mut T, mf: u32| -> Vec<&'static str> {
        let held = t.n.mt_n + t.n.ota.as_deref().unwrap().q_n;
        let all = t.ms_take_batch(51 * mf + 5, held as u8);
        assert!(all.iter().rev().skip(1).all(|m| more(m)) && !more(all.last().unwrap()));
        all.iter().map(|m| kind(m)).collect()
    };

    // held before it first registers, and sent while it starts
    let mut t = T::with(&new_phone(true));
    assert!(push(&mut t) && card(&mut t));
    t.register_ms(false, true);
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (0, 120 * hz));
    from(&mut t, 50);
    assert!(card(&mut t) && push(&mut t));
    assert_eq!(
        (t.n.page_left, t.n.sc_retry_at),
        (0, 120 * hz),
        "not before the settings"
    );
    assert!(t.n.status().programs_wait);
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi"));
    assert_eq!(kind(&t.ms_take_sms(51 * 43 + 5)), "text");
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (0, 120 * hz));
    let mut twin = Vnet::new(&new_phone(true));
    round_trip_bytes(ngfxe_vnet::SECTION.name, &mut t.n, &mut twin);
    from(&mut t, 119);
    assert_eq!(t.n.page_left, 0);
    from(&mut t, 120);
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (PAGE_TRIES, 0));
    let mut order = taken(&mut t, 93);
    order.dedup();
    assert_eq!(order, ["settings", "card", "service"]);
    assert_eq!((t.n.mt_n, t.n.ota.as_deref().unwrap().q_n, t.n.page_left), (0, 0, 0));

    // it has had them: off and on again, what is held for its programs waits 45 s
    t.n.sub.registered = false;
    from(&mut t, 200);
    assert!(card(&mut t));
    t.location_update(143);
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (0, 245 * hz));

    // off and on again inside the wait, and once more after it: 120 s from each
    let mut t = T::with(&new_phone(true));
    t.register_ms(false, true);
    for (at, mf) in [(100, 43), (300, 93)] {
        t.n.sub.registered = false;
        from(&mut t, at);
        assert_eq!(t.n.page_left, 0);
        t.location_update(mf);
        assert_eq!((t.n.page_left, t.n.sc_retry_at), (0, (at + 120) * hz), "on at {at} s");
        from(&mut t, at + 50);
        assert!(card(&mut t));
        assert_eq!((t.n.page_left, t.n.sc_retry_at), (0, (at + 120) * hz));
    }
    from(&mut t, 420);
    // the phone refuses the first part: the cards stay behind the settings, for their tries and after
    let mut fn_ = t.ms_sms_connect(51 * 143 + 5);
    assert_eq!(
        kind(&t.ms_sms_one(&mut fn_, 0, Some(ngfxe_vnet::ota::RP_NOT_READY))),
        "settings"
    );
    t.ms_sms_release(&mut fn_);
    assert_eq!((t.n.page_left, t.n.sc_retry_at, t.n.mt_n), (0, 450 * hz, 2));
    from(&mut t, 450);
    let mut order = taken(&mut t, 193);
    order.dedup();
    assert_eq!(order, ["settings", "card"]);

    // the operator sends none by itself: settings sent by hand wait as everything does
    let mut t = T::with(&new_phone(false));
    t.register_ms(false, true);
    from(&mut t, 10);
    assert!(card(&mut t) && t.n.settings_to_ms(&mut t.fx, None));
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (0, 45 * hz));
    from(&mut t, 45);
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (PAGE_TRIES, 0));
}

/// What an SMS-DELIVER of these tests is, by its sender, its coding and its header.
fn kind(tpdu: &[u8]) -> &'static str {
    let digits = usize::from(tpdu[1]);
    match (digits, tpdu[0] & 0x40 != 0, tpdu[4 + digits.div_ceil(2)]) {
        (4, _, ngfxe_vnet::ota::DCS) => "settings",
        (4, ..) => "service",
        (_, true, _) => "card",
        (_, false, _) => "text",
    }
}

/// [`roundtrip`] for a network of [`programs_up_after`], whose saved state is one built with the same wait.
fn roundtrip_with(t: &mut T, port_wait_s: u8) {
    let mut twin = Vnet::new(&programs_up_after(port_wait_s, false));
    round_trip_bytes(ngfxe_vnet::SECTION.name, &mut t.n, &mut twin);
}

/// The operator's network for a phone whose programs are up `port_wait_s` after it registers, sending its settings at
/// the first registration or not.
fn programs_up_after(port_wait_s: u8, settings: bool) -> NetConfig {
    NetConfig {
        handset: ngfxe_vnet::Handset {
            port_wait_s,
            ..ngfxe_vnet::Handset::default()
        },
        ..NetConfig::new(
            VnetCell {
                internet: ngfxe_emu_core::net_options::Internet::Operator,
                settings,
                ..VnetCell::default()
            },
            26_000_000,
        )
    }
}

/// A business card for the phone, by its port.
fn card(t: &mut T) -> bool {
    t.n.port_to_ms(&mut t.fx, b"+15551234", 9204, "BEGIN:VCARD")
}

/// A service message for the phone's browser.
fn push(t: &mut T) -> bool {
    t.n.service_to_ms(&mut t.fx, false, "http://wap.operator/", "News")
}

impl T {
    /// A LOCATION UPDATING REQUEST from multiframe `mf`, accepted, and the channel given back.
    pub(super) fn location_update(&mut self, mf: u32) {
        const LUR: [u8; 18] = [
            0x05, 0x08, 0x70, 0x00, 0xF1, 0x10, 0xFF, 0xFE, 0x33, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
        ];
        let mut fn_ = 0;
        self.ms_access(0x05, 51 * mf + 5, &LUR, &mut fn_);
        for mt in [0x02, 0x32] {
            assert_eq!(self.ms_wait(0, &mut fn_).unwrap()[1], mt, "accepted, told the time");
        }
        self.ms_sms_release(&mut fn_);
    }
}

/// A flash text is one of class 0 (23.038 s4), in either alphabet and in each part of a longer one. An ordinary text
/// and one for a port have no class.
#[test]
fn a_flash_text_says_its_class() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    let long: String = ('a'..='z').cycle().take(161).collect();
    assert!(t.n.flash_to_ms(&mut t.fx, b"+15551234", "Hi"));
    assert!(t.n.flash_to_ms(&mut t.fx, b"+15551234", "Їжак"));
    assert!(t.n.flash_to_ms(&mut t.fx, b"+15551234", &long));
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi"));
    assert!(t.n.port_to_ms(&mut t.fx, b"+15551234", 5000, "Hi"));
    assert_eq!(t.n.mt_n, 6);
    let tpdus = t.ms_take_batch(51 * 43 + 5, 6);
    // TP-DCS after TP-OA (one octet, seven for the number) and TP-PID
    let dcs: Vec<u8> = tpdus.iter().map(|t| t[8]).collect();
    assert_eq!(dcs, [0x10, 0x18, 0x10, 0x10, 0x00, 0x00]);
    assert_eq!(delivered(&tpdus[0]), (String::from("Hi"), None));
    roundtrip(&mut t);
}

/// A flash text is for the phone's user: it goes as the phone registers, while what is for the phone's programs waits
/// until they are up ([`Handset::port_wait_s`]). One that comes behind such a message goes before it, as any text does.
///
/// [`Handset::port_wait_s`]: ngfxe_vnet::Handset::port_wait_s
#[test]
fn a_flash_text_does_not_wait_for_the_phone_s_programs() {
    let hz = 26_000_000u64;
    let flash = |t: &mut T| t.n.flash_to_ms(&mut t.fx, b"+15551234", "Hi");
    let mut t = T::with(&programs_up_after(15, false));
    assert!(flash(&mut t) && card(&mut t));
    t.register_ms(false, true);
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (PAGE_TRIES, 15 * hz));
    let first = t.ms_take_sms(51 * 43 + 5);
    assert_eq!((first[8], t.n.mt_n, t.n.page_left), (0x10, 1, 0), "the card waits");
    assert!(flash(&mut t));
    assert_eq!((t.n.mt_n, t.n.page_left), (2, PAGE_TRIES), "before the card");
    assert_eq!(t.ms_take_sms(51 * 93 + 5)[8], 0x10);
    assert_eq!((t.n.mt_n, t.n.page_left), (1, 0), "the card waits");
    t.n.pump(&mut t.fx, 15 * hz);
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (PAGE_TRIES, 0));
    let _ = t.n.clock(15 * hz);
    assert_ne!(t.ms_take_sms(51 * 143 + 5)[8], 0x10);
    assert_eq!(t.n.mt_n, 0);
}

/// A text from a name: the phone is told the name as the text's originator (23.040 s9.1.2.5, alphanumeric).
#[test]
fn a_text_may_come_from_a_name() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    assert!(t.n.sms_to_ms(&mut t.fx, b"MyBank", "Your code is 1234"));
    let tpdu = t.ms_take_sms(51 * 43 + 5);
    assert_eq!(
        tpdu[1..4],
        [11, 0xD0, 0xCD],
        "11 half-octets, alphanumeric, then 'M' and the first bit of 'y'"
    );
    let mut num = [0u8; 24];
    let a = sms::addr_decode(&tpdu[1..], true, &mut num) as usize;
    assert_eq!((a, cstr(&num)), (8, &b"MyBank"[..]));
    roundtrip(&mut t);
}

/// A text of one message outside ASCII: in the default alphabet where it has the characters, else in UCS-2, and no
/// header.
#[test]
fn a_text_goes_in_the_alphabet_it_needs() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    let mut rach = 51 * 43 + 5;
    for (text, dcs) in [("Grüße: 5 €", 0x00), ("Привіт 😀", 0x08), ("[ok]", 0x00)] {
        assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", text));
        assert_eq!(t.n.mt_n, 1);
        let tpdu = t.ms_take_sms(rach);
        rach += 51 * 40;
        assert!(!more(&tpdu), "no more messages waiting");
        assert_eq!(tpdu[8], dcs, "TP-DCS of {text:?}");
        assert_eq!(delivered(&tpdu), (String::from(text), None));
    }
    roundtrip(&mut t);
}

/// The phone refuses a part (RP-ERROR, cause 95) on the connection that brought the one before: the rest of that text is
/// not sent and the network releases the channel; what is held after it goes on the next page.
#[test]
fn a_refused_part_takes_the_rest_of_its_text_along() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", &"a".repeat(400)));
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi"));
    assert_eq!(t.n.mt_n, 4);
    let mut fn_ = t.ms_sms_connect(51 * 43 + 5);
    let tpdu = t.ms_sms_one(&mut fn_, 0, None);
    assert!(more(&tpdu));
    assert_eq!(delivered(&tpdu).1.map(|h| h[5]), Some(1));
    let tpdu = t.ms_sms_one(&mut fn_, 1, Some(95));
    assert_eq!(delivered(&tpdu).1.map(|h| h[5]), Some(2));
    t.ms_sms_release(&mut fn_);
    assert_eq!((t.n.mt_n, t.n.n_sms_mt), (1, 1), "the third part is gone too");
    assert_eq!(delivered(&t.ms_take_sms(51 * 123 + 5)), (String::from("Hi"), None));
    roundtrip(&mut t);
}

/// The time at `s` seconds, and what the network does then.
fn at(t: &mut T, s: u64) {
    let _ = t.n.clock(s * 26_000_000);
    t.n.pump(&mut t.fx, s * 26_000_000);
}

/// The head of the queue taken from the page in multiframe `mf`, refused with `cause`.
fn refuses(t: &mut T, mf: u32, cause: u8) -> Vec<u8> {
    assert_eq!(t.n.page_left, PAGE_TRIES, "paged");
    let mut fn_ = t.ms_sms_connect(51 * mf + 5);
    let tpdu = t.ms_sms_one(&mut fn_, 0, Some(cause));
    t.ms_sms_release(&mut fn_);
    tpdu
}

/// Saves the network's two sections with the service centre's messages into one built alike, which goes on for it.
fn go_on_from_a_save(t: &mut T, c: &NetConfig) {
    let mut twin = Vnet::new(c);
    let sn = ngfxe_emu_state::save(ngfxe_vnet::SECTION.name, &mut t.n).unwrap();
    let sa = ngfxe_emu_state::save(ngfxe_vnet::ota::state::SECTION.name, t.n.ota.as_deref_mut().unwrap()).unwrap();
    ngfxe_emu_state::load(ngfxe_vnet::SECTION.name, &mut twin, &sn).unwrap();
    let ota = twin.ota.as_deref_mut().unwrap();
    ngfxe_emu_state::load(ngfxe_vnet::ota::state::SECTION.name, ota, &sa).unwrap();
    let _ = twin.clock(t.n.now);
    t.n = twin;
}

/// A phone without room for a text (RP cause 22): the text is kept, tried again after each of [`SC_RETRY_S`], and then
/// held until the phone says that it has room (RP-SMMA, 24.011 s7.3.2), which gets its RP-ACK. It arrives once. A save
/// at any time of it goes on in a network built alike, the log says each step, and the phone's word with nothing held
/// changes nothing.
#[test]
fn a_text_without_room_is_kept_until_there_is_some() {
    let c = NetConfig {
        lines: Lines {
            trace: false,
            host: true,
        },
        ..programs_up_after(0, false)
    };
    let mut t = T::with(&c);
    t.register_ms(false, true);
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi"));
    t.lines();
    let mut now = 100;
    for (i, wait) in SC_RETRY_S.into_iter().enumerate() {
        at(&mut t, now);
        assert_eq!(delivered(&refuses(&mut t, 43 + 40 * i as u32, 22)).0, "Hi");
        assert_eq!(
            (t.n.mt_n, t.n.page_left, t.n.sc_retry_at),
            (1, 0, (now + wait) * 26_000_000)
        );
        let line =
            format!("NET  sms refused by the phone: no room (RP cause 22); the service centre tries again in {wait} s");
        assert_eq!(t.lines().last(), Some(&line));
        go_on_from_a_save(&mut t, &c);
        at(&mut t, now + wait - 1);
        assert_eq!(t.n.page_left, 0);
        now += wait;
    }
    at(&mut t, now);
    refuses(&mut t, 43 + 40 * 3, 22);
    assert!(
        t.lines()
            .iter()
            .any(|l| l.ends_with("the service centre holds it until the phone has room")),
    );
    go_on_from_a_save(&mut t, &c);
    at(&mut t, now + 5000);
    assert_eq!((t.n.mt_n, t.n.page_left, t.n.sc_retry_at), (1, 0, 0));
    t.ms_says_room(51 * 243 + 5);
    assert!(
        t.lines()
            .iter()
            .any(|l| l == "NET  the phone has room for messages again")
    );
    assert_eq!((t.n.page_left, t.n.sc_tries), (PAGE_TRIES, 0));
    assert_eq!(delivered(&t.ms_take_sms(51 * 283 + 5)).0, "Hi");
    assert_eq!((t.n.mt_n, t.n.n_sms_mt, t.n.page_left), (0, 1, 0));
    // with nothing held, or with a text on its way for another reason
    t.ms_says_room(51 * 343 + 5);
    assert_eq!((t.n.page_left, t.n.sc_retry_at, t.n.sc_tries), (0, 0, 0));
}

/// A phone that is still starting refuses a text with cause 111, a protocol error by the standard: such a text is kept
/// for the three tries, then dropped. One for a program is dropped at once, as a phone that never takes it says the same;
/// so is a text refused with any other cause. What is behind a dropped one goes.
#[test]
fn a_text_the_phone_isn_t_ready_for_is_tried_three_times() {
    let c = programs_up_after(0, false);
    let mut t = T::with(&c);
    t.register_ms(false, true);
    for text in ["One", "Two"] {
        assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", text));
    }
    let mut now = 100;
    for (i, wait) in SC_RETRY_S.into_iter().enumerate() {
        at(&mut t, now);
        assert_eq!(delivered(&refuses(&mut t, 43 + 40 * i as u32, 111)).0, "One");
        assert_eq!(
            (t.n.mt_n, t.n.page_left, t.n.sc_retry_at),
            (2, 0, (now + wait) * 26_000_000)
        );
        now += wait;
    }
    at(&mut t, now);
    refuses(&mut t, 43 + 40 * 3, 111);
    assert_eq!(
        (t.n.mt_n, t.n.sc_retry_at, t.n.sc_tries),
        (1, 0, 0),
        "dropped, and the next one goes"
    );
    assert_eq!(delivered(&refuses(&mut t, 243, 95)).0, "Two");
    assert_eq!((t.n.mt_n, t.n.page_left), (0, 0), "dropped at once");
    assert!(card(&mut t));
    refuses(&mut t, 283, 111);
    assert_eq!((t.n.mt_n, t.n.page_left, t.n.sc_retry_at), (0, 0, 0), "dropped at once");
}

/// A kept text goes before a newer one, which sends it again at once, and a long text's parts stay together. After the
/// last try, too, a new text has it tried again. Settings and what else the service centre pushes go beside it: they are
/// refused and kept for themselves.
#[test]
fn what_is_kept_goes_again_with_what_is_sent_later_in_its_order() {
    let c = programs_up_after(0, false);
    let mut t = T::with(&c);
    t.register_ms(false, true);
    let long = "a".repeat(400);
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", &long));
    let mut fn_ = t.ms_sms_connect(51 * 43 + 5);
    t.ms_sms_one(&mut fn_, 0, None);
    let second = delivered(&t.ms_sms_one(&mut fn_, 1, Some(22)));
    t.ms_sms_release(&mut fn_);
    assert_eq!(second.1.map(|h| h[5]), Some(2));
    assert_eq!((t.n.mt_n, t.n.page_left), (2, 0), "its second part and the third");
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi"));
    assert_eq!(delivered(&refuses(&mut t, 93, 22)), second, "again, before the new one");
    assert_eq!((t.n.mt_n, t.n.page_left), (3, 0));

    // a push goes beside it, and is kept for itself
    let mut now = 200;
    at(&mut t, now);
    assert_eq!(delivered(&refuses(&mut t, 143, 22)), second);
    assert!(push(&mut t));
    assert_eq!(
        delivered(&refuses(&mut t, 183, 22)),
        second,
        "the text is tried again with it"
    );
    assert_eq!(t.n.page_left, PAGE_TRIES, "and then the push");
    assert_eq!(kind(&refuses(&mut t, 223, 22)), "service");
    assert_eq!((t.n.mt_n, t.n.ota.as_deref().unwrap().q_n, t.n.page_left), (3, 1, 0));
    go_on_from_a_save(&mut t, &c);

    // nothing taken in any try: both wait for the phone's word
    let mut mf = 263;
    while t.n.sc_retry_at != 0 {
        now = t.n.sc_retry_at / 26_000_000;
        at(&mut t, now);
        assert_eq!(delivered(&refuses(&mut t, mf, 22)), second);
        assert_eq!(kind(&refuses(&mut t, mf + 40, 22)), "service");
        mf += 80;
    }
    at(&mut t, now + 1000);
    assert_eq!((t.n.mt_n, t.n.ota.as_deref().unwrap().q_n, t.n.page_left), (3, 1, 0));
    go_on_from_a_save(&mut t, &c);
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "Last"));
    assert_eq!(delivered(&refuses(&mut t, mf, 22)), second, "a new text has it tried");
    assert_eq!(kind(&t.ms_take_sms(51 * (mf + 40) + 5)), "service", "taken this time");
    assert_eq!((t.n.mt_n, t.n.ota.as_deref().unwrap().q_n, t.n.page_left), (4, 0, 0));
    t.ms_says_room(51 * (mf + 90) + 5);
    let all = t.ms_take_batch(51 * (mf + 130) + 5, 4);
    let got: Vec<_> = all.iter().map(|m| delivered(m)).collect();
    assert_eq!((&got[0], got[1].1.map(|h| h[5])), (&second, Some(3)));
    assert_eq!((got[2].0.as_str(), got[3].0.as_str()), ("Hi", "Last"));
    assert_eq!((t.n.mt_n, t.n.page_left, t.n.sc_tries), (0, 0, 0));
}

/// A phone that was off and registers gets its three tries anew, the first after 30 s; the update it makes from time to
/// time changes nothing. A text refused while the service centre waits for the phone's programs is tried by its own
/// times, and those programs' messages go by theirs, whichever ends first.
#[test]
fn a_kept_text_and_what_waits_for_the_programs_keep_their_own_times() {
    let hz = 26_000_000u64;
    let c = programs_up_after(45, false);
    let mut t = T::with(&c);
    assert!(card(&mut t) && push(&mut t) && t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi"));
    t.register_ms(false, true);
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (PAGE_TRIES, 45 * hz));
    at(&mut t, 5);
    assert_eq!(delivered(&refuses(&mut t, 43, 22)).0, "Hi");
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (0, 35 * hz));
    assert!(t.n.status().programs_wait);
    go_on_from_a_save(&mut t, &c);
    at(&mut t, 35);
    refuses(&mut t, 83, 22);
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (0, 95 * hz));
    at(&mut t, 44);
    assert_eq!(t.n.page_left, 0);
    at(&mut t, 45);
    assert_eq!(
        (t.n.page_left, t.n.sc_retry_at),
        (PAGE_TRIES, 95 * hz),
        "the programs are up"
    );
    assert_eq!(
        kind(&t.ms_take_sms(51 * 123 + 5)),
        "service",
        "the card stays behind the text"
    );
    assert_eq!((t.n.mt_n, t.n.page_left, t.n.sc_retry_at), (2, 0, 95 * hz));

    // off and on again, with a push more
    t.n.sub.registered = false;
    at(&mut t, 200);
    assert!(push(&mut t));
    t.location_update(173);
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (0, 230 * hz));
    at(&mut t, 230);
    // taken now: the card and the push wait on for the programs
    assert_eq!(delivered(&t.ms_take_sms(51 * 223 + 5)).0, "Hi");
    assert_eq!((t.n.mt_n, t.n.page_left, t.n.sc_retry_at), (1, 0, 245 * hz));
    go_on_from_a_save(&mut t, &c);
    at(&mut t, 244);
    assert_eq!(t.n.page_left, 0);
    at(&mut t, 245);
    let both = t.ms_take_batch(51 * 263 + 5, 2);
    assert_eq!([kind(&both[0]), kind(&both[1])], ["card", "service"]);

    // refused within the wait for the first settings of a phone whose programs lose nothing: those go at their time
    let mut t = T::with(&programs_up_after(0, true));
    t.register_ms(false, true);
    assert_eq!(t.n.sc_retry_at, 15 * hz);
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi"));
    refuses(&mut t, 43, 22);
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (0, 30 * hz));
    at(&mut t, 15);
    assert_eq!((t.n.page_left, t.n.sc_retry_at), (PAGE_TRIES, 30 * hz));
    let parts = t.n.ota.as_deref().unwrap().q_n as u8;
    assert!(
        t.ms_take_batch(51 * 83 + 5, parts)
            .iter()
            .all(|m| kind(m) == "settings")
    );
    at(&mut t, 30);
    assert_eq!(delivered(&t.ms_take_sms(51 * 133 + 5)).0, "Hi");
    assert_eq!((t.n.mt_n, t.n.page_left, t.n.sc_retry_at), (0, 0, 0));
}

/// A phone that keeps a text for want of room and answers no page any more is marked not reachable, as any is, and is
/// sent the text when it is seen again.
#[test]
fn a_kept_text_s_phone_that_goes_silent_is_not_reachable() {
    let mut t = T::with(&programs_up_after(0, false));
    t.register_ms(false, true);
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi"));
    refuses(&mut t, 43, 22);
    at(&mut t, 30);
    pages_unanswered(&mut t, 90, PAGE_TRIES);
    assert!(t.n.mnrf && t.n.mt_n == 1);
    t.location_update(190);
    assert_eq!(
        (t.n.mnrf, t.n.page_left, t.n.sc_retry_at, t.n.sc_tries),
        (false, PAGE_TRIES, 0, 0)
    );
    assert_eq!(delivered(&t.ms_take_sms(51 * 243 + 5)).0, "Hi");
}

/// What the service centre does not take: a text of more messages than [`PARTS_MAX`], one it has no room for, and one
/// from no number. It says which, and holds nothing of it.
#[test]
fn the_service_centre_says_why_it_does_not_take_a_text() {
    let mut t = T::telling();
    let longest = "a".repeat(153 * PARTS_MAX);
    let no = |t: &mut T, from: &str, text: &str, why: &str| {
        let held = t.n.mt_n;
        t.lines();
        assert!(!t.n.sms_to_ms(&mut t.fx, from.as_bytes(), text));
        assert_eq!(t.n.mt_n, held);
        assert_eq!(t.lines(), [format!("NET  sms for the phone from {from}: {why}")]);
    };
    no(&mut t, "+15551234", &format!("{longest}a"), "the text is too long");
    no(&mut t, "Sam€1", "Hi", "that is neither a number nor a name");
    for _ in 0..2 {
        assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", &longest));
    }
    no(&mut t, "+15551234", &longest, "the service centre is full");
    assert!(
        t.n.sms_to_ms(&mut t.fx, b"+15551234", "Hi"),
        "room for a short one still"
    );
}

/// The phone's SMS-SUBMIT to 12345 of `part` in UCS-2, `place` in its text: the reference, the parts, its number.
fn part_from_the_phone(place: [u8; 3], part: &str) -> Vec<u8> {
    let [reference, of, seq] = place;
    let ud: Vec<u8> = part.encode_utf16().flat_map(u16::to_be_bytes).collect();
    // TP-UDHI, no validity period; the header's six octets count in TP-UDL
    let mut tpdu = vec![0x41, 0x07, 0x05, 0x81, 0x21, 0x43, 0xF5, 0x00, 0x08, ud.len() as u8 + 6];
    tpdu.extend_from_slice(&[5, 0, 3, reference, of, seq]);
    tpdu.extend_from_slice(&ud);
    tpdu
}

/// A text the phone sends with a delivery report asked for (TP-SRR) gets one on the next connection: an
/// SMS-STATUS-REPORT with the text's reference and number, its time twice (taken and received) and the status 0. A text
/// that asks for none gets none, and neither does any text without the subscriber's services.
#[test]
fn a_delivery_report_follows_the_text_that_asks_for_one() {
    let submit = |srr: u8| {
        let mut m = vec![0x11 | srr, 0x07, 0x05, 0x81, 0x21, 0x43, 0xF5];
        m.extend_from_slice(&[0x00, 0x00, 0xA7, 0x04, 0xD4, 0xF2, 0x9C, 0x0E]);
        m
    };
    let mut t = T::telling();
    t.register_ms(false, true);
    t.ms_send_sms(51 * 43 + 5, &submit(0x20));
    assert_eq!(t.n.mt_n, 0, "no report without the services");

    t.n.services = Some(Box::default());
    t.ms_send_sms(51 * 83 + 5, &submit(0));
    assert_eq!(t.n.mt_n, 0, "none asked for");
    t.ms_send_sms(51 * 123 + 5, &submit(0x20));
    assert_eq!(t.n.mt_n, 1);
    roundtrip(&mut t);
    t.lines();
    let report = t.ms_take_sms(51 * 170 + 5);
    assert_eq!(report[..7], [0x06, 0x07, 0x05, 0x81, 0x21, 0x43, 0xF5]);
    assert_eq!(report.len(), 7 + 7 + 7 + 1);
    assert_eq!(report[7..14], report[14..21], "taken and received at once");
    assert_eq!(report[21], 0x00, "received");
    assert_eq!(t.n.mt_n, 0);
    assert!(
        t.lines()
            .iter()
            .any(|l| l == "NET  delivery report delivered to the phone (from 12345)")
    );
}

/// A longer text from the phone comes in parts, each on its own connection, and one line tells it whole. A text that
/// another follows before its last part is told with what is here of it.
#[test]
fn the_phones_parts_are_told_as_one_text() {
    let mut t = T::telling();
    t.register_ms(false, true);
    t.lines();
    let mut rach = 51 * 43 + 5;
    let mut send = |t: &mut T, place: [u8; 3], part: &str| {
        t.ms_send_sms(rach, &part_from_the_phone(place, part));
        rach += 51 * 40;
        let lines = t.lines();
        lines.into_iter().filter(|l| l.contains("sms")).collect::<Vec<_>>()
    };
    assert_eq!(send(&mut t, [9, 3, 1], "Перша "), [""; 0]);
    assert_eq!(send(&mut t, [9, 3, 2], "друга "), [""; 0]);
    assert_eq!(
        send(&mut t, [9, 3, 3], "третя"),
        ["NET  sms from the phone to 12345 via +15550100 in 3 parts: \"Перша друга третя\""]
    );
    assert_eq!(send(&mut t, [10, 2, 1], "one "), [""; 0]);
    assert_eq!(
        send(&mut t, [11, 2, 1], "two "),
        ["NET  sms from the phone to 12345, 1 of its 2 parts: \"one \""]
    );
    assert_eq!(
        send(&mut t, [11, 2, 2], "parts"),
        ["NET  sms from the phone to 12345 via +15550100 in 2 parts: \"two parts\""]
    );
    assert_eq!(t.n.n_sms_mo, 6);
    roundtrip(&mut t);
}

/// CM SERVICE REQUEST of type `ty` (1 a call, 2 an emergency call, 4 a text, 8 a supplementary service).
const fn request(ty: u8) -> [u8; 16] {
    [
        0x05,
        0x24,
        0x70 | ty,
        0x03,
        0x33,
        0x19,
        0xA2,
        0x08,
        0x09,
        0x10,
        0x10,
        0x10,
        0x32,
        0x54,
        0x76,
        0x98,
    ]
}

/// CM SERVICE ACCEPT.
const ACCEPT: [u8; 2] = [0x05, 0x21];

/// The handset with a text, or a part of one, whole and its CP-ACK sent, the RP-ACK still to come.
pub(crate) struct Halfway {
    pub(crate) t: Box<T>,
    pub(crate) fn_: u32,
    /// The text's RP message reference.
    mr: u8,
}

impl Halfway {
    /// It has a request of its own of type `ty` then, on the same connection.
    fn new(cell: &VnetCell, ty: u8) -> Halfway {
        let mut h = Halfway::taking(cell, "Hi there");
        h.sends(0, &request(ty));
        h
    }

    /// It has answered the page for `text`.
    pub(crate) fn answering(cell: &VnetCell, text: &str) -> Halfway {
        let mut h = Halfway {
            t: Box::new(T::fresh(Some(cell))),
            fn_: 0,
            mr: 0,
        };
        h.t.register_ms(cell.auth.is_some(), true);
        assert!(h.t.n.sms_to_ms(&mut h.t.fx, b"+15551234", text));
        h.t.ms_access(0x80, 51 * 43 + 5, &PAGING_RESPONSE, &mut h.fn_);
        h
    }

    pub(crate) fn taking(cell: &VnetCell, text: &str) -> Halfway {
        let mut h = Halfway::answering(cell, text);
        if cell.auth.is_some() {
            h.proves_itself();
        }
        assert_eq!(h.t.ms_wait(3, &mut h.fn_), Err(()), "the network's SABM on SAPI 3");
        let l3 = h.t.ms_wait(3, &mut h.fn_).unwrap();
        assert_eq!(l3[..2], [0x09, 0x01], "CP-DATA");
        h.mr = l3[4];
        h.sends(3, &[0x89, 0x04]); // CP-ACK
        h
    }

    pub(crate) fn sends(&mut self, sapi: u8, l3: &[u8]) {
        self.t.ms_i(sapi, l3, self.fn_ + 15);
        self.fn_ += 51;
    }

    /// `l3` on the traffic channel's main link.
    pub(crate) fn sends_on_tch(&mut self, l3: &[u8]) {
        self.t.ms_i(0, l3, self.fn_);
    }

    /// The AUTHENTICATION REQUEST and the handset's right answer.
    pub(crate) fn proves_itself(&mut self) {
        assert_eq!(self.hears()[..2], [0x05, 0x12], "AUTHENTICATION REQUEST");
        self.sends(0, &[0x05, 0x14, 0x5A, 0x5A, 0x5A, 0x5A]);
    }

    /// The text's RP-ACK, or an RP-ERROR with `cause`.
    pub(crate) fn ends_the_text(&mut self, cause: Option<u8>) {
        let mr = self.mr;
        match cause {
            None => self.sends(3, &[0x89, 0x01, 0x02, 0x02, mr]),
            Some(c) => self.sends(3, &[0x89, 0x01, 0x04, 0x04, mr, 0x01, c]),
        }
    }

    /// The next message on the main link.
    pub(crate) fn hears(&mut self) -> Vec<u8> {
        self.t.ms_wait(0, &mut self.fn_).unwrap()
    }

    /// `blocks` downlink blocks go by without a message.
    pub(crate) fn hears_nothing(&mut self, blocks: u32) {
        for i in 0..blocks {
            let mut b = [0u8; 23];
            self.fn_ += 51;
            assert!(self.t.dl(UmChan::Sdcch, 1, self.t.sub, self.fn_, &mut b));
            assert!(b[1] & 0x01 != 0, "block {i}: a message, {b:02X?}");
        }
    }

    /// The texts delivered and those still held.
    pub(crate) fn texts(&self) -> (u32, usize) {
        (self.t.n.n_sms_mt, self.t.n.mt_n as usize)
    }
}

pub(crate) const PAGING_RESPONSE: [u8; 16] = [
    0x06, 0x27, 0x07, 0x03, 0x33, 0x19, 0xA2, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
];

pub(crate) fn with_services() -> VnetCell {
    VnetCell {
        services: true,
        ..VnetCell::default()
    }
}

/// Send pressed, a text sent or a service code dialled while a text comes: the request is accepted once the text's
/// RP-ACK is in, so the text is delivered once and what was asked for goes on. (Accepted at once, it took the
/// connection from the RP-ACK, and the text came a second time.)
#[test]
fn a_request_during_a_text_is_answered_after_it() {
    for (ty, call) in [(1, CallState::MoInitiated), (4, CallState::Null), (8, CallState::Null)] {
        let mut h = Halfway::new(&with_services(), ty);
        h.hears_nothing(6);
        roundtrip(&mut h.t);
        h.ends_the_text(None);
        assert_eq!(h.texts(), (1, 0), "type {ty}: delivered, and nothing held");
        assert_eq!(h.hears(), ACCEPT, "type {ty}");
        assert_eq!(h.t.ms_wait(3, &mut h.fn_).unwrap(), [0x09, 0x04], "the RP-ACK's CP-ACK");
        assert_eq!(h.t.n.call.state, call, "type {ty}");
        h.hears_nothing(40);
        roundtrip(&mut h.t);
    }
}

/// Of two texts held the request waits for the one on its way only; the other stays held.
#[test]
fn a_request_goes_before_the_next_text() {
    let mut h = Halfway::new(&VnetCell::default(), 1);
    assert!(h.t.n.sms_to_ms(&mut h.t.fx, b"+15551234", "And another"));
    h.ends_the_text(None);
    assert_eq!(h.hears(), ACCEPT);
    assert_eq!(h.texts(), (1, 1));
}

/// The phone refuses the text, its memory full (RP cause 22): its request is answered then, and the text stays held.
#[test]
fn a_request_is_answered_after_a_text_refused() {
    let mut h = Halfway::new(&VnetCell::default(), 1);
    h.hears_nothing(3);
    h.ends_the_text(Some(22));
    assert_eq!(h.hears(), ACCEPT);
    assert_eq!(h.texts(), (0, 1));
    assert_eq!(h.t.n.call.state, CallState::MoInitiated);
    // the same with a CP-ERROR (cause 111, protocol error), after which the text stays held
    let mut h = Halfway::new(&VnetCell::default(), 1);
    h.sends(3, &[0x89, 0x10, 0x6F]);
    assert_eq!(h.hears(), ACCEPT);
    assert_eq!(h.texts(), (0, 1));
}

/// A text the phone never acknowledges holds its request up for 34 downlink blocks, 8.0 s, and no longer.
#[test]
fn a_request_waits_for_a_text_eight_seconds_at_most() {
    let mut h = Halfway::new(&VnetCell::default(), 1);
    h.hears_nothing(33);
    let from = h.fn_;
    assert_eq!(h.hears(), ACCEPT);
    assert!((h.fn_ - from) / 51 <= 2, "in the block after the thirty-fourth");
    assert_eq!(h.t.n.call.state, CallState::MoInitiated);
    assert_eq!(h.texts(), (0, 1), "the text stays held");
    // the call goes on: the SETUP is taken
    h.sends(
        0,
        &[0x03, 0x45, 0x04, 0x01, 0xA0, 0x5E, 0x05, 0x81, 0x55, 0x15, 0x32, 0xF4],
    );
    assert_eq!(h.t.n.call.state, CallState::MoProceeding);
}

/// The text's link goes down, or the whole channel: the request is answered at once, on the channel it is made on.
#[test]
fn a_request_is_answered_when_the_text_s_link_is_lost() {
    let mut h = Halfway::new(&VnetCell::default(), 1);
    h.t.ms_send(3, 0x53, &[], h.fn_ + 15); // DISC on SAPI 3
    let from = h.fn_;
    assert_eq!(h.hears(), ACCEPT);
    assert!((h.fn_ - from) / 51 <= 2);
    assert_eq!(h.texts(), (0, 1));

    let mut h = Halfway::new(&VnetCell::default(), 1);
    let rach = h.fn_ + 51 * 3 + 5;
    h.t.ms_access(0xE0, rach, &request(1), &mut h.fn_);
    let from = h.fn_;
    assert_eq!(h.hears(), ACCEPT);
    assert!((h.fn_ - from) / 51 <= 2);
    assert_eq!(h.texts(), (0, 1));
}

/// An emergency call never waits for a text; with authentication the text may end while the phone proves itself, and the
/// connection stays the call's.
#[test]
fn an_emergency_call_waits_for_no_text() {
    let mut h = Halfway::new(&VnetCell::default(), 2);
    let from = h.fn_;
    assert_eq!(h.hears(), ACCEPT);
    assert!((h.fn_ - from) / 51 <= 2);
    assert_eq!(h.t.n.call.state, CallState::MoInitiated);

    let cell = VnetCell {
        auth: Some(ngfxe_vnet::Auc(a3a8_5a)),
        ..VnetCell::default()
    };
    let mut h = Halfway::new(&cell, 2);
    h.ends_the_text(None);
    h.proves_itself();
    assert_eq!(h.hears(), ACCEPT);
    assert_eq!(h.texts(), (1, 0));
    assert_eq!(h.t.n.call.state, CallState::MoInitiated);
}

/// A call to the phone that comes while its own waits for the text goes first: the request is refused with cause 34, as
/// one made during a call is, and the caller is still there.
#[test]
fn a_call_to_the_phone_goes_before_one_that_waits() {
    let mut h = Halfway::new(&VnetCell::default(), 1);
    assert!(h.t.n.call_to_ms(&mut h.t.fx, b"+15551234"));
    h.ends_the_text(None);
    assert_eq!(h.hears(), [0x05, 0x22, 34]);
    assert_eq!(h.hears(), [0x06, 0x0D, 0x00], "CHANNEL RELEASE");
    assert_eq!(h.t.n.call.state, CallState::MtPaging);
}
