// SPDX-License-Identifier: MPL-2.0

//! PM record 1's three made receive subs (`ngfxe-products-upp`'s `shared::tuning`, for a die laid without a product
//! file) held to the model of the RF die on the pairing's board. That crate restates each model's AGC step gains
//! (`ngfxe_part_rf::helgo::gain_db` and `lna_db`, `ngfxe_part_rf::mjoelner::gain_db`) and the level read at
//! `lle::air::CAL_DBM` but cannot see the models. A change to the RF gains or the calibration fails here until the
//! tuning is made again and its level measured again.

use ngfxe_catalogue::{CATALOGUE, FirmwareIdentity, resolve};
use ngfxe_desc::MadePayload;
use ngfxe_node_upp::board::board_facts;
use ngfxe_node_upp::lle::air::CAL_DBM;
use ngfxe_part_rf::{Band, helgo, mjoelner};

/// Helgo's AGC per-step gain words in the RX FSM's layout, from step 0 (`helgo::gain_db`'s docs): bit 9 (−12 dB) with
/// the baseband codes 0 and 1; codes 0–2; the LNA, bit 9 and codes 0 and 1; the LNA and codes 0–7.
const HELGO_STEP_WORDS: [u16; 15] = [
    0x0200, 0x0201, 0x0000, 0x0001, 0x0002, 0x8200, 0x8201, 0x8000, 0x8001, 0x8002, 0x8003, 0x8004, 0x8005, 0x8006,
    0x8007,
];

/// The Mjoelner's AGC word at step `s` in `band`: the front end off (bit 7) with the gain field at 6 to 10 (steps
/// 0–4), then on with it at 6 to 15 (`mjoelner::gain_db`'s docs); the band in bits 15–14.
fn mjoelner_step_word(band: Band, s: usize) -> u16 {
    let code: u16 = match band {
        Band::Gsm900 => 1,
        Band::Dcs1800 => 2,
        Band::Pcs1900 => 3,
    };
    let (field, off) = if s < 5 { (6 + s as u16, 0x80) } else { (1 + s as u16, 0) };
    (code << 14) | (field << 8) | off
}

/// The level each model's tuning was measured at: the DSP's reading of 0 dBm through a 0 dB chain, in 1/64 dB
/// (`shared::tuning::LEVEL`, `shared::tuning::mjoelner::LEVEL`), with the calibration at [`MEASURED_AT`].
const MEASURED: [(&str, i32); 2] = [(helgo::MODEL_KEY, 5036), (mjoelner::MODEL_KEY, 5112)];
/// The calibration both levels were measured at, dBm.
const MEASURED_AT: i32 = -57;

/// The band of a receive sub of PM record 1: 0 EGSM900, 4 DCS1800, 8 PCS1900.
fn band_of(sub: u16) -> Option<Band> {
    match sub {
        0 => Some(Band::Gsm900),
        4 => Some(Band::Dcs1800),
        8 => Some(Band::Pcs1900),
        _ => None,
    }
}

/// The model key of the RF die the board `id` fits, as the node reads it.
fn rf_model(id: &str) -> &'static str {
    let r = resolve(&FirmwareIdentity::default(), Some(id)).expect("a registered board");
    let bf = board_facts(r.board, r.node, r.silicon, r.companion).expect("the board's facts");
    let rf = bf.rf.ok().flatten();
    rf.unwrap_or_else(|| panic!("{id}: no RF die")).model
}

/// In each band of every made receive tuning, by the model of the RF die on the pairing's boards: each step's word is
/// the level plus the model's gain at 64 a decibel, the level word 2's less the model's gain at step 2 (0 dB on Helgo,
/// the band's level on the Mjoelner), and that level is the model's measured one, 64 lower for each decibel the
/// calibration has risen since. On Helgo, words 7 and 2 differ by the LNA step (both at baseband code 0, the LNA on only
/// at step 7).
#[test]
fn the_made_receive_tuning_is_the_model_s() {
    let mut checked = Vec::new();
    for (product, pairing) in CATALOGUE.pairings() {
        let Some(made) = pairing.package.and_then(|rule| rule.made.value()) else {
            continue;
        };
        // no receive tuning is made for this phone (the 8310 keeps its DSP's own)
        if made.iter().all(|r| r.id != 1) {
            continue;
        }
        let mut models: Vec<&str> = pairing.boards.iter().map(|b| rf_model(b.id)).collect();
        models.dedup();
        let [model] = models[..] else {
            panic!("{}: one made tuning for the dies {models:?}", product.designator)
        };
        let measured = MEASURED
            .iter()
            .find(|(key, _)| *key == model)
            .unwrap_or_else(|| panic!("{}: no measured level for the model {model}", product.designator))
            .1;
        for r in made.iter().filter(|r| r.id == 1) {
            let Some(band) = band_of(r.sub) else {
                continue;
            };
            let what = format!("{} record 1 sub {} ({model})", product.designator, r.sub);
            let MadePayload::Words(w) = r.payload else {
                panic!("{what}: a receive tuning is words")
            };
            assert!(w.len() >= 15, "{what}: the gain table");
            let gain_at = |s: usize| {
                if model == mjoelner::MODEL_KEY {
                    let step = mjoelner_step_word(band, s);
                    assert_eq!(
                        mjoelner::band_of(u32::from(step)),
                        Some(band),
                        "{what}: step {s}'s band"
                    );
                    mjoelner::gain_db(band, step)
                } else {
                    helgo::gain_db(band, HELGO_STEP_WORDS[s])
                }
            };
            let level = i32::from(w[2]) - 64 * gain_at(2);
            for (s, word) in w.iter().take(15).enumerate() {
                assert_eq!(i32::from(*word), 64 * gain_at(s) + level, "{what}: step {s}");
            }
            if model == helgo::MODEL_KEY {
                assert_eq!(
                    i32::from(w[7]) - level,
                    64 * helgo::lna_db(band),
                    "{what}: the LNA's step"
                );
            }
            assert_eq!(
                level,
                measured - 64 * (i32::from(CAL_DBM) - MEASURED_AT),
                "{what}: the level, measured at CAL_DBM {MEASURED_AT}: CAL_DBM is {CAL_DBM}"
            );
            checked.push((product.designator, r.sub));
        }
    }
    for board in ["rh20-0901", "rh19-2701"] {
        let product = CATALOGUE.product_of(board).expect("registered");
        for sub in [0, 4, 8] {
            assert!(checked.contains(&(product.designator, sub)), "{checked:?}");
        }
    }
}
