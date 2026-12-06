// SPDX-License-Identifier: MPL-2.0

//! 45.003 and 45.002 against their text: known answers worked by hand from the clauses, the encoders against
//! reference encoders written from the printed formulas (`support/reference.rs`), the tables against each other and
//! the clauses' counts, and negative controls (a flipped generator tap, a mutated rule) the known answers must catch.

#[path = "support/chan.rs"]
mod chan;
#[path = "support/reference.rs"]
mod reference;

use ngfxe_gsm::burst::Rfn;
use ngfxe_gsm::coding::conv::{self, Conv, Out};
use ngfxe_gsm::coding::cyclic::{self, Cyclic};
use ngfxe_gsm::coding::interleave::position;
use ngfxe_gsm::coding::pdtch::{self, Cs, USF_6, USF_12};
use ngfxe_gsm::coding::sch::SchInfo;
use ngfxe_gsm::coding::tch_afs::{self, INBAND_SPEECH, Mode};
use ngfxe_gsm::coding::tch_fs::{self, efr, fr};
use ngfxe_gsm::coding::{rach, sch, xcch};
use ngfxe_testkit::Rng;

// --- known answers, worked by hand from the clauses ---------------------------------------------------------------

/// §3.1.2.2: an impulse through G0 = 1 + D^3 + D^4 and G1 = 1 + D + D^3 + D^4 gives their coefficients interleaved.
fn half_impulse(code: &Conv) -> bool {
    let mut c = [0u8; 10];
    code.encode(&[1], &mut c);
    c == [1, 1, 0, 1, 0, 0, 1, 1, 1, 1]
}

/// §3.1.2.2 by hand: u = 1, 0, 1, 1 and four tail bits through c(2k) = u(k) + u(k−3) + u(k−4) and c(2k+1) = u(k) +
/// u(k−1) + u(k−3) + u(k−4).
fn half_worked(code: &Conv) -> bool {
    let mut c = [0u8; 16];
    code.encode(&[1, 0, 1, 1], &mut c);
    c == [1, 1, 0, 1, 1, 1, 0, 1, 1, 0, 1, 1, 0, 0, 1, 1]
}

/// §3.9.4.4 TCH/AFS10.2 by hand: u(0) = 1 alone, r(k) = u(k) + r(k−1) + r(k−2) + r(k−3) + r(k−4), C(3k) = r(k) +
/// r(k−1) + r(k−3) + r(k−4), C(3k+1) = r(k) + r(k−2) + r(k−4), C(3k+2) = u(k), then four termination steps with
/// r(k) = 0 and C(3k+2) = r(k−1) + r(k−2) + r(k−3) + r(k−4).
fn afs10_2_worked(code: &Conv) -> bool {
    let mut c = [0u8; 15];
    code.encode(&[1], &mut c);
    c == [1, 1, 1, 1, 0, 1, 0, 1, 1, 1, 0, 1, 1, 1, 1]
}

#[test]
fn the_convolutional_codes_answer_as_worked_by_hand() {
    assert!(half_impulse(&conv::HALF));
    assert!(half_worked(&conv::HALF));
    assert!(afs10_2_worked(&conv::AFS10_2));
}

/// The parity of a block of zeros ending in a 1: d·D^r mod g is g without D^r, complemented where the clause's
/// remainder is all ones.
fn parity_of_last_bit(code: &Cyclic) -> Vec<u8> {
    let mut d = vec![0u8; 20];
    d[19] = 1;
    let mut p = vec![0u8; usize::from(code.r)];
    code.parity(&d, &mut p);
    p
}

