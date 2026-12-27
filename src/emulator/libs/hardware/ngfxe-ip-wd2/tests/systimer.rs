// SPDX-License-Identifier: MPL-2.0

//! WD2's timers driven as the 7610's 4.0421.4 drives them: its boot's power-on wait and interrupt handler, its kernel's
//! tick, busy-wait and software interrupt.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{Ctx, NetId, ResetKind, Time, Timed};
use ngfxe_ip_wd2::systimer::{
    self, COUNT, DELTA, ID, MODE, PERIOD, PRESCALER, SPAN, STATE, STRIDE, SysTimerConfig, SysTimers, TIMERS,
};

/// The WD2 boards' master base: 2.34 GHz (the UPP line's).
const MASTER_HZ: u64 = 2_340_000_000;
/// The nets the bench's counters raise: 100 + n.
const NET0: u16 = 100;

fn block() -> SysTimers {
    block_at(123_500_000)
}

fn block_at(mcu_hz: u64) -> SysTimers {
    let clock = systimer::clock_on(MASTER_HZ, mcu_hz).expect("the timers' clock on the master base");
    let mut irq = [None; TIMERS];
    for (n, i) in irq.iter_mut().enumerate() {
        *i = Some(NetId(NET0 + n as u16));
    }
    let sleep = systimer::sleep_clock_on(MASTER_HZ).expect("the sleep timer's clock on the master base");
    SysTimers::new(&SysTimerConfig { clock, sleep, irq })
}

/// Master ticks of `n` counts (prescaler 0) from time zero: `ceil(n · 1440 / 19)`.
fn ticks(n: u64) -> u64 {
    (n * 1_440).div_ceil(19)
}

/// Timer `n`'s register `off`.
const fn at(n: u32, off: u32) -> u32 {
    n * STRIDE + off
}

#[test]
fn the_clock_is_the_mcu_over_four() {
    for (mcu_hz, ratio, counts) in [(123_500_000, (1_440, 19), 482_421), (104_000_000, (90, 1), 406_250)] {
        assert_eq!(systimer::clock_on(MASTER_HZ, mcu_hz).map(|d| d.ratio()), Some(ratio));
        assert_eq!(mcu_hz / 4 * 15_625 / 1_000_000, counts);
    }
    assert_eq!(systimer::clock_on(MASTER_HZ, 0), None);
    assert_eq!(systimer::clock_on(u64::MAX, 104_000_000), None);
}

/// Each counter's request has its bit, whatever raised it, until `STATE` is written 0.
#[test]
fn a_request_has_its_counter_s_bit() {
    let mut b = Bench::new("wd2");
    let mut t = block();
    assert_eq!(t.asks(), 0);
    for n in 0..TIMERS as u32 {
        b.wr32(&mut t, at(n, STATE), 1 << (n * 5));
        assert_eq!(t.asks(), 1 << n);
        b.wr32(&mut t, at(n, STATE), 0);
        assert_eq!(t.asks(), 0);
    }
    b.wr32(&mut t, at(4, MODE), 1);
    b.wr32(&mut t, at(4, COUNT), 7);
    assert_eq!(t.asks(), 0);
    b.advance(&mut t, ticks(7));
    b.wr32(&mut t, at(1, STATE), 1);
    assert_eq!(t.asks(), 0x12);
}

/// The 6600's 5.53.0 tick \[C:fw\]. Over a full second the 64 interrupts land on exact multiples of 15,625 µs.
#[test]
fn the_104_mhz_kernel_tick_keeps_time_over_a_second() {
    let mut b = Bench::new("wd2");
    let mut t = block_at(104_000_000);
    b.wr32(&mut t, at(0, MODE), 2);
    b.wr32(&mut t, at(0, PERIOD), 0x632EA);
    b.wr32(&mut t, at(0, COUNT), 0x632EA);
    for k in 1..=64u64 {
        let due = k * MASTER_HZ / 64;
        assert_eq!(t.next_due(), Time(due));
        b.advance(&mut t, due - 1);
        assert_eq!(b.rd32(&mut t, at(0, COUNT)), 1);
        b.advance(&mut t, due);
        assert_eq!(b.fab.raises(NET0) as u64, k);
        b.wr32(&mut t, at(0, STATE), 0);
    }
}

