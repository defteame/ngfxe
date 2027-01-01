// SPDX-License-Identifier: MPL-2.0

//! HAGAR's PLL raster, reset and serialised RF state.

use ngfxe_emu_state::{load, save};
use ngfxe_part_rf::{
    Band,
    hagar::{Hagar, IDENTITY, REG_IDENTITY, SECTION, gain_db},
};

fn write(h: &mut Hagar, reg: u8, data: u32) {
    assert_eq!(h.transfer(reg << 1, 16, data), None);
}

#[test]
fn gain_increases_at_each_setting_in_both_bands() {
    let words = [0x0225, 0x0025, 0x004D, 0x8225, 0x8025, 0x804D, 0x80D9, 0x8119, 0x8019];
    for (band, expected) in [
        (Band::Gsm900, [-10, 0, 10, 15, 25, 35, 45, 55, 65]),
        // the DSP's own DCS1800 table: the LNA's step is 25 dB there too
        (Band::Dcs1800, [-10, 0, 10, 15, 25, 35, 45, 55, 65]),
    ] {
        assert_eq!(words.map(|w| gain_db(band, w)), expected.map(Some));
        assert_eq!(words.map(|w| gain_db(band, w & !1)), expected.map(Some));
    }
}

#[test]
fn the_pll_uses_the_hagar_offset_across_a_prescaler_boundary() {
    let mut h = Hagar::default();

    // The start of E-GSM: 925.2 and 925.4 MHz, with VCO divisors 9252 and 9254.
    write(&mut h, 2, 0x9054);
    write(&mut h, 8, 0x47E4);
    assert_eq!(h.tuned(), Some((Band::Gsm900, 975)));
    write(&mut h, 8, 0x4826);
    assert_eq!(h.tuned(), Some((Band::Gsm900, 976)));

    // The first DCS downlink channel, at 1805.2 MHz.
    write(&mut h, 2, 0x882A);
    write(&mut h, 8, 0x4642);
    assert_eq!(h.tuned(), Some((Band::Dcs1800, 512)));
    write(&mut h, 2, 0xFFFF);
    assert_eq!(h.tuned(), Some((Band::Dcs1800, 512)));
    write(&mut h, 2, 0);
    assert_eq!(h.tuned(), None);
}

/// The identity is read as the NHM-7 04.04 reads it, ten bits of its register; a read of another length or register is
/// not answered, nor is one while the chip is in reset.
#[test]
fn the_identity_is_answered_where_a_build_reads_it() {
    let mut h = Hagar::default();
    let read = (REG_IDENTITY << 1) | 1;
    assert_eq!(h.transfer(read, 10, 0), Some(u32::from(IDENTITY)));
    assert_eq!(h.transfer(read, 16, 0), None);
    assert_eq!(h.transfer((8 << 1) | 1, 10, 0), None);
    h.set_reset(true);
    assert_eq!(h.transfer(read, 10, 0), None);
    assert_eq!(h.tuned(), None);
}

#[test]
fn the_rf_state_survives_a_snapshot_and_clears_on_reset() {
    let mut h = Hagar::default();
    write(&mut h, 2, 0x1054);
    write(&mut h, 8, 0x49C2);
    write(&mut h, 13, 0x8019);
    assert_eq!(h.tuned(), Some((Band::Gsm900, 62)));
    assert_eq!(h.transmit_tuned(), Some((Band::Gsm900, 62)));
    write(&mut h, 8, 0x4640);
    assert_eq!(h.tuned(), None);
    assert_eq!(h.transmit_tuned(), Some((Band::Gsm900, 62)));
    write(&mut h, 8, 0x49C2);
    assert_eq!(h.gain(), Some(65));
    write(&mut h, 13, 0x001E);
    assert_eq!(h.gain(), Some(65));
    assert_eq!(h.transfer(8 << 1, 22, 0), None);
    assert_eq!(h.transfer((8 << 1) | 1, 16, 0), None);
    assert_eq!(h.tuned(), Some((Band::Gsm900, 62)));

    let mut restored = Hagar::default();
    let bytes = save(SECTION.name, &mut h).unwrap();
    load(SECTION.name, &mut restored, &bytes).unwrap();
    assert_eq!(restored, h);
    restored.set_reset(true);
    write(&mut restored, 2, 0x1054);
    restored.set_reset(false);
    write(&mut restored, 8, 0x49C2);
    assert_eq!(restored.tuned(), None);
    assert_eq!(restored.gain(), None);
}
