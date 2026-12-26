// SPDX-License-Identifier: MPL-2.0

//! USB: the die's controller ([`W2fc`]), the board's transceiver on its pins, and what the connector leads to: a cable's
//! far end, the port of a PC ([`Port`]).
//!
//! | What the controller meets | What the node does |
//! |---|---|
//! | the cable's voltage | the transceiver tells the die of it. `FIFPSR8` says whether the block sees that or a bit of the software's ([`Funcif::usb_attached`]) \[C:fw: 05.50 has it see the bit and sets that itself, 10 ms after the cable's interrupt\] |
//! | the pull-up | `SYSCON1`'s bit asks for it, a GENIO pin of the board lets it reach D+ \[C:fw: the driver drives line 18 with the bit\] |
//! | its interrupt | a level into the IRQ controller ([`wiring::USB_LINE`]) |
//! | the cable's own interrupts | one while a cable is there, one while there is none ([`wiring::USB_IN_LINE`], [`wiring::USB_OUT_LINE`]), levels \[D: each one's handler turns itself off and the other on\] |
//! | its DMA requests | the SDMA's channels, a byte at a time ([`Fab::usb_tick`]) |
//!
//! A channel of the SDMA's never ends by its own count: the driver asks for one byte more than the transfer has, and
//! takes the end from the controller. It stores what the channel still holds in `BUFFER` itself, by `GAUGE`, so the
//! bytes gather there as infrared's do (`crate::infrared`) \[C:fw: 05.50's at `0x3354` and `0x3642`\].
//!
//! The port is the node's host port [`USB_PORT`], whose bytes are the frames of `ngfxe_usb::cable`: what the PC asks of
//! the bus is an input of the run, as a serial line's bytes are, and each transaction happens at a step of the phone's.

use core::slice;

use ngfxe_emu_bus::Bus;
use ngfxe_emu_core::{AccessAttrs, AccessCtx, Origin, Time, Width};
use ngfxe_ip_omap::w2fc::{self, W2fc};
use ngfxe_ip_tiku::funcif::Funcif;
use ngfxe_ip_upp::pup::Pup;
use ngfxe_ip_wd2::brain::Row;
use ngfxe_ip_wd2::icv::Icv;
use ngfxe_ip_wd2::sdma::{CHANNELS, START, Sdma, reg};
use ngfxe_part_usb::port::Port;
use ngfxe_usb::bus::PACKET_MAX;

use crate::fabric::{Fab, ticks};
use crate::infrared::{gathered, oldest, width};
use crate::wiring;

/// The USB connector's host port: a PC at the far end of the cable.
pub const USB_PORT: &str = "usb";

/// The bits of a byte, the controller's side of a channel.
const BYTE: u32 = 8;

/// The controller, its pins and its connector.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Usb {
    /// The GENIO pin that lets the pull-up reach D+; `None` on a board with no transceiver, whose connector has no USB.
    /// Wiring.
    pull_up: Option<u32>,
    /// The controller.
    pub(crate) chip: W2fc,
    /// The PC's port.
    pub(crate) port: Port,
}

impl Usb {
    /// The controller at its reset, no cable at the connector.
    pub(crate) fn new(pull_up: Option<u32>) -> Usb {
        let mut chip = W2fc::new();
        chip.set_line(false);
        Usb {
            pull_up,
            chip,
            port: Port::new(crate::TIME_BASE.step_hz()),
        }
    }

    /// Whether the board has a USB connector.
    pub(crate) const fn fitted(&self) -> bool {
        self.pull_up.is_some()
    }

    /// The controller's inputs as `pup` and `funcif` leave them, and its lines on `icv`.
    pub(crate) fn follow(&mut self, pup: &Pup, funcif: &Funcif, icv: &mut Icv) {
        self.chip.set_line(self.pull_up.is_some_and(|p| pup.out(p)));
        self.chip.set_attached(funcif.usb_attached(self.chip.cable));
        self.lines(icv);
    }

    /// The lines as they stand.
    pub(crate) fn lines(&self, icv: &mut Icv) {
        let cable = self.chip.cable;
        for ((bank, bit), on) in [
            (wiring::USB_LINE, self.chip.irq()),
            (wiring::USB_IN_LINE, self.fitted() && cable),
            (wiring::USB_OUT_LINE, self.fitted() && !cable),
        ] {
            if on {
                let _ = icv.raise(bank, bit);
            } else {
                icv.lower(bank, bit);
            }
        }
    }

    /// The die loses its power at `now`: the pull-up is off, and the PC sees the phone go.
    pub(crate) fn power_off(&mut self, now: u64) {
        self.chip.reset_state();
        self.chip.set_line(false);
        self.port.advance(now, &mut self.chip);
    }
}

impl crate::TikuNode {
    /// The USB controller and the port its cable ends at, where the board has a connector for it.
    #[must_use]
    pub fn usb(&self) -> Option<(&W2fc, &Port)> {
        let u = &*self.fab().d.usb;
        u.fitted().then_some((&u.chip, &u.port))
    }
}

