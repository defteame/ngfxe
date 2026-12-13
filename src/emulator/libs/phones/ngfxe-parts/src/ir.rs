// SPDX-License-Identifier: MPL-2.0

//! IrDA transceivers (L6). The IR controller is inside the UPP (ACCIF); the transceiver is the optical front end,
//! powered down through its SD input.

use ngfxe_desc::{Fact, IrPart};

/// ROHM RPM960-H7E3A, Nokia code 4860121 ("IRDA RPM960-H7 1.152MB/S >2.4V 8PIN"; the schematic's symbol reads
/// RPM960-H7E3A). Its pin 5 is PWDWN/SD.
pub static RPM960_H7E3A: IrPart = IrPart {
    name: "RPM960-H7E3A",
    nokia_code: Fact::c(4_860_121, "survey:boards (N350)"),
};

/// Vishay's TFDU5102 infrared transceiver.
pub static TFDU5102: IrPart = IrPart {
    name: "TFDU5102",
    nokia_code: Fact::c(4_860_101, "doc:LA5 parts list issue 13.2, p.26"),
};

/// Vishay's CIM-50M5A, the TIKU EDGE boards' IrDA transceiver (N350): 1.8 V logic, to 115.2 kbit/s and 1.152 Mbit/s.
pub static CIM_50M5A: IrPart = IrPart {
    name: "CIM-50M5A",
    nokia_code: Fact::c(4_860_183, "survey:tiku-wd2: CIM-50M5A (N350) 4860183"),
};
