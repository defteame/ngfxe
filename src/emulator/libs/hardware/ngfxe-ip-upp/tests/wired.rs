// SPDX-License-Identifier: MPL-2.0

//! ACCIF's third port wired to another node (`accif::wired`), driven as the 9500's modem software drives it: the
//! set-up, a message sent by a byte and the DMA, a message received by words, the hold.

mod support;

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{AccessAttrs, Width};
use ngfxe_ip_upp::accif::lport::{LRB_RXFLUSH, LRB_TXFLUSH, LS_TX8};
use ngfxe_ip_upp::accif::wired::{LRB_ON, LS_HELD, LS_HOLD, LS_TXEMPTY};
use ngfxe_ip_upp::accif::{
    Accif, AccifConfig, LBRSR, LRBCCR, LRBCSR, LRBRXCR, LRBRXR, LRBTXCR, LRBTXR, LS_TXNONE, LSCR, LSSR,
};
use ngfxe_ip_upp::fixture;
use support::bench;

/// A byte at the driver's divisor for 26 MHz, `0xA001`: 16 × 1.625 clocks a bit, ten bits.
const BYTE: u64 = 260;

struct T {
    f: Bench,
    acc: Accif,
}

fn accif() -> Accif {
    Accif::new(&AccifConfig {
        machine_hz: 26_000_000,
        uart_hz: 26_000_000,
        nets: fixture::wiring::ACCIF_NETS,
    })
}

impl T {
    /// The block with its third port wired.
    fn new() -> T {
        let mut f = bench("accif");
        f.cx.now = 1000;
        let mut acc = accif();
        acc.wire_lport();
        T { f, acc }
    }

    fn rd(&mut self, off: u32) -> u16 {
        self.f.rd16(&mut self.acc, off) as u16
    }

    fn wr(&mut self, off: u32, v: u16) {
        self.f.wr16(&mut self.acc, off, u32::from(v));
    }

    /// A byte of the DMA's, in the low half.
    fn dma_wr(&mut self, b: u8) {
        self.f.attrs = AccessAttrs::DMA;
        self.wr(LRBTXR, u16::from(b));
        self.f.attrs = AccessAttrs::CPU;
    }

    fn tick_to(&mut self, t: u64) {
        self.f.cx.now = t;
        self.acc.tick(&mut self.f.cx.fx, t);
        self.f.cx.drain(&mut self.f.fab);
    }

    /// The byte that started since the last call.
    fn out(&mut self) -> Option<u8> {
        self.acc.wired.as_mut().and_then(|p| p.out.take())
    }

    /// The driver's set-up (`0x011B098E` to `0x011B0A80`).
    fn set_up(&mut self) {
        self.wr(LSSR, LS_HOLD);
        self.wr(LSSR, LS_TX8);
        self.wr(LSCR, 0x0001);
        self.wr(LRBCSR, LRB_TXFLUSH | LRB_RXFLUSH);
        let _ = self.rd(LRBCSR);
        self.wr(LRBCSR, 0x0040);
        self.wr(LRBCCR, 0x0039);
        self.wr(LRBCSR, LRB_ON);
        self.wr(LBRSR, 0xA001);
        self.wr(LSCR, LS_HOLD);
    }
}

/// The driver's wait at the end of its set-up, which has no timeout, ends at once; the register stays storage on a
/// board that does not wire the port.
#[test]
fn the_set_up_ends_with_the_port_idle() {
    let mut t = T::new();
    t.wr(LSSR, LS_HOLD);
    assert_eq!(t.rd(LSSR) & LS_HELD, LS_HELD, "held");
    assert_eq!(
        t.rd(LSCR) & LS_HELD,
        0,
        "what the driver waits for before it lets the port go"
    );
    t.set_up();
    assert_eq!(t.rd(LSSR) >> 4 & 0x3F, 0x1C, "bits 9 to 4 as the driver wants them");
    assert_eq!(t.rd(LSSR) & 0x0007, LS_TX8);
    assert_eq!(t.rd(LSCR), !t.rd(LSSR));
    assert_eq!(t.acc.l_byte_ticks(), BYTE, "1 Mbit/s");
    assert_eq!(t.acc.l_rx_ticks(), BYTE);

    let mut bare = T {
        f: bench("accif"),
        acc: accif(),
    };
    bare.set_up();
    assert_eq!(bare.rd(LSSR), LS_TX8);
    assert_eq!(bare.acc.l_rx_ticks(), 0);
    bare.wr(LRBTXR, 0x3000);
    assert_eq!((bare.rd(LRBTXR), bare.rd(LRBTXCR)), (0x3000, 0));
    assert_eq!(bare.acc.tick_due(), u64::MAX);
}

