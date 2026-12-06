// SPDX-License-Identifier: MPL-2.0

//! Bursts through the seeded channel and back through the reference receiver, within its stated limits.

#[path = "support/air.rs"]
mod air;
#[path = "support/reference.rs"]
mod reference;

use ngfxe_gsm::burst::AccessSync;
use ngfxe_gsm::coding::{Soft, rach, sch, xcch};
use ngfxe_testkit::Rng;
use ngfxe_um::burst::{AirBurst, Kind, Slot};
use ngfxe_um::fixed::{self, Cplx};
use ngfxe_um::iq::Iq;
use ngfxe_um::modem::channel::{self, Channel, TwoPath};
use ngfxe_um::modem::demod;

/// The coded bits a receiver decided wrong.
fn coded_errors(kind: Kind, sent: &[u8; 148], got: &[u8; 148]) -> usize {
    kind.coded()
        .iter()
        .flat_map(|&(a, b)| a..b)
        .filter(|&k| sent[k] != got[k])
        .count()
}

#[test]
fn every_kind_round_trips_through_an_ideal_channel() {
    let mut rng = Rng::salted(0xD52_2001, 1);
    for osr in [1u8, 2, 4, 8] {
        let fmt = air::format(osr);
        for kind in air::kinds() {
            for _ in 0..2 {
                let b = air::random_burst(&mut rng, kind);
                let mut ch = Channel::new(rng.u64());
                let (iq, start, sent) = air::transmit(&mut ch, &b, &fmt, 8);
                let rx = demod::receive(&iq, &fmt, start, kind, 4).expect("a training span");
                assert_eq!(&rx.bits[..kind.len()], &sent[..kind.len()], "{kind:?} at osr {osr}");
                assert_eq!(rx.timing, 0, "{kind:?} at osr {osr}");
                assert!(
                    rx.snr_cdb >= 2000,
                    "{kind:?} at osr {osr}: a clean burst fits to {} cdB",
                    rx.snr_cdb
                );
            }
        }
    }
    assert!(demod::receive(&[Iq::default(); 64], &air::format(4), 0, Kind::FrequencyCorrection, 1).is_none());
}

#[test]
fn a_timing_offset_is_found_to_the_sample() {
    let mut rng = Rng::salted(0xD52_2002, 2);
    let fmt = air::format(4);
    // the SCH's extended training sequence, and the other kinds
    for kind in [
        Kind::Synchronization,
        Kind::Normal { tsc: 6 },
        Kind::Access { sync: AccessSync::Ts0 },
    ] {
        for offset in [-224, -112, -48, 0, 16, 80, 160, 224] {
            let mut b = air::random_burst(&mut rng, kind);
            b.timing = offset;
            let mut ch = Channel::new(rng.u64());
            let (iq, start, sent) = air::transmit(&mut ch, &b, &fmt, 8);
            let rx = demod::receive(&iq, &fmt, start, kind, 5).unwrap();
            assert_eq!(rx.timing, offset, "{kind:?}");
            assert_eq!(&rx.bits[..kind.len()], &sent[..kind.len()], "{kind:?} at {offset} τ");
        }
        // between samples (16 τ apart at osr 4): the nearest sample
        for offset in [5, -7, 101] {
            let mut b = air::random_burst(&mut rng, kind);
            b.timing = offset;
            let mut ch = Channel::new(rng.u64());
            let (iq, start, sent) = air::transmit(&mut ch, &b, &fmt, 8);
            let rx = demod::receive(&iq, &fmt, start, kind, 5).unwrap();
            assert!(
                (rx.timing - offset).abs() <= 8,
                "{kind:?}: {offset} τ found at {}",
                rx.timing
            );
            assert_eq!(&rx.bits[..kind.len()], &sent[..kind.len()]);
        }
    }
}