/// The sleep timer's clock, and the cellular software's deep sleep \[C:fw: `0xA35F8` of the 7610's 4.0421.4\]: Timer5, a
/// single run, holds the wanted time at 512 counts a tick of 15,625 µs and raises when it is over; woken earlier, the
/// software takes the ticks slept from its count.
#[test]
fn the_sleep_timer_keeps_time_at_512_counts_a_tick() {
    const SLEEP: u32 = systimer::SLEEP as u32;
    assert_eq!(
        systimer::sleep_clock_on(MASTER_HZ).map(|d| d.ratio()),
        Some((9_140_625, 128)),
        "2.34 GHz over 32,768 Hz"
    );
    assert_eq!(systimer::sleep_clock_on(0), None);
    let mut b = Bench::new("wd2");
    let mut t = block();
    let tick = MASTER_HZ / 64;
    b.wr32(&mut t, at(SLEEP, MODE), 1);
    // 200 ticks, over at their time
    b.wr32(&mut t, at(SLEEP, COUNT), 200 * 512);
    b.wr32(&mut t, at(SLEEP, STATE), 0);
    assert_eq!(t.next_due(), Time(200 * tick));
    b.advance(&mut t, 200 * tick);
    assert_eq!((b.rd32(&mut t, at(SLEEP, STATE)), b.fab.raises(NET0 + 5)), (1, 1));
    assert_eq!(b.rd32(&mut t, at(SLEEP, COUNT)), 0);
    // 5,048 ticks, the longest sleep, woken after 100 and a half
    b.wr32(&mut t, at(SLEEP, COUNT), 5_048 * 512);
    b.wr32(&mut t, at(SLEEP, STATE), 0);
    b.advance(&mut t, 300 * tick + tick / 2);
    let left = b.rd32(&mut t, at(SLEEP, COUNT));
    assert_eq!((5_048 * 512 - left) / 512, 100, "the ticks slept");
}

#[test]
fn the_boot_power_on_wait_raises_after_its_count() {
    let mut b = Bench::new("wd2");
    let mut t = block();
    // 0x3A04: MODE 2, PERIOD and COUNT 21,000,000, STATE 0
    b.wr32(&mut t, at(0, MODE), 2);
    b.wr32(&mut t, at(0, PERIOD), 21_000_000);
    b.wr32(&mut t, at(0, COUNT), 21_000_000);
    b.wr32(&mut t, at(0, STATE), 0);
    assert_eq!(b.fab.raises(NET0), 0);
    let due = t.next_due();
    assert_eq!(due, Time(ticks(21_000_000)), "0.680 s on");
    b.advance(&mut t, due.0 - 1);
    assert_eq!((b.rd32(&mut t, at(0, STATE)), b.fab.raises(NET0)), (0, 0));
    assert_eq!(b.rd32(&mut t, at(0, COUNT)), 1);
    b.advance(&mut t, due.0);
    assert_eq!(b.fab.raises(NET0), 1, "the request at the zero");
    assert_eq!(b.rd32(&mut t, at(0, STATE)), 1);
    assert_eq!(b.rd32(&mut t, at(0, COUNT)), 21_000_000, "reloaded");
    // 0x3898, its handler: PERIOD 0, COUNT 0, STATE 1, MODE 0; the wait (0x3A6C) then reads STATE 1
    b.wr32(&mut t, at(0, PERIOD), 0);
    b.wr32(&mut t, at(0, COUNT), 0);
    b.wr32(&mut t, at(0, STATE), 1);
    b.wr32(&mut t, at(0, MODE), 0);
    assert_eq!(b.rd32(&mut t, at(0, STATE)), 1);
    assert_eq!(
        b.fab.lowers(NET0),
        0,
        "the request still high: the handler disables it at the controller"
    );
    assert_eq!(t.next_due(), Time::NEVER, "stopped");
    assert_eq!(t.t[0].zeros, 1);
}

