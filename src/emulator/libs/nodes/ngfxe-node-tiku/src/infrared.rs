// SPDX-License-Identifier: MPL-2.0

//! Infrared's bytes between the accessory block's rings and the memory: SDMA moves them, a half-word at a time as the rings
//! ask, where the UPP's BRAIN does.
//!
//! The driver \[C:fw: 05.50's at `0x9E33A`–`0x9E516`, its SDMA routines at `0x3444`–`0x367A`\]:
//!
//! - It lays a frame out in the memory, flushes the rings and starts a channel from there to RBTXR; the frame's first half-word
//!   it writes itself, after which the ring asks for the rest, as on the UPP. At the channel's end it starts one from RBRXR to a
//!   buffer, 512 half-words long, and waits. Both are on one request: the registers they name tell them apart. Their ends are
//!   fast interrupts ([`wiring::sdma_fast_line`]).
//! - At a received frame's end it takes the half-words that came from `COUNT`, which counts them down, and stores what is left
//!   in `BUFFER` itself: `GAUGE` says how many of its bits, from the top, are not stored yet. So the channel gathers what it
//!   reads into `BUFFER` from the top down and stores it as wide as `DSTS` has it.
//! - The frame's bytes lie in the memory in their order. The memory is little-endian, so a half-word's low byte is the first in
//!   the air \[D\]. The rings' model has the first in the high half, as on the big-endian UPP: a half-word of two bytes is turned
//!   on its way in or out, whoever moves it.

use core::slice;

use ngfxe_emu_bus::{Bus, Device};
use ngfxe_emu_core::{Access, AccessAttrs, AccessCtx, Effects, Origin, Time, Width};
use ngfxe_ip_upp::accif::{self, Accif};
use ngfxe_ip_wd2::brain::Row;
use ngfxe_ip_wd2::sdma::{CHANNELS, START, Sdma, reg};

use crate::fabric::{Fab, ticks};
use crate::wiring;

/// The bits of `BUFFER`.
const BUFFER: u32 = 32;
/// The bits of a ring's word.
const WORD: u32 = 16;

/// Whether the ring at `off` (RBTXR or RBRXR) holds two bytes a word, as its owner's control register has it: infrared's, or
/// the cable's where the rings are routed to it.
fn two_bytes(accif: &Accif, off: u32) -> bool {
    let cell = |off| Device::peek(accif, off, Width::W16).unwrap_or(0) as u16;
    let cable = cell(accif::RBCSR) & accif::RB_ROUTE == accif::RB_FUART;
    let one = match (off == accif::RBTXR, cable) {
        (true, true) => cell(accif::FSSR) & accif::FS_TX8,
        (false, true) => cell(accif::FSSR) & accif::FS_RX8,
        (true, false) => cell(accif::IRCSR) & accif::IR_TX8,
        (false, false) => cell(accif::IRCSR) & accif::IR_RX8,
    };
    one == 0
}

/// A read of the accessory block, a ring's word as this die has it.
pub(crate) fn read(accif: &mut Accif, a: &Access, fx: &mut Effects) -> u32 {
    let turn = a.off == accif::RBRXR && two_bytes(accif, a.off);
    let v = Device::read(accif, a, fx);
    if turn { u32::from((v as u16).swap_bytes()) } else { v }
}

/// A write of it, a ring's word as this die has it.
pub(crate) fn write(accif: &mut Accif, a: &Access, v: u32, fx: &mut Effects) {
    let turn = a.off == accif::RBTXR && two_bytes(accif, a.off);
    let v = if turn { u32::from((v as u16).swap_bytes()) } else { v };
    Device::write(accif, a, v, fx);
}

/// An access as wide as a channel's `SRCS` or `DSTS` says, in bits; `None` for a size the driver never writes.
pub(crate) const fn width(bits: u32) -> Option<Width> {
    match bits {
        8 => Some(Width::W8),
        16 => Some(Width::W16),
        32 => Some(Width::W32),
        _ => None,
    }
}

/// `BUFFER` and `GAUGE` with `bits` of `v` gathered.
pub(crate) const fn gathered((buffer, gauge): (u32, u32), v: u32, bits: u32) -> (u32, u32) {
    let kept = if bits < BUFFER { buffer >> bits } else { 0 };
    (kept | v << (BUFFER - bits), gauge + bits)
}

/// The oldest `bits` gathered, and `GAUGE` without them.
pub(crate) const fn oldest((buffer, gauge): (u32, u32), bits: u32) -> (u32, u32) {
    let v = buffer >> (BUFFER - gauge);
    let v = if bits < BUFFER { v & ((1 << bits) - 1) } else { v };
    (v, gauge - bits)
}

impl Fab {
    /// The running channel of the rings' that goes to the sending one (`tx`) or comes from the receiving one.
    fn ring_channel(&self, tx: bool) -> Option<usize> {
        let drsr = self.d.brain.out[Row::Drsr as usize];
        let (end, register) = if tx {
            (reg::DSTP, accif::RBTXR)
        } else {
            (reg::SRCP, accif::RBRXR)
        };
        let s = &self.d.sdma;
        (0..CHANNELS).find(|&ch| {
            (drsr >> (4 * ch)) & 0xF == wiring::SDMA_RING_REQUEST
                && s.word(ch, reg::COMMAND) & START != 0
                && Sdma::mcu_address(s.word(ch, end)) == crate::map::ACCIF + register
        })
    }