#[test]
fn frequency_offsets_of_a_few_hundred_hertz_and_a_second_path_are_equalised() {
    let mut rng = Rng::salted(0xD52_2003, 3);
    let fmt = air::format(4);
    for freq in [-300, -150, 90, 250] {
        let mut b = air::random_burst(&mut rng, Kind::Normal { tsc: 1 });
        b.freq = freq;
        let mut ch = Channel::new(rng.u64());
        let (iq, start, sent) = air::transmit(&mut ch, &b, &fmt, 8);
        let rx = demod::receive(&iq, &fmt, start, b.kind, 4).unwrap();
        assert_eq!(coded_errors(b.kind, &sent, &rx.bits), 0, "{freq} Hz");
    }
    // no frequency tracking: 1.5 kHz off, a burst loses bits
    let mut b = air::random_burst(&mut rng, Kind::Normal { tsc: 1 });
    b.freq = 1500;
    let mut ch = Channel::new(rng.u64());
    let (iq, start, sent) = air::transmit(&mut ch, &b, &fmt, 8);
    let rx = demod::receive(&iq, &fmt, start, b.kind, 4).unwrap();
    assert!(coded_errors(b.kind, &sent, &rx.bits) > 0, "1.5 kHz off decoded whole");
    for (delay, gain) in [
        (64, Cplx::new(13_000, 13_000)),
        (32, Cplx::new(-20_000, 5_000)),
        (96, Cplx::new(0, -16_000)),
        (192, Cplx::new(13_000, -13_000)),
    ] {
        let b = air::random_burst(&mut rng, Kind::Normal { tsc: 4 });
        let mut ch = Channel::new(rng.u64());
        ch.two_path = Some(TwoPath { delay, gain });
        let (iq, start, sent) = air::transmit(&mut ch, &b, &fmt, 8);
        let rx = demod::receive(&iq, &fmt, start, b.kind, 4).unwrap();
        assert_eq!(
            coded_errors(b.kind, &sent, &rx.bits),
            0,
            "a second path {delay} τ later"
        );
    }
}

/// The raw bit-error rate against Eb/N0 lies between two textbook curves \[S\]: below, the matched-filter bound of
/// antipodal signalling (coherent BPSK and MSK), Q(√(2·Eb/N0)), which no GMSK receiver beats; above, Murota and
/// Hirade's GMSK detector (IEEE Transactions on Communications, 1981), Q(√(2α·Eb/N0)) with α ≈ 0.68 for BT = 0.25, as
/// in Rappaport's *Wireless Communications* (BT = 0.3 and an MLSE do better). Each edge allows three standard
/// deviations of the count.
#[test]
fn the_raw_error_rate_lies_in_the_textbook_band() {
    let mut rng = Rng::salted(0xD52_2004, 4);
    let fmt = air::format(2);
    for cdb in [200, 400, 600] {
        let (mut errors, mut bits) = (0usize, 0usize);
        for n in 0..150u8 {
            let b = air::random_burst(&mut rng, Kind::Normal { tsc: n % 8 });
            let mut ch = Channel::new(rng.u64());
            ch.ebn0_cdb = Some(cdb);
            let (iq, start, sent) = air::transmit(&mut ch, &b, &fmt, 8);
            let rx = demod::receive(&iq, &fmt, start, b.kind, 4).unwrap();
            errors += coded_errors(b.kind, &sent, &rx.bits);
            bits += 116;
        }
        let ebn0 = fixed::pow10_cdb(cdb) as f64 / (1u64 << 32) as f64;
        let n = bits as f64;
        let lo = n * reference::q_function(reference::sqrt(2.0 * ebn0));
        let hi = n * reference::q_function(reference::sqrt(2.0 * 0.68 * ebn0));
        let e = errors as f64;
        assert!(
            e >= lo - 3.0 * reference::sqrt(lo),
            "{cdb} cdB: {errors} errors in {bits} bits, below the bound {lo:.0}"
        );
        assert!(
            e <= hi + 3.0 * reference::sqrt(hi),
            "{cdb} cdB: {errors} errors in {bits} bits, above {hi:.0}"
        );
    }
}

