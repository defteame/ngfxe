// SPDX-License-Identifier: MPL-2.0

//! The UEM's device tests: the 6230's UEME, driven as 05.50's routines drive it. The UEMEK's register model answers it:
//! 05.50 addresses its power chip through a 66-row slot table that is byte for byte the 6220 06.34's (the UEMEK's).
//! The power-up reason reads a normal battery with the board's BSI (and the service and test batteries with theirs),
//! the version passes 05.50's decode, and each class 1 self-test's loop enable answers.
//!
//! The wire registers below are what 05.50's handles name through that table (its slot, then the register on device 1
//! or 2) \[C:fw\]; the table is the firmware's and is not here.

use super::*;

use ngfxe_pmic_uem::{ADC_CH_BTEMP, uemek};

// Call sites in the 6230's 05.50 (its boot block), so a diagnostic points at the firmware behind the check.
const PC_REASON: u32 = 0x0000_1F26;
const PC_AD_READ: u32 = 0x0000_0984;
const PC_VERSION: u32 = 0x0000_02CC;
const PC_LOOP: u32 = 0x0000_9000;

/// Slot 0x16: the interrupt mask, `UEMIM1R`; the reason masks its bit 3 around the read of the ID.
const UEMIM1R: u8 = 0x16;
/// Slot 0x15: the interrupt ID, `UEMID1R`.
const UEMID1R: u8 = 0x15;
/// Slot 0x1F: `UEMStatusR`, its bit 3 a separate reason bit.
const UEMSTATUSR: u8 = 0x1F;
/// Slot 0x19: `CBCtrlR`, the A/D's channel and start; slot 0x23: `CBusADCR`, the result, the read port of wire 0x1A.
const CBCTRLR: u8 = 0x19;
const CBUSADCR: u8 = 0x1A;

/// The A/D's reading of a resistance `r_ohm` at the foot of the board's 100 kΩ pull-up, rounded: `1023 R / (R + 100k)`
/// \[D: the pull-up is the round value inside the 72–144 kΩ that puts the service and the test batteries in 05.50's two
/// windows; the 6230's board, `ngfxe-products-tiku`'s `rh12`, reads its BSI and BTEMP so\].
fn reading(r_ohm: u32) -> u16 {
    let num = 1023 * r_ohm;
    let den = r_ohm + 100_000;
    u16::try_from((num + den / 2) / den).unwrap()
}

/// The power-up reason's battery bits: bit 3 a median in `[0x0D, 0x2D]`, bit 5 a median in `[0x2E, 0x5D]` \[C:fw\].
const SERVICE_BIT: u32 = 1 << 3;
const TEST_BIT: u32 = 1 << 5;

/// 05.50's A/D read (`0x0984`): the channel into `CBCtrlR`'s field under mask `0xF800` (`(ch << 1) | 1`, the start),
/// then the ten-bit result.
fn ad_read(b: &mut Bench, ch: u8) -> u16 {
    b.wr(CBCTRLR, (u32::from(ch) << 12) | 0x0800, PC_AD_READ);
    (b.rd(CBUSADCR, PC_AD_READ) & u32::from(ADC_MASK)) as u16
}

/// 05.50's power-up reason (`0x1F26`), the power chip's part of it: the mask's bit 3 cleared around the ID's read (bit 1
/// of the reason), the status word's bit 3 (bit 2), and five BSI samples whose median is tested against the two
/// windows (bits 3 and 5). The rest of the routine, CTSI's reset cause, is not the power chip's.
fn power_up_reason(b: &mut Bench) -> u32 {
    let mut reason = 0u32;
    let mask = b.uem[0].reg[usize::from(UEMIM1R)];
    b.wr(UEMIM1R, u32::from(mask) & !0x0008, PC_REASON);
    let id = b.rd(UEMID1R, PC_REASON);
    b.wr(UEMIM1R, u32::from(mask), PC_REASON);
    if id & 0x0008 != 0 {
        reason |= 1 << 1;
    }
    if b.rd(UEMSTATUSR, PC_REASON) & 0x0008 != 0 {
        reason |= 1 << 2;
    }
    let mut samples: Vec<u16> = (0..5).map(|_| ad_read(b, ADC_CH_BSI)).collect();
    samples.sort_unstable();
    let median = u32::from(samples[2]);
    if median.wrapping_sub(0x0D) <= 0x20 {
        reason |= SERVICE_BIT;
    }
    if median.wrapping_sub(0x2E) <= 0x2F {
        reason |= TEST_BIT;
    }
    reason
}

