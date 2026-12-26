// SPDX-License-Identifier: MPL-2.0

//! The Bluetooth module (`ngfxe_part_wireless::bc213143a`, a BlueCore2) on the accessory block's third port ("L") and on
//! five GenIO lines, where the board fits one, and SDMA's request 3 from that port's receive ring.
//!
//! The port, as 05.50's driver uses it \[C:fw: its routines at `0x54A2DE`–`0x54ABF8`; the names Nokia's register
//! tool's\]:
//!
//! - Transmit: the driver writes half-words to `LRBTXR`, the low byte first on the line, in chunks of at most seven,
//!   the ring holding sixteen bytes: the first chunk from the caller, the others from the transmit interrupt (its id
//!   0x14, [`wiring::LPORT_TX`]). `LRBTXCR` reads the ring's write pointer in its high nibble and its read pointer in
//!   its low one, both counted in bytes. Before each chunk the driver writes `LRBTXICWR` with the chunk's half-words
//!   less one (less two when it reads 0 and the chunk has more than three), and enables the interrupt after the chunk.
//! - Receive: the module's bytes come into the ring as half-words, the first in the low half. `LRBRXR` gives the
//!   oldest, `LRBRXCR` the pointers as `LRBTXCR`'s. Each word raises the receive interrupt (id 0x15,
//!   [`wiring::LPORT_RX`]). SDMA's request 3 moves words from `LRBRXR` into a buffer: a packet's header first, then the
//!   rest as the header's callback sizes it. The driver's receive timeout (`0x54A974`), 9 to 14 ms after the last word's
//!   interrupt, takes by hand the words the request left in the ring.
//! - The rate: `LBRSR`, read as the F-UART's `FBRSR` ([`Accif::l_byte_ticks`]).
//! - `LRBCSR` bits 3 and 4 flush the transmit and the receive ring, as `RBCSR`'s do the accessory ring's \[S\].
//!
//! The model \[D\]: a half-word leaves the transmit ring two byte-times after the one before it, or after its write
//! with the ring idle; its two bytes reach the module then. The transmit interrupt comes as the ring runs empty: in
//! every send 05.50 makes that is when the driver's count runs out, and an interrupt at each word would let the driver
//! send a chunk before the one in front of it is written. The module's bytes arrive a byte-time apart while it sends
//! and the ring has room. SDMA's request is up while three words wait ([`RX_REQUEST_WORDS`]), so a packet's last two wait
//! for the driver's timeout. `LRBRXDCWR`, which the driver writes 0, is storage.
//!
//! The lines: the module's reset, the host's wake-up line and RTS are the PUP's latches as they stand (a write to one
//! touches the node, so the module sees it at once); its CTS and host wake-up line are driven, raising the GenIO lines
//! the driver routes to them (lines 2 and 3, `ngfxe_ip_upp::pup::route`).
//!
//! The air is a host port (`BT_PORT`): the frames of `ngfxe_bluetooth::air`, between the module's controller and the
//! devices around the phone.
//!
//! State: the module's section (`bluecore2`) and the port's ([`SECTION`], `lport`), both optional: a snapshot taken
//! before the module was modelled loads with both at their reset.

use core::slice;

use ngfxe_emu_bus::{Bus, Fidelity, Rung};
use ngfxe_emu_core::{Access, AccessAttrs, AccessCtx, Effects, Origin, Time, Width};
use ngfxe_emu_state::Visit;
use ngfxe_ip_upp::accif::{self, Accif};
use ngfxe_ip_wd2::brain::Row;
use ngfxe_ip_wd2::sdma::{CHANNELS, START, Sdma, reg};
use ngfxe_part_wireless::{BlueCore2, bc213143a};

use crate::fabric::{Fab, ticks};
use crate::infrared::{gathered, oldest, width};
use crate::wiring;

/// The port's known-limitations row (`ngfxe-node-tiku::lport`): its words timed by the rate alone, its transmit
/// interrupt as the ring runs empty, SDMA's request at a chosen level.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[Fidelity {
    device: "lport",
    rung: Rung::L1,
    target: Rung::L2,
}];

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The port's section leaf (`tiku.lport`).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lport", STATE_VERSION);