#[test]
fn the_kernel_tick_reloads_and_is_acknowledged_at_state() {
    let mut b = Bench::new("wd2");
    let mut t = block();
    // 0x50319FF0 and 0x5031A02C: MODE 2, PERIOD the tick, COUNT the tick, STATE 0
    b.wr32(&mut t, at(0, MODE), 2);
    b.wr32(&mut t, at(0, PERIOD), 0x75C75);
    b.wr32(&mut t, at(0, COUNT), 0x75C75);
    b.wr32(&mut t, at(0, STATE), 0);
    for k in 1..=3u64 {
        let due = t.next_due();
        assert_eq!(due, Time(ticks(k * 0x75C75)), "tick {k}");
        b.advance(&mut t, due.0);
        assert_eq!(b.fab.raises(NET0) as u64, k);
        // the tick's handler (0x50319EE0): STATE 0
        b.wr32(&mut t, at(0, STATE), 0);
        assert_eq!(b.fab.lowers(NET0) as u64, k);
    }
    assert_eq!(t.t[0].zeros, 3);
}

#[test]
fn the_kernel_busy_wait_runs_once() {
    let mut b = Bench::new("wd2");
    let mut t = block();
    // 0x5031B800: Timer2, MODE 1, PRESCALER 0, COUNT n, then STATE polled
    for (round, n) in [(1u64, 1_000u32), (2, 50)] {
        b.wr32(&mut t, at(2, MODE), 1);
        b.wr32(&mut t, at(2, PRESCALER), 0);
        b.wr32(&mut t, at(2, STATE), 0);
        let start = b.t;
        b.wr32(&mut t, at(2, COUNT), n);
        let due = t.next_due();
        assert!(due.0 > start);
        b.advance(&mut t, due.0);
        assert_eq!(b.rd32(&mut t, at(2, STATE)), 1, "round {round}");
        assert_eq!(b.rd32(&mut t, at(2, COUNT)), 0, "a single run stops at 0");
        assert_eq!(t.next_due(), Time::NEVER);
        assert_eq!(b.fab.raises(NET0 + 2) as u64, round);
    }
}

/// The kernel's tick queue on Timer1 (`0x5031A37C`, `0x5031A428`): a single run started at `0x7FFFFFFF`, `STATE` 0,
/// then `COUNT` written the first link's counts; 0, a wait of 0 ms, reaches its zero at once and raises its request,
/// which the handler (`0x5031A3D8`) takes; a run reloaded from `PERIOD` and written 0 still waits a whole turn.
#[test]
fn a_single_run_written_zero_ends_at_once() {
    let mut b = Bench::new("wd2");
    let mut t = block();
    b.wr32(&mut t, at(1, MODE), 1);
    b.wr32(&mut t, at(1, COUNT), 0x7FFF_FFFF);
    b.wr32(&mut t, at(1, STATE), 0);
    assert_eq!(b.fab.raises(NET0 + 1), 0);
    b.wr32(&mut t, at(1, COUNT), 0);
    assert_eq!(t.next_due(), Time(b.t), "due at once");
    b.advance(&mut t, b.t);
    assert_eq!((b.fab.raises(NET0 + 1), b.rd32(&mut t, at(1, STATE))), (1, 1));
    assert_eq!((b.rd32(&mut t, at(1, COUNT)), t.t[1].zeros), (0, 1));
    assert_eq!(t.next_due(), Time::NEVER, "a single run stops at its end");
    // the handler: STATE 1, then the queue empty: MODE 0
    b.wr32(&mut t, at(1, STATE), 1);
    b.wr32(&mut t, at(1, MODE), 0);
    assert_eq!(b.fab.raises(NET0 + 1), 1);
    // a reloading run written 0 keeps the whole turn
    b.wr32(&mut t, at(4, MODE), 2);
    b.wr32(&mut t, at(4, PERIOD), 100);
    b.wr32(&mut t, at(4, COUNT), 0);
    assert_eq!(t.t[4].zero_time(), Time(b.t + ticks(1 << 32)));
}

