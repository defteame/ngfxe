// SPDX-License-Identifier: MPL-2.0

//! MAD-line parts (the DCT-3 sketches): the dies (MAD2WD1 v16 rom6, the one-board phones' ASIC; MAD2 rom3 and rom4
//! v14, the two-board phones'), the CCONT power companions, COBBA (a codec) and CHAPS (a charging switch), the NOR,
//! SRAM and EEPROM packages, the chip-on-glass panels and the RF dies.
//!
//! Read on the product catalog's DCT-3 folders (the service manuals' system chapters and parts lists, row by row) and
//! the census of their images. A fact cites the folder's main ASIC and the cell it is read in.
//!
//! What the types could not say: a die or companion fitted as one of two on one board (the CCONT 2I or 2M; COBBA, a
//! part, is fitted as alternatives); the MCU-DSP interface's name; the C54x megacell's map (`DspBody::Unread`); a
//! second RF die at a second point (CRFU beside PLUSSA).

use ngfxe_desc::companion::ccont::CcontFacts;
use ngfxe_desc::soc::mad::MadRevFacts;
use ngfxe_desc::{
    CellSize, ChargerPart, CodecPart, CompanionFacts, CompanionPart, CoreFacts, CoreIds, CoreKind, DspBody, DspFacts,
    DspKind, DspProgramHome, DspRole, DspRom, EepromPart, Endian, Ev, Fact, MemPackage, ModelKey, NorDie, NorGeometry,
    PanelPart, RamDie, RamKind, RfPart, SiliconRev, SocFacts, SocKind,
};

use super::TIMING_UNREAD;

/// A citation of the catalog folder whose main ASIC is MAD2WD1 v16 rom6, at the cell `$cell`.
macro_rules! wd1 {
    ($cell:literal) => {
        concat!(
            "the product catalog, the dct3/ folder whose main ASIC is Mad2wd1 v16 rom6 (4370687): ",
            $cell
        )
    };
}

/// A citation of the catalog folder whose main ASICs are MAD2 rom3 and rom4 v14, at the cell `$cell`.
macro_rules! mad2 {
    ($cell:literal) => {
        concat!(
            "the product catalog, the dct3/ folder whose main ASICs are Mad2 rom3 (4370279) and Mad2 rom4 \
             v14 (4370415): ",
            $cell
        )
    };
}

/// Why no CCONT, COBBA or CHAPS model is named.
const NO_MODEL: Fact<ModelKey> = Fact::Unknown(
    "no DCT-3 model exists yet: ngfxe-pmic-ccont, ngfxe-part-audio::cobba and ngfxe-part-power::chaps come at DCT-3's \
     start (design:architecture)",
);

/// Why no RF die's model is named.
const NO_RF_MODEL: Fact<ModelKey> = Fact::Unknown(
    "no model of the DCT-3 RF dies exists yet: ngfxe-part-rf's HAGAR with design:upp-rf, the CRFU/SUMMA/PLUSSA module at \
     DCT-3's start (design:architecture)",
);

/// The MAD's MCU core on every die of the line.
const CORE: CoreFacts = CoreFacts {
    kind: Fact::d(
        CoreKind::Arm7tdmi,
        "census:dct3: on every DCT-3 image no build sets up an MMU, the instruction forms are ARMv4T's and the \
         code is big-endian: the ARM7TDMI class [D]; the folders' silicon.arm_core: 'ARM RISC processor' with THUMB \
         [C:fw], its endianness not stated [U]",
    ),
    endian: Fact::d(
        Endian::Be32,
        "census:dct3: the code of every DCT-3 image is big-endian [D]",
    ),
    ids: CoreIds::None,
};

/// Why the MCU-DSP interface is not a value: no measured name.
const NO_INTERFACE: &str = "the MCU-DSP interface's measured name is not read: the documents call its memory API ('Arm \
                            Port Interface memory'), the UPP's word too, so no DspInterface names it yet \
                            (design:architecture: MadApi a working name)";

