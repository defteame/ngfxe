// SPDX-License-Identifier: MPL-2.0

//! IrDA transceivers (L6). The IR controller is inside the UPP (ACCIF) or an application engine's UART; the transceiver
//! is the optical front end, powered down through its SD input.

use ngfxe_desc::{Fact, IrPart};

/// ROHM RPM960-H7E3A, Nokia code 4860121 ("IRDA RPM960-H7 1.152MB/S >2.4V 8PIN"; the schematic's symbol reads
/// RPM960-H7E3A). Its pin 5 is PWDWN/SD.
pub static RPM960_H7E3A: IrPart = IrPart {
    name: "RPM960-H7E3A",
    nokia_code: Fact::c(4_860_121, "survey:boards (N350)"),
};

/// ROHM RPM960-H14E3A, Nokia code 4865403 ("IRDA 1.15MBPS 2.2MM"), on the 9500's application engine.
pub static RPM960_H14E3A: IrPart = IrPart {
    name: "RPM960-H14E3A",
    nokia_code: Fact::c(
        4_865_403,
        "doc:ra2 (the parts list: N4490, RPM960-H14E3A, Nokia 4865403)",
    ),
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

/// Vishay's CIM-50M5 infrared transceiver (N350), Nokia code 4860181, to 1.152 Mbit/s. Read in a level 3/4 parts list:
/// the product catalog's folder dct4/7250i-nhl4jx, parts.irda (Z/02-nhl4jx-parts p.10).
pub static CIM_50M5: IrPart = IrPart {
    name: "CIM-50M5",
    nokia_code: Fact::c(4_860_181, "reading:dct4 (parts.irda: CIM-50M5, N350, 4860181)"),
};

/// Vishay's CIM-51M5-T infrared transceiver (N2600), 9.6 kbit/s to 1.152 Mbit/s, its SD input active high. The same
/// board's parts list names ROHM's RPM960F-H7 at that position; nothing on the bus tells the two apart.
pub static CIM_51M5_T: IrPart = IrPart {
    name: "CIM-51M5-T",
    nokia_code: Fact::Unknown("the parts list and the schematic that name it print no code"),
};

/// An IrDA transceiver named for what the firmware drives, its parts list not read: its shutdown on GENIO10, active
/// high. RH-20's `irda_hal` drives GENIO10 the same way (RM-37 03.10 `0x013A5ED8` = 0, `0x013A5F20` = 1).
pub static SD_ON_GENIO10: IrPart = IrPart {
    name: "IrDA transceiver (SD on GENIO10)",
    nokia_code: Fact::Unknown("its parts list is not read here (survey:boards)"),
};
