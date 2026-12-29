// SPDX-License-Identifier: MPL-2.0

//! Attachment point roles ([`Role`]). Each SoC line's module gives its points' roles (`UppPoint::role` …) and
//! [`Attach::role`](crate::part::Attach::role) dispatches.

use crate::fact::Fact;
use crate::part::{LcdView, PenPace};

/// What an attachment point does on its node.
///
/// One per point: a package with several dies has a role at each point (a NOR + RAM combo at `Flash` and `Ram`). What
/// is fitted there is the part's ([`Part::fit`](crate::part::Part::fit)).
#[derive(Clone, Copy, Debug)]
pub enum Role {
    /// A flash interface: a NOR die the CPU decodes in place, or a NAND-class device on a flash chip select (a
    /// DiskOnChip on EMIFS). The point holds the chip select (OMAP1's `Emifs { cs }`, TIKU's `Nand { cs }`).
    Flash,
    /// The external RAM interface.
    Ram,
    /// A display's link or controller. A node's displays are its `Display` roles in part order, the main one first.
    Display {
        /// The controller cells the glass shows; `None` where the point does not record them.
        view: Option<Fact<LcdView>>,
    },
    /// The camera port: a camera accelerator.
    CameraHost,
    /// The camera module behind the camera accelerator.
    CameraSensor,
    /// An IrDA transceiver's lines.
    Ir,
    /// An FM receiver's bus.
    Fm,
    /// The RF control bus to the RF die.
    RfBus,
    /// A NAND interface: raw NAND, a OneNAND.
    Nand,
    /// A memory card's socket.
    Card,
    /// A memory card's power and signal interface. The removable card has its own slot.
    MmcInterface,
    /// A serial EEPROM's bus.
    Eeprom,
    /// A codec's link: the audio's PCM and, on DCT-3, the radio's converters' data.
    Codec,
    /// A sensor's converter on a control bus the MCU reads (the 5140's compass on CBUS device 7).
    Sensor,
    /// A Bluetooth chip's UART, PCM, wake and reset lines.
    Bluetooth,
    /// A wireless network controller's bus, supply, reset and interrupt.
    Wlan,
    /// A USB device block's transceiver or the supply of its pins, or a USB device controller.
    UsbDevice,
    /// A CBUS target beside the power chip other than a sensor (a current gauge).
    CbusSlave,
    /// A loudspeaker amplifier's lines.
    Amplifier,
    /// A keyboard controller's bus, interrupt and reset lines.
    KeyController,
    /// A touch screen's controller.
    Touch {
        /// How the phone's software reads it, which a touch has to keep to.
        pace: Fact<PenPace>,
    },
    /// The line of a switch at a door or a lid.
    Switch,
    /// A line a resistor holds.
    Pull,
}