/// The MAD's DSP: a LEAD (C54x) beside its mask ROM `rom`, running the code the MCU uploads. `body` says why its
/// megacell is not mapped.
const fn mad_dsp(rom: Fact<DspRom>, body: &'static str) -> DspFacts {
    DspFacts {
        id: "dsp",
        kind: Fact::d(
            DspKind::C54x,
            "the folders' silicon.dsp: 'TI Lead DSP core' (the product catalog) [C:fw]; LEAD is TI's C54x, and the run every \
             MCU image carries for it is C54x code by its opcodes (census:dct3) [D]",
        ),
        revision: Fact::Unknown("no document read names the core's revision"),
        role: Fact::d(
            DspRole::Cellular,
            "the folders' silicon.dsp and silicon.companions (the product catalog): the die's one DSP, the radio's converters \
             and the PCM codec on COBBA its to serve -- the cellular one by DspRole's rule [D]",
        ),
        interface: Fact::Unknown(NO_INTERFACE),
        accelerators: Fact::d(
            &[],
            "the folders' silicon.main_asic (the product catalog): the DSP block lists its core, its API memory, a serial \
             port, a timer and its memory -- no accelerator [D]",
        ),
        program: Fact::d(
            DspProgramHome::UploadedBesideRom,
            "the folders' firmware.dsp (the product catalog; census:dct3): every MCU image carries one run of C54x code, \
             the code the MCU uploads into the DSP beside its mask ROM, the reading the record supports [D]; \
             design:architecture",
        ),
        rom,
        pll: Fact::Unknown(
            "the DSP's clock is the board's (13 MHz multiplied); its PLL's register fields are not read",
        ),
        body: DspBody::Unread(Ev::u(body)),
    }
}

// --- MAD2WD1: the one-board phones' ASIC ---------------------------------------------------------------------------

/// MAD2WD1 v16 rom6 (position D300 on every parts list read).
pub static MAD2WD1_V16_ROM6: SiliconRev = SiliconRev {
    id: "mad2wd1-v16-rom6",
    title: "Mad2wd1 v16 rom6 f741541h uBGA144 (4370687)",
    soc: SocKind::Mad,
    marking: Fact::c(
        "Mad2wd1 v16 rom6 f741541h",
        wd1!("silicon.main_asic, the parts lists' IC rows (EDMS 8.0 and every later one read)"),
    ),
    nokia_code: Fact::c(4_370_687, wd1!("silicon.main_asic, the parts lists' IC rows")),
    process: Fact::Unknown("the parts lists print no process"),
    package: Fact::c("uBGA144", wd1!("silicon.main_asic, the parts lists' IC rows")),
    cores: &[CORE],
    dsps: &[mad_dsp(
        Fact::d(
            DspRom::Program {
                words: Some(81_920),
                generation: "rom6",
            },
            wd1!(
                "silicon.dsp: 'a ROM version in the ASIC's name' -- rom6 --, and MAD2WD1's 80 kW ROM beside 16 kW of RAM \
                 by the 8210-class manuals, read as the DSP's mask ROM (kW: 1,024 16-bit words) [D]"
            ),
        ),
        wd1!(
            "silicon.main_asic, silicon.dsp: the megacell's parts are named -- the core, its API memory, a serial port, \
             a timer and 16 kW of RAM -- but no map of them is read"
        ),
    )],
    facts: SocFacts::Mad(MadRevFacts {
        blocks: Fact::c(
            &[
                "BUSC", "CTSI", "MCUIF", "DSPIF", "MFI", "CODER", "AccIF", "SCU", "UIF", "SIMI", "PUP", "Flexpool",
            ],
            wd1!(
                "silicon.main_asic: the system chapter's blocks, BUSC and the system logic's (MCUIF holding the MCU boot ROM)"
            ),
        ),
        ext_bytes: Fact::c(
            0x0040_0000,
            wd1!("memory.flash: 'external address space 4 MB on MCUAd0-21'"),
        ),
        irq_lines: Fact::Unknown("the interrupt lines are not in the documents read"),
    }),
};

