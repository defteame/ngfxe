// SPDX-License-Identifier: MPL-2.0

//! The UEM's device tests: power off and back on by each cause, the charger and the charge switch, the accessories.

use super::*;

use ngfxe_emu_core::{PowerMode, PowerWake};

#[test]
fn test_uem_power_on_by_key() {
    let mut b = Bench::new("power-on-key", 1, true);
    b.uem[0].connect_int(UEMINT_SRC);
    assert_eq!(b.uem[0].power_mode(), mode::PWR_ON);
    assert_eq!(b.uem[0].on_cause_str(), "the battery");
    let now = b.ctx.now;
    b.uem[0].set_rtc(now, 12, 0, 0);
    b.wr(0x08, 0x08, PC_UEM_INIT); // SUGR: VSIM on
    b.wr(0x12, 0x00, PC_WDOG_KICK); // the switch-off
    assert_eq!(b.uem[0].power_mode(), mode::PWR_OFF);
    assert_eq!(b.uem[0].power_state(), PowerMode::Off);
    assert_eq!(
        b.uem[0].power_wake(b.ctx.now, |s| s),
        PowerWake::Never,
        "no alarm armed"
    );
    assert!(b.uem[0].purx());
    assert!(!b.uem[0].wd_armed);
    // Off, a press is a power-on trigger.
    b.ctx.now += 5 * TPS;
    b.uem[0].power_key(&mut b.ctx, true);
    b.drain();
    assert_eq!(b.uem[0].power_mode(), mode::RESET);
    assert_eq!(b.uem[0].int_raw1, 0);
    assert!(b.uem[0].purx());
    // 240.5 ms to PURX release, exactly.
    let rel = purx_at(b.ctx.now);
    // as the machine reads it: the sequence, ending at the release (in the ticks it is handed)
    assert_eq!(b.uem[0].power_state(), PowerMode::PowerUp);
    assert_eq!(
        b.uem[0].power_wake(b.ctx.now, |s| s * 3),
        PowerWake::Sequence(Time(rel * 3))
    );
    b.ctx.now = rel - 1;
    assert!(!b.uem[0].power_tick(&mut b.ctx, &mut ()));
    assert!(b.uem[0].purx());
    b.ctx.now = rel;
    assert!(b.uem[0].power_tick(&mut b.ctx, &mut ()));
    assert!(!b.uem[0].power_tick(&mut b.ctx, &mut ()), "once");
    b.drain();
    let u = &b.uem[0];
    assert_eq!(u.power_mode(), mode::PWR_ON);
    assert_eq!(u.power_state(), PowerMode::On);
    assert!(!u.purx());
    assert_eq!(u.on_cause_str(), "the power key");
    // The register file as from power-on (VSIM off), the watchdog at its longest, the press latched, masked.
    assert_eq!(u.reg[0x08], 0);
    assert!(u.wd_armed);
    assert_eq!(u.wd_timeout_s, WDR_RESET);
    assert_eq!(u32::from(u.int_raw1), int::PWRONX);
    assert_eq!(b.rd(0x15, PC_UEM_ISR), 0);
    assert!(!b.sink.level);
    assert_eq!(
        b.rd(0x1F, PC_PWRKEY_Q) & u32::from(STATUS_PWRONX),
        u32::from(STATUS_PWRONX)
    );
    // The backup domain ran through it all: 12:00:05.24.
    assert_eq!(b.uem[0].rtc_now(b.ctx.now), (12, 0, 5));
    assert_eq!(b.uem[0].n_power_offs, 1);
    assert_eq!(b.uem[0].n_power_ons, 1);
    // A key held through a switch-off is not a new press.
    b.wr(0x12, 0x00, PC_WDOG_KICK);
    b.uem[0].power_key(&mut b.ctx, true);
    assert_eq!(b.uem[0].power_mode(), mode::PWR_OFF);
    b.uem[0].power_key(&mut b.ctx, false);
    assert_eq!(b.uem[0].power_mode(), mode::PWR_OFF);
    b.uem[0].power_key(&mut b.ctx, true);
    assert_eq!(b.uem[0].power_mode(), mode::RESET);
    // A second trigger inside the sequence does not restart it.
    let rel2 = purx_at(b.ctx.now);
    b.ctx.now += 100;
    b.uem[0].power_key(&mut b.ctx, false);
    b.uem[0].power_key(&mut b.ctx, true);
    b.drain();
    assert_eq!(b.uem[0].purx_release_at, rel2);
    // A starvation with the destructive watchdog is the same power-off, cause aside.
    b.ctx.now = rel2;
    assert!(b.uem[0].power_tick(&mut b.ctx, &mut ()));
    b.ctx.now += u64::from(WDR_RESET) * TPS;
    b.uem[0].wdog_service(&mut b.ctx, &mut ());
    b.drain();
    assert_eq!(b.uem[0].power_mode(), mode::PWR_OFF);
    assert!(b.uem[0].off_cause_str().contains("starved"), "a starvation must say so");
    b.round_trip_at_end();
}