/// The air's host port, where the board fits the module.
pub(crate) const BT_PORT: &str = "bt";
/// What that port says waits while a frame does: as many bytes as a host link keeps ahead in a UART
/// (`ngfxe-emu-session`'s lead), so that it sends no more.
pub(crate) const AIR_WAITS: u32 = 64;

/// A ring's half-words: sixteen bytes \[C:fw: the driver's pointers are four bits of bytes, its chunks seven words\].
pub const RING_WORDS: usize = 8;

/// The words in the receive ring that hold SDMA's request up; fewer wait there until the driver takes them by hand.
///
/// \[D: the least level at which 05.50's driver takes a packet of every length whole. Once two words are moved it reads
/// the header (`0x549E54`), stops the channel and starts it again for the rest but the last word; where no more than
/// that word is left it doesn't (`0x54A7F4`), and its timeout then finds a count it takes for an error (`0x54A9FC`) and
/// restarts the module. So of a packet of two words (the answer to the link's sleep packet) or three (the end of a
/// search, of a pairing) no more than one may be moved. At a level of one the two-word packet fails, at two the
/// three-word one. What waits at the timeout it takes in a loop, from the packet's end (`0x54AA14`). The 6230i's 3.88
/// has the same routines.\] The level itself is not read from the hardware, and a level above three would do as well.
pub const RX_REQUEST_WORDS: u8 = 3;

/// The words the receive ring holds: seven, its pointers showing sixteen bytes as none, so the module's next byte waits
/// on the line \[D: as the accessory ring's\].
pub const RX_ROOM: usize = RING_WORDS - 1;

/// `LRBCSR`'s flush of the transmit ring.
pub const FLUSH_TX: u16 = 1 << 3;
/// Its flush of the receive ring.
pub const FLUSH_RX: u16 = 1 << 4;

/// The module's pins on the board (wiring): GenIO numbers.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct BtPins {
    /// Its reset (low holds it).
    pub reset: u32,
    /// The host's wake-up line to it.
    pub wake: u32,
    /// The host's RTS.
    pub rts: u32,
    /// Its CTS.
    pub cts: u32,
    /// Its host wake-up line.
    pub host_wake: u32,
}

/// The port's two rings and the levels the module last drove.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct LRing {
    /// The transmit ring's half-words.
    #[state]
    tx: [u16; RING_WORDS],
    /// Its oldest.
    #[state]
    tx_head: u8,
    /// Its words.
    #[state]
    tx_n: u8,
    /// Its write pointer, in bytes.
    #[state]
    tx_wp: u8,
    /// Its read pointer.
    #[state]
    tx_rp: u8,
    /// The step its oldest word is out; 0 while it waits for the next device phase to start.
    #[state]
    tx_next_at: u64,
    /// The receive ring's half-words.
    #[state]
    rx: [u16; RING_WORDS],
    /// Its oldest.
    #[state]
    rx_head: u8,
    /// Its words.
    #[state]
    rx_n: u8,
    /// Its write pointer, in bytes.
    #[state]
    rx_wp: u8,
    /// Its read pointer.
    #[state]
    rx_rp: u8,
    /// A byte waiting for its pair.
    #[state]
    rx_part: u8,
    /// Whether one does.
    #[state]
    rx_has_part: bool,
    /// The step the module's next byte is in; 0 while it sends nothing.
    #[state]
    rx_next_at: u64,
    /// CTS as the node last drove it.
    #[state]
    cts: bool,
    /// The module's host wake-up line as the node last drove it.
    #[state]
    host_wake: bool,
    /// Whether the node has driven them yet.
    #[state]
    driven: bool,
    /// Words sent.
    #[state]
    pub n_tx_words: u64,
    /// Words written to a full ring, dropped.
    #[state]
    pub n_tx_dropped: u64,
    /// Words received.
    #[state]
    pub n_rx_words: u64,
}

impl Default for LRing {
    fn default() -> LRing {
        LRing::new()
    }
}

impl LRing {
    /// The rings empty.
    #[must_use]
    pub const fn new() -> LRing {
        LRing {
            tx: [0; RING_WORDS],
            tx_head: 0,
            tx_n: 0,
            tx_wp: 0,
            tx_rp: 0,
            tx_next_at: 0,
            rx: [0; RING_WORDS],
            rx_head: 0,
            rx_n: 0,
            rx_wp: 0,
            rx_rp: 0,
            rx_part: 0,
            rx_has_part: false,
            rx_next_at: 0,
            cts: true,
            host_wake: false,
            driven: false,
            n_tx_words: 0,
            n_tx_dropped: 0,
            n_rx_words: 0,
        }
    }

