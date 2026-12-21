// SPDX-License-Identifier: MPL-2.0

//! The memory card in the slot: the card (`ngfxe_part_mem::mmc`) on the port's sequencer (`ngfxe_ip_wd2::mmc::run`), its
//! supply lines, its blocks through the DMA and the port's three interrupt sources, as TIKU's node has them.
//!
//! Nothing of the card is built with the slot empty: the port is then the latches of `ngfxe_ip_wd2::mmc`, and the machine,
//! its sections and its media are those of a node with no slot. The session lays a card in the slot [`crate::MMC_SLOT`];
//! it stays in for the machine's life, as the phone's battery lies over it. The phone has no pin that tells a card is in,
//! and its driver asks for one at its start \[C:fw: EPBUSM.DLL's media-change object says "in" from its start
//! (`0x503FBD94`) and binds no interrupt\].
//!
//! The port's interrupts are levels of its `STATUS` (`lines`), with or without a card: `IrqMMCCmdIdle` (source 23)
//! while bit 3 is clear, `IrqMMCDataIdle` (21) while bit 2 is, `IrqMMCCmdRdy` (24) while bit 8 is set \[C:fw: the card
//! driver binds the three by name and reads the same bits as their events (`0x503FB8A0`); each handler disables its own
//! source first, and a wait enables it only where `STATUS` says the event has not come; D: so each is a level of its
//! bit, as every line of the controllers is\].
//!
//! A card's block is one transfer of a channel whose request select is the card port's
//! ([`wiring::SDMA_MMC_REQUEST`]), armed before the port asks for it: elements of a byte on the port's side, the
//! memory's 32 bits with a step of 4, packed least significant byte first, `COUNT` the bytes less one \[C:fw: the
//! kernel's set-ups for request 5 each way (`0x50319444`, `0x503195E8`) give the port's side 8 bits from its table at
//! `0x503401C0` and the memory's side 32 bits, and its starts (`0x50319568`, `0x5031970C`) the length shifted by 0
//! (`0x503401E4`), less one\].

use alloc::boxed::Box;

use ngfxe_card::Image;
use ngfxe_emu_bus::{Bus, DeviceSet, Fidelity, Rung};
use ngfxe_emu_core::{Access, AccessAttrs, AccessCtx, Effects, Origin, Time, Width};
use ngfxe_ip_upp::pup::Pup;
use ngfxe_ip_wd2::mmc::run::{
    CardBus, NO_INDEX, Response, Run, STATUS_COMMAND_RUNS, STATUS_DATA_RUNS, STATUS_WORD, Wants,
};
use ngfxe_ip_wd2::mmc::{self, Mmc, STATUS};
use ngfxe_ip_wd2::sdma::{self, Sdma, reg};
use ngfxe_ip_wd2::sysctl::Row;
use ngfxe_part_mem::mmc::{Answer, MmcCard};

use crate::devs::Devs;
use crate::fabric::{Fab, TPS, ticks};
use crate::map::MMC_BASE;
use crate::wiring;

/// The card's known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // TIKU's card and port, the card in from the machine's start; one with files on it read again and again
    Fidelity {
        device: "card",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// An LP3928 whose latch clock is grounded. The regulator is on with either enable high. With EN1 alone high
/// the card's return path is direct. EN2 alone disables the shifter, both high latch the return path on rising
/// edges \[R: TI LP3928 SNVS189A p. 12\]. No such edge can arrive here \[D\]. The port gets no answer outside
/// direct mode, including when an enable is not driven \[S\].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct Lp3928 {
    pub(crate) en1: u32,
    pub(crate) en2: u32,
}

impl Lp3928 {
    fn powered(self, pins: &Pup) -> bool {
        pins.driven(self.en1) == Some(true) || pins.driven(self.en2) == Some(true)
    }

    fn direct(self, pins: &Pup) -> bool {
        pins.driven(self.en1) == Some(true) && pins.driven(self.en2) == Some(false)
    }
}

/// A card in the slot.
pub struct CardSlot {
    /// The port at work.
    pub run: Run,
    /// The card.
    pub card: MmcCard,
    /// Board wiring. Both pin levels are already in the PUP's state.
    pub(crate) interface: Option<Lp3928>,
}

