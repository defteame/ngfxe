// SPDX-License-Identifier: MPL-2.0

//! OMAP1 parts (the two-node sketches): the application engines of the DCT-4 Communicators (HELEN1, an OMAP1510, with
//! its DiskOnChip, SDRAM and two panels) and of the first two-node BB5 boards (HELEN3, an OMAP1710, with its DDR + NAND
//! package and panel).
//!
//! HELEN1 is read on one Communicator's parts list (the matrix row whose main ASIC is 4371105, its "PDA" side) and the
//! family survey; HELEN3 on the product catalog's folder whose main ASICs are RAP3G V2.20E and HELEN3 PS1.1E.

use ngfxe_desc::soc::omap1::Omap1RevFacts;
use ngfxe_desc::{
    CellSize, CoreFacts, CoreIds, CoreKind, DspBody, DspFacts, DspKind, DspProgramHome, DspRole, Endian, Ev, Fact,
    MemPackage, NandKind, NandPart, PanelPart, RamDie, RamKind, SiliconRev, SocFacts, SocKind,
};

/// The matrix row the facts below are read from.
const ROW: &str = "survey:boards (the matrix row whose main ASIC is 4371105: the \
                   parts list pp.6-7, 27-32, the PDA side)";

/// Why the DSP's interface and clock are not recorded (`DspFacts`).
const UNREAD_DSP: &str = "no image of the APE's DSP side is read (prior:work)";

/// Why nothing of the DSP's megacell is recorded.
const UNREAD_MEGACELL: Ev = Ev::u(
    "no image of the APE's DSP side is read (prior:work), and its megacell is TI's own, not the Lead3 megacell \
     of Nokia's DCT-4 dies: its facts come with its family (design:architecture, design:cores (C55x PH3)). TI's OMAP5910, a sibling part, \
     shows its DSP's peripherals to the ARM at twice their word offsets (survey:dsp, SPRS197D §3.3.4) -- a \
     sibling part's map, not read for this die",
);

/// HELEN V1, an OMAP1510: an ARM925T and a LEAD3 ph3.
pub static HELEN1_OMAP1510: SiliconRev = SiliconRev {
    id: "omap1510-helen1-v1",
    title: "HELEN V1 OMAP1510 (4371703)",
    soc: SocKind::Omap1,
    marking: Fact::Candidates {
        values: &[
            ("HELEN V1 OMAP1510GZZG2R", Ev::c(ROW)),
            (
                "HELEN1_V1 OMAP1510J",
                Ev::c("prior:work (another Communicator's parts list, the same code 4371703)"),
            ),
        ],
        chosen: 0,
    },
    nokia_code: Fact::c(4_371_703, ROW),
    process: Fact::Unknown("the parts lists print no process"),
    package: Fact::Candidates {
        values: &[
            ("289U*BGA", Ev::c(ROW)),
            ("PBGA289", Ev::c("prior:work (another Communicator's parts list)")),
        ],
        chosen: 0,
    },
    cores: &[CoreFacts {
        kind: Fact::c(
            CoreKind::Ti925t,
            "prior:work: 'ARM925T + LEAD3 ph3' (a Communicator's baseband chapter p.8); the APE images are \
             little-endian (prior:work)",
        ),
        endian: Fact::c(Endian::Le, "prior:work: the APE images are little-endian"),
        ids: CoreIds::Cp15 {
            midr: Fact::Unknown("nothing reads the APE's MIDR yet; TI's public OMAP5910 manuals are not read here"),
            ctr: Fact::Unknown("nothing reads the APE's CTR yet"),
        },
    }],
    dsps: &[DspFacts {
        id: "dsp",
        kind: Fact::c(
            DspKind::Lead3Ph3,
            "prior:work: 'ARM925T + LEAD3 ph3' (a Communicator's baseband chapter p.8)",
        ),
        revision: Fact::Unknown("'ph3' as a C55x core revision is [S] (prior:work)"),
        role: Fact::d(
            DspRole::Application,
            "prior:work: the application engine's DSP -- the cellular engine is the board's other node, a \
             UPP8M with a Lead3 of its own, and no block of the radio is on this die [D]",
        ),
        interface: Fact::Unknown(UNREAD_DSP),
        accelerators: Fact::Unknown(
            "TI's OMAP5910, a sibling part, carries the C55x's DCT/IDCT, motion-estimation and pixel-interpolation \
             accelerators (survey:dsp: a sibling part's facts are not this die's); not read for this die",
        ),
        program: Fact::s(
            DspProgramHome::HostLoaded,
            "design:architecture: the OMAP's media codecs are loaded at run time by the application OS [S]; no image of \
             the APE's DSP side is read (prior:work)",
        ),
        rom: Fact::Unknown(
            "TI's OMAP5910, a sibling part, gives its C55x a 32 KB ROM; this die's DSP side is not described \
             (prior:work)",
        ),
        pll: Fact::Unknown(UNREAD_DSP),
        body: DspBody::Unread(UNREAD_MEGACELL),
    }],
    facts: SocFacts::Omap1(Omap1RevFacts {
        boot_rom_bytes: Fact::Unknown("the OMAP1510's boot ROM is not described (prior:work)"),
    }),
};

