// SPDX-License-Identifier: MPL-2.0

//! The MPU's own pins and the keyboard's lines.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_core::{ClockDomain, NetId, Time, Timed};
use ngfxe_ip_omap::omap1::mpuio::{
    DEBOUNCING, EVENT_MODE, GPIO_INT, GPIO_LATCH, GPIO_MASKIT, INPUT_LATCH, INT_EDGE, IO_CNTL, KBC, KBD_INT,
    KBD_MASKIT, KBR_LATCH, Mpuio, OUTPUT, SET_EVENT_MODE,
};

const KEY: u16 = 1;
const PIN: u16 = 2;

/// A sleep clock of 100 master ticks.
fn block() -> Mpuio {
    Mpuio::new(
        ClockDomain::new(100, 1).expect("a rate"),
        Some(NetId(KEY)),
        Some(NetId(PIN)),
    )
}

fn drive(b: &mut Bench, m: &mut Mpuio, pin: u32, level: bool) {
    m.drive(pin, level, Time(b.t), &mut b.cx.fx);
    b.drain();
}

fn rows(b: &mut Bench, m: &mut Mpuio, rows: u8) {
    m.drive_rows(rows, Time(b.t), &mut b.cx.fx);
    b.drain();
}

#[test]
fn a_key_asks_a_sleep_clock_later_and_its_request_is_the_low_row() {
    let mut b = Bench::new("omap1");
    let mut m = block();
    assert_eq!((b.rd16(&mut m, KBR_LATCH), b.rd16(&mut m, KBD_INT)), (0xFF, 0));
    b.t = 250;
    rows(&mut b, &mut m, 0xFB);
    assert_eq!((b.rd16(&mut m, KBR_LATCH), m.next_due()), (0xFB, Time(300)));
    b.advance(&mut m, 300);
    assert!(b.fab.is_pending(KEY));
    assert_eq!(b.rd16(&mut m, KBD_INT), 1);
    // the scan masks it, moves the columns and reads the rows
    b.wr16(&mut m, KBD_MASKIT, 1);
    assert!(!b.fab.is_pending(KEY));
    b.wr16(&mut m, KBC, 0xFE);
    assert!(m.take_columns_moved() && !m.take_columns_moved());
    assert_eq!(m.columns, 0xFE);
    rows(&mut b, &mut m, 0xFF);
    b.advance(&mut m, 500);
    b.wr16(&mut m, KBD_MASKIT, 0);
    assert!(!b.fab.is_pending(KEY), "no row is low any more");
}

#[test]
fn a_row_low_for_less_than_a_sleep_clock_asks_nothing() {
    let mut b = Bench::new("omap1");
    let mut m = block();
    b.t = 110;
    rows(&mut b, &mut m, 0xFE);
    b.t = 150;
    rows(&mut b, &mut m, 0xFF);
    b.advance(&mut m, 1000);
    assert_eq!((b.fab.raises(KEY), m.next_due()), (0, Time::NEVER));
}

#[test]
fn a_pins_event_waits_for_its_debouncing_and_a_read_clears_it() {
    let mut b = Bench::new("omap1");
    let mut m = block();
    b.wr16(&mut m, INT_EDGE, 1 << 3);
    b.wr16(&mut m, DEBOUNCING, 4);
    b.t = 50;
    drive(&mut b, &mut m, 3, true);
    assert_eq!(
        b.rd16(&mut m, INPUT_LATCH),
        1 << 3,
        "the pins read without the debouncing"
    );
    assert_eq!(m.next_due(), Time(500), "the next sleep clock and four more");
    b.advance(&mut m, 500);
    assert!(b.fab.is_pending(PIN));
    assert_eq!(b.rd16(&mut m, GPIO_INT), 1 << 3);
    assert!(!b.fab.is_pending(PIN));
    assert_eq!(b.rd16(&mut m, GPIO_INT), 0);
    // the fall is not the edge asked for
    drive(&mut b, &mut m, 3, false);
    b.advance(&mut m, 2000);
    assert_eq!(b.fab.raises(PIN), 1);
}

#[test]
fn a_pulse_shorter_than_the_debouncing_is_no_event() {
    let mut b = Bench::new("omap1");
    let mut m = block();
    b.wr16(&mut m, INT_EDGE, 1);
    b.wr16(&mut m, DEBOUNCING, 4);
    drive(&mut b, &mut m, 0, true);
    b.advance(&mut m, 300);
    drive(&mut b, &mut m, 0, false);
    b.advance(&mut m, 5000);
    assert_eq!(b.fab.raises(PIN), 0);
}

#[test]
fn an_event_on_the_chosen_pin_latches_them_all() {
    let mut b = Bench::new("omap1");
    let mut m = block();
    b.wr16(&mut m, INT_EDGE, 1 << 2);
    b.wr16(&mut m, EVENT_MODE, u32::from(SET_EVENT_MODE) | 2 << 1);
    drive(&mut b, &mut m, 9, true);
    drive(&mut b, &mut m, 2, true);
    b.advance(&mut m, 100);
    drive(&mut b, &mut m, 9, false);
    b.advance(&mut m, 1000);
    assert_eq!(b.rd16(&mut m, GPIO_LATCH), 1 << 9 | 1 << 2);
}

#[test]
fn an_output_drives_and_a_mask_holds_the_request_back() {
    let mut b = Bench::new("omap1");
    let mut m = block();
    b.wr16(&mut m, OUTPUT, 1 << 1);
    assert_eq!(m.driven(1), None);
    b.wr16(&mut m, IO_CNTL, !(1 << 1) & 0xFFFF);
    assert_eq!(m.driven(1), Some(true));
    b.wr16(&mut m, INT_EDGE, 1 << 4);
    drive(&mut b, &mut m, 4, true);
    b.advance(&mut m, 200);
    b.wr16(&mut m, GPIO_MASKIT, 1 << 4);
    assert!(!b.fab.is_pending(PIN));
    assert_eq!(b.rd16(&mut m, GPIO_INT), 0, "a masked event does not read");
    b.wr16(&mut m, GPIO_MASKIT, 0);
    assert_eq!(b.rd16(&mut m, GPIO_INT), 1 << 4, "it waited for its mask to go");
    let mut twin = block();
    round_trip("mpuio", &mut m, &mut twin);
}