impl CardSlot {
    /// `card` in the slot of a node of `tick_hz` ticks a second, its supply off.
    pub(crate) fn new(card: Image, tick_hz: u64, interface: Option<Lp3928>) -> Box<CardSlot> {
        Box::new(CardSlot {
            run: Run::new(tick_hz),
            card: MmcCard::new(card),
            interface,
        })
    }
}

/// The card as the port's bus has it, disconnected while its level shifter cannot return a reply.
struct OnBus<'a>(Option<&'a mut MmcCard>);

impl CardBus for OnBus<'_> {
    fn command(&mut self, index: u8, argument: u32) -> Option<Response> {
        let one = |word, index| Response {
            words: [word, 0, 0, 0],
            count: 1,
            index,
        };
        Some(match self.0.as_deref_mut()?.command(index, argument)? {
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
        match self.0.as_deref_mut().and_then(MmcCard::read_block) {
            Some(b) if out.len() == b.len() => {
                out.copy_from_slice(&b);
                true
            }
            _ => false,
        }
    }

    fn write(&mut self, block: &[u8]) -> bool {
        self.0.as_deref_mut().is_some_and(|card| card.write_block(block))
    }
}

/// The port's three interrupt sources as its `STATUS` stands (the module's text).
pub(crate) fn lines(port: &Mmc, fx: &mut Effects) {
    let status = port.value(STATUS);
    for (source, high) in [
        (wiring::MMC_COMMAND_IDLE, status & STATUS_COMMAND_RUNS == 0),
        (wiring::MMC_DATA_IDLE, status & STATUS_DATA_RUNS == 0),
        (wiring::MMC_WORD, status & STATUS_WORD != 0),
    ] {
        let net = wiring::source(source);
        if high {
            fx.raise(net);
        } else {
            fx.lower(net);
        }
    }
}

impl Devs {
    /// The card port's read `a`.
    pub(crate) fn mmc_read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        let v = match self.slot.as_deref_mut() {
            Some(s) => s.run.read(&mut self.mmc, a, a.time.0 / TPS, fx),
            None => ngfxe_emu_bus::Device::read(&mut self.mmc, a, fx),
        };
        lines(&self.mmc, fx);
        v
    }

    /// The card port's write `a`.
    pub(crate) fn mmc_write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        match self.slot.as_deref_mut() {
            Some(s) => {
                let ccr = self.sysctl.output(Row::Ccr);
                s.run.write(&mut self.mmc, a, value, a.time.0 / TPS, ccr);
            }
            None => ngfxe_emu_bus::Device::write(&mut self.mmc, a, value, fx),
        }
        lines(&self.mmc, fx);
    }

    /// The card's supply at reset and after an output changes.
    pub(crate) fn card_supply(&mut self) {
        if let Some(s) = self.slot.as_deref_mut() {
            let on = match s.interface {
                Some(lp) => lp.powered(&self.pup),
                None => self.gpio.driven(wiring::MMC_SUPPLY_LINE) == Some(true),
            };
            s.card.supply(on);
        }
    }
}

/// The DMA channel armed for the card port, if one is.
fn armed(d: &Devs) -> Option<usize> {
    (0..sdma::CHANNELS).find(|ch| {
        d.sysctl.dma_request(*ch) == wiring::SDMA_MMC_REQUEST && d.sdma.word(*ch, reg::COMMAND) & sdma::START != 0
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
        let connected = s.interface.is_none_or(|lp| lp.direct(&d.pup));
        let mut bus = OnBus(connected.then_some(&mut s.card));
        s.run.tick(&mut d.mmc, &mut bus, now, &mut self.cx.fx);
        lines(&d.mmc, &mut self.cx.fx);
        self.drain();
        self.card_moves();
    }

    /// Moves the block the card port waits for, where a channel is armed for it, then tells the port and raises the
    /// channel's line. Called as the port asks and as a channel is started, whichever comes last.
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
        if Sdma::mcu_address(word(port)) != MMC_BASE + mmc::DATA || bytes != len {
            return;
        }
        let (mut at, step, Some(w)) = (word(mem), word(step), width(word(size))) else {
            return;
        };
        block[..len].copy_from_slice(s.run.block(&d.mmc));
        let ac = AccessCtx {
            master: crate::masters::SDMA,
            origin: Origin::default(),
            attrs: AccessAttrs::DMA,
            time: Time(ticks(now)),
        };
        let mut bus = Bus {
            views: core::slice::from_mut(&mut self.view),
            view: 0,
            stores: &mut self.mem.stores,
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