impl crate::devs::Devs {
    /// The controller's inputs and lines after a write to PUP, a pad's function or the controller, or a cable's move.
    pub(crate) fn usb_follow(&mut self) {
        self.usb.follow(&self.pup, &self.funcif, &mut self.icv);
    }
}

impl Fab {
    /// The SDMA channel whose next byte can move now, with the controller's channel and whether it goes to the PC.
    fn usb_channel(&self) -> Option<(usize, usize, bool)> {
        let drsr = self.d.brain.out[Row::Drsr as usize];
        let (s, chip) = (&self.d.sdma, &self.d.usb.chip);
        if !chip.dma_asks() {
            return None;
        }
        (0..CHANNELS).find_map(|ch| {
            let request = (drsr >> (4 * ch)) & 0xF;
            let (mine, to_host) = match (
                request.checked_sub(wiring::SDMA_USB_FROM_HOST),
                request.checked_sub(wiring::SDMA_USB_TO_HOST),
            ) {
                (Some(k), _) => (k as usize, false),
                (None, Some(k)) => (k as usize, true),
                (None, None) => return None,
            };
            let memory = if to_host { reg::SRCS } else { reg::DSTS };
            let moves = mine < w2fc::CHANNELS
                && s.word(ch, reg::COMMAND) & START != 0
                && if to_host {
                    chip.dma_wants(mine)
                } else {
                    chip.dma_has(mine)
                } != 0
                && width(s.word(ch, memory)).is_some()
                && s.word(ch, reg::GAUGE) <= 32 - BYTE;
            moves.then_some((ch, mine, to_host))
        })
    }

    /// The step of the next change of the bus or of a DMA channel.
    pub(crate) fn usb_due(&self) -> u64 {
        let u = &self.d.usb;
        if self.usb_channel().is_some() {
            return self.cx.now;
        }
        u.port.due(&u.chip)
    }

    /// The bus taken to `now`, the DMA's bytes with it, and the controller's line.
    pub(crate) fn usb_tick(&mut self, now: u64) {
        if self.usb_due() > now {
            return;
        }
        let u = &mut *self.d.usb;
        u.port.advance(now, &mut u.chip);
        while let Some((ch, mine, to_host)) = self.usb_channel() {
            self.usb_move(ch, mine, to_host);
        }
        let d = &mut *self.d;
        d.usb.lines(&mut d.icv);
        self.drain();
    }

    /// Moves what the controller's channel `mine` has, or has room for, on the SDMA's channel `ch`: a packet at most.
    fn usb_move(&mut self, ch: usize, mine: usize, to_host: bool) {
        self.channel_meets(ch);
        let s = &self.d.sdma;
        let (at, step, size) = if to_host {
            (reg::SRCP, reg::SRCI, reg::SRCS)
        } else {
            (reg::DSTP, reg::DSTI, reg::DSTS)
        };
        let (mut p, step, bits) = (s.word(ch, at), s.word(ch, step), s.word(ch, size));
        let mut held = (s.word(ch, reg::BUFFER), s.word(ch, reg::GAUGE));
        let count = s.word(ch, reg::COUNT);
        let Some(w) = width(bits) else { return };
        let ac = AccessCtx {
            master: crate::masters::SDMA,
            origin: Origin::default(),
            attrs: AccessAttrs::DMA,
            time: Time(ticks(self.cx.now)),
        };
        let chip = &mut self.d.usb.chip;
        let mut bytes = [0u8; PACKET_MAX];
        let has = if to_host {
            chip.dma_wants(mine)
        } else {
            chip.dma_has(mine)
        };
        let n = has.min(PACKET_MAX).min(count as usize + 1);
        if !to_host {
            for b in &mut bytes[..n] {
                *b = chip.dma_read(mine);
            }
        }
        {
            let mut bus = Bus {
                views: slice::from_mut(&mut self.view),
                view: 0,
                stores: &mut self.stores,
                devs: &mut *self.d,
                ctx: &mut self.cx,
                obs: &mut self.obs,
            };
            for b in &mut bytes[..n] {
                if to_host {
                    if held.1 < BYTE {
                        let a = Sdma::mcu_address(p);
                        let v = match w {
                            Width::W8 => u32::from(bus.read8(&ac, a)),
                            Width::W16 => u32::from(bus.read16(&ac, a)),
                            Width::W32 => bus.read32(&ac, a),
                        };
                        held = gathered(held, v, bits);
                        p = p.wrapping_add(step);
                    }
                    let (v, left) = oldest(held, BYTE);
                    held.1 = left;
                    *b = v as u8;
                } else {
                    held = gathered(held, u32::from(*b), BYTE);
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
        }
        if to_host {
            for b in &bytes[..n] {
                self.d.usb.chip.dma_write(mine, *b);
            }
        }
        let s = &mut self.d.sdma;
        s.set_word(ch, at, p);
        s.set_word(ch, reg::BUFFER, held.0);
        s.set_word(ch, reg::GAUGE, held.1);
        match count.checked_sub(n as u32) {
            Some(left) => s.set_word(ch, reg::COUNT, left),
            None => {
                s.set_word(ch, reg::COUNT, 0);
                s.set_word(ch, reg::COMMAND, 0);
                self.d.raise(wiring::sdma_line(ch));
            }
        }
    }
}