    /// Whether [`Self::ir_transfers`] would move a half-word now: a ring asks, its channel runs and takes one. A
    /// request with no channel running, or one that takes none, moves nothing (`crate::levers::GRID_WINDOW`).
    pub(crate) fn ir_would_move(&self) -> bool {
        (self.d.accif.ir_rx_dreq()
            && self
                .ring_channel(false)
                .is_some_and(|ch| self.ir_fit(ch, false).is_some()))
            || (self.d.accif.ir_tx_dreq()
                && self
                    .ring_channel(true)
                    .is_some_and(|ch| self.ir_fit(ch, true).is_some()))
    }

    /// The width of channel `ch`'s accesses on the memory's side when it takes a half-word now, to the sending ring
    /// (`tx`) or from the receiving one: `None` where its size is one the driver never sets or its gathered bits are
    /// full. [`Self::ir_word`] moves nothing where this is `None`.
    fn ir_fit(&self, ch: usize, tx: bool) -> Option<Width> {
        let s = &self.d.sdma;
        let size = if tx { reg::SRCS } else { reg::DSTS };
        width(s.word(ch, size)).filter(|_| s.word(ch, reg::GAUGE) < BUFFER)
    }

    /// Moves every half-word the rings ask for now.
    pub(crate) fn ir_transfers(&mut self) {
        while self.d.accif.ir_rx_dreq()
            && let Some(ch) = self.ring_channel(false)
            && self.ir_word(ch, false)
        {}
        while self.d.accif.ir_tx_dreq()
            && let Some(ch) = self.ring_channel(true)
            && self.ir_word(ch, true)
        {}
    }

    /// Moves one half-word on channel `ch`, to the sending ring (`tx`) or from the receiving one; the channel ends, and its
    /// line is raised, with the last of its `COUNT` + 1. `false` where the channel is set as the driver never sets it.
    fn ir_word(&mut self, ch: usize, tx: bool) -> bool {
        self.channel_meets(ch);
        let s = &self.d.sdma;
        let (at, step, size) = if tx {
            (reg::SRCP, reg::SRCI, reg::SRCS)
        } else {
            (reg::DSTP, reg::DSTI, reg::DSTS)
        };
        let (mut p, step, bits) = (s.word(ch, at), s.word(ch, step), s.word(ch, size));
        let mut held = (s.word(ch, reg::BUFFER), s.word(ch, reg::GAUGE));
        let Some(w) = self.ir_fit(ch, tx) else {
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
            if tx {
                while held.1 < WORD {
                    let a = Sdma::mcu_address(p);
                    let v = match w {
                        Width::W8 => u32::from(bus.read8(&ac, a)),
                        Width::W16 => u32::from(bus.read16(&ac, a)),
                        Width::W32 => bus.read32(&ac, a),
                    };
                    held = gathered(held, v, bits);
                    p = p.wrapping_add(step);
                }
                let (v, left) = oldest(held, WORD);
                held.1 = left;
                bus.write16(&ac, crate::map::ACCIF + accif::RBTXR, v as u16);
            } else {
                let v = bus.read16(&ac, crate::map::ACCIF + accif::RBRXR);
                held = gathered(held, u32::from(v), WORD);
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
        }
        let s = &mut self.d.sdma;
        s.set_word(ch, at, p);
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
    use ngfxe_emu_core::{AccessKind, AddrSpace};

    use super::*;

    /// The frame's bytes go out in the order they lie in the memory, the low one of a half-word first, whether the MCU writes it
    /// or SDMA; and come in so.
    #[test]
    fn a_half_word_s_low_byte_is_the_first_in_the_air() {
        let mut a = Accif::new(&wiring::accif(26_000_000));
        let mut fx = Effects::default();
        let cx = AccessCtx {
            master: crate::masters::MCU,
            origin: Origin::default(),
            attrs: AccessAttrs::default(),
            time: Time(0),
        };
        let at = |off, kind| Access::new(&cx, AddrSpace::default(), off, Width::W16, kind);
        write(&mut a, &at(accif::RBTXR, AccessKind::Write), 0x82C0, &mut fx);
        assert_eq!((a.ir.tx_n, &a.ir.tx_b[..2]), (2, &[0xC0, 0x82][..]));
        a.ir.rx_w[0] = 0xC082;
        a.ir.rx_n = 1;
        assert_eq!(read(&mut a, &at(accif::RBRXR, AccessKind::Read), &mut fx), 0x82C0);
        // a byte a word, as the cable's serial mode sets it, stays where it is
        write(
            &mut a,
            &at(accif::IRCSR, AccessKind::Write),
            u32::from(accif::IR_TX8),
            &mut fx,
        );
        write(&mut a, &at(accif::RBTXR, AccessKind::Write), 0x4100, &mut fx);
        assert_eq!((a.ir.tx_n, a.ir.tx_b[2]), (3, 0x41));
    }

    /// What the driver does with a frame whose half-words are odd in number: it shifts `BUFFER` down by what `GAUGE` leaves out
    /// and stores it.
    #[test]
    fn half_words_gather_from_the_top_down() {
        let one = gathered((0xDEAD_BEEF, 0), 0x2211, 16);
        assert_eq!(one.1, 16);
        assert_eq!(one.0 >> (BUFFER - one.1), 0x2211);
        let two = gathered(one, 0x4433, 16);
        assert_eq!(two, (0x4433_2211, 32));
        assert_eq!(oldest(two, 32), (0x4433_2211, 0));
    }

    /// A word read whole goes out a half-word at a time, its low half first; one at an odd address is read byte by byte.
    #[test]
    fn a_word_goes_out_low_half_first() {
        let held = gathered((0, 0), 0x4433_2211, 32);
        assert_eq!(oldest(held, 16), (0x2211, 16));
        assert_eq!(oldest((held.0, 16), 16), (0x4433, 0));
        let bytes = gathered(gathered((0, 0), 0x11, 8), 0x22, 8);
        assert_eq!(oldest(bytes, 16), (0x2211, 0));
    }
}
