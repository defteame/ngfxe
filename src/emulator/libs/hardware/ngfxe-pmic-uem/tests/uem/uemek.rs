// SPDX-License-Identifier: MPL-2.0

//! The UEMEK: its identity and version, its second CBUS device, the trim comparator, the A/D's slot 14 and auxiliary
//! input, its three light outputs, the loops' registers, its reset and its section; and that the UEMK has none of it.

use super::*;

use ngfxe_emu_core::Ctx;
use ngfxe_pmic_uem::{Lights, UEMEK_REGS, UemPorts, uemek};

// Call sites of the 3220's 04.94, for the diagnostics.
const PC_VERSION: u32 = 0x0109_12B8;
const PC_AD_READ: u32 = 0x0109_15AC;
const PC_LIGHT: u32 = 0x0110_4430;
const PC_LOOP: u32 = 0x012C_0C4E;
const PC_AUDIO: u32 = 0x010E_FE10;

/// What a UEMEK's ports were called with: the outputs' signals and the second device's observations.
#[derive(Default)]
struct Rec {
    outputs: Vec<u8>,
    seen: Vec<(u8, Option<&'static str>, u32, bool)>,
}

impl UemPorts for Rec {
    fn output(&mut self, _: &mut Ctx, _: &Uem, reg: u8) {
        self.outputs.push(reg);
    }
    fn observe_second(&mut self, _: &Ctx, _: &AccessCtx, reg: u8, name: Option<&'static str>, value: u32, write: bool) {
        self.seen.push((reg, name, value, write));
    }
}

/// A bench of one UEMEK, reset at power-on.
fn uemek_bench(name: &'static str) -> Bench {
    Bench::with_backend(Backend::Uemek, name, 1, false)
}

/// The version as the firmware's routine decodes it: `(type, major, minor)`, with the table's index 1 giving type 7
/// (every image read) and the major's bit 3 making it type 8; `None` for an index this test does not decode.
fn decode_version(v: u16) -> Option<(u8, u8, u8)> {
    let (index, major, minor) = ((v >> 8) & 0xF, ((v >> 4) & 0xF) as u8, (v & 0xF) as u8);
    match (index, major & 8) {
        (1, 0) => Some((7, major, minor)),
        (1, _) => Some((8, (major & 7) + 1, minor)),
        _ => None,
    }
}

/// One conversion of slot `slot` the way `hw_ad_read` makes it.
fn convert(b: &mut Bench, slot: u8) -> u16 {
    b.wr(
        0x19,
        (u32::from(slot) << CBCTRL_CH_SHIFT) | u32::from(CBCTRL_START),
        PC_AD_READ,
    );
    (b.rd(0x1A, PC_AD_READ) & u32::from(ADC_MASK)) as u16
}

#[test]
fn uemek_identity() {
    let k = Backend::Uemek;
    assert_eq!(k.name(), "UEMEK");
    assert_eq!(k.model_key(), "uemek");
    assert_eq!(Backend::from_model_key("uemek"), Some(k));
    assert_eq!(k.second_device(), Some(2));
    assert_eq!(k.adc_slots(), 15);
    assert_eq!(k.version_r(), 0x0190);
    assert!(k.has_backup_battery());
    assert_eq!(k.power_mode_names(), Backend::UemkEdge.power_mode_names());
    // device 1 is the UEM's file: its slots, under the UEMEK's name
    assert_eq!(k.regs().name, "UEMEK");
    assert_eq!(UEMEK_REGS.slots.len(), UEMK_EDGE_REGS.slots.len());
    for r in 0..32u32 {
        assert_eq!(
            UEMEK_REGS.name_at(r << 1),
            UEMK_EDGE_REGS.name_at(r << 1),
            "register {r:#04x}"
        );
    }
    // the UEMK has none of it
    let e = Backend::UemkEdge;
    assert_eq!((e.second_device(), e.adc_slots(), e.version_r()), (None, 14, 0));
    let u = Uem::new(e, TPS).unwrap();
    assert!(u.uemek().is_none() && u.answers(1) && !u.answers(2));
    let u = Uem::new(k, TPS).unwrap();
    assert!(u.uemek().is_some() && u.answers(1) && u.answers(2) && !u.answers(3));
}

#[test]
fn uemek_version_is_type_8_v2_0() {
    let mut b = uemek_bench("uemek-version");
    let v = b.rd(0x00, PC_VERSION);
    assert_eq!(v, 0x0190);
    assert_eq!(decode_version(v as u16), Some((8, 2, 0)), "type 8 version 2.0");
    // the accessory layer's test: type 7 or 8
    assert!(matches!(decode_version(v as u16), Some((7 | 8, _, _))));
    // read-only, as on the UEMK; a UEMK reads 0 (the older parts' path)
    b.wr(0x00, 0, PC_VERSION);
    assert_eq!(b.rd(0x00, PC_VERSION), 0x0190);
    let mut k = Bench::new("uemk-version", 1, false);
    assert_eq!(k.rd(0x00, PC_VERSION), 0);
    let lines = b.lines();
    assert!(
        lines.iter().any(|l| l.contains("[reg] UEMEK.VersionR")),
        "the device-1 diagnostics carry the UEMEK's name: {lines:?}"
    );
    b.round_trip_at_end();
    k.round_trip_at_end();
}

#[test]
fn uemek_second_device_file() {
    let mut b = uemek_bench("uemek-dev2");
    let pc = PC_LIGHT;
    // the eighteen declared registers: the 8-bit ones keep 8 bits, the 16-bit ones 16; the read-only pair reads 0
    let declared: Vec<u8> = (0..32u8).filter(|&r| uemek::reg_bits(r) != 0).collect();
    assert_eq!(declared.len(), 18);
    assert_eq!(
        declared,
        [
            0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A
        ]
    );
    for r in 0x01..=0x09u8 {
        assert_eq!(uemek::reg_bits(r), 8);
        assert_eq!(
            uemek::reg_name(r),
            Some(["R01", "R02", "R03", "R04", "R05", "R06", "R07", "R08", "R09"][usize::from(r - 1)])
        );
        b.wr2(r, 0x5A, pc);
        assert_eq!(b.rd2(r, pc), 0x5A, "register {r:#04x}");
    }
    for r in [0x14u8, 0x15, 0x16, 0x18, 0x19, 0x1A] {
        assert_eq!(uemek::reg_bits(r), 16);
        b.wr2(r, 0xA55A, pc);
        assert_eq!(b.rd2(r, pc), 0xA55A, "register {r:#04x}");
    }
    let ro = b.ctx.fx.counters().n_ro_writes;
    b.wr2(0x12, 0x33, pc);
    b.wr2(0x13, 0x33, pc);
    assert_eq!(b.ctx.fx.counters().n_ro_writes, ro + 2);
    assert_eq!((b.rd2(0x12, pc), b.rd2(0x13, pc)), (0, 0));
    let ek = b.uem[0].uemek().unwrap();
    assert_eq!((ek.n_writes, ek.n_reads), (17, 17));
    // device 1 is untouched by device 2's traffic
    assert_eq!(b.rd(0x15, pc), u32::from(b.uem[0].reg[0x15]));
    // a width the table does not declare is counted and carried on; a register past MAX_CBUS_REGS is refused
    b.cbus_write(0, 2, 0x16, 8, 0x0012, pc);
    assert_eq!(b.uem[0].uemek().unwrap().n_width_mismatch, 1);
    assert_eq!(b.rd2(0x16, pc), 0x0012);
    assert_eq!(b.cbus_read(2, 0x24, 16, pc), 0);
    assert_eq!(b.uem[0].uemek().unwrap().n_bad_reg, 1);
    // an undeclared register is the table's discovery hook
    b.ctx.fx.set_fault_policy(FaultPolicy::Zero);
    let unknown = b.ctx.fx.counters().n_unknown_reads;
    let _ = b.rd2(0x0A, pc);
    assert_eq!(b.ctx.fx.counters().n_unknown_reads, unknown + 1);
    // device 2 is not a UEMK's: refused there
    let mut k = Bench::new("uemk-dev2", 1, false);
    let bad = k.uem[0].n_bad_device;
    assert_eq!(k.cbus_read(2, 0x15, 16, pc), 0);
    assert_eq!(k.uem[0].n_bad_device, bad + 1);
    let lines = b.lines();
    for want in [
        "[uem] CBUS write of device 2's R16 at 8 bits; declared width is 16",
        "[uem] CBUS read to device 2 register 0x24; MAX_CBUS_REGS is 32",
    ] {
        assert!(lines.iter().any(|l| l == want), "missing line {want:?} in {lines:?}");
    }
    assert!(lines.iter().any(|l| l.contains("UEMEK.2.R12")), "{lines:?}");
    b.ctx.fx.set_fault_policy(FaultPolicy::Abort);
    b.round_trip_at_end();
    k.round_trip_at_end();
}

#[test]
fn uemek_trim_comparator_ends_the_approximation() {
    let mut b = uemek_bench("uemek-trim");
    // bit 15 is the comparator's: never stored, read while bit 6 runs the trim; the trim's read-modify-writes carry it
    // back (04.94's 0xD06F), which breaks no contract
    b.wr2(0x17, 0x8000 | (40 << 7), PC_AUDIO);
    assert_eq!(b.uem[0].uemek().unwrap().reg[0x17], 40 << 7);
    assert_eq!(b.rd2(0x17, PC_AUDIO) & 0x8000, 0, "the trim is off: bit 6 clear");
    assert!(b.lines().iter().all(|l| !l.contains("R17")), "no contract line");
    b.wr2(0x17, 0x0040 | (40 << 7), PC_AUDIO);
    assert_eq!(b.rd2(0x17, PC_AUDIO) & 0x8000, 0x8000, "40 >= 32");
    b.wr2(0x17, 0x0040 | (31 << 7), PC_AUDIO);
    assert_eq!(b.rd2(0x17, PC_AUDIO) & 0x8000, 0);
    // the firmware's successive approximation: six tries, halving the step, ends whatever the answers
    let mut trial = 0u16;
    let mut tries = 0;
    for bit in (0..6).rev() {
        let t = trial | (1 << bit);
        b.wr2(0x17, u32::from(0x0040 | (t << 7)), PC_AUDIO);
        if b.rd2(0x17, PC_AUDIO) & 0x8000 == 0 {
            trial = t;
        }
        tries += 1;
    }
    b.wr2(0x17, u32::from(trial << 7), PC_AUDIO);
    assert_eq!(tries, 6);
    assert_eq!(trial, 31, "the largest trial below the midpoint");
    assert_eq!(b.uem[0].uemek().unwrap().reg[0x17] & 0x0040, 0, "bit 6 left clear");
    b.round_trip_at_end();
}

#[test]
fn uemek_adc_slot_14_and_the_auxiliary_input() {
    let mut b = uemek_bench("uemek-adc");
    // slot 14 is a separate slot: the default reading, then the scenario's
    assert_eq!(convert(&mut b, 14), ADC_DEFAULT_READING);
    b.uem[0].set_adc(14, 0x0234);
    assert_eq!(b.uem[0].adc_read(14), 0x0234);
    assert_eq!(convert(&mut b, 14), 0x0234);
    // 15 is not on the wire: refused with a line
    let bad = b.uem[0].n_adc_bad_channel;
    assert_eq!(convert(&mut b, 15), 0);
    assert_eq!(b.uem[0].n_adc_bad_channel, bad + 1);
    // the driver's channel 15: slot 8 with device 2's 0x19 bits 13-12 at 01, then restored
    b.uem[0].set_adc(8, 0x0111);
    b.uem[0].set_adc(15, 0x0222);
    assert_eq!(b.uem[0].adc_read(15), 0x0222);
    assert_eq!(convert(&mut b, 8), 0x0111);
    let saved = b.rd2(0x19, PC_AD_READ);
    b.wr2(0x19, (saved & !0x3000) | 0x1000, PC_AD_READ);
    assert_eq!(convert(&mut b, 8), 0x0222);
    for other in [0x0000u32, 0x2000, 0x3000] {
        b.wr2(0x19, (saved & !0x3000) | other, PC_AD_READ);
        assert_eq!(convert(&mut b, 8), 0x0111, "selector {other:#06x}");
    }
    b.wr2(0x19, saved, PC_AD_READ);
    assert_eq!(convert(&mut b, 8), 0x0111);
    let ek = b.uem[0].uemek().unwrap();
    assert_eq!((ek.n_slot14, ek.n_aux), (2, 1));
    assert_eq!(b.uem[0].adc_channel, 8, "the slot converted, not the driver's channel");
    let lines = b.lines();
    assert!(
        lines.iter().any(|l| l
            == "[uem] CBCtrlR started a conversion on channel 15; only 0..14 exist on the wire (channel 15 is slot 8 \
                behind device 2's selector)"),
        "{lines:?}"
    );
    // the UEMK's slot 14 stays a channel it does not have
    let mut k = Bench::new("uemk-adc", 1, false);
    assert_eq!(convert(&mut k, 14), 0);
    assert_eq!(k.uem[0].n_adc_bad_channel, 1);
    k.uem[0].set_adc(14, 0x0234);
    assert_eq!(k.uem[0].adc_read(14), 0);
    b.round_trip_at_end();
    k.round_trip_at_end();
}

/// Every A/D input's reading until a board says otherwise, as the converter's ten bits.
const ADC_DEFAULT_READING: u16 = 0x0180;

#[test]
fn uemek_three_light_outputs() {
    let mut b = uemek_bench("uemek-lights");
    let mut rec = Rec::default();
    let put2 = |b: &mut Bench, rec: &mut Rec, reg: u8, v: u32| {
        let t = support::xfer2(reg, PC_LIGHT);
        b.uem[0].cbus_write(&mut b.ctx, &mut b.sink, rec, &t, v);
    };
    // the display light: DriverR bit 0, its level device 2's 0x09 inverted
    b.wr(0x10, 0x0001, PC_LIGHT);
    put2(&mut b, &mut rec, 0x09, 0x00);
    assert_eq!(b.uem[0].lights().dlight, 100);
    put2(&mut b, &mut rec, 0x09, 0xFF);
    assert_eq!(b.uem[0].lights().dlight, 0);
    put2(&mut b, &mut rec, 0x09, 0x80);
    assert_eq!(b.uem[0].lights().dlight, 49);
    // its low side is the same level the other way up, and needs no switch
    assert_eq!(b.uem[0].dlight_low(), 50);
    b.wr(0x10, 0x0004, PC_LIGHT);
    assert_eq!((b.uem[0].lights().dlight, b.uem[0].dlight_low()), (0, 50));
    // CALLED1: DriverR bit 2, full or nothing
    assert_eq!(b.uem[0].lights().called1(), 100);
    b.wr(0x10, 0x0002, PC_LIGHT);
    assert_eq!(b.uem[0].lights().called1(), 0);
    // KLIGHT: DriverR bit 1, DriverPWMR one 8-bit level, not inverted
    b.wr(0x0F, 0xFF, PC_LIGHT);
    assert_eq!(
        b.uem[0].lights(),
        Lights {
            dlight: 0,
            klight: 100,
            driver: false,
            called2: 0
        }
    );
    b.wr(0x0F, 0x40, PC_LIGHT);
    assert_eq!(b.uem[0].lights().klight, 25);
    // CALLED2: device 2's 0x1A bits 0 and 2, its level 0x07
    put2(&mut b, &mut rec, 0x07, 0xFF);
    assert_eq!(b.uem[0].lights().called2, 0, "switched off");
    put2(&mut b, &mut rec, 0x1A, 0x0001);
    assert_eq!(b.uem[0].lights().called2, 0, "one bit is not the switch");
    put2(&mut b, &mut rec, 0x1A, 0x0005 | 0x0028);
    assert_eq!(b.uem[0].lights().called2, 100);
    put2(&mut b, &mut rec, 0x07, 0x33);
    assert_eq!(b.uem[0].lights().called2, 20);
    // CALLED2 by DriverR bit 5 too, at full (the 5140's torch): device 2's switch, where it is on, keeps its level
    b.wr(0x10, 0x0022, PC_LIGHT);
    assert_eq!(b.uem[0].lights().called2, 20, "device 2's switch gives the level");
    put2(&mut b, &mut rec, 0x1A, 0x0000);
    assert_eq!(b.uem[0].lights().called2, 100, "DriverR bit 5 alone: full");
    b.wr(0x10, 0x0002, PC_LIGHT);
    assert_eq!(b.uem[0].lights().called2, 0, "both off");
    put2(&mut b, &mut rec, 0x1A, 0x0005);
    // the outputs hear device 2's writes to 0x07, 0x09 and 0x1A only
    put2(&mut b, &mut rec, 0x15, 0x1234);
    assert_eq!(rec.outputs, [0x09, 0x09, 0x09, 0x07, 0x1A, 0x1A, 0x07, 0x1A, 0x1A]);
    assert_eq!(rec.seen.len(), 10);
    assert_eq!(rec.seen.last(), Some(&(0x15, Some("R15"), 0x1234, true)));
    // the UEMK's decode is its own, with no third output
    let mut k = Bench::new("uemk-lights", 1, false);
    k.wr(0x10, 0x0003, PC_LIGHT);
    k.wr(0x0F, 0x00, PC_LIGHT);
    assert_eq!(
        k.uem[0].lights(),
        Lights {
            dlight: 100,
            klight: 100,
            driver: false,
            called2: 0
        }
    );
    b.round_trip_at_end();
    k.round_trip_at_end();
}

#[test]
fn uemek_loop_registers_save_set_restore() {
    let mut b = uemek_bench("uemek-loop");
    // the audio driver's state, then the loop test's save, set, loop, restore (04.94 0x012C0C4E)
    b.wr2(0x15, 0x00C3, PC_AUDIO);
    b.wr2(0x16, 0xE01F, PC_AUDIO);
    b.wr2(0x18, 0x0201, PC_AUDIO);
    let saved = (
        b.rd2(0x15, PC_LOOP) & 0x00C0,
        b.rd2(0x16, PC_LOOP) & 0xE000,
        b.rd2(0x18, PC_LOOP) & 0x0008,
    );
    let v16 = b.rd2(0x16, PC_LOOP);
    b.wr2(0x16, v16 & !0xE000, PC_LOOP);
    let v18 = b.rd2(0x18, PC_LOOP);
    b.wr2(0x18, v18 | 0x0008, PC_LOOP);
    let r = &b.uem[0].uemek().unwrap().reg;
    assert_eq!(
        (r[0x16] & 0xE000, r[0x18] & 0x0008),
        (0, 0x0008),
        "the earpiece loop's enable"
    );
    // the same file as the self-test wiring's enables read it: device 2's, nothing at another device or past its end
    let u = &b.uem[0];
    assert_eq!(
        (u.device_reg(2, 0x16) & 0xE000, u.device_reg(2, 0x18) & 0x0008),
        (0, 0x0008)
    );
    assert_eq!(
        (u.device_reg(1, 0x18), u.device_reg(3, 0x18), u.device_reg(2, 0x40)),
        (0, 0, 0)
    );
    let v16 = b.rd2(0x16, PC_LOOP);
    b.wr2(0x16, (v16 & !0xE000) | saved.1, PC_LOOP);
    let v18 = b.rd2(0x18, PC_LOOP);
    b.wr2(0x18, (v18 & !0x0008) | saved.2, PC_LOOP);
    assert_eq!(saved, (0x00C0, 0xE000, 0));
    assert_eq!(
        (b.rd2(0x15, PC_LOOP), b.rd2(0x16, PC_LOOP), b.rd2(0x18, PC_LOOP)),
        (0x00C3, 0xE01F, 0x0201)
    );
    b.round_trip_at_end();
}

/// A UEMEK's codec control takes `AudioCtrlR`'s layout from device 2's `0x15` (bit 6 the sound's converter as bit 12,
/// bit 7 the microphone's as bit 13), with the reference microphone input and gain. Device 1's `AudioCtrlR`, which the
/// 3220's driver never writes, is not read. The values are 06.22's (`0x2C00` at rest, `0x2C40` in a key tone, `0x2CC0`
/// in a call) \[C:run\].
#[test]
fn uemek_codec_control_reads_the_converters_from_device_2() {
    use ngfxe_pmic_uem::{audio, reg};
    let mut b = uemek_bench("uemek-codec");
    let ctl = |b: &Bench| b.uem[0].codec_control();
    let ref_only = audio::MIC_REFERENCE;
    assert_eq!(ctl(&b), ref_only, "powered down");
    b.wr2(0x15, 0x2C00, PC_AUDIO);
    assert_eq!(ctl(&b), ref_only, "at rest: neither converter");
    b.wr2(0x15, 0x2C40, PC_AUDIO);
    assert_eq!(ctl(&b), audio::CODEC_ON | ref_only, "a key tone: the sound's");
    b.wr2(0x15, 0x2CC0, PC_AUDIO);
    assert_eq!(ctl(&b), audio::CODEC_ON | audio::MIC_ON | ref_only, "a call: both");
    b.wr2(0x15, 0x2C80, PC_AUDIO);
    assert_eq!(ctl(&b), audio::MIC_ON | ref_only, "the microphone's alone");
    // device 1's AudioCtrlR is not the UEMEK's control, nor are device 2's other registers
    b.wr(reg::AUDIO_CTRL as u8, 0x3DC7, PC_AUDIO);
    b.wr2(0x16, 0xFFFF, PC_AUDIO);
    b.wr2(0x18, 0xFFFF, PC_AUDIO);
    b.wr2(0x15, 0x2C00, PC_AUDIO);
    assert_eq!(ctl(&b), ref_only);
    // the reference: the internal microphone, 20 dB, MicGainCtrl 12 (MicSel bits 11 and 10, MicGainCtrl bits 7-4)
    assert_eq!((ref_only >> 10) & 3, 3);
    assert_eq!((ref_only >> 4) & 0xF, 12);
    assert_eq!(ref_only & (audio::CODEC_ON | audio::MIC_ON | 0x4000), 0);
    b.round_trip_at_end();
}

/// On a board that records its own microphone's gain, a UEMEK's codec control follows the input and the gain the phone
/// selects: its own microphone at the board's gain is the reference, a step more or less is 1.5 dB, a headset's is
/// heard while one is in, and an input with no microphone on it is silence. The values are the 7610's own microphone's
/// (`0x15` `0x34C0`, input 3) and a headset's a step up \[C:run, S\].
#[test]
fn uemek_codec_control_follows_the_microphone_the_phone_selects() {
    use ngfxe_pmic_uem::audio;
    let mut b = uemek_bench("uemek-mic");
    let ctl = |b: &Bench| b.uem[0].codec_control();
    let (both, own) = (audio::CODEC_ON | audio::MIC_ON, 13);
    b.wr2(0x15, 0x34C0, PC_AUDIO);
    b.wr2(0x16, 0x6000 | 0x0400, PC_AUDIO);
    assert_eq!(ctl(&b), both | audio::MIC_REFERENCE, "a board that doesn't record it");
    b.uem[0].set_mic_gain(Some(own));
    assert_eq!(
        ctl(&b),
        both | audio::MIC_REFERENCE,
        "its own microphone at its own gain"
    );
    for (code, gain) in [(14, 13), (15, 14), (11, 10), (0, 0)] {
        b.wr2(0x15, 0x00C0 | code << 10, PC_AUDIO);
        assert_eq!(ctl(&b), both | 0x0C00 | gain << 4, "code {code}");
    }
    b.wr2(0x15, 0x38C0, PC_AUDIO);
    // the inputs without a headset, then with one: MIC2 at 0 and at 20 dB; none, MIC3's two and the FM receiver's stay
    // silent
    for headset in [false, true] {
        b.uem[0].set_headset(&mut b.ctx, headset);
        for (sel, want) in [
            (0, 0),
            (1, 0x0400),
            (2, 0x0800),
            (3, 0x0C00),
            (4, 0),
            (5, 0),
            (6, 0),
            (7, 0),
        ] {
            b.wr2(0x16, sel << 13 | 0x0400, PC_AUDIO);
            let want = if headset || sel == 3 { want } else { 0 };
            assert_eq!(ctl(&b), both | want | 0x00D0, "input {sel}, headset {headset}");
        }
    }
    b.round_trip_at_end();
}

/// A board that names another gain for a video clip: that one is the reference while the phone's own microphone is on
/// with no way out for a sound, and the call's in every other state, a clip with a headset in among them. The values
/// are the 6230's, by what it does: device 2's `0x15`, `0x16` and `0x17` \[C:run\].
#[test]
fn a_video_clip_has_a_gain_of_its_own() {
    use ngfxe_pmic_uem::audio::{CODEC_ON, MIC_ON, MIC_REFERENCE};
    let mut b = uemek_bench("uemek-clip");
    b.uem[0].set_headset(&mut b.ctx, true);
    // six steps of 1.5 dB below the reference: code 9 where the board's is 15
    let softer = 0x0C60;
    let states = |clip| {
        [
            ("a call", [0x3CD5, 0x64C6, 0x0FEA], CODEC_ON | MIC_ON | MIC_REFERENCE),
            (
                "a call on the loudspeaker",
                [0x24D5, 0x6339, 0x0FE3],
                CODEC_ON | MIC_ON | softer,
            ),
            ("the voice recorder", [0x3C95, 0x6484, 0x0FE6], MIC_ON | MIC_REFERENCE),
            (
                "a video clip's first moments",
                [0x24D5, 0x6339, 0x0FE6],
                CODEC_ON | MIC_ON | clip,
            ),
            ("a video clip", [0x2495, 0x6339, 0x0FE6], MIC_ON | clip),
            // four steps lower
            (
                "a loud voice in a clip",
                [0x1495, 0x6339, 0x0FE6],
                MIC_ON | (clip - 0x0040),
            ),
            ("a clip with a headset in", [0x3C95, 0x4084, 0x0FEE], MIC_ON | 0x08C0),
            ("the clip played", [0x2455, 0x6339, 0x0FE3], CODEC_ON | softer),
        ]
    };
    b.uem[0].set_mic_gain(Some(15));
    for (own, clip) in [(None, softer), (Some(9), MIC_REFERENCE)] {
        b.uem[0].set_clip_gain(own);
        for (what, regs, want) in states(clip) {
            for (r, v) in (0x15..).zip(regs) {
                b.wr2(r, v, PC_AUDIO);
            }
            assert_eq!(b.uem[0].codec_control(), want, "{what}, the clip's gain {own:?}");
        }
    }
    b.round_trip_at_end();
}

/// The phone listens to a microphone in a call, a voice memo and a clip, whether or not its board records its own
/// microphone's gain, and not with its radio on the loudspeaker, whose sound comes in at MIC3 through the same
/// converter, nor to a headset, by the receiver's own input. The values are the 6230's and the 5140's: device 2's
/// `0x15` and `0x16` \[C:run\].
#[test]
fn a_radio_is_no_microphone_on_the_uemek() {
    let mut b = uemek_bench("uemek-listens");
    for gain in [None, Some(15)] {
        b.uem[0].set_mic_gain(gain);
        for (what, [r15, r16], want) in [
            ("a call", [0x3CD5, 0x64C6], true),
            ("a call on the loudspeaker", [0x24D5, 0x6339], true),
            ("the voice recorder", [0x3C95, 0x6484], true),
            ("a clip with a headset in", [0x3C95, 0x4084], true),
            ("the clip played", [0x2455, 0x6339], false),
            ("the radio on the loudspeaker", [0x38C0, 0x80E7], false),
            ("the radio on a headset", [0x3880, 0xF8C6], false),
        ] {
            b.wr2(0x15, r15, PC_AUDIO);
            b.wr2(0x16, r16, PC_AUDIO);
            assert_eq!(b.uem[0].microphone_on(), want, "{what}, the gain {gain:?}");
        }
    }
    b.round_trip_at_end();
}

/// The FM receiver's route (`Uem::fm_route`): on the UEMEK, device 2's `0x16` selecting input 7 as 3.17 sets it while
/// its radio plays, and no other input (the idle's 2, a call's 3, the loop's 0); on the UEM, `AudioCtrlR` with bits
/// 13-8 clear as 06.34 sets it, and not a call's or the idle's values. Device 1's `AudioCtrlR` is not the UEMEK's
/// route.
#[test]
fn the_fm_route_is_the_radio_s_settings() {
    use ngfxe_pmic_uem::reg;
    let mut b = uemek_bench("uemek-fm");
    let on = |b: &Bench| b.uem[0].fm_route();
    for (v, want) in [
        (0x59CE, false),
        (0xF9CE, true),
        (0xF8C6, true),
        (0x6339, false),
        (0x0339, false),
        (0x59CE, false),
    ] {
        b.wr2(0x16, v, PC_AUDIO);
        assert_eq!(on(&b), want, "0x16 = {v:#06X}");
    }
    b.wr(reg::AUDIO_CTRL as u8, 0x00DC, PC_AUDIO);
    assert!(!on(&b), "device 1's AudioCtrlR is no route of the UEMEK's");
    b.round_trip_at_end();
    let mut u = Bench::with_backend(Backend::UemkEdge, "uem-fm", 1, false);
    let on = |b: &Bench| b.uem[0].fm_route();
    for (v, want) in [
        (0x1BDC, false),
        (0x3BDC, false),
        (0x30DC, false),
        (0x00DC, true),
        (0x00D9, true),
        (0x1BDC, false),
        (0x30DF, false),
    ] {
        u.wr(reg::AUDIO_CTRL as u8, v, PC_AUDIO);
        assert_eq!(on(&u), want, "AudioCtrlR = {v:#06X}");
    }
    u.round_trip_at_end();
}

#[test]
fn uemek_power_on_reset_clears_device_2_and_keeps_its_inputs() {
    let mut b = uemek_bench("uemek-reset");
    b.uem[0].set_adc(14, 0x0300);
    for r in [0x07u8, 0x09, 0x15, 0x16, 0x18, 0x19, 0x1A] {
        b.wr2(r, 0x00FF, PC_AUDIO);
    }
    b.uem[0].reset(ResetKind::PowerOn, &mut b.ctx);
    b.drain();
    assert_eq!(b.uem[0].uemek().unwrap().reg, [0; NREGS]);
    assert_eq!(b.uem[0].adc_read(14), 0x0300);
    assert_eq!(
        b.rd(0x00, PC_VERSION),
        0x0190,
        "VersionR is the part's, not a register's"
    );
    b.uem[0].reset(ResetKind::Purx, &mut b.ctx);
    b.uem[0].reset(ResetKind::Block, &mut b.ctx);
    b.drain();
    b.round_trip_at_end();
}

#[test]
fn uemek_state_is_a_section_of_its_own() {
    let mut a = uemek_bench("uemek-state-a");
    let mut b = uemek_bench("uemek-state-b");
    a.uem[0].set_adc(14, 0x0201);
    a.uem[0].set_adc(15, 0x0102);
    a.wr2(0x1A, 0x0025, PC_LIGHT);
    a.wr2(0x07, 0x80, PC_LIGHT);
    a.wr2(0x19, 0x1000, PC_AD_READ);
    let _ = convert(&mut a, 8);
    let _ = convert(&mut a, 14);
    // the UEM's own section is the UEMK's: the same 745 bytes, its version 2
    let s = round_trip_bytes("uem", &mut a.uem[0], &mut b.uem[0]);
    assert_eq!(s.len(), 745);
    assert_eq!(ngfxe_pmic_uem::STATE_VERSION, 2);
    // the UEMEK's own: 32 registers, two inputs, six counters
    let e = round_trip_bytes(
        "uem.uemek",
        a.uem[0].uemek_mut().expect("a UEMEK"),
        b.uem[0].uemek_mut().expect("a UEMEK twin"),
    );
    assert_eq!(e.len(), 32 * 2 + 2 * 2 + 6 * 8);
    assert_eq!(b.uem[0].uemek(), a.uem[0].uemek());
    assert_eq!(b.uem[0].lights(), a.uem[0].lights());
    assert_eq!(b.uem[0].adc_read(15), 0x0102);
    assert_eq!(uemek::SECTION.name, "uem");
    assert_eq!(uemek::SECTION.sub, "uemek");
    assert_eq!(uemek::SECTION.version, uemek::STATE_VERSION);
    // the report has its line
    let mut r = String::new();
    a.uem[0].report(&mut r).unwrap();
    assert!(r.contains("uem-2     device 2: reads 0 writes 3"), "{r}");
    let mut r = String::new();
    let mut k = Bench::new("uemk-report", 1, false);
    k.uem[0].report(&mut r).unwrap();
    assert!(!r.contains("uem-2"), "{r}");
    a.round_trip_at_end();
    k.round_trip_at_end();
}