#[test]
fn test_uem_alarm_powers_on() {
    let mut b = Bench::new("alarm-on", 1, true);
    let now = b.ctx.now;
    b.uem[0].set_rtc(now, 6, 59, 50);
    // "No alarm" is an hour that never comes: 30:00.
    b.wr(0x02, 0x00, PC_ALARM_SET);
    b.wr(0x03, 30, PC_ALARM_SET);
    assert_eq!(b.uem[0].alarm_armed(b.ctx.now), None);
    assert_eq!(b.uem[0].alarm_next(b.ctx.now), None);
    // Nor is a pending counter load.
    b.wr(0x03, 0x87, PC_ALARM_SET);
    assert_eq!(b.uem[0].alarm_armed(b.ctx.now), None);
    // 07:00, ten seconds away.
    b.wr(0x03, 7, PC_ALARM_SET);
    assert_eq!(b.uem[0].alarm_armed(b.ctx.now), Some(10));
    let at = b.uem[0].alarm_next(b.ctx.now).unwrap();
    assert_eq!(at, b.ctx.now + 10 * TPS);
    b.wr(0x12, 0x00, PC_WDOG_KICK); // switched off
    b.ctx.now = at - 1;
    b.uem[0].rtc_events(&mut b.ctx);
    b.drain();
    assert_eq!(b.uem[0].power_mode(), mode::PWR_OFF);
    assert_eq!(b.uem[0].int_raw1, 0, "off: nothing latches");
    // 07:00:00: the fourth power-on trigger.
    b.ctx.now = at;
    b.uem[0].rtc_events(&mut b.ctx);
    b.drain();
    assert_eq!(b.uem[0].power_mode(), mode::RESET);
    assert_eq!(b.uem[0].on_cause_str(), "the RTC alarm");
    b.ctx.now = purx_at(at);
    assert!(b.uem[0].power_tick(&mut b.ctx, &mut ()));
    b.drain();
    assert_eq!(u32::from(b.uem[0].int_raw1), int::RTC_ALARM);
    assert_eq!(b.rd(0x15, PC_UEM_ISR), 0);
    b.wr(0x16, 0xFFF7, PC_UEM_ISR);
    assert_eq!(b.rd(0x15, PC_UEM_ISR), int::RTC_ALARM);
    b.wr(0x16, 0xFFFF, PC_UEM_ISR);
    // The alarm registers are the backup domain's: tomorrow's 07:00 is armed again.
    assert_eq!(b.uem[0].alarm_armed(b.ctx.now), Some(86_400));
    b.round_trip_at_end();
}

