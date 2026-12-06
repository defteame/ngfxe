// SPDX-License-Identifier: MPL-2.0

//! `rxlev` as the bursts' amplitude: the cell's level read back from a receive window's samples by `ngfxe_um::level`'s
//! relation, with the noise floor on. It reads as the configured RXLEV class where the cell is 9 dB or more above the
//! floor in the samples, and as the model's signal-plus-noise figure below that; another carrier reads the floor. LLE
//! mode checks what the DSP reports against the same relation.

#[path = "support/air.rs"]
mod air;

use ngfxe_bts::{AirConfig, Bts, Layout};
use ngfxe_emu_core::Effects;
use ngfxe_um::iq::{Iq, IqFormat};
use ngfxe_um::level::{self, rxlev};

use air::Toy;

/// The level a handset sampling at `osr`, AGC at `ref_dbm`, measures on TS0 of a cell at `dbm` (`arfcn_off` carriers
/// away) over two 51-multiframes; every C0 burst is at one power.
fn measured(dbm: i32, osr: u8, ref_dbm: i16, arfcn_off: u16) -> i32 {
    let l = Layout {
        rxlev_dbm: dbm,
        ..air::layout()
    };
    let mut toy = Toy::new(l, 1);
    let mut bts = Bts::new(&l, &AirConfig::default());
    let mut fx = Effects::default();
    let fmt = IqFormat {
        osr,
        bits: 16,
        ref_dbm,
        ref_amp: 8000,
    };
    let (start, n) = air::window(osr);
    let (mut sum, mut count) = (0u64, 0usize);
    for k in 0..102 {
        bts.advance(&mut toy, &mut fx, air::tick(&l, k));
        let mut iq = vec![Iq::default(); n];
        bts.receive(l.arfcn + arfcn_off, 0, &fmt, start, &mut iq);
        sum += level::energy(&iq);
        count += n;
    }
    level::cdbm_of_energy(&fmt, sum, count).unwrap()
}

#[test]
fn the_configured_rxlev_is_what_the_samples_say() {
    // at 2 samples a symbol the floor in the samples is −107 dBm: a cell 9.1 dB above it or more (−97.9 dBm) keeps
    // the noise's share under the half decibel the centring leaves [D]
    for dbm in [-97, -90, -80, -70, -62, -55, -49, -48, -40] {
        let got = measured(dbm, 2, dbm as i16, 0);
        assert_eq!(rxlev(got), rxlev(100 * dbm), "a cell at {dbm} dBm measures {got} cdBm");
        // the burst sits half a decibel up, the noise adds its share: never more than half a decibel in all
        assert!(got - 100 * dbm >= 48 && got - 100 * dbm < 100, "{dbm} dBm: {got} cdBm");
    }
    // near the floor a receiver that does not filter measures signal plus noise: a cell at −105 dBm (−104.5 on the
    // air) reads 10·log10(10^(−10.45) + 10^(−10.7)) = −102.56 dBm, RXLEV 8 where 6 is configured [D]
    let got = measured(-105, 2, -105, 0);
    assert!((got - -10_256).abs() <= 10, "a cell at −105 dBm measures {got} cdBm");
    assert_eq!(rxlev(got), 8);
    // another AGC setting reads the same (the relation knows the gain) while the samples fit the word; past it they
    // clip and the reading falls (keeping them in range is the AGC's job)
    let other = measured(-62, 2, -55, 0);
    assert_eq!(rxlev(other), rxlev(-6_200), "{other}");
    let clipped = measured(-62, 2, -80, 0);
    assert!(clipped < -6_200 - 300, "an AGC 18 dB too hot: {clipped}");
    // a carrier nobody transmits on: the floor, NOISE_DBM + 10·log10(2)
    let quiet = measured(-62, 2, -100, 1);
    assert!(
        (quiet - (100 * ngfxe_um::NOISE_DBM + 301)).abs() <= 15,
        "the floor: {quiet} cdBm"
    );
}
