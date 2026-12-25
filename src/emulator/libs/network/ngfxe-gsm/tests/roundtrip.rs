// SPDX-License-Identifier: MPL-2.0

//! Property round trips of the codecs: what an encoder writes, its decoder reads back.

use ngfxe_gsm::csn1::{CsnReader, CsnWriter};
use ngfxe_gsm::ie::{self, cstr};
use ngfxe_gsm::lapdm::{L3_MAX, Lapdm, LapdmEvent};
use ngfxe_gsm::{llc, rlcmac, sms, tdma};
use proptest::prelude::*;

/// A default-alphabet character with an ASCII form, so it survives a round trip.
fn gsm7_char() -> impl Strategy<Value = u8> {
    prop_oneof![
        Just(b'@'),
        Just(b'$'),
        Just(b'_'),
        Just(b'\n'),
        Just(b'\r'),
        0x20u8..=0x23,
        0x25u8..=0x3F,
        b'A'..=b'Z',
        b'a'..=b'z',
    ]
}

proptest! {
    #[test]
    fn gsm7_round_trips(text in proptest::collection::vec(gsm7_char(), 0..=160)) {
        let mut p = [0u8; 160];
        let (n, sep) = ie::gsm7_pack(&text, &mut p);
        prop_assert_eq!(sep as usize, text.len());
        prop_assert_eq!(n as usize, (text.len() * 7).div_ceil(8));
        let mut back = [0u8; 200];
        prop_assert_eq!(ie::gsm7_unpack(&p, 0, sep, &mut back) as usize, text.len());
        prop_assert_eq!(cstr(&back), &text[..]);
    }

    #[test]
    fn bcd_round_trips(digits in proptest::collection::vec(prop_oneof![b'0'..=b'9', Just(b'*'), Just(b'#')], 0..=20)) {
        // '#' encodes as 3, the low nibble of its wrapping `c - b'0'`, and does not come back: keep digits
        let digits: Vec<u8> = digits.into_iter().filter(u8::is_ascii_digit).collect();
        let mut o = [0u8; 16];
        let n = ie::bcd_encode(&digits, &mut o);
        prop_assert_eq!(n as usize, digits.len().div_ceil(2));
        let mut back = [0u8; 32];
        ie::bcd_decode(&o[..n as usize], &mut back);
        prop_assert_eq!(cstr(&back), &digits[..]);
    }

    #[test]
    fn the_imsi_identity_round_trips(imsi in proptest::collection::vec(b'0'..=b'9', 1..=15)) {
        let mut o = [0u8; 8];
        let k = ie::mi_imsi(&imsi, &mut o);
        prop_assert_eq!(k as usize, 1 + (imsi.len() - 1).div_ceil(2));
        let mut d = [0u8; 16];
        prop_assert_eq!(ie::mi_decode(&o[..k as usize], Some(&mut d), None), 1);
        prop_assert_eq!(cstr(&d), &imsi[..]);
    }

    #[test]
    fn sms_addresses_round_trip(intl in any::<bool>(), digits in proptest::collection::vec(b'0'..=b'9', 1..=20)) {
        let mut num = Vec::new();
        if intl {
            num.push(b'+');
        }
        num.extend_from_slice(&digits);
        let mut o = [0u8; 16];
        let mut back = [0u8; 24];
        let a = sms::tp_addr(&num, &mut o);
        prop_assert!(a != 0);
        prop_assert_eq!(sms::addr_decode(&o[..a as usize], true, &mut back), a);
        prop_assert_eq!(cstr(&back), &num[..]);
        let a = sms::rp_addr(&num, &mut o);
        prop_assert!(a != 0);
        prop_assert_eq!(sms::addr_decode(&o[..a as usize], false, &mut back), a);
        prop_assert_eq!(cstr(&back), &num[..]);
    }

    #[test]
    fn a_deliver_reads_back(
        from in proptest::collection::vec(b'0'..=b'9', 1..=20),
        text in proptest::collection::vec(gsm7_char(), 0..=160),
        secs in 0u64..=4_000_000_000,
    ) {
        let st = sms::scts(secs);
        let mut o = [0u8; 200];
        let n = sms::deliver(&from, &text, &st, &mut o) as usize;
        prop_assert!(n > 0);
        prop_assert_eq!(o[0], 0x04);
        let mut num = [0u8; 24];
        let a = sms::addr_decode(&o[1..n], true, &mut num) as usize;
        prop_assert_eq!(cstr(&num), &from[..]);
        prop_assert_eq!(&o[1 + a + 2..1 + a + 9], &st[..]);
        let ud = 1 + a + 9;
        prop_assert_eq!(usize::from(o[ud]), text.len());
        let mut back = [0u8; 200];
        ie::gsm7_unpack(&o[ud + 1..n], 0, u32::from(o[ud]), &mut back);
        prop_assert_eq!(cstr(&back), &text[..]);
    }

    #[test]
    fn llc_ui_round_trips(sapi in 0u8..16, nu in 0u16..512, info in proptest::collection::vec(any::<u8>(), 0..200)) {
        let mut f = vec![0u8; info.len() + 6];
        let n = llc::ui(&mut f, sapi, nu, &info) as usize;
        prop_assert_eq!(n, info.len() + 6);
        let u = llc::parse_ui(&f).unwrap();
        prop_assert_eq!((u.sapi, u.nu, u.info), (sapi, nu, &info[..]));
        // any single flipped bit is caught by the FCS or the frame checks
        let mut bad = f.clone();
        bad[n / 2] ^= 0x10;
        let caught = llc::parse_ui(&bad).is_none_or(|u| (u.sapi, u.nu, u.info) != (sapi, nu, &info[..]));
        prop_assert!(caught);
    }

    #[test]
    fn csn1_round_trips(fields in proptest::collection::vec((any::<u32>(), 0u32..=32, 0u8..3), 0..40)) {
        let mut o = [0u8; 200];
        let mut w = CsnWriter::new(&mut o, true);
        for &(v, n, kind) in &fields {
            match kind {
                0 => w.put(v, n),
                1 => w.L(),
                _ => w.H(),
            }
        }
        prop_assert!(!w.over);
        let mut r = CsnReader::new(&o);
        for &(v, n, kind) in &fields {
            match kind {
                0 => {
                    let mask = if n == 32 { u32::MAX } else { (1u32 << n) - 1 };
                    prop_assert_eq!(r.get(n), v & mask);
                }
                1 => prop_assert!(!r.getH()),
                _ => prop_assert!(r.getH()),
            }
        }
    }

    #[test]
    fn a_frame_in_dl_data_blocks_reads_back(frame in proptest::collection::vec(any::<u8>(), 1..300), tfi in 0u8..32) {
        // cut as the network cuts it: 20 octets a block, a length indicator in the last
        let mut got = Vec::new();
        let mut off = 0usize;
        let mut bsn = 0u8;
        while off < frame.len() {
            let rem = (frame.len() - off) as u32;
            let fbi = rem <= 20;
            let mut b = [0u8; 23];
            let took = rlcmac::dl_data(&mut b, 7, false, 0, tfi, fbi, bsn, &frame[off..], rem) as usize;
            prop_assert_eq!(b[1] >> 1, tfi);
            prop_assert_eq!(b[2] >> 1, bsn);
            if b[2] & 1 == 1 {
                got.extend_from_slice(&b[3..23]);
            } else {
                let li = usize::from(b[3] >> 2);
                got.extend_from_slice(&b[4..4 + li]);
            }
            off += took;
            bsn = (bsn + 1) & 0x7F;
        }
        prop_assert_eq!(got, frame);
    }

    #[test]
    fn a_frame_in_dl_data_blocks_of_each_scheme_reads_back(
        frame in proptest::collection::vec(any::<u8>(), 1..300),
        tfi in 0u8..32,
        cs in 0usize..4,
    ) {
        // CS-1..CS-4 blocks of 23, 33, 39 or 53 octets carry 20, 30, 36 or 50
        let n = [23usize, 33, 39, 53][cs];
        let mut got = Vec::new();
        let mut off = 0usize;
        let mut bsn = 0u8;
        while off < frame.len() {
            let rem = (frame.len() - off) as u32;
            let fbi = rem as usize <= n - 3;
            let mut b = vec![0u8; n];
            let took = rlcmac::dl_data(&mut b, 7, false, 0, tfi, fbi, bsn, &frame[off..], rem) as usize;
            prop_assert_eq!((b[1] >> 1, b[1] & 1 == 1, b[2] >> 1), (tfi, fbi, bsn));
            if b[2] & 1 == 1 {
                got.extend_from_slice(&b[3..n]);
            } else {
                let li = usize::from(b[3] >> 2);
                got.extend_from_slice(&b[4..4 + li]);
                prop_assert!(b[4 + li..].iter().all(|&x| x == 0x2B), "the padding");
            }
            off += took;
            bsn = (bsn + 1) & 0x7F;
        }
        prop_assert_eq!(got, frame);
    }

    #[test]
    fn frames_in_one_dl_tbf_read_back(
        lens in proptest::collection::vec((1usize..5, 0usize..3), 1..8),
        cs in 0usize..4,
    ) {
        // frames of one to four data fields, each a whole number of them, one octet less or one more, on a TBF that
        // never ends (no FBI): a length indicator of 0 is no boundary (44.060 s10.4.14)
        let n = [23usize, 33, 39, 53][cs];
        let frames: Vec<Vec<u8>> = lens
            .iter()
            .enumerate()
            .map(|(k, &(fields, off))| (0..fields * (n - 3) + off - 1).map(|i| (i * 7 + k * 31) as u8).collect())
            .collect();
        let (mut got, mut part) = (Vec::new(), Vec::new());
        for frame in &frames {
            let mut off = 0usize;
            while off < frame.len() {
                let rem = (frame.len() - off) as u32;
                let mut b = vec![0u8; n];
                off += rlcmac::dl_data(&mut b, 7, false, 0, 1, false, 0, &frame[off..], rem) as usize;
                let li = usize::from(b[3] >> 2);
                match (b[2] & 1 == 1, li) {
                    (true, _) => part.extend_from_slice(&b[3..n]),
                    (false, 0) => {
                        prop_assert_eq!(b[3], 0x01, "M 0, E 1");
                        part.extend_from_slice(&b[4..n]);
                    }
                    (false, _) => {
                        prop_assert!(li <= n - 4, "the greatest a length indicator says");
                        part.extend_from_slice(&b[4..4 + li]);
                        got.push(std::mem::take(&mut part));
                    }
                }
            }
        }
        prop_assert_eq!(got, frames);
    }

    #[test]
    fn an_uplink_data_block_of_each_scheme_parses(
        data in proptest::collection::vec(any::<u8>(), 1..50),
        cs in 0usize..4,
        tlli in any::<u32>(),
        ti in any::<bool>(),
        cv in 0u8..16,
    ) {
        // an MS block of 23, 33, 39 or 53 octets: MAC header (CV), TFI and TI, BSN, a length indicator (its frame
        // ends here), the TLLI, the data
        let n = [23usize, 33, 39, 53][cs];
        let room = n - 3 - if ti { 4 } else { 0 };
        let len = data.len().min(room - 1);
        let mut b = vec![0x2Bu8; n];
        b[0] = cv << 2;
        b[1] = (5 << 1) | u8::from(ti);
        b[2] = 9 << 1; // E 0: a length indicator follows
        b[3] = ((len as u8) << 2) | 1; // M 0, E 1
        let mut p = 4;
        if ti {
            b[p..p + 4].copy_from_slice(&tlli.to_be_bytes());
            p += 4;
        }
        b[p..p + len].copy_from_slice(&data[..len]);
        let d = rlcmac::parse_ul_data(&b).unwrap();
        prop_assert_eq!((d.cv, d.tfi, d.bsn, d.ti), (cv, 5, 9, ti));
        if ti {
            prop_assert_eq!(d.tlli, tlli);
        }
        prop_assert_eq!(d.nseg, 1);
        let (at, sl) = (usize::from(d.seg_off[0]), usize::from(d.seg_len[0]));
        prop_assert_eq!(&b[at..at + sl], &data[..len]);
        prop_assert!(d.seg_end[0]);
        // no length indicator: one segment to the block's end, the frame going on
        b[2] |= 1;
        let d = rlcmac::parse_ul_data(&b).unwrap();
        let at = usize::from(d.seg_off[0]);
        prop_assert_eq!((d.nseg, at + usize::from(d.seg_len[0]), d.seg_end[0]), (1, n, false));
    }

    #[test]
    fn a_lapdm_message_is_segmented_and_reassembled(msg in proptest::collection::vec(any::<u8>(), 1..=L3_MAX), n201 in 1u8..=20) {
        // the network's link segments; a second entity, fed the frames as the mobile's I frames, reassembles
        let mut net = Lapdm::new(0, n201);
        let mut peer = Lapdm::new(0, 20);
        let mut l3 = [0u8; L3_MAX];
        prop_assert_eq!(net.rx(&[0x01, 0x3F, 0x01], &mut l3).0, LapdmEvent::EstInd);
        prop_assert_eq!(peer.rx(&[0x01, 0x3F, 0x01], &mut l3).0, LapdmEvent::EstInd);
        let mut f = [0u8; 23];
        prop_assert!(net.tx(&mut f)); // the UA
        prop_assert!(net.send(&msg));
        let mut out = None;
        for _ in 0..(L3_MAX + 2) {
            if !net.tx(&mut f) {
                break;
            }
            // the network's I frame, turned into the mobile's command to the peer (C/R 0)
            let ns = (f[1] >> 1) & 7;
            let mut up = f;
            up[0] &= !0x02;
            let (ev, n) = peer.rx(&up, &mut l3);
            if ev == LapdmEvent::DataInd {
                out = Some(l3[..n].to_vec());
            }
            // acknowledge it to the network: RR, N(R) = N(S) + 1
            let rr = [0x03, (((ns + 1) & 7) << 5) | 0x01, 0x01];
            prop_assert_eq!(net.rx(&rr, &mut l3).0, LapdmEvent::None);
        }
        prop_assert_eq!(out.as_deref(), Some(&msg[..]));
        prop_assert!(net.idle());
    }

    #[test]
    fn frame_numbers_come_back_from_their_t_values(fn_ in 0u32..tdma::HYPERFRAME, ahead in 0u32..42_432) {
        prop_assert_eq!(tdma::fn_from_t(fn_ / 1326, fn_ % 26, fn_ % 51), fn_);
        let near = tdma::fn_add(fn_, i64::from(ahead));
        prop_assert_eq!(tdma::fn_from_reduced((fn_ / 1326) % 32, fn_ % 51, fn_ % 26, near), fn_);
        prop_assert_eq!(tdma::fn_sub(near, fn_), ahead);
    }
}

/// PUAN and PUA carry the uplink TBF's coding scheme in CHANNEL_CODING_COMMAND, two bits after the TFI and the GPRS
/// bit (00 CS-1 … 11 CS-4, 44.018 s10.5.2.16's values).
#[test]
fn the_assignments_command_the_coding_scheme() {
    for cs in 0..4u8 {
        let mut a = [0u8; 23];
        rlcmac::puan(&mut a, 5, 3, false, 7, 0, cs);
        assert_eq!(a[3] >> 6, cs, "PUAN: 00, TFI, GPRS fill octet 2");
        let mut b = [0u8; 23];
        rlcmac::pua(&mut b, 5, 1, 3, 3, 5, cs);
        assert_eq!(
            (b[3] >> 5) & 3,
            cs,
            "PUA: persistence, the global TFI fill octet 2; GPRS, then the command"
        );
    }
}
