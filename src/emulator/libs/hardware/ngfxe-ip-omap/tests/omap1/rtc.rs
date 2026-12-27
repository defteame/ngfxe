// SPDX-License-Identifier: MPL-2.0

//! The real-time clock.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{ClockDomain, NetId, ResetKind, Time, Timed};
use ngfxe_ip_omap::omap1::rtc::{
    ALARM_SECONDS, COMP_LSB, COMP_MSB, CTRL, INTERRUPTS, Rtc, SECONDS, STATUS, ctrl, interrupts, status,
};

const TIMER: u16 = 1;
const ALARM: u16 = 2;
/// Ticks of a second: a sleep clock a tick.
const SECOND: u64 = 32_768;

/// The clock set to `time`, seconds first, and running, with `more` in its control register.
fn rtc(b: &mut Bench, time: [u8; 7], more: u8) -> Rtc {
    let mut r = Rtc::new(
        ClockDomain::new(1, 1).expect("a rate"),
        Some(NetId(TIMER)),
        Some(NetId(ALARM)),
    );
    for (n, v) in time.into_iter().enumerate() {
        b.wr(&mut r, SECONDS + 4 * n as u32, 1, u32::from(v));
    }
    b.wr(&mut r, CTRL, 1, u32::from(ctrl::RUN | more));
    r
}

fn time(b: &mut Bench, r: &mut Rtc) -> [u8; 7] {
    core::array::from_fn(|n| b.rd(r, SECONDS + 4 * n as u32, 1) as u8)
}

#[test]
fn a_power_on_finds_it_standing_and_a_warm_reset_leaves_it_alone() {
    let mut b = Bench::new("omap1");
    let mut r = Rtc::new(ClockDomain::new(1, 1).expect("a rate"), None, None);
    assert_eq!(b.rd(&mut r, STATUS, 1), u32::from(status::POWER_UP));
    assert_eq!(
        (time(&mut b, &mut r), r.next_due()),
        ([0, 0, 0, 1, 1, 0, 0], Time::NEVER)
    );
    b.wr(&mut r, STATUS, 1, u32::from(status::POWER_UP));
    b.wr(&mut r, CTRL, 1, u32::from(ctrl::RUN));
    assert_eq!(b.rd(&mut r, STATUS, 1), u32::from(status::RUN));
    b.advance(&mut r, 3 * SECOND);
    r.reset(ResetKind::Software, &mut b.cx);
    assert_eq!(time(&mut b, &mut r)[0], 3);
    r.reset(ResetKind::PowerOn, &mut b.cx);
    assert_eq!(b.rd(&mut r, STATUS, 1), u32::from(status::POWER_UP));
}

#[test]
fn a_second_carries_into_the_year_and_a_leap_day_is_kept() {
    let mut b = Bench::new("omap1");
    for (from, to) in [
        ([0x59, 0x59, 0x23, 0x31, 0x12, 0x04, 5], [0, 0, 0, 0x01, 0x01, 0x05, 6]),
        ([0x59, 0x59, 0x23, 0x28, 0x02, 0x04, 6], [0, 0, 0, 0x29, 0x02, 0x04, 0]),
        ([0x59, 0x59, 0x23, 0x28, 0x02, 0x05, 1], [0, 0, 0, 0x01, 0x03, 0x05, 2]),
        (
            [0x59, 0x59, 0x09, 0x30, 0x04, 0x05, 1],
            [0, 0, 0x10, 0x30, 0x04, 0x05, 1],
        ),
        ([0x59, 0x59, 0x23, 0x31, 0x12, 0x99, 1], [0, 0, 0, 0x01, 0x01, 0x00, 2]),
    ] {
        let mut r = rtc(&mut b, from, 0);
        let end = b.t + SECOND;
        b.advance(&mut r, end - 1);
        assert_eq!(
            b.rd(&mut r, STATUS, 1) & u32::from(status::BUSY),
            1,
            "the second's last sleep clock"
        );
        assert_eq!(time(&mut b, &mut r), from);
        b.advance(&mut r, end);
        assert_eq!(b.rd(&mut r, STATUS, 1) & u32::from(status::BUSY), 0);
        assert_eq!(time(&mut b, &mut r), to);
    }
}

