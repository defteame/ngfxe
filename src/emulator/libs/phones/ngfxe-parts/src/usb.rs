// SPDX-License-Identifier: MPL-2.0

//! USB parts (L6): the transceivers, line drivers between a die's USB device block and the connector's data lines, and
//! the device controllers with a transceiver of their own.

use ngfxe_desc::{Fact, ModelKey, UsbControllerPart, UsbTransceiverPart};

/// The "NUT" CP2137, the TIKU EDGE boards' USB transceiver (N100), full speed; FBUS on the system connector runs
/// through it too.
pub static CP2137_4370961: UsbTransceiverPart = UsbTransceiverPart {
    name: "NUT CP2137",
    nokia_code: Fact::c(4_370_961, "survey:tiku-wd2: W2FC + NUT CP2137 (N100) 4370961"),
    model: Fact::Unknown("its control lines are the board's pins: no model of its own is designed yet"),
};

/// The "KAEDE" ISP1182, the first WD2 product's USB device controller (D440), full speed: a command port and a data port
/// of eight bits.
pub static ISP1182_4342163: UsbControllerPart = UsbControllerPart {
    name: "KAEDE V1.0 ISP1182",
    nokia_code: Fact::c(
        4_342_163,
        concat!(
            wd2_manual!("02", "partslist p. 19 (D440 'KAEDE V1.0 ISP1182 HVQFN32'); "),
            wd2_manual!("07", "sysmod p. 14 ('a newly developed USB interface device, Kaede')"),
        ),
    ),
    model: Fact::d(
        ModelKey("isp1182"),
        wd2_builds!(
            "(eusbcc.dll of 4.0421.4 sends the commands of the ISP1183's data sheet, the same bytes in the same order: \
             its register access at 0x503F57DC and 0x503F58A8, its buffers' at 0x503F5974 and 0x503F5CEC) [C:fw]"
        ),
    ),
};
