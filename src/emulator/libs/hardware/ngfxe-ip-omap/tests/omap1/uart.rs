// SPDX-License-Identifier: MPL-2.0

//! The UARTs.

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{ClockDomain, LinkItem, NetId, ResetKind, Time, Timed};
use ngfxe_ip_omap::omap1::uart::{
    self, AUTO_CTS_EN, AUTO_RTS_EN, DIV_EN, DMA_MODE, ENHANCED_EN, FIFO_EN, IER, IIR, LCR, LCR_EFR, LOOPBACK_EN, LSR,
    MCR, MCR_RTS, MDR1, MSR, RHR, SPR, SSR, TCR_TLR, Uart, UartNets, enable, line, source,
};

const IRQ: u16 = 1;
const TX_DMA: u16 = 2;
const RX_DMA: u16 = 3;
/// `LCR`: eight data bits, no parity, one stop bit.
const LCR_8N1: u32 = 3;
/// A character at divisor 3 of 48 MHz, a clock a tick: ten bits of 48.
const CHAR: u64 = 480;

fn uart() -> Uart {
    Uart::new(UartNets {
        irq: Some(NetId(IRQ)),
        tx_dma: Some(NetId(TX_DMA)),
        rx_dma: Some(NetId(RX_DMA)),
    })
}

/// A UART at 1 Mbit/s with its FIFOs on, `fcr` beside them.
fn running(b: &mut Bench, fcr: u8) -> Uart {
    let mut u = uart();
    u.set_clock(ClockDomain::new(1, 1), Time(b.t), &mut b.cx.fx);
    b.wr(&mut u, LCR, 1, u32::from(DIV_EN));
    b.wr(&mut u, RHR, 1, 3);
    b.wr(&mut u, IER, 1, 0);
    b.wr(&mut u, LCR, 1, LCR_8N1);
    b.wr(&mut u, IIR, 1, u32::from(FIFO_EN | fcr));
    b.wr(&mut u, MDR1, 1, 0);
    assert!(u.runs());
    u
}

/// `EFR` set to `efr` with its enhanced functions on, `TCR` and `TLR` to `tcr` and `tlr`.
fn enhanced(b: &mut Bench, u: &mut Uart, efr: u8, tcr: u8, tlr: u8) {
    b.wr(u, LCR, 1, u32::from(LCR_EFR));
    b.wr(u, IIR, 1, u32::from(efr | ENHANCED_EN));
    b.wr(u, LCR, 1, LCR_8N1);
    b.wr(u, MCR, 1, u32::from(TCR_TLR | MCR_RTS));
    b.wr(u, MSR, 1, u32::from(tcr));
    b.wr(u, SPR, 1, u32::from(tlr));
    b.wr(u, MCR, 1, u32::from(MCR_RTS));
}

fn receive(b: &mut Bench, u: &mut Uart, data: u16) {
    u.receive(data, 0, Time(b.t), &mut b.cx.fx);
    b.drain();
}

#[test]
fn characters_leave_one_after_another_at_the_divisors_rate() {
    let mut b = Bench::new("omap1");
    let mut u = running(&mut b, 0);
    assert_eq!(u64::from(u.char_ticks()), CHAR);
    assert!(u.take_frame_moved());
    for c in [0x55, 0xAA] {
        b.wr(&mut u, RHR, 1, c);
    }
    assert_eq!(u.take_out(), Some(LinkItem::char(0x55, CHAR as u32)));
    assert_eq!((u.take_out(), u.next_due()), (None, Time(CHAR)));
    assert_eq!(b.rd(&mut u, LSR, 1), 0, "one waits, one leaves");
    b.advance(&mut u, CHAR);
    assert_eq!(u.take_out(), Some(LinkItem::char(0xAA, CHAR as u32)));
    assert_eq!(b.rd(&mut u, LSR, 1), u32::from(line::TX_FIFO_E));
    b.advance(&mut u, 2 * CHAR);
    assert_eq!(b.rd(&mut u, LSR, 1), u32::from(line::TX_FIFO_E | line::TX_SR_E));
}

