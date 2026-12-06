// SPDX-License-Identifier: MPL-2.0

//! GPRS off and on, a recorded attach, and ATTACH COMPLETE on the PACCH.

use super::*;

/// Without gprs=1 the rest octets are padding, TC 4 carries SI2, there is no PDCH, and a packet access burst goes to
/// the circuit side.
#[test]
fn test_gprs_off() {
    let mut t = T::fresh(None);
    let mut b = [0u8; 23];
    assert!(t.dl(UmChan::Bcch, 0, 0, 2 * 51 + 2, &mut b)); // SI3
    assert!(b[19..23].iter().all(|&x| x == 0x2B));
    assert!(t.dl(UmChan::Bcch, 0, 0, 3 * 51 + 2, &mut b)); // SI4
    assert!(b[13..23].iter().all(|&x| x == 0x2B));
    assert!(t.dl(UmChan::Bcch, 0, 0, 4 * 51 + 2, &mut b)); // TC 4: SI2
    assert!(b[0] == 0x59 && b[1] == 0x06 && b[2] == 0x1A);
    assert!(!t.dl(UmChan::Pdch, 3, 0, 0, &mut b));
    t.rach(62, 51 * 10 + 7, 0x7B);
    assert_eq!(t.n.gprs.n_access, 0);
    assert_eq!(t.n.n_assign, 1);
    roundtrip(&mut t);
}

