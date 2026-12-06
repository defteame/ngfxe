// SPDX-License-Identifier: MPL-2.0

//! The receiver's starting tuning that the DSP's own code asks for at start, made by the factory for a die laid
//! without a product file, so the die works as if one were given.
//!
//! What the code asks for \[C\]: soon after release the DSP asks the MCU's permanent-memory server (resource `0x23`:
//! `23/04`, answered by `23/05`) for 18 fixed-length sub-indices of PM record 1 (category 0, kept by a reflash, quota
//! 1,378 bytes, 30 sub-indices in the image's record directory); the MCU answers each from the record, or "not there".
//! Subs 0, 4 and 8 decide whether the receiver locks: the receive tuning of EGSM900, DCS1800 and PCS1900, read into the
//! AGC's three tables (04.08 `0x4C17`, `0x4C26`, `0x4C35`; 06.34 two words on). Each begins with the AGC's gain table
//! (15 words: the receive chain's gain at each AGC step, on the DSP's power-reading scale, 64 to a decibel), then 9
//! words of the band filter's compensation; sub 0 goes on with 31 words the DSP reads and discards, then the AFC's
//! start value (written to the UEM's AFC DAC over DBUS) and its slope. The DSP measures a window's power, subtracts the
//! table's word for the step it measured at to read the level in 1/64 dBm, and picks the next step from the table
//! (`0x01D1AF`). Without the record the DSP zeroes the three tables at start (`0x84BC05`); with a table of zeros its
//! AGC jumps between its lowest and highest step and the receiver never locks (the bare 6220 under `--dsp lle`). It
//! tolerates the other 15 subs absent (the corpus's product file holds 11 of the 18).
//!
//! What is made is the emulated board's calibration as a production line would measure it (the RF generator at a known
//! level, the DSP's reading at each step); nothing is taken from a phone's file:
//!
//! | Words | What | Made as | Basis |
//! |---|---|---|---|
//! | 0–14 | the gain at AGC step *s* | 64 × ([`STEP_DB`] at the step, plus the band's LNA from step 5) + [`LEVEL`] | \[C\] the DSP's per-step gain words (its initialised data at `0x701E`, the same in 04.08 and 06.34) as the model decodes them (`ngfxe_part_rf::helgo::gain_db`: the LNA, the −12 dB pad, 6 dB a baseband code — `survey:dsp`); the LNA the model's (`Band::lna_db`: EGSM900 25 dB, the upper bands 30, typical in the service manual, `survey:boards`) \[R\]; [`LEVEL`] measured on the emulated board \[C:run\] |
//! | 15–23 | the band filter's compensation at 9 channels | 0 | \[D\] the model's receive path has one gain across the band (`ngfxe_node_upp::lle::air`): flat, nothing to compensate; the DSP adds the word (`0x842DB3`), so 0 is none |
//! | 24–54 (sub 0) | read and discarded by the DSP's code (04.08 and 06.34) | 0 | \[C\] the handler reads them into its frame and drops them |
//! | 55 (sub 0) | the AFC's start value | [`AFC_VALUE`] | \[R\] the RH-20 service manual's typical for the EGSM900 RX calibration (`survey:boards`); the model's oscillator is exact and its AFC DAC has no analogue effect (`ngfxe_pmic_uem::dbus`), so no value moves what the emulator measures \[C:run: 0 registers too\] |
//! | 56 (sub 0) | the AFC's slope | [`AFC_SLOPE`] | \[R\] the same table's typical; as the start value, no effect on the emulated board \[C:run\] |
//!
//! Subs 4 and 8 are the lengths the DSP asks (55 words); it reads their first 24. Each 6220 build laid from its
//! installer with these three records alone registers on the cell under `--dsp lle` and meets the network scenarios'
//! goldens, as the reference die does (`tests/tests/factory.rs`, `built_bare`).
//!
//! This crate cannot see the model these constants follow, so `ngfxe-node-upp`'s `tests/rx_tuning.rs` reads the
//! records through the catalogue and holds every word to `helgo::gain_db`, `Band::lna_db` and `lle::air::CAL_DBM`: a
//! change to the RF die's gains or the receive path's calibration fails there until the tables are made again.

use ngfxe_desc::{MadePayload, MadeRecord};

/// The AGC's steps.
pub const STEPS: usize = 15;

/// Each AGC step's gain without the LNA, dB: the −12 dB pad with baseband codes 0–1 (steps 0–1), codes 0–2 (2–4), the
/// pad and the LNA with codes 0–1 (5–6), the LNA with codes 0–7 (7–14); the DSP's per-step words as the model decodes
/// them (`ngfxe_part_rf::helgo::gain_db`) \[C\].
pub const STEP_DB: [i16; STEPS] = [-12, -6, 0, 6, 12, -12, -6, 0, 6, 12, 18, 24, 30, 36, 42];