#[test]
fn a_uart_out_of_reset_is_off() {
    let mut b = Bench::new("omap1");
    let mut u = uart();
    u.set_clock(ClockDomain::new(1, 1), Time::ZERO, &mut b.cx.fx);
    assert_eq!((b.rd(&mut u, MDR1, 1), u.char_ticks()), (7, 0));
    receive(&mut b, &mut u, 0x41);
    b.wr(&mut u, RHR, 1, 0x41);
    assert_eq!((u.n_lost, u.take_out(), u.rx_n), (2, None, 0));
}

#[test]
fn received_characters_ask_at_the_trigger_level_or_after_a_quiet_time() {
    let mut b = Bench::new("omap1");
    // the lowest of the receiver's four levels: eight characters
    let mut u = running(&mut b, 0);
    b.wr(&mut u, IER, 1, u32::from(enable::RHR));
    for n in 0..8 {
        assert!(!b.fab.is_pending(IRQ), "{n} characters");
        b.t += CHAR;
        receive(&mut b, &mut u, 0x30 + n);
    }
    assert!(b.fab.is_pending(IRQ));
    assert_eq!(b.rd(&mut u, IIR, 1), 0xC0 | u32::from(source::RHR));
    assert_eq!(b.rd(&mut u, RHR, 1), 0x30);
    assert!(!b.fab.is_pending(IRQ), "seven are under the level");
    // four words and twelve bits of quiet
    assert_eq!(u.next_due(), Time(b.t + (4 * 8 + 12) * 48));
    let due = u.next_due().0;
    b.advance(&mut u, due);
    assert_eq!(b.rd(&mut u, IIR, 1), 0xC0 | u32::from(source::TIMEOUT));
    let mut rest = Vec::new();
    while b.rd(&mut u, LSR, 1) & u32::from(line::RX_FIFO_E) != 0 {
        rest.push(b.rd(&mut u, RHR, 1));
    }
    assert_eq!(rest, [0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37]);
    assert_eq!(b.rd(&mut u, IIR, 1), 0xC0 | u32::from(source::NONE));
    assert!(!b.fab.is_pending(IRQ));
    assert_eq!(u.next_due(), Time::NEVER);
}

#[test]
fn a_full_fifo_loses_the_next_character_and_says_so_once() {
    let mut b = Bench::new("omap1");
    let mut u = running(&mut b, 0);
    for n in 0..=uart::FIFO as u16 {
        receive(&mut b, &mut u, n);
    }
    assert_eq!((usize::from(u.rx_n), u.n_lost), (uart::FIFO, 1));
    assert_ne!(b.rd(&mut u, LSR, 1) & u32::from(line::RX_OE), 0);
    assert_eq!(b.rd(&mut u, LSR, 1) & u32::from(line::RX_OE), 0);
    assert_eq!(b.rd(&mut u, RHR, 1), 0, "the ones before it are whole");
}

#[test]
fn a_break_and_a_framing_error_come_with_their_character() {
    let mut b = Bench::new("omap1");
    let mut u = running(&mut b, 0);
    b.wr(&mut u, IER, 1, u32::from(enable::LINE));
    receive(&mut b, &mut u, 0x11);
    u.receive(0, LinkItem::BREAK | LinkItem::FRAMING, Time(b.t), &mut b.cx.fx);
    b.drain();
    assert!(b.fab.is_pending(IRQ));
    let first = b.rd(&mut u, LSR, 1);
    assert_eq!(first & u32::from(line::RX_BI), 0, "the first character is a good one");
    assert_ne!(first & u32::from(line::RX_FIFO_STS), 0, "a bad one waits behind it");
    b.rd(&mut u, RHR, 1);
    assert_ne!(b.rd(&mut u, LSR, 1) & u32::from(line::RX_BI), 0);
    b.rd(&mut u, RHR, 1);
    assert!(!b.fab.is_pending(IRQ));
}

#[test]
fn automatic_rts_goes_high_at_the_halt_level_and_low_at_the_start_level() {
    let mut b = Bench::new("omap1");
    let mut u = running(&mut b, 0);
    // halt at 13 * 4 characters, start again at 2 * 4
    enhanced(&mut b, &mut u, AUTO_RTS_EN, 2 << 4 | 13, 0);
    u.take_rts_moved();
    assert!(!u.rts, "ready");
    for n in 1..=52 {
        receive(&mut b, &mut u, n);
        assert_eq!(u.rts, n == 52, "{n} characters");
    }
    assert!(u.take_rts_moved() && !u.take_rts_moved());
    for left in (0..52).rev() {
        b.rd(&mut u, RHR, 1);
        assert_eq!(u.rts, left > 8, "{left} left");
    }
}