/// The parity clauses' known answers, by hand: each generator's low terms, complemented where the remainder is all
/// ones.
fn parity_known_answers(fire: &Cyclic, fs: &Cyclic, efr: &Cyclic, amr: &Cyclic, sch: &Cyclic, pdtch: &Cyclic) -> bool {
    let zeros_except = |r: usize, at: &[usize]| -> Vec<u8> { (0..r).map(|i| u8::from(!at.contains(&i))).collect() };
    // §4.1.2: D^40 mod g = D^26 + D^23 + D^17 + D^3 + 1, so p(39 − e) = 0 for those e
    parity_of_last_bit(fire) == zeros_except(40, &[13, 16, 22, 36, 39])
        // §3.1.2.1: D^3 mod (D^3 + D + 1) = D + 1: p = 1, 0, 0
        && parity_of_last_bit(fs) == [1, 0, 0]
        // §3.1.1.1: remainder 0, D^8 mod g = D^4 + D^3 + D^2 + 1
        && parity_of_last_bit(efr) == [0, 0, 0, 1, 1, 1, 0, 1]
        // §3.9.4.3 (and §4.6.1's generator): D^6 mod g = D^5 + D^3 + D^2 + D + 1
        && parity_of_last_bit(amr) == [0, 1, 0, 0, 0, 0]
        // §4.7: D^10 mod g = D^8 + D^6 + D^5 + D^4 + D^2 + 1
        && parity_of_last_bit(sch) == [1, 0, 1, 0, 0, 0, 1, 0, 1, 0]
        // §5.1.2.2: D^16 mod g = D^12 + D^5 + 1
        && parity_of_last_bit(pdtch) == zeros_except(16, &[3, 10, 15])
}

#[test]
fn the_parity_clauses_answer_as_worked_by_hand() {
    assert!(parity_known_answers(
        &cyclic::FIRE,
        &cyclic::TCH_FS,
        &cyclic::EFR,
        &cyclic::AMR,
        &cyclic::SCH,
        &cyclic::PDTCH
    ));
    assert_eq!(
        cyclic::RACH,
        cyclic::AMR,
        "§4.6.1 and §3.9.4.3 state the same generator and remainder"
    );
    // the all-zero block: the remainder itself
    for code in [cyclic::FIRE, cyclic::TCH_FS, cyclic::AMR, cyclic::SCH, cyclic::PDTCH] {
        let mut p = vec![9u8; usize::from(code.r)];
        code.parity(&[0; 30], &mut p);
        assert!(p.iter().all(|&b| b == 1));
    }
    let mut p = [9u8; 8];
    cyclic::EFR.parity(&[0; 65], &mut p);
    assert_eq!(p, [0; 8]);
    // §4.1.2 states the fire generator as a product
    assert_eq!(cyclic::FIRE_G, cyclic::poly(&[40, 26, 23, 17, 3, 0]));
}

/// Rows of 45.003 Table 1 as printed: for j, the k of sub-blocks 0..3 (even j) or 4..7 (odd j).
const TABLE_1_ROWS: [(usize, [usize; 4]); 16] = [
    (0, [0, 57, 114, 171]),
    (1, [228, 285, 342, 399]),
    (2, [64, 121, 178, 235]),
    (3, [292, 349, 406, 7]),
    (4, [128, 185, 242, 299]),
    (5, [356, 413, 14, 71]),
    (6, [192, 249, 306, 363]),
    (7, [420, 21, 78, 135]),
    (8, [256, 313, 370, 427]),
    (9, [28, 85, 142, 199]),
    (10, [320, 377, 434, 35]),
    (11, [92, 149, 206, 263]),
    (110, [328, 385, 442, 43]),
    (111, [100, 157, 214, 271]),
    (112, [392, 449, 50, 107]),
    (113, [164, 221, 278, 335]),
];

/// Whether a position rule reproduces Table 1's rows (the sub-block is k mod 8).
fn table_1_holds(pos: impl Fn(usize) -> usize) -> bool {
    TABLE_1_ROWS.iter().all(|&(j, ks)| {
        ks.iter()
            .enumerate()
            .all(|(b, &k)| pos(k) == j && k % 8 == b + 4 * (j % 2))
    })
}

#[test]
fn the_interleaving_rule_reproduces_table_1() {
    assert!(table_1_holds(position));
    assert!(reference::position_is_rule());
}

