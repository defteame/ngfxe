// SPDX-License-Identifier: MPL-2.0

//! OMAP1 parts: the application engine of the DCT-4 Communicators and of the 7710, HELEN1 (an OMAP1510), with its
//! DiskOnChip, SDRAM, panels, and keyboard and touch controllers.
//!
//! Read on one Communicator's parts list (the matrix row whose main ASIC is 4371105, its "PDA" side), the 7710's manual
//! and spare parts, and the family survey. `ngfxe-node-omap1` models the die, the SDRAM, the DiskOnChip and the
//! keyboard controller, and fits the panels' models (`ngfxe-part-display`).

use ngfxe_desc::soc::omap1::Omap1RevFacts;
use ngfxe_desc::{
    CellSize, CoreFacts, CoreIds, CoreKind, DspBody, DspFacts, DspKind, DspProgramHome, DspRole, DspRom, Endian, Ev,
    Fact, HallSwitchPart, KeyControllerPart, MemPackage, ModelKey, NandKind, NandPart, OmapSubsystemFacts, PanelPart,
    RamDie, RamKind, ResistorPart, SiliconRev, SocFacts, SocKind, TouchControllerPart,
};

/// The matrix row the facts below are read from.
const ROW: &str = "survey:boards (the matrix row whose main ASIC is 4371105: the \
                   parts list pp.6-7, 27-32, the PDA side)";

/// Why the DSP's interface and clock are not recorded (`DspFacts`).
const UNREAD_DSP: &str = "no image of the APE's DSP side is read (prior:work)";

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
            "design:architecture: the OMAP's media codecs are loaded at run time by the application OS [S]; no image \
             of the APE's DSP side is read (prior:work)",
        ),
        rom: Fact::r(
            DspRom::Boot { bytes: 32 << 10 },
            "doc:TI SPRU890A table 1 (the OMAP5910's and OMAP5912's PDROM, 0xFF8000-0xFFFFFF)",
        ),
        pll: Fact::Unknown(UNREAD_DSP),
        body: DspBody::OmapSubsystem(OmapSubsystemFacts {
            daram_bytes: Fact::c(
                64 << 10,
                "doc:TI SPRU890A table 1 (the OMAP5910's and OMAP5912's); prior:work (the phone's DSP loader treats the \
                 bytes below 0x10000 as the dual-access RAM)",
            ),
            saram_bytes: Fact::c(
                96 << 10,
                "doc:TI SPRU890A table 1 (the OMAP5910's and OMAP5912's); prior:work (the phone's DSP loader copies to \
                 0x10000-0x27FFFF directly)",
            ),
            port: Fact::c(
                0xE000_0000,
                "doc:TI SPRS197 table 3-1 (the OMAP5910's); prior:work (the phone's DSP loader writes there)",
            ),
        }),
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
    model: Fact::c(ModelKey("docg3"), "ngfxe:ngfxe-part-mem"),
};

/// The 7710's DiskOnChip: the same part under a code of its own, that of one with its boot code in it.
pub static MDOC_4347397: NandPart = NandPart {
    title: "MDOC 1GB 2.7-3.6V PBFREE TFBGA115+B.CODE",
    nokia_code: Fact::c(4_347_397, ape_touch_spares!("(the DiskOnChip's code)")),
    bytes: Fact::c(
        0x0800_0000,
        concat!(
            ape_touch_manual!("07", "sysmod p. 8 ('128Mbytes (64Mx8)')"),
            "; ",
            ape_touch_manual!("01", "gen p. 4 ('128MB Flash')")
        ),
    ),
    ..MDOC_4347077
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
    model: Fact::c(
        ModelKey("4850839"),
        ape_cmt_builds!(
            "(the software, 05.22: its VideoDriver.dll commands the panel by a DCS command set on the uWire, 9 bits a \
             word, and reads its status and an id back; no text names the controller) [C:fw]"
        ),
    ),
    ram: Fact::Unknown("a panel on a parallel LCD controller keeps no frame of its own: the frame is system memory"),
    glass: None,
};

