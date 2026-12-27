// SPDX-License-Identifier: MPL-2.0

//! The shared pins, from the MPU's side.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{NetId, ResetKind};
use ngfxe_ip_omap::omap1::gpio::{
    DATA_INPUT, DATA_OUTPUT, DIRECTION, Gpio, INTERRUPT_CONTROL, INTERRUPT_MASK, INTERRUPT_STATUS, PIN_CONTROL,
};

const IRQ: u16 = 1;

fn drive(b: &mut Bench, g: &mut Gpio, pin: u32, level: bool) {
    g.drive(pin, level, &mut b.cx.fx);
    b.drain();
}

#[test]
fn an_output_drives_its_level_and_tells_the_node_which_pins_moved() {
    let mut b = Bench::new("omap1");
    let mut g = Gpio::new(None);
    assert_eq!(g.driven(8), None, "every pin is an input at reset");
    b.wr16(&mut g, DATA_OUTPUT, 0);
    assert_eq!(g.take_moved(), 0, "an input's latch drives nothing");
    b.wr16(&mut g, DIRECTION, !(1 << 8) & 0xFFFF);
    assert_eq!((g.driven(8), g.take_moved()), (Some(false), 1 << 8));
    b.wr16(&mut g, DATA_OUTPUT, 1 << 8 | 1 << 2);
    assert_eq!((g.driven(8), g.take_moved()), (Some(true), 1 << 8));
    assert_eq!(b.rd16(&mut g, DATA_INPUT), 1 << 8, "an output reads its own level");
}

#[test]
fn an_edge_the_way_the_register_asks_sets_a_status_a_one_clears() {
    let mut b = Bench::new("omap1");
    let mut g = Gpio::new(Some(NetId(IRQ)));
    b.wr16(&mut g, INTERRUPT_CONTROL, 1 << 3);
    b.wr16(&mut g, INTERRUPT_MASK, !(1 << 3 | 1 << 5) & 0xFFFF);
    drive(&mut b, &mut g, 3, true);
    assert!(b.fab.is_pending(IRQ), "pin 3 rising");
    drive(&mut b, &mut g, 5, true);
    assert_eq!(b.rd16(&mut g, INTERRUPT_STATUS), 1 << 3, "pin 5 waits for its fall");
    drive(&mut b, &mut g, 5, false);
    b.wr16(&mut g, INTERRUPT_STATUS, 1 << 3);
    assert_eq!(b.rd16(&mut g, INTERRUPT_STATUS), 1 << 5);
    assert!(b.fab.is_pending(IRQ), "the line stands while a status does");
    b.wr16(&mut g, INTERRUPT_STATUS, 1 << 5);
    assert!(!b.fab.is_pending(IRQ));
}

#[test]
fn the_dsps_pins_are_out_of_the_mpus_reach() {
    let mut b = Bench::new("omap1");
    let mut g = Gpio::new(None);
    b.wr16(&mut g, DIRECTION, 0);
    g.take_moved();
    b.wr16(&mut g, PIN_CONTROL, 0xFF00);
    assert_eq!((g.driven(0), g.driven(8), g.take_moved()), (None, Some(true), 0x00FF));
    b.wr16(&mut g, DIRECTION, 0xFFFF);
    assert_eq!(
        b.rd16(&mut g, DIRECTION),
        0xFF00,
        "a write reaches the MPU's pins alone"
    );
}

#[test]
fn a_reset_makes_every_pin_an_input_and_the_board_drives_on() {
    let mut b = Bench::new("omap1");
    let mut g = Gpio::new(Some(NetId(IRQ)));
    b.wr16(&mut g, DIRECTION, 0xFFFE);
    b.wr16(&mut g, INTERRUPT_MASK, 0);
    drive(&mut b, &mut g, 4, true);
    let mut twin = Gpio::new(Some(NetId(IRQ)));
    g.take_moved();
    round_trip("gpio", &mut g, &mut twin);
    g.reset(ResetKind::PowerOn, &mut b.cx);
    b.drain();
    assert!(!b.fab.is_pending(IRQ));
    assert_eq!((g.driven(0), g.take_moved()), (None, 1));
    assert_eq!(b.rd16(&mut g, DATA_INPUT), 1 << 4);
}