/// 44.018 figure 9.1.30a.1 and 45.002 §3.3.2.2.1 by hand: BSIC 101 011, T1 = 0x5A5 (1445), T2 = 13, T3' = 3 lays out
/// as AE D2 B5 01; the frame is 51·((31 − 13) mod 26) + 31 + 1326·1445 = 1,917,019 (45.010 §4).
#[test]
fn the_sch_information_lays_out_as_worked_by_hand() {
    let info = SchInfo {
        bsic: 0b101_011,
        rfn: Rfn {
            t1: 0x5A5,
            t2: 13,
            t3p: 3,
        },
    };
    assert_eq!(info.octets(), [0xAE, 0xD2, 0xB5, 0x01]);
    assert_eq!(SchInfo::from_octets(&[0xAE, 0xD2, 0xB5, 0x01]), info);
    assert_eq!(info.rfn.frame(), 1_917_019);
    assert_eq!(Rfn::of_frame(1_917_019), Some(info.rfn));
    // a cell with BSIC 7, 7 in frame 1 (T1 0, T2 1, T3' 0): BSIC in d(2..7), T2's bit 0 in d(18)
    let d = SchInfo::at(0x3F, 1).unwrap().bits();
    let ones: Vec<usize> = (0..25).filter(|&k| d[k] == 1).collect();
    assert_eq!(ones, [2, 3, 4, 5, 6, 7, 18]);
}

/// §4.6.1 by hand: RA 0, BSIC 0. The parity of zero is all ones and so are the colour bits: u = eight 0s, six 1s,
/// four tail 0s through the rate-1/2 code.
#[test]
fn a_random_access_codes_as_worked_by_hand() {
    let mut want = [0u8; 36];
    want[16..].copy_from_slice(&[1, 1, 1, 0, 1, 0, 0, 1, 1, 0, 1, 0, 0, 1, 0, 0, 0, 0, 1, 1]);
    assert_eq!(rach::encode(0, 0), want);
}

/// §3.9's in-band table for speech frames as printed (ic(7)..ic(0) left to right), and the code's distance.
#[test]
fn the_in_band_codes_are_the_table() {
    let speech = ["00000000", "10111010", "01011101", "11100111"];
    for id in 0..4usize {
        assert_eq!(u8::from_str_radix(speech[id], 2).unwrap(), INBAND_SPEECH[id]);
        let ic = tch_afs::inband_speech(id as u8);
        let printed: Vec<u8> = speech[id].bytes().rev().map(|b| b - b'0').collect();
        assert_eq!(ic.to_vec(), printed, "ic(0) is the printed string's last character");
    }
    let dist8 = |a: u8, b: u8| (a ^ b).count_ones();
    let d8 = (0..4).flat_map(|a| (0..4).filter(move |&b| b != a).map(move |b| (a, b)));
    assert_eq!(
        d8.map(|(a, b)| dist8(INBAND_SPEECH[a], INBAND_SPEECH[b])).min(),
        Some(5)
    );
}

/// §5.1: "the first twelve coded bits are representing the same bit pattern, irrespective of the coding scheme" —
/// CS-2's and CS-3's precoded USF through the convolutional code equal CS-4's twelve bits, for every USF.
#[test]
fn the_usf_codes_agree_as_the_clause_says() {
    for (usf, &pre) in USF_6.iter().enumerate() {
        let u: Vec<u8> = (0..6).map(|i| (pre >> (5 - i)) & 1).collect();
        let mut c = [0u8; 20];
        conv::HALF.encode(&u, &mut c);
        assert_eq!(c[..12], pdtch::usf_code(usf as u8), "USF {usf}");
        // the precoding is systematic: u'(0..2) = d(0..2)
        assert_eq!(usize::from(pre >> 3), usf);
    }
    let w = |x: u16| x.count_ones();
    assert_eq!(
        (1..8).map(|v| w(USF_12[v])).min(),
        Some(5),
        "the 12-bit USF code's minimum distance"
    );
    let flags: Vec<u8> = Cs::ALL
        .iter()
        .map(|cs| cs.flags().iter().fold(0u8, |a, &b| (a << 1) | b))
        .collect();
    let d = (0..4).flat_map(|a| (0..4).filter(move |&b| b != a).map(move |b| (a, b)));
    assert_eq!(d.map(|(a, b)| (flags[a] ^ flags[b]).count_ones()).min(), Some(5));
}

