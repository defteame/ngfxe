// SPDX-License-Identifier: MPL-2.0

//! RAM dies (L6). The kind is descriptive: every kind answers as plain storage, since no firmware can tell them apart
//! (the `0x03000000` probe is a presence test; a UtRAM's self-refresh is invisible above a cycle-accurate model).

use ngfxe_desc::{Fact, MemPackage, RamDie, RamKind};

/// An 8 Mbit (512K × 16) asynchronous SRAM die, as the parts lists of combos 4341501 and 4341445 name it ("128M NOR +
/// 8M SRAM"). One literal for both: both lists give the same size and kind.
pub static SRAM_8MBIT: RamDie = RamDie {
    title: "8 Mbit SRAM die (512K x 16)",
    bytes: Fact::c(0x0010_0000, "survey:boards (\"SRAM 512kx16\"); the parts lists"),
    kind: Fact::c(RamKind::Sram, "survey:boards (the parts lists' \"8M SRAM\")"),
};

/// A 4 Mbit (256K × 16) SRAM die, as combo 4341531's parts list and bulletin name it ("COMBO 64M NOR + 4M SRAM").
pub static SRAM_4MBIT: RamDie = RamDie {
    title: "4 Mbit SRAM die (256K x 16)",
    bytes: Fact::c(
        0x0008_0000,
        "survey:boards (\"4 Mbit muxed SRAM\": the baseband chapter p.9; the parts list's \"64M NOR + 4M SRAM, 4Mx16 / \
         256kx16\")",
    ),
    kind: Fact::c(RamKind::Sram, "survey:boards (the parts list's \"4M SRAM\")"),
};

/// A 16 Mbit Samsung UtRAM die (a pseudo-SRAM), as bulletin SB-017 names it ("128M NOR + 16M UTRAM").
pub static UTRAM_16MBIT: RamDie = RamDie {
    title: "16 Mbit UtRAM die",
    bytes: Fact::c(0x0020_0000, "survey:boards (SB-017)"),
    kind: Fact::c(RamKind::UtRam, "survey:boards (SB-017: \"16M UTRAM\")"),
};

/// The 64 Mbit SDRAM die of [`SDRAM_4347039`].
pub static SDRAM_64M: RamDie = RamDie {
    title: "64 Mbit SDRAM die (4M x 16)",
    bytes: Fact::c(0x0080_0000, crate::tiku::ROW),
    kind: Fact::c(RamKind::Sdram, crate::tiku::ROW),
};

/// SDRAM package 4347039.
pub static SDRAM_4347039: MemPackage = MemPackage {
    nokia_code: Fact::c(4_347_039, crate::tiku::ROW),
    desc: Fact::c("SDRAM 4MX16 1.8V/1.8V WBGA60", crate::tiku::ROW),
    vendor_die: Fact::Unknown("the parts list names no vendor part"),
    nor: None,
    ram: Some(&SDRAM_64M),
};

/// The 128 Mbit SDRAM die of [`SDRAM_4347179`]: 16 bits wide, 14 address lines, at 123.5 MHz.
pub static SDRAM_128M_8MX16: RamDie = RamDie {
    title: "128 Mbit SDRAM die (8M x 16)",
    bytes: Fact::c(
        0x0100_0000,
        wd2_manual!("02", "partslist p. 19: D461 'SDRAM 8X16 1.8V/1.8V WFBGA60', 128 Mbit"),
    ),
    kind: Fact::c(
        RamKind::Sdram,
        wd2_manual!("07", "sysmod p. 7-8: SDRAM, 16-bit data, 14-bit address, 123.5 MHz"),
    ),
};

/// SDRAM package 4347179, the first UPP_WD2 v3.2E board's D461.
pub static SDRAM_4347179: MemPackage = MemPackage {
    nokia_code: Fact::c(4_347_179, wd2_manual!("02", "partslist p. 19 (D461)")),
    desc: Fact::c(
        "SDRAM 8X16 1.8V/1.8V WFBGA60",
        wd2_manual!("02", "partslist p. 19 (D461)"),
    ),
    vendor_die: Fact::c(
        "K4M28163PF-VG75",
        wd2_schematics!("sheet A-5: D461 printed Samsung K4M28163PF-VG75, 'SDRAM 8MX16'"),
    ),
    nor: None,
    ram: Some(&SDRAM_128M_8MX16),
};

/// The RoHS D312. The die has the same width and capacity as D461 on the other WD2 board
/// \[C:fw: issue 4 parts list pp. 20 and 44, and the 5.53.0 boot map's 16 MiB SDRAM row\].
pub static SDRAM_4347201: MemPackage = MemPackage {
    nokia_code: Fact::c(4_347_201, wd2_rohs!("D312")),
    desc: Fact::c("8M x 16 SDRAM", wd2_rohs!("D312, replacing the 8M x 16 SDRAM")),
    vendor_die: Fact::Unknown("the schematic labels the earlier part only"),
    nor: None,
    ram: Some(&SDRAM_128M_8MX16),
};