/// The first step whose word turns the LNA on \[C\].
pub const LNA_FROM: usize = 5;

/// The LNA's gain in EGSM900, dB: the model's (`ngfxe_part_rf::helgo::Band::lna_db`; the service manual's typical)
/// \[R\].
pub const LNA_GSM900_DB: i16 = 25;

/// The LNA's gain in DCS1800 and PCS1900, dB: the model's (the service manual's typical) \[R\].
pub const LNA_UPPER_DB: i16 = 30;

/// The DSP's power reading, 1/64 dB, of a 0 dBm signal at a chain gain of 0 dB on the emulated board, as an RX
/// calibration measures it \[C:run\]: the reading less 64 × (cell level + step gain), with the virtual cell at −62 dBm
/// and AGC step 7; the mean of EGSM900 (ARFCN 62) 5,028 and DCS1800 (ARFCN 700) 5,044. It follows the receive path's
/// calibration (`ngfxe_node_upp::lle::air::CAL_DBM`, −57 when measured): a dB more there is 64 less here
/// (`ngfxe-node-upp`'s `tests/rx_tuning.rs`).
pub const LEVEL: i16 = 5036;

/// The AFC DAC's start value for the EGSM900 RX calibration (limits −350 to 350) \[C:fw: the RH-20 RX calibration's
/// typical\].
pub const AFC_VALUE: u16 = 130;

/// The AFC's slope (limits 90 to 165) \[C:fw: the RH-20 RX calibration's typical\].
pub const AFC_SLOPE: u16 = 140;

/// A band's receive tuning of `N` words: the gain table for an LNA of `lna_db`, then zeros, but for sub 0's two AFC
/// words at the end when `afc` is set.
const fn rx<const N: usize>(lna_db: i16, afc: bool) -> [u16; N] {
    let mut w = [0u16; N];
    let mut s = 0;
    while s < STEPS {
        let lna = if s >= LNA_FROM { lna_db } else { 0 };
        w[s] = (64 * (STEP_DB[s] + lna) + LEVEL) as u16;
        s += 1;
    }
    if afc {
        w[N - 2] = AFC_VALUE;
        w[N - 1] = AFC_SLOPE;
    }
    w
}

/// Sub 0: EGSM900, 57 words (the length the DSP asks for).
pub static RX_GSM900: [u16; 57] = rx::<57>(LNA_GSM900_DB, true);
/// Sub 4: DCS1800, 55 words.
pub static RX_DCS1800: [u16; 55] = rx::<55>(LNA_UPPER_DB, false);
/// Sub 8: PCS1900, 55 words (the third table, the band word's bit 2: PCS1900 by elimination on a tri-band phone)
/// \[D\].
pub static RX_PCS1900: [u16; 55] = rx::<55>(LNA_UPPER_DB, false);

/// PM record 1's three receive subs.
pub static RX_TUNING: [MadeRecord; 3] = [
    MadeRecord {
        id: 1,
        sub: 0,
        payload: MadePayload::Words(&RX_GSM900),
    },
    MadeRecord {
        id: 1,
        sub: 4,
        payload: MadePayload::Words(&RX_DCS1800),
    },
    MadeRecord {
        id: 1,
        sub: 8,
        payload: MadePayload::Words(&RX_PCS1900),
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    /// The gain table rises with the step (the AGC's search needs it), by 6 dB a code, and the LNA's step where it
    /// turns on; the filter words and sub 0's discarded words are zero; the AFC words where sub 0 has them.
    #[test]
    fn tables_are_the_law() {
        for (words, lna) in [
            (&RX_GSM900[..], LNA_GSM900_DB),
            (&RX_DCS1800[..], LNA_UPPER_DB),
            (&RX_PCS1900[..], LNA_UPPER_DB),
        ] {
            for s in 0..STEPS {
                let db = STEP_DB[s] + if s >= LNA_FROM { lna } else { 0 };
                assert_eq!(i32::from(words[s]), 64 * i32::from(db) + i32::from(LEVEL), "step {s}");
            }
            for s in 1..STEPS {
                assert!(words[s] > words[s - 1], "the table rises at step {s}");
            }
            assert!(words[STEPS..words.len() - 2].iter().all(|w| *w == 0));
        }
        assert_eq!(RX_GSM900[55..], [AFC_VALUE, AFC_SLOPE]);
        assert_eq!(RX_DCS1800[53..], [0, 0]);
        assert_eq!(
            RX_TUNING.map(|r| (r.id, r.sub, r.len())),
            [(1, 0, 114), (1, 4, 110), (1, 8, 110)]
        );
    }
}
