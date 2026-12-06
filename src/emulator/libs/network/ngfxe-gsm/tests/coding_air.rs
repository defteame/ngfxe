// SPDX-License-Identifier: MPL-2.0

//! Every channel's coding both ways, over seeded random blocks (`NGFXE_TEST_SEED` replays a run):
//!
//! - clean: encoder → bursts (45.002) → decoder returns the block, good, at distance 0;
//! - within the code's power: with at most t = (d − 1)/2 errors (d the exact minimum distance, `support/chan.rs`), at
//!   random positions or in a burst, the block comes back exact and good, at a distance equal to the error count;
//! - beyond it: a codeword planted from a corrupted (data, parity) is refused exactly when the clause's code detects
//!   the corruption (the reference long division decides), and under heavy noise a decoder takes no more wrong blocks
//!   than its check's length allows.

#[path = "support/chan.rs"]
mod chan;
#[path = "support/reference.rs"]
mod reference;

use ngfxe_gsm::burst::{self, AccessSync};
use ngfxe_gsm::coding::conv::{self, puncture};
use ngfxe_gsm::coding::interleave::{self, BURST, CODED, DiagonalRx, DiagonalTx};
use ngfxe_gsm::coding::pdtch::{self, Cs, USF_6};
use ngfxe_gsm::coding::sch::SchInfo;
use ngfxe_gsm::coding::tch_afs::{self, Mode};
use ngfxe_gsm::coding::tch_fs::{self, efr, fr};
use ngfxe_gsm::coding::{Failed, Soft, facch, octets_of_bits, rach, sch, soft, xcch};
use ngfxe_testkit::Rng;

/// Received bits: `bits` with the positions `at` flipped.
fn received<const N: usize>(bits: &[u8; N], at: &[usize]) -> [Soft; N] {
    let mut s = soft(bits);
    chan::flip(&mut s, at);
    s
}

/// Each position flipped with probability `per_mille`/1000.
fn noise(rng: &mut Rng, n: usize, per_mille: u64) -> Vec<usize> {
    (0..n).filter(|_| rng.below(1000) < per_mille).collect()
}

/// A normal burst's coded bits through the burst and back, clean.
fn over_normal(e: &[u8; BURST], tsc: u8) -> [Soft; BURST] {
    burst::normal_rx(&soft(&burst::normal(e, tsc)))
}

/// Whether the reference long division sees a corruption: `p` is not the parity of `d` under `g` with remainder
/// `rem`.
fn detectable(d: &[u8], p: &[u8], g: &[u8], rem: &[u8]) -> bool {
    reference::parity(d, g, rem) != p
}

/// `per_weight` error patterns of each weight 1..=t: random positions, every fourth a burst.
fn patterns(rng: &mut Rng, allowed: &[usize], t: usize, per_weight: usize) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    for w in 1..=t {
        for i in 0..per_weight {
            out.push(if i % 4 == 3 {
                chan::pick_burst(rng, allowed, w)
            } else {
                chan::pick(rng, allowed, w)
            });
        }
    }
    out
}

fn range(a: usize, b: usize) -> Vec<usize> {
    (a..b).collect()
}

// --- the codes' guarantees ----------------------------------------------------------------------------------------

/// The AMR codes' exact minimum distances after puncturing [D: computed here and, independently, by the same
/// search in Python over the clauses' lists].
const AFS_DMIN: [(Mode, usize); 8] = [
    (Mode::Afs12_2, 3),
    (Mode::Afs10_2, 3),
    (Mode::Afs7_95, 6),
    (Mode::Afs7_4, 5),
    (Mode::Afs6_7, 6),
    (Mode::Afs5_9, 11),
    (Mode::Afs5_15, 12),
    (Mode::Afs4_75, 11),
];