/// A bench of the 6230's UEME: the UEMEK's model, reset at power-on, with the board's BSI and BTEMP.
fn ueme_bench(name: &'static str, bsi_ohm: u32) -> Bench {
    let mut b = Bench::with_backend(Backend::Uemek, name, 1, false);
    b.uem[0].set_adc(ADC_CH_BSI, reading(bsi_ohm));
    b.uem[0].set_adc(ADC_CH_BTEMP, reading(47_000));
    b
}

#[test]
fn ueme_is_the_uemeks_map() {
    // the part's model key names the UEMEK's backend: the same register map, so the same backend
    assert_eq!(Backend::from_model_key("uemek"), Some(Backend::Uemek));
    assert_eq!(
        Backend::ALL,
        [Backend::UemkEdge, Backend::Uemek, Backend::Uem44, Backend::UemcLite],
        "no backend of its own"
    );
    let k = Backend::Uemek;
    // 05.50's table: device 1's 32 registers, device 2 from its row 0x30 on
    assert_eq!((k.regs().slots.len(), k.second_device()), (NREGS, Some(2)));
    // its eighteen device-2 rows: addresses 1-9, 18-19 (read-only), 20-26 (16 bits)
    let declared: Vec<u8> = (0..32u8).filter(|&r| uemek::reg_bits(r) != 0).collect();
    let rows_05_50: Vec<u8> = (1..=9u8).chain(18..=26).collect();
    assert_eq!(declared, rows_05_50);
    for r in 1..=9u8 {
        assert_eq!(uemek::reg_bits(r), 8, "address {r}");
    }
    for r in 20..=26u8 {
        assert_eq!(uemek::reg_bits(r), 16, "address {r}");
    }
    // the A/D: channels 0-15, as 05.50's read routine bounds them
    assert_eq!(k.adc_slots(), 15);
}

#[test]
fn ueme_version_passes_05_50s_decode() {
    let mut b = ueme_bench("ueme-version", 75_000);
    // device 1's register 0, read first raw: non-zero, so not the older parts' path; then decoded by the table of types
    // by bits 11-8 (index 1: type 7), bit 3 of the major making it type 8
    let v = b.rd(0x00, PC_VERSION) as u16;
    assert_ne!(v, 0, "a zero would send 05.50 to the older parts' path (register 0x1A)");
    let (index, major, minor) = ((v >> 8) & 0xF, (v >> 4) & 0xF, v & 0xF);
    assert_eq!(index, 1);
    let ty = if major & 8 != 0 { 8 } else { 7 };
    assert_eq!(
        (ty, (major & 7) + 1, minor),
        (8, 2, 0),
        "type 8 version 2.0, the UEME v2.0 the board's symbol names"
    );
    b.round_trip_at_end();
}