/// A single run that has ended stays at 0 whatever is written but `COUNT`: `MODE` 1 again (the kernel's helper writes it
/// six times, `0x5031C250`) starts no new turn and leaves the flag as it was, and `COUNT` written starts it. The same
/// for a run whose count was never written.
#[test]
fn a_single_run_that_has_ended_stays_ended() {
    let mut b = Bench::new("wd2");
    for n in 0..TIMERS as u32 {
        let (mut t, net) = (block(), NET0 + n as u16);
        let raises = b.fab.raises(net);
        b.wr32(&mut t, at(n, MODE), 1);
        assert_eq!(t.next_due(), Time::NEVER, "timer {n}: no count yet");
        b.wr32(&mut t, at(n, COUNT), 1_000);
        let due = t.next_due().0;
        b.advance(&mut t, due);
        assert_eq!((b.rd32(&mut t, at(n, STATE)), b.fab.raises(net) - raises), (1, 1));
        for flag in [1, 0] {
            b.wr32(&mut t, at(n, STATE), flag);
            for off in [MODE, PRESCALER, PERIOD, MODE] {
                b.wr32(&mut t, at(n, off), u32::from(off == MODE));
                b.advance(&mut t, b.t + ticks(500));
                assert_eq!(t.next_due(), Time::NEVER, "timer {n}: no zero to come");
                assert_eq!((b.rd32(&mut t, at(n, COUNT)), b.rd32(&mut t, at(n, STATE))), (0, flag));
            }
        }
        assert_eq!((b.fab.raises(net) - raises, t.t[n as usize].zeros), (1, 1));
        b.wr32(&mut t, at(n, COUNT), 1_000);
        let due = t.next_due().0;
        b.advance(&mut t, due);
        assert_eq!((b.rd32(&mut t, at(n, STATE)), b.fab.raises(net) - raises), (1, 2));
    }
}

/// The cellular software's light sleep of one tick (flash `0xA392C` of the 7610's 4.0421.4): `COUNT` the rest of the
/// tick, `MODE` 1 six times, `STATE` 0, the MCU stopped; on waking `COUNT` tells the ticks slept. The rest runs out
/// between two of the six: `COUNT` still says one tick, however late another interrupt ends the sleep.
#[test]
fn a_tick_that_ends_as_the_light_sleep_starts_is_one_tick_slept() {
    const TICK: u32 = 0x75C75;
    let mut b = Bench::new("wd2");
    let mut t = block();
    b.wr32(&mut t, at(0, MODE), 2);
    b.wr32(&mut t, at(0, PERIOD), TICK);
    b.wr32(&mut t, at(0, COUNT), TICK);
    b.advance(&mut t, ticks(u64::from(TICK) - 40));
    let rest = b.rd32(&mut t, at(0, COUNT));
    assert_eq!((rest, b.rd32(&mut t, at(0, STATE))), (40, 0));
    b.wr32(&mut t, at(0, COUNT), rest);
    for _ in 0..6 {
        b.wr32(&mut t, at(0, MODE), 1);
        b.advance(&mut t, b.t + ticks(12));
    }
    b.wr32(&mut t, at(0, STATE), 0);
    // a block of the radio's wakes it three ticks on
    b.advance(&mut t, b.t + ticks(3 * u64::from(TICK)));
    let count = b.rd32(&mut t, at(0, COUNT));
    assert_eq!(TICK.wrapping_sub(count) / TICK, 1, "the ticks slept, COUNT {count:#x}");
    // it goes on with the tick, reloaded
    b.wr32(&mut t, at(0, MODE), 2);
    b.wr32(&mut t, at(0, COUNT), 0x7FFF_FFFF);
    b.wr32(&mut t, at(0, STATE), 0);
    b.wr32(&mut t, at(0, COUNT), TICK);
    assert_eq!(t.next_due(), Time(b.t + ticks(u64::from(TICK))));
}

#[test]
fn state_written_one_raises_a_software_request() {
    let mut b = Bench::new("wd2");
    let mut t = block();
    // 0x5031A178: Timer4's STATE 1
    b.wr32(&mut t, at(4, STATE), 1);
    assert_eq!((b.fab.raises(NET0 + 4), b.rd32(&mut t, at(4, STATE))), (1, 1));
    b.wr32(&mut t, at(4, STATE), 1);
    assert_eq!(b.fab.raises(NET0 + 4), 1, "a level: no second raise");
    b.wr32(&mut t, at(4, STATE), 0);
    assert_eq!(b.fab.lowers(NET0 + 4), 1);
}

