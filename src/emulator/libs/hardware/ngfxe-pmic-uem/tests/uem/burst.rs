// SPDX-License-Identifier: MPL-2.0

//! The UEM's device tests: the ADC's sample in a transmitted burst, and the state round trips.

use super::*;

#[test]
fn test_uem_tx_burst_sample() {
    let mut b = Bench::new("tx-burst", 1, true);
    b.uem[0].connect_int(UEMINT_SRC);
    assert_eq!(adc_sample_delay_us(8), 459, "it asks 500 us");
    assert_eq!(adc_sample_delay_us(2), 93);
    assert_eq!(adc_sample_delay_us(255), 15_526);
    assert_eq!(adc_sample_delay_us(1), 32);
    assert_eq!((500 - 93) / 61 + 2, 8);
    // A burst with nothing armed is counted and changes nothing.
    b.uem[0].tx_burst(b.ctx.now);
    assert_eq!(b.uem[0].n_tx_bursts, 1);
    assert_eq!(b.uem[0].adc_sample_at, u64::MAX);
    // The monitor arms it.
    b.wr(0x09, 8, PC_AD_SAMPLE_SET);
    b.wr(0x15, int::ADC, PC_EM_SAMPLE);
    b.wr(0x16, 0xFFFF & !int::ADC, PC_EM_SAMPLE);
    assert_eq!(b.rd(0x09, PC_AD_SAMPLE_SET), 8, "pending");
    // No burst, no sample.
    b.ctx.now += 2000;
    b.uem[0].tick_adc(&mut b.ctx);
    b.drain();
    assert_eq!(b.uem[0].n_adc_samples, 0);
    assert!(!b.sink.level);
    // A burst: the sample falls 459 us into it.
    let t0 = b.ctx.now;
    b.uem[0].tx_burst(t0);
    assert_eq!(b.uem[0].adc_sample_at, t0 + 459);
    b.uem[0].tx_burst(t0 + 100); // one sample per arming
    assert_eq!(b.uem[0].adc_sample_at, t0 + 459);
    b.ctx.now = t0 + 458;
    b.uem[0].tick_adc(&mut b.ctx);
    assert_eq!(b.uem[0].n_adc_samples, 0);
    b.ctx.now = t0 + 459;
    b.uem[0].tick_adc(&mut b.ctx);
    b.drain();
    assert_eq!(b.uem[0].n_adc_samples, 1);
    assert!(b.sink.level);
    assert_eq!(b.rd(0x15, PC_EM_SAMPLE) & int::ADC, int::ADC);
    assert_eq!(b.rd(0x09, PC_AD_SAMPLE_SET), 0, "taken");
    assert_eq!(b.uem[0].n_int_events[12], 1);
    b.wr(0x16, 0xFFFF, PC_EM_SAMPLE);
    b.wr(0x15, int::ADC, PC_EM_SAMPLE);
    assert!(!b.sink.level);
    // Armed, set for a burst, then written again before it: cancelled.
    b.wr(0x09, 8, PC_AD_SAMPLE_SET);
    b.uem[0].tx_burst(b.ctx.now);
    assert_ne!(b.uem[0].adc_sample_at, u64::MAX);
    b.wr(0x09, 0, PC_AD_SAMPLE_SET);
    assert_eq!(b.uem[0].adc_sample_at, u64::MAX);
    b.ctx.now += 2000;
    b.uem[0].tick_adc(&mut b.ctx);
    assert_eq!(b.uem[0].n_adc_samples, 1);
    // Off: nothing is armed, and a burst changes nothing.
    b.wr(0x09, 8, PC_AD_SAMPLE_SET);
    b.uem[0].tx_burst(b.ctx.now);
    b.wr(0x12, 0x00, PC_WDOG_KICK);
    assert_eq!(b.uem[0].adc_sample_at, u64::MAX);
    b.uem[0].tx_burst(b.ctx.now);
    assert_eq!(b.uem[0].adc_sample_at, u64::MAX);
    assert_eq!(b.uem[0].n_tx_bursts, 6, "every one counted");
    b.round_trip_at_end();
}

/// A burst reported a little ahead, as the node's RF wire reports LLE mode's TX window, sets the armed sample.
#[test]
fn test_uem_tx_burst_port() {
    let mut b = Bench::new("tx-port", 1, true);
    b.uem[0].connect_int(UEMINT_SRC);
    b.wr(0x09, 8, PC_AD_SAMPLE_SET);
    b.wr(0x15, int::ADC, PC_EM_SAMPLE);
    b.wr(0x16, 0xFFFF & !int::ADC, PC_EM_SAMPLE);
    let t0 = b.ctx.now + 10; // a burst a little ahead
    b.uem[0].tx_burst(t0);
    assert_eq!(b.uem[0].n_tx_bursts, 1);
    assert_eq!(b.uem[0].adc_sample_at, t0 + 459);
    assert!(!b.sink.level, "recorded, not raised");
    b.ctx.now = t0 + 459;
    b.uem[0].tick_adc(&mut b.ctx);
    b.drain();
    assert_eq!(b.uem[0].n_adc_samples, 1);
    assert!(b.sink.level, "bit 12, 459 us in");
    b.round_trip_at_end();
}