/// CCONT 2I (position N201), in the first parts lists (EDMS 8.0); CCONT 2M (4370719) from EDMS 11.1 on.
pub static CCONT_2I: CompanionPart = CompanionPart {
    id: "ccont-2i",
    title: "Ccont2i wfd163kg64t/8 LFBGA8x8 (4370467)",
    nokia_code: Fact::c(4_370_467, wd1!("silicon.pmic, the parts lists' IC rows (EDMS 8.0)")),
    model: NO_MODEL,
    facts: CompanionFacts::Ccont(CcontFacts {
        adc_bits: Fact::Unknown("the A/D converters' width is not in the chapters read"),
        watchdog_s: Fact::c(
            32,
            wd1!("silicon.pmic: the watchdog's 'counter reset to 32 s at power-up, written through WDReg'"),
        ),
    }),
};

/// COBBA_GJP v4.1 (BGA64, position N100): the radio's converters and the audio codec, on a serial interface to the
/// die.
pub static COBBA_GJP_V4_1: CodecPart = CodecPart {
    name: "Cobba_gjp v4.1 v257bg64t/8",
    nokia_code: Fact::c(4_370_643, wd1!("silicon.companions, the parts lists' IC rows")),
    model: NO_MODEL,
};

/// COBBA_GJP v257jg64t/8 ("ST"), in the later lists.
pub static COBBA_GJP_4370793: CodecPart = CodecPart {
    name: "Cobba_gjp v257jg64t/8",
    nokia_code: Fact::c(4_370_793, wd1!("silicon.companions, the parts lists' IC rows ('ST')")),
    model: NO_MODEL,
};

/// TI's COBBA_GJP v1.2 (TWL913), an alternative part.
pub static COBBA_GJP_TI_V1_2: CodecPart = CodecPart {
    name: "cobba_gjp ti v1.2 twl913",
    nokia_code: Fact::c(4_370_753, wd1!("silicon.companions, the parts lists' IC rows")),
    model: NO_MODEL,
};

/// CHAPS v2.0 (LBGA6x6, position N200): the charging switch beside CCONT.
pub static CHAPS_V2_0: ChargerPart = ChargerPart {
    name: "Chaps v2.0 u423v20g36t",
    nokia_code: Fact::c(4_370_621, wd1!("silicon.pmic, the parts lists' IC rows")),
    model: NO_MODEL,
};

/// The geometry of the 16 Mbit (1M × 16) NOR die in each flash package; only the size is read.
pub static NOR_16M_GEOMETRY: NorGeometry = NorGeometry {
    title: "a 16 Mbit NOR die (1M x 16), its sector map not read",
    regions: Fact::Unknown("no datasheet of the dies is read"),
    total_bytes: Fact::c(
        0x0020_0000,
        wd1!("memory.flash: 'flash program memory 16 Mbit (1024k x 16)'"),
    ),
    bank_bytes: Fact::Unknown("no datasheet of the dies is read"),
};

/// The 16 Mbit NOR die (one record for the three packages' dies, whose identities are not read).
pub static NOR_16M: NorDie = NorDie {
    title: "16 Mbit NOR (1M x 16)",
    jedec: Fact::Unknown("no identity read"),
    geometry: &NOR_16M_GEOMETRY,
    timing: &TIMING_UNREAD,
};

/// A 16 Mbit flash package (ST, 0.18 µm).
pub static NOR_4340987: MemPackage = MemPackage {
    nokia_code: Fact::c(4_340_987, wd1!("memory.flash, the variants table and the parts lists")),
    desc: Fact::c("flash 1mx16 100ns 2.7v uBGA48 (ST 16 Mb 0.18 um)", wd1!("memory.flash")),
    vendor_die: Fact::Unknown("the parts lists name no vendor part"),
    nor: Some(&NOR_16M),
    ram: None,
};

/// A 16 Mbit flash package (Intel + ST, 0.25 µm).
pub static NOR_4340911: MemPackage = MemPackage {
    nokia_code: Fact::c(4_340_911, wd1!("memory.flash, the variants table and the parts lists")),
    desc: Fact::c(
        "flash 1mx16 100ns 2.7v uBGA48 (Intel + ST 16 Mb 0.25 um)",
        wd1!("memory.flash"),
    ),
    vendor_die: Fact::Unknown("the parts lists name no vendor part"),
    nor: Some(&NOR_16M),
    ram: None,
};

