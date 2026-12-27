// SPDX-License-Identifier: MPL-2.0

//! The MicroWire interface.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_core::{ClockDomain, NetId, Time, Timed};
use ngfxe_ip_omap::omap1::uwire::{
    AUTO_TX_EN, CLK_EN, CS_CMD, CS_TOGGLE_TX_EN, CSR, CSRB, DMA_TX_EN, Frame, IT_EN, RDRB, SR1, SR2, SR3, SR5, START,
    TDR, Uwire,
};

const TX: u16 = 1;
const RX: u16 = 2;
const DMA: u16 = 3;

/// The interface on a reference of a clock a tick, its serial clock at the reference over 2 and 2.
fn uwire(b: &mut Bench) -> Uwire {
    let mut u = Uwire::new([Some(NetId(TX)), Some(NetId(RX))], Some(NetId(DMA)));
    u.clock = ClockDomain::new(1, 1);
    b.wr16(&mut u, SR3, u32::from(CLK_EN));
    u
}

#[test]
fn a_command_goes_out_and_the_answer_comes_in_after_it() {
    let mut b = Bench::new("omap1");
    let mut u = uwire(&mut b);
    // a touch controller's eight bits out and sixteen in, on chip select 0
    b.wr16(&mut u, CSR, u32::from(CS_CMD) | 8 << 5 | 16);
    assert_eq!(u.take_selects(), Some(Some(0)));
    b.wr16(&mut u, TDR, 0x9300);
    assert_eq!(
        u.take_frame(),
        None,
        "without the automatic mode a word waits for its start"
    );
    b.wr16(&mut u, CSR, u32::from(CS_CMD | START) | 8 << 5 | 16);
    assert_eq!(
        u.take_frame(),
        Some(Frame {
            select: 0,
            data: 0x93,
            sent: 8,
            wanted: 16
        })
    );
    u.answer(0x7FF8);
    assert_eq!(b.rd16(&mut u, CSR) & u32::from(CSRB | RDRB), u32::from(CSRB));
    assert_eq!(u.next_due(), Time(24 * 4));
    b.advance(&mut u, 96);
    assert_eq!(b.rd16(&mut u, CSR) & u32::from(CSRB | RDRB), u32::from(RDRB));
    assert_eq!(b.rd16(&mut u, TDR), 0x7FF8);
    assert_eq!(b.rd16(&mut u, CSR) & u32::from(RDRB), 0, "a read empties it");
    b.wr16(&mut u, CSR, 0);
    assert_eq!((u.take_selects(), u.take_selects()), (Some(None), None));
}

#[test]
fn each_chip_select_has_its_divider() {
    let mut b = Bench::new("omap1");
    let mut u = uwire(&mut b);
    b.wr16(&mut u, SR1, 1 << 3);
    b.wr16(&mut u, SR2, 2 << 9);
    for (index, clocks) in [(0, 2 * 4), (3, 2 * 8)] {
        b.wr16(&mut u, CSR, u32::from(START) | index << 10 | 16 << 5);
        assert_eq!(u.next_due(), Time(b.t + 16 * clocks), "chip select {index}");
        let due = u.next_due().0;
        b.advance(&mut u, due);
        assert_eq!(b.rd16(&mut u, CSR) & u32::from(RDRB), 0, "nothing was asked for");
    }
}

#[test]
fn the_automatic_mode_sends_word_after_word_and_asks_the_dma_for_the_next() {
    let mut b = Bench::new("omap1");
    let mut u = uwire(&mut b);
    b.wr16(&mut u, CSR, 16 << 5);
    b.wr16(&mut u, SR5, u32::from(AUTO_TX_EN | CS_TOGGLE_TX_EN | DMA_TX_EN | IT_EN));
    assert!(b.fab.is_pending(DMA));
    b.wr16(&mut u, TDR, 0x1111);
    assert_eq!(u.take_frame().map(|f| f.data), Some(0x1111));
    assert_eq!(
        u.take_selects(),
        Some(Some(0)),
        "each word has a chip select of its own"
    );
    assert_eq!(
        (b.fab.raises(DMA), b.fab.is_pending(DMA)),
        (2, true),
        "the slot is free again"
    );
    b.wr16(&mut u, TDR, 0x2222);
    assert_eq!((u.take_frame(), b.fab.is_pending(DMA)), (None, false));
    let mut twin = uwire(&mut b);
    round_trip("uwire", &mut u, &mut twin);
    b.advance(&mut u, 64);
    assert_eq!((b.fab.raises(TX), b.fab.raises(RX), b.fab.raises(DMA)), (1, 0, 3));
    assert_eq!(u.take_frame().map(|f| f.data), Some(0x2222));
    b.advance(&mut u, 128);
    assert_eq!((b.fab.raises(TX), u.take_selects()), (2, Some(None)));
}

#[test]
fn bits_sent_and_bits_clocked_in_have_an_interrupt_each() {
    let mut b = Bench::new("omap1");
    let mut u = uwire(&mut b);
    b.wr16(&mut u, SR5, u32::from(IT_EN));
    for (bits, raises) in [(8 << 5, (1, 0)), (16, (1, 1)), (8 << 5 | 16, (2, 2))] {
        b.wr16(&mut u, CSR, u32::from(START) | bits);
        let due = u.next_due().0;
        b.advance(&mut u, due);
        assert_eq!((b.fab.raises(TX), b.fab.raises(RX)), raises, "{bits:#X}");
    }
}

#[test]
fn nothing_goes_out_while_its_clock_is_off() {
    let mut b = Bench::new("omap1");
    let mut u = uwire(&mut b);
    b.wr16(&mut u, SR3, 0);
    b.wr16(&mut u, CSR, u32::from(START) | 8 << 5);
    assert_eq!((u.take_frame(), b.rd16(&mut u, CSR) & u32::from(CSRB)), (None, 0));
}
