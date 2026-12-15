// SPDX-License-Identifier: MPL-2.0

//! The Mjoelner model's rules (`ngfxe_part_rf::mjoelner`): the frame and its length, the synthesiser's divider against
//! the band plans for receiving and transmitting, the band field, the gain of the AGC's step words, the measurement's
//! answer, the reset input, the report and the section. Every value comes from the standards, the documents or the
//! model; none is the firmware's.

use ngfxe_emu_state::{load, save};
use ngfxe_part_rf::mjoelner::{
    self, BITS, COMPARISON_HZ, MEASUREMENT, REG_AFC, REG_GAIN, REG_MEASURE, REG_SYNTH, band_of, base_db, divider,
    front_db, gain_db, synth_transfer,
};
use ngfxe_part_rf::{Band, Mjoelner, RfDie, rx_hz, tx_hz};

/// A write of `data` to register `reg`.
fn write(m: &mut Mjoelner, reg: u8, data: u32) -> Option<u32> {
    m.transfer(reg << 1, BITS, data)
}

/// A read of register `reg`.
fn read(m: &mut Mjoelner, reg: u8) -> Option<u32> {
    m.transfer((reg << 1) | 1, BITS, 0)
}

/// The divider that puts the VCO on `hz` in `band` (the band's multiple, at 400 kHz).
fn n_for(band: Band, hz: u64) -> u32 {
    let vco = hz * band.vco_multiple();
    assert_eq!(vco % COMPARISON_HZ, 0, "{band:?} {hz}");
    (vco / COMPARISON_HZ) as u32
}

/// A band word for register 13 (bits 15–14) with the gain field `field` and bit 7 as `front_off`.
fn gain_word(band: Band, field: u16, front_off: bool) -> u16 {
    let b = match band {
        Band::Gsm900 => 1,
        Band::Dcs1800 => 2,
        Band::Pcs1900 => 3,
    };
    (b << 14) | (field << 8) | if front_off { 0x80 } else { 0 }
}

/// Every register is 16 bits; another length is counted, not refused.
#[test]
fn every_register_is_16_bits_and_another_length_is_counted() {
    let mut m = Mjoelner::new();
    for reg in 0..32u8 {
        assert_eq!(write(&mut m, reg, 0xFFFF_FFFF), None);
    }
    assert_eq!(m.n_width, 0);
    assert_eq!(m.reg(1), Some(0xFFFF), "16 bits kept");
    m.transfer(1 << 1, 22, 0x3F_FFFF);
    assert_eq!(m.n_width, 1);
    assert_eq!(m.transfers(), (33, 0));
}

/// Registers 8–11 carry the divider word's bits 17–16 in the address; the divider is 64 × (word >> 7) + (word & 0x7F),
/// so a word whose high count is one less and whose low count is 64 more names the same divider.
#[test]
fn the_divider_reads_both_packings_alike() {
    for n in [8_550u32, 9_026, 9_252, 9_350, 9_474, 9_598, 9_949, 40_000] {
        let (addr, data) = synth_transfer(n);
        assert_eq!(addr & !6, REG_SYNTH << 1, "registers 8-11, a write");
        let mut m = Mjoelner::new();
        assert_eq!(m.transfer(addr, BITS, data), None);
        assert_eq!(m.synth_n(), Some(n), "{n}");
        let word = ((n >> 6) << 7) | (n & 0x3F);
        let other = (((word >> 7) - 1) << 7) | ((word & 0x3F) + 64);
        assert_eq!((divider(word), divider(other)), (n, n), "{n}");
    }
    assert_eq!(
        synth_transfer(40_000).0 >> 1,
        REG_SYNTH + 1,
        "bits 17-16 in the address"
    );
}

