// SPDX-License-Identifier: MPL-2.0

//! Memory packages (L6): a NOR die and a RAM die behind one Nokia code. Each `desc` quotes its parts list or service
//! bulletin verbatim.

use ngfxe_desc::{Fact, MemPackage};

use crate::nor::{NOR_COMBO_4341445, NOR_K5N28168TA, NOR_K5U28818TM};
use crate::ram::{SRAM_8MBIT, UTRAM_16MBIT};

/// Combo 4341501, the "M-die": 128 Mbit NOR + 8 Mbit SRAM, TBGA48 (the schematic's symbol is annotated FLASHM 8Mx16 /
/// SRAM 512kx16).
pub static COMBO_4341501: MemPackage = MemPackage {
    nokia_code: Fact::c(4_341_501, "survey:boards (SB-017)"),
    desc: Fact::c("COMBO 128M NOR + 8M SRAM TBGA48", "survey:boards (SB-017's words)"),
    vendor_die: Fact::c("K5U28818TM-TG90", "survey:boards (D450: the schematic's symbol text)"),
    nor: Some(&NOR_K5U28818TM),
    ram: Some(&SRAM_8MBIT),
};

/// Combo 4347029, the "A-die": 128 Mbit NOR + 16 Mbit UtRAM, FBGA44. Bulletin SB-017 calls it "interchangeable with
/// M-die COMBO (4341501)".
pub static COMBO_4347029: MemPackage = MemPackage {
    nokia_code: Fact::c(4_347_029, "survey:boards (SB-017)"),
    desc: Fact::c("COMBO 128M NOR + 16M UTRAM FBGA44", "survey:boards (SB-017's words)"),
    vendor_die: Fact::c(
        "K5N28168TA-FE90",
        "survey:boards (read off the package, date code SEC 407)",
    ),
    nor: Some(&NOR_K5N28168TA),
    ram: Some(&UTRAM_16MBIT),
};

/// Combo 4341445: 128 Mbit NOR + 8 Mbit SRAM (8Mx16/512Kx16). No source read names its vendor part. A sibling
/// product's bulletin calls it interchangeable with 4341501, which its own parts list overprints as an alternate.
pub static COMBO_4341445: MemPackage = MemPackage {
    nokia_code: Fact::c(4_341_445, "survey:boards (the L3/L4 parts list)"),
    desc: Fact::c("COMBO NMP DCT4 128M NOR + 8M SRAM", "survey:boards (the parts list)"),
    vendor_die: Fact::Unknown("no vendor part number in any source read for this combo (survey:boards)"),
    nor: Some(&NOR_COMBO_4341445),
    ram: Some(&SRAM_8MBIT),
};

/// Combo 4347043: a 128 Mbit multiplexed burst NOR and a 16 Mbit multiplexed UtRAM in one FBGA44 package, the kind
/// [`COMBO_4347029`] is under another code. The NOR die inside is not read; it is [`COMBO_4347029`]'s A-die,
/// borrowed \[S\]: the 3220's flash driver lists that die's JEDEC pair (`00EC:22F8`) among its seven, and the builds
/// program the A-die (387 programs in the first 0.35 s \[C:run\]). A real unit's JEDEC read, or a parts list naming the
/// die, would settle it.
pub static COMBO_4347043: MemPackage = MemPackage {
    nokia_code: Fact::c(
        4_347_043,
        "survey:dossiers (the catalog's memory.nand_combo cells: D3000, the parts list p.15)",
    ),
    desc: Fact::c(
        "COMBO 128M NOR + 16M UTRAM FBGA44 8Mx16",
        "survey:dossiers (the parts list's words)",
    ),
    vendor_die: Fact::Unknown("no source read names the vendor part inside 4347043 (survey:dossiers)"),
    nor: Some(&NOR_K5N28168TA),
    ram: Some(&UTRAM_16MBIT),
};