#[test]
fn the_codes_minimum_distances() {
    assert_eq!(
        chan::dmin(&conv::HALF, 224, &[]),
        7,
        "xCCH, FACCH/F, CS-1: dfree of G0/G1"
    );
    assert_eq!(chan::dmin(&conv::HALF, 185, &[]), 7, "TCH/FS class 1");
    assert_eq!(chan::dmin(&conv::HALF, 35, &[]), 7, "SCH");
    assert_eq!(chan::dmin(&conv::HALF, 14, &[]), 7, "RACH");
    assert_eq!(
        chan::dmin(&conv::HALF, 17, &rach::EXT_PUNCTURED),
        5,
        "the 11-bit access burst"
    );
    assert_eq!(chan::dmin(&conv::HALF, 290, &pdtch::CS2_PUNCTURED), 5, "CS-2");
    assert_eq!(chan::dmin(&conv::HALF, 334, &pdtch::CS3_PUNCTURED), 3, "CS-3");
    for (mode, d) in AFS_DMIN {
        assert_eq!(
            chan::dmin(&mode.code(), mode.bits() + 6, mode.punctured()),
            d,
            "{mode:?}"
        );
    }
}

// --- clean: through the bursts and back ---------------------------------------------------------------------------

#[test]
fn every_channel_round_trips_through_its_bursts() {
    let mut rng = Rng::salted(0xD5_1100, 1);
    for n in 0..16u8 {
        let tsc = n % 8;
        let block: [u8; 23] = rng.bytes(23).try_into().unwrap();
        let rx = xcch::encode(&block).map(|e| over_normal(&e, tsc));
        let d = xcch::decode(&rx);
        assert_eq!((d.check(), d.distance()), (Ok(()), 0));
        assert_eq!(d.good(), Some(block));

        let info = SchInfo::at(rng.u8() & 0x3F, 51 * (rng.u32() % 53_000) + 10 * u32::from(n % 5) + 1).unwrap();
        let rx = burst::synchronization_rx(&soft(&burst::synchronization(&sch::encode(&info))));
        assert_eq!(sch::decode(&rx).good(), Some(info));

        let (ra, bsic) = (rng.u8(), rng.u8() & 0x3F);
        let rx = burst::access_rx(&soft(&burst::access(&rach::encode(ra, bsic), AccessSync::Ts0)));
        assert_eq!(rach::decode(&rx, bsic).good(), Some(ra));
        let other = bsic ^ (1 + (rng.u8() % 63));
        assert_eq!(
            rach::decode(&rx, other).check(),
            Err(Failed::Colour { bsic }),
            "another cell's BSIC"
        );
        let ext = rach::ext_block(rng.u16() & 0x7FF);
        let rx = burst::access_rx(&soft(&burst::access(&rach::encode_ext(&ext, bsic), AccessSync::Ts1)));
        assert_eq!(rach::decode_ext(&rx, bsic).good(), Some(ext));
        assert_eq!(rach::ext_block(rach::ext_value(&ext)), ext);

        for cs in Cs::ALL {
            let block = chan::random_block(&mut rng, cs.bits());
            let rx = pdtch::encode(cs, &block).map(|e| over_normal(&e, tsc));
            let d = pdtch::decode(&rx);
            assert_eq!(d.check(), Ok(()), "{cs:?}");
            assert_eq!((d.raw().cs, d.raw().as_slice()), (cs, &block[..]), "{cs:?}");
        }
    }
}

/// One TCH block of a test stream.
#[derive(Clone, Debug)]
enum Sent {
    Fr([u16; 76]),
    Efr([u8; 244]),
    Facch([u8; 23]),
    Afs(Mode, Vec<u8>, u8),
}

impl Sent {
    fn coded(&self) -> ([u8; CODED], bool) {
        match self {
            Sent::Fr(p) => (fr::encode(p), false),
            Sent::Efr(s) => (efr::encode(s), false),
            Sent::Facch(b) => (facch::encode_coded(b), true),
            Sent::Afs(mode, s, id) => (tch_afs::encode_speech(*mode, s, *id), false),
        }
    }

    /// Whether `c` decodes back to this block.
    fn matches(&self, c: &[Soft; CODED]) -> bool {
        match self {
            Sent::Fr(p) => fr::decode(c).good() == Some(*p),
            Sent::Efr(s) => efr::decode(c).good() == Some(*s),
            Sent::Facch(b) => facch::decode_coded(c).good() == Some(*b),
            Sent::Afs(mode, s, id) => tch_afs::decode_speech(*mode, c)
                .good()
                .is_some_and(|sp| sp.bits() == &s[..] && sp.id == *id && sp.id_distance == 0),
        }
    }
}

