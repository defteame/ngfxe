// SPDX-License-Identifier: MPL-2.0

//! PM record 1's three made receive subs (`ngfxe-products-upp`'s `shared::tuning`, for a die laid without a product
//! file) held to this node's receive path. That crate restates the AGC step gains (`ngfxe_part_rf::helgo::gain_db`),
//! the LNA step (`helgo::Band::lna_db`) and the level read at `lle::air::CAL_DBM` but cannot see the model. A change to
//! the RF gains or the calibration fails here until the tuning is made again and `LEVEL` measured again.

use ngfxe_catalogue::CATALOGUE;
use ngfxe_desc::MadePayload;
use ngfxe_node_upp::lle::air::CAL_DBM;
use ngfxe_part_rf::helgo::{Band, gain_db};

/// The AGC's per-step gain words in the RX FSM's layout, from step 0 (`helgo::gain_db`'s docs): bit 9 (−12 dB) with
/// the baseband codes 0 and 1; codes 0–2; the LNA, bit 9 and codes 0 and 1; the LNA and codes 0–7.
const STEP_WORDS: [u16; 15] = [
    0x0200, 0x0201, 0x0000, 0x0001, 0x0002, 0x8200, 0x8201, 0x8000, 0x8001, 0x8002, 0x8003, 0x8004, 0x8005, 0x8006,
    0x8007,
];

/// The level the tuning was measured at: the DSP's reading of 0 dBm through a 0 dB chain, in 1/64 dB
/// (`shared::tuning::LEVEL`), with the calibration at −57 dBm.
const MEASURED: (i32, i32) = (5036, -57);

/// The band of a receive sub of PM record 1: 0 EGSM900, 4 DCS1800, 8 PCS1900.
fn band_of(sub: u16) -> Option<Band> {
    match sub {
        0 => Some(Band::Gsm900),
        4 => Some(Band::Dcs1800),
        8 => Some(Band::Pcs1900),
        _ => None,
    }
}

/// In each band of every made receive tuning: words 7 and 2 differ by the LNA step (both at baseband code 0, the LNA
/// on only at step 7); each step's word is word 2's level plus the model's gain at 64 a decibel; and that level is the
/// measured one, 64 lower for each decibel the calibration has risen since.
#[test]
fn the_made_receive_tuning_is_the_model_s() {
    let mut checked = Vec::new();
    for (product, pairing) in CATALOGUE.pairings() {
        let Some(made) = pairing.package.and_then(|rule| rule.made.value()) else {
            continue;
        };
        for r in made.iter().filter(|r| r.id == 1) {
            let Some(band) = band_of(r.sub) else {
                continue;
            };
            let what = format!("{} record 1 sub {}", product.designator, r.sub);
            let MadePayload::Words(w) = r.payload else {
                panic!("{what}: a receive tuning is words")
            };
            assert!(w.len() >= STEP_WORDS.len(), "{what}: the gain table");
            let level = i32::from(w[2]);
            assert_eq!(i32::from(w[7]) - level, 64 * band.lna_db(), "{what}: the LNA's step");
            for (s, word) in STEP_WORDS.iter().enumerate() {
                assert_eq!(i32::from(w[s]), 64 * gain_db(band, *word) + level, "{what}: step {s}");
            }
            assert_eq!(
                level,
                MEASURED.0 - 64 * (i32::from(CAL_DBM) - MEASURED.1),
                "{what}: the level, measured at CAL_DBM {}: CAL_DBM is {CAL_DBM}",
                MEASURED.1
            );
            checked.push((product.designator, r.sub));
        }
    }
    let rh20 = CATALOGUE.product_of("rh20-0901").expect("registered");
    for sub in [0, 4, 8] {
        assert!(checked.contains(&(rh20.designator, sub)), "{checked:?}");
    }
}