#[test]
fn the_periodic_interrupt_pulses_and_the_alarms_stands() {
    let mut b = Bench::new("omap1");
    let mut r = rtc(&mut b, [0x57, 0x59, 0x07, 0x22, 0x12, 0x05, 4], 0);
    // every minute, and an alarm at 08:00:01
    for (n, v) in [0x01, 0x00, 0x08, 0x22, 0x12, 0x05].into_iter().enumerate() {
        b.wr(&mut r, ALARM_SECONDS + 4 * n as u32, 1, v);
    }
    b.wr(
        &mut r,
        INTERRUPTS,
        1,
        u32::from(interrupts::TIMER | interrupts::ALARM | 1),
    );
    b.advance(&mut r, 2 * SECOND);
    assert_eq!((b.fab.raises(TIMER), b.fab.is_pending(ALARM)), (0, false));
    b.advance(&mut r, 3 * SECOND);
    assert_eq!((b.fab.raises(TIMER), b.fab.is_pending(ALARM)), (1, false));
    assert_eq!(
        b.rd(&mut r, STATUS, 1) & u32::from(status::EVENTS),
        0x1C,
        "a second, a minute and an hour ended at once"
    );
    b.advance(&mut r, 4 * SECOND);
    assert!(b.fab.is_pending(ALARM));
    let mut twin = rtc(&mut b, [0; 7], 0);
    round_trip("rtc", &mut r, &mut twin);
    b.advance(&mut r, 5 * SECOND);
    assert!(b.fab.is_pending(ALARM), "it stands until the software has seen it");
    b.wr(&mut r, STATUS, 1, u32::from(status::ALARM));
    assert!(!b.fab.is_pending(ALARM));
    assert_eq!(b.rd(&mut r, STATUS, 1) & u32::from(status::ALARM), 0);
}

#[test]
fn the_hours_correction_and_the_rounding() {
    let mut b = Bench::new("omap1");
    // two sleep clocks taken from the hour's first second, then two added
    for (comp, first) in [(2u16, SECOND - 2), (0xFFFE, SECOND + 2)] {
        let mut r = rtc(&mut b, [0x59, 0x59, 0x07, 0x22, 0x12, 0x05, 4], ctrl::AUTO_COMP);
        b.wr(&mut r, COMP_LSB, 1, u32::from(comp & 0xFF));
        b.wr(&mut r, COMP_MSB, 1, u32::from(comp >> 8));
        let hour = b.t + SECOND;
        b.advance(&mut r, hour);
        assert_eq!(r.next_due(), Time(hour + first));
        b.advance(&mut r, hour + first);
        assert_eq!(r.next_due(), Time(hour + first + SECOND));
    }
    // TI's two examples
    for (seconds, to) in [(0x45, [0, 0, 0x11]), (0x29, [0, 0x59, 0x10])] {
        let mut r = rtc(&mut b, [seconds, 0x59, 0x10, 0x22, 0x12, 0x05, 4], ctrl::ROUND);
        assert_ne!(b.rd(&mut r, CTRL, 1) & u32::from(ctrl::ROUND), 0);
        let end = b.t + SECOND;
        b.advance(&mut r, end);
        assert_eq!(time(&mut b, &mut r)[..3], to);
        assert_eq!(b.rd(&mut r, CTRL, 1) & u32::from(ctrl::ROUND), 0);
    }
}

#[test]
fn the_twelve_hour_mode_shows_the_same_time() {
    let mut b = Bench::new("omap1");
    let mut r = rtc(&mut b, [0; 7], 0);
    for (of_24, of_12) in [(0x00, 0x12), (0x09, 0x09), (0x12, 0x92), (0x19, 0x87), (0x23, 0x91)] {
        b.wr(&mut r, CTRL, 1, u32::from(ctrl::RUN));
        b.wr(&mut r, 0x08, 1, of_24);
        b.wr(&mut r, CTRL, 1, u32::from(ctrl::RUN | ctrl::TWELVE));
        assert_eq!(b.rd(&mut r, 0x08, 1), of_12);
        b.wr(&mut r, 0x08, 1, of_12);
        b.wr(&mut r, CTRL, 1, u32::from(ctrl::RUN));
        assert_eq!(b.rd(&mut r, 0x08, 1), of_24);
    }
}