/// A noisy window minus a clean one of the same burst and seed (the same carrier phase) has variance
/// A²·osr/(2·Eb/N0) per component.
#[test]
fn the_noise_has_the_stated_variance() {
    let mut rng = Rng::salted(0xD52_2005, 5);
    for (osr, cdb) in [(4u8, 600), (2, 0), (8, 1000)] {
        let fmt = air::format(osr);
        let (mut sum, mut sum2, mut n) = (0.0f64, 0.0f64, 0.0f64);
        for _ in 0..20 {
            let b = air::random_burst(&mut rng, Kind::Normal { tsc: 0 });
            let seed = rng.u64();
            let mut clean = Channel::new(seed);
            let mut noisy = Channel::new(seed);
            noisy.ebn0_cdb = Some(cdb);
            let (a, _, _) = air::transmit(&mut clean, &b, &fmt, 8);
            let (z, _, _) = air::transmit(&mut noisy, &b, &fmt, 8);
            for (x, y) in a.iter().zip(&z) {
                for d in [f64::from(y.i) - f64::from(x.i), f64::from(y.q) - f64::from(x.q)] {
                    sum += d;
                    sum2 += d * d;
                    n += 1.0;
                }
            }
        }
        let ebn0 = fixed::pow10_cdb(cdb) as f64 / (1u64 << 32) as f64;
        let want = 8000.0 * 8000.0 * f64::from(osr) / (2.0 * ebn0);
        let var = sum2 / n - (sum / n) * (sum / n);
        assert!(
            (var / want - 1.0).abs() < 0.03,
            "osr {osr}, {cdb} cdB: variance {var:.0}, stated {want:.0}"
        );
        assert!(
            (sum / n).abs() < 4.0 * reference::sqrt(want / n) + 0.5,
            "the noise has no bias"
        );
    }
}

/// Raw bit errors injected at the middle of each RXQUAL class's test range (45.008 §8.2.4) land, over 600 bursts, in
/// that range (three standard deviations) and class, and a receiver on a clean carrier sees exactly them.
#[test]
fn injected_raw_errors_land_in_their_rxqual_class() {
    let mut rng = Rng::salted(0xD52_2006, 6);
    assert_eq!(channel::rxqual(1_999), 0);
    assert_eq!(channel::rxqual(2_000), 1);
    assert_eq!(channel::rxqual(12_800 * 10), 7);
    let fmt = air::format(1);
    for class in 0..8u8 {
        let mut ch = Channel::new(rng.u64());
        ch.flip = channel::rxqual_flip(class);
        let (mut flipped, mut bits) = (0usize, 0usize);
        for n in 0..600 {
            let b = air::random_burst(&mut rng, Kind::Normal { tsc: 7 });
            let (iq, start, sent) = air::transmit(&mut ch, &b, &fmt, 8);
            flipped += coded_errors(b.kind, &b.bits, &sent);
            bits += 116;
            assert_eq!(&sent[61..87], &b.bits[61..87], "the training sequence is never touched");
            if n < 25 {
                let rx = demod::receive(&iq, &fmt, start, b.kind, 4).unwrap();
                assert_eq!(
                    &rx.bits[..148],
                    &sent[..148],
                    "class {class}: the receiver sees the injected errors"
                );
            }
        }
        let ppm = (flipped * 1_000_000 / bits) as u32;
        let (lo, hi) = channel::RXQUAL_TEST_PPM[usize::from(class)];
        let p = f64::from(lo + hi) / 2e6;
        let slack = 3.0 * reference::sqrt(p * (1.0 - p) / bits as f64) * 1e6;
        assert!(
            f64::from(ppm) >= f64::from(lo) - slack && f64::from(ppm) <= f64::from(hi) + slack,
            "class {class}: {ppm} ppm"
        );
        assert_eq!(channel::rxqual(ppm), class, "{ppm} ppm");
    }
}

