// SPDX-License-Identifier: MPL-2.0

//! The Hugin+ model's rules (`ngfxe_part_rf::hugin`): the whole words, the synthesiser's divider against the band plans
//! of all four bands for receiving and transmitting, the gain of the AGC's settings, the power-down's word, the reset
//! input, the report and the section. The band plans are the standard's; the words are formed as RH-64 7.02's DSP code
//! forms them.

use ngfxe_emu_state::{load, save};
use ngfxe_part_rf::hugin::{
    self, COMPARISON_HZ, GAIN_ON, GAIN_UPPER, REG_GAIN, REG_MODE, REG_SYNTH, carrier_hz, divider, gain_db, reg_of,
    synth_word,
};
use ngfxe_part_rf::{Band, Hugin, Programs, RfDie, rx_hz, tx_hz};

/// The power-down's synthesiser word.
const OFF: u32 = 0x20_0004;

/// The AGC's 15 settings as their parts: bits 14–9, bits 5–3 and bits 8–6.
const SETTINGS: [(u32, u32, u32); 15] = [
    (12, 0b010, 0b001),
    (15, 0b010, 0b001),
    (18, 0b010, 0b001),
    (16, 0b100, 0b001),
    (19, 0b100, 0b001),
    (17, 0b011, 0b001),
    (20, 0b011, 0b001),
    (20, 0b011, 0b010),
    (20, 0b011, 0b011),
    (21, 0b101, 0b010),
    (21, 0b101, 0b011),
    (24, 0b101, 0b011),
    (23, 0b111, 0b011),
    (23, 0b111, 0b111),
    (26, 0b111, 0b111),
];

/// The gain word of `setting` for the upper or the lower bands.
fn gain_word(setting: usize, upper: bool) -> u32 {
    let (field, low, middle) = SETTINGS[setting];
    let band = if upper { GAIN_UPPER } else { 0 };
    0x80_0000 | GAIN_ON | band | (field << 9) | (middle << 6) | (low << 3) | u32::from(REG_GAIN)
}

/// No radio program: the Hugin+'s words say all its tune needs.
struct NoPrograms;

impl Programs for NoPrograms {
    fn rf_last(&self, _: bool, _: u8) -> Option<u16> {
        None
    }
    fn rf_writes(&self, _: bool, _: u8, _: u32) -> bool {
        false
    }
}

/// One direction of a band as the code tunes it: the divider of its channel 0, the step of a channel, its channels, and
/// the standard's frequency of each.
struct Row {
    receive: bool,
    upper: bool,
    base: u32,
    step: u32,
    channels: &'static [(u16, u16)],
    hz: fn(u16) -> u64,
    band: Option<Band>,
}

/// GSM 850's downlink (3GPP TS 45.005 §2): 869.2 MHz at ARFCN 128.
fn gsm850_hz(n: u16) -> u64 {
    869_200_000 + 200_000 * u64::from(n - 128)
}

