// SPDX-License-Identifier: MPL-2.0

//! The PDA generation's counter as Timer0–4 and RTC0/RTC1, driven as the 6230's firmware drives it. The count running
//! on past zero is inferred; these tests hold it.

use ngfxe_device_bench::Bench;
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{Ctx, NetId, ResetKind, Time, Timed};
use ngfxe_ip_wd2::rtc;
use ngfxe_ip_wd2::timer::{self, COUNT, Counter, DELTA, ID, MODE, PERIOD, PRESCALER, STATE};

/// The 6230's master base: 2.34 GHz (the board's clock graph).
const MASTER_HZ: u64 = 2_340_000_000;
/// The net the bench's counters raise.
const IRQ: u16 = 58;

fn timer4() -> Counter {
    Counter::new(timer::config(MASTER_HZ, Some(NetId(IRQ))).expect("the timers' clock on the master base"))
}

fn rtc0() -> Counter {
    Counter::new(rtc::config(MASTER_HZ, Some(NetId(IRQ))).expect("the RTCs' clock on the master base"))
}

/// Master ticks of `n` timer counts (prescaler 0) from time zero: `ceil(n · 2160 / 19)`.
fn timer_ticks(n: u64) -> u64 {
    (n * 2_160).div_ceil(19)
}

#[test]
fn the_clocks_are_the_timer_tables_on_the_master_base() {
    // 20.583 MHz = 26 MHz × 19/24: 2,160/19 master ticks a count on 2.34 GHz; the sleep clock 9,140,625/128
    assert_eq!(timer::clock_on(MASTER_HZ).map(|d| d.ratio()), Some((2_160, 19)));
    assert_eq!(rtc::clock_on(MASTER_HZ).map(|d| d.ratio()), Some((9_140_625, 128)));
    // one second of master time: the clocks the image's table states (20.583334 MHz, 32.768 kHz)
    let mut b = Bench::new("wd2");
    for (mut c, start, counts, table_hz) in [
        (timer4(), 0x00FF_FFFFu32, 20_583_333u64, 20_583_334.0f64),
        (rtc0(), u32::MAX, 32_768, 32_768.0),
    ] {
        b.t = 0;
        b.wr32(&mut c, MODE, 1);
        b.wr32(&mut c, COUNT, start);
        b.t = MASTER_HZ;
        let moved = (u64::from(start) + c.mask() as u64 + 1 - u64::from(b.rd32(&mut c, COUNT))) % (c.mask() as u64 + 1);
        let wraps = if counts > u64::from(c.mask()) { 1 } else { 0 };
        assert_eq!(
            moved + wraps * (u64::from(c.mask()) + 1),
            counts,
            "counts in one second"
        );
        assert!(
            (counts as f64 - table_hz).abs() < 1.5,
            "{counts} against the table's {table_hz}"
        );
    }
}

#[test]
fn the_tick_runs_as_the_firmware_arms_it() {
    let mut b = Bench::new("wd2");
    let mut c = timer4();
    // armed: MODE ← 1, PRESCALER ← 0, COUNT ← n (the tick's order)
    b.wr32(&mut c, MODE, 1);
    b.wr32(&mut c, PRESCALER, 0);
    b.wr32(&mut c, COUNT, 1000);
    assert_eq!(c.next_due(), Time(timer_ticks(1000)));
    // read back part way
    b.t = timer_ticks(400);
    assert_eq!(b.rd32(&mut c, COUNT), 600);
    // an earlier deadline: COUNT read as r, DELTA ← n − r makes the count n
    let r = b.rd32(&mut c, COUNT);
    b.wr32(&mut c, DELTA, 250u32.wrapping_sub(r));
    assert_eq!(b.rd32(&mut c, COUNT), 250);
    assert_eq!(
        c.next_due(),
        Time(timer_ticks(650)),
        "the phase kept: 250 counts on from count 400"
    );
    // the zero raises once
    b.advance(&mut c, timer_ticks(650));
    assert_eq!(b.fab.raised(), [IRQ]);
    assert_eq!(c.zeros, 1);
    // the handler, ten counts late, adds the next interval: the schedule keeps the zero's time, not the handler's
    b.t = timer_ticks(660);
    assert_eq!(
        b.rd32(&mut c, COUNT),
        0x00FF_FFFF - 9,
        "the count ran on past zero, wrapping"
    );
    b.wr32(&mut c, DELTA, 500);
    assert_eq!(b.rd32(&mut c, COUNT), 490);
    assert_eq!(c.next_due(), Time(timer_ticks(1150)));
    b.advance(&mut c, timer_ticks(1150));
    assert_eq!(b.fab.raised(), [IRQ, IRQ]);
    // stopped: the count holds, nothing is due
    b.t = timer_ticks(1200);
    b.wr32(&mut c, MODE, 0);
    let held = b.rd32(&mut c, COUNT);
    assert_eq!(held, 0x00FF_FFFF - 49);
    b.t = timer_ticks(5000);
    assert_eq!(b.rd32(&mut c, COUNT), held);
    assert_eq!(c.next_due(), Time::NEVER);
}

