// SPDX-License-Identifier: MPL-2.0

//! The UEM's device tests: the watchdog and the RTC's backup domain.

use super::*;

/// A read of register 0x12 is `RTCMR`, not `WDR`.
#[test]
fn test_uem_wdog_read_is_rtcmr() {
    let mut b = Bench::new("wdog-rtcmr", 1, false);
    let now = b.ctx.now;
    b.uem[0].set_rtc(now, 12, 34, 56);
    assert_eq!(b.rd(0x12, PC_WDOG_KICK), 34);
    assert_eq!(b.rd(0x11, PC_WDOG_KICK) & 0x3F, 56, "RTCSR seconds");
    assert_eq!(b.rd(0x13, PC_WDOG_KICK), 12, "RTCHR hours");
    b.wr(0x12, u32::from(WDR_KICK), PC_WDOG_KICK);
    assert_eq!(b.uem[0].reg[0x12], u16::from(WDR_KICK));
    assert_eq!(
        b.rd(0x12, PC_WDOG_KICK),
        34,
        "a read of reg 0x12 is RTCMR (descriptor 0x0021003F), NOT the value just written to WDR"
    );
    for minute in 0..70u32 {
        let m = b.rd(0x12, PC_WDOG_KICK);
        assert!(m <= 59);
        assert_eq!(m, (34 + minute) % 60);
        b.ctx.now += 60 * TPS;
        b.wr(0x12, u32::from(WDR_KICK), PC_WDOG_KICK); // keep the dog fed
        let _ = b.run_due();
    }
    assert_eq!(b.uem[0].power_mode(), mode::PWR_ON);
    // Hours wrap at 24, seconds at 60.
    let now = b.ctx.now;
    b.uem[0].set_rtc(now, 23, 59, 59);
    assert_eq!(b.rd(0x13, PC_WDOG_KICK), 23);
    b.ctx.now += TPS;
    assert_eq!(b.rd(0x13, PC_WDOG_KICK), 0);
    assert_eq!(b.rd(0x12, PC_WDOG_KICK), 0);
    assert_eq!(b.rd(0x11, PC_WDOG_KICK) & 0x3F, 0);
    b.round_trip_at_end();
}

