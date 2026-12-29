// SPDX-License-Identifier: MPL-2.0

//! The MPU timers, the 32 kHz timer and the watchdog.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{ClockDomain, NetId, ResetKind, Time, Timed};
use ngfxe_emu_state::{Loader, Visit, save};
use ngfxe_ip_omap::omap1::dsp::timer::DspTimer;
use ngfxe_ip_omap::omap1::timer::{self, AR, CLOCK_ENABLE, MpuTimer, ST};
use ngfxe_ip_omap::omap1::timer32k::{self, ARL, IT_ENA, TRB, TSS, Timer32k};
use ngfxe_ip_omap::omap1::watchdog::{self, WATCHDOG, Watchdog};

const IRQ: u16 = 1;
const BITE: u16 = 2;

/// A clock of 10 master ticks.
fn clock() -> ClockDomain {
    ClockDomain::new(10, 1).expect("a rate")
}

fn mpu_timer(b: &mut Bench) -> MpuTimer {
    let mut t = MpuTimer::new(Some(NetId(IRQ)));
    t.set_clock(Time::ZERO, Some(clock()), &mut b.cx.fx);
    t
}

/// The interrupts by the end of `clocks` clocks, the timer advanced where it is due, as a node does.
fn run<T: Timed>(b: &mut Bench, t: &mut T, clocks: u64) -> Vec<u64> {
    let mut at = Vec::new();
    let end = clocks * 10;
    while t.next_due().0 <= end {
        let due = t.next_due().0;
        let before = b.fab.raises(IRQ) + b.fab.raises(BITE);
        b.advance(t, due);
        if b.fab.raises(IRQ) + b.fab.raises(BITE) > before {
            at.push(due / 10);
        }
    }
    b.advance(t, end);
    at
}

#[test]
fn an_mpu_timer_interrupts_every_load_plus_one_counts() {
    let mut b = Bench::new("omap1");
    let mut t = mpu_timer(&mut b);
    b.wr32(&mut t, timer::LOAD, 4);
    // PTV 1: a count every 4 clocks, so 5 counts are 20 clocks
    b.wr32(&mut t, timer::CNTL, CLOCK_ENABLE | 1 << 2 | AR | ST);
    assert_eq!(run(&mut b, &mut t, 65), [20, 40, 60]);
    assert_eq!(
        b.rd32(&mut t, timer::READ),
        3,
        "a clock past the first count of the fourth round"
    );
}

#[test]
fn an_mpu_timer_without_ar_stops_at_zero_and_starts_again_on_a_write() {
    let mut b = Bench::new("omap1");
    let mut t = mpu_timer(&mut b);
    b.wr32(&mut t, timer::LOAD, 9);
    b.wr32(&mut t, timer::CNTL, CLOCK_ENABLE | ST);
    assert_eq!(run(&mut b, &mut t, 100), [20]);
    assert_eq!((b.rd32(&mut t, timer::READ), t.next_due()), (0, Time::NEVER));
    b.wr32(&mut t, timer::CNTL, CLOCK_ENABLE | ST);
    assert_eq!(run(&mut b, &mut t, 200), [120]);
}

#[test]
fn a_stopped_mpu_timer_keeps_its_count_and_so_does_one_whose_clock_stands() {
    let mut b = Bench::new("omap1");
    let mut t = mpu_timer(&mut b);
    b.wr32(&mut t, timer::LOAD, 100);
    b.wr32(&mut t, timer::CNTL, CLOCK_ENABLE | ST);
    b.advance(&mut t, 200);
    assert_eq!(b.rd32(&mut t, timer::READ), 90);
    t.set_clock(Time(200), None, &mut b.cx.fx);
    b.advance(&mut t, 400);
    assert_eq!((b.rd32(&mut t, timer::READ), t.next_due()), (90, Time::NEVER));
    t.set_clock(Time(400), Some(clock()), &mut b.cx.fx);
    b.advance(&mut t, 600);
    b.wr32(&mut t, timer::CNTL, CLOCK_ENABLE);
    b.advance(&mut t, 900);
    assert_eq!(b.rd32(&mut t, timer::READ), 80);
}