#[test]
fn a_zero_holds_the_line_until_the_count_is_set_again() {
    // Timer4's handler acknowledges nothing at the controller: the line is a level, high from the zero, low once the
    // count is set again
    let mut b = Bench::new("wd2");
    let mut c = timer4();
    b.wr32(&mut c, MODE, 1);
    b.wr32(&mut c, PRESCALER, 0);
    b.wr32(&mut c, COUNT, 100);
    assert!(!b.fab.is_pending(IRQ));
    b.advance(&mut c, timer_ticks(100));
    assert!(b.fab.is_pending(IRQ), "the zero raises the line");
    // the handler's latency: nothing lowers it but the count
    b.t = timer_ticks(130);
    assert_eq!(b.rd32(&mut c, COUNT), 0x00FF_FFFF - 29);
    assert!(b.fab.is_pending(IRQ), "still high in the handler");
    // the periodic entry's next interval: the line falls, the schedule kept
    b.wr32(&mut c, DELTA, 100);
    assert!(!b.fab.is_pending(IRQ), "DELTA lowers it");
    assert_eq!(c.next_due(), Time(timer_ticks(200)));
    b.advance(&mut c, timer_ticks(200));
    assert!(b.fab.is_pending(IRQ));
    assert_eq!(b.fab.raised(), [IRQ, IRQ], "one raise a zero");
    // the queue empties: the source is disabled at the controller and the counter stopped, the line left as it is
    b.t = timer_ticks(210);
    b.wr32(&mut c, MODE, 0);
    assert!(b.fab.is_pending(IRQ), "a stop leaves it");
    // the next first deadline: MODE ← 1, PRESCALER ← 0, COUNT ← n before the source is enabled, so it starts low
    b.t = timer_ticks(1000);
    b.wr32(&mut c, MODE, 1);
    b.wr32(&mut c, PRESCALER, 0);
    b.wr32(&mut c, COUNT, 50);
    assert!(!b.fab.is_pending(IRQ), "COUNT lowers it");
    assert_eq!(
        c.next_due(),
        Time(timer_ticks(1000) + timer_ticks(50)),
        "50 counts on from the write"
    );
    assert_eq!(b.fab.raised(), [IRQ, IRQ], "and nothing was raised since");
}

#[test]
fn past_zero_the_count_runs_a_whole_turn_to_the_next() {
    // the wrap past zero is inferred (no code reads the count there): a turn of 2^24 counts to the next zero
    let mut b = Bench::new("wd2");
    let mut c = timer4();
    b.wr32(&mut c, MODE, 1);
    b.wr32(&mut c, COUNT, 3);
    b.advance(&mut c, timer_ticks(3));
    assert_eq!(b.fab.raised().len(), 1);
    b.t = timer_ticks(4);
    assert_eq!(b.rd32(&mut c, COUNT), 0x00FF_FFFF);
    assert_eq!(c.next_due(), Time(timer_ticks(3 + (1 << 24))));
    // a zero the node did not advance to is caught up at the next access: raised once, counted
    b.t = timer_ticks(3 + 3 * (1 << 24) + 5);
    b.wr32(&mut c, PERIOD, 7);
    b.wr32(&mut c, COUNT, 100);
    assert_eq!(b.fab.raised().len(), 2);
    assert_eq!(c.zeros, 4);
}