/// A traffic stream of speech in every codec and stolen FACCH blocks, through the block-diagonal interleaver, normal
/// bursts and the deinterleaver: each block comes back with its stealing flags once the next four bursts arrive.
#[test]
fn a_traffic_stream_with_stolen_blocks_round_trips() {
    let mut rng = Rng::salted(0xD5_1101, 2);
    let mut tx = DiagonalTx::new();
    let mut rx = DiagonalRx::new();
    let mut last: Option<Sent> = None;
    for n in 0..60 {
        let sent = match rng.below(4) {
            0 => Sent::Fr(core::array::from_fn(|p| rng.u16() & ((1 << fr::WIDTHS[p]) - 1))),
            1 => Sent::Efr(chan::random_bits(&mut rng, 244).try_into().unwrap()),
            2 => Sent::Facch(rng.bytes(23).try_into().unwrap()),
            _ => {
                let mode = Mode::ALL[rng.below(8) as usize];
                Sent::Afs(mode, chan::random_bits(&mut rng, mode.bits()), (rng.u64() & 3) as u8)
            }
        };
        let (c, stolen) = sent.coded();
        let bursts = tx.push(&c, stolen).map(|e| over_normal(&e, 3));
        let (block, flags) = rx.push(&bursts);
        if let Some(prev) = last.take() {
            let want = u8::from(matches!(prev, Sent::Facch(_)));
            assert!(
                flags.iter().all(|f| f.hard() == Some(want)),
                "block {}: flags {flags:?}",
                n - 1
            );
            assert_eq!(interleave::stolen(&flags), want == 1);
            assert!(prev.matches(&block), "block {}: {prev:?}", n - 1);
        } else {
            assert!(
                block[..]
                    .iter()
                    .enumerate()
                    .all(|(k, s)| (k % 8 < 4) == (*s == Soft::ERASED))
            );
        }
        last = Some(sent);
    }
}

// --- within the code's power ----------------------------------------------------------------------------------------

#[test]
fn the_control_channels_correct_three_errors() {
    let mut rng = Rng::salted(0xD5_1103, 4);
    let all = range(0, CODED);
    for _ in 0..3 {
        let block: [u8; 23] = rng.bytes(23).try_into().unwrap();
        let c = xcch::encode_coded(&block);
        for at in patterns(&mut rng, &all, 3, 8) {
            let d = xcch::decode_coded(&received(&c, &at));
            assert_eq!((d.check(), d.distance() as usize), (Ok(()), at.len()), "{at:?}");
            assert_eq!(*d.raw(), block);
            assert_eq!(facch::decode_coded(&received(&c, &at)).good(), Some(block));
        }
        let info = SchInfo::at(rng.u8() & 0x3F, 51 * (rng.u32() % 53_000) + 21).unwrap();
        let e = sch::encode(&info);
        for at in patterns(&mut rng, &range(0, 78), 3, 8) {
            let d = sch::decode(&received(&e, &at));
            assert_eq!(
                (d.check(), d.distance() as usize, *d.raw()),
                (Ok(()), at.len(), info),
                "{at:?}"
            );
        }
        let (ra, bsic) = (rng.u8(), rng.u8() & 0x3F);
        let e = rach::encode(ra, bsic);
        for at in patterns(&mut rng, &range(0, 36), 3, 8) {
            let d = rach::decode(&received(&e, &at), bsic);
            assert_eq!(
                (d.check(), d.distance() as usize, *d.raw()),
                (Ok(()), at.len(), ra),
                "{at:?}"
            );
        }
        let ext = rach::ext_block(rng.u16() & 0x7FF);
        let e = rach::encode_ext(&ext, bsic);
        for at in patterns(&mut rng, &range(0, 36), 2, 8) {
            let d = rach::decode_ext(&received(&e, &at), bsic);
            assert_eq!(
                (d.check(), d.distance() as usize, *d.raw()),
                (Ok(()), at.len(), ext),
                "{at:?}"
            );
        }
    }
}