/// A four-byte message: the DMA's channel starts first, the driver's own write is the first byte on the line, and each
/// word that leaves the ring brings the next, so the bytes leave in order and back to back.
#[test]
fn a_message_leaves_in_order_a_byte_time_apart() {
    let mut t = T::new();
    t.set_up();
    let started = 1000;
    assert_eq!(
        t.acc.l_tx_dreq_due(started),
        u64::MAX,
        "no word has left: nothing is asked"
    );
    assert_eq!(t.acc.tick_due(), u64::MAX);

    t.wr(LRBTXR, 0x3000);
    assert_eq!(t.rd(LRBTXCR), 0x10);
    assert_eq!(t.acc.tick_due(), 0);
    let mut rest = [0x01u8, 0x02, 0x5A].into_iter();
    let mut line = Vec::new();
    let mut now = 1001;
    for _ in 0..16 {
        t.tick_to(now);
        if let Some(b) = t.out() {
            line.push((now, b));
        }
        if t.acc.l_tx_dreq_take(started, now)
            && let Some(b) = rest.next()
        {
            t.dma_wr(b);
        }
        match t.acc.tick_due() {
            u64::MAX => break,
            d => now = d.max(now + 1),
        }
    }
    let at = |k: u64| 1001 + k * BYTE;
    assert_eq!(line, [(at(0), 0x30), (at(1), 0x01), (at(2), 0x02), (at(3), 0x5A)]);
    assert_eq!(now, at(4), "the last byte's end is the last thing due");
    assert_eq!(t.rd(LSSR) & (LS_TXNONE | LS_TXEMPTY), LS_TXNONE | LS_TXEMPTY);
    assert_eq!(t.rd(LRBTXCR), 0x44);

    // the request the last byte left does not answer the next message's channel
    assert_eq!(t.acc.l_tx_dreq_due(now + 10), u64::MAX);
    assert!(!t.acc.l_tx_dreq_take(now + 10, now + 20));
}

/// While a byte is on the wire `LSSR` says so; a word of two bytes leaves its high half first.
#[test]
fn the_status_follows_the_wire() {
    let mut t = T::new();
    t.set_up();
    t.wr(LSCR, LS_TX8);
    t.wr(LRBTXR, 0x4142);
    let empty = |t: &mut T| t.rd(LSSR) & (LS_TXNONE | LS_TXEMPTY);
    assert_eq!(empty(&mut t), 0, "a word waits");
    t.tick_to(1001);
    assert_eq!(t.out(), Some(0x41));
    assert_eq!(empty(&mut t), 0, "its second byte waits");
    t.tick_to(1000 + BYTE);
    assert_eq!(t.out(), None, "its byte-time is not over");
    t.tick_to(1001 + BYTE);
    assert_eq!(t.out(), Some(0x42));
    assert_eq!(empty(&mut t), LS_TXNONE, "none waits, one is on the wire");
    t.tick_to(1001 + 2 * BYTE);
    assert_eq!(empty(&mut t), LS_TXNONE | LS_TXEMPTY);
}

/// Received bytes pair up, the first in the high half; a word keeps the DMA's request up and the pointers apart until
/// it is read.
#[test]
fn a_message_is_received_in_words() {
    let mut t = T::new();
    t.set_up();
    for b in [0x10, 0x00, 0x00, 0x70] {
        t.acc.l_receive(b);
    }
    assert!(t.acc.l_rx_dreq());
    assert_eq!(t.rd(LRBRXCR), 0x40);
    assert_eq!(
        Device::peek(&t.acc, LRBRXR, Width::W16),
        Some(0x1000),
        "a look takes nothing"
    );
    assert_eq!((t.rd(LRBRXR), t.rd(LRBRXR)), (0x1000, 0x0070));
    assert!(!t.acc.l_rx_dreq());
    assert_eq!(t.rd(LRBRXCR), 0x44);
    assert_eq!(t.rd(LRBRXR), 0);

    // one byte is no word: neither the request nor the pointers know of it
    t.acc.l_receive(0x30);
    assert!(!t.acc.l_rx_dreq());
    assert_eq!((t.rd(LRBRXR), t.rd(LRBRXCR)), (0, 0x44));
    t.acc.l_receive(0x31);
    assert_eq!((t.rd(LRBRXR), t.rd(LRBRXCR)), (0x3031, 0x66));
}

