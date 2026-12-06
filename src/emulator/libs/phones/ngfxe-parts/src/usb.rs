// SPDX-License-Identifier: MPL-2.0

//! USB transceivers (L6): the line drivers between a die's USB device block and the connector's data lines.

use ngfxe_desc::{Fact, UsbTransceiverPart};

/// The "NUT" CP2137, the TIKU EDGE boards' USB transceiver (N100), full speed; FBUS on the system connector runs
/// through it too.
pub static CP2137_4370961: UsbTransceiverPart = UsbTransceiverPart {
    name: "NUT CP2137",
    nokia_code: Fact::c(4_370_961, "survey:tiku-wd2: W2FC + NUT CP2137 (N100) 4370961"),
    model: Fact::Unknown("its control lines are the board's pins: no model of its own is designed yet"),
};