// --- the tables ---------------------------------------------------------------------------------------------------

#[test]
fn table_2_names_every_parameter_bit_once_and_its_labels_fall_where_printed() {
    let mut seen = std::collections::BTreeSet::new();
    for &(p, b) in &fr::IMPORTANCE {
        assert!(
            (1..=76).contains(&p) && b < fr::WIDTHS[usize::from(p) - 1],
            "parameter {p} bit {b}"
        );
        assert!(seen.insert((p, b)), "parameter {p} bit {b} twice");
    }
    assert_eq!(seen.len(), 260);
    assert_eq!(fr::WIDTHS.iter().map(|&w| usize::from(w)).sum::<usize>(), 260);
    // the labels printed in the table's last column
    assert_eq!(fr::IMPORTANCE[0], (1, 5));
    assert_eq!(fr::IMPORTANCE[1..5], [(12, 5), (29, 5), (46, 5), (63, 5)]);
    assert_eq!(fr::IMPORTANCE[49], (60, 1), "d49 ends class 1a");
    assert_eq!(fr::IMPORTANCE[50], (5, 2), "d50 begins class 1b");
    assert_eq!(fr::IMPORTANCE[181], (67, 1), "d181 ends class 1");
    assert_eq!(fr::IMPORTANCE[182], (68, 1), "d182 begins class 2");
    assert_eq!(fr::IMPORTANCE[259], (6, 0), "d259");
}

#[test]
fn table_6_and_the_efr_crc_agree_with_the_classes() {
    let mut w: Vec<u16> = efr::TABLE_6.to_vec();
    w.sort_unstable();
    assert_eq!(w, (1..=260).collect::<Vec<u16>>(), "Table 6 is w(1..260) once each");
    // "CRC-POLY w253 - w260" follows "FCB-GAIN 4 w249" as d65..d72
    assert_eq!(efr::TABLE_6[65..73], [253, 254, 255, 256, 257, 258, 259, 260]);
    // the CRC's 65 bits are class 1a's 50 (all speech bits) and 15 of class 1b (§3.1.1.1)
    let crc: std::collections::BTreeSet<u16> = efr::CRC_BITS.iter().map(|&s| u16::from(s)).collect();
    assert_eq!(crc.len(), 65);
    let s_of = |k: usize| efr::source(efr::TABLE_6[k]);
    let class_1a: std::collections::BTreeSet<u16> = (0..50).map(s_of).collect();
    assert!(class_1a.iter().all(|&s| s != 0), "class 1a holds no parity bit");
    assert!(class_1a.is_subset(&crc));
    let rest: Vec<u16> = crc.difference(&class_1a).copied().collect();
    assert_eq!(rest.len(), 15);
    assert!(
        rest.iter().all(|&s| (50..182).any(|k| s_of(k) == s)),
        "the other 15 are class 1b"
    );
    // every s(1..244) is carried once, the four repeated ones three times
    let mut copies = [0usize; 245];
    for k in 1..=252u16 {
        copies[usize::from(efr::source(k))] += 1;
    }
    for (s, &n) in copies.iter().enumerate().skip(1) {
        assert_eq!(n, if [70, 120, 173, 223].contains(&s) { 3 } else { 1 }, "s{s}");
    }
}