#[test]
fn test_uem_charger() {
    let mut b = Bench::new("charger", 1, true);
    b.uem[0].connect_int(UEMINT_SRC);
    b.uem[0].vchar_present = 0x0174;
    b.uem[0].vchar_absent = 0x0002;
    b.uem[0].set_charger(&mut b.ctx, &mut (), false);
    b.drain();
    assert_eq!(b.uem[0].adc_read(ADC_CH_VCHAR), 0x0002);
    assert_eq!(b.uem[0].int_raw1, 0, "not a change: no event");
    // In, while on: the level, VCHAR, and UEMID1R bit 4.
    b.wr(0x16, 0xFFEF, PC_EM_HANDLER); // unmask EM
    b.uem[0].set_charger(&mut b.ctx, &mut (), true);
    b.drain();
    assert_eq!(
        b.rd(0x1F, PC_PWRKEY_Q) & u32::from(STATUS_CHARGER),
        u32::from(STATUS_CHARGER)
    );
    assert_eq!(b.uem[0].adc_read(ADC_CH_VCHAR), 0x0174);
    assert_eq!(b.rd(0x15, PC_UEM_ISR), int::EM);
    assert_eq!(b.uem[0].int_raw2, 0);
    assert!(b.sink.level);
    b.wr(0x15, int::EM, PC_EM_HANDLER);
    assert!(!b.sink.level);
    // Out: the same source, on the other edge.
    b.uem[0].set_charger(&mut b.ctx, &mut (), false);
    b.drain();
    assert!(b.sink.level);
    assert_eq!(b.rd(0x1F, PC_PWRKEY_Q) & u32::from(STATUS_CHARGER), 0);
    assert_eq!(b.uem[0].adc_read(ADC_CH_VCHAR), 0x0002);
    assert_eq!(b.uem[0].n_int_events[4], 2);
    b.wr(0x15, int::EM, PC_EM_HANDLER);
    assert!(!b.sink.level);
    // Off, a charger going in powers the phone up.
    b.wr(0x12, 0x00, PC_WDOG_KICK);
    b.uem[0].set_charger(&mut b.ctx, &mut (), true);
    assert_eq!(b.uem[0].power_mode(), mode::RESET);
    assert_eq!(b.uem[0].on_cause_str(), "the charger");
    b.ctx.now = purx_at(b.ctx.now);
    assert!(b.uem[0].power_tick(&mut b.ctx, &mut ()));
    assert_eq!(u32::from(b.uem[0].int_raw1), int::EM, "its event, for the MCU");
    assert_eq!(b.uem[0].int_raw2, 0);
    // A phone that goes off with a charger still in starts its power-up sequence again at once.
    b.wr(0x12, 0x00, PC_WDOG_KICK);
    assert_eq!(b.uem[0].power_mode(), mode::RESET);
    assert_eq!(b.uem[0].n_power_offs, 2);
    b.ctx.now = purx_at(b.ctx.now);
    assert!(b.uem[0].power_tick(&mut b.ctx, &mut ()));
    assert_eq!(b.uem[0].on_cause_str(), "the charger");
    b.round_trip_at_end();
}

/// One conversion the way `hw_ad_read` does it.
fn adc_convert(b: &mut Bench, ch: u8) -> u16 {
    b.wr(
        0x19,
        (u32::from(ch) << CBCTRL_CH_SHIFT) | u32::from(CBCTRL_START),
        PC_HW_AD_READ,
    );
    (b.rd(0x1A, PC_HW_AD_READ) & u32::from(ADC_MASK)) as u16
}