#[test]
fn the_packet_schemes_correct_what_their_codes_guarantee() {
    let mut rng = Rng::salted(0xD5_1104, 5);
    for (cs, t) in [(Cs::Cs1, 3), (Cs::Cs2, 2), (Cs::Cs3, 1)] {
        for _ in 0..4 {
            let block = chan::random_block(&mut rng, cs.bits());
            let c = pdtch::encode_coded(cs, &block);
            for at in patterns(&mut rng, &range(0, CODED), t, 8) {
                let d = pdtch::decode_coded(cs, &received(&c, &at));
                assert_eq!((d.check(), d.distance() as usize), (Ok(()), at.len()), "{cs:?} {at:?}");
                assert_eq!(d.raw().as_slice(), &block[..], "{cs:?}");
            }
        }
    }
    // CS-4 codes nothing but the USF: two errors among its twelve bits are corrected, the rest must be clean
    for _ in 0..4 {
        let block = chan::random_block(&mut rng, Cs::Cs4.bits());
        let c = pdtch::encode_coded(Cs::Cs4, &block);
        for at in patterns(&mut rng, &range(0, 12), 2, 8) {
            let d = pdtch::decode_coded(Cs::Cs4, &received(&c, &at));
            assert_eq!((d.check(), d.distance() as usize), (Ok(()), at.len()), "{at:?}");
            assert_eq!(d.raw().as_slice(), &block[..]);
        }
    }
    // the USF decodes from the first twelve coded bits alone, whatever the scheme (§5.1)
    for cs in [Cs::Cs2, Cs::Cs3, Cs::Cs4] {
        let block = chan::random_block(&mut rng, cs.bits());
        let usf = ((block[0] & 1) << 2) | (((block[0] >> 1) & 1) << 1) | ((block[0] >> 2) & 1);
        let c = pdtch::encode_coded(cs, &block);
        let mut first = [Soft::ERASED; 12];
        first.copy_from_slice(&soft(&c)[..12]);
        chan::flip(&mut first, &[3, 9]);
        assert_eq!(pdtch::usf_rx(&first), (usf, 2), "{cs:?}");
    }
}

#[test]
fn full_rate_speech_corrects_class_1_and_passes_class_2_through() {
    let mut rng = Rng::salted(0xD5_1105, 6);
    let class_1 = range(0, tch_fs::CODED_CLASS_1);
    for _ in 0..3 {
        let d: [u8; 260] = chan::random_bits(&mut rng, 260).try_into().unwrap();
        let c = tch_fs::encode(&d);
        for at in patterns(&mut rng, &class_1, 3, 8) {
            let got = tch_fs::decode(&received(&c, &at));
            assert_eq!(
                (got.check(), got.distance() as usize, *got.raw()),
                (Ok(()), at.len(), d),
                "{at:?}"
            );
        }
        // class 2 is not protected: its errors arrive in d(182..259), the frame still good
        let at = chan::pick(&mut rng, &range(tch_fs::CODED_CLASS_1, CODED), 5);
        let got = tch_fs::decode(&received(&c, &at));
        assert_eq!((got.check(), got.distance()), (Ok(()), 0));
        let wrong: Vec<usize> = (0..260).filter(|&k| got.raw()[k] != d[k]).collect();
        let mut want: Vec<usize> = at
            .iter()
            .map(|&k| k - tch_fs::CODED_CLASS_1 + tch_fs::CLASS_1)
            .collect();
        want.sort_unstable();
        assert_eq!(wrong, want);

        let params: [u16; 76] = core::array::from_fn(|p| rng.u16() & ((1 << fr::WIDTHS[p]) - 1));
        let c = fr::encode(&params);
        for at in patterns(&mut rng, &class_1, 3, 4) {
            assert_eq!(fr::decode(&received(&c, &at)).good(), Some(params), "{at:?}");
        }
        let s: [u8; 244] = chan::random_bits(&mut rng, 244).try_into().unwrap();
        let c = efr::encode(&s);
        for at in patterns(&mut rng, &class_1, 3, 4) {
            let got = efr::decode(&received(&c, &at));
            assert_eq!((got.check(), *got.raw()), (Ok(()), s), "{at:?}");
        }
    }
}

