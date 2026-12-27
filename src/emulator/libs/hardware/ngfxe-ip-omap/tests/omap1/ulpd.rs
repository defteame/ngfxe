// SPDX-License-Identifier: MPL-2.0

//! The ultra-low-power module: the gauge of the sleep clock and the 48 MHz clock's lock.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_core::{ClockDomain, NetId, Time, Timed};
use ngfxe_ip_omap::omap1::ulpd::{
    COUNTER_32_LSB, COUNTER_HIGH_FREQ_LSB, COUNTER_HIGH_FREQ_MSB, DPLL_CTRL, GAUGING_CTRL, GAUGING_EN, IT_GAUGING,
    IT_STATUS, NO_REQUEST, PLL_ENABLE, STATUS_REQ, Ulpd,
};

const IRQ: u16 = 1;

/// The master is at 12 MHz: a reference clock a tick, a sleep clock every 12,000,000 / 32,768.
fn module() -> Ulpd {
    Ulpd::new(
        ClockDomain::from_hz(12_000_000, 32_768).expect("a rate"),
        ClockDomain::new(1, 1).expect("a rate"),
        Some(NetId(IRQ)),
    )
}

#[test]
fn a_gauging_counts_both_clocks_between_two_sleep_clocks() {
    let mut b = Bench::new("omap1");
    let mut u = module();
    b.t = 100;
    b.wr16(&mut u, GAUGING_CTRL, u32::from(GAUGING_EN));
    assert_eq!(u.next_due(), Time::NEVER);
    // 31 sleep clocks have passed: the gauge, which started at the first, stops at the 32nd
    b.t = 32 * 366;
    b.wr16(&mut u, GAUGING_CTRL, 0);
    assert_eq!(b.rd16(&mut u, IT_STATUS), 0);
    let due = u.next_due().0;
    assert_eq!(due, (32 * 12_000_000u64).div_ceil(32_768));
    b.advance(&mut u, due);
    assert_eq!(b.rd16(&mut u, IT_STATUS), u32::from(IT_GAUGING));
    assert!(b.fab.is_pending(IRQ));
    let slow = b.rd16(&mut u, COUNTER_32_LSB);
    let fast = b.rd16(&mut u, COUNTER_HIGH_FREQ_MSB) << 16 | b.rd16(&mut u, COUNTER_HIGH_FREQ_LSB);
    assert_eq!((slow, fast / slow), (31, 366));
    b.wr16(&mut u, GAUGING_CTRL, u32::from(GAUGING_EN));
    assert!(!b.fab.is_pending(IRQ), "the next gauging clears the last one's status");
    let mut twin = module();
    round_trip("ulpd", &mut u, &mut twin);
}

#[test]
fn the_48_mhz_pll_is_locked_once_enabled_and_nothing_asks_for_a_clock() {
    let mut b = Bench::new("omap1");
    let mut u = module();
    b.wr16(&mut u, DPLL_CTRL, 0x2200);
    assert_eq!(b.rd16(&mut u, DPLL_CTRL) & 1, 0);
    b.wr16(&mut u, DPLL_CTRL, 0x2200 | u32::from(PLL_ENABLE));
    assert_eq!(b.rd16(&mut u, DPLL_CTRL) & 1, 1);
    assert_eq!(b.rd16(&mut u, STATUS_REQ), u32::from(NO_REQUEST));
}