#[test]
fn the_prescaler_divides_and_keeps_its_width() {
    let mut b = Bench::new("wd2");
    let mut c = timer4();
    b.wr32(&mut c, PRESCALER, 3);
    b.wr32(&mut c, COUNT, 100);
    b.wr32(&mut c, MODE, 1);
    assert_eq!(c.next_due(), Time(timer_ticks(400)));
    b.t = timer_ticks(399);
    assert_eq!(b.rd32(&mut c, COUNT), 1);
    b.t = timer_ticks(400);
    assert_eq!(b.rd32(&mut c, COUNT), 0);
    // the timers keep twelve bits of it, the RTCs ten (the table's largest prescalers)
    b.wr32(&mut c, PRESCALER, 0xFFFF);
    assert_eq!(b.rd32(&mut c, PRESCALER), 0xFFF);
    let mut r = rtc0();
    b.wr32(&mut r, PRESCALER, 0xFFFF);
    assert_eq!(b.rd32(&mut r, PRESCALER), 0x3FF);
    assert_eq!(c.mask(), 0x00FF_FFFF);
    assert_eq!(r.mask(), u32::MAX);
}

#[test]
fn the_latches_the_lanes_and_delta_write_only() {
    let mut b = Bench::new("wd2");
    let mut c = timer4();
    for (off, v) in [(ID, 0x1234_5678), (STATE, 0xA5), (PERIOD, 0x00C0_FFEE)] {
        b.wr32(&mut c, off, v);
        assert_eq!(b.rd32(&mut c, off), v);
    }
    // MODE's other bits kept
    b.wr32(&mut c, MODE, 0x0000_0102);
    assert_eq!(b.rd32(&mut c, MODE), 0x102);
    assert!(!c.running());
    // a narrow access reaches the register's low lanes, little-endian
    b.wr32(&mut c, COUNT, 0x0012_3456);
    assert_eq!(b.rd(&mut c, COUNT, 2), 0x3456);
    assert_eq!(b.rd(&mut c, COUNT + 1, 1), 0x34);
    b.wr(&mut c, COUNT, 1, 0xFF);
    assert_eq!(b.rd32(&mut c, COUNT), 0x0012_34FF);
    // DELTA, write-only, peeks as 0
    assert_eq!(c.peek(DELTA, ngfxe_emu_core::Width::W32), Some(0));
    assert_eq!(c.peek(COUNT, ngfxe_emu_core::Width::W32), None, "COUNT needs the time");
    assert_eq!(c.value_at(COUNT, Time(0)), 0x0012_34FF);
}

#[test]
fn a_restore_mid_count_counts_on_the_same() {
    let mut b = Bench::new("wd2");
    let mut a = timer4();
    b.wr32(&mut a, MODE, 1);
    b.wr32(&mut a, PRESCALER, 2);
    b.t = 1_000;
    b.wr32(&mut a, COUNT, 5_000);
    b.t = 300_000;
    let bytes = ngfxe_emu_state::save("timer4", &mut a).expect("saved");
    let mut twin = timer4();
    ngfxe_emu_state::load("timer4", &mut twin, &bytes).expect("restored");
    assert_eq!(twin, a);
    assert_eq!(b.rd32(&mut twin, COUNT), b.rd32(&mut a, COUNT));
    assert_eq!(twin.next_due(), a.next_due());
    // another clock is another build: the facts refuse it
    let mut slow = Counter::new(rtc::config(MASTER_HZ, None).expect("the RTCs' clock"));
    assert!(ngfxe_emu_state::load("timer4", &mut slow, &bytes).is_err());
    // a reset stops it; the zeros counted survive
    a.zeros = 3;
    a.reset(ResetKind::PowerOn, &mut Ctx::new("wd2"));
    assert_eq!((a.running(), a.next_due(), a.zeros), (false, Time::NEVER, 3));
}
