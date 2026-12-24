// SPDX-License-Identifier: MPL-2.0

//! The memory card in the slot: the card (`ngfxe_part_mem::mmc`) on the port's sequencer (`ngfxe_ip_wd2::mmc::run`), its
//! supply's line and its blocks through the SDMA.
//!
//! Nothing of it is built with the slot empty: the port is then the latches of `ngfxe_ip_wd2::mmc`, and the machine, its
//! sections and its media are those of a node with no slot. The session lays a card in the slot [`crate::MMC_SLOT`]; it stays in
//! for the machine's life, as the phone's battery lies over it.
//!
//! A card's block is one transfer of a channel BRAIN's `DRSR` routes to the port ([`crate::wiring::SDMA_MMC_REQUEST`]), armed
//! before the port asks for it: elements of a byte on the port's side, the memory's 1, 2 or 4 bytes wide, packed least
//! significant byte first \[C:fw: 05.50's SDMA driver sets the port's `DATA` at 8 bits and an aligned buffer at 32, and
//! counts the port's elements\].

use alloc::boxed::Box;

use ngfxe_card::Image;
use ngfxe_emu_bus::Bus;
use ngfxe_emu_core::{Access, AccessAttrs, AccessCtx, Effects, Origin, Time, Width};
use ngfxe_ip_wd2::brain::Row;
use ngfxe_ip_wd2::mmc;
use ngfxe_ip_wd2::mmc::run::{CardBus, NO_INDEX, Response, Run, Wants};
use ngfxe_ip_wd2::sdma::{self, Sdma, reg};
use ngfxe_part_mem::mmc::{Answer, MmcCard};

use crate::devs::Devs;
use crate::fabric::{Fab, ticks};
use crate::wiring;

/// A card in the slot.
pub(crate) struct CardSlot {
    /// The port at work.
    pub run: Run,
    /// The card.
    pub card: MmcCard,
}

impl CardSlot {
    /// `card` in the slot of a node of `tick_hz` ticks a second, its supply off.
    pub(crate) fn new(card: Image, tick_hz: u64) -> Box<CardSlot> {
        Box::new(CardSlot {
            run: Run::new(tick_hz),
            card: MmcCard::new(card),
        })
    }
}

/// The card as the port's bus has it.
struct OnBus<'a>(&'a mut MmcCard);

impl CardBus for OnBus<'_> {
    fn command(&mut self, index: u8, argument: u32) -> Option<Response> {
        let one = |word, index| Response {
            words: [word, 0, 0, 0],
            count: 1,
            index,
        };
        Some(match self.0.command(index, argument)? {
            Answer::Status(s) => one(s, u32::from(index)),
            Answer::Conditions(c) => one(c, NO_INDEX),
            Answer::Register(words) => Response {
                words,
                count: 4,
                index: NO_INDEX,
            },
        })
    }

    fn read(&mut self, out: &mut [u8]) -> bool {
        match self.0.read_block() {
            Some(b) if out.len() == b.len() => {
                out.copy_from_slice(&b);
                true
            }
            _ => false,
        }
    }

    fn write(&mut self, block: &[u8]) -> bool {
        self.0.write_block(block)
    }
}

impl Devs {
    /// The card port's read `a`.
    pub(crate) fn mmc_read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        match self.slot.as_deref_mut() {
            Some(s) => s.run.read(&mut self.mmc, a, ngfxe_ip_upp::clock::ticks(a.time), fx),
            None => ngfxe_emu_bus::Device::read(&mut self.mmc, a, fx),
        }
    }

    /// The card port's write `a`.
    pub(crate) fn mmc_write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        match self.slot.as_deref_mut() {
            Some(s) => {
                let ccr = self.brain.out[Row::Ccr as usize];
                let now = ngfxe_ip_upp::clock::ticks(a.time);
                s.run.write(&mut self.mmc, a, value, now, ccr);
            }
            None => ngfxe_emu_bus::Device::write(&mut self.mmc, a, value, fx),
        }
    }

    /// After a write to a GPIO bank: the card's supply as its line leaves it.
    pub(crate) fn card_supply(&mut self) {
        if let Some(s) = self.slot.as_deref_mut() {
            s.card.supply(crate::ports::left(&self.gpio, wiring::MMC_SUPPLY_LINE));
        }
    }
}

