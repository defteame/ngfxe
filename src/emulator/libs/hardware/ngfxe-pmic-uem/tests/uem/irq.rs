// SPDX-License-Identifier: MPL-2.0

//! The UEM's device tests: the interrupt controller (`UEMID1R`/`UEMIM1R`, `UEMID2R`/`UEMIM2R`, UEMINT), the RTC's
//! events and the power key.

use super::*;

#[test]
fn test_uem_int_controller() {
    let mut b = Bench::new("uem-int", 1, false);
    b.uem[0].connect_int(UEMINT_SRC);
    // Power-on: everything masked, nothing latched, UEMINT low.
    assert_eq!(b.rd(0x16, PC_UEM_ISR), 0xFFFF);
    assert_eq!(b.rd(0x06, PC_UEM_ISR), 0x00FF);
    assert_eq!(b.rd(0x15, PC_UEM_ISR), 0);
    assert_eq!(b.rd(0x05, PC_UEM_ISR), 0);
    assert!(!b.uem[0].int_line());
    assert_eq!(b.sink.n, 0);
    // A masked event latches, shows nowhere and raises nothing.
    b.uem[0].int_event(&mut b.ctx.fx, int::RTC_MIN);
    b.drain();
    assert_eq!(b.uem[0].int_raw1, 0x0002);
    assert_eq!(b.rd(0x15, PC_UEM_ISR), 0);
    assert_eq!(b.uem[0].int_pending(), 0);
    assert!(!b.uem[0].int_line());
    assert_eq!(b.sink.n, 0);
    // Unmasking it raises UEMINT through the deferred queue.
    let posted = b.posted();
    b.wr(0x16, 0xFFFD, PC_UEM_ISR);
    assert_eq!(b.sink.n, 1);
    assert_eq!(b.sink.last, UEMINT_SRC.0);
    assert!(b.sink.level);
    assert_eq!(b.posted(), posted + 1);
    assert_eq!(b.rd(0x15, PC_UEM_ISR), 0x0002);
    assert_eq!(b.uem[0].int_pending(), 0x0002);
    // UEMINT is a level: a second enabled source while one is pending moves nothing...
    b.wr(0x16, 0xFDFD, PC_UEM_ISR);
    b.uem[0].power_key(&mut b.ctx, true);
    b.drain();
    assert_eq!(b.sink.n, 1);
    assert_eq!(b.rd(0x15, PC_UEM_ISR), 0x0202);
    // ...clearing one of two leaves it high...
    b.wr(0x15, 0x0002, PC_UEM_ISR);
    assert_eq!(b.sink.n_lower, 0);
    assert!(b.uem[0].int_line());
    assert_eq!(b.rd(0x15, PC_UEM_ISR), 0x0200);
    // ...a write of 0s clears nothing...
    b.wr(0x15, 0x0000, PC_UEM_ISR);
    assert_eq!(b.rd(0x15, PC_UEM_ISR), 0x0200);
    // ...and the last clear lowers it.
    b.wr(0x15, 0x0200, PC_UEM_ISR);
    assert_eq!(b.sink.n_lower, 1);
    assert!(!b.sink.level);
    assert_eq!(b.rd(0x15, PC_UEM_ISR), 0);
    assert_eq!(b.uem[0].int_raw1, 0);
    // The key's release latches the event as its press did, and its clear lowers UEMINT again.
    b.uem[0].power_key(&mut b.ctx, false);
    b.drain();
    assert!(b.sink.level);
    assert_eq!(b.rd(0x15, PC_UEM_ISR), 0x0200);
    b.wr(0x15, 0x0200, PC_UEM_ISR);
    assert!(!b.sink.level);
    // The power-up reason function's peek.
    b.wr(0x16, 0xFFFF, PC_UEM_ISR);
    b.uem[0].int_event(&mut b.ctx.fx, int::RTC_ALARM);
    b.drain();
    assert_eq!(b.rd(0x15, PC_UEM_ISR), 0);
    b.wr(0x16, 0xFFF7, PC_UEM_ISR);
    assert_eq!(b.rd(0x15, PC_UEM_ISR), 0x0008);
    assert!(b.sink.level);
    b.wr(0x16, 0xFFFF, PC_UEM_ISR);
    assert_eq!(b.rd(0x15, PC_UEM_ISR), 0);
    assert!(!b.sink.level, "masking a pending source must drop UEMINT");
    assert_eq!(b.uem[0].int_raw1, 0x0008, "still latched");
    b.wr(0x15, 0x0008, PC_UEM_ISR); // cleared while masked
    assert_eq!(b.uem[0].int_raw1, 0);
    // The second pair is the composite's bits 23:16.
    let n = b.sink.n;
    b.uem[0].int_event(&mut b.ctx.fx, 0x0001_0000);
    b.drain();
    assert_eq!(b.uem[0].int_raw2, 0x01);
    assert_eq!(b.rd(0x05, PC_UEM_ISR), 0, "IM2R = 0xFF");
    assert_eq!(b.sink.n, n);
    b.wr(0x06, 0x00FE, PC_UEM_ISR);
    assert_eq!(b.sink.n, n + 1);
    assert_eq!(b.rd(0x05, PC_UEM_ISR), 0x01);
    assert_eq!(b.rd(0x15, PC_UEM_ISR), 0);
    assert_eq!(b.uem[0].int_pending(), 0x0001_0000);
    b.wr(0x05, 0x01, PC_UEM_ISR);
    assert!(!b.sink.level);
    assert_eq!(b.rd(0x05, PC_UEM_ISR), 0);
    // A power-on reset masks everything and forgets every event, lowering UEMINT.
    b.wr(0x16, 0x0000, PC_UEM_ISR);
    b.uem[0].int_event(&mut b.ctx.fx, int::RTC_SEC);
    b.drain();
    assert!(b.sink.level);
    b.uem[0].reset(ResetKind::PowerOn, &mut b.ctx);
    b.drain();
    assert!(!b.sink.level);
    assert!(!b.uem[0].int_line());
    assert_eq!(b.rd(0x16, PC_UEM_ISR), 0xFFFF);
    assert_eq!(b.uem[0].int_raw1, 0);
    // A UEM with UEMINT unconnected still latches and answers, and raises nothing.
    let mut c = Bench::new("uem-int-unwired", 1, false);
    c.wr(0x16, 0x0000, PC_UEM_ISR);
    c.uem[0].int_event(&mut c.ctx.fx, int::RTC_SEC);
    c.drain();
    assert!(c.uem[0].int_line());
    assert_eq!(c.rd(0x15, PC_UEM_ISR), 1);
    assert_eq!(c.sink.n, 0);
    b.round_trip_at_end();
    c.round_trip_at_end();
}

