// SPDX-License-Identifier: MPL-2.0

//! The Helgo model's rules (`ngfxe_part_rf::helgo`): the frame, the version read and read-back, the lengths, the reset
//! input, the synthesiser's divider against the band plans and the service manual's reference channels, the gain word
//! against the service manual's settings, and the section. Every value comes from the standards, the service documents
//! or the model; none is the firmware's.

use ngfxe_emu_state::{load, save};
use ngfxe_part_rf::helgo::{
    self, Band, COMPARISON_HZ, REG_BAND, REG_GAIN, REG_SYNTH, REG_TUNING, REG_VERSION, WIDTHS, arfcn, divider, gain_db,
    rx_hz, synth_transfer,
};
use ngfxe_part_rf::{Helgo, HelgoConfig};

fn die(version: u8) -> Helgo {
    Helgo::new(&HelgoConfig { version })
}

/// A write of `data` to register `reg`, in the register's own length.
fn write(h: &mut Helgo, reg: u8, data: u32) -> Option<u32> {
    let bits = h.transfer_bits(reg);
    h.transfer(reg << 1, bits, data)
}

/// A read of register `reg`, in the register's own length.
fn read(h: &mut Helgo, reg: u8) -> Option<u32> {
    let bits = h.transfer_bits(reg);
    h.transfer((reg << 1) | 1, bits, 0)
}

/// Register 14 reads the version in bits 15–12 whatever was written; a write answers nothing; any other register
/// reads back what was written, in its own length.
#[test]
fn reads_answer_the_version_and_what_was_written() {
    let mut h = die(0xA);
    assert_eq!(read(&mut h, REG_VERSION), Some(0xA000));
    assert_eq!(write(&mut h, REG_VERSION, 0x0123), None);
    assert_eq!(read(&mut h, REG_VERSION), Some(0xA000), "the version is the die's");
    assert_eq!(write(&mut h, 3, 0xBEEF), None);
    assert_eq!(read(&mut h, 3), Some(0xBEEF));
    // a 22-bit register keeps 22 bits, a 10-bit one 10
    assert_eq!(write(&mut h, 6, 0x3F_FFFF), None);
    assert_eq!(read(&mut h, 6), Some(0x3F_FFFF));
    assert_eq!(write(&mut h, 15, 0xFFFF), None);
    assert_eq!(read(&mut h, 15), Some(0x3FF));
    assert_eq!(h.n_width, 0, "every transfer in its register's length");
    // the version is a 4-bit field
    assert_eq!(read(&mut die(0x1F), REG_VERSION), Some(0xF000));
    assert_eq!(read(&mut die(0), REG_VERSION), Some(0));
    assert_eq!(h.transfers(), (4, 5), "(writes, reads)");
}

/// The lengths: the code's table, the synthesiser's 16 data bits, register 22 by the version (22 bits for 0 and 10,
/// 16 for any other); a transfer of another length is counted, and still performed.
#[test]
fn a_transfer_of_another_length_is_counted() {
    assert_eq!(WIDTHS.len(), 32);
    let h10 = die(10);
    assert_eq!(h10.transfer_bits(REG_TUNING), 22);
    assert_eq!(die(0).transfer_bits(REG_TUNING), 22);
    assert_eq!(die(11).transfer_bits(REG_TUNING), 16);
    for r in REG_SYNTH..REG_SYNTH + 4 {
        assert_eq!(h10.transfer_bits(r), 16, "register {r}");
    }
    assert_eq!(h10.transfer_bits(REG_VERSION), 16);
    assert_eq!(h10.transfer_bits(24), 8);
    let mut h = die(10);
    assert_eq!(h.transfer(REG_TUNING << 1, 16, 0x1234), None);
    assert_eq!(h.n_width, 1);
    assert_eq!(h.reg(REG_TUNING), Some(0x1234));
    // negative control: in its own length, nothing counted
    assert_eq!(h.transfer(REG_TUNING << 1, 22, 0x1234), None);
    assert_eq!(h.n_width, 1);
}