/// The eight directions of the four bands. A base is the code's own, A and F read by [`divider`]'s rule.
const ROWS: [Row; 8] = [
    Row {
        receive: true,
        upper: false,
        base: 5 * 0x74E,
        step: 2,
        channels: &[(0, 124), (975, 1023)],
        hz: |n| rx_hz(Band::Gsm900, n).unwrap(),
        band: Some(Band::Gsm900),
    },
    Row {
        receive: true,
        upper: false,
        base: 5 * 0x697 + 1,
        step: 2,
        channels: &[(128, 251)],
        hz: gsm850_hz,
        band: None,
    },
    Row {
        receive: true,
        upper: true,
        base: 5 * 0x6A6 + 4,
        step: 1,
        channels: &[(512, 885)],
        hz: |n| rx_hz(Band::Dcs1800, n).unwrap(),
        band: Some(Band::Dcs1800),
    },
    Row {
        receive: true,
        upper: true,
        base: 5 * 0x723 + 4,
        step: 1,
        channels: &[(512, 810)],
        hz: |n| rx_hz(Band::Pcs1900, n).unwrap(),
        band: Some(Band::Pcs1900),
    },
    Row {
        receive: false,
        upper: false,
        base: 5 * 0x6F4,
        step: 2,
        channels: &[(0, 124), (975, 1023)],
        hz: |n| tx_hz(Band::Gsm900, n).unwrap(),
        band: Some(Band::Gsm900),
    },
    Row {
        receive: false,
        upper: false,
        base: 5 * 0x63D + 1,
        step: 2,
        channels: &[(128, 251)],
        hz: |n| gsm850_hz(n) - 45_000_000,
        band: None,
    },
    Row {
        receive: false,
        upper: true,
        base: 5 * 0x647 + 4,
        step: 1,
        channels: &[(512, 885)],
        hz: |n| tx_hz(Band::Dcs1800, n).unwrap(),
        band: Some(Band::Dcs1800),
    },
    Row {
        receive: false,
        upper: true,
        base: 5 * 0x6D3 + 4,
        step: 1,
        channels: &[(512, 810)],
        hz: |n| tx_hz(Band::Pcs1900, n).unwrap(),
        band: Some(Band::Pcs1900),
    },
];

/// The code's bases and steps name every channel's frequency in all four bands, receiving and transmitting, and the die
/// answers the band and the channel where the crate names the band.
#[test]
fn the_words_name_the_channels_of_all_four_bands() {
    for r in &ROWS {
        for n in r.channels.iter().flat_map(|&(a, b)| a..=b) {
            // E-GSM's channels from 975 count down from 1024
            let k = if n >= 945 { i32::from(n) - 1024 } else { i32::from(n) };
            let d = u32::try_from(r.base as i32 + r.step as i32 * k).unwrap();
            let word = synth_word(r.receive, r.upper, d);
            assert_eq!((reg_of(word), word >> 21), (REG_SYNTH, 0b100), "{word:06X}");
            assert_eq!(divider(word), d, "{word:06X}");
            assert_eq!(carrier_hz(word), Some((r.hz)(n)), "{:?} {n}: {word:06X}", r.band);
            let mut h = Hugin::new();
            h.word(word);
            let tuned = r.band.map(|b| (b, n));
            let (rx, tx) = if r.receive { (tuned, None) } else { (None, tuned) };
            assert_eq!((h.rx_tuned(), h.tx_tuned()), (rx, tx), "{word:06X}");
        }
    }
    assert_eq!(COMPARISON_HZ, 400_000);
}

/// Each setting's gain is the program's own level table's word less the 80 dB that a 0 dBm signal reads at a gain of
/// 0 dB: 54 dB at setting 0 in the lower bands and 55 in the upper, 6 dB a setting, 5 from setting 4 to 5. A word with
/// the receiver off is no gain word.
#[test]
fn the_settings_follow_the_programs_level_tables() {
    for upper in [false, true] {
        for k in 0..SETTINGS.len() {
            let table = 54 + i32::from(upper) + 6 * i32::try_from(k).unwrap() - i32::from(k >= 5);
            assert_eq!(gain_db(gain_word(k, upper)), table - 80, "setting {k}, upper {upper}");
        }
    }
    let mut h = Hugin::new();
    assert_eq!(h.gain(), None);
    h.word(gain_word(8, false));
    assert_eq!(h.gain(), Some(21));
    // the programs' idle words
    for idle in [0x80_0002, 0x88_0002] {
        h.word(idle);
        assert_eq!(h.gain(), Some(21));
    }
    assert_eq!(h.reg(REG_GAIN), Some(0x88_0002), "kept as written");
}