/// A 16 Mbit flash package (Intel, 0.25 µm).
pub static NOR_4340585: MemPackage = MemPackage {
    nokia_code: Fact::c(4_340_585, wd1!("memory.flash, the variants table and the parts lists")),
    desc: Fact::c(
        "flash 1mx16 100ns 2.7v uBGA48 (Intel 16 Mb 0.25 um)",
        wd1!("memory.flash"),
    ),
    vendor_die: Fact::Unknown("the parts lists name no vendor part"),
    nor: Some(&NOR_16M),
    ram: None,
};

/// The 1 Mbit (64k x 16) SRAM die.
pub static SRAM_1M: RamDie = RamDie {
    title: "1 Mbit SRAM (64k x 16)",
    bytes: Fact::c(0x0002_0000, wd1!("memory.ram: 'SRAM 1024 kbit (64k x 16)'")),
    kind: Fact::c(RamKind::Sram, wd1!("memory.ram")),
};

/// A 1 Mbit SRAM package (Samsung, 0.15 µm).
pub static SRAM_4341239: MemPackage = MemPackage {
    nokia_code: Fact::c(4_341_239, wd1!("memory.ram, the variants table and the parts lists")),
    desc: Fact::c("sram 64kx16 100ns CSP48 (Samsung 1 Mb 0.15 um)", wd1!("memory.ram")),
    vendor_die: Fact::Unknown("the parts lists name no vendor part"),
    nor: None,
    ram: Some(&SRAM_1M),
};

/// A 1 Mbit SRAM package (Samsung, 0.18 µm).
pub static SRAM_4340903: MemPackage = MemPackage {
    nokia_code: Fact::c(4_340_903, wd1!("memory.ram, the variants table and the parts lists")),
    desc: Fact::c("sram 64kx16 100ns CSP48 (Samsung 1 Mb 0.18 um)", wd1!("memory.ram")),
    vendor_die: Fact::Unknown("the parts lists name no vendor part"),
    nor: None,
    ram: Some(&SRAM_1M),
};

/// The LCD module GD47: 84 x 48 pixels, an unnamed chip-on-glass driver with no character ROM, on a serial interface.
pub static LCD_GD47: PanelPart = PanelPart {
    id: "gd47",
    title: "LCD module GD47 (84 x 48, chip-on-glass driver)",
    model: Fact::Unknown(
        "no document read names the chip-on-glass driver; a controller sized from its panel's facts is design:displays's",
    ),
    ram: Fact::c(
        CellSize { w: 84, h: 48 },
        wd1!("parts.display: 'an 84 x 48 bit display RAM'"),
    ),
    glass: None,
};

/// HAGAR 3 (position N500), in the first parts lists (EDMS 8.0): the direct-conversion RF die with its PLL, programmed
/// over a serial bus.
pub static HAGAR3_4370667: RfPart = RfPart {
    name: "Hagar 3 sttza8hg80t",
    nokia_code: Fact::c(4_370_667, wd1!("silicon.rf, the parts lists' IC rows (EDMS 8.0)")),
    model: NO_RF_MODEL,
    version: Fact::Unknown("its version register's value is not read"),
    tx_lead: None,
    rx_delay: None,
};

/// HAGAR 4.
pub static HAGAR4_4370731: RfPart = RfPart {
    name: "hagar 4 sttza8ig80t",
    nokia_code: Fact::c(4_370_731, wd1!("silicon.rf, the parts lists' IC rows")),
    model: NO_RF_MODEL,
    version: Fact::Unknown("its version register's value is not read"),
    tx_lead: None,
    rx_delay: None,
};

/// HAGAR 5.
pub static HAGAR5_4370781: RfPart = RfPart {
    name: "hagar 5 tzc6begt",
    nokia_code: Fact::c(4_370_781, wd1!("silicon.rf, the parts lists' IC rows")),
    model: NO_RF_MODEL,
    version: Fact::Unknown("its version register's value is not read"),
    tx_lead: None,
    rx_delay: None,
};