#[test]
fn amr_frames_correct_what_their_codes_guarantee() {
    let mut rng = Rng::salted(0xD5_1106, 7);
    let speech = range(8, CODED);
    for (mode, dmin) in AFS_DMIN {
        let t = (dmin - 1) / 2;
        for _ in 0..3 {
            let s = chan::random_bits(&mut rng, mode.bits());
            let id = (rng.u64() & 3) as u8;
            let c = tch_afs::encode_speech(mode, &s, id);
            for at in patterns(&mut rng, &speech, t, 6) {
                let got = tch_afs::decode_speech(mode, &received(&c, &at));
                assert_eq!(
                    (got.check(), got.distance() as usize),
                    (Ok(()), at.len()),
                    "{mode:?} {at:?}"
                );
                assert_eq!((got.raw().bits(), got.raw().id), (&s[..], id), "{mode:?}");
            }
            // the in-band code corrects two errors
            for at in patterns(&mut rng, &range(0, 8), 2, 4) {
                let got = tch_afs::decode_speech(mode, &received(&c, &at));
                assert_eq!(
                    (got.raw().id, usize::from(got.raw().id_distance)),
                    (id, at.len()),
                    "{mode:?}"
                );
                assert!(got.is_good());
            }
        }
    }
}

// --- beyond the code's power: refused exactly when the check can see it ---------------------------------------

/// 1..=4 random positions of `positions` to flip; callers make every fourth case undetectable themselves.
fn corruption(rng: &mut Rng, positions: &[usize]) -> Vec<usize> {
    let w = 1 + rng.below(4) as usize;
    chan::pick(rng, positions, w)
}

#[test]
fn a_planted_wrong_control_block_is_refused_exactly_when_the_fire_code_sees_it() {
    let mut rng = Rng::salted(0xD5_1107, 8);
    let fire = reference::poly(&[40, 26, 23, 17, 3, 0]);
    let (mut refused, mut taken) = (0, 0);
    for i in 0..64 {
        let d = chan::random_bits(&mut rng, 184);
        let mut u = d.clone();
        u.extend(reference::parity(&d, &fire, &reference::ones(40)));
        if i % 4 == 3 {
            // a wrong block the code cannot see: other data with its own parity
            let mut d2 = d.clone();
            d2[rng.below(184) as usize] ^= 1;
            u = d2.clone();
            u.extend(reference::parity(&d2, &fire, &reference::ones(40)));
        } else {
            for k in corruption(&mut rng, &range(0, 224)) {
                u[k] ^= 1;
            }
        }
        let mut c = [0u8; CODED];
        conv::HALF.encode(&u, &mut c);
        let got = xcch::decode_coded(&soft(&c));
        let mut block = [0u8; 23];
        octets_of_bits(&u[..184], &mut block);
        assert_eq!((got.distance(), *got.raw()), (0, block));
        let seen = detectable(&u[..184], &u[184..], &fire, &reference::ones(40));
        assert_eq!(got.check(), if seen { Err(Failed::Fire) } else { Ok(()) }, "case {i}");
        if seen { refused += 1 } else { taken += 1 }
    }
    assert!(refused > 0 && taken > 0);
}