/// The SDMA channel armed for the card port, if one is.
fn armed(d: &Devs) -> Option<usize> {
    let drsr = d.brain.out[Row::Drsr as usize];
    (0..sdma::CHANNELS).find(|ch| {
        (drsr >> (4 * ch)) & 0xF == wiring::SDMA_MMC_REQUEST && d.sdma.word(*ch, reg::COMMAND) & sdma::START != 0
    })
}

/// An element's width, from a channel's size in bits; `None` for one the driver never writes.
fn width(bits: u32) -> Option<Width> {
    match bits {
        0x08 => Some(Width::W8),
        0x10 => Some(Width::W16),
        0x20 => Some(Width::W32),
        _ => None,
    }
}

impl Fab {
    /// What the card port has due at `now`.
    pub(crate) fn card_tick(&mut self, now: u64) {
        let d = &mut *self.d;
        let Some(s) = d.slot.as_deref_mut() else { return };
        if s.run.due() > now {
            return;
        }
        s.run.tick(&mut d.mmc, &mut OnBus(&mut s.card), now, &mut self.cx.fx);
        self.drain();
        self.card_moves();
    }

    /// Moves the block the card port waits for, where a channel is armed for it, then tells the port and raises the
    /// channel's line. Called as the port asks and as a channel is armed, whichever comes last.
    pub(crate) fn card_moves(&mut self) {
        let now = self.cx.now;
        let d = &mut *self.d;
        let Some(s) = d.slot.as_deref_mut() else { return };
        let Some(wants) = s.run.wants() else { return };
        let Some(ch) = armed(d) else { return };
        let Some(s) = d.slot.as_deref_mut() else { return };
        let mut block = [0u8; mmc::run::BLOCK];
        let len = s.run.block(&d.mmc).len();
        let (port, mem, step, size) = match wants {
            Wants::Drain => (reg::SRCP, reg::DSTP, reg::DSTI, reg::DSTS),
            Wants::Fill => (reg::DSTP, reg::SRCP, reg::SRCI, reg::SRCS),
        };
        let word = |r| d.sdma.word(ch, r);
        let bytes = word(reg::COUNT) as usize + 1;
        // another block, or the other way: the channel is not this block's
        if Sdma::mcu_address(word(port)) != mmc::BASE + mmc::DATA || bytes != len {
            return;
        }
        let (mut at, step, Some(w)) = (word(mem), word(step), width(word(size))) else {
            return;
        };
        block[..len].copy_from_slice(s.run.block(&d.mmc));
        self.channel_meets(ch);
        let ac = AccessCtx {
            master: crate::masters::SDMA,
            origin: Origin::default(),
            attrs: AccessAttrs::DMA,
            time: Time(ticks(now)),
        };
        let mut bus = Bus {
            views: core::slice::from_mut(&mut self.view),
            view: 0,
            stores: &mut self.stores,
            devs: &mut *self.d,
            ctx: &mut self.cx,
            obs: &mut self.obs,
        };
        for e in block[..len].chunks_mut(usize::from(w.bytes())) {
            let a = Sdma::mcu_address(at);
            if wants == Wants::Drain {
                let v = e.iter().rev().fold(0u32, |v, b| v << 8 | u32::from(*b));
                match w {
                    Width::W8 => bus.write8(&ac, a, v as u8),
                    Width::W16 => bus.write16(&ac, a, v as u16),
                    Width::W32 => bus.write32(&ac, a, v),
                }
            } else {
                let v = match w {
                    Width::W8 => u32::from(bus.read8(&ac, a)),
                    Width::W16 => u32::from(bus.read16(&ac, a)),
                    Width::W32 => bus.read32(&ac, a),
                };
                for (b, x) in e.iter_mut().zip(v.to_le_bytes()) {
                    *b = x;
                }
            }
            at = at.wrapping_add(step);
        }
        let d = &mut *self.d;
        d.sdma.set_word(ch, mem, at);
        d.sdma.set_word(ch, reg::COMMAND, 0);
        if let Some(s) = d.slot.as_deref_mut() {
            if wants == Wants::Fill {
                s.run.block(&d.mmc).copy_from_slice(&block[..len]);
            }
            s.run.moved(&d.mmc, now);
        }
        self.d.raise(wiring::sdma_line(ch));
        // the port's next due is new
        self.cx.fx.touch();
        self.drain();
    }
}
