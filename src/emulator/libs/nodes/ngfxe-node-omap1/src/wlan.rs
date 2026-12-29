// SPDX-License-Identifier: MPL-2.0

//! The board's wireless network controller ([`Wlan`]): the chip on the external bus, its supply and its reset on two
//! GPIO lines, its interrupt output on an MPUIO line. A line the chip doesn't drive leaves the controller without its
//! supply, or in its reset, by the pulls a board has there \[S\].

use ngfxe_emu_core::{Effects, Time};
use ngfxe_ip_omap::omap1::gpio::Gpio;
use ngfxe_ip_omap::omap1::mpuio::Mpuio;
use ngfxe_part_wireless::Tnetw;

use crate::board::WlanFacts;

/// The controller as the board has it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Wlan {
    /// The controller.
    pub chip: Tnetw,
    /// Its lines.
    lines: WlanFacts,
}

impl Wlan {
    /// The controller on `lines`, without its supply.
    pub(crate) fn new(lines: WlanFacts) -> Wlan {
        Wlan {
            chip: Tnetw::new(crate::TIME_BASE.master_hz() / 1_000_000),
            lines,
        }
    }

    /// The controller's pins as the GPIO drives them, and its interrupt output at the MPUIO. Whether one moved.
    pub(crate) fn turn(&mut self, gpio: &Gpio, mpuio: &mut Mpuio, now: Time, fx: &mut Effects) -> bool {
        let high = |line: u8| gpio.driven(line.into()).unwrap_or(false);
        let moved = self
            .chip
            .pins(high(self.lines.power_gpio), high(self.lines.reset_gpio), now);
        let (pin, level) = (u32::from(self.lines.irq_mpuio), !self.chip.asks());
        let turned = (mpuio.input >> pin & 1 != 0) != level;
        if turned {
            mpuio.drive(pin, level, now, fx);
        }
        moved || turned
    }
}
