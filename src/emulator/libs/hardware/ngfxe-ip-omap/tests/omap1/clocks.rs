// SPDX-License-Identifier: MPL-2.0

//! The clock manager, DPLL1 and the blocks of kept registers.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::ResetKind;
use ngfxe_ip_omap::omap1::clocks::{
    ARM_RST, CKCTL, Clkm, DSP_EN, DSP_RST, Dpll, IDLECT1, IDLECT2, IDLTIM_ARM, LOCK, Orders, PER_EN, PLL_ENABLE,
    RSTCT1, RSTCT2, SETARM_IDLE, SW_RST, SYSST, enable, status,
};
use ngfxe_ip_omap::omap1::latches::{self, Block, Latches};

#[test]
fn the_dividers_are_powers_of_two_of_dpll1() {
    let mut b = Bench::new("omap1");
    let mut c = Clkm::new();
    assert_eq!((c.arm_div(), c.tc_div(), c.per_div()), (1, 1, 1));
    // two bits each from bit 8 down: the traffic controller, the DSP, the MPU, the LCD and the peripherals, each at a
    // rate of its own; the timers on the reference
    b.wr16(&mut c, CKCTL, 0b10_01_00_11_01);
    assert_eq!(
        (c.per_div(), c.lcd_div(), c.arm_div(), c.dsp_div(), c.tc_div()),
        (2, 8, 1, 2, 4)
    );
    assert!(!c.timers_on_dpll());
    assert!(c.take_orders().has(Orders::CLOCKS));
    assert_eq!(c.take_orders(), Orders::NONE, "an order is given once");
}

#[test]
fn a_sleep_is_ordered_once_and_reads_until_the_wake() {
    let mut b = Bench::new("omap1");
    let mut c = Clkm::new();
    b.wr16(&mut c, IDLECT1, u32::from(SETARM_IDLE) | 0x400);
    assert!(c.take_orders().has(Orders::SLEEP));
    assert!(c.sleeps());
    c.wake();
    assert_eq!(b.rd16(&mut c, IDLECT1), 0x400);
    assert!(!c.timers_idle());
    b.wr16(&mut c, IDLECT1, u32::from(IDLTIM_ARM) | 0x400);
    assert!(c.timers_idle() && !c.sleeps());
    b.wr16(&mut c, IDLECT2, u32::from(enable::TIMCK | enable::PERCK));
    assert!(c.on(enable::TIMCK) && !c.on(enable::GPIOCK));
    let mut twin = Clkm::new();
    c.take_orders();
    round_trip("clkm", &mut c, &mut twin);
}

#[test]
fn the_reset_register_tells_the_chip_the_mpu_and_the_dsp_apart() {
    let mut b = Bench::new("omap1");
    let ask = |b: &mut Bench, v: u16| {
        let mut c = Clkm::new();
        b.wr16(&mut c, RSTCT1, u32::from(v));
        let o = c.take_orders();
        (o.has(Orders::RESET_CHIP), o.has(Orders::RESET_MPU), c.rstct1)
    };
    assert_eq!(ask(&mut b, SW_RST), (true, false, 0));
    assert_eq!(
        ask(&mut b, ARM_RST),
        (true, false, 0),
        "the MPU's reset with the DSP off is the chip's"
    );
    assert_eq!(ask(&mut b, ARM_RST | DSP_EN), (false, true, DSP_EN));
    assert_eq!(ask(&mut b, DSP_EN | DSP_RST), (false, false, DSP_EN | DSP_RST));
    let mut c = Clkm::new();
    b.wr16(&mut c, RSTCT2, u32::from(PER_EN));
    assert!(c.take_orders().has(Orders::PERIPHERALS));
}

#[test]
fn the_causes_stand_until_a_zero_clears_them() {
    let mut b = Bench::new("omap1");
    let mut c = Clkm::new();
    let first = u32::from(status::POR | status::EXT_RST | status::ARM_MCRST);
    assert_eq!(b.rd16(&mut c, SYSST), first);
    b.wr16(&mut c, SYSST, 0);
    assert_eq!(b.rd16(&mut c, SYSST), 0);
    c.restarted(status::ARM_WDRST);
    assert_eq!(b.rd16(&mut c, SYSST), u32::from(status::ARM_WDRST | status::ARM_MCRST));
    b.wr16(&mut c, SYSST, u32::from(status::POR));
    assert_eq!(b.rd16(&mut c, SYSST), 0, "a one written sets no cause");
    c.dsp_idle = true;
    assert_eq!(b.rd16(&mut c, SYSST), u32::from(status::IDLE_DSP));
}

#[test]
fn dpll1_multiplies_and_divides_once_enabled() {
    let mut b = Bench::new("omap1");
    let mut p = Dpll::new();
    assert_eq!(
        (b.rd16(&mut p, 0), p.ratio()),
        (0x2002, (1, 1)),
        "in bypass at power-on"
    );
    // times 14 of a 12 MHz reference: 168 MHz
    b.wr16(&mut p, 0, 14 << 7 | u32::from(PLL_ENABLE));
    assert!(p.take_moved() && !p.take_moved());
    assert_eq!(p.ratio(), (14, 1));
    assert_eq!(b.rd16(&mut p, 0) & u32::from(LOCK), 1, "locked at once");
    b.wr16(&mut p, 0, 25 << 7 | 1 << 5 | u32::from(PLL_ENABLE));
    assert_eq!(p.ratio(), (25, 2));
    let mut twin = Dpll::new();
    p.take_moved();
    round_trip("dpll", &mut p, &mut twin);
}

/// Every block of kept registers.
const BLOCKS: [&Block; 10] = [
    &latches::CONFIG,
    &latches::TRAFFIC,
    &latches::BRIDGE_PRIVATE,
    &latches::BRIDGE_PUBLIC,
    &latches::MPUI,
    &latches::LOCAL_BUS,
    &latches::UART_SWITCH,
    &latches::DSP_CLKM,
    &latches::JTAG_ID,
    &latches::DIE_ID,
];

#[test]
fn a_block_keeps_what_software_may_write_and_resets_to_its_table() {
    for block in BLOCKS {
        let mut b = Bench::new("omap1");
        let mut l = Latches::new(block);
        assert!(block.rows.len() <= latches::MOST, "{}", block.name);
        assert!(block.rows.is_sorted_by_key(|r| r.off), "{}", block.name);
        for r in block.rows {
            assert_eq!(b.rd32(&mut l, r.off), r.reset, "{}", r.name);
            b.wr32(&mut l, r.off, 0xA5A5_0F0F);
            let kept = if r.rw { 0xA5A5_0F0F } else { r.reset };
            assert_eq!(b.rd32(&mut l, r.off), kept, "{}", r.name);
            assert_eq!(
                (l.take_written(r.off), l.take_written(r.off)),
                (r.rw, false),
                "{}",
                r.name
            );
        }
        let mut twin = Latches::new(block);
        round_trip("latches", &mut l, &mut twin);
        l.reset(ResetKind::PowerOn, &mut b.cx);
        assert_eq!(l.v, Latches::new(block).v, "{}", block.name);
        let ro = block.rows.iter().filter(|r| !r.rw).count() as u64;
        assert_eq!(b.refused(), (0, 0, 0, 0, ro), "{}", block.name);
    }
}

#[test]
fn a_block_refuses_an_offset_it_has_no_register_at() {
    let mut b = Bench::new("omap1");
    let mut l = Latches::new(&latches::CONFIG);
    b.rd32(&mut l, 0x3C);
    b.wr32(&mut l, 0x3C, 1);
    assert_eq!(b.refused(), (1, 1, 0, 0, 0));
}
