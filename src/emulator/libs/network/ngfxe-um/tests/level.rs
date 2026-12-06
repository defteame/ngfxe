// SPDX-License-Identifier: MPL-2.0

//! The level model (`ngfxe_um::level`) against the modem: RXLEV's class edges (45.008 §8.1.4), a burst measuring its
//! sent power for any AGC reference and sample rate, the noise floor, and a burst near the floor.

#[path = "support/air.rs"]
mod air;

use ngfxe_testkit::Rng;
use ngfxe_um::NOISE_DBM;
use ngfxe_um::burst::Kind;
use ngfxe_um::fixed;
use ngfxe_um::iq::{Iq, IqFormat};
use ngfxe_um::level::{self, centre_cdbm, rxlev};
use ngfxe_um::modem::channel::Channel;

#[test]
fn rxlev_is_45_008s() {
    // below −110 dBm: 0; [−110, −109): 1; … [−49, −48): 62; −48 and up: 63
    for (cdbm, want) in [
        (-15_000, 0),
        (-11_001, 0),
        (-11_000, 1),
        (-10_901, 1),
        (-10_900, 2),
        (-6_200, 49),
        (-6_101, 49),
        (-6_100, 50),
        (-4_801, 62),
        (-4_800, 63),
        (0, 63),
    ] {
        assert_eq!(rxlev(cdbm), want, "{cdbm} cdBm");
    }
    for dbm in -130..=0 {
        let c = centre_cdbm(dbm);
        assert_eq!(
            rxlev(c),
            rxlev(100 * dbm),
            "{dbm} dBm: the centre is in the level's class"
        );
        // half a decibel to spare either way
        assert_eq!(rxlev(c - 49), rxlev(c + 49));
    }
}

/// Sample formats: an AGC that puts the signal near 8,000 LSB, and fixed gains.
fn formats(osr: u8, cdbm: i32) -> Vec<IqFormat> {
    let agc = IqFormat {
        osr,
        bits: 16,
        ref_dbm: (cdbm.div_euclid(100)) as i16,
        ref_amp: 8000,
    };
    let fixed = air::format(osr);
    let coarse = IqFormat {
        osr,
        bits: 12,
        ref_dbm: -70,
        ref_amp: 900,
    };
    let mut v = vec![agc];
    // a fixed gain while the signal stays between 250 LSB and the word's reach
    for f in [fixed, coarse] {
        let a = f.amplitude_cdbm(cdbm);
        if (250..(1 << (f.bits - 1)) - 1).contains(&a) {
            v.push(f);
        }
    }
    v
}

#[test]
fn a_bursts_samples_measure_the_power_it_was_sent_at() {
    let mut rng = Rng::salted(0xD53_1001, 1);
    for cdbm in [-11_050, -10_050, -9_550, -8_000, -7_050, -6_150, -5_450, -4_950, -4_000] {
        for osr in [1u8, 2, 4] {
            for fmt in formats(osr, cdbm) {
                let mut b = air::random_burst(&mut rng, Kind::Normal { tsc: 5 });
                b.power_cdbm = cdbm;
                let mut ch = Channel::new(rng.u64());
                let (iq, _, _) = air::transmit(&mut ch, &b, &fmt, 4);
                let got = level::window_cdbm(&fmt, &iq).unwrap();
                // the amplitude's rounding (at least 250 LSB) and the samples': 3 cdB
                assert!(
                    (got - cdbm).abs() <= 3,
                    "{cdbm} cdBm at osr {osr} in {fmt:?}: measured {got}"
                );
                assert_eq!(rxlev(got), rxlev(cdbm), "{cdbm} cdBm at osr {osr}: its class");
            }
        }
    }
    // no energy, no reading
    assert_eq!(level::window_cdbm(&air::format(4), &[Iq::default(); 16]), None);
}

/// The mean energy of `n` noise-floor samples.
fn floor(fmt: &IqFormat, n: usize, seed: u64) -> i32 {
    let mut ch = Channel::new(seed);
    let mut iq = vec![Iq::default(); n];
    ch.noise(fmt, 100 * NOISE_DBM, &mut iq);
    level::window_cdbm(fmt, &iq).unwrap()
}

#[test]
fn the_noise_floor_reads_what_the_model_says() {
    // over 20,000 samples the mean of |n|² deviates 0.7 % (0.03 dB); the bound is five of them, 15 cdB
    for osr in [1u8, 2, 4, 8] {
        for fmt in [
            air::format(osr),
            IqFormat {
                osr,
                bits: 16,
                ref_dbm: -100,
                ref_amp: 6000,
            },
        ] {
            let got = floor(&fmt, 20_000, 0xF100 + u64::from(osr));
            // 10·log10(osr) in cdB: 0, 301, 602, 903
            let want = 100 * NOISE_DBM + [0, 301, 602, 903][osr.trailing_zeros() as usize];
            assert!(
                (got - want).abs() <= 15,
                "osr {osr}, {fmt:?}: the floor measures {got} cdBm, the model {want}"
            );
        }
    }
}

#[test]
fn a_burst_near_the_floor_measures_signal_plus_noise() {
    // P = −95.5 dBm at 4 samples a symbol, the floor there −104 dBm (−110 + 10·log10 4):
    // 10·log10(10^(−9.55) + 4·10^(−11)) = −94.92 dBm [D]; 40 bursts average the noise to 0.02 dB
    let fmt = IqFormat {
        osr: 4,
        bits: 16,
        ref_dbm: -95,
        ref_amp: 8000,
    };
    let mut rng = Rng::salted(0xD53_1004, 4);
    let (mut sum, mut n) = (0u64, 0usize);
    for _ in 0..40 {
        let mut b = air::random_burst(&mut rng, Kind::Normal { tsc: 2 });
        b.power_cdbm = -9_550;
        let mut ch = Channel::new(rng.u64());
        ch.ebn0_cdb = Some(-9_550 - 100 * NOISE_DBM);
        let (iq, _, _) = air::transmit(&mut ch, &b, &fmt, 4);
        sum += level::energy(&iq);
        n += iq.len();
    }
    let got = level::cdbm_of_energy(&fmt, sum, n).unwrap();
    // the model's figure in fixed point: 10·log10(10^(−955/100) + 4·10^(−11)), relative to −110 dBm
    let s = u128::from(fixed::pow10_cdb(1_450)); // 14.5 dB above the floor, Q32
    let total = s + 4 * (1u128 << 32);
    let want = 100 * NOISE_DBM + (i128::from(fixed::ln(total as u64, 32)) * 1000 / (fixed::LN10_Q60 >> 28)) as i32;
    assert!((want - -9_492).abs() <= 1, "the model's own figure: {want}");
    assert!((got - want).abs() <= 8, "measured {got} cdBm, the model {want}");
    // at −61.5 dBm the floor adds 0.0005 dB
    let mut b = air::random_burst(&mut rng, Kind::Normal { tsc: 2 });
    b.power_cdbm = -6_150;
    let mut ch = Channel::new(rng.u64());
    ch.ebn0_cdb = Some(-6_150 - 100 * NOISE_DBM);
    let fmt = IqFormat { ref_dbm: -62, ..fmt };
    let (iq, _, _) = air::transmit(&mut ch, &b, &fmt, 4);
    let got = level::window_cdbm(&fmt, &iq).unwrap();
    assert!((got - -6_150).abs() <= 3, "{got}");
}
