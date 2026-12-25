// SPDX-License-Identifier: MPL-2.0

//! The infrared port, where the board fits a transceiver: slow infrared through ACCIF's ring, a byte a word, which the
//! kernel's driver serves from the CTSI's FIQ sources without the DMA (`ngfxe_ip_upp::accif::Accif::serve_ir`)
//! \[C:fw: the NHL-10's `euart1.pdd`, 5.53.0\], and the transceiver's three lines on the PDA GPIO: Rxd, Txd and the
//! shutdown, SD.
//!
//! The variant's board code beside that driver powers the transceiver \[C:fw: code `0x503E4D44` to `0x503E53E4`\]: SD
//! low is on and high is off, and its slow mode is taken by raising SD, holding Txd low and lowering SD, as the
//! TFDU5102's data sheet sets it. At its start it asks for a transceiver with a serial interface, clocked by SD; the
//! fitted one has none, so nothing answers on Rxd and the code goes on by the lines alone \[C:hw: the data sheet\].
//!
//! The model is the transceiver's power from its SD line ([`Devs::infrared_power`]): on while the chip drives the line
//! low, off while it drives it high or not at all. The light's path is ACCIF's, its far end the node's second host port
//! ([`crate::IR_PORT`]).

use ngfxe_desc::soc::tiku::PinUse;
use ngfxe_desc::soc::wd2::{Wd2Bank, Wd2Point};
use ngfxe_desc::{Attach, Fact, Fitment, IrPart, PartRef, ResolvedNode};
use ngfxe_emu_core::build::NodeRefusal;

use crate::devs::Devs;

/// The transceiver on the node: wiring, not state (ACCIF saves whether it is powered).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) struct Infrared {
    /// The GPIO line its shutdown is on.
    pub sd: u32,
}

/// The transceiver the board fits and its shutdown's line, if it fits one.
///
/// # Errors
///
/// [`NodeRefusal`]: two transceivers, a part on its pins that is none, or a shutdown the descriptors do not know or
/// have on another bank.
pub(crate) fn fitted(n: &ResolvedNode) -> Result<Option<(&'static IrPart, Infrared)>, NodeRefusal> {
    let err = |what: &str| NodeRefusal(what.into());
    let mut found = None;
    for part in n.node.parts.iter().copied() {
        for a in part.attach {
            let Attach::Wd2(Wd2Point::Pins {
                carries: PinUse::Ir,
                pins,
            }) = a
            else {
                continue;
            };
            if matches!(part.fit, Fitment::NotFitted) {
                continue;
            }
            let Some(PartRef::Ir(ir)) = part.fit.default_part() else {
                return Err(err("the part on the infrared pins is not an IrDA transceiver"));
            };
            let pins: &Fact<_> = pins;
            let pins = pins
                .require("the IrDA transceiver's pins")
                .map_err(|m| NodeRefusal(alloc::string::ToString::to_string(&m)))?;
            let sd = match pins.get(2) {
                Some(p) if p.bank == Wd2Bank::Gpio => u32::from(p.line),
                _ => return Err(err("the IrDA transceiver's shutdown is not on a GPIO line")),
            };
            if found.replace((ir, Infrared { sd })).is_some() {
                return Err(err("two IrDA transceivers, and the WD2 node models one"));
            }
        }
    }
    Ok(found)
}

impl Devs {
    /// The transceiver's power as its shutdown line stands: at the build, at the chip's reset and after every write to
    /// the GPIO bank.
    pub(crate) fn infrared_power(&mut self) {
        if let Some(ir) = self.ir {
            self.accif.ir_power(self.gpio.driven(ir.sd) == Some(false));
        }
    }
}
