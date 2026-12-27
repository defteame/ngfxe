// SPDX-License-Identifier: MPL-2.0

//! The third port ("L") as a UART with its rings, on a board that wires it to another node ([`Accif::wire_lport`]): the
//! 9500's XBUS. A block without it keeps the port's registers as storage, so no other board's sections change; the rings
//! are those a node with a chip on the port has beside the block ([`super::lport`]).
//!
//! The driver's use \[C:fw: `xbus_drv.c` in the 9500's modem software, V 4.55.01: the set-up at `0x011B093A`, the first
//! byte `0x011B0ACE`, the emptying of the receive ring `0x011B0AE0`, the status bit `0x011B0AD6`, the interrupts
//! `0x011AFDCE` and `0x011AFF84`\]:
//!
//! - **Set-up.** It holds the port ([`LS_HOLD`]), asks for one byte a word to send and two a word received (`LSSR`
//!   bit 1 set, bit 0 clear), flushes both rings, turns them on ([`LRB_ON`]), writes the divisor and lets the port go.
//!   Then it waits, without a timeout, until `LSSR` bits 9 to 4 read `0x1C`: bits 6 to 8 set as the F-UART's `FSSR` has
//!   them at reset, bit 9 clear. The two divisors, `0xA001` and `0x6002` (1.625 and 2.375), give 1 Mbit/s at 26 and
//!   38 MHz.
//! - **Sending.** It starts BRAIN's channel 0 on `LRBTXR` in bytes for all of a message but its first byte, then writes
//!   that one, in the word's high half. The channel's bytes come in the low half, as the infrared ring's.
//! - **Receiving.** BRAIN's channel 1 moves words from `LRBRXR`, two for a message's four-byte header, then the rest.
//! - **After the far end's first ready**: it reads words until `LRBRXCR`'s two pointers agree, then holds the port,
//!   waits until `LSCR` bit 9 reads 0, and lets it go.
//! - It never enables an interrupt of the port, so the model raises none.
//!
//! The model:
//!
//! - A byte takes a byte-time ([`Accif::l_byte_ticks`]) and is handed to the node as it starts ([`Wired::out`]); the
//!   link delivers it as it ends.
//! - `LSSR` bit 7: no byte waits; bit 8: none is on the wire either \[D: as the F-UART's\]; bit 9 follows the hold
//!   \[D: the driver's two waits; another driver waits for the same bit before it turns the port off, see
//!   [`super::LS_LINE_EMPTY`]\]; `LSCR` reads the opposite. Bit 5, which the driver takes for a fault of the port, never
//!   reads set \[U\].
//! - A held port, or one whose rings are off, starts no byte and loses what arrives \[S\].
//! - An access's worth leaving the transmit ring asks the DMA for the next \[D: the channel starts before the first
//!   byte is written, so a request that stood while the ring had room would send the message out of order\]. A word
//!   waiting in the receive ring keeps its request up.
//! - The receive ring takes an access's worth at a time \[D: the driver empties it by words until its pointers agree,
//!   without a timeout; a single byte in it would keep them apart\]: seven words of two bytes, for its pointers show
//!   sixteen bytes as none. What finds it full is lost, a word whole \[D: the driver takes the next message from a word's
//!   start\].
//! - A word's first byte is its high half: the modem's memory is big-endian, its DMA stores the word as it stands
//!   \[C:fw: the header's bytes\].
//! - The port's clock, `CTSIMCUCCSR2` bit 10, is not looked at.

use super::lport::{LPORT_BYTES, LPORT_ROOM, LRB_RXFLUSH, LRB_TXFLUSH, LS_RX8, LS_TX8, Ring};
use super::{Accif, LBRSR, LRBCSR, LRBRXCR, LRBRXR, LRBTXCR, LRBTXR, LS_TXNONE, LSCR, LSSR};
use alloc::boxed::Box;

/// `LSSR` bit 2: the port is held.
pub const LS_HOLD: u16 = 0x0004;
/// `LSSR` bit 8: nothing is on the wire.
pub const LS_TXEMPTY: u16 = 0x0100;
/// `LSSR` bit 9: the port stands still, held.
pub const LS_HELD: u16 = 0x0200;
/// `LSSR` at reset \[D: what the driver waits for once it has let the port go; `FSSR`'s reset value\].
pub const LSSR_RESET: u16 = 0x01C0;
/// `LRBCSR` bits 2..1: the rings carry the port \[D: `RBCSR`'s route\].
pub const LRB_ON: u16 = 0x0006;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The port's section leaf (`upp.accif.lport`), registered only on a board that wires the port.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("accif", "lport", STATE_VERSION);

/// A byte that may be there.
#[derive(ngfxe_emu_state::Visit, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Waiting {
    /// Whether it is.
    #[state]
    is: bool,
    /// It.
    #[state]
    byte: u8,
}

impl Waiting {
    /// None.
    const NONE: Waiting = Waiting { is: false, byte: 0 };

