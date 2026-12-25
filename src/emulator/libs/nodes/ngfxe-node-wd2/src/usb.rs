// SPDX-License-Identifier: MPL-2.0

//! The USB device controller on the flash bus ([`Isp1182`]), where the board fits one, and what its connector leads to: a
//! cable's far end, the port of a PC ([`Port`]).
//!
//! | Pin of the controller | What the node does |
//! |---|---|
//! | A0, D0 to D7 | the chip select's row (`crate::map`): address line 16 is A0, so the command port lies at `0x20000` and the data port at 0 \[C:fw: `eusbcc.dll` writes its commands at `0x5A320000` and its data at `0x5A300000`\] |
//! | `RESET_N`, `WAKEUP` | inputs, at the levels the software drives their GenIO pins to; a pin it does not drive leaves the chip in reset and does not wake it |
//! | `INT_N`, `SUSPEND`, `VBUSDET_N` | outputs, driven on their GenIO pins after every access to the chip and every step of its own: a change raises the GenIO interrupt line routed to the pin |
//! | VBUS | the cable, a plug of the board's keys (`crate::plugs`) |
//!
//! The port is the node's host port [`USB_PORT`], whose bytes are the frames of `ngfxe_usb::cable`: what the PC asks of
//! the bus is an input of the run, as a serial line's bytes are, and each transaction happens at a step of the phone's.

use ngfxe_desc::Fact;
use ngfxe_desc::soc::wd2::{Wd2Bank, Wd2Pin};
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_emu_core::{Access, Effects};
use ngfxe_ip_upp::pup::{LINE_PINS, Pup};
use ngfxe_part_usb::isp1182::Isp1182;
use ngfxe_part_usb::port::Port;

use crate::Wd2Node;
use crate::fabric::Fab;

/// The USB connector's host port, port 1 on a board with a controller: a PC at the far end of the cable.
pub const USB_PORT: &str = "usb";

/// The address line that is the controller's A0.
const A0: u32 = 1 << 17;

/// The controller's pins on PUP's GenIO: wiring.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Pins {
    /// `INT_N`'s.
    interrupt: u32,
    /// `RESET_N`'s.
    reset: u32,
    /// `SUSPEND`'s.
    suspend: u32,
    /// `WAKEUP`'s.
    wakeup: u32,
    /// `VBUSDET_N`'s.
    vbus: u32,
}

impl Pins {
    /// The pins a board's point names, each on the bank with interrupt lines.
    pub(crate) fn of([interrupt, reset, suspend, wakeup, vbus]: [&Fact<Wd2Pin>; 5]) -> Result<Pins, NodeRefusal> {
        let pin = |f: &Fact<Wd2Pin>, what: &'static str| {
            let p = f
                .require(what)
                .map_err(|m| NodeRefusal(alloc::string::ToString::to_string(&m)))?;
            if p.bank != Wd2Bank::Genio || u32::from(p.line) >= LINE_PINS {
                return Err(NodeRefusal(alloc::format!("{what} is on no GenIO pin")));
            }
            Ok(u32::from(p.line))
        };
        Ok(Pins {
            interrupt: pin(interrupt, "the USB controller's interrupt")?,
            reset: pin(reset, "the USB controller's reset")?,
            suspend: pin(suspend, "the USB controller's suspend output")?,
            wakeup: pin(wakeup, "the USB controller's wake-up input")?,
            vbus: pin(vbus, "the USB controller's cable detection")?,
        })
    }
}

/// The controller on its bus and its pins, and the port its cable ends at.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Usb {
    /// Its pins.
    pins: Pins,
    /// The controller.
    pub(crate) chip: Isp1182,
    /// The PC's port.
    pub(crate) port: Port,
}

impl Usb {
    /// The controller at power-on, no cable in it.
    pub(crate) fn new(pins: Pins) -> Usb {
        let hz = crate::TIME_BASE.step_hz();
        Usb {
            pins,
            chip: Isp1182::new(hz),
            port: Port::new(hz),
        }
    }

    /// Its inputs as `pup` leaves their pins.
    pub(crate) fn follow(&mut self, pup: &mut Pup, fx: &mut Effects) {
        self.chip.set_reset_n(pup.driven(self.pins.reset) == Some(true));
        self.chip.set_wakeup(pup.driven(self.pins.wakeup) == Some(true));
        self.lines(pup, fx);
    }

    /// Its outputs on their pins.
    fn lines(&self, pup: &mut Pup, fx: &mut Effects) {
        pup.drive(self.pins.interrupt, self.chip.int_n(), fx);
        pup.drive(self.pins.suspend, self.chip.suspended(), fx);
        pup.drive(self.pins.vbus, self.chip.vbus_n(), fx);
    }