/// The burst sample survives a snapshot.
#[test]
fn test_uem_tx_burst_sample_state() {
    let mut a = Bench::new("tx-state-a", 1, true);
    let mut b = Bench::new("tx-state-b", 1, true);
    a.wr(0x09, 8, PC_AD_SAMPLE_SET);
    let now = a.ctx.now;
    a.uem[0].tx_burst(now + 50);
    let _ = round_trip_bytes("ctx", &mut a.ctx, &mut b.ctx);
    let _ = round_trip_bytes("uem", &mut a.uem[0], &mut b.uem[0]);
    let at = b.uem[0].adc_sample_at;
    assert_eq!(at, a.uem[0].adc_sample_at);
    b.ctx.now = at - 1;
    b.uem[0].tick_adc(&mut b.ctx);
    assert_eq!(b.uem[0].n_adc_samples, 0);
    b.ctx.now = at;
    b.uem[0].tick_adc(&mut b.ctx);
    assert_eq!(b.uem[0].n_adc_samples, 1);
    assert_eq!(u32::from(b.uem[0].int_raw1) & int::ADC, int::ADC);
    b.round_trip_at_end();
}

/// The UEM switched off with an alarm armed, restored into a twin, powers on by the alarm at the same tick.
#[test]
fn test_uem_state_roundtrip() {
    let mut a = Bench::new("state-a", 1, true);
    let mut b = Bench::new("state-b", 1, true);
    let now = a.ctx.now;
    a.uem[0].set_rtc(now, 6, 59, 50);
    a.wr(0x02, 0x00, PC_ALARM_SET);
    a.wr(0x03, 7, PC_ALARM_SET); // 07:00, ten seconds away
    a.uem[0].set_headset(&mut a.ctx, true);
    a.uem[0].set_adc(6, 0x123);
    let at = a.uem[0].alarm_next(a.ctx.now).unwrap();
    a.wr(0x12, 0x00, PC_WDOG_KICK); // switched off
    a.ctx.now = at - TPS / 2;
    a.uem[0].rtc_events(&mut a.ctx);
    a.drain();
    let _ = round_trip_bytes("ctx", &mut a.ctx, &mut b.ctx);
    let _ = round_trip_bytes("uem", &mut a.uem[0], &mut b.uem[0]);
    let v = &b.uem[0];
    assert_eq!(v.power_mode(), mode::PWR_OFF);
    assert!(v.headset_present);
    b.ctx.now = at - 1;
    b.uem[0].rtc_events(&mut b.ctx);
    assert_eq!(b.uem[0].power_mode(), mode::PWR_OFF);
    b.ctx.now = at;
    b.uem[0].rtc_events(&mut b.ctx);
    assert_eq!(b.uem[0].power_mode(), mode::RESET);
    assert_eq!(b.uem[0].on_cause_str(), "the RTC alarm");
    b.ctx.now = purx_at(at);
    assert!(b.uem[0].power_tick(&mut b.ctx, &mut ()));
    assert_eq!(u32::from(b.uem[0].int_raw1), int::RTC_ALARM);
    assert_eq!(b.uem[0].adc_read(6), 0x123);
    b.round_trip_at_end();
}

/// A UEM driven through every path saves, loads into a twin and saves again byte for byte; the section has its
/// documented size, and a twin built otherwise refuses it.
#[test]
fn every_state_round_trips() {
    let mut a = Bench::new("rt-a", 1, true);
    let mut b = Bench::new("rt-b", 1, true);
    a.uem[0].connect_int(UEMINT_SRC);
    b.uem[0].connect_int(UEMINT_SRC);
    a.wr(0x16, 0x0000, PC_UEM_ISR);
    a.uem[0].power_key(&mut a.ctx, true);
    a.wr(0x0D, u32::from(cha::PWM | cha::HZ1), PC_PWM_SET);
    a.wr(0x19, (3 << 12) | 0x0800, PC_HW_AD_READ);
    a.ctx.now = 3 * TPS + 7;
    a.uem[0].tick(&mut a.ctx);
    a.drain();
    let s = round_trip_bytes("uem", &mut a.uem[0], &mut b.uem[0]);
    // 745 bytes (the crate's README).
    assert_eq!(s.len(), 745);
    assert_eq!(b.uem[0].int_pending(), a.uem[0].int_pending());
    // A twin built otherwise refuses: a build fact differs.
    let mut other = Bench::with_tps("rt-c", 1, true, 26_000_000);
    other.uem[0].connect_int(UEMINT_SRC);
    let e = ngfxe_emu_state::load("uem", &mut other.uem[0], &s).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrMismatch);
    assert!(e.why.contains("the machine clock"), "{}", e.why);
    a.round_trip_at_end();
}