/// The 7710's display module: a 640 × 320 panel on the OMAP's LCD controller, under a touch film. Its frame is system
/// memory, but for a small picture of its own in the partial mode.
pub static LCD_4850371: PanelPart = PanelPart {
    id: "lcd-4850371",
    title: "LCD MODULE 4850371 (640 x 320)",
    model: Fact::c(
        ModelKey("4850371"),
        ape_touch_spares!(
            "(the module's code); the software, 4.10.0: its Videodriver.dll commands the panel by registers of a byte \
             on the uWire, 16 bits a word, and reads its status and an id back; no text names the controller [C:fw]"
        ),
    ),
    ram: Fact::Unknown("the partial mode's picture, 640 x 48 in three bits a pixel, is the panel's own; not modelled"),
    glass: None,
};

/// The cover display module: a 128 × 128 picture on a 130 × 130 glass, its "DCT4 compatible" controller (132 × 132
/// cells of 16-bit RAM, a 9-bit serial interface) the Amazon module's of the DCT-4 phones, by its name in the parts
/// list of the 9300, which has the same module. The application engine writes it on its uWire through one-way level
/// shifters, though Nokia's documents call it the "CMT display".
pub static CMT_LCD_4850827: PanelPart = PanelPart {
    id: "cmt-lcd-4850827",
    title: "CMT LCD MODULE 4850827 (130 x 130, 65K colours)",
    model: Fact::c(
        ModelKey("amazon"),
        concat!(
            "the product catalog's parts.display of the second two-node Communicator: 'I006 4850827 LCD MODULE 130X130 \
             64KCO AM AMAZON' (",
            ape_cmt_second_parts!("p. 8"),
            "); ",
            ape_cmt_builds!(
                "(the software, 05.22: its Cuilcdpdd.pdd sends the serial panels' command set, with 0xC3, which the \
                 Amazon driver of a phone with that module sends too) [C:fw]"
            ),
        ),
    ),
    ram: Fact::c(
        CellSize { w: 132, h: 132 },
        "the product catalog, the dct4/ folder whose main ASICs are UPP8M v3.5 LF (4371105) and HELEN V1 \
         OMAP1510 (4371703): parts.display, 'a DCT4 compatible controller with 132x132x16-bit RAM and a 9-bit serial \
         interface' (the baseband chapter pp. 14-16, 38-43)",
    ),
    glass: None,
};

/// The controller of the 7710's touch screen, a resistive film of four wires over its display
/// (`ngfxe_part_input::tsc2046`).
pub static TSC2046_4346197: TouchControllerPart = TouchControllerPart {
    name: "INT IC TSC2046IZQCR BGA48",
    nokia_code: Fact::c(4_346_197, ape_touch_spares!("(the controller's code)")),
    model: Fact::c(
        ModelKey("tsc2046"),
        concat!(
            ape_touch_manual!("02", "partslist p. 21"),
            "; ",
            ape_touch_schematics!("p. 10")
        ),
    ),
};

/// The switch at the 7710's battery door, turned by a magnet in the door.
pub static TLE4917: HallSwitchPart = HallSwitchPart {
    name: "HALL IC SWITCH TLE4917",
    nokia_code: Fact::c(4_341_087, ape_touch_spares!("(N4423)")),
};

/// A resistor of the 7710's list, 5 % at 63 mW.
pub static RESISTOR_100K: ResistorPart = ResistorPart {
    name: "RESISTOR 100K 5% 63MW",
    ohms: Fact::c(100_000, ape_touch_manual!("02", "partslist p. 24")),
};

/// The keyboard's controller, a COP8TAC9 whose flash holds Nokia's program, on the keyboard's own board. A mask-ROM
/// COP8TAC5 replaced it in later phones (SB-019) (`ngfxe_part_input::cop8`).
pub static COP8TAC9: KeyControllerPart = KeyControllerPart {
    name: "COP8TAC9HYQ",
    nokia_code: Fact::Unknown("the parts list has the keyboard's board as a whole (9517334), not its parts"),
    model: Fact::c(
        ModelKey("cop8"),
        "doc:ra2/Schematics 2.0 (D1010); doc:ra2/SB-019 PDA keyboard controller p. 1",
    ),
};
