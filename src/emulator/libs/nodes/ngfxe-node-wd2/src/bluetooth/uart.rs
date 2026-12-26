// SPDX-License-Identifier: MPL-2.0

//! The Bluetooth chip on the accessory interface's third port and on GenIO lines ([`BlueCore2`]), where the board fits
//! one: the 7610's.
//!
//! The 7610's driver sets the pins up at its start \[C:fw: 7.0642.0's `BC02_UART1.pdd`, `0x503EC228` and
//! `0x503EC4E4`\]: the chip's reset, the host's wake-up line and its RTS are outputs, the chip's CTS and host wake-up
//! line inputs routed to GenIO interrupt lines 1 (selector 6, GenIO 10) and 4 (selector 6, GenIO 22, either edge). Its
//! handlers for the port's receive and transmit interrupts are on the CTSI's FIQ side ([`wiring::LPORT_RX`],
//! [`wiring::LPORT_TX`]), those for the two lines on its IRQ side.
//!
//! The port's rings are [`LPort`]'s, beside the accessory block's cells, and no transfer of the system's DMA reaches
//! them: the driver moves every byte itself. After each device phase the node takes the chip and the port to its tick:
//! the phone's latches to the chip, the bytes both ways, the interrupts, the chip's lines to the pins.

use ngfxe_emu_bus::DeviceSet;
use ngfxe_ip_upp::accif::lport::LPort;
use ngfxe_ip_upp::accif::{Accif, LRBRXICWR, LRBTXICWR, LS_TXNONE, LSSR};
use ngfxe_ip_upp::pup::Pup;
use ngfxe_part_wireless::BlueCore2;
use ngfxe_part_wireless::bluecore2::Config;

use crate::fabric::Fab;
use crate::wiring;

/// The chip's pins on the board, GenIO numbers: wiring. The host's RTS is a pin too, which the chip does not follow
/// (`ngfxe_part_wireless::bluecore2`).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) struct Pins {
    /// Its reset, low holds it.
    pub(crate) reset: u32,
    /// The host's wake-up line to it.
    pub(crate) wake: u32,
    /// Its CTS.
    pub(crate) cts: u32,
    /// Its host wake-up line.
    pub(crate) host_wake: u32,
}

/// The chip, its pins and the port's rings.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct UartBluetooth {
    /// Its pins: wiring.
    pub(crate) pins: Pins,
    /// The chip.
    pub(crate) chip: BlueCore2,
    /// The port's rings.
    pub(crate) port: LPort,
}

/// What a tick brings the phone.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
struct Told {
    /// The transmit interrupt.
    sent: bool,
    /// The receive interrupt.
    received: bool,
}

impl UartBluetooth {
    /// The chip on `pins`, held in reset, with the version code `version`.
    pub(crate) const fn new(pins: Pins, version: [u8; 4]) -> UartBluetooth {
        UartBluetooth {
            pins,
            chip: BlueCore2::new(Config {
                step_hz: crate::TIME_BASE.step_hz(),
                version,
            }),
            port: LPort::new(),
        }
    }

    /// What `off` of the accessory block reads as, where the port answers instead of the block's cell `v`; a read of
    /// the receive register takes what it gives.
    pub(crate) fn read(&mut self, off: u32, v: u32, accif: &Accif) -> u32 {
        let own = self.port.read(off, accif.lssr());
        own.map_or_else(|| self.status(off, v), u32::from)
    }

    /// [`UartBluetooth::read`] without taking anything.
    pub(crate) fn peek(&self, off: u32, v: u32, accif: &Accif) -> u32 {
        let own = self.port.peek(off, accif.lssr());
        own.map_or_else(|| self.status(off, v), u32::from)
    }

    /// `LSSR`'s bit 7 as the transmit ring stands, any other register as it reads.
    fn status(&self, off: u32, v: u32) -> u32 {
        if off == LSSR && self.port.idle() {
            v | u32::from(LS_TXNONE)
        } else {
            v
        }
    }

    /// The bytes moved both ways up to `now`.
    fn pump(&mut self, now: u64, accif: &Accif) -> Told {
        let (byte, lssr) = (accif.l_byte_ticks(), accif.lssr());
        let [count, threshold] = [LRBTXICWR, LRBRXICWR].map(|r| accif.reg[(r >> 1) as usize]);
        let mut told = Told::default();
        while let Some((b, at)) = self.port.sent(now, byte) {
            self.chip.give(b, at);
            told.sent |= self.port.sent_interrupt(lssr, count);
        }
        while let Some(from) = self.chip.sends_from()
            && let Some(at) = self.port.receives_at(now.max(from), byte)
            && now >= at
            && let Some(b) = self.chip.take(at)
        {
            told.received |= self.port.receive(b, byte, lssr, threshold);
        }
        if self.chip.sends_from().is_none() {
            self.port.quiet();
            if self.port.taken() {
                self.chip.taken(now);
            }
        }
        told
    }

    /// The next step the chip or the port has work at; 0 for now.
    pub(crate) fn due(&self) -> u64 {
        self.chip.due().min(self.port.due(self.chip.sends_from()))
    }

    /// The phone's power gone and back: the chip held in reset, the rings empty.
    pub(crate) fn power_on(&mut self, pup: &mut Pup) {
        self.chip.hold();
        self.port.reset_state();
        pup.set_input(self.pins.cts, true, self.chip.cts());
        pup.set_input(self.pins.host_wake, true, self.chip.host_wake());
    }
}

impl Fab {
    /// The chip and the port taken to `now`, their interrupts and the chip's pins with them.
    pub(crate) fn bluetooth_uart_tick(&mut self, now: u64) {
        let d = &mut *self.d;
        let Some(b) = d.bluetooth_uart.as_deref_mut() else {
            return;
        };
        let p = b.pins;
        b.chip.lines(d.pup.out(p.reset), d.pup.out(p.wake), now);
        b.chip.advance(now);
        let told = b.pump(now, &d.accif);
        let fx = &mut self.cx.fx;
        d.pup.drive(p.cts, b.chip.cts(), fx);
        d.pup.drive(p.host_wake, b.chip.host_wake(), fx);
        self.drain();
        if told.sent {
            self.d.raise(wiring::LPORT_TX);
        }
        if told.received {
            self.d.raise(wiring::LPORT_RX);
        }
        self.drain();
    }
}