    /// Whether a byte waits.
    #[must_use]
    pub const fn waits(&self) -> bool {
        self.is
    }

    /// The byte `b`.
    const fn of(b: u8) -> Waiting {
        Waiting { is: true, byte: b }
    }

    /// The byte, taken.
    pub const fn take(&mut self) -> Option<u8> {
        let b = if self.is { Some(self.byte) } else { None };
        *self = Waiting::NONE;
        b
    }
}

/// The port's rings and its transmitter.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "l->")]
pub struct Wired {
    /// The bytes to send.
    #[state]
    tx: Ring,
    /// The bytes received.
    #[state]
    rx: Ring,
    /// A received byte waiting for its word's second.
    #[state]
    half: Waiting,
    /// A byte is on the wire ...
    #[state]
    busy: bool,
    /// ... until this step.
    #[state]
    end_at: u64,
    /// An access's worth has left the transmit ring and the DMA has not answered ...
    #[state]
    asked: bool,
    /// ... since this step.
    #[state]
    asked_at: u64,
    /// The byte that started and the node has not taken.
    #[state]
    pub out: Waiting,
    /// Bytes sent.
    #[state]
    pub n_tx: u64,
    /// Bytes written to a full ring, dropped.
    #[state]
    pub n_tx_dropped: u64,
    /// Bytes received, in the ring.
    #[state]
    pub n_rx: u64,
    /// Bytes that arrived with the ring full or the port off, lost.
    #[state]
    pub n_rx_lost: u64,
}

impl Wired {
    /// The rings empty, the wire quiet.
    const fn new() -> Wired {
        Wired {
            tx: Ring::EMPTY,
            rx: Ring::EMPTY,
            half: Waiting::NONE,
            busy: false,
            end_at: 0,
            asked: false,
            asked_at: 0,
            out: Waiting::NONE,
            n_tx: 0,
            n_tx_dropped: 0,
            n_rx: 0,
            n_rx_lost: 0,
        }
    }

    /// The reset: the rings empty, the wire quiet, the counts kept.
    const fn reset_state(&mut self) {
        self.tx = Ring::EMPTY;
        self.rx = Ring::EMPTY;
        self.half = Waiting::NONE;
        self.busy = false;
        self.asked = false;
        self.out = Waiting::NONE;
    }

    /// A byte to send, dropped when the ring is full.
    const fn put(&mut self, b: u8) {
        if self.tx.n as usize == LPORT_BYTES {
            self.n_tx_dropped += 1;
        } else {
            self.tx.put(b);
        }
    }

    /// The next byte to send; an access's worth out asks for another at `now`.
    const fn next(&mut self, one: bool, now: u64) -> Option<u8> {
        if self.tx.n == 0 {
            return None;
        }
        let b = self.tx.get();
        if one || self.tx.n.is_multiple_of(2) {
            self.asked = true;
            self.asked_at = now;
        }
        Some(b)
    }

    /// An access's worth into the receive ring, lost when it has no room for all of it.
    fn take(&mut self, bytes: &[u8]) {
        if usize::from(self.rx.n) + bytes.len() > LPORT_ROOM {
            self.n_rx_lost += bytes.len() as u64;
            return;
        }
        for &b in bytes {
            self.rx.put(b);
        }
        self.n_rx += bytes.len() as u64;
    }

    /// The bytes an access takes from the receive ring, by `lssr`.
    const fn worth(lssr: u16) -> u8 {
        if lssr & LS_RX8 != 0 { 1 } else { 2 }
    }

    /// An access's worth off the receive ring `rx`, 0 when less than that waits.
    const fn word(rx: &mut Ring, lssr: u16) -> u16 {
        if rx.n < Self::worth(lssr) {
            return 0;
        }
        let first = (rx.get() as u16) << 8;
        if lssr & LS_RX8 != 0 {
            first
        } else {
            first | rx.get() as u16
        }
    }
}

impl Accif {
    /// Wires the third port to another node: its rings and transmitter run, and its section is registered. The node
    /// calls it before the first step.
    pub fn wire_lport(&mut self) {
        self.wired = Some(Box::new(Wired::new()));
        self.l_reset();
    }

    /// The port's reset, where it is wired.
    pub(super) fn l_reset(&mut self) {
        if let Some(p) = self.wired.as_deref_mut() {
            p.reset_state();
            self.reg[(LSSR >> 1) as usize] = LSSR_RESET;
            self.reg[(LSCR >> 1) as usize] = !LSSR_RESET;
        }
    }

    /// The port's status bits over `cell`, `LSSR`'s, where the port is wired.
    pub(super) const fn l_status(cell: u16, p: &Wired) -> u16 {
        let mut v = cell & !(LS_TXNONE | LS_TXEMPTY | LS_HELD);
        if p.tx.n == 0 {
            v |= LS_TXNONE;
            if !p.busy {
                v |= LS_TXEMPTY;
            }
        }
        if cell & LS_HOLD != 0 {
            v |= LS_HELD;
        }
        v
    }