#[test]
fn the_sorting_tables_are_permutations_of_the_right_length() {
    for mode in Mode::ALL {
        let t = mode.sorting();
        assert_eq!(t.len(), mode.bits(), "{mode:?}");
        let mut v: Vec<usize> = t.iter().map(|&x| usize::from(x)).collect();
        v.sort_unstable();
        assert_eq!(v, (0..mode.bits()).collect::<Vec<_>>(), "{mode:?}");
    }
    // printed rows: Table 7's second and last, Table 14's first
    assert_eq!(
        tch_afs::sorting::SORT_12_2[10..20],
        [10, 11, 12, 13, 14, 23, 15, 16, 17, 18]
    );
    assert_eq!(tch_afs::sorting::SORT_12_2[240..], [237, 236, 96, 199]);
    assert_eq!(tch_afs::sorting::SORT_10_2[..8], [7, 6, 5, 4, 3, 2, 1, 0]);
}

#[test]
fn every_mode_punctures_to_448_bits_and_its_counts_are_the_clauses() {
    // (Kd, Kd1a, rate, output bits, punctured) as §3.9.4.2–§3.9.4.4 tabulate them
    let table = [
        (Mode::Afs12_2, 244, 81, 2, 508, 60),
        (Mode::Afs10_2, 204, 65, 3, 642, 194),
        (Mode::Afs7_95, 159, 75, 3, 513, 65),
        (Mode::Afs7_4, 148, 61, 3, 474, 26),
        (Mode::Afs6_7, 134, 55, 4, 576, 128),
        (Mode::Afs5_9, 118, 55, 4, 520, 72),
        (Mode::Afs5_15, 103, 49, 5, 565, 117),
        (Mode::Afs4_75, 95, 39, 5, 535, 87),
    ];
    for (mode, kd, k1a, rate, n, gone) in table {
        let code = mode.code();
        assert_eq!(
            (mode.bits(), mode.class_1a(), usize::from(code.rate)),
            (kd, k1a, rate),
            "{mode:?}"
        );
        assert_eq!(code.coded_len(kd + 6), n, "{mode:?}");
        let p = mode.punctured();
        assert_eq!(p.len(), gone, "{mode:?}");
        assert!(
            p.windows(2).all(|w| w[0] < w[1]) && usize::from(p[p.len() - 1]) < n,
            "{mode:?}"
        );
        assert_eq!(n - gone, 448, "{mode:?}");
    }
    assert_eq!(pdtch::CS2_PUNCTURED.len(), 588 - 456);
    assert_eq!(pdtch::CS3_PUNCTURED.len(), 676 - 456);
}

// --- the library against the reference encoders (random blocks, seeded) -------------------------------------------

#[test]
fn every_encoder_is_its_clause_written_out() {
    let mut rng = Rng::salted(0xD5_1000, 1);
    for _ in 0..24 {
        let block: [u8; 23] = rng.bytes(23).try_into().unwrap();
        assert_eq!(xcch::encode_coded(&block).to_vec(), reference::xcch(&block));

        let d: [u8; 260] = chan::random_bits(&mut rng, 260).try_into().unwrap();
        assert_eq!(tch_fs::encode(&d).to_vec(), reference::tch_fs(&d));

        let params: [u16; 76] = core::array::from_fn(|p| rng.u16() & ((1 << fr::WIDTHS[p]) - 1));
        assert_eq!(fr::d_of_params(&params).to_vec(), reference::fr_d(&params));
        assert_eq!(
            fr::encode(&params).to_vec(),
            reference::tch_fs(&reference::fr_d(&params))
        );

        let s: [u8; 244] = chan::random_bits(&mut rng, 244).try_into().unwrap();
        assert_eq!(efr::w_of_s(&s).to_vec(), reference::efr_w(&s));
        assert_eq!(efr::encode(&s).to_vec(), reference::efr(&s));

        for mode in Mode::ALL {
            let s = chan::random_bits(&mut rng, mode.bits());
            let id = (rng.u64() & 3) as u8;
            assert_eq!(
                tch_afs::encode_speech(mode, &s, id).to_vec(),
                reference::afs_speech(mode, &s, id),
                "{mode:?}"
            );
        }

        let info = SchInfo::from_octets(&rng.bytes(4).try_into().unwrap());
        assert_eq!(sch::encode(&info).to_vec(), reference::sch(&info.bits()));

        let (ra, bsic) = (rng.u8(), rng.u8() & 0x3F);
        assert_eq!(rach::encode(ra, bsic).to_vec(), reference::rach(ra, bsic));
        let ext = rach::ext_block(rng.u16() & 0x7FF);
        assert_eq!(rach::encode_ext(&ext, bsic).to_vec(), reference::rach11(&ext, bsic));

        for cs in Cs::ALL {
            let block = chan::random_block(&mut rng, cs.bits());
            assert_eq!(
                pdtch::encode_coded(cs, &block).to_vec(),
                reference::cs(cs, &block),
                "{cs:?}"
            );
        }
    }
}