/// The reset input held high clears every register and ignores transfers (a read answers 0); low again, the die
/// answers; each rise is counted.
#[test]
fn the_reset_input_holds_the_die() {
    let mut h = die(0xA);
    let (a, d) = synth_transfer(9424);
    assert_eq!(h.transfer(a, 16, d), None);
    assert_eq!(h.synth_n(), Some(9424));
    h.set_reset(true);
    h.set_reset(true);
    assert_eq!(h.n_resets, 1, "one rise");
    assert_eq!(h.synth_n(), None, "cleared");
    assert_eq!(read(&mut h, REG_VERSION), Some(0), "held: the read answers nothing");
    assert_eq!(h.transfer(a, 16, d), None);
    assert_eq!(h.n_ignored, 2);
    assert_eq!(h.synth_n(), None, "held: the write ignored");
    h.set_reset(false);
    assert_eq!(read(&mut h, REG_VERSION), Some(0xA000));
    assert_eq!(h.transfer(a, 16, d), None);
    assert_eq!(h.synth_n(), Some(9424));
    h.set_reset(true);
    assert_eq!(h.n_resets, 2);
}

/// The synthesiser's word packs N as `((N >> 6) << 7) | (N & 63)` and spills its bits 17–16 into the address's bits
/// 2–1; the model's divider undoes it for every N an 18-bit word holds.
#[test]
fn the_synthesiser_word_round_trips() {
    for n in 0..(1u32 << 17) {
        let (addr, data) = synth_transfer(n);
        assert_eq!(addr & 1, 0, "a write");
        assert!((REG_SYNTH..REG_SYNTH + 4).contains(&(addr >> 1)));
        assert_eq!(data >> 16, 0);
        let mut h = die(10);
        assert_eq!(h.transfer(addr, 16, data), None);
        assert_eq!(h.synth_n(), Some(n), "N {n}");
        assert_eq!(divider(h.synth), n);
        assert_eq!(h.synth & (1 << 6), 0, "bit 6 is never set");
    }
    // the bands' dividers need no address bits (the words stay below 2^16)
    for n in [9026u32, 9252, 9399, 9598, 9651, 9949] {
        assert_eq!(synth_transfer(n).0, REG_SYNTH << 1);
    }
    let mut h = die(10);
    // the first tune counts whatever its divider, 0 included
    let (a, d) = synth_transfer(0);
    h.transfer(a, 16, d);
    assert_eq!(h.n_retunes, 1);
    let mut h = die(10);
    let (a, d) = synth_transfer(9350);
    h.transfer(a, 16, d);
    h.transfer(a, 16, d);
    let (a, d) = synth_transfer(9352);
    h.transfer(a, 16, d);
    assert_eq!(h.n_retunes, 2, "a write that does not change N is no retune");
}

/// The service manual's reference channels: the RX VCO at N × 400 kHz is 4 × the channel in GSM900 and 2 × in DCS1800
/// and PCS1900: GSM900 ch 37 942.4 MHz on a 3769.6 MHz VCO, GSM1800 ch 700 1842.8 on 3685.6, GSM1900 ch 661 1960.0 on
/// 3920.0.
#[test]
fn the_reference_channels() {
    for (band, n, rx_mhz_x10, vco_mhz_x10) in [
        (Band::Gsm900, 37u16, 9424u64, 37696u64),
        (Band::Dcs1800, 700, 18428, 36856),
        (Band::Pcs1900, 661, 19600, 39200),
    ] {
        let hz = rx_hz(band, n).unwrap();
        assert_eq!(hz, rx_mhz_x10 * 100_000);
        let vco = vco_mhz_x10 * 100_000;
        assert_eq!(vco, hz * band.vco_multiple());
        let big_n = (vco / COMPARISON_HZ) as u32;
        let mut h = die(10);
        let (a, d) = synth_transfer(big_n);
        h.transfer(a, 16, d);
        assert_eq!(h.vco_hz(), Some(vco));
        assert_eq!(h.rx_hz_in(band), Some(hz));
        assert_eq!(h.arfcn_in(band), Some(n), "{band:?}");
        assert_eq!(h.tuned(), None, "the band register not written");
        // the band, as the RX FSM's program would write it (bits 14-13)
        let field = match band {
            Band::Gsm900 => 3,
            Band::Dcs1800 => 2,
            Band::Pcs1900 => 1,
        };
        write(&mut h, REG_BAND, field << 13 | 0x0801);
        assert_eq!(h.band(), Some(band));
        assert_eq!(h.tuned(), Some((band, n)));
    }
    assert_eq!(helgo::band_of_field(0), None);
}