    /// The machine's reset: the rings empty, the counts kept.
    pub const fn reset_state(&mut self) {
        let (a, b, c) = (self.n_tx_words, self.n_tx_dropped, self.n_rx_words);
        *self = LRing::new();
        self.n_tx_words = a;
        self.n_tx_dropped = b;
        self.n_rx_words = c;
    }

    /// `LRBTXCR`: the write pointer high, the read pointer low.
    #[must_use]
    pub const fn tx_pointers(&self) -> u16 {
        (self.tx_wp as u16) << 4 | self.tx_rp as u16
    }

    /// `LRBRXCR`.
    #[must_use]
    pub const fn rx_pointers(&self) -> u16 {
        (self.rx_wp as u16) << 4 | self.rx_rp as u16
    }

    /// Whether the receive ring asks SDMA for a word.
    #[must_use]
    pub const fn rx_asks(&self) -> bool {
        self.rx_n >= RX_REQUEST_WORDS
    }

    /// A write of `LRBTXR`: a word to send, dropped when the ring is full.
    pub const fn tx_write(&mut self, w: u16) {
        if self.tx_n as usize >= RING_WORDS {
            self.n_tx_dropped += 1;
            return;
        }
        self.tx[(self.tx_head as usize + self.tx_n as usize) % RING_WORDS] = w;
        self.tx_n += 1;
        self.tx_wp = (self.tx_wp + 2) & 0xF;
    }

    /// The transmit ring's oldest word, out.
    const fn tx_pop(&mut self) -> u16 {
        let w = self.tx[self.tx_head as usize];
        self.tx_head = ((self.tx_head as usize + 1) % RING_WORDS) as u8;
        self.tx_n -= 1;
        self.tx_rp = (self.tx_rp + 2) & 0xF;
        self.n_tx_words += 1;
        w
    }

    /// A read of `LRBRXR`: the oldest word, 0 when none waits.
    pub const fn rx_read(&mut self) -> u16 {
        if self.rx_n == 0 {
            return 0;
        }
        let w = self.rx[self.rx_head as usize];
        self.rx_head = ((self.rx_head as usize + 1) % RING_WORDS) as u8;
        self.rx_n -= 1;
        self.rx_rp = (self.rx_rp + 2) & 0xF;
        w
    }

    /// A byte from the module: the second of a pair makes a word, the first in its low half. False when the ring is
    /// full and the byte cannot be taken.
    const fn rx_byte(&mut self, b: u8) -> Option<bool> {
        if !self.rx_has_part {
            self.rx_part = b;
            self.rx_has_part = true;
            return Some(false);
        }
        if self.rx_n as usize >= RX_ROOM {
            return None;
        }
        self.rx[(self.rx_head as usize + self.rx_n as usize) % RING_WORDS] = self.rx_part as u16 | (b as u16) << 8;
        self.rx_has_part = false;
        self.rx_n += 1;
        self.rx_wp = (self.rx_wp + 2) & 0xF;
        self.n_rx_words += 1;
        Some(true)
    }

    /// `LRBCSR` written with `v`: its flush bits empty a ring.
    pub const fn control(&mut self, v: u16) {
        if v & FLUSH_TX != 0 {
            self.tx_n = 0;
            self.tx_rp = self.tx_wp;
            self.tx_next_at = 0;
        }
        if v & FLUSH_RX != 0 {
            self.rx_n = 0;
            self.rx_rp = self.rx_wp;
            self.rx_has_part = false;
        }
    }
}

/// The module and the port, where the board fits one.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Bt {
    /// The module.
    pub chip: BlueCore2,
    /// The port.
    pub ring: LRing,
    /// The module's pins (wiring).
    pub pins: BtPins,
}

impl Bt {
    /// The module fitted on `pins`, held in reset, at the node's step rate.
    #[must_use]
    pub const fn new(pins: BtPins) -> Bt {
        Bt {
            chip: BlueCore2::new(bc213143a::config(crate::TIME_BASE.step_hz())),
            ring: LRing::new(),
            pins,
        }
    }