#[test]
fn an_mpu_timer_started_while_its_clock_stands_keeps_its_count_and_takes_the_load_when_the_clock_comes() {
    let mut b = Bench::new("omap1");
    let mut t = mpu_timer(&mut b);
    b.wr32(&mut t, timer::LOAD, 9);
    b.wr32(&mut t, timer::CNTL, CLOCK_ENABLE | ST);
    assert_eq!(run(&mut b, &mut t, 100), [20]);
    // as the 7710 does while it switches off: a wait for 0 ends at once
    t.set_clock(Time(1000), None, &mut b.cx.fx);
    b.wr32(&mut t, timer::CNTL, 0);
    b.wr32(&mut t, timer::LOAD, 4);
    b.wr32(&mut t, timer::CNTL, CLOCK_ENABLE | ST);
    assert_eq!((b.rd32(&mut t, timer::READ), t.next_due()), (0, Time::NEVER));
    let mut twin = mpu_timer(&mut b);
    twin.set_clock(Time(1000), None, &mut b.cx.fx);
    round_trip("timer", &mut t, &mut twin);
    for t in [&mut t, &mut twin] {
        t.set_clock(Time(2000), Some(clock()), &mut b.cx.fx);
        assert_eq!(t.next_due(), Time(2100), "5 counts of 2 clocks from the clock's return");
    }
    // stopped before the clock comes, it stays as it was
    b.advance(&mut t, 2040);
    assert_eq!(b.rd32(&mut t, timer::READ), 2);
    t.set_clock(Time(2040), None, &mut b.cx.fx);
    b.wr32(&mut t, timer::CNTL, CLOCK_ENABLE);
    b.wr32(&mut t, timer::CNTL, CLOCK_ENABLE | ST);
    b.wr32(&mut t, timer::CNTL, CLOCK_ENABLE);
    t.set_clock(Time(3000), Some(clock()), &mut b.cx.fx);
    assert_eq!((b.rd32(&mut t, timer::READ), t.next_due()), (2, Time::NEVER));
}

#[test]
fn an_mpu_timer_round_trips_and_its_node_gives_the_clock_again() {
    let mut b = Bench::new("omap1");
    let mut t = mpu_timer(&mut b);
    b.wr32(&mut t, timer::LOAD, 7);
    b.wr32(&mut t, timer::CNTL, CLOCK_ENABLE | AR | ST);
    b.advance(&mut t, 110);
    let mut twin = mpu_timer(&mut b);
    round_trip("timer", &mut t, &mut twin);
    assert_eq!(twin.next_due(), t.next_due());
}

fn sleep_timer() -> Timer32k {
    Timer32k::new(clock(), Some(NetId(IRQ)))
}

#[test]
fn the_32k_timer_interrupts_every_tvr_plus_one_sleep_clocks() {
    let mut b = Bench::new("omap1");
    let mut t = sleep_timer();
    b.wr32(&mut t, timer32k::TVR, 3);
    b.wr32(&mut t, timer32k::CR, ARL | IT_ENA | TRB | TSS);
    assert_ne!(
        b.rd32(&mut t, timer32k::CR) & TRB,
        0,
        "the load waits for the sleep clock"
    );
    // loaded at clock 1, then every fourth
    assert_eq!(run(&mut b, &mut t, 14), [5, 9, 13]);
    assert_eq!(b.rd32(&mut t, timer32k::CR), ARL | IT_ENA | TSS);
    assert_eq!(b.rd32(&mut t, timer32k::TCR), 2);
    let mut twin = sleep_timer();
    round_trip("timer32k", &mut t, &mut twin);
}

#[test]
fn the_32k_timer_without_arl_stops_and_clears_its_start() {
    let mut b = Bench::new("omap1");
    let mut t = sleep_timer();
    b.wr32(&mut t, timer32k::TVR, 3);
    b.wr32(&mut t, timer32k::CR, IT_ENA | TSS);
    assert_eq!(run(&mut b, &mut t, 40), [5]);
    assert_eq!(b.rd32(&mut t, timer32k::CR), IT_ENA);
}

#[test]
fn the_32k_timer_counts_silently_with_its_interrupt_off() {
    let mut b = Bench::new("omap1");
    let mut t = sleep_timer();
    b.wr32(&mut t, timer32k::TVR, 0);
    b.wr32(&mut t, timer32k::CR, ARL | TSS);
    assert!(run(&mut b, &mut t, 6).is_empty());
    assert_eq!(t.zeros, 5);
}

fn dog() -> Watchdog {
    Watchdog::new(clock(), Some(NetId(IRQ)), Some(NetId(BITE)))
}