/// The band plans (3GPP TS 45.005 §2) both ways, the raster's edges refused. The scans' dividers: EGSM900 from 975 to
/// 124 at 4 × the channel runs N 9252–9598 in steps of 2, DCS1800 from 512 to 885 at 2 × runs N 9026–9399 in steps of
/// 1, the ranges the six builds' scans write.
#[test]
fn the_band_plans() {
    let bands = [
        (Band::Gsm900, (0u16..=124).chain(975..=1023).collect::<Vec<_>>()),
        (Band::Dcs1800, (512..=885).collect()),
        (Band::Pcs1900, (512..=810).collect()),
    ];
    for (band, list) in &bands {
        for &n in list {
            let hz = rx_hz(*band, n).unwrap();
            assert_eq!(arfcn(*band, hz), Some(n), "{band:?} {n}");
            assert_eq!(arfcn(*band, hz + 100_000), None, "off the raster");
        }
    }
    assert_eq!(rx_hz(Band::Gsm900, 125), None);
    assert_eq!(rx_hz(Band::Gsm900, 974), None);
    assert_eq!(rx_hz(Band::Dcs1800, 886), None);
    assert_eq!(rx_hz(Band::Pcs1900, 811), None);
    assert_eq!(arfcn(Band::Gsm900, 925_000_000), None, "below E-GSM");
    assert_eq!(arfcn(Band::Dcs1800, 1_805_000_000), None);
    let n_of = |band: Band, ch: u16| (rx_hz(band, ch).unwrap() * band.vco_multiple() / COMPARISON_HZ) as u32;
    let egsm: Vec<u32> = (975..=1023).chain(0..=124).map(|c| n_of(Band::Gsm900, c)).collect();
    assert_eq!((egsm[0], *egsm.last().unwrap()), (9252, 9598));
    assert!(egsm.windows(2).all(|w| w[1] == w[0] + 2));
    let dcs: Vec<u32> = (512..=885).map(|c| n_of(Band::Dcs1800, c)).collect();
    assert_eq!((dcs[0], *dcs.last().unwrap()), (9026, 9399));
    assert!(dcs.windows(2).all(|w| w[1] == w[0] + 1));
}

/// The gain word's layout: the service manual's settings — "12: FEG_ON + DTOS_ON + BB_30 = Vgain60", "14: … BB_42 =
/// Vgain72" — are the LNA (bit 15) and the baseband code in bits 2–0 at 6 dB a code; bit 9 takes 12 dB off; the LNA's
/// step is the band's (25 dB in EGSM900, 30 above).
#[test]
fn the_gain_word() {
    let lna = 0x8000u16;
    assert_eq!(gain_db(Band::Dcs1800, lna | 5), 60, "setting 12: BB_30, Vgain60");
    assert_eq!(gain_db(Band::Dcs1800, lna | 7), 72, "setting 14: BB_42, Vgain72");
    assert_eq!(gain_db(Band::Pcs1900, lna | 5), 60);
    assert_eq!(gain_db(Band::Gsm900, lna | 5), 55);
    assert_eq!(gain_db(Band::Dcs1800, 0), 0);
    assert_eq!(gain_db(Band::Dcs1800, 0x0200), -12);
    assert_eq!(gain_db(Band::Dcs1800, lna | 0x0200 | 1), 24);
    for code in 0..7u16 {
        assert_eq!(
            gain_db(Band::Dcs1800, lna | (code + 1)) - gain_db(Band::Dcs1800, lna | code),
            6
        );
    }
    // bits outside the layout move nothing
    assert_eq!(gain_db(Band::Dcs1800, lna | 5 | 0x0C00 | 0x0040 | 0x0180), 60);
    let mut h = die(10);
    assert_eq!(h.gain(), None);
    write(&mut h, REG_GAIN, u32::from(lna | 5));
    assert_eq!(h.gain(), None, "the band not written");
    write(&mut h, REG_BAND, 2 << 13);
    assert_eq!(h.gain(), Some(60));
    // A word with bit 11 set (the SCU's direct word at the AGC's decision, the program's power-up and power-down
    // words) is register 13's other function and leaves the gain as it was
    for other in [0x0C00u32, 0x0800, 0x0808] {
        write(&mut h, REG_GAIN, other);
        assert_eq!(h.gain(), Some(60), "0x{other:04X}");
        assert_eq!(h.reg(REG_GAIN), Some(other), "the register reads back its last word");
    }
    write(&mut h, REG_GAIN, u32::from(lna | 7));
    assert_eq!(h.gain(), Some(72));
    // the reset forgets it
    h.set_reset(true);
    h.set_reset(false);
    write(&mut h, REG_BAND, 2 << 13);
    assert_eq!(h.gain(), None, "no gain word since the reset");
}