// --- MAD2: the two-board phones' ASIC ------------------------------------------------------------------------------

/// MAD2's system logic, as the system chapter lists it beside its bus controller.
const MAD2_BLOCKS: Fact<&[&str]> = Fact::c(
    &[
        "BUSC", "CTSI", "MCUIF", "DSPIF", "MFI", "CODER", "AccIF", "SCU", "UIF", "SIMI", "PUP",
    ],
    mad2!("silicon.main_asic: the system chapter's blocks, BUSC and the system logic's"),
);

/// MAD2's external address space.
const MAD2_EXT: Fact<u32> = Fact::c(
    0x0040_0000,
    mad2!("memory.flash: 'external address space 4 MB on MCUAd0-21, 16-bit data bus'"),
);

/// Why MAD2's megacell is not read.
const MAD2_DSP_BODY: &str = mad2!(
    "silicon.dsp: the DSP block's parts are named -- the core, its API memory, a serial port to the PCM codec, a \
     timer, its memory -- but no map of them is read, nor its RAM's size"
);

/// MAD2 rom3, on the UP8R module (layouts 15, 16, 17) and UP8S layout 09.
pub static MAD2_ROM3: SiliconRev = SiliconRev {
    id: "mad2-rom3",
    title: "Mad2 rom3 f711604 c12 TQFP176 (4370279)",
    soc: SocKind::Mad,
    marking: Fact::c(
        "Mad2 rom3 f711604 c12",
        mad2!("silicon.main_asic, the parts lists' IC rows"),
    ),
    nokia_code: Fact::c(
        4_370_279,
        mad2!("silicon.main_asic: parts lists UP8R layouts 15-17, UP8S layout 09"),
    ),
    process: Fact::Unknown("the parts lists print no process"),
    package: Fact::c("TQFP176", mad2!("silicon.main_asic, the parts lists' IC rows")),
    cores: &[CORE],
    dsps: &[mad_dsp(
        Fact::d(
            DspRom::Program {
                words: None,
                generation: "rom3",
            },
            mad2!(
                "silicon.dsp: no document read explains the part name's 'rom3' [U]; read as the mask ROM's \
                 generation, as the one-board phones' folders read 'rom5' and 'rom6' [D]; its size is in no document \
                 read"
            ),
        ),
        MAD2_DSP_BODY,
    )],
    facts: SocFacts::Mad(MadRevFacts {
        blocks: MAD2_BLOCKS,
        ext_bytes: MAD2_EXT,
        irq_lines: Fact::Unknown("the interrupt lines are not in the documents read"),
    }),
};

/// MAD2 rom4 v14 (position D200), on UP8P layout 01 and UP8S layout 16.
pub static MAD2_ROM4_V14: SiliconRev = SiliconRev {
    id: "mad2-rom4-v14",
    title: "Mad2 rom4 v14 f721727 c10 TQFP176 (4370415)",
    soc: SocKind::Mad,
    marking: Fact::c(
        "Mad2 rom4 v14 f721727 c10",
        mad2!("silicon.main_asic, the parts lists' IC rows"),
    ),
    nokia_code: Fact::c(
        4_370_415,
        mad2!("silicon.main_asic: parts lists UP8P layout 01, UP8S layout 16"),
    ),
    process: Fact::Unknown("the parts lists print no process"),
    package: Fact::c("TQFP176", mad2!("silicon.main_asic, the parts lists' IC rows")),
    cores: &[CORE],
    dsps: &[mad_dsp(
        Fact::d(
            DspRom::Program {
                words: None,
                generation: "rom4",
            },
            mad2!(
                "silicon.dsp: no document read explains the part name's 'rom4' [U]; read as the mask ROM's \
                 generation (the one rom generation with a public dump, prior:work) [D]; its size is in no \
                 document of the folder (the catalog's inventory gives 68 kW for rom4, read on other MAD2 phones)"
            ),
        ),
        MAD2_DSP_BODY,
    )],
    facts: SocFacts::Mad(MadRevFacts {
        blocks: MAD2_BLOCKS,
        ext_bytes: MAD2_EXT,
        irq_lines: Fact::Unknown("the interrupt lines are not in the documents read"),
    }),
};