#[test]
fn test_uem_charge_switch() {
    let mut b = Bench::new("charge-switch", 1, true);
    b.uem[0].ichar_on = 0x0180;
    b.uem[0].ichar_off = 0x0004;
    // No charger: open, and ICHAR reads the no-charger value.
    b.wr(0x0D, u32::from(cha::PWM), PC_PWM_SET); // 32 Hz, on
    let sw = b.uem[0].charge_switch(b.ctx.now);
    assert!(!sw.closed);
    assert_eq!(sw.avg_q8, 0);
    assert_eq!(adc_convert(&mut b, ADC_CH_ICHAR), 0x0004);
    // A charger in, 32 Hz: "full on".
    b.uem[0].set_charger(&mut b.ctx, &mut (), true);
    b.wr(0x0E, 0x01, PC_PWM_SET);
    let sw = b.uem[0].charge_switch(b.ctx.now);
    assert!(sw.closed);
    assert_eq!(sw.avg_q8, 256);
    assert_eq!(adc_convert(&mut b, ADC_CH_ICHAR), 0x0180);
    // Forced open, and software PWM off.
    b.wr(0x0D, u32::from(cha::PWM | cha::SWOFF), PC_PWM_SET);
    assert!(!b.uem[0].charge_switch(b.ctx.now).closed);
    assert_eq!(adc_convert(&mut b, ADC_CH_ICHAR), 0x0004);
    b.wr(0x0D, 0x00, PC_PWM_SET);
    assert!(!b.uem[0].charge_switch(b.ctx.now).closed);
    // 1 Hz at duty 0x80.
    b.wr(0x0E, 0x80, PC_PWM_SET);
    b.wr(0x0D, u32::from(cha::PWM | cha::HZ1), PC_PWM_SET);
    let t0 = b.ctx.now;
    let sw = b.uem[0].charge_switch(b.ctx.now);
    assert!(sw.closed);
    assert_eq!(sw.avg_q8, 129);
    b.ctx.now = t0 + TPS * 4 / 10;
    assert!(b.uem[0].charge_switch(b.ctx.now).closed);
    assert_eq!(adc_convert(&mut b, ADC_CH_ICHAR), 0x0180);
    b.ctx.now = t0 + TPS * 6 / 10;
    assert!(!b.uem[0].charge_switch(b.ctx.now).closed);
    assert_eq!(adc_convert(&mut b, ADC_CH_ICHAR), 0x0004);
    b.uem[0].tick_charger(&mut b.ctx);
    b.drain();
    assert_eq!(u32::from(b.uem[0].int_raw1) & int::PWM_CYCLE, 0, "not yet");
    b.ctx.now = t0 + TPS;
    b.uem[0].tick_charger(&mut b.ctx);
    b.drain();
    assert_eq!(u32::from(b.uem[0].int_raw1) & int::PWM_CYCLE, int::PWM_CYCLE);
    assert!(b.uem[0].charge_switch(b.ctx.now).closed, "next on-phase");
    assert_eq!(b.uem[0].n_pwm_cycles, 1);
    // A new duty keeps the cycle running; the cycles are events, one a second.
    b.wr(0x15, int::PWM_CYCLE, PC_PWM_SET);
    b.wr(0x0E, 0xF5, PC_PWM_SET);
    b.ctx.now = t0 + 3 * TPS + 1;
    b.uem[0].tick_charger(&mut b.ctx);
    b.drain();
    assert_eq!(b.uem[0].n_pwm_cycles, 2);
    assert_eq!(b.uem[0].pwm_next, t0 + 4 * TPS);
    // 0xFF is 100 %.
    b.wr(0x0E, 0xFF, PC_PWM_SET);
    b.ctx.now = t0 + 3 * TPS + TPS - 1;
    let sw = b.uem[0].charge_switch(b.ctx.now);
    assert!(sw.closed);
    assert_eq!(sw.avg_q8, 256);
    // At 1 Hz the bit that forces the switch open does nothing: an empty phone charges with it still set.
    b.wr(0x0D, u32::from(cha::PWM | cha::SWOFF | cha::HZ1), PC_PWM_SET);
    let sw = b.uem[0].charge_switch(b.ctx.now);
    assert!(sw.closed);
    assert_eq!(sw.avg_q8, 256);
    // Off, the switch is open whatever the registers held.
    b.wr(0x12, 0x00, PC_WDOG_KICK);
    assert!(!b.uem[0].charge_switch(b.ctx.now).closed);
    b.round_trip_at_end();
}