#[test]
fn a_planted_wrong_speech_frame_is_refused_exactly_when_its_crc_sees_it() {
    let mut rng = Rng::salted(0xD5_1108, 9);
    let g3 = reference::poly(&[3, 1, 0]);
    let mut seen_both = [0usize; 2];
    // TCH/FS: class 1a and its three parity bits
    for i in 0..48 {
        let d = chan::random_bits(&mut rng, 260);
        let mut p = reference::parity(&d[..50], &g3, &reference::ones(3));
        let mut d2 = d.clone();
        let mut bits: Vec<u8> = d2[..50].iter().chain(&p).copied().collect();
        for k in corruption(&mut rng, &range(0, 53)) {
            bits[k] ^= 1;
        }
        if i % 4 == 3 {
            p = reference::parity(&bits[..50], &g3, &reference::ones(3));
            bits[50..].copy_from_slice(&p);
        }
        d2[..50].copy_from_slice(&bits[..50]);
        let mut u = vec![0u8; 185];
        for k in 0..91 {
            u[k] = d2[2 * k];
            u[184 - k] = d2[2 * k + 1];
        }
        u[91..94].copy_from_slice(&bits[50..]);
        let mut c = [0u8; CODED];
        conv::HALF.encode(&u, &mut c[..378]);
        c[378..].copy_from_slice(&d2[182..]);
        let got = tch_fs::decode(&soft(&c));
        assert_eq!((got.distance(), &got.raw()[..]), (0, &d2[..]));
        let seen = detectable(&bits[..50], &bits[50..], &g3, &reference::ones(3));
        assert_eq!(
            got.check(),
            if seen { Err(Failed::ClassOneA) } else { Ok(()) },
            "case {i}"
        );
        seen_both[usize::from(seen)] += 1;
    }
    // EFR: the 65 protected bits and the 8-bit CRC; the re-encoding gives class 1a a passing 3-bit CRC
    let g8 = reference::poly(&[8, 4, 3, 2, 0]);
    let crc_w: Vec<usize> = efr::CRC_BITS
        .iter()
        .map(|&s| (1..=252).find(|&k| efr::source(k) == u16::from(s)).unwrap() as usize - 1)
        .chain(252..260)
        .collect();
    for i in 0..48 {
        let s: [u8; 244] = chan::random_bits(&mut rng, 244).try_into().unwrap();
        let mut w = efr::w_of_s(&s);
        for k in corruption(&mut rng, &crc_w) {
            w[k] ^= 1;
        }
        let s2 = efr::s_of_w(&w);
        let b: Vec<u8> = efr::CRC_BITS.iter().map(|&j| s2[usize::from(j) - 1]).collect();
        let seen = detectable(&b, &w[252..], &g8, &[0; 8]);
        let got = efr::decode(&soft(&tch_fs::encode(&efr::d_of_w(&w))));
        assert_eq!((got.distance(), *got.raw()), (0, s2));
        assert_eq!(got.check(), if seen { Err(Failed::EfrCrc) } else { Ok(()) }, "case {i}");
        seen_both[usize::from(seen)] += 1;
    }
    // AMR: class 1a and its six parity bits, every mode
    let g6 = reference::poly(&[6, 5, 3, 2, 1, 0]);
    for i in 0..64 {
        let mode = Mode::ALL[i % 8];
        let (kd, k1a) = (mode.bits(), mode.class_1a());
        let s = chan::random_bits(&mut rng, kd);
        let mut d = vec![0u8; kd];
        tch_afs::d_of_s(mode, &s, &mut d);
        let mut u = d[..k1a].to_vec();
        u.extend(reference::parity(&d[..k1a], &g6, &reference::ones(6)));
        u.extend_from_slice(&d[k1a..]);
        for k in corruption(&mut rng, &range(0, k1a + 6)) {
            u[k] ^= 1;
        }
        if i % 4 == 3 {
            let p = reference::parity(&u[..k1a], &g6, &reference::ones(6));
            u[k1a..k1a + 6].copy_from_slice(&p);
        }
        let code = mode.code();
        let mut full = vec![0u8; code.coded_len(kd + 6)];
        code.encode(&u, &mut full);
        let mut c = [0u8; CODED];
        c[..8].copy_from_slice(&tch_afs::inband_speech(1));
        puncture(&full, mode.punctured(), &mut c[8..]);
        let got = tch_afs::decode_speech(mode, &soft(&c));
        let mut d2 = u[..k1a].to_vec();
        d2.extend_from_slice(&u[k1a + 6..]);
        let mut s2 = vec![0u8; kd];
        tch_afs::s_of_d(mode, &d2, &mut s2);
        assert_eq!((got.distance(), got.raw().bits()), (0, &s2[..]), "{mode:?}");
        let seen = detectable(&u[..k1a], &u[k1a..k1a + 6], &g6, &reference::ones(6));
        assert_eq!(
            got.check(),
            if seen { Err(Failed::AmrCrc) } else { Ok(()) },
            "{mode:?} case {i}"
        );
        seen_both[usize::from(seen)] += 1;
    }
    assert!(seen_both[0] > 0 && seen_both[1] > 0);
}