    /// The machine's reset.
    pub fn reset_state(&mut self) {
        self.chip.hold();
        self.ring.reset_state();
    }

    /// The next step the module or the port has work at, against the latches the module last saw (`latches`: the reset,
    /// wake-up and RTS lines as they stand); 0 for now.
    #[must_use]
    pub fn due(&self, latches: (bool, bool, bool)) -> u64 {
        let (reset, wake) = self.chip.saw();
        if !self.ring.driven || (reset, wake, self.chip.rts()) != latches {
            return 0;
        }
        let mut d = self.chip.due();
        if self.ring.tx_n != 0 {
            d = d.min(self.ring.tx_next_at);
        }
        // a byte that would fill the receive ring waits for a read, which touches the node
        let full = self.ring.rx_has_part && self.ring.rx_n as usize >= RX_ROOM;
        if let Some(from) = self.chip.sends_from()
            && !full
        {
            d = d.min(self.ring.rx_next_at.max(from));
        }
        if self.chip.waits_taken() && self.ring.rx_n == 0 && !self.ring.rx_has_part {
            return 0;
        }
        d
    }
}

/// A read of the accessory block at the port's ring registers, where the board fits the module; `None` elsewhere. A
/// word read makes room for the module's next bytes.
pub(crate) fn read(bt: Option<&mut Bt>, a: &Access, fx: &mut Effects) -> Option<u32> {
    let bt = bt?;
    match a.off {
        accif::LRBRXR => {
            // a word read makes room, and may empty the ring the module waits on
            fx.touch();
            Some(u32::from(bt.ring.rx_read()))
        }
        accif::LRBTXCR => Some(u32::from(bt.ring.tx_pointers())),
        accif::LRBRXCR => Some(u32::from(bt.ring.rx_pointers())),
        _ => None,
    }
}

/// Side-effect free: those registers' values.
pub(crate) fn peek(bt: Option<&Bt>, off: u32) -> Option<u32> {
    let bt = bt?;
    match off {
        accif::LRBRXR => Some(u32::from(
            bt.ring.rx[bt.ring.rx_head as usize] * u16::from(bt.ring.rx_n != 0),
        )),
        accif::LRBTXCR => Some(u32::from(bt.ring.tx_pointers())),
        accif::LRBRXCR => Some(u32::from(bt.ring.rx_pointers())),
        _ => None,
    }
}

/// A write of the accessory block: `LRBTXR` to the port's ring, `LRBCSR`'s flushes; every write is the block's too.
pub(crate) fn write(bt: Option<&mut Bt>, accif: &mut Accif, a: &Access, v: u32, fx: &mut Effects) {
    if let Some(bt) = bt {
        match a.off {
            accif::LRBTXR => {
                bt.ring.tx_write(v as u16);
                fx.touch();
            }
            accif::LRBCSR => bt.ring.control(v as u16),
            _ => {}
        }
    }
    crate::infrared::write(accif, a, v, fx);
}