/// The RTC's four sources: second, minute, day, alarm.
#[test]
fn test_uem_rtc_events() {
    let mut b = Bench::new("rtc-events", 1, false);
    let (sec, min, day, alm) = (int::RTC_SEC, int::RTC_MIN, int::RTC_DAY, int::RTC_ALARM);
    b.uem[0].connect_int(UEMINT_SRC);
    b.wr(0x16, 0xFFF0, PC_RTC_READ); // the four RTC sources on
    b.wr(0x03, 0x1E, PC_RTC_READ); // alarm 30:00 = off
    let now = b.ctx.now;
    b.uem[0].set_rtc(now, 23, 59, 58);
    b.uem[0].tick_rtc(&mut b.ctx);
    b.ctx.now += TPS - 1;
    b.uem[0].tick_rtc(&mut b.ctx);
    b.drain();
    assert_eq!(b.uem[0].int_raw1, 0);
    assert_eq!(b.sink.n, 0);
    b.ctx.now += 1;
    b.uem[0].tick_rtc(&mut b.ctx);
    b.drain();
    assert_eq!(b.rd(0x15, PC_RTC_READ), sec);
    assert!(b.sink.level);
    b.wr(0x15, 0x000F, PC_RTC_READ);
    assert!(!b.sink.level);
    // Midnight: second, minute and day at once, and RTCDR steps.
    b.ctx.now += TPS;
    b.uem[0].tick_rtc(&mut b.ctx);
    b.drain();
    assert_eq!(b.rd(0x15, PC_RTC_READ), sec | min | day);
    assert_eq!(b.rd(0x01, PC_RTC_READ), 1);
    b.wr(0x15, 0x000F, PC_RTC_READ);
    // Half a second on: nothing.
    b.ctx.now += TPS / 2;
    b.uem[0].tick_rtc(&mut b.ctx);
    b.drain();
    assert_eq!(b.uem[0].int_raw1, 0);
    // The alarm.
    let now = b.ctx.now;
    b.uem[0].set_rtc(now, 7, 4, 59);
    b.wr(0x02, 5, PC_RTC_READ);
    b.wr(0x03, 7, PC_RTC_READ);
    b.ctx.now += TPS;
    b.uem[0].tick_rtc(&mut b.ctx);
    b.drain();
    assert_eq!(b.rd(0x15, PC_RTC_READ), sec | min | alm);
    b.wr(0x15, 0x000F, PC_RTC_READ);
    // ...and only at that minute.
    b.ctx.now += 60 * TPS;
    b.uem[0].tick_rtc(&mut b.ctx);
    b.drain();
    assert_eq!(b.rd(0x15, PC_RTC_READ), sec | min);
    b.wr(0x15, 0x000F, PC_RTC_READ);
    // 30:00 never comes; two days in one step latch each event once, and no alarm.
    b.wr(0x02, 0, PC_RTC_READ);
    b.wr(0x03, 0x1E, PC_RTC_READ);
    let days_before = b.uem[0].n_int_events[2];
    b.ctx.now += 2 * 86_400 * TPS;
    b.uem[0].tick_rtc(&mut b.ctx);
    b.drain();
    assert_eq!(b.rd(0x15, PC_RTC_READ), sec | min | day);
    assert_eq!(b.uem[0].n_int_events[2], days_before + 1);
    b.wr(0x15, 0x000F, PC_RTC_READ);
    // Loading the counter is not counting.
    b.wr(0x01, 0, PC_RTC_CLRDAY);
    let now = b.ctx.now;
    b.uem[0].set_rtc(now, 12, 0, 0);
    let st = RtcState {
        seconds: 5 * 86_400 + 59,
        har: 0x1E,
        ..RtcState::default()
    };
    b.uem[0].rtc_restore(now, &st);
    b.uem[0].tick_rtc(&mut b.ctx);
    b.drain();
    assert_eq!(b.uem[0].int_raw1, 0);
    // A masked source still latches, and unmasking raises at once.
    b.wr(0x16, 0xFFFF, PC_RTC_READ);
    b.ctx.now += TPS;
    b.uem[0].tick_rtc(&mut b.ctx);
    b.drain();
    assert!(!b.sink.level);
    assert_eq!(u32::from(b.uem[0].int_raw1), sec | min, "xx:00:59 -> xx:01:00");
    b.wr(0x16, 0xFFFE, PC_RTC_READ);
    assert!(b.sink.level);
    assert_eq!(b.rd(0x15, PC_RTC_READ), sec);
    b.round_trip_at_end();
}