#[test]
fn a_planted_wrong_short_block_is_refused_exactly_when_its_check_sees_it() {
    let mut rng = Rng::salted(0xD5_1109, 10);
    // SCH: 25 bits and ten parity bits
    let g10 = reference::poly(&[10, 8, 6, 5, 4, 2, 0]);
    for i in 0..32 {
        let d = chan::random_bits(&mut rng, 25);
        let mut u = d.clone();
        u.extend(reference::parity(&d, &g10, &reference::ones(10)));
        for k in corruption(&mut rng, &range(0, 35)) {
            u[k] ^= 1;
        }
        if i % 4 == 3 {
            let p = reference::parity(&u[..25], &g10, &reference::ones(10));
            u[25..].copy_from_slice(&p);
        }
        let mut e = [0u8; 78];
        conv::HALF.encode(&u, &mut e);
        let got = sch::decode(&soft(&e));
        assert_eq!((got.distance(), got.raw().bits().to_vec()), (0, u[..25].to_vec()));
        let seen = detectable(&u[..25], &u[25..], &g10, &reference::ones(10));
        assert_eq!(
            got.check(),
            if seen { Err(Failed::SchParity) } else { Ok(()) },
            "case {i}"
        );
    }
    // RACH: the colour names the BSIC the corrupted parity implies
    let g6 = reference::poly(&[6, 5, 3, 2, 1, 0]);
    for i in 0..32 {
        let (ra, bsic) = (rng.u8(), rng.u8() & 0x3F);
        let d = reference::bits(&[ra], 8);
        let mut u = d.clone();
        let p = reference::parity(&d, &g6, &reference::ones(6));
        u.extend((0..6).map(|k| p[k] ^ ((bsic >> (5 - k)) & 1)));
        for k in corruption(&mut rng, &range(0, 14)) {
            u[k] ^= 1;
        }
        let mut e = [0u8; 36];
        conv::HALF.encode(&u, &mut e);
        let got = rach::decode(&soft(&e), bsic);
        let mut ra2 = [0u8; 1];
        octets_of_bits(&u[..8], &mut ra2);
        let p2 = reference::parity(&u[..8], &g6, &reference::ones(6));
        let named = (0..6).fold(0u8, |a, k| (a << 1) | (u[8 + k] ^ p2[k]));
        assert_eq!((got.distance(), *got.raw()), (0, ra2[0]));
        assert_eq!(
            got.check(),
            if named == bsic {
                Ok(())
            } else {
                Err(Failed::Colour { bsic: named })
            },
            "case {i}"
        );
    }
    // CS-2…CS-4: the data, the USF among them, and the 16-bit BCS
    let g16 = reference::poly(&[16, 12, 5, 0]);
    for i in 0..48 {
        let cs = [Cs::Cs2, Cs::Cs3, Cs::Cs4][i % 3];
        let k = cs.bits();
        let block = chan::random_block(&mut rng, k);
        let mut d = reference::bits(&block, k);
        let mut p = reference::parity(&d, &g16, &reference::ones(16));
        let mut dp: Vec<u8> = d.iter().chain(&p).copied().collect();
        for x in corruption(&mut rng, &range(3, k + 16)) {
            dp[x] ^= 1;
        }
        if i % 4 == 3 {
            let q = reference::parity(&dp[..k], &g16, &reference::ones(16));
            dp[k..].copy_from_slice(&q);
        }
        d.copy_from_slice(&dp[..k]);
        p.copy_from_slice(&dp[k..]);
        let usf = usize::from(d[0] * 4 + d[1] * 2 + d[2]);
        let mut c = [0u8; CODED];
        if cs == Cs::Cs4 {
            c[..12].copy_from_slice(&pdtch::usf_code(usf as u8));
            c[12..440].copy_from_slice(&d[3..]);
            c[440..].copy_from_slice(&p);
        } else {
            let mut u: Vec<u8> = (0..6).map(|b| (USF_6[usf] >> (5 - b)) & 1).collect();
            u.extend_from_slice(&d[3..]);
            u.extend_from_slice(&p);
            let mut full = vec![0u8; conv::HALF.coded_len(u.len())];
            conv::HALF.encode(&u, &mut full);
            let gone: &[u16] = if cs == Cs::Cs2 {
                &pdtch::CS2_PUNCTURED
            } else {
                &pdtch::CS3_PUNCTURED
            };
            puncture(&full, gone, &mut c);
        }
        let got = pdtch::decode_coded(cs, &soft(&c));
        let mut want = vec![0u8; cs.octets()];
        octets_of_bits(&d, &mut want);
        assert_eq!((got.distance(), got.raw().as_slice()), (0, &want[..]), "{cs:?}");
        let seen = detectable(&d, &p, &g16, &reference::ones(16));
        assert_eq!(
            got.check(),
            if seen { Err(Failed::Bcs) } else { Ok(()) },
            "{cs:?} case {i}"
        );
    }
}