/// Four messages of four bytes come before anyone reads: seven words fit, the eighth is lost whole. The driver's
/// emptying (`0x011B0AE0`: a word, then the pointers, until they agree) ends, and the next message starts a word.
#[test]
fn a_ring_that_ran_full_empties_and_the_next_message_starts_a_word() {
    let mut t = T::new();
    t.set_up();
    for _ in 0..4 {
        for b in [0xF0, 0x00, 0x01, 0x6B] {
            t.acc.l_receive(b);
        }
    }
    let p = t.acc.wired.as_deref().unwrap();
    assert_eq!((p.n_rx, p.n_rx_lost), (14, 2));
    let mut words = Vec::new();
    while words.len() < 16 {
        words.push(t.rd(LRBRXR));
        let p = t.rd(LRBRXCR);
        if p >> 4 & 0x0F == p & 0x0F {
            break;
        }
    }
    assert_eq!(words, [0xF000, 0x016B, 0xF000, 0x016B, 0xF000, 0x016B, 0xF000]);
    for b in [0xF1, 0xB1, 0x00, 0x5D] {
        t.acc.l_receive(b);
    }
    assert_eq!((t.rd(LRBRXR), t.rd(LRBRXR)), (0xF1B1, 0x005D));
}

/// A held port, or one whose rings are off, neither sends nor receives; let go, it sends what waited.
#[test]
fn a_held_port_stands_still() {
    let mut t = T::new();
    t.set_up();
    t.wr(LSSR, LS_HOLD);
    assert_eq!(t.acc.l_rx_ticks(), 0);
    t.acc.l_receive(0x55);
    t.wr(LRBTXR, 0x3100);
    t.tick_to(1001);
    assert_eq!((t.out(), t.acc.tick_due()), (None, u64::MAX));
    assert_eq!(t.rd(LRBRXCR), 0);
    assert_eq!(t.acc.wired.as_deref().unwrap().n_rx_lost, 1);
    t.wr(LSCR, LS_HOLD);
    t.tick_to(1002);
    assert_eq!(t.out(), Some(0x31));

    t.wr(LRBCCR, LRB_ON);
    t.wr(LRBTXR, 0x3200);
    t.tick_to(1002 + BYTE);
    assert_eq!((t.out(), t.acc.tick_due()), (None, u64::MAX));
    t.wr(LRBCSR, LRB_TXFLUSH);
    assert_eq!(t.rd(LRBTXCR), 0x22, "flushed");
}

/// The port's section holds all of it: a copy loaded in the middle of a message goes on as the first does.
#[test]
fn the_ports_state_round_trips() {
    let mut t = T::new();
    t.set_up();
    for b in [0x11, 0x22, 0x33] {
        t.acc.l_receive(b);
    }
    t.wr(LRBTXR, 0x3000);
    t.tick_to(1001);
    t.dma_wr(0x77);
    let mut copy = T::new();
    // the port first, as the block's equality takes it in
    round_trip(
        "upp.accif.lport",
        t.acc.wired.as_deref_mut().unwrap(),
        copy.acc.wired.as_deref_mut().unwrap(),
    );
    round_trip("upp.accif", &mut t.acc, &mut copy.acc);
    assert_eq!(t.acc, copy.acc);
    for x in [&mut t, &mut copy] {
        assert_eq!(x.out(), Some(0x30));
        x.acc.l_receive(0x44);
        assert_eq!((x.rd(LRBRXR), x.rd(LRBRXR)), (0x1122, 0x3344));
        x.tick_to(1001 + BYTE);
        assert_eq!(x.out(), Some(0x77));
    }
    assert_eq!(t.acc, copy.acc);
}