#[test]
fn test_gprs() {
    let c = VnetCell {
        gprs: true,
        rac: 42,
        ..VnetCell::default()
    };
    let mut t = T::fresh(Some(&c));
    let mut plain = Vnet::new(&NetConfig::new(VnetCell::default(), 26_000_000));
    let mut pfx = Effects::default();
    let (mut b, mut p) = ([0u8; 23], [0u8; 23]);

    // SI1 and SI2 as without GPRS; SI3 and SI4 up to their rest octets.
    for tc in 0..4u32 {
        let blk = UmBlock {
            arfcn: 62,
            tn: 0,
            chan: UmChan::Bcch,
            sub: 0,
            frame: tc * 51 + 2,
        };
        assert!(t.n.dl(&mut t.fx, &blk, &mut b) && plain.dl(&mut pfx, &blk, &mut p));
        let same = match tc {
            2 => 19,
            3 => 13,
            _ => 23,
        };
        assert_eq!(b[..same], p[..same]);
    }
    // SI 3 Rest Octets (44.018 10.5.2.34): five L, then H and the GPRS Indicator -- RA COLOUR 0, SI13 POSITION 0.
    assert!(t.dl(UmChan::Bcch, 0, 0, 2 * 51 + 2, &mut b));
    let mut r3 = CsnReader::new(&b[19..23]);
    for _ in 0..5 {
        assert!(!r3.getH());
    }
    assert!(r3.getH());
    assert_eq!(r3.get(3), 0);
    assert_eq!(r3.get(1), 0);
    assert_eq!(b[19], 0x2C);
    // SI 4 Rest Octets (10.5.2.35): L L, then H and the same indicator.
    assert!(t.dl(UmChan::Bcch, 0, 0, 3 * 51 + 2, &mut b));
    let mut r4 = CsnReader::new(&b[13..23]);
    assert!(!r4.getH());
    assert!(!r4.getH());
    assert!(r4.getH());
    assert_eq!(r4.get(4), 0);
    // SI 13 on TC 4 (9.1.43a): pseudo length 0, then its rest octets (10.5.2.37b) -- no PBCCH, the RAC, NMO II,
    // BS_CV_MAX 6.
    assert!(t.dl(UmChan::Bcch, 0, 0, 4 * 51 + 2, &mut b));
    assert!(b[0] == 0x01 && b[1] == 0x06 && b[2] == 0x00);
    let mut r13 = CsnReader::new(&b[3..23]);
    assert!(r13.getH());
    assert_eq!(r13.get(3 + 4 + 1), 0); // change mark, field, no mark 2
    assert_eq!(r13.get(1), 0); // no PBCCH
    assert_eq!(r13.get(8), 42); // RAC
    assert_eq!(r13.get(1), 0); // SPGC_CCCH_SUP
    assert_eq!(r13.get(3), 6); // PRIORITY_ACCESS_THR
    assert_eq!(r13.get(2), 0); // NC0
    assert_eq!(r13.get(2), 1); // NMO II
    assert_eq!(r13.get(3 + 3 + 3), 3 << 6); // T3168, T3192, DRX
    assert_eq!(r13.get(2), 1); // 8-bit bursts, block acks
    assert_eq!(r13.get(4), 6); // BS_CV_MAX
    assert!(!r13.over);

    // With no TBF, the PDCH on TN 3 carries dummy blocks with USF 7.
    assert!(t.dl(UmChan::Pdch, 3, 0, 0, &mut b));
    assert!(b[0] == 0x47 && b[1] == 0x94 && b[2] == 0x2B);
    assert!(!t.dl(UmChan::Pdch, 2, 0, 0, &mut b));

    // One-phase packet access: the IMMEDIATE ASSIGNMENT for an uplink TBF -- TBF, uplink; the PDCH on TN 3 (TSC 5,
    // ARFCN 62); the burst's request reference; the Packet Uplink Assignment with TFI 3, dynamic, USF 5.
    let rach = 51 * 10 + 7;
    t.rach(62, rach, 0x7B);
    assert_eq!(t.n.gprs.n_access, 1);
    assert_eq!(t.n.n_assign, 0);
    assert!(t.find_ia(0x7B, rach, &mut b));
    assert_eq!(t.n.gprs.n_ia, 1);
    assert!(b[0] == 0x2D && b[1] == 0x06 && b[3] == 0x10 && b[4] == 0x0B);
    assert!(b[5] == 0xA0 && b[6] == 62);
    let (t1p, t3, t2) = ((rach / 1326) % 32, rach % 51, rach % 26);
    assert_eq!(b[8], ((t1p << 3) | (t3 >> 3)) as u8);
    assert_eq!(b[9], (((t3 & 7) << 5) | t2) as u8);
    assert!(b[10] == 0x00 && b[11] == 0x00);
    let mut ia = CsnReader::new(&b[12..23]);
    assert!(ia.getH());
    assert!(ia.getH());
    assert_eq!(ia.get(2), 0);
    assert_eq!(ia.get(1), 1);
    assert_eq!(ia.get(5), 3); // TFI
    assert_eq!(ia.get(2), 0); // no polling; dynamic
    assert_eq!(ia.get(3), 5); // USF
    assert!(!ia.over);
    // A single-block access (01110xxx) is packet access too: a single block assigned on the AGCH, the uplink TBF
    // untouched.
    t.rach(62, rach + 51, 0x72);
    assert_eq!(t.n.gprs.n_access, 2);
    assert_eq!(t.n.user_plane.n_single_block, 1);
    assert!(t.n.gprs.ul.active && t.n.gprs.ul.tfi == 3 && t.n.gprs.ul.usf == 5);
    assert_eq!(t.n.n_assign, 0, "no SDCCH");

    // Every downlink block now gives the uplink to USF 5.
    assert!(t.dl(UmChan::Pdch, 3, 4, 17, &mut b));
    assert!(b[0] == 0x45 && b[1] == 0x94);

    // The MS's first data block: TI, a length indicator (E 0), the TLLI.
    let mut d = [0x2Bu8; 23];
    d[0] = 0x3C; // data, CV 15
    d[1] = (3 << 1) | 1; // TFI 3, TI
    d[2] = 0x00; // BSN 0, E 0
    d[3] = (10 << 2) | 1; // LI 10, M 0, E 1
    d[4..8].copy_from_slice(&[0x7C, 0x00, 0x00, 0x08]);
    t.ul(UmChan::Pdch, 3, 5, 21, &d);
    assert_eq!(t.n.gprs.n_ul_data, 1);
    assert!(t.n.gprs.ul.has_tlli && t.n.gprs.ul.tlli == 0x7C00_0008);
    // ... the next with E 1: the TLLI straight after the header.
    d[2] = 0x03; // BSN 1, E 1
    d[3..7].copy_from_slice(&[0x7C, 0x00, 0x00, 0x09]);
    t.ul(UmChan::Pdch, 3, 6, 26, &d);
    assert_eq!(t.n.gprs.ul.tlli, 0x7C00_0009);
    // A control block is not the TBF's data.
    d[0] = 0x40;
    d[1] = 0x20;
    t.ul(UmChan::Pdch, 3, 7, 30, &d);
    assert_eq!(t.n.gprs.n_ul, 3);
    assert_eq!(t.n.gprs.n_ul_data, 2);

    // Restored mid-TBF, the twin sends the same blocks; a network without GPRS refuses the snapshot (the cell is a
    // build fact).
    let mut twin = Vnet::new(&NetConfig::new(c, 26_000_000));
    let bytes = round_trip_bytes(ngfxe_vnet::SECTION.name, &mut t.n, &mut twin);
    assert!(twin.gprs.ul.active && twin.gprs.ul.tlli == 0x7C00_0009);
    let mut tfx = Effects::default();
    for fn_ in 0..104u32 {
        let Some((blk, first)) = tdma::pdch_block_end(fn_) else {
            continue;
        };
        let pb = UmBlock {
            arfcn: 62,
            tn: 3,
            chan: UmChan::Pdch,
            sub: blk,
            frame: first,
        };
        assert!(t.n.dl(&mut t.fx, &pb, &mut b) && twin.dl(&mut tfx, &pb, &mut p));
        assert_eq!(b, p);
    }
    assert_eq!(twin.gprs.n_dl, t.n.gprs.n_dl);
    let e = ngfxe_emu_state::load(ngfxe_vnet::SECTION.name, &mut plain, &bytes).unwrap_err();
    assert!(e.why.contains("whether the cell offers GPRS"), "{}", e.why);
    roundtrip(&mut t);
}