// --- beyond the code's power: heavy noise ----------------------------------------------------------------------

/// With one bit in five flipped, far past every code's power, the wrong blocks a decoder takes stay within what its
/// check lets through: none for the fire code (one in 2^40), a few percent at most for the 16-bit BCS, about 2^−r for
/// the short checks (TCH/FS's three bits pass one wrong class 1a in eight).
#[test]
fn under_heavy_noise_a_decoder_takes_no_more_wrong_blocks_than_its_check_allows() {
    let mut rng = Rng::salted(0xD5_1110, 11);
    let trials = 160;
    let mut wrong = [0usize; 6];
    for _ in 0..trials {
        let block: [u8; 23] = rng.bytes(23).try_into().unwrap();
        let at = noise(&mut rng, CODED, 200);
        let got = xcch::decode_coded(&received(&xcch::encode_coded(&block), &at));
        wrong[0] += usize::from(got.good().is_some_and(|b| b != block));

        let cs = [Cs::Cs2, Cs::Cs3][rng.below(2) as usize];
        let b = chan::random_block(&mut rng, cs.bits());
        let at = noise(&mut rng, CODED, 200);
        let got = pdtch::decode_coded(cs, &received(&pdtch::encode_coded(cs, &b), &at));
        wrong[1] += usize::from(got.good().is_some_and(|x| x.as_slice() != &b[..]));

        let d: [u8; 260] = chan::random_bits(&mut rng, 260).try_into().unwrap();
        let at = noise(&mut rng, CODED, 200);
        let got = tch_fs::decode(&received(&tch_fs::encode(&d), &at));
        wrong[2] += usize::from(got.good().is_some_and(|x| x[..50] != d[..50]));

        let mode = Mode::ALL[rng.below(8) as usize];
        let s = chan::random_bits(&mut rng, mode.bits());
        let at = noise(&mut rng, CODED, 200);
        let got = tch_afs::decode_speech(mode, &received(&tch_afs::encode_speech(mode, &s, 0), &at));
        let mut d_sent = vec![0u8; mode.bits()];
        tch_afs::d_of_s(mode, &s, &mut d_sent);
        wrong[3] += usize::from(got.good().is_some_and(|x| {
            let mut d_got = vec![0u8; mode.bits()];
            tch_afs::d_of_s(mode, x.bits(), &mut d_got);
            d_got[..mode.class_1a()] != d_sent[..mode.class_1a()]
        }));

        let info = SchInfo::at(rng.u8() & 0x3F, 51 * (rng.u32() % 53_000) + 31).unwrap();
        let at = noise(&mut rng, 78, 200);
        let got = sch::decode(&received(&sch::encode(&info), &at));
        wrong[4] += usize::from(got.good().is_some_and(|x| x != info));

        let (ra, bsic) = (rng.u8(), rng.u8() & 0x3F);
        let at = noise(&mut rng, 36, 200);
        let got = rach::decode(&received(&rach::encode(ra, bsic), &at), bsic);
        wrong[5] += usize::from(got.good().is_some_and(|x| x != ra));
    }
    // allowances: 0 (fire), 3 % (BCS: 2^-16), 25 % (3-bit CRC: 1/8), 6 % (6-bit: 1/64), 2 % (10-bit), 6 % (the
    // colour: 1/64)
    let allowed = [
        0,
        trials * 3 / 100,
        trials / 4,
        trials * 6 / 100,
        trials * 2 / 100,
        trials * 6 / 100,
    ];
    for (i, (&w, &a)) in wrong.iter().zip(&allowed).enumerate() {
        assert!(w <= a, "check {i}: {w} wrong blocks taken of {trials}, allowed {a}");
    }
    assert!(
        wrong[2] > 0,
        "a 3-bit CRC lets some wrong class 1a through: the noise is past the code's power"
    );
}