/// The RTC's backup domain: the clock that outlives a power-off.
#[test]
fn test_uem_rtc_backup_domain() {
    let mut b = Bench::new("rtc", 1, false);
    // The backup domain's first power-up: 31:00:00 and 0xC0, no alarm armed.
    assert_eq!(b.rd(0x02, PC_RTC_READ), 0x00);
    assert_eq!(b.rd(0x03, PC_RTC_READ), 0x1F);
    assert_eq!(b.rd(0x04, PC_RTC_READ), 0xC0);
    assert_eq!(b.uem[0].alarm_armed(b.ctx.now), None);
    assert_eq!(b.uem[0].alarm_next(b.ctx.now), None);
    // A running RTC reads RTCSR bit 7 set.
    assert_ne!(b.rd(0x11, PC_RTC_READ) & 0x80, 0);
    // RTCDR counts days.
    let now = b.ctx.now;
    b.uem[0].set_rtc(now, 23, 59, 59);
    assert_eq!(b.rd(0x01, PC_RTC_READ), 0);
    b.ctx.now += TPS;
    assert_eq!(b.rd(0x01, PC_RTC_READ), 1);
    assert_eq!(b.rd(0x13, PC_RTC_READ), 0);
    // The firmware folds the days and writes 0: the time of day and the second's phase stay.
    b.ctx.now += 3600 * TPS + TPS / 2; // day 1, 01:00:00.5
    b.wr(0x01, 0, PC_RTC_CLRDAY);
    assert_eq!(b.rd(0x01, PC_RTC_READ), 0);
    assert_eq!(b.rd(0x13, PC_RTC_READ), 1);
    assert_eq!(b.rd(0x11, PC_RTC_READ) & 0x3F, 0);
    b.ctx.now += TPS / 2;
    assert_eq!(b.rd(0x11, PC_RTC_READ) & 0x3F, 1);
    // S60 writes back the days it read, and waits for 0: any write clears them, and they count on from there.
    for days in [1, 2] {
        b.ctx.now += days * 86_400 * TPS;
        assert_eq!(b.rd(0x01, PC_RTC_READ), days as u32);
        b.wr(0x01, days as u32, PC_RTC_CLRDAY);
        assert_eq!(b.rd(0x01, PC_RTC_READ), 0);
        assert_eq!(b.rd(0x13, PC_RTC_READ), 1);
        assert_eq!(b.rd(0x11, PC_RTC_READ) & 0x3F, 1);
    }
    // A power-on reset keeps the backup domain and resets the rest.
    b.wr(0x02, 0x12, PC_RTC_READ);
    b.wr(0x03, 0x1E, PC_RTC_READ);
    b.wr(0x04, 0x40, PC_RTC_READ);
    b.wr(0x0C, 0x5A, PC_RTC_READ); // CBCtrl2R: not RTC
    b.uem[0].reset(ResetKind::PowerOn, &mut b.ctx);
    b.drain();
    assert_eq!(b.rd(0x13, PC_RTC_READ), 1);
    assert_eq!(b.rd(0x11, PC_RTC_READ) & 0x3F, 1);
    assert_eq!(b.rd(0x02, PC_RTC_READ), 0x12);
    assert_eq!(b.rd(0x03, PC_RTC_READ), 0x1E);
    assert_eq!(b.rd(0x04, PC_RTC_READ), 0x40);
    assert_eq!(b.uem[0].reg[0x0C], 0);
    // Save, and restore into the next run's UEM.
    let st = b.uem[0].rtc_save(b.ctx.now);
    assert_eq!(st.seconds, 3601);
    assert_eq!(st.mar, 0x12);
    assert_eq!(st.har, 0x1E);
    assert_eq!(st.cal, 0x40);
    let mut c = Bench::new("rtc-next-run", 1, false);
    assert_eq!(c.rd(0x13, PC_RTC_READ), 0);
    assert_eq!(c.rd(0x04, PC_RTC_READ), u32::from(RTCCALR_RESET));
    let now = c.ctx.now;
    c.uem[0].rtc_restore(now, &st);
    c.uem[0].reset(ResetKind::PowerOn, &mut c.ctx);
    c.drain();
    assert_eq!(c.rd(0x13, PC_RTC_READ), 1);
    assert_eq!(c.rd(0x12, PC_RTC_READ), 0);
    assert_eq!(c.rd(0x11, PC_RTC_READ) & 0x3F, 1);
    assert_eq!(c.rd(0x02, PC_RTC_READ), 0x12);
    assert_eq!(c.rd(0x03, PC_RTC_READ), 0x1E);
    assert_eq!(c.rd(0x04, PC_RTC_READ), 0x40);
    b.round_trip_at_end();
    c.round_trip_at_end();
}

/// Arm, reload, and the explicit power-off.
#[test]
fn test_uem_wdog_arm_reload_off() {
    let mut b = Bench::new("wdog-arm", 1, true);
    let u = &b.uem[0];
    assert!(u.wd_armed);
    assert_eq!(u.wd_timeout_s, 0x3F);
    assert_eq!(u.reg[0x12], 0x3F);
    assert_eq!(u.wd_deadline, 63 * TPS);
    assert_eq!(WDR_KICK, 32);
    b.wr(0x12, u32::from(WDR_KICK), PC_WDOG_KICK);
    let u = &b.uem[0];
    assert!(u.wd_armed, "0x20 ARMS the dog");
    assert_eq!(u.wd_timeout_s, 32);
    assert_eq!(u.wd_deadline, 32 * TPS);
    assert_eq!(u.n_wd_reloads, 1);
    assert!(u.watchdog_satisfied(b.ctx.now));
    // A second 0x20 before expiry reloads it.
    b.ctx.now += 10 * TPS;
    b.wr(0x12, u32::from(WDR_KICK), PC_WDOG_KICK);
    assert_eq!(b.uem[0].wd_deadline, 42 * TPS);
    assert_eq!(b.uem[0].n_wd_reloads, 2);
    // Only bits 5:0 exist.
    b.wr(0x12, 0x3F, PC_WDOG_KICK);
    assert_eq!(b.uem[0].wd_timeout_s, 0x3F);
    assert_eq!(b.uem[0].wd_deadline, (10 + 63) * TPS);
    // 0x00 powers off.
    assert_eq!(b.uem[0].power_mode(), mode::PWR_ON);
    assert!(!b.uem[0].purx());
    b.wr(0x12, 0x00, PC_WDOG_KICK);
    let u = &b.uem[0];
    assert_eq!(u.power_mode(), mode::PWR_OFF);
    assert_eq!(u.power_mode_name(u.power_mode()), Some("PWR_OFF"));
    assert_eq!(u.off_cause, off_cause::WDR_ZERO);
    assert!(u.purx());
    assert!(!u.wd_armed);
    assert_eq!(u.n_power_offs, 1);
    assert_eq!(u.n_wd_starvations, 0);
    assert!(
        b.lines()
            .contains(&"[uem] WDR <- 0x00: power off (hw_uem_poweroff)".into())
    );
    b.round_trip_at_end();
}