/// A recorded attach: one-phase access and contention resolution, the ATTACH ACCEPT's downlink TBF assigned on the
/// PACCH before the final ack, the delayed release, and ATTACH COMPLETE on the new TLLI in a second access. Restored
/// half way, the twin sends the same blocks.
#[test]
fn test_gprs_attach() {
    let c = VnetCell {
        gprs: true,
        ..VnetCell::default()
    };
    let mut t = T::fresh(Some(&c));
    t.rach(62, 2206, 0x79);
    assert!(t.n.gprs.ul.active && t.n.gprs.n_ia == 1);
    t.pfn = 2230;

    let b = t.pdch_period(None, Some(&UL_BLK[0])); // contention resolution
    let mut r = CsnReader::new(&b[1..]);
    assert!(b[0] == 0x45 && r.get(6) == u32::from(rlcmac::PUAN));
    let _ = r.get(2 + 2 + 5 + 1 + 2 + 1 + 7);
    let _ = r.get(32);
    let _ = r.get(32);
    assert!(r.get(1) == 1 && r.get(32) == 0x7C00_0008);
    let b = t.pdch_period(None, Some(&UL_BLK[1]));
    assert!(b[0] == 0x45 && b[1] == 0x94); // nothing owed: a dummy
    assert_eq!(t.n.gprs.sgsn.n_llc_ul, 0);
    let b = t.pdch_period(None, Some(&UL_BLK[2])); // the frame is whole
    let g = &t.n.gprs;
    assert_eq!(g.n_llc_ul, 1);
    assert!(g.sgsn.gmm == GmmState::Accepted && g.sgsn.n_attach == 1);
    assert_eq!(cstr(&g.sgsn.imsi), b"001010123456789");
    assert_eq!(g.sgsn.ptmsi, ngfxe_vnet::gprs::sgsn::PTMSI);
    assert!(b[0] == 0x45 && (b[1] >> 2) == rlcmac::PDA);
    assert_eq!(g.dl.state, DlState::Assigned);
    let b = t.pdch_period(None, None); // the final ack, polled
    assert!(b[0] == 0x4F && (b[1] >> 2) == rlcmac::PUAN && t.n.gprs.ul.fin);
    let mut f = CsnReader::new(&b[1..]);
    let _ = f.get(6 + 2 + 2 + 5 + 1 + 2);
    assert!(f.get(1) == 1 && f.get(7) == 3);
    let b = t.pdch_period(None, Some(&PCA));
    let g = &t.n.gprs;
    assert!(!g.ul.active && g.n_pca == 1 && g.n_ul_tbf == 1);
    assert_eq!(b[0], 0x47);

    // Restored with a downlink TBF assigned and its frame waiting, the twin sends the same blocks from here on.
    let mut twin = Vnet::new(&NetConfig::new(c, 26_000_000));
    let mut tfx = Effects::default();
    round_trip_bytes(ngfxe_vnet::SECTION.name, &mut t.n, &mut twin);
    assert!(twin.gprs.dlq_n == 1 && twin.gprs.dlq_len[0] == 26);
    assert_eq!(cstr(&twin.gprs.sgsn.imsi), b"001010123456789");

    let mut d: Vec<[u8; 23]> = Vec::new();
    for _ in 0..12 {
        if d.len() >= 2 {
            break;
        }
        let at = u64::from(t.pfn) * 120_000; // the network's clock with the blocks (the delayed release)
        let _ = t.n.clock(at);
        let _ = twin.clock(at);
        let b = t.pdch_period(Some((&mut twin, &mut tfx)), None);
        if b[0] >> 6 == 0 {
            d.push(b);
        }
    }
    assert_eq!(d.len(), 2);
    assert!(d[0][0] == 0x07 && d[0][1] == 0x02 && d[0][2] == 0x01 && d[0][3] == 0x41);
    // the block the frame ends in, polled; not final: the delayed release keeps the TBF open
    assert!(d[1][0] == 0x0F && d[1][1] == 0x02 && d[1][2] == 0x02 && d[1][3] == 0x19);
    assert!(d[1][6] == 0x01 && d[1][7] == 0x40 && d[1][8] == 0x53 && d[1][9] == 0xA6);
    assert_eq!(d[1][10], 0x2B);
    assert_eq!(t.n.gprs.dl.state, DlState::Data);
    // the delayed release: LLC UI Dummy commands every eighth block, each polled and answered, until the delay is over;
    // the last with FBI, and the final answer ends the TBF
    let pdan = |fin: bool| {
        let mut p = PDAN;
        p[2] = 0x20 | u8::from(fin) << 4;
        p
    };
    let (mut up, mut dummies, mut last) = (Some(pdan(false)), 0, [0u8; 23]);
    for _ in 0..200 {
        let at = u64::from(t.pfn) * 120_000;
        let _ = t.n.clock(at);
        let _ = twin.clock(at);
        let b = t.pdch_period(Some((&mut twin, &mut tfx)), up.as_ref());
        up = None;
        if b[0] >> 6 == 0 {
            assert_eq!(&b[3..10], &[0x19, 0x43, 0xC0, 0x01, 0x2B, 0x2B, 0x2B], "a UI Dummy");
            dummies += 1;
            last = b;
            up = Some(pdan(b[1] & 1 != 0));
        }
        if t.n.gprs.dl.state == DlState::None {
            break;
        }
    }
    let g = &t.n.gprs;
    assert!(g.dl.state == DlState::None && g.n_dl_tbf == 1, "the TBF ended");
    assert!(
        last[0] & 0x08 != 0 && last[1] & 1 != 0,
        "the last filler polled, with FBI"
    );
    // 2 s of blocks, a filler every eighth
    assert!((10..=16).contains(&dummies), "{dummies} fillers");
    assert_eq!(g.n_llc_dl, 1);

    // ATTACH COMPLETE, on the local TLLI the P-TMSI gives, in one block.
    let at = t.pfn;
    t.rach(62, at, 0x7A);
    twin.rach(&mut tfx, 62, at, 0x7A);
    let mut cb = [0x2Bu8; 23];
    cb[..8].copy_from_slice(&[0x00, 0x07, 0x00, (8 << 2) | 1, 0xC0, 0x00, 0x00, 0x01]);
    cb[8..16].copy_from_slice(&[0x01, 0xC0, 0x05, 0x08, 0x03, 0x8D, 0x8A, 0x47]);
    let b = t.pdch_period(Some((&mut twin, &mut tfx)), Some(&cb));
    let g = &t.n.gprs;
    assert!(g.sgsn.gmm == GmmState::Attached && g.sgsn.n_attach_complete == 1);
    assert_eq!(g.sgsn.tlli, 0xC000_0001);
    assert!(b[0] == 0x4F && (b[1] >> 2) == rlcmac::PUAN); // final ack
    let _ = t.pdch_period(Some((&mut twin, &mut tfx)), Some(&PCA));
    assert!(!t.n.gprs.ul.active && t.n.gprs.n_ul_tbf == 2);
    assert!(twin.gprs.sgsn.gmm == GmmState::Attached && twin.gprs.n_ul_tbf == 2);
    assert_eq!(twin.gprs.n_dl, t.n.gprs.n_dl);
    roundtrip(&mut t);
}