impl Fab {
    /// The module and the port advanced to `now`: the host's lines to the module, its timed changes, the transmit
    /// ring's words out, the module's bytes in, its lines driven, and SDMA's request 3.
    pub(crate) fn bt_tick(&mut self, now: u64) {
        let Some(bt) = self.d.bt.as_mut() else { return };
        let p = bt.pins;
        let pup = &self.d.pup;
        bt.chip.set_rts(pup.out(p.rts));
        bt.chip.lines(pup.out(p.reset), pup.out(p.wake), now);
        bt.chip.advance(now);
        let byte = self.d.accif.l_byte_ticks();
        let mut tx_empty = false;
        if bt.ring.tx_n != 0 {
            if bt.ring.tx_next_at == 0 {
                bt.ring.tx_next_at = now + 2 * byte;
            }
            while bt.ring.tx_n != 0 && now >= bt.ring.tx_next_at {
                let w = bt.ring.tx_pop();
                bt.chip.give(w as u8, bt.ring.tx_next_at);
                bt.chip.give((w >> 8) as u8, bt.ring.tx_next_at);
                if bt.ring.tx_n == 0 {
                    bt.ring.tx_next_at = 0;
                    tx_empty = true;
                } else {
                    bt.ring.tx_next_at += 2 * byte;
                }
            }
        }
        let mut words = 0;
        if let Some(from) = bt.chip.sends_from() {
            if bt.ring.rx_next_at == 0 {
                // a byte takes a byte-time on the line from when the module may send it
                bt.ring.rx_next_at = now.max(from) + byte;
            }
            while bt.chip.sends_from().is_some() && now >= bt.ring.rx_next_at {
                let at = bt.ring.rx_next_at;
                if bt.ring.rx_has_part && bt.ring.rx_n as usize >= RX_ROOM {
                    // the ring is full: the byte waits on the line
                    break;
                }
                let Some(b) = bt.chip.take(at) else { break };
                if bt.ring.rx_byte(b) == Some(true) {
                    words += 1;
                }
                bt.ring.rx_next_at = at + byte;
            }
            if bt.chip.sends_from().is_none() {
                bt.ring.rx_next_at = 0;
            }
        } else {
            bt.ring.rx_next_at = 0;
        }
        // the host has taken everything the module sent: its busy CTS after the packet starts
        if bt.chip.sends_from().is_none() && bt.ring.rx_n == 0 && !bt.ring.rx_has_part {
            bt.chip.taken(now);
        }
        let (cts, host_wake) = (bt.chip.cts(), bt.chip.host_wake());
        let first = !bt.ring.driven;
        bt.ring.driven = true;
        let cts_moved = first || cts != bt.ring.cts;
        let wake_moved = first || host_wake != bt.ring.host_wake;
        bt.ring.cts = cts;
        bt.ring.host_wake = host_wake;
        if tx_empty {
            self.d.raise(wiring::LPORT_TX);
        }
        for _ in 0..words {
            self.d.raise(wiring::LPORT_RX);
        }
        if wake_moved {
            self.d.pup.drive(p.host_wake, host_wake, &mut self.cx.fx);
            self.drain();
        }
        if cts_moved {
            self.d.pup.drive(p.cts, cts, &mut self.cx.fx);
            self.drain();
        }
        self.lport_transfers();
    }

    /// The running channel on request 3 that reads `LRBRXR`.
    fn lport_channel(&self) -> Option<usize> {
        let drsr = self.d.brain.out[Row::Drsr as usize];
        let s = &self.d.sdma;
        (0..CHANNELS).find(|&ch| {
            (drsr >> (4 * ch)) & 0xF == wiring::SDMA_LPORT_REQUEST
                && s.word(ch, reg::COMMAND) & START != 0
                && Sdma::mcu_address(s.word(ch, reg::SRCP)) == crate::map::ACCIF + accif::LRBRXR
        })
    }

    /// Moves the receive ring's words SDMA's request 3 asks for now.
    pub(crate) fn lport_transfers(&mut self) {
        while self.d.bt.as_ref().is_some_and(|b| b.ring.rx_asks())
            && let Some(ch) = self.lport_channel()
            && self.lport_word(ch)
        {}
    }