/// The starvation path: a deadline that expires with no reload powers off.
#[test]
fn test_uem_wdog_starvation() {
    let mut b = Bench::new("wdog-starve", 1, true);
    assert_eq!(
        b.ctx.sched.pending(),
        1,
        "reset armed the 63 s deadline and posted one wake"
    );
    let posted = b.posted();
    b.wr(0x12, u32::from(WDR_KICK), PC_WDOG_KICK);
    assert_eq!(
        b.posted(),
        posted + 1,
        "the WDR write must DEFER its scheduler post, not run the scheduler from inside a register callback"
    );
    assert_eq!(b.drained(), b.posted());
    assert_eq!(b.ctx.sched.pending(), 2);
    b.ctx.now = 31 * TPS;
    assert_eq!(b.run_due(), 0);
    assert_eq!(b.uem[0].power_mode(), mode::PWR_ON);
    assert!(b.uem[0].watchdog_satisfied(b.ctx.now));
    b.ctx.now = 32 * TPS + 1;
    assert!(!b.uem[0].watchdog_satisfied(b.ctx.now));
    assert_eq!(b.run_due(), 1);
    let u = &b.uem[0];
    assert_eq!(
        u.power_mode(),
        mode::PWR_OFF,
        "letting the deadline expire with no further write must power off -- the watchdog's power-off"
    );
    assert_eq!(u.off_cause, off_cause::WDR_STARVED);
    assert!(u.purx());
    assert_eq!(u.n_wd_starvations, 1);
    assert_eq!(u.n_power_offs, 1);
    assert!(!u.wd_armed);
    assert_eq!(b.sink.n, 0, "no interrupt is involved in any of this");
    assert!(
        b.lines()
            .contains(&"[uem] WDR starved: no reload within 32 s -- power off".into())
    );
    b.round_trip_at_end();
}

/// Kicks in time move the deadline; the last one's deadline still bites.
#[test]
fn test_uem_wdog_kick_in_time() {
    let mut b = Bench::new("wdog-kick", 1, true);
    b.wr(0x12, u32::from(WDR_KICK), PC_WDOG_KICK); // deadline 32 s
    for i in 1..=10u64 {
        b.ctx.now = i * 3 * TPS;
        let _ = b.run_due();
        assert_eq!(b.uem[0].power_mode(), mode::PWR_ON);
        b.wr(0x12, u32::from(WDR_KICK), PC_WDOG_KICK);
    }
    assert_eq!(b.uem[0].n_wd_starvations, 0);
    assert_eq!(b.uem[0].n_wd_reloads, 11);
    b.ctx.now = 40 * TPS;
    let _ = b.run_due();
    assert_eq!(
        b.uem[0].power_mode(),
        mode::PWR_ON,
        "a reload before expiry must move the deadline; crossing the ORIGINAL one must not bite"
    );
    assert_eq!(b.uem[0].wd_deadline, (30 + 32) * TPS);
    b.ctx.now = 63 * TPS;
    let _ = b.run_due();
    assert_eq!(b.uem[0].power_mode(), mode::PWR_OFF);
    assert_eq!(b.uem[0].off_cause, off_cause::WDR_STARVED);
    b.round_trip_at_end();
}