/// The DiskOnChip, "a boot device and mass memory" on EMIFS.
pub static MDOC_4347077: NandPart = NandPart {
    title: "MDOC 1GB 2.7-3.6V PBFREE TFBGA115",
    nokia_code: Fact::c(4_347_077, ROW),
    kind: Fact::c(
        NandKind::DiskOnChipG3,
        "prior:work: an M-Systems/Toshiba DiskOnChip G3, loaded by OMAP1510_TOSHIBAMDOCG3_7.adl",
    ),
    bytes: Fact::Candidates {
        values: &[
            (
                0x0800_0000,
                Ev::d("the part's '1GB' read as 1 Gbit; prior:work gives 128 MB for the family"),
            ),
            (0x0400_0000, Ev::d("prior:work's '(64M×8)' read as 64M × 8 bits")),
            (0x4000_0000, Ev::s("the part's '1GB' read as bytes (prior:work)")),
        ],
        chosen: 0,
    },
    model: Fact::Unknown("no DiskOnChip model exists yet"),
};

/// The APE's SDRAM die: 32M × 16 on EMIFF.
pub static SDRAM_512M: RamDie = RamDie {
    title: "512 Mbit SDRAM die (32M x 16)",
    bytes: Fact::c(0x0400_0000, ROW),
    kind: Fact::c(RamKind::Sdram, ROW),
};

/// SDRAM package 4347183, the APE's.
pub static SDRAM_4347183: MemPackage = MemPackage {
    nokia_code: Fact::c(4_347_183, ROW),
    desc: Fact::c("SDRAM 32MX16 1.8/1.8V FBGA54 PBFREE", ROW),
    vendor_die: Fact::Unknown("the parts list names no vendor part"),
    nor: None,
    ram: Some(&SDRAM_512M),
};

/// The PDA display module: a 640 × 200 panel on the OMAP's LCD controller. Its frame is system memory, so it has no
/// controller RAM, and [`PanelPart`] has no field for the glass's size: the 640 × 200 is only in its title.
pub static PDA_LCD_4850839: PanelPart = PanelPart {
    id: "pda-lcd-4850839",
    title: "PDA LCD MODULE 4850839 (640 x 200)",
    model: Fact::Unknown("no model of the OMAP LCD controller's panels exists yet"),
    ram: Fact::Unknown("a panel on a parallel LCD controller keeps no frame of its own: the frame is system memory"),
    glass: None,
};

/// The cover display module: a 128 × 128 panel with a "DCT4 compatible" controller (132 × 132 cells of 16-bit RAM, a
/// 9-bit serial interface). The application engine writes it on its uWire through one-way level shifters, though
/// Nokia's documents call it the "CMT display".
pub static CMT_LCD_4850827: PanelPart = PanelPart {
    id: "cmt-lcd-4850827",
    title: "CMT LCD MODULE 4850827 (128 x 128)",
    model: Fact::Unknown("which controller the module carries is not read: 'DCT4 compatible' names none"),
    ram: Fact::c(
        CellSize { w: 132, h: 132 },
        "the product catalog, the dct4/ folder whose main ASICs are UPP8M v3.5 LF (4371105) and HELEN V1 \
         OMAP1510 (4371703): parts.display, 'a DCT4 compatible controller with 132x132x16-bit RAM and a 9-bit serial \
         interface' (the baseband chapter pp. 14-16, 38-43)",
    ),
    glass: None,
};

// --- HELEN3: the OMAP1710 of the first two-node BB5 boards ------------------------------------------------------------

