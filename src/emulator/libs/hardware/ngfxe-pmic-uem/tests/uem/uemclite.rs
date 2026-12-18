// SPDX-License-Identifier: MPL-2.0

//! The UEM's device tests: the UEMCLite, driven as the Nokia 1600's 7.02 drives it. Its identity, its own registers,
//! the one-second charge PWM, the battery's sample in a burst, and a clock that lives as long as the battery is in.

use super::*;

use ngfxe_emu_core::Ctx;
use ngfxe_pmic_uem::{ADC_CH_VBAT, ChargeSwitch, UEMCLITE_MODE_NAMES, UEMCLITE_REGS, UemPorts};

// Call sites in the 1600's 7.02, so a diagnostic points at the firmware behind the check.
const PC_PWM: u32 = 0x0110_5420;
const PC_SAMPLE_ARM: u32 = 0x0110_179C;
const PC_SAMPLE_READ: u32 = 0x0112_FDF2;
const PC_CORE_VOLTAGE: u32 = 0x0105_BCC6;
const PC_OFF: u32 = 0x0110_5002;
const PC_AD_READ: u32 = 0x0110_176E;

fn lite(name: &'static str) -> Bench {
    Bench::with_backend(Backend::UemcLite, name, 1, true)
}

#[test]
fn uemclite_identity() {
    let k = Backend::UemcLite;
    assert_eq!((k.name(), k.model_key()), ("UEMCLite", "uemclite"));
    assert_eq!(Backend::from_model_key("uemclite"), Some(k));
    assert_eq!(k.second_device(), None);
    assert_eq!(k.adc_slots(), ADC_CHANNELS);
    assert_eq!(k.version_r(), 0, "what the part answers is not known");
    assert!(!k.has_backup_battery());
    // five modes, and no backup or protection among them
    assert_eq!(k.power_mode_names(), UEMCLITE_MODE_NAMES);
    assert_eq!(k.state_name(mode::PWR_ON), Some("ACTIVE"));
    assert_eq!(k.state_name(mode::NO_SUPPLY), Some("NO_SUPPLY"));
    assert_eq!(k.state_name(mode::PWR_OFF), Some("PWR_OFF"));
    assert_eq!(
        (k.state_name(mode::BACK_UP), k.state_name(mode::PROTECTION)),
        (None, None)
    );
    for b in [Backend::UemkEdge, Backend::Uemek, Backend::Uem44] {
        assert_eq!(b.sample_reg(), None);
        for m in 0..mode::COUNT {
            assert_eq!(b.state_name(m), Some(b.power_mode_names()[usize::from(m)]));
        }
        assert_eq!(b.state_name(mode::COUNT), None);
    }
}

/// The register file is the UEMK's slot for slot but for `DriverR`, which the part does not have.
#[test]
fn uemclite_register_map() {
    assert_eq!(UEMCLITE_REGS.slots.len(), NREGS);
    for r in 0..NREGS as u32 {
        let (own, uemk) = (UEMCLITE_REGS.name_at(r << 1), UEMK_EDGE_REGS.name_at(r << 1));
        match r {
            0x10 => assert_eq!((own, uemk), (None, Some("DriverR"))),
            0x19 => assert_eq!((own, uemk), (Some("CBCtrlR/ADCSmpR"), Some("CBCtrlR"))),
            0x1C => assert_eq!((own, uemk), (Some("CBCtrl4R/SecR2R"), Some("SecR2R"))),
            _ => assert_eq!(own, uemk, "register {r:#04x}"),
        }
    }
    let mut b = lite("uemclite-map");
    // the core voltage's bit, a read-modify-write of the driver's own copy: a store
    b.wr(0x1C, 0x0040, PC_CORE_VOLTAGE);
    assert_eq!(b.uem[0].reg[0x1C], 0x0040);
    assert_eq!(b.rd(0x1C, PC_CORE_VOLTAGE), 0, "the read side is another register");
    // the buzzer's word with its switch
    b.wr(0x18, 0x4833, PC_PWM);
    assert_eq!(b.rd(0x18, PC_PWM), 0x4833);
    // the absent DriverR keeps nothing
    b.wr(0x10, 0x00FF, PC_PWM);
    assert_eq!((b.uem[0].reg[0x10], b.rd(0x10, PC_PWM)), (0, 0));
    // a conversion: the read routine's channel and start, the ten bits back
    b.uem[0].set_adc(ADC_CH_BSI, 0x01E3);
    b.wr(
        0x19,
        u32::from(CBCTRL_START) | u32::from(ADC_CH_BSI) << CBCTRL_CH_SHIFT,
        PC_AD_READ,
    );
    assert_eq!(b.rd(0x1A, PC_AD_READ) & u32::from(ADC_MASK), 0x01E3);
    b.round_trip_at_end();
}