#[test]
fn the_watchdog_bites_unless_a_new_value_is_loaded() {
    let mut b = Bench::new("omap1");
    let mut w = dog();
    let whole = 0x1_0000 * 256;
    assert_eq!(w.next_due(), Time(whole * 10), "the whole count from the power-on");
    b.advance(&mut w, 1000);
    b.wr16(&mut w, watchdog::COUNT, 9);
    assert_eq!(w.next_due(), Time(1000 + 10 * 256 * 10));
    b.advance(&mut w, 5000);
    b.wr16(&mut w, watchdog::COUNT, 9);
    assert_eq!(
        w.next_due(),
        Time(1000 + 10 * 256 * 10),
        "the same value again is no kick"
    );
    b.wr16(&mut w, watchdog::COUNT, 8);
    assert_eq!(w.next_due(), Time(5000 + 9 * 256 * 10));
    let due = w.next_due().0;
    b.advance(&mut w, due);
    assert_eq!((b.fab.raises(BITE), b.fab.raises(IRQ)), (1, 0));
}

#[test]
fn the_two_keys_make_the_watchdog_a_timer_and_mode_bit_15_makes_it_one_again() {
    let mut b = Bench::new("omap1");
    let mut w = dog();
    b.wr16(&mut w, watchdog::MODE, 0xF5);
    b.wr16(&mut w, watchdog::MODE, 0xA0);
    assert_eq!(b.rd16(&mut w, watchdog::MODE), 0);
    assert_eq!(
        w.next_due(),
        Time::NEVER,
        "a timer has to be started, and its clock let run"
    );
    w.set_clocked(Time::ZERO, true, &mut b.cx.fx);
    b.wr16(&mut w, watchdog::COUNT, 4);
    b.wr16(&mut w, watchdog::CNTL, watchdog::ST | watchdog::AR);
    assert_eq!(run(&mut b, &mut w, 25), [10, 20]);
    assert_eq!((b.fab.raises(IRQ), b.fab.raises(BITE)), (2, 0));
    b.wr16(&mut w, watchdog::MODE, WATCHDOG);
    assert_eq!(b.rd16(&mut w, watchdog::MODE), WATCHDOG);
    assert_eq!(w.next_due(), Time(250 + 0x1_0000 * 256 * 10));
}

#[test]
fn a_wrong_second_key_resets_the_chip() {
    let mut b = Bench::new("omap1");
    let mut w = dog();
    b.wr16(&mut w, watchdog::MODE, 0xF5);
    b.wr16(&mut w, watchdog::MODE, 0x00);
    assert_eq!(b.fab.raises(BITE), 1);
    assert_eq!(b.rd16(&mut w, watchdog::MODE), WATCHDOG);
    w.reset(ResetKind::PowerOn, &mut b.cx);
    assert!(w.guards);
    let mut twin = dog();
    round_trip("watchdog", &mut w, &mut twin);
}

/// `was` read into `new` from a section of version 1, which lacks the value at `waits`: whether a start waits for the
/// clock.
fn reads_version_1<T: Visit + PartialEq + core::fmt::Debug>(was: &mut T, mut new: T, waits: usize) {
    let mut then = save("t", was).expect("saved");
    assert_eq!(then.remove(waits), 0);
    let mut l = Loader::new("t", &then).of_version(1);
    new.visit(&mut l);
    assert_eq!((l.remaining(), l.into_error()), (0, None));
    assert_eq!(new, *was);
}

#[test]
fn sections_of_version_1_load() {
    let mut b = Bench::new("omap1");
    let mut t = mpu_timer(&mut b);
    b.wr32(&mut t, timer::LOAD, 100);
    b.wr32(&mut t, timer::CNTL, CLOCK_ENABLE | AR | ST);
    b.advance(&mut t, 270);
    let new = mpu_timer(&mut b);
    reads_version_1(&mut t, new, 23);

    let mut d = DspTimer::new(Some(NetId(IRQ)));
    (d.down.load, d.down.at_epoch, d.down.counting) = (100, 73, true);
    reads_version_1(&mut d, DspTimer::new(Some(NetId(IRQ))), 21);

    let dog = || Watchdog::new(clock(), Some(NetId(IRQ)), Some(NetId(BITE)));
    let mut w = dog();
    b.wr16(&mut w, watchdog::COUNT, 9);
    reads_version_1(&mut w, dog(), 25);
}