/// A citation of the product catalog's bb5/ folder whose main ASICs are RAP3G V2.20E and HELEN3 PS1.1E, at the cell
/// `$cell`.
macro_rules! helen3 {
    ($cell:literal) => {
        concat!(
            "the product catalog, the bb5/ folder whose main ASICs are RAP3G V2.20E and HELEN3 PS1.1E: ",
            $cell
        )
    };
}

/// HELEN3 PS1.1E, an OMAP1710 ("OMAP3.3"): an ARM926EJ-S and a TMS320C55x, the application engine (APE) beside a RAP3G
/// modem. Its clock is the modem's 19.2 MHz SysClk (its oscillator input is grounded).
pub static HELEN3_PS1_1E: SiliconRev = SiliconRev {
    id: "helen3-ps1.1e",
    title: "HELEN3 PS1.1E F761991A C027 UBGA289",
    soc: SocKind::Omap1,
    marking: Fact::Candidates {
        values: &[
            (
                "HELEN3 PS1.1E F761991A C027",
                Ev::c(helen3!(
                    "silicon.main_asic, the parts list's D4800 (an L3/L4 manual's parts chapter p. 16)"
                )),
            ),
            (
                "OMAP3PS1.1E",
                Ev::c(helen3!(
                    "silicon.main_asic, the schematic symbol's label (schematics 1.0 p. 7)"
                )),
            ),
        ],
        chosen: 0,
    },
    nokia_code: Fact::d(
        4_377_049,
        "prior:work: 'HELEN3 PS1.1E F761991A (4377049)' on another board's parts list [C]; this board's list \
         has no code column (the product catalog, the folder's silicon.main_asic) -- the same marking, that \
         code [D]",
    ),
    process: Fact::Unknown("the parts list prints no process"),
    package: Fact::c("uBGA_289", helen3!("silicon.main_asic, the parts list's D4800")),
    cores: &[CoreFacts {
        kind: Fact::d(
            CoreKind::Arm926ejs,
            helen3!(
                "silicon.arm_core, 'OMAP3.3 consists of ARM926 (MPU subsystem), TMS320C55x (DSP subsystem), DMA'; the \
                 MPU subsystem 'based on an ARM926EJ' (the system chapter p. 9) [C:fw]; little-endian, as the \
                 application OS it runs [D]"
            ),
        ),
        endian: Fact::s(
            Endian::Le,
            "design:cores: the byte order the sketch's former core variant (ARM926EJ-S, LE) carried [S]",
        ),
        ids: CoreIds::Cp15 {
            midr: Fact::Unknown("no MIDR is read on an application engine's image"),
            ctr: Fact::Unknown("no CTR is read on an application engine's image"),
        },
    }],
    dsps: &[DspFacts {
        id: "dsp",
        kind: Fact::Unknown(
            "'a TMS320C55x DSP core' (the folder's silicon.dsp) [C:fw]: which C55x revision -- DspKind's Lead3 or \
             Lead3Ph3 -- is not read",
        ),
        revision: Fact::Unknown("no source gives it"),
        role: Fact::d(
            DspRole::Application,
            helen3!(
                "silicon.dsp, the DSP subsystem 'for real-time audio and video handling on application side' (the \
                 system chapter p. 9) [C:fw]; the radio's blocks are the modem node's -- an application DSP by \
                 DspRole's rule [D]"
            ),
        ),
        interface: Fact::Unknown("'MPU-DSP interface name on the APE: not stated' (the folder's silicon.dsp)"),
        accelerators: Fact::Unknown("not read for this die"),
        program: Fact::s(
            DspProgramHome::HostLoaded,
            "design:architecture: an application engine's media codecs are loaded at run time by the application OS [S]; \
             no image of the APE's DSP side is read",
        ),
        rom: Fact::Unknown("HELEN3's DSP side is not described"),
        pll: Fact::Unknown("HELEN3's DSP clock is not described"),
        body: DspBody::Unread(Ev::u(
            "nothing of HELEN3's DSP subsystem is described but its core and its shared system DMA (the folder's \
             silicon.dsp); its megacell is TI's own, its facts with its family (design:architecture, design:cores (C55x PH3))",
        )),
    }],
    facts: SocFacts::Omap1(Omap1RevFacts {
        boot_rom_bytes: Fact::Unknown(
            "HELEN3's boot ROM is not described: its builds' loaders start at the NAND's 0x0 (census:bb5), what \
             reads them is the ROM's (design:architecture)",
        ),
    }),
};

