// SPDX-License-Identifier: MPL-2.0

//! The board's connector on the chip's USB function controller ([`W2fc`]): the supply of the chip's USB pins, and what
//! the cable leads to, the port of a PC ([`Port`]).
//!
//! | What the controller meets | What the node does |
//! |---|---|
//! | the pins' supply | a regulator makes it of the cable's voltage while its enable input, a GPIO line, is high (`ngfxe_desc`'s `Omap1Point::UsbSupply`). Without it the pull-up reaches no D+ |
//! | whether a cable is there | `FUNC_MUX_CTRL_0`'s `VBUS_CTRL` with its `VBUS_MODE` set; with that clear the pins' supply where `MOD_CONF_CTRL_0`'s bit 17 says so, else GPIO 0 \[C:doc: SPRU677 §11.5\]. Both phones' software asks the supply \[C:run\] |
//! | the pull-up | `SYSCON1`'s bit turns it on itself \[C:doc: SPRU677 §10.4\] |
//! | its interrupts | two levels of the level 2 handler ([`l2::USB_GENERAL`], [`l2::USB_PACKETS`]); the start of the frame's has no model |
//! | its DMA requests | nothing answers them: both phones' drivers move the bytes themselves \[C:fw\] |
//!
//! GPIO 0 counts whatever its pin's function is, and the block works whatever clocks the software gives it \[S\].
//!
//! The port is the node's host port [`crate::USB_PORT`], whose bytes are the frames of `ngfxe_usb::cable`: what the PC
//! asks of the bus is an input of the run, as a serial line's bytes are, and each transaction happens at a step of the
//! phone's.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;

use ngfxe_emu_core::Time;
use ngfxe_ip_omap::omap1::latches::{COMP_MODE_CTRL_0, FUNC_MUX_CTRL_0, MOD_CONF_CTRL_0, NATIVE};
use ngfxe_ip_omap::w2fc::W2fc;
use ngfxe_part_usb::port::Port;

use crate::Omap1Node;
use crate::devs::Devs;
use crate::map::CONFIG;
use crate::wiring::l2;

/// `FUNC_MUX_CTRL_0`'s `VBUS_MODE`: the software says whether a cable is there ...
const VBUS_MODE: u32 = 1 << 18;
/// ... by its `VBUS_CTRL`.
const VBUS_CTRL: u32 = 1 << 19;
/// `MOD_CONF_CTRL_0`'s `USB_W2FC_VBUS_MODE`: the pins' supply says so, not GPIO 0.
const BY_SUPPLY: u32 = 1 << 17;

/// The connector: the supply's enable line, and the PC's end of the cable.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Socket {
    /// The GPIO line on the supply's enable input: wiring.
    enable: u32,
    /// The PC's port.
    pub port: Port,
}

impl Socket {
    /// The connector with nothing in it, its supply's enable input on GPIO line `enable`; in a box, built out of the
    /// builder's frame.
    pub(crate) fn boxed(enable: u8) -> Box<Socket> {
        Box::new(Socket {
            enable: u32::from(enable),
            port: Port::new(crate::TIME_BASE.step_hz()),
        })
    }

    /// The connector as [`Socket::boxed`] has it, whatever has passed since.
    pub(crate) fn renew(&mut self) {
        self.port = Port::new(crate::TIME_BASE.step_hz());
    }

    /// When the bus next does something, `chip` the controller on it.
    pub(crate) fn next_due(&self, chip: &W2fc) -> Time {
        Time(self.port.due(chip).saturating_mul(crate::TIME_BASE.ticks_per_step()))
    }
}

/// The controller at its reset, in a box, built out of [`Devs::new`]'s frame. Its pull-up reaches nothing until the
/// pins have their supply.
pub(crate) fn controller() -> Box<W2fc> {
    let mut chip = Box::new(W2fc::new());
    chip.set_line(false);
    chip
}

impl Devs {
    /// Whether the chip's USB pins have their supply: a cable is in and the regulator is on.
    fn usb_supplied(&self) -> bool {
        self.usb.cable
            && self
                .socket
                .as_deref()
                .is_some_and(|s| self.gpio.driven(s.enable) == Some(true))
    }

    /// Whether the controller is told of a cable, the pins `supplied` or not.
    fn usb_attached(&self, supplied: bool) -> bool {
        let config = &self.kept[CONFIG];
        let mux = config.get(FUNC_MUX_CTRL_0);
        if mux & VBUS_MODE != 0 {
            mux & VBUS_CTRL != 0
        } else if config.get(COMP_MODE_CTRL_0) == NATIVE && config.get(MOD_CONF_CTRL_0) & BY_SUPPLY != 0 {
            supplied
        } else {
            self.gpio.input & 1 != 0
        }
    }

    /// The controller's inputs as the chip and the board leave them, the bus brought to `now`, the controller's lines.
    pub(crate) fn usb_turn(&mut self, now: Time) {
        let supplied = self.usb_supplied();
        let attached = self.usb_attached(supplied);
        self.usb.set_line(supplied);
        self.usb.set_attached(attached);
        if let Some(s) = self.socket.as_deref_mut() {
            let step = now.0 / crate::TIME_BASE.ticks_per_step();
            if s.port.due(&*self.usb) <= step {
                s.port.advance(step, &mut *self.usb);
            }
        }
        let lines = [
            (l2::USB_GENERAL, self.usb.general_irq()),
            (l2::USB_PACKETS, self.usb.packets_irq()),
        ];
        for (n, high) in lines {
            self.level2.drive(u32::from(n), high);
        }
        self.nets().cascade();
    }
}

impl Omap1Node {
    /// The USB function controller and the PC's port, where the board has a connector for them.
    #[must_use]
    pub fn usb(&self) -> Option<(&W2fc, &Port)> {
        let d = &self.fab().d;
        d.socket.as_deref().map(|s| (&*d.usb, &s.port))
    }
}

/// The report's line, once a packet passed.
pub(crate) fn line(d: &Devs) -> Option<String> {
    let (c, port) = (&*d.usb, &d.socket.as_deref()?.port);
    (port.n_transactions + c.n_unmodelled != 0).then(|| {
        format!(
            "usb       {} transaction(s); {} packet(s) taken, {} sent; {} use(s) of what has no model, {} frame(s) of the \
             PC's refused",
            port.n_transactions, c.n_in, c.n_out, c.n_unmodelled, port.n_refused
        )
    })
}