/// The receive tune: every channel of the three bands, the VCO at four or two times its downlink at 400 kHz, the band
/// from register 13's bits 15–14; and the transmit tune on the uplink of the same channels.
#[test]
fn every_channel_tunes_for_receiving_and_for_transmitting() {
    for (band, chans) in [
        (Band::Gsm900, (0u16..=124).chain(975..=1023).collect::<Vec<_>>()),
        (Band::Dcs1800, (512..=885).collect()),
        (Band::Pcs1900, (512..=810).collect()),
    ] {
        for n in chans {
            let mut m = Mjoelner::new();
            write(&mut m, REG_GAIN, u32::from(gain_word(band, 8, false)));
            let (addr, data) = synth_transfer(n_for(band, rx_hz(band, n).unwrap()));
            m.transfer(addr, BITS, data);
            assert_eq!(m.rx_tuned(), Some((band, n)), "{band:?} {n} receiving");
            let (addr, data) = synth_transfer(n_for(band, tx_hz(band, n).unwrap()));
            m.transfer(addr, BITS, data);
            assert_eq!(m.tx_tuned(), Some((band, n)), "{band:?} {n} transmitting");
        }
    }
}

/// The scans' dividers: EGSM900 from 975 to 124 at 4 × the downlink runs N 9252–9598 in steps of 2 (from 9350 + 2n),
/// DCS1800 from 512 to 885 at 2 × runs N 9026–9399 in steps of 1 (from 8514 + n), PCS1900 from 9139 + n; the uplinks
/// from 8900 + 2n, 8039 + n and 8739 + n.
#[test]
fn the_band_plans_put_the_dividers_where_the_scans_do() {
    let rx = |band, n| n_for(band, rx_hz(band, n).unwrap());
    let tx = |band, n| n_for(band, tx_hz(band, n).unwrap());
    for n in 0..=124u16 {
        assert_eq!(rx(Band::Gsm900, n), 9350 + 2 * u32::from(n));
        assert_eq!(tx(Band::Gsm900, n), 8900 + 2 * u32::from(n));
    }
    for n in 975..=1023u16 {
        assert_eq!(rx(Band::Gsm900, n), 9350 - 2 * (1024 - u32::from(n)));
    }
    for n in 512..=885u16 {
        assert_eq!(rx(Band::Dcs1800, n), 8514 + u32::from(n));
        assert_eq!(tx(Band::Dcs1800, n), 8039 + u32::from(n));
    }
    for n in 512..=810u16 {
        assert_eq!(rx(Band::Pcs1900, n), 9139 + u32::from(n));
        assert_eq!(tx(Band::Pcs1900, n), 8739 + u32::from(n));
    }
}

/// A transmit window on a receive divider goes on that channel's uplink; on a transmit divider, on the uplink it names;
/// a divider off both names nothing.
#[test]
fn a_transmit_window_takes_the_transmit_divider_or_the_receiving_channel() {
    let mut m = Mjoelner::new();
    write(&mut m, REG_GAIN, u32::from(gain_word(Band::Gsm900, 8, false)));
    let tune = |m: &mut Mjoelner, hz: u64| {
        let (addr, data) = synth_transfer(n_for(Band::Gsm900, hz));
        m.transfer(addr, BITS, data);
    };
    tune(&mut m, rx_hz(Band::Gsm900, 62).unwrap());
    assert_eq!(
        (m.rx_tuned(), m.tx_tuned()),
        (Some((Band::Gsm900, 62)), Some((Band::Gsm900, 62)))
    );
    tune(&mut m, tx_hz(Band::Gsm900, 30).unwrap());
    assert_eq!((m.rx_tuned(), m.tx_tuned()), (None, Some((Band::Gsm900, 30))));
    // 960.0 MHz: past both of the band's runs
    tune(&mut m, 960_000_000);
    assert_eq!((m.rx_tuned(), m.tx_tuned()), (None, None));
}