/// The power-down's word turns the synthesiser off: nothing is heard. A transmit word names its channel until a word
/// for receiving replaces it, past the power-down too.
#[test]
fn the_power_down_turns_the_synthesiser_off() {
    let mut h = Hugin::new();
    assert_eq!((h.synth_on(), h.rx_tuned(), h.tx_tuned()), (false, None, None));
    let hears = synth_word(true, false, 5 * 0x74E + 2 * 62);
    h.word(hears);
    assert_eq!((h.synth_on(), h.rx_tuned()), (true, Some((Band::Gsm900, 62))));
    h.word(OFF);
    assert_eq!((h.synth_on(), h.rx_tuned(), h.tx_tuned()), (false, None, None));
    h.word(synth_word(false, false, 5 * 0x6F4 + 2 * 62));
    assert_eq!((h.rx_tuned(), h.tx_tuned()), (None, Some((Band::Gsm900, 62))));
    h.word(OFF);
    assert_eq!(h.tx_tuned(), Some((Band::Gsm900, 62)));
    h.word(hears);
    assert_eq!((h.rx_tuned(), h.tx_tuned()), (Some((Band::Gsm900, 62)), None));
    assert_eq!(h.n_retunes, 3);
}

/// Held in reset the die keeps nothing and counts what it ignores.
#[test]
fn the_reset_holds_the_registers_clear() {
    let mut h = Hugin::new();
    h.word(synth_word(true, false, 9_474));
    h.word(gain_word(3, false));
    h.set_reset(true);
    assert_eq!((h.rx_tuned(), h.gain(), h.reg(REG_SYNTH)), (None, None, None));
    h.word(gain_word(3, false));
    assert_eq!((h.n_ignored, h.n_resets, h.words()), (1, 1, 2));
    h.set_reset(false);
    h.word(gain_word(3, false));
    assert_eq!(h.gain(), Some(-8));
}

/// The seam builds the model from its key, sends it whole words and scheduled ones, and reports and saves through it.
/// It takes no frame with an address field; the other dies take no whole word.
#[test]
fn the_seam_holds_a_hugin() {
    assert!(ngfxe_part_rf::MODEL_KEYS.contains(&hugin::MODEL_KEY));
    let mut d = RfDie::of(hugin::MODEL_KEY, 0).expect("a model for the key");
    assert_eq!((d.model_key(), d.section().name), ("hugin", "rf.hugin"));
    assert!(d.takes_words() && d.takes_scheduled());
    d.word(synth_word(true, false, 9_474));
    d.word(gain_word(8, false));
    d.word(0x84_0330);
    assert_eq!(
        (d.rx_tuned(&NoPrograms), d.gain_db()),
        (Some((Band::Gsm900, 62)), Some(21))
    );
    assert_eq!(d.transfer(0x10, 16, 0x4906), None);
    d.scheduled(0x10, 16, 0x4906);
    let h = d.hugin().unwrap();
    assert_eq!((h.words(), h.n_addressed, h.reg(REG_MODE)), (3, 1, Some(0x84_0330)));
    let mut r = String::new();
    d.report(&mut r).unwrap();
    assert!(
        r.starts_with("rf.hugin  the RF die: 3 word(s); 0 while in reset, 1 in another die's form; 0 reset(s)"),
        "{r}"
    );
    assert!(
        r.contains("the synthesiser on at 947400 kHz (1 retune(s)), receiving GSM900 ARFCN 62; the gain 21 dB"),
        "{r}"
    );
    for key in ngfxe_part_rf::MODEL_KEYS.iter().filter(|k| **k != hugin::MODEL_KEY) {
        let mut other = RfDie::of(key, 0).unwrap();
        let before = other.clone();
        other.word(synth_word(true, false, 9_474));
        assert!(
            !other.takes_words() && other == before && other.hugin().is_none(),
            "{key}"
        );
    }
    assert!(d.helgo().is_none() && d.hagar().is_none() && d.mjoelner().is_none());
}

/// The section saves every field and loads it back whole.
#[test]
fn the_section_round_trips() {
    let mut h = Hugin::new();
    h.word(synth_word(false, true, 8_900));
    h.word(gain_word(12, true));
    h.word(OFF);
    h.transfer();
    let bytes = save(hugin::SECTION.name, &mut h).unwrap();
    let mut back = Hugin::new();
    load(hugin::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back, h);
    assert_eq!(hugin::STATE_VERSION, 1);
}
