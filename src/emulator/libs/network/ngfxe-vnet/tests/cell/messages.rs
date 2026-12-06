// SPDX-License-Identifier: MPL-2.0

//! Text messages to and from the handset.

use super::*;

#[test]
fn test_sms_to_ms() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    let mut b = [0u8; 23];
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", b"Hi there"));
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
    ie::gsm7_unpack(&tp[17..], 8, &mut text);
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
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", b"Hi"));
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

/// The phone's next contact on the circuit side (here a CM SERVICE REQUEST to send a message) alerts the service
/// centre: the subscriber is unmarked, the retries reset, and the held message paged for once the channel is released.
#[test]
fn the_phones_next_contact_alerts_the_service_centre() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    let _ = t.n.clock(1_000 * 26_000_000);
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", b"Hi"));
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