/// CCONT 2F, in the rom3 lists.
pub static CCONT_2F: CompanionPart = CompanionPart {
    id: "ccont-2f",
    title: "Ccont 2f dct3 bb asic TQFP64 (4370047)",
    nokia_code: Fact::c(
        4_370_047,
        mad2!("silicon.pmic, the parts lists' IC rows (with Mad2 rom3)"),
    ),
    model: NO_MODEL,
    facts: CompanionFacts::Ccont(CcontFacts {
        adc_bits: Fact::Unknown("the A/D converters' width is not in the chapters read"),
        watchdog_s: Fact::Unknown("the watchdog's period is not in the chapters read"),
    }),
};

/// CCONT 2H (position N100), in the rom4 v14 lists.
pub static CCONT_2H: CompanionPart = CompanionPart {
    id: "ccont-2h",
    title: "Ccont2h TQFP64 (4370391)",
    nokia_code: Fact::c(
        4_370_391,
        mad2!("silicon.pmic, the parts lists' IC rows (with Mad2 rom4 v14)"),
    ),
    model: NO_MODEL,
    facts: CompanionFacts::Ccont(CcontFacts {
        adc_bits: Fact::Unknown("the A/D converters' width is not in the chapters read"),
        watchdog_s: Fact::Unknown("the watchdog's period is not in the chapters read"),
    }),
};

/// COBBA_GJ b07 (TQFP64), in the rom3 lists: a parallel bus for the radio's data and a serial PCM bus to the die.
pub static COBBA_GJ_B07: CodecPart = CodecPart {
    name: "Cobba_gj b07",
    nokia_code: Fact::c(
        4_370_317,
        mad2!("silicon.companions, the parts lists' IC rows (with Mad2 rom3)"),
    ),
    model: NO_MODEL,
};

/// COBBA_GJ b09 (TQFP64), in the rom4 v14 lists.
pub static COBBA_GJ_B09: CodecPart = CodecPart {
    name: "Cobba_gj b09",
    nokia_code: Fact::c(
        4_370_363,
        mad2!("silicon.companions, the parts lists' IC rows (with Mad2 rom4 v14)"),
    ),
    model: NO_MODEL,
};

/// CHAPS (also printed "Uba2006t chaps"): the charging switch, which also charges the RTC's backup cell.
pub static CHAPS_4370165: ChargerPart = ChargerPart {
    name: "CHAPS charger control SO16",
    nokia_code: Fact::c(4_370_165, mad2!("silicon.pmic, the parts lists' IC rows")),
    model: NO_MODEL,
};

/// The geometry of the 8 Mbit (512k × 16) NOR die in the flash packages; only the size is read.
pub static NOR_8M_GEOMETRY: NorGeometry = NorGeometry {
    title: "an 8 Mbit NOR die (512k x 16), its sector map not read",
    regions: Fact::Unknown("no datasheet of the dies is read"),
    total_bytes: Fact::c(
        0x0010_0000,
        mad2!("memory.flash: 'flash program memory 8 Mbit (512k x 16 bit)'"),
    ),
    bank_bytes: Fact::Unknown("no datasheet of the dies is read"),
};

/// The 8 Mbit NOR die (one record for the two packages' dies).
pub static NOR_8M: NorDie = NorDie {
    title: "8 Mbit NOR (512k x 16)",
    jedec: Fact::Unknown("no identity read"),
    geometry: &NOR_8M_GEOMETRY,
    timing: &TIMING_UNREAD,
};

