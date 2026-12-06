// SPDX-License-Identifier: MPL-2.0

//! Revision 2's status registers as TI's examples name them (SPRU371F Figure 2-16) \[C:doc\]: each bit's name and
//! place, and the reserved bits a write cannot change. The suite holds these facts apart from the core: the vectors
//! are revision 2's, whatever layout the core uses for the Lead3's bits.

/// Revision 2's status bits: name, register (0–3 for `ST0_55`–`ST3_55`), bit.
pub const BITS: &[(&str, u8, u8)] = &[
    ("ACOV1", 0, 9),
    ("ACOV0", 0, 10),
    ("CARRY", 0, 11),
    ("TC2", 0, 12),
    ("TC1", 0, 13),
    ("ACOV3", 0, 14),
    ("ACOV2", 0, 15),
    ("C54CM", 1, 5),
    ("FRCT", 1, 6),
    ("C16", 1, 7),
    ("SXMD", 1, 8),
    ("SATD", 1, 9),
    ("M40", 1, 10),
    ("INTM", 1, 11),
    ("HM", 1, 12),
    ("XF", 1, 13),
    ("CPL", 1, 14),
    ("BRAF", 1, 15),
    ("AR0LC", 2, 0),
    ("AR1LC", 2, 1),
    ("AR2LC", 2, 2),
    ("AR3LC", 2, 3),
    ("AR4LC", 2, 4),
    ("AR5LC", 2, 5),
    ("AR6LC", 2, 6),
    ("AR7LC", 2, 7),
    ("CDPLC", 2, 8),
    ("RDM", 2, 10),
    ("EALLOW", 2, 11),
    ("DBGM", 2, 12),
    ("ARMS", 2, 15),
    ("SST", 3, 0),
    ("SMUL", 3, 1),
    ("CLKOFF", 3, 2),
    ("SATA", 3, 5),
    ("MPNMC", 3, 6),
    ("CBERR", 3, 7),
    ("HINT", 3, 12),
    ("CACLR", 3, 13),
    ("CAEN", 3, 14),
    ("CAFRZ", 3, 15),
];

/// The place of the bit named `name`.
#[must_use]
pub fn bit(name: &str) -> Option<(u8, u8)> {
    BITS.iter()
        .find(|b| b.0.eq_ignore_ascii_case(name))
        .map(|&(_, r, b)| (r, b))
}

/// The bits of each status register a write cannot change: `ST2_55` bits 14–13 (R-11b) and 9 (R-0), `ST3_55` bit 3
/// (R-0).
pub const READ_ONLY: [u16; 4] = [0, 0, 0x6200, 0x0008];

/// Their fixed values: `ST2_55` bits 14–13 read 1.
pub const FIXED: [u16; 4] = [0, 0, 0x6000, 0];

/// The flags an instruction may set or clear without its table listing them.
pub const FLAGS: [&str; 7] = ["ACOV0", "ACOV1", "ACOV2", "ACOV3", "CARRY", "TC1", "TC2"];