/// The charge switch on this part: `CharPWMR` is the share of each second it conducts whenever the PWM is on, with no
/// bit for the rate, and each second's start is an event.
#[test]
fn uemclite_charges_by_the_second() {
    let mut b = lite("uemclite-charge");
    let t0 = b.ctx.now;
    b.uem[0].set_charger(&mut b.ctx, &mut (), true);
    b.wr(0x0E, 0x0080, PC_PWM);
    b.wr(0x0D, u32::from(cha::PWM), PC_PWM);
    let on = |b: &Bench, at: u64| b.uem[0].charge_switch(at);
    let half = ChargeSwitch {
        closed: true,
        avg_q8: 129,
        powered_on: true,
    };
    assert_eq!(on(&b, t0), half);
    assert_eq!(on(&b, t0 + TPS / 4), half);
    assert!(!on(&b, t0 + TPS * 3 / 4).closed);
    b.ctx.now = t0 + TPS;
    b.uem[0].tick_charger(&mut b.ctx);
    b.drain();
    assert_eq!(b.uem[0].n_pwm_cycles, 1);
    assert_eq!(u32::from(b.uem[0].int_raw1) & int::PWM_CYCLE, int::PWM_CYCLE);
    // the UEMK without its 1 Hz bit conducts all the time
    let mut k = Bench::new("uemk-charge", 1, true);
    k.uem[0].set_charger(&mut k.ctx, &mut (), true);
    k.wr(0x0E, 0x0080, PC_PWM);
    k.wr(0x0D, u32::from(cha::PWM), PC_PWM);
    assert_eq!(k.uem[0].charge_switch(TPS * 3 / 4).avg_q8, 256);
    // off
    b.wr(0x0D, 0, PC_PWM);
    assert!(!on(&b, b.ctx.now).closed);
    b.round_trip_at_end();
}

/// A live battery: answers channel 12 with its own reading.
struct Cell(u16);

impl UemPorts for Cell {
    fn adc_input(&mut self, _: &Ctx, channel: u8, stored: u16, _: ChargeSwitch) -> u16 {
        if channel == ADC_CH_VBAT { self.0 } else { stored }
    }
}

/// The battery's sample in a transmitted burst: armed by `ADCSDR`, read back from the read side of 0x19, 0 until it is
/// taken.
#[test]
fn uemclite_samples_the_battery_in_a_burst() {
    let mut b = lite("uemclite-sample");
    b.uem[0].set_adc(ADC_CH_VBAT, 0x0312);
    assert_eq!(b.rd(0x19, PC_SAMPLE_READ), 0, "none taken yet");
    b.wr(0x09, 8, PC_SAMPLE_ARM);
    b.wr(0x19, 0x0100, PC_SAMPLE_ARM);
    assert_eq!(b.rd(0x19, PC_SAMPLE_READ), 0, "armed, no burst yet");
    b.uem[0].tx_burst(b.ctx.now);
    b.ctx.now += u64::from(adc_sample_delay_us(8)) * TPS / 1_000_000;
    b.uem[0].tick_adc(&mut b.ctx);
    b.drain();
    assert_eq!(b.rd(0x09, PC_SAMPLE_ARM), 0, "taken");
    assert_eq!(b.rd(0x19, PC_SAMPLE_READ), 0x0312);
    // a live source answers, as for a conversion
    let t = support::xfer(0x19, PC_SAMPLE_READ);
    let v = b.uem[0].cbus_read(&mut b.ctx, &mut b.sink, &mut Cell(0x02A0), &t);
    assert_eq!(v, 0x02A0);
    // the next arming hides it until it is taken
    b.wr(0x09, 8, PC_SAMPLE_ARM);
    assert_eq!(b.rd(0x19, PC_SAMPLE_READ), 0);
    b.round_trip_at_end();
}

/// The clock runs on while the phone is off with its battery in, and starts anew when the battery is put in: the part
/// has no backup cell. On the UEMK it survives both.
#[test]
fn uemclite_s_clock_lives_with_the_battery() {
    for (backend, kept) in [(Backend::UemcLite, false), (Backend::UemkEdge, true)] {
        let mut b = Bench::with_backend(backend, "uemclite-clock", 1, true);
        let now = b.ctx.now;
        b.uem[0].set_rtc(now, 7, 41, 3);
        // off by the firmware, an hour passes, on by the key
        b.wr(0x12, 0, PC_OFF);
        assert_eq!(b.uem[0].power_mode(), mode::PWR_OFF);
        b.ctx.now += 3600 * TPS;
        b.uem[0].power_key(&mut b.ctx, true);
        b.ctx.now = purx_at(b.ctx.now);
        assert!(b.uem[0].power_tick(&mut b.ctx, &mut ()));
        b.drain();
        assert_eq!(b.uem[0].rtc_now(b.ctx.now), (8, 41, 3), "{backend:?}");
        // the battery out and in again
        b.uem[0].reset(ResetKind::PowerOn, &mut b.ctx);
        b.drain();
        let back = if kept { (8, 41, 3) } else { (0, 0, 0) };
        assert_eq!(b.uem[0].rtc_now(b.ctx.now), back, "{backend:?}");
        // a saved clock put back is the phone's, its battery in
        let now = b.ctx.now;
        let saved = RtcState {
            seconds: 12 * 3600,
            mar: 30,
            har: 6,
            cal: 0xC0,
        };
        b.uem[0].rtc_restore(now, &saved);
        assert_eq!(b.uem[0].rtc_now(now), (12, 0, 0));
        assert_eq!(b.uem[0].alarm_armed(now), Some(18 * 3600 + 30 * 60));
        b.round_trip_at_end();
    }
}