/// Register 13's bits 15–14 name the band; a word with neither bit set names none and is no gain word.
#[test]
fn register_13_names_the_band_and_a_word_with_none_is_no_gain() {
    assert_eq!(band_of(0x4000), Some(Band::Gsm900));
    assert_eq!(band_of(0x8000), Some(Band::Dcs1800));
    assert_eq!(band_of(0xC000), Some(Band::Pcs1900));
    assert_eq!(band_of(0x0888), None);
    let mut m = Mjoelner::new();
    assert_eq!((m.band(), m.gain()), (None, None));
    write(&mut m, REG_GAIN, u32::from(gain_word(Band::Dcs1800, 15, false)));
    assert_eq!(m.band(), Some(Band::Dcs1800));
    let g = m.gain();
    write(&mut m, REG_GAIN, 0x0888);
    assert_eq!(
        (m.band(), m.gain()),
        (Some(Band::Dcs1800), g),
        "a power-down word keeps the gain"
    );
    assert_eq!(m.reg(REG_GAIN), Some(0x0888), "but is kept as written");
}

/// The AGC's 15 step words (bit 7 with the field at 6 to 10, then the field at 6 to 15) rise 6 dB a step, but where
/// bit 7 clears and the field falls by 4: there by the front end's step less 24 dB; and they span −12 to 42 dB of
/// baseband gain over the front end, at the band's level.
#[test]
fn the_agc_steps_rise_6_db_and_the_front_end_at_step_5() {
    for band in [Band::Gsm900, Band::Dcs1800, Band::Pcs1900] {
        let steps: Vec<u16> = (6..=10)
            .map(|f| gain_word(band, f, true))
            .chain((6..=15).map(|f| gain_word(band, f, false)))
            .collect();
        assert_eq!(steps.len(), 15);
        let db: Vec<i32> = steps.iter().map(|w| gain_db(band, *w)).collect();
        for s in 1..15 {
            let rise = if s == 5 { front_db(band) - 24 } else { 6 };
            assert_eq!(db[s] - db[s - 1], rise, "{band:?} step {s}");
        }
        let base = base_db(band);
        assert_eq!((db[0], db[4]), (base - 12, base + 12), "{band:?}");
        assert_eq!(
            (db[5], db[14]),
            (base + front_db(band) - 12, base + front_db(band) + 42),
            "{band:?}"
        );
    }
    // the front end's step and the band's level from a unit's calibration (3100.PM's area 1), to the dB
    assert_eq!([Band::Gsm900, Band::Dcs1800, Band::Pcs1900].map(front_db), [36, 35, 32]);
    assert_eq!([Band::Gsm900, Band::Dcs1800, Band::Pcs1900].map(base_db), [-7, -10, -8]);
}

/// Register 17 answers the measurement; another register what was last written; the AFC is kept.
#[test]
fn register_17_answers_the_measurement_and_the_rest_read_back() {
    let mut m = Mjoelner::new();
    write(&mut m, REG_MEASURE, 0x70);
    write(&mut m, 14, 0);
    assert_eq!(read(&mut m, REG_MEASURE), Some(MEASUREMENT));
    assert_eq!(MEASUREMENT >> 8, 128, "the code's reference");
    write(&mut m, REG_AFC, 0x0C3F);
    assert_eq!(read(&mut m, REG_AFC), Some(0x0C3F));
    assert_eq!(m.transfers(), (3, 2));
}

/// The reset input held clears every register and ignores transfers, counting them; released, the die answers again.
#[test]
fn the_reset_input_clears_and_holds_the_die() {
    let mut m = Mjoelner::new();
    let (addr, data) = synth_transfer(9474);
    m.transfer(addr, BITS, data);
    write(&mut m, REG_GAIN, u32::from(gain_word(Band::Gsm900, 8, false)));
    assert_eq!(m.rx_tuned(), Some((Band::Gsm900, 62)));
    m.set_reset(true);
    assert_eq!((m.synth_n(), m.band(), m.rx_tuned()), (None, None, None));
    assert_eq!(read(&mut m, REG_MEASURE), Some(0), "held: no answer");
    assert_eq!(write(&mut m, 1, 0x40), None);
    assert_eq!((m.n_ignored, m.n_resets, m.reg(1)), (2, 1, None));
    m.set_reset(false);
    assert_eq!(read(&mut m, REG_MEASURE), Some(MEASUREMENT));
}