// --- negative controls: the known answers catch a flipped tap or a mutated rule -----------------------------------

/// The code with each generator tap (and feedback tap) flipped in turn.
fn mutants(code: &Conv) -> Vec<Conv> {
    let m = u32::from(code.memory);
    let mut out = Vec::new();
    for j in 0..usize::from(code.rate) {
        if let Out::Gen(g) = code.outs[j] {
            for bit in 0..=m {
                let mut c = *code;
                c.outs[j] = Out::Gen(g ^ (1 << bit));
                out.push(c);
            }
        }
    }
    if code.feedback != 0 {
        for bit in 0..m {
            let mut c = *code;
            c.feedback ^= 1 << bit;
            out.push(c);
        }
    }
    out
}

#[test]
fn a_flipped_generator_tap_fails_the_known_answers() {
    for m in mutants(&conv::HALF) {
        assert!(!(half_impulse(&m) && half_worked(&m)), "{m:?} passed the known answers");
    }
    for m in mutants(&conv::AFS10_2) {
        assert!(!afs10_2_worked(&m), "{m:?} passed the known answer");
    }
    // each AMR mode's code matches its clause written out, and every mutant differs
    let mut rng = Rng::salted(0xD5_1001, 2);
    for mode in Mode::ALL {
        let u = chan::random_bits(&mut rng, mode.bits() + 6);
        let want = reference::afs(mode, &u);
        let mut c = vec![0u8; want.len()];
        mode.code().encode(&u, &mut c);
        assert_eq!(c, want, "{mode:?}");
        for m in mutants(&mode.code()) {
            m.encode(&u, &mut c);
            assert_ne!(c, want, "{mode:?}: {m:?} passed");
        }
    }
}

#[test]
fn a_flipped_generator_bit_fails_the_parity_answers() {
    let codes = [
        cyclic::FIRE,
        cyclic::TCH_FS,
        cyclic::EFR,
        cyclic::AMR,
        cyclic::SCH,
        cyclic::PDTCH,
    ];
    for i in 0..codes.len() {
        for bit in 0..codes[i].r {
            let mut c = codes;
            c[i].g ^= 1 << bit;
            assert!(
                !parity_known_answers(&c[0], &c[1], &c[2], &c[3], &c[4], &c[5]),
                "code {i} bit {bit}"
            );
        }
        let mut c = codes;
        c[i].ones = !c[i].ones;
        assert!(
            !parity_known_answers(&c[0], &c[1], &c[2], &c[3], &c[4], &c[5]),
            "code {i} remainder"
        );
    }
}

#[test]
fn a_mutated_interleaving_rule_fails_table_1() {
    let mutants: [&dyn Fn(usize) -> usize; 4] = [
        &|k| 2 * ((48 * k) % 57) + ((k % 8) / 4),
        &|k| 2 * ((49 * k) % 56) + ((k % 8) / 4),
        &|k| 2 * ((49 * k) % 57) + ((k % 4) / 2),
        &|k| 2 * ((49 * k) % 57) + 1 - ((k % 8) / 4),
    ];
    for (i, m) in mutants.iter().enumerate() {
        assert!(!table_1_holds(m), "mutant {i}");
    }
}