/// xCCH blocks through normal bursts at 5 dB (a raw error rate near 1 %), the SCH found at a timing offset and
/// decoded, and an access burst decoded to its RA and BSIC.
#[test]
fn coded_blocks_cross_the_air() {
    let mut rng = Rng::salted(0xD52_2007, 7);
    let fmt = air::format(4);
    let soft_bits = |kind: Kind, bits: &[u8; 148]| -> Vec<Soft> {
        kind.coded()
            .iter()
            .flat_map(|&(a, b)| a..b)
            .map(|k| Soft::from_bit(bits[k]))
            .collect()
    };
    let mut good = 0;
    for _ in 0..16 {
        let block: [u8; 23] = rng.bytes(23).try_into().unwrap();
        let mut e_rx = [[Soft::ERASED; 116]; 4];
        for (m, e) in xcch::encode(&block).iter().enumerate() {
            let mut b = AirBurst::normal(Slot::default(), e, 2);
            b.power_cdbm = -6000;
            let mut ch = Channel::new(rng.u64());
            ch.ebn0_cdb = Some(500);
            let (iq, start, _) = air::transmit(&mut ch, &b, &fmt, 8);
            let rx = demod::receive(&iq, &fmt, start, b.kind, 4).unwrap();
            e_rx[m].copy_from_slice(&soft_bits(b.kind, &rx.bits));
        }
        let d = xcch::decode(&e_rx);
        assert!(d.good().is_none_or(|b| b == block), "a wrong block taken");
        good += usize::from(d.is_good());
    }
    assert!(good >= 15, "{good} of 16 blocks decoded at 5 dB");

    let info = sch::SchInfo::at(0b101_011, 51 * 7_777 + 21).unwrap();
    let mut b = AirBurst::synchronization(Slot::default(), &sch::encode(&info));
    b.power_cdbm = -6000;
    b.timing = 144;
    let mut ch = Channel::new(rng.u64());
    ch.ebn0_cdb = Some(800);
    let (iq, start, _) = air::transmit(&mut ch, &b, &fmt, 8);
    let rx = demod::receive(&iq, &fmt, start, b.kind, 5).unwrap();
    assert_eq!(rx.timing, 144);
    let e: [Soft; 78] = soft_bits(b.kind, &rx.bits).try_into().unwrap();
    assert_eq!(sch::decode(&e).good(), Some(info));

    let mut b = AirBurst::access(Slot::default(), &rach::encode(0xA7, 0x2B), AccessSync::Ts0);
    b.power_cdbm = -6000;
    b.timing = -40;
    let mut ch = Channel::new(rng.u64());
    ch.ebn0_cdb = Some(800);
    let (iq, start, _) = air::transmit(&mut ch, &b, &fmt, 8);
    let rx = demod::receive(&iq, &fmt, start, b.kind, 5).unwrap();
    let e: [Soft; 36] = soft_bits(b.kind, &rx.bits).try_into().unwrap();
    assert_eq!(rach::decode(&e, 0x2B).good(), Some(0xA7));
}

/// A receiver expecting training sequence 5 on bursts sent with 3 fits them ten times worse than the right one. The
/// fit shows it: the decision-directed pass can still recover most data bits.
#[test]
fn a_receiver_expecting_another_training_sequence_fails() {
    let mut rng = Rng::salted(0xD52_2008, 8);
    let fmt = air::format(4);
    for _ in 0..4 {
        let b = air::random_burst(&mut rng, Kind::Normal { tsc: 3 });
        let mut ch = Channel::new(rng.u64());
        let (iq, start, sent) = air::transmit(&mut ch, &b, &fmt, 8);
        let right = demod::receive(&iq, &fmt, start, Kind::Normal { tsc: 3 }, 4).unwrap();
        assert_eq!(&right.bits[..148], &sent[..148]);
        assert!(right.snr_cdb >= 2000, "a clean burst fits to {} cdB", right.snr_cdb);
        let wrong = demod::receive(&iq, &fmt, start, Kind::Normal { tsc: 5 }, 4).unwrap();
        assert_ne!(&wrong.bits[..148], &sent[..148]);
        assert!(
            wrong.snr_cdb <= 1000,
            "a wrong training sequence fitted to {} cdB",
            wrong.snr_cdb
        );
    }
}