/// The seam builds the model from its key, sends it frames, scheduled ones too, and reports and saves through it.
#[test]
fn the_seam_holds_a_mjoelner() {
    assert!(ngfxe_part_rf::MODEL_KEYS.contains(&mjoelner::MODEL_KEY));
    let mut d = RfDie::of(mjoelner::MODEL_KEY, 0).expect("a model for the key");
    assert_eq!(d.model_key(), "mjoelner");
    assert_eq!(d.section().name, "rf.mjoelner");
    d.transfer(REG_GAIN << 1, BITS, u32::from(gain_word(Band::Gsm900, 8, false)));
    let (addr, data) = synth_transfer(9474);
    d.transfer(addr, BITS, data);
    struct NoPrograms;
    impl ngfxe_part_rf::Programs for NoPrograms {
        fn rf_last(&self, _: bool, _: u8) -> Option<u16> {
            None
        }
        fn rf_writes(&self, _: bool, _: u8, _: u32) -> bool {
            false
        }
    }
    assert_eq!(d.rx_tuned(&NoPrograms), Some((Band::Gsm900, 62)));
    assert_eq!(
        d.tx_tuned(&NoPrograms),
        Some((Band::Gsm900, 62)),
        "the receiving channel's uplink"
    );
    // the front end on at the field's 0 dB, at EGSM900's level: 36 - 7 dB
    assert_eq!(d.gain_db(), Some(29));
    let mut r = String::new();
    d.report(&mut r).unwrap();
    assert!(
        r.starts_with("rf.mjoelner the RF die: 2 write(s) (0 scheduled), 0 read(s)"),
        "{r}"
    );
    assert!(r.contains("receiving GSM900 ARFCN 62"), "{r}");
    // a scheduled frame: the transmit divider of ARFCN 62, taken as a write and counted apart; a Helgo takes none
    assert!(d.takes_scheduled());
    let (addr, data) = synth_transfer(9024);
    d.scheduled(addr, BITS, data);
    assert_eq!(
        (d.rx_tuned(&NoPrograms), d.tx_tuned(&NoPrograms)),
        (None, Some((Band::Gsm900, 62)))
    );
    let m = d.mjoelner().unwrap();
    assert_eq!((m.n_scheduled, m.transfers()), (1, (3, 0)));
    let mut r = String::new();
    d.report(&mut r).unwrap();
    assert!(
        r.starts_with("rf.mjoelner the RF die: 3 write(s) (1 scheduled), 0 read(s); 0 while in reset, "),
        "{r}"
    );
    assert!(
        r.contains("0 while in reset, 0 of another length; 0 reset(s); the synthesiser N 9024"),
        "{r}"
    );
    let mut h = RfDie::of(ngfxe_part_rf::helgo::MODEL_KEY, 10).unwrap();
    assert!(!h.takes_scheduled());
    h.scheduled(addr, BITS, data);
    assert_eq!(
        h.helgo().unwrap().transfers(),
        (0, 0),
        "a Helgo takes no scheduled frame"
    );
    assert!(RfDie::of("hagar", 0).is_none());
}

/// The section saves every field and loads it back whole.
#[test]
fn the_section_round_trips() {
    let mut m = Mjoelner::new();
    let (addr, data) = synth_transfer(9214);
    m.transfer(addr, BITS, data);
    write(&mut m, REG_GAIN, u32::from(gain_word(Band::Dcs1800, 12, false)));
    read(&mut m, REG_MEASURE);
    m.transfer(0x02, 8, 1);
    let bytes = save(mjoelner::SECTION.name, &mut m).unwrap();
    let mut back = Mjoelner::new();
    load(mjoelner::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back, m);
    assert_eq!(mjoelner::STATE_VERSION, 1);
}