/// RTCHAR bit 7: the counter load the firmware sets the time with.
#[test]
fn test_uem_rtc_load() {
    let mut b = Bench::new("rtc-load", 1, false);
    b.ctx.now = 10 * TPS + TPS / 2;
    b.uem[0].tick_rtc(&mut b.ctx);
    b.drain();
    b.wr(0x02, 30, PC_RTC_READ);
    b.wr(0x03, 0x80 | 9, PC_RTC_READ);
    // Pending until the next tick.
    assert_eq!(b.rd(0x03, PC_RTC_READ), 0x89);
    assert_eq!(b.rd(0x11, PC_RTC_READ) & 0x3F, 10);
    assert_eq!(b.rd(0x13, PC_RTC_READ), 0);
    b.ctx.now += TPS / 2 - 1;
    b.uem[0].tick_rtc(&mut b.ctx);
    assert_eq!(b.rd(0x03, PC_RTC_READ), 0x89);
    // The tick: 09:30:00, bit 7 clear.
    b.ctx.now += 1;
    b.uem[0].tick_rtc(&mut b.ctx);
    b.drain();
    assert_eq!(
        b.rd(0x03, PC_RTC_READ),
        0x09,
        "RTCHAR bit 7 must clear once the load has landed"
    );
    assert_eq!(b.rd(0x13, PC_RTC_READ), 9);
    assert_eq!(b.rd(0x12, PC_RTC_READ), 30);
    assert_eq!(b.rd(0x11, PC_RTC_READ) & 0x3F, 0);
    assert_eq!(b.uem[0].n_rtc_loads, 1);
    assert_eq!(
        u32::from(b.uem[0].int_raw1) & int::RTC_MIN,
        0,
        "a load raises no minute event"
    );
    b.ctx.now += TPS - 1;
    assert_eq!(b.rd(0x11, PC_RTC_READ) & 0x3F, 0);
    b.ctx.now += 1;
    assert_eq!(b.rd(0x11, PC_RTC_READ) & 0x3F, 1);
    // The day count is kept.
    b.ctx.now += 2 * 86_400 * TPS;
    b.uem[0].tick_rtc(&mut b.ctx);
    b.wr(0x03, 0x80 | 23, PC_RTC_READ);
    b.ctx.now += TPS;
    b.uem[0].tick_rtc(&mut b.ctx);
    b.drain();
    assert_eq!(b.rd(0x01, PC_RTC_READ), 2);
    assert_eq!(b.rd(0x13, PC_RTC_READ), 23);
    assert_eq!(b.rd(0x12, PC_RTC_READ), 30);
    // Not a time of day: bit 7 clears, nothing loads.
    b.wr(0x03, 0x80 | 0x1E, PC_RTC_READ);
    b.ctx.now += TPS;
    b.uem[0].tick_rtc(&mut b.ctx);
    b.drain();
    assert_eq!(b.rd(0x03, PC_RTC_READ), 0x1E);
    assert_eq!(b.rd(0x13, PC_RTC_READ), 23);
    assert_eq!(b.rd(0x11, PC_RTC_READ) & 0x3F, 1);
    assert_eq!(b.uem[0].n_rtc_loads, 2);
    assert_eq!(b.uem[0].n_rtc_load_requests, 3);
    // A load still pending when the run ends is saved as done.
    b.wr(0x02, 15, PC_RTC_READ);
    b.wr(0x03, 0x80 | 6, PC_RTC_READ);
    let st = b.uem[0].rtc_save(b.ctx.now);
    assert_eq!(st.har, 6);
    assert_eq!(st.mar, 15);
    assert_eq!(st.seconds, 2 * 86_400 + 6 * 3600 + 15 * 60);
    b.round_trip_at_end();
}