    /// Moves one word on channel `ch` from `LRBRXR` to its destination, gathered as wide as `DSTS` has it (as the
    /// infrared ring's); the channel ends, and its line is raised, with the last of its `COUNT` + 1. `false` where the
    /// channel is set as the driver never sets it.
    fn lport_word(&mut self, ch: usize) -> bool {
        self.channel_meets(ch);
        let s = &self.d.sdma;
        let (mut p, step, bits) = (s.word(ch, reg::DSTP), s.word(ch, reg::DSTI), s.word(ch, reg::DSTS));
        let mut held = (s.word(ch, reg::BUFFER), s.word(ch, reg::GAUGE));
        let Some(w) = width(bits).filter(|_| held.1 < 32) else {
            return false;
        };
        let count = s.word(ch, reg::COUNT);
        let ac = AccessCtx {
            master: crate::masters::SDMA,
            origin: Origin::default(),
            attrs: AccessAttrs::DMA,
            time: Time(ticks(self.cx.now)),
        };
        {
            let mut bus = Bus {
                views: slice::from_mut(&mut self.view),
                view: 0,
                stores: &mut self.stores,
                devs: &mut *self.d,
                ctx: &mut self.cx,
                obs: &mut self.obs,
            };
            let v = bus.read16(&ac, crate::map::ACCIF + accif::LRBRXR);
            held = gathered(held, u32::from(v), 16);
            while held.1 >= bits {
                let (v, left) = oldest(held, bits);
                held.1 = left;
                let a = Sdma::mcu_address(p);
                match w {
                    Width::W8 => bus.write8(&ac, a, v as u8),
                    Width::W16 => bus.write16(&ac, a, v as u16),
                    Width::W32 => bus.write32(&ac, a, v),
                }
                p = p.wrapping_add(step);
            }
        }
        let s = &mut self.d.sdma;
        s.set_word(ch, reg::DSTP, p);
        s.set_word(ch, reg::BUFFER, held.0);
        s.set_word(ch, reg::GAUGE, held.1);
        match count.checked_sub(1) {
            Some(left) => s.set_word(ch, reg::COUNT, left),
            None => {
                s.set_word(ch, reg::COMMAND, 0);
                self.d.raise(wiring::sdma_fast_line(ch));
            }
        }
        self.drain();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Half-words in, pointers in bytes; a full ring drops; the flushes.
    #[test]
    fn the_rings_count_bytes_and_flush() {
        let mut r = LRing::new();
        for k in 0..RING_WORDS as u16 {
            r.tx_write(k);
        }
        r.tx_write(99);
        assert_eq!((r.tx_n, r.n_tx_dropped, r.tx_pointers()), (8, 1, 0x00));
        assert_eq!(r.tx_pop(), 0);
        assert_eq!(r.tx_pointers(), 0x02);
        r.control(FLUSH_TX);
        assert_eq!((r.tx_n, r.tx_pointers()), (0, 0x00));
        assert_eq!(r.rx_byte(0x11), Some(false));
        assert_eq!(r.rx_byte(0x22), Some(true));
        assert_eq!((r.rx_pointers(), r.rx_read()), (0x20, 0x2211));
        assert_eq!((r.rx_pointers(), r.rx_read()), (0x22, 0));
        assert_eq!(r.rx_byte(0x33), Some(false));
        r.control(FLUSH_RX);
        assert!(!r.rx_has_part);
    }

    /// A packet of `words` half-words, `level` holding SDMA's request up, as 05.50's driver receives it: the words it
    /// has at the end, or `None` where its timeout finds an error.
    fn received(words: usize, level: u8) -> Option<usize> {
        /// The channel's first count: 348 bytes, less one word.
        const COUNT: usize = 173;
        let mut r = LRing::new();
        // the channel's count while it runs, the count it was left with, the words it moved
        let (mut runs, mut count, mut moved) = (true, COUNT, 0);
        let (mut header, mut again) = (false, false);
        for _ in 0..2 * words {
            if r.rx_byte(0) != Some(true) {
                continue;
            }
            while runs && r.rx_n >= level {
                r.rx_read();
                moved += 1;
                match count.checked_sub(1) {
                    Some(left) => count = left,
                    None => runs = false,
                }
            }
            if again && !runs {
                // the channel's end: the last word by hand, waited for
                return Some(moved + 1);
            }
            // the word's interrupt, until the header is in
            let m = COUNT - count;
            if !header && m >= 2 {
                header = true;
                again = m < words - 1;
                runs = again;
                if again {
                    count = words - m - 2;
                }
            }
        }
        // the timeout: every word where the header isn't read yet, else what must be left at least
        let left = usize::from(r.rx_n);
        (!header || left > count).then_some(moved + left)
    }

    /// The driver has a packet of every length whole, one of a single half-word and one of an odd length (padded) among
    /// them. A request at one word would lose the packets of two, one at two words those of three.
    #[test]
    fn the_driver_takes_a_packet_of_every_length() {
        for words in 1..=170 {
            assert_eq!(received(words, RX_REQUEST_WORDS), Some(words), "{words}");
        }
        let lost = |level| (1..=170).filter(move |&w| received(w, level) != Some(w));
        assert!(lost(1).eq([2, 3]) && lost(2).eq([3]));
    }

    /// Fewer words than the level ask for nothing, whatever the time; a byte without its pair is no word.
    #[test]
    fn a_rest_below_the_level_waits() {
        let mut r = LRing::new();
        for k in 0..2 * RX_REQUEST_WORDS {
            assert!(!r.rx_asks(), "{k} bytes");
            let _ = r.rx_byte(k);
        }
        assert!(r.rx_asks());
        assert_eq!(r.rx_read(), 0x0100);
        assert!(!r.rx_asks());
        assert_eq!(r.rx_pointers(), 0x62);
    }
}