#[test]
fn test_uem_accessories() {
    let mut b = Bench::new("accessories", 1, true);
    {
        let u = &mut b.uem[0];
        u.headset_in = 0x0000;
        u.headset_out = 0x03F0;
        u.hook_open = 0x03F5;
        u.hook_up = 0x0296;
        u.hook_down = 0x0195;
    }
    b.uem[0].set_headset(&mut b.ctx, false);
    b.uem[0].set_hook(&mut b.ctx, false);
    b.drain();
    assert_eq!(b.uem[0].int_raw1, 0, "levels, no change: no event");
    assert_eq!(adc_convert(&mut b, 5), 0x03F0);
    assert_eq!(adc_convert(&mut b, ADC_CH_HOOK), 0x03F5);
    assert!(adc_convert(&mut b, 5) > 0x27F);
    assert!(adc_convert(&mut b, ADC_CH_HOOK) > 0x200);
    // No headset, no button.
    b.uem[0].set_hook(&mut b.ctx, true);
    assert!(!b.uem[0].hook_pressed);
    assert_eq!(b.uem[0].int_raw1, 0);
    assert_eq!(adc_convert(&mut b, ADC_CH_HOOK), 0x03F5);
    // A headset in.
    b.uem[0].set_headset(&mut b.ctx, true);
    assert_eq!(u32::from(b.uem[0].int_raw1), int::HEAD);
    assert_eq!(adc_convert(&mut b, 5), 0x0000);
    assert!(adc_convert(&mut b, 5) <= 0x27F);
    assert_eq!(adc_convert(&mut b, ADC_CH_HOOK), 0x0296);
    assert!(
        adc_convert(&mut b, ADC_CH_HOOK) > 0x200,
        "a headset's button at rest must not read as held"
    );
    b.wr(0x15, int::HEAD, PC_HEAD_ISR);
    // Its button.
    b.uem[0].set_hook(&mut b.ctx, true);
    assert_eq!(u32::from(b.uem[0].int_raw1), int::HOOK);
    assert_eq!(adc_convert(&mut b, ADC_CH_HOOK), 0x0195);
    assert!(adc_convert(&mut b, ADC_CH_HOOK) <= 0x200);
    b.uem[0].set_hook(&mut b.ctx, false);
    assert_eq!(adc_convert(&mut b, ADC_CH_HOOK), 0x0296);
    assert_eq!(b.uem[0].n_int_events[14], 2);
    b.uem[0].set_headset(&mut b.ctx, false);
    assert_eq!(adc_convert(&mut b, 5), 0x03F0);
    assert_eq!(adc_convert(&mut b, ADC_CH_HOOK), 0x03F5);
    assert_eq!(b.uem[0].n_int_events[13], 2);
    assert_eq!(b.uem[0].n_int_events[14], 2);
    // Pulled out with the button held.
    b.uem[0].set_headset(&mut b.ctx, true);
    b.uem[0].set_hook(&mut b.ctx, true);
    b.uem[0].set_headset(&mut b.ctx, false);
    assert!(!b.uem[0].hook_pressed);
    assert_eq!(adc_convert(&mut b, ADC_CH_HOOK), 0x03F5);
    assert_eq!(b.uem[0].n_int_events[14], 4);
    // The SIM taken out.
    b.uem[0].int_raw1 = 0;
    b.uem[0].set_sim_card(&mut b.ctx, true);
    assert_eq!(u32::from(b.uem[0].int_raw1), int::SIM);
    assert_eq!(b.rd(0x1F, PC_SIM_ISR) & 0x0004, 0x0004);
    b.uem[0].int_raw1 = 0;
    b.uem[0].set_sim_card(&mut b.ctx, false);
    assert_eq!(u32::from(b.uem[0].int_raw1), int::SIM);
    assert_eq!(b.rd(0x1F, PC_SIM_ISR) & 0x0004, 0);
    // Off, the lines still move but nothing latches.
    b.wr(0x12, 0x00, PC_WDOG_KICK);
    b.uem[0].set_headset(&mut b.ctx, true);
    b.uem[0].set_sim_card(&mut b.ctx, true);
    assert_eq!(b.uem[0].int_raw1, 0);
    assert_eq!(b.uem[0].adc[5], 0x0000);
    assert!(b.uem[0].sim_card_det);
    b.round_trip_at_end();
}