#[test]
fn automatic_cts_holds_the_next_character_back() {
    let mut b = Bench::new("omap1");
    let mut u = running(&mut b, 0);
    enhanced(&mut b, &mut u, AUTO_CTS_EN, 0x0F, 0);
    b.wr(&mut u, RHR, 1, 0x7E);
    assert_eq!(u.take_out(), None, "CTS is high");
    b.t = 1000;
    u.drive_cts(false, Time(b.t), &mut b.cx.fx);
    b.drain();
    assert_eq!(u.take_out(), Some(LinkItem::char(0x7E, CHAR as u32)));
    assert_eq!(b.rd(&mut u, MSR, 1), 1 << 4 | 1, "CTS and its change");
    assert_eq!(b.rd(&mut u, MSR, 1), 1 << 4);
}

#[test]
fn a_dma_request_stands_for_as_many_bytes_as_its_level() {
    let mut b = Bench::new("omap1");
    let mut u = running(&mut b, 0);
    // levels in fours: 4 characters for the receiver, 60 free places for the transmitter; then the requests on
    enhanced(&mut b, &mut u, 0, 0x0F, 1 << 4 | 15);
    assert!(!b.fab.is_pending(TX_DMA));
    b.wr(&mut u, IIR, 1, u32::from(FIFO_EN | DMA_MODE));
    assert!(b.fab.is_pending(TX_DMA), "the FIFO is empty");
    for _ in 0..60 {
        assert!(b.fab.is_pending(TX_DMA));
        b.wr(&mut u, RHR, 1, 0x20);
    }
    assert!(!b.fab.is_pending(TX_DMA));
    for n in 0..4 {
        assert!(!b.fab.is_pending(RX_DMA), "{n} characters");
        receive(&mut b, &mut u, n);
    }
    assert!(b.fab.is_pending(RX_DMA));
    for _ in 0..4 {
        assert!(b.fab.is_pending(RX_DMA));
        b.rd(&mut u, RHR, 1);
    }
    assert!(!b.fab.is_pending(RX_DMA));
}

#[test]
fn a_loop_back_receives_what_it_sends_and_the_line_stays_out() {
    let mut b = Bench::new("omap1");
    let mut u = running(&mut b, 0);
    b.wr(&mut u, MCR, 1, u32::from(LOOPBACK_EN | MCR_RTS));
    b.wr(&mut u, RHR, 1, 0x5A);
    receive(&mut b, &mut u, 0x99);
    b.advance(&mut u, CHAR);
    assert_eq!((u.take_out(), b.rd(&mut u, RHR, 1), u.rx_n), (None, 0x5A, 0));
    assert_eq!(b.rd(&mut u, MSR, 1) & 1 << 4, 1 << 4, "its RTS is its CTS");
}

#[test]
fn the_transmitter_asks_while_places_are_free_and_a_full_fifo_shows() {
    let mut b = Bench::new("omap1");
    let mut u = running(&mut b, 0);
    b.wr(&mut u, IER, 1, u32::from(enable::THR));
    assert_eq!(b.rd(&mut u, IIR, 1), 0xC0 | u32::from(source::THR));
    // one leaves at once: 64 more fill the FIFO
    for _ in 0..=uart::FIFO {
        b.wr(&mut u, RHR, 1, 0);
    }
    assert!(!b.fab.is_pending(IRQ));
    assert_eq!(b.rd(&mut u, SSR, 1) & 1, 1);
    let mut twin = uart();
    twin.set_clock(ClockDomain::new(1, 1), Time::ZERO, &mut b.cx.fx);
    twin.take_frame_moved();
    assert_eq!(u.take_out(), Some(LinkItem::char(0, CHAR as u32)));
    u.take_frame_moved();
    u.take_rts_moved();
    round_trip("uart", &mut u, &mut twin);
    u.reset(ResetKind::Block, &mut b.cx);
    b.drain();
    assert_eq!((u.tx_n, b.rd(&mut u, MDR1, 1), u.next_due()), (0, 7, Time::NEVER));
}
