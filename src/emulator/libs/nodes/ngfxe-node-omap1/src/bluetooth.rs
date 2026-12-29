// SPDX-License-Identifier: MPL-2.0

//! The board's Bluetooth chip ([`Bluetooth`]) on UART1 with its RTS and CTS, its reset and its wake-up line on two GPIO
//! lines, the line it wakes the host by on an MPUIO line.
//!
//! The chip's CTS output is the UART's CTS pin and the UART's RTS the chip's: low for "send" both ways. A line the
//! chip's host doesn't drive holds it in its reset, or lets it sleep, by the pulls a board has there \[S\].
//!
//! Characters: each takes the UART's own time both ways, whatever rate the chip was told \[D: the driver moves both
//! ends together\]. One the UART sends reaches the chip as it ends, and the chip's next one starts when the one before
//! it has ended. While the UART is off the chip's wait \[S\].
//!
//! The air is a host port ([`crate::BT_PORT`]): the frames of `ngfxe_bluetooth::air`, between the chip's controller and
//! the devices of a host.
//!
//! Not here: the chip's clock, whose switch (GPIO0 on the 9500's and the 7710's boards) nothing listens to, and its
//! voice, on MCSI1.
//!
//! State: the chip's section, and the two characters under way.

use alloc::boxed::Box;

use ngfxe_emu_core::{Effects, LinkItem, Time};
use ngfxe_ip_omap::omap1::gpio::Gpio;
use ngfxe_ip_omap::omap1::mpuio::Mpuio;
use ngfxe_ip_omap::omap1::uart::Uart;
use ngfxe_part_wireless::BlueCore2;

use crate::board::BluetoothFacts;

/// The UART the chip is on: UART1.
pub(crate) const UART: usize = 0;
/// What the air's host port says waits while a frame does: as many bytes as a host link keeps ahead in a UART
/// (`ngfxe-emu-session`'s lead), so that it sends no more.
pub(crate) const AIR_WAITS: u32 = 64;

/// The section's version.
pub(crate) const STATE_VERSION: u32 = 1;
/// The section's leaf: the characters under way.
pub(crate) const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("bluetooth-line", STATE_VERSION);

/// The chip as the board has it.
#[derive(ngfxe_emu_state::Visit, Clone, PartialEq, Eq, Debug)]
#[schema(prefix = "bt->")]
pub struct Bluetooth {
    /// The chip, a section of its own.
    #[skip(wiring)]
    pub chip: BlueCore2,
    /// What the board has: the chip and its lines.
    #[skip(wiring)]
    facts: BluetoothFacts,
    /// The character on its way to the chip ...
    #[state]
    to_chip: u8,
    /// ... and when it ends, 0 for none.
    #[state]
    to_chip_end: u64,
    /// The one on its way to the UART ...
    #[state]
    to_host: u8,
    /// ... and when it ends, 0 for none.
    #[state]
    to_host_end: u64,
}

/// The chip's step `now` lies in.
const fn step(now: Time) -> u64 {
    now.0 / crate::TIME_BASE.ticks_per_step()
}

impl Bluetooth {
    /// The board's chip, held in its reset.
    fn new(facts: BluetoothFacts) -> Bluetooth {
        Bluetooth {
            chip: BlueCore2::new(facts.config),
            facts,
            to_chip: 0,
            to_chip_end: 0,
            to_host: 0,
            to_host_end: 0,
        }
    }

    /// The same in a box, built out of the builder's frame.
    pub(crate) fn boxed(facts: BluetoothFacts) -> Box<Bluetooth> {
        Box::new(Bluetooth::new(facts))
    }

    /// The chip as [`Bluetooth::boxed`] has it, whatever it has done since.
    pub(crate) fn renew(&mut self) {
        *self = Bluetooth::new(self.facts);
    }

    /// The chip and its UART brought to `now`. Whether anything passed between them or a line moved.
    pub(crate) fn turn(
        &mut self,
        uart: &mut Uart,
        gpio: &Gpio,
        mpuio: &mut Mpuio,
        now: Time,
        fx: &mut Effects,
    ) -> bool {
        let high = |line: u8| gpio.driven(line.into()).unwrap_or(false);
        let at = step(now);
        let mut moved = false;
        self.chip.set_rts(uart.rts);
        self.chip
            .lines(high(self.facts.reset_gpio), high(self.facts.wake_gpio), at);
        self.chip.advance(at);
        if self.to_chip_end != 0 && self.to_chip_end <= now.0 {
            self.to_chip_end = 0;
            self.chip.give(self.to_chip, at);
            moved = true;
        }
        if self.to_chip_end == 0
            && let Some(LinkItem::Char { data, .. }) = uart.take_out()
        {
            self.to_chip = data as u8;
            self.to_chip_end = now.0 + u64::from(uart.char_ticks().max(1));
            moved = true;
        }
        if self.to_host_end != 0 && self.to_host_end <= now.0 {
            let end = Time(self.to_host_end);
            self.to_host_end = 0;
            uart.receive(u16::from(self.to_host), 0, end, fx);
            moved = true;
        }
        if self.to_host_end == 0
            && uart.runs()
            && let Some(b) = self.chip.take(at)
        {
            self.to_host = b;
            self.to_host_end = now.0 + u64::from(uart.char_ticks().max(1));
            moved = true;
        }
        if self.to_host_end == 0 && uart.rx_n == 0 && self.chip.waits_taken() {
            self.chip.taken(at);
            moved = true;
        }
        if uart.cts != self.chip.cts() {
            uart.drive_cts(self.chip.cts(), now, fx);
            moved = true;
        }
        let (pin, level) = (u32::from(self.facts.host_wake_mpuio), self.chip.host_wake());
        if (mpuio.input >> pin & 1 != 0) != level {
            mpuio.drive(pin, level, now, fx);
            moved = true;
        }
        moved
    }

    /// When the chip or a character under way has work next, `uart` its UART.
    pub(crate) fn next_due(&self, uart: &Uart) -> Time {
        let ticks = |step: u64| step.saturating_mul(crate::TIME_BASE.ticks_per_step());
        let end = |at: u64| if at == 0 { Time::NEVER.0 } else { at };
        let sends = match self.chip.sends_from() {
            Some(from) if self.to_host_end == 0 && uart.runs() => ticks(from),
            _ => Time::NEVER.0,
        };
        let first = [
            ticks(self.chip.due()),
            end(self.to_chip_end),
            end(self.to_host_end),
            sends,
        ];
        Time(first.into_iter().fold(Time::NEVER.0, u64::min))
    }

    /// The machine's own reset: the lines fall with the chip's, and nothing is under way.
    pub(crate) fn reset(&mut self) {
        self.chip.hold();
        (self.to_chip_end, self.to_host_end) = (0, 0);
    }
}