#[test]
fn counts_are_32_bits_wide() {
    let mut b = Bench::new("wd2");
    let mut t = block();
    b.wr32(&mut t, at(1, COUNT), 0x7FFF_FFFF);
    assert_eq!(b.rd32(&mut t, at(1, COUNT)), 0x7FFF_FFFF);
    b.wr32(&mut t, at(1, MODE), 1);
    b.advance(&mut t, ticks(5));
    assert_eq!(b.rd32(&mut t, at(1, COUNT)), 0x7FFF_FFFA);
    // a reloading count of 0 reaches its zero a whole turn later
    b.wr32(&mut t, at(3, MODE), 2);
    assert_eq!(t.t[3].zero_time(), Time(b.t + ticks(1 << 32)));
}

#[test]
fn id_and_period_read_back_and_other_offsets_are_unknown() {
    let mut b = Bench::new("wd2");
    let mut t = block();
    b.wr32(&mut t, at(5, ID), 0x1234_5678);
    b.wr32(&mut t, at(5, PERIOD), 0x1C2);
    assert_eq!(
        (b.rd32(&mut t, at(5, ID)), b.rd32(&mut t, at(5, PERIOD))),
        (0x1234_5678, 0x1C2)
    );
    let (unk_r, unk_w, ..) = b.refused();
    let _ = b.rd32(&mut t, at(0, 0x1C));
    b.wr32(&mut t, at(6, MODE), 2);
    let (r, w, ..) = b.refused();
    assert_eq!((r - unk_r, w - unk_w), (1, 1));
}

/// A quiet word is what a read gives, and that read moves nothing; there is none where a zero has come that is still to
/// be raised, nor where no register is read.
#[test]
fn a_quiet_word_is_a_read_that_moves_nothing() {
    let mut b = Bench::new("wd2");
    let mut t = block();
    // reloaded, a single run, stopped, every third tick, stopped with its request up, the sleep timer
    for (n, mode, prescaler, period, count, state) in [
        (0, 2, 0, 1_009, 500, 0),
        (1, 1, 0, 9, 3_001, 0),
        (2, 0, 0, 7, 5, 0),
        (3, 2, 2, 401, 100, 0),
        (4, 0, 1, 0, 0, 1),
        (5, 1, 0, 3, 2, 0),
    ] {
        for (off, v) in [
            (ID, 0x100 + n),
            (PRESCALER, prescaler),
            (PERIOD, period),
            (MODE, mode),
            (COUNT, count),
            (STATE, state),
        ] {
            b.wr32(&mut t, at(n, off), v);
        }
    }
    let (mut quiet, mut late) = (0, 0);
    for k in 0..4_000u64 {
        let now = k * 1_009;
        // the zeros raised at every fourth look alone
        if k % 4 == 0 {
            b.advance(&mut t, now);
        }
        b.t = now;
        for off in (0..SPAN + STRIDE).step_by(4) {
            let mut read = t.clone();
            let refused = b.refused();
            let value = b.rd32(&mut read, off);
            let known = b.refused() == refused;
            match t.quiet_word(off, Time(now)) {
                Some(v) => {
                    assert_eq!((v, known, &read), (value, true, &t), "{off:#x} at {now}");
                    quiet += 1;
                }
                None if known => {
                    assert_ne!(read, t, "{off:#x} at {now}");
                    late += 1;
                }
                None => assert!(off >= SPAN || matches!(off % STRIDE, DELTA | 0x1C), "{off:#x}"),
            }
        }
    }
    assert!(quiet > 100_000 && late > 500, "{quiet} {late}");
}

#[test]
fn the_block_round_trips_and_resets() {
    let mut b = Bench::new("wd2");
    let mut a = block();
    let mut z = block();
    b.wr32(&mut a, at(0, MODE), 2);
    b.wr32(&mut a, at(0, PERIOD), 1_000);
    b.wr32(&mut a, at(0, COUNT), 1_000);
    b.advance(&mut a, ticks(1_500));
    round_trip("wd2.timers", &mut a, &mut z);
    assert_eq!(z.next_due(), a.next_due());
    let mut cx = Ctx::new("wd2");
    a.reset(ResetKind::PowerOn, &mut cx);
    assert_eq!(a.next_due(), Time::NEVER);
    assert!(a.t.iter().all(|c| c.mode == 0 && c.state == 0));
    assert_eq!(a.t[0].zeros, 1, "the zeros' count survives");
}