/// The tune a transmit window ends on: the die's own while register 2 holds a receive word. With a transmit word there
/// (its bits 14–13 another band than the divider's channel lies in), the divider's channel in the band of the receive
/// program's word, or none without one. The words are synthetic; only their band fields match a program's.
#[test]
fn the_transmit_tune() {
    let mut h = die(10);
    // EGSM900 ARFCN 62: 947.4 MHz, the VCO at 4 × that, N 9474
    let n = (rx_hz(Band::Gsm900, 62).unwrap() * Band::Gsm900.vco_multiple() / COMPARISON_HZ) as u32;
    let (a, d) = synth_transfer(n);
    h.transfer(a, 16, d);
    let rx_word = (3u32 << 13) | 0x0801;
    let tx_word = 2u32 << 13;
    write(&mut h, REG_BAND, rx_word);
    assert_eq!(h.tuned(), Some((Band::Gsm900, 62)));
    assert_eq!(h.transmit_tuned(false, Some(rx_word as u16)), Some((Band::Gsm900, 62)));
    // the transmit word reads DCS1800, where N 9474 names no channel (1894.8 MHz)
    write(&mut h, REG_BAND, tx_word);
    assert_eq!(h.tuned(), None, "no carrier by the transmit word's field");
    assert_eq!(
        h.transmit_tuned(false, Some(rx_word as u16)),
        None,
        "not a transmit word: the die's tune"
    );
    assert_eq!(h.transmit_tuned(true, Some(rx_word as u16)), Some((Band::Gsm900, 62)));
    assert_eq!(h.transmit_tuned(true, None), None, "no receive word: no band");
    // the receive word's band, whatever it is
    assert_eq!(h.transmit_tuned(true, Some((2 << 13) as u16)), None);
    assert_eq!(h.tuned_by(rx_word), Some((Band::Gsm900, 62)));
    assert_eq!(h.tuned_by(0x0801), None, "field 0: no band");
    assert_eq!(h.reg(REG_BAND), Some(tx_word), "the register keeps its word");
}

/// The section round-trips, and a changed die saves differently.
#[test]
fn the_section() {
    let mut h = die(0xA);
    let (a, d) = synth_transfer(9214);
    h.transfer(a, 16, d);
    write(&mut h, REG_BAND, 2 << 13);
    write(&mut h, REG_GAIN, 0x8005);
    write(&mut h, REG_GAIN, 0x0C00);
    h.set_reset(false);
    let bytes = save(helgo::SECTION.name, &mut h).unwrap();
    let mut back = die(0xA);
    load(helgo::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back, h);
    assert_eq!(back.tuned(), Some((Band::Dcs1800, 700)));
    assert_eq!(
        back.gain(),
        Some(60),
        "the gain word kept apart from the register's last word"
    );
    let mut other = die(0xA);
    assert_ne!(save(helgo::SECTION.name, &mut other).unwrap(), bytes);
    assert_eq!(helgo::STATE_VERSION, 2);
}

/// The report names the tune and the registers written.
#[test]
fn the_report() {
    let mut h = die(0xA);
    let mut s = String::new();
    h.report(&mut s).unwrap();
    assert!(s.contains("the synthesiser not written"), "{s}");
    let (a, d) = synth_transfer(9424);
    h.transfer(a, 16, d);
    write(&mut h, REG_BAND, 3 << 13);
    s.clear();
    h.report(&mut s).unwrap();
    assert!(s.contains("tuned to GSM900 ARFCN 37"), "{s}");
    assert!(s.contains("registers written: 2 x1 8 x1"), "{s}");
}