#[test]
fn the_power_up_reason_reads_a_normal_battery() {
    // the board's BSI, 75 kOhm: above both windows
    assert_eq!(reading(75_000), 0x01B6);
    let mut b = ueme_bench("ueme-reason-normal", 75_000);
    let reason = power_up_reason(&mut b);
    assert_eq!(
        reason & (SERVICE_BIT | TEST_BIT),
        0,
        "a normal battery: reason {reason:#x}"
    );
    // the mask came back as it was; the five conversions were made on BSI
    assert_eq!(b.uem[0].adc_channel, ADC_CH_BSI);
    assert_eq!(b.uem[0].n_adc_conversions, 5);
    // at power-on neither the ID's bit 3 nor the status word's bit 3 is set: the reason is the battery alone
    assert_eq!(reason, 0);
    b.round_trip_at_end();

    // the service battery, 3.3 kOhm, and the test battery, 6.8 kOhm: each in its window
    assert_eq!((reading(3_300), reading(6_800)), (0x0021, 0x0041));
    let mut s = ueme_bench("ueme-reason-service", 3_300);
    assert_eq!(power_up_reason(&mut s) & (SERVICE_BIT | TEST_BIT), SERVICE_BIT);
    s.round_trip_at_end();
    let mut t = ueme_bench("ueme-reason-test", 6_800);
    assert_eq!(power_up_reason(&mut t) & (SERVICE_BIT | TEST_BIT), TEST_BIT);
    t.round_trip_at_end();

    // the model's default input reads as a normal battery too, as on every UPP board
    let mut d = Bench::with_backend(Backend::Uemek, "ueme-reason-default", 1, false);
    assert_eq!(power_up_reason(&mut d) & (SERVICE_BIT | TEST_BIT), 0);
    d.round_trip_at_end();
}

#[test]
fn each_class_1_loop_enable_answers() {
    let mut b = ueme_bench("ueme-loops", 75_000);
    // device 1, by 05.50's slots: 0x0C CBCtrl2R (SleepX, AuxDa and the SIM loops: bit 5), the write port of 0x1B
    // CBCtrl3R (slot 0x24: the two TX loops, bit 10), 0x06 UEMIM2R and 0x16 UEMIM1R (AuxDa's interrupt), 0x08 SUGR (the
    // SIM supply)
    for (reg, bit) in [
        (0x0Cu8, 0x0020u16),
        (0x1B, 0x0400),
        (0x06, 0x0080),
        (0x16, 0x0008),
        (0x08, 0x0008),
    ] {
        b.wr(reg, u32::from(bit), PC_LOOP);
        assert_eq!(
            b.uem[0].reg[usize::from(reg)] & bit,
            bit,
            "device 1 register {reg:#04x}"
        );
        b.wr(reg, 0, PC_LOOP);
        assert_eq!(
            b.uem[0].reg[usize::from(reg)] & bit,
            0,
            "device 1 register {reg:#04x} cleared"
        );
    }
    // device 2, by 05.50's slots 0x3C, 0x3D, 0x3F: the earpiece loop's words 0x15 (the codec's power, bits 6-7), 0x16
    // (bits 13-15 cleared) and 0x18 (bit 3 set), saved, set and restored as the test does
    let saved: Vec<u32> = [0x15u8, 0x16, 0x18].iter().map(|&r| b.rd2(r, PC_LOOP)).collect();
    b.wr2(0x15, saved[0] | 0x00C0, PC_LOOP);
    b.wr2(0x16, saved[1] & !0xE000, PC_LOOP);
    b.wr2(0x18, saved[2] | 0x0008, PC_LOOP);
    let ek = b.uem[0].uemek().unwrap();
    assert_eq!(ek.reg[0x15] & 0x00C0, 0x00C0);
    assert_eq!(ek.reg[0x16] & 0xE000, 0);
    assert_eq!(ek.reg[0x18] & 0x0008, 0x0008);
    for (&r, &v) in [0x15u8, 0x16, 0x18].iter().zip(&saved) {
        b.wr2(r, v, PC_LOOP);
        assert_eq!(b.rd2(r, PC_LOOP), v, "device 2 register {r:#04x} restored");
    }
    // the PA temperature's: CBCtrl4R (slot 0x40, device 2's 0x19) bits 13-12 at 01 put the auxiliary input on slot 8
    let aux = u8::try_from(uemek::AUX_SELECT_REG).unwrap();
    b.wr2(aux, u32::from(uemek::AUX_SELECT), PC_LOOP);
    assert_eq!(
        b.rd2(aux, PC_LOOP) & u32::from(uemek::AUX_SELECT_MASK),
        u32::from(uemek::AUX_SELECT)
    );
    b.round_trip_at_end();
}