/// The power key: `UEMStatusR` bit 1 and `UEMID1R` bit 9.
#[test]
fn test_uem_power_key() {
    let mut b = Bench::new("power-key", 1, false);
    b.uem[0].connect_int(UEMINT_SRC);
    assert_eq!(b.rd(0x1F, PC_PWRKEY_Q) & u32::from(STATUS_PWRONX), 0);
    // Held from power-on: the level, with no edge.
    b.uem[0].power_key_level(true);
    assert_eq!(
        b.rd(0x1F, PC_PWRKEY_Q) & u32::from(STATUS_PWRONX),
        u32::from(STATUS_PWRONX)
    );
    assert_eq!(b.uem[0].int_raw1, 0);
    assert_eq!(b.uem[0].n_int_events[9], 0);
    // A release while on latches the event, as a press does: the firmware's start-up records the key as held [C:fw],
    // and its handler hears of the release only by it; whether the silicon raises one on the release edge is not
    // known [U].
    b.uem[0].power_key(&mut b.ctx, false);
    b.drain();
    assert_eq!(u32::from(b.uem[0].int_raw1), int::PWRONX);
    assert_eq!(b.uem[0].n_int_events[9], 1);
    assert_eq!(b.rd(0x1F, PC_PWRKEY_Q) & u32::from(STATUS_PWRONX), 0);
    assert_eq!(b.sink.n, 0);
    // A press while masked latches, raises nothing...
    b.uem[0].power_key(&mut b.ctx, true);
    b.drain();
    assert_eq!(u32::from(b.uem[0].int_raw1), int::PWRONX);
    assert_eq!(b.sink.n, 0);
    b.uem[0].power_key(&mut b.ctx, false);
    b.drain();
    // ...and the registration clears it before it unmasks.
    b.wr(0x15, 0x0200, PC_PWRKEY_Q);
    b.wr(0x16, 0xFDFF, PC_PWRKEY_Q);
    assert_eq!(b.sink.n, 0);
    // An enabled press raises UEMINT; the handler takes it down.
    b.uem[0].power_key(&mut b.ctx, true);
    b.drain();
    assert_eq!(b.sink.n, 1);
    assert!(b.sink.level);
    assert_eq!(b.rd(0x15, PC_UEM_ISR), 0x0200);
    assert_eq!(
        b.rd(0x1F, PC_PWRKEY_Q) & u32::from(STATUS_PWRONX),
        u32::from(STATUS_PWRONX)
    );
    b.wr(0x16, 0xFFFF, PC_UEM_ISR);
    assert!(!b.sink.level);
    b.wr(0x15, 0x0200, PC_UEM_ISR);
    b.wr(0x16, 0xFDFF, PC_UEM_ISR);
    assert!(!b.sink.level);
    assert_eq!(b.sink.n, 1);
    // Holding the key is one press...
    b.uem[0].power_key(&mut b.ctx, true);
    b.drain();
    assert_eq!(b.sink.n, 1);
    // ...and its release one event more, raised as the press's was.
    b.uem[0].power_key(&mut b.ctx, false);
    b.drain();
    assert_eq!(b.sink.n, 2);
    assert_eq!(b.uem[0].n_int_events[9], 5);
    // The switch-off itself.
    assert_eq!(b.uem[0].off_cause_str(), "");
    b.wr(0x12, 0x00, PC_WDOG_KICK);
    assert_eq!(b.uem[0].power_mode(), mode::PWR_OFF);
    assert!(
        b.uem[0].off_cause_str().contains("hw_uem_poweroff"),
        "the off cause must name the firmware's own power-off"
    );
    b.round_trip_at_end();
}