/// D5000's NAND die, on HELEN3's 8-bit NAND controller; its DDR die is [`COMBO_4347767_DDR`]'s.
pub static COMBO_4347767_NAND: NandPart = NandPart {
    title: "COMBO 512M DDR +512MNAND FBGA133 PBFREE: its NAND die",
    nokia_code: Fact::c(
        4_347_767,
        helen3!("memory.nand_combo, 'spare code 4347767 COMBO 512M DDR + 512M NAND FBGA133 PBFR' (a service bulletin)"),
    ),
    kind: Fact::c(
        NandKind::Raw,
        helen3!(
            "memory.flash, 'APE NAND: 512 Mbit (64Mx8) die inside combo D5000, on the 8-bit NAND flash controller of \
             Helen3 (NFlsFD0-7, NFlsCE1/CE2, CLE, ALE, WE, RE, WP, RDY)'"
        ),
    ),
    bytes: Fact::Candidates {
        values: &[
            (
                0x0400_0000,
                Ev::c(helen3!(
                    "memory.nand_combo, the parts list, the system chapter and a bulletin: '512M NAND' (the parts \
                     chapter p. 16; the system chapter p. 31)"
                )),
            ),
            (
                0x0200_0000,
                Ev::c(helen3!(
                    "memory.nand_combo, the schematic's symbol, 'COMBO 256M DDR / 256M NAND' (schematics 1.0 p. 7)"
                )),
            ),
        ],
        chosen: 0,
    },
    model: Fact::Unknown("no NAND model exists yet: ngfxe-part-mem::nand, with its spare area (design:media)"),
};

/// D5000's DDR die: 512 Mbit (32M × 16) on EMIFF, contested as its NAND die is.
pub static DDR_512M: RamDie = RamDie {
    title: "512 Mbit DDR die (32M x 16)",
    bytes: Fact::Candidates {
        values: &[
            (
                0x0400_0000,
                Ev::c(helen3!(
                    "memory.ram, 'APE: 512 Mbit DDR (32Mx16) die inside combo D5000 on the 16-bit EMIFF interface' (the \
                     parts chapter p. 16; the system chapter p. 31)"
                )),
            ),
            (
                0x0200_0000,
                Ev::c(helen3!(
                    "memory.ram, the schematic's symbol, 'COMBO 256M DDR' (schematics 1.0 p. 7)"
                )),
            ),
        ],
        chosen: 0,
    },
    kind: Fact::c(RamKind::Ddr, helen3!("memory.ram, 'DDR core 1.8 V from N4201'")),
};

/// Combo 4347767 (D5000) as its DDR die.
pub static COMBO_4347767_DDR: MemPackage = MemPackage {
    nokia_code: Fact::c(
        4_347_767,
        helen3!("memory.nand_combo, 'spare code 4347767' (a service bulletin)"),
    ),
    desc: Fact::c(
        "COMBO 512M DDR +512MNAND FBGA133 PBFREE",
        helen3!("memory.nand_combo, the parts list's D5000 (the parts chapter p. 16)"),
    ),
    vendor_die: Fact::Unknown(
        "the schematic's K5E5657ACB-D085 is a 256 + 256 part against the parts list's 512 + 512 (the folder's \
         memory.nand_combo): not read as this package's",
    ),
    nor: None,
    ram: Some(&DDR_512M),
};

/// A 176 × 208 active-matrix module of 262,144 colours holding its controller and frame (176 × 208 × 18 bits), on
/// HELEN3's LCD interface as an 8-bit parallel bus ("MeSSI-8").
pub static LCD_AM_176X208: PanelPart = PanelPart {
    id: "lcd-am-176x208",
    title: "LCD AM 176X208 (176 x 208, 262,144 colours)",
    model: Fact::Unknown(
        "the module's controller is not named: no model of it exists (ngfxe-part-display, design:displays)",
    ),
    ram: Fact::c(
        CellSize { w: 176, h: 208 },
        helen3!(
            "parts.display, 'module holds the display controller with 176 x 208 x 18-bit RAM (658,944 bits), partial \
             mode' (the system chapter p. 26)"
        ),
    ),
    glass: None,
};