    /// The port sends and receives: wired, not held, its rings on.
    #[must_use]
    pub const fn l_runs(&self) -> bool {
        self.wired.is_some()
            && self.reg[(LSSR >> 1) as usize] & LS_HOLD == 0
            && self.reg[(LRBCSR >> 1) as usize] & LRB_ON == LRB_ON
    }

    /// The ticks a byte the port receives must take on the line; 0 while it receives none.
    #[must_use]
    pub const fn l_rx_ticks(&self) -> u64 {
        if self.l_runs() && self.reg[(LBRSR >> 1) as usize] != 0 {
            self.l_byte_ticks()
        } else {
            0
        }
    }

    /// A read at one of the port's registers where it is wired; `None` for its cell.
    pub(super) fn l_read(&mut self, off: u32) -> Option<u32> {
        let v = self.l_peek(off)?;
        if off == LRBRXR
            && let Some(p) = self.wired.as_deref_mut()
        {
            let _ = Wired::word(&mut p.rx, self.reg[(LSSR >> 1) as usize]);
        }
        Some(v)
    }

    /// The same without the read's effect.
    pub(super) fn l_peek(&self, off: u32) -> Option<u32> {
        let p = self.wired.as_deref()?;
        let mut rx = p.rx;
        Some(u32::from(match off {
            LSCR => !self.lssr(),
            LRBRXR => Wired::word(&mut rx, self.reg[(LSSR >> 1) as usize]),
            LRBTXCR => p.tx.pointers(),
            LRBRXCR => p.rx.pointers(),
            _ => return None,
        }))
    }

    /// A write at one of the port's registers, after its cell took it: a word to send, its high half first, a byte an
    /// access in that half (the DMA's in the low one); or a flush.
    pub(super) fn l_write(&mut self, off: u32, v: u16, dma: bool) {
        let one = self.reg[(LSSR >> 1) as usize] & LS_TX8 != 0;
        let Some(p) = self.wired.as_deref_mut() else { return };
        match off {
            LRBTXR => {
                let [high, low] = v.to_be_bytes();
                p.put(if one && dma { low } else { high });
                if !one {
                    p.put(low);
                }
            }
            LRBCSR => {
                if v & LRB_TXFLUSH != 0 {
                    p.tx.flush();
                    p.asked = false;
                }
                if v & LRB_RXFLUSH != 0 {
                    p.rx.flush();
                    p.half = Waiting::NONE;
                }
            }
            _ => {}
        }
    }

    /// The transmitter at `now`: the byte on the wire ends, the next one starts.
    pub(super) fn l_tick(&mut self, now: u64) {
        if self.wired.is_none() {
            return;
        }
        let one = self.reg[(LSSR >> 1) as usize] & LS_TX8 != 0;
        let (runs, byte) = (self.l_runs(), self.l_byte_ticks());
        let Some(p) = self.wired.as_deref_mut() else { return };
        let mut start = now;
        if p.busy {
            if now < p.end_at {
                return;
            }
            p.busy = false;
            start = p.end_at;
        }
        if runs && let Some(b) = p.next(one, now) {
            p.busy = true;
            p.end_at = start.wrapping_add(byte);
            p.out = Waiting::of(b);
            p.n_tx += 1;
        }
    }

    /// The earliest `now` at which [`Accif::l_tick`] does anything.
    pub(super) const fn l_due(&self) -> u64 {
        match &self.wired {
            Some(p) if p.busy => p.end_at,
            Some(p) if p.tx.n != 0 && self.l_runs() => 0,
            _ => u64::MAX,
        }
    }

    /// A byte off the line, received now.
    pub fn l_receive(&mut self, b: u8) {
        let one = self.reg[(LSSR >> 1) as usize] & LS_RX8 != 0;
        let runs = self.l_runs();
        let Some(p) = self.wired.as_deref_mut() else { return };
        if !runs {
            p.n_rx_lost += 1;
            return;
        }
        match p.half.take() {
            Some(first) => p.take(&[first, b]),
            None if one => p.take(&[b]),
            None => p.half = Waiting::of(b),
        }
    }

    /// When the port asked the DMA for a word to send, after step `since`; `u64::MAX` when it has not.
    #[must_use]
    pub const fn l_tx_dreq_due(&self, since: u64) -> u64 {
        match &self.wired {
            Some(p) if p.asked && p.asked_at > since => p.asked_at,
            _ => u64::MAX,
        }
    }

    /// The same request at `now`, answered.
    pub const fn l_tx_dreq_take(&mut self, since: u64, now: u64) -> bool {
        if self.l_tx_dreq_due(since) > now {
            return false;
        }
        if let Some(p) = &mut self.wired {
            p.asked = false;
        }
        true
    }

    /// A received word waits for the DMA.
    #[must_use]
    pub const fn l_rx_dreq(&self) -> bool {
        matches!(&self.wired, Some(p) if p.rx.n >= Wired::worth(self.reg[(LSSR >> 1) as usize]))
    }
}