/// With the destructive watchdog off, a starvation is counted and logged, and the UEM stays on.
#[test]
fn test_uem_wdog_nondestructive() {
    let mut b = Bench::new("wdog-soft", 1, false);
    b.wr(0x12, u32::from(WDR_KICK), PC_WDOG_KICK);
    b.ctx.now = 33 * TPS;
    let _ = b.run_due();
    let u = &b.uem[0];
    assert_eq!(u.n_wd_starvations, 1);
    assert_eq!(
        u.power_mode(),
        mode::PWR_ON,
        "with destructive_watchdog off, starvation is counted and logged but must not halt"
    );
    assert_eq!(u.n_power_offs, 0);
    assert!(!u.purx());
    assert!(u.wd_armed);
    assert_eq!(u.wd_deadline, (33 + 32) * TPS);
    assert!(b.lines().contains(
        &"[uem] WDR starved: no reload within 32 s -- power-off SUPPRESSED (destructive_watchdog is off)".into()
    ));
    b.ctx.now = 70 * TPS;
    let _ = b.run_due();
    assert_eq!(b.uem[0].n_wd_starvations, 2);
    assert_eq!(b.uem[0].power_mode(), mode::PWR_ON);
    b.round_trip_at_end();
}

/// PURX re-acknowledges the watchdog, and a fast clock carries a deadline past u32.
#[test]
fn test_uem_wdog_purx_and_wide_clock() {
    let mut b = Bench::new("wdog-purx", 1, true);
    b.wr(0x12, u32::from(WDR_KICK), PC_WDOG_KICK);
    b.ctx.now = 20 * TPS;
    b.uem[0].reset(ResetKind::Purx, &mut b.ctx);
    b.drain();
    assert_eq!(b.uem[0].wd_deadline, (20 + 32) * TPS);
    assert_eq!(b.uem[0].wd_timeout_s, 32, "the timeout is unchanged");
    assert_eq!(b.uem[0].reg[0x12], 0x20, "PURX does not clear regs");

    // A 100 MHz tick and a 63 s timeout is 6.3e9 ticks, past u32.
    const FAST: u64 = 100_000_000;
    let mut f = Bench::with_tps("wdog-fast", 1, true, FAST);
    f.cbus_write(0, 1, 0x12, 8, 0x3F, PC_WDOG_KICK);
    let want = 63 * FAST;
    assert_eq!(f.uem[0].wd_deadline, want);
    assert!(want > 0xFFFF_FFFF, "the fixture must actually exceed u32");
    assert_eq!(
        f.uem[0].wd_event_deadline, want,
        "a >u32 deadline must survive the deferred post intact"
    );
    // Kept as recorded: the deferred post carries the delta cut to u32, so its wake-up fires early (at 2,005,032,704)
    // and re-evaluates; the full-width event at 6.3e9 is the one that bites.
    f.ctx.now = want - 1;
    let _ = f.run_due();
    assert_eq!(f.uem[0].power_mode(), mode::PWR_ON);
    assert_eq!(f.uem[0].n_wd_starvations, 0);
    f.ctx.now = want;
    assert_eq!(f.run_due(), 1);
    assert_eq!(f.uem[0].power_mode(), mode::PWR_OFF);
    b.round_trip_at_end();
    f.round_trip_at_end();
}

/// The 32-bit truncation of the deferred watchdog delta, observed: the event posted from inside the WDR write lands
/// `delta mod 2^32` ticks out (kept as recorded).
#[test]
fn the_deferred_wake_up_carries_a_u32_delta() {
    const FAST: u64 = 100_000_000;
    let mut f = Bench::with_tps("wdog-u32", 1, true, FAST);
    f.cbus_write(0, 1, 0x12, 8, 0x3F, PC_WDOG_KICK);
    let deadlines: Vec<u64> = f.ctx.sched.events().iter().map(|e| e.deadline).collect();
    assert_eq!(deadlines, vec![(63 * FAST) & 0xFFFF_FFFF, 63 * FAST]);
    f.round_trip_at_end();
}