    /// The outputs' levels as the machine starts, which raise nothing.
    pub(crate) fn rest(&self, pup: &mut Pup) {
        pup.set_input(self.pins.interrupt, true, self.chip.int_n());
        pup.set_input(self.pins.suspend, true, self.chip.suspended());
        pup.set_input(self.pins.vbus, true, self.chip.vbus_n());
    }

    /// The access `a`: writes `value`, or reads. The value read, 0 for a write.
    pub(crate) fn access(&mut self, a: &Access, value: Option<u32>, pup: &mut Pup, fx: &mut Effects) -> u32 {
        let a0 = a.off & A0 != 0;
        let read = match value {
            Some(v) => {
                self.chip.write(a0, v as u8, ngfxe_ip_upp::clock::ticks(a.time));
                0
            }
            None => u32::from(self.chip.read(a0)),
        };
        self.lines(pup, fx);
        read
    }

    /// What a read at `off` would give, with nothing moved.
    pub(crate) fn peek(&self, off: u32) -> u32 {
        u32::from(self.chip.peek(off & A0 != 0))
    }

    /// The cable put in or taken out at `now`.
    pub(crate) fn cable(&mut self, plugged: bool, now: u64, pup: &mut Pup, fx: &mut Effects) {
        self.chip.set_cable(plugged, now);
        self.lines(pup, fx);
    }

    /// The tick of the next change of the controller or the bus.
    pub(crate) fn due(&self) -> u64 {
        self.chip.due().min(self.port.due(&self.chip))
    }
}

impl Fab {
    /// The controller and the bus taken to `now`, its lines with them.
    pub(crate) fn usb_tick(&mut self, now: u64) {
        let d = &mut *self.d;
        let Some(u) = d.usb.as_deref_mut() else {
            return;
        };
        u.chip.advance(now);
        u.port.advance(now, &mut u.chip);
        u.lines(&mut d.pup, &mut self.cx.fx);
        self.drain();
    }
}

impl Wd2Node {
    /// The USB controller and the port its cable ends at, where the board has them.
    #[must_use]
    pub fn usb(&self) -> Option<(&Isp1182, &Port)> {
        self.fab().d.usb.as_deref().map(|u| (&u.chip, &u.port))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_emu_core::FaultPolicy;
    use ngfxe_ip_upp::pup::{ESR, PISR1, PISR2};

    const fn genio(line: u8) -> Fact<Wd2Pin> {
        Fact::c(
            Wd2Pin {
                bank: Wd2Bank::Genio,
                line,
            },
            "ngfxe:a test's board",
        )
    }

    /// The first board's pins.
    fn pins() -> Pins {
        Pins::of([&genio(16), &genio(27), &genio(13), &genio(28), &genio(2)]).expect("its pins")
    }

    /// The cable's own line falls once the controller sees the voltage, and rises as it is taken out: an edge each on
    /// the interrupt line the software routes to the pin.
    #[test]
    fn a_cable_moves_its_line_both_ways() {
        let mut pup = Pup::new();
        pup.wire_lines(crate::wiring::GENIO_LINES);
        let mut fx = Effects::new(FaultPolicy::Zero);
        let mut u = Usb::new(pins());
        u.rest(&mut pup);
        assert_eq!((pup.level(16), pup.level(13), pup.level(2)), (true, false, true));
        // the routes and modes the driver writes: line 2 on GenIO 16, falling; line 6 on GenIO 2, both edges
        pup.reg[(ESR >> 1) as usize] = 0x0201;
        pup.reg[(PISR1 >> 1) as usize] = 0x0800;
        pup.reg[(PISR2 >> 1) as usize] = 0x0C00;
        u.cable(true, 0, &mut pup, &mut fx);
        assert!(pup.level(2), "not seen yet");
        let seen = u.due();
        u.chip.advance(seen);
        u.lines(&mut pup, &mut fx);
        assert!(!pup.level(2));
        u.cable(false, seen + 1, &mut pup, &mut fx);
        assert!(pup.level(2));
    }

    /// A pin on another bank, or an unknown one, is refused in words.
    #[test]
    fn a_pin_without_an_interrupt_line_is_refused() {
        let gpio = Fact::c(
            Wd2Pin {
                bank: Wd2Bank::Gpio,
                line: 3,
            },
            "ngfxe:a test's board",
        );
        let ok = genio(2);
        assert!(Pins::of([&gpio, &ok, &ok, &ok, &ok]).is_err());
        let unknown = Fact::Unknown("a test's board");
        assert!(Pins::of([&ok, &ok, &ok, &unknown, &ok]).is_err());
    }
}