/// ATTACH COMPLETE on an uplink TBF the handset asks for on the ATTACH ACCEPT's downlink TBF (held open by the delayed
/// release), its blocks carrying no TLLI: from then on the SGSN and the TBF go by the handset's local TLLI (23.003
/// §2.6), as the handset does (LLE mode's `lle_gprs` on the six builds: "the handset's TLLI is the P-TMSI's").
#[test]
fn test_gprs_attach_complete_on_the_pacch() {
    let c = VnetCell {
        gprs: true,
        ..VnetCell::default()
    };
    let mut t = T::fresh(Some(&c));
    t.rach(62, 2206, 0x79);
    t.pfn = 2230;
    for b in &UL_BLK {
        let _ = t.pdch_period(None, Some(b));
    }
    let b = t.pdch_period(None, None);
    assert!(b[0] == 0x4F && t.n.gprs.ul.fin, "the final ack, polled");
    let _ = t.pdch_period(None, Some(&PCA));
    assert!(!t.n.gprs.ul.active);
    assert_eq!(t.n.gprs.sgsn.tlli, 0x7C00_0008, "the random TLLI");
    // RM-37 04.40's PACKET DOWNLINK ACK/NACK asking for an uplink TBF, answering the downlink TBF's first poll
    let chreq: [u8; 23] = [
        0x40, 0x08, 0x21, 0x1F, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xF4, 0xD0, 0x02, 0xBC, 0x78, 0x00, 0x0B,
        0x2B, 0x2B, 0x2B, 0x2B, 0x2B,
    ];
    let mut up = None;
    let mut asked = false;
    for _ in 0..40 {
        let b = t.pdch_period(None, up.take().as_ref());
        if !asked && b[0] >> 6 == 0 && b[0] & 0x08 != 0 {
            up = Some(chreq);
            asked = true;
        }
        if t.n.gprs.ul.active {
            break;
        }
    }
    assert!(asked && t.n.gprs.ul.active, "an uplink TBF on the downlink TBF's PACCH");
    // ATTACH COMPLETE in one block, TFI 3, no TLLI
    let mut cb = [0x2Bu8; 23];
    cb[..4].copy_from_slice(&[0x00, 0x06, 0x00, (8 << 2) | 1]);
    cb[4..12].copy_from_slice(&[0x01, 0xC0, 0x05, 0x08, 0x03, 0x8D, 0x8A, 0x47]);
    let _ = t.pdch_period(None, Some(&cb));
    let g = &t.n.gprs;
    assert!(g.sgsn.gmm == GmmState::Attached && g.sgsn.n_attach_complete == 1);
    assert_eq!(g.sgsn.tlli, 0xC000_0001, "the local TLLI");
    assert_eq!(g.ul.tlli, 0xC000_0001, "and the TBF's");
    roundtrip(&mut t);
}