/// An 8 Mbit flash package (TSO48), printed "Te28f800 flashm 512kx16 120ns" in two lists.
pub static NOR_4340261: MemPackage = MemPackage {
    nokia_code: Fact::c(4_340_261, mad2!("memory.flash, the parts lists")),
    desc: Fact::c(
        "IC, flash mem. TSO48 (Te28f800 flashm 512kx16 120ns)",
        mad2!("memory.flash"),
    ),
    vendor_die: Fact::c("Te28f800", mad2!("memory.flash: printed so in two lists")),
    nor: Some(&NOR_8M),
    ram: None,
};

/// An 8 Mbit flash package (TSO48).
pub static NOR_4340377: MemPackage = MemPackage {
    nokia_code: Fact::c(4_340_377, mad2!("memory.flash, the parts lists")),
    desc: Fact::c("IC, flash mem. TSO48", mad2!("memory.flash")),
    vendor_die: Fact::Unknown("the parts lists name no vendor part"),
    nor: Some(&NOR_8M),
    ram: None,
};

/// The 512 kbit (64k x 8) SRAM die.
pub static SRAM_512K: RamDie = RamDie {
    title: "512 kbit SRAM (64k x 8)",
    bytes: Fact::c(0x0001_0000, mad2!("memory.ram: 'SRAM 512 kbit (64k x 8)'")),
    kind: Fact::c(RamKind::Sram, mad2!("memory.ram")),
};

/// A 512 kbit SRAM package (shrink TSOP32).
pub static SRAM_4340273: MemPackage = MemPackage {
    nokia_code: Fact::c(4_340_273, mad2!("memory.ram, the parts lists")),
    desc: Fact::c("IC, SRAM STSOP32", mad2!("memory.ram")),
    vendor_die: Fact::Unknown("the parts lists name no vendor part"),
    nor: None,
    ram: Some(&SRAM_512K),
};

/// The 16 kbit serial EEPROM, in all six parts lists.
pub static EEPROM_4343280: EepromPart = EepromPart {
    title: "IC, EEPROM 2kx8 bit SO8S",
    nokia_code: Fact::c(4_343_280, mad2!("memory.eeprom: in all six parts lists")),
    bytes: Fact::c(2048, mad2!("memory.eeprom: 'EEPROM 16 kbit (2k x 8), 2 kbytes'")),
    model: Fact::Unknown(
        "no serial EEPROM model exists yet: ngfxe-part-mem::eeprom at DCT-3's start (design:architecture); its bus (I2C) \
         is not named in the documents",
    ),
};

/// The LCD module GD40: 84 x 48 full dot matrix, an unnamed chip-on-glass driver with no character ROM, on a serial
/// interface (SCLK up to 4.0 MHz, SDA, command/data, chip select, reset).
pub static LCD_GD40: PanelPart = PanelPart {
    id: "gd40",
    title: "LCD module GD40 (84 x 48, chip-on-glass driver)",
    model: Fact::Unknown(
        "no document read names the chip-on-glass driver; a controller sized from its panel's facts is design:displays's",
    ),
    ram: Fact::c(
        CellSize { w: 84, h: 48 },
        mad2!("parts.display: 'an 84 x 48 display RAM'"),
    ),
    glass: None,
};

/// PLUSSA (TX modulator, RX IF, two PLLs), the rom3 lists' PLL die. CRFU1a, the UHF front end beside it, has no
/// literal: a board takes one RF die a point.
pub static PLUSSA_4370273: RfPart = RfPart {
    name: "PLUSSA TQFP64",
    nokia_code: Fact::c(4_370_273, mad2!("silicon.rf, the parts lists' IC rows")),
    model: NO_RF_MODEL,
    version: Fact::Unknown("its version register's value is not read"),
    tx_lead: None,
    rx_delay: None,
};

/// SUMMA v2 (RX, TX, PLL, power control), on UP8P layout 01, which has no PLUSSA row.
pub static SUMMA_V2_4370351: RfPart = RfPart {
    name: "SUMMA v2 TQFP48",
    nokia_code: Fact::c(4_370_351, mad2!("silicon.rf: the UP8P module's parts list (layout 01)")),
    model: NO_RF_MODEL,
    version: Fact::Unknown("its version register's value is not read"),
    tx_lead: None,
    rx_delay: None,
};