/// The attach's first frame on GPRS alerts the service centre to a message whose page went unanswered: the subscriber
/// is unmarked and paged again at once (the phone is on no dedicated channel).
#[test]
fn a_frame_on_gprs_alerts_the_service_centre() {
    let c = VnetCell {
        gprs: true,
        ..VnetCell::default()
    };
    let mut t = T::fresh(Some(&c));
    t.register_ms(false, true);
    let _ = t.n.clock(1_000 * 26_000_000);
    assert!(t.n.sms_to_ms(&mut t.fx, b"+15551234", b"Hi"));
    let mut b = [0u8; 23];
    for i in 0..PAGE_TRIES {
        assert!(t.dl(UmChan::Ccch, 0, 6, 51 * (42 + 2 * i) + 36, &mut b));
    }
    assert!(t.n.mnrf && t.n.page_left == 0);
    // the attach, as test_gprs_attach runs it, to its LLC frame
    t.rach(62, 2206, 0x79);
    t.pfn = 2230;
    let _ = t.pdch_period(None, Some(&UL_BLK[0]));
    let _ = t.pdch_period(None, Some(&UL_BLK[1]));
    assert!(t.n.mnrf, "no frame whole yet");
    let _ = t.pdch_period(None, Some(&UL_BLK[2]));
    assert_eq!(t.n.gprs.n_llc_ul, 1);
    assert!(!t.n.mnrf, "the service centre alerted");
    assert_eq!(t.n.page_left, PAGE_TRIES, "paged again");
    assert_eq!((t.n.sc_retry_at, t.n.sc_tries), (0, 0));
}
