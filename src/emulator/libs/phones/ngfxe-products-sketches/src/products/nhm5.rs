// SPDX-License-Identifier: MPL-2.0

//! A DCT-3 sketch: the Nokia 3310 (NHM-5), MAD2WD1 v16 rom6, the largest DCT-3 class (16 product types). One board: an
//! ARM7TDMI and a LEAD (C54x) DSP running its mask ROM and the code every MCU image uploads; CCONT the power companion,
//! with COBBA_GJP (the radio's converters and the audio codec, on a serial link) and CHAPS (the charging switch) as
//! parts; a 16 Mbit NOR at 0x200000 with a region for the emulated EEPROM; a 1 Mbit SRAM; an 84 x 48 chip-on-glass
//! panel on the MAD's serial bus; HAGAR, the RF die with its PLL, on a serial bus.
//!
//! Written from the product catalog's folder `dct3/3310-nhm5` (the L3/L4 manual's Issue 2 of 2002-04: the system
//! chapter, the variants table, the parts lists' IC rows; and the census of its nine builds), each fact citing its
//! cell. Its media are DCT-3's three: the NOR laid from the build, the EEPROM records (a region of it, kept per
//! handset) and the DSP's mask ROM on the die, which the person supplies (`mad.dsp.rom`).
//!
//! **What the types could not say**:
//! - CCONT is 2I on the first parts lists and 2M from EDMS 11.1; a companion is one reference, so the board fits 2I.
//! - The board is named by its modules (UP4 I-IV, UD4, UG4) and its PCB's versions, not a HWID.
//! - The key set: the matrix's positions are not in the cells read.
//! - The MCU-DSP interface's name.
//! - The C54x megacell's map.
//! - The 13 MHz system clock HAGAR divides from the VCTCXO: no clock role names it.
//!
//! COBBA's three alternative parts are a fitment, as HAGAR's three are; that works because COBBA is a part (a
//! companion is a single reference).

use ngfxe_desc::media::{MediaKind, MediaSlot, MediaSource};
use ngfxe_desc::soc::mad::{CodecBus, MadPoint};
use ngfxe_desc::{
    Abilities, Attach, Band, Board, Clock, ClockGraph, ClockRole, ClockSource, Companion, CompanionSetup, Ev, Fact,
    Fitment, ImageRole, Keypad, LcdView, Node, Part, PartRef, Product, RadioSystem,
};
use ngfxe_parts::sketches::mad;

/// A citation of this product's catalog folder at the cell `$cell`.
macro_rules! folder {
    ($cell:literal) => {
        concat!("the product catalog, its folder dct3/3310-nhm5, ", $cell)
    };
}

/// Why no setup of CCONT is recorded.
const NO_SETUP: Ev = Ev::u(
    "no CCONT backend exists (ngfxe-pmic-ccont, at DCT-3's start), so no setup of it has a shape yet: \
     CompanionSetup::Ccont comes with it (design:architecture)",
);

/// D301, the flash, on the chip select ROM1SelX: one of three packages.
static D301: Part = Part {
    refdes: Fact::c("D301", folder!("memory.flash: the parts lists' 'flash D301'")),
    fit: Fitment::Alternatives {
        parts: &[
            PartRef::Mem(&mad::NOR_4340987),
            PartRef::Mem(&mad::NOR_4340911),
            PartRef::Mem(&mad::NOR_4340585),
        ],
        default: 0,
        ev: Ev::s(folder!(
            "memory.flash: the variants table (L3/L4 Issue 2, the general chapter p. 7) lists the three, 16 Mbit each; \
             a machine fits the first [S]"
        )),
    },
    attach: &[Attach::Mad(MadPoint::Flash {
        base: Fact::d(
            0x0020_0000,
            folder!(
                "firmware.layout: the flash mapped at 0x200000, the MCU image laid from there (census:dct3) [C:fw]; \
                 memory.flash: no base address is printed -- the flash decodes there [D]"
            ),
        ),
    })],
    ev: Ev::c(folder!(
        "memory.flash: 'external address space 4 MB on MCUAd0-21, 8/16-bit data bus; chip select ROM1SelX' (the system \
         chapter pp. 31, 34)"
    )),
};

/// D302, the SRAM, on the chip select RAMSelX: one of two packages.
static D302: Part = Part {
    refdes: Fact::c("D302", folder!("memory.ram: the parts lists' 'SRAM D302'")),
    fit: Fitment::Alternatives {
        parts: &[PartRef::Mem(&mad::SRAM_4341239), PartRef::Mem(&mad::SRAM_4340903)],
        default: 0,
        ev: Ev::s(folder!(
            "memory.ram: the variants table lists Samsung's 1 Mbit at 0.15 um and at 0.18 um; a machine fits the first [S]"
        )),
    },
    attach: &[Attach::Mad(MadPoint::Sram {
        base: Fact::Unknown("no base address is printed, and the images are not read for one"),
    })],
    ev: Ev::c(folder!(
        "memory.ram: 'chip select RAMSelX; contents lost when the baseband voltage is off'"
    )),
};

/// N100, COBBA_GJP: the radio's converters and the audio codec on a serial link to the die; one of three parts.
static N100: Part = Part {
    refdes: Fact::c(
        "N100",
        folder!("silicon.companions: the parts lists' 'Cobba_gjp v4.1 ... N100'"),
    ),
    fit: Fitment::Alternatives {
        parts: &[
            PartRef::Codec(&mad::COBBA_GJP_V4_1),
            PartRef::Codec(&mad::COBBA_GJP_4370793),
            PartRef::Codec(&mad::COBBA_GJP_TI_V1_2),
        ],
        default: 0,
        ev: Ev::s(folder!(
            "silicon.companions: v4.1 on the first parts lists, v257jg64t/8 ('ST') later, TI's TWL913 an alternative \
             (the parts lists pp. 12, 114, 184); a machine fits the first [S]"
        )),
    },
    attach: &[Attach::Mad(MadPoint::Codec {
        bus: Fact::c(
            CodecBus::Serial,
            folder!(
                "silicon.companions: 'COBBA-GJP has a serial interface to MAD2WD1, for the high-speed signalling and for \
                 PCM audio' (the system chapter pp. 5-6, 27)"
            ),
        ),
    })],
    ev: Ev::c(folder!(
        "silicon.family: four baseband ASICs, 'CHAPS, CCONT, COBBA-GJP, MAD2WD1'"
    )),
};

/// N200, CHAPS: the charging switch, on CCONT's charging control; a part on the companion's pins, at no point of the
/// die.
static N200: Part = Part {
    refdes: Fact::c("N200", folder!("silicon.pmic: the parts lists' 'Chaps v2.0 ... N200'")),
    fit: Fitment::One(PartRef::Charger(&mad::CHAPS_V2_0)),
    attach: &[],
    ev: Ev::c(folder!(
        "silicon.pmic: 'CHAPS: charging switch', beside CCONT's regulators (the system chapter pp. 12, 21, 27, 37); no \
         pin of the die is named for it"
    )),
};

/// The LCD module GD47 on the MAD's serial bus, with its chip select LCDCSX.
static LCD: Part = Part {
    refdes: Fact::Unknown("the parts lists give the LCD module no position"),
    fit: Fitment::One(PartRef::Panel(&mad::LCD_GD47)),
    attach: &[Attach::Mad(MadPoint::Lcd {
        reset_genio: Fact::Unknown("the display's reset line is not in the chapters read"),
        cd: Fact::Unknown("the display's command/data line is not in the chapters read"),
        view: Fact::d(
            LcdView {
                org_row: 0,
                org_col: 0,
                rows: 48,
                cols: 84,
            },
            folder!("parts.display: 84 x 48 pixels on an 84 x 48 bit display RAM -- the glass shows it whole [D]"),
        ),
    })],
    ev: Ev::c(folder!(
        "parts.display: 'LCD module GD47, 84 x 48 pixels, chip-on-glass driver ... serial interface with LCDCSX' (the \
         system chapter pp. 13-14, 47)"
    )),
};

/// N500, HAGAR: the direct-conversion RF die, its PLL programmed over a serial bus; one of three in the parts lists.
static N500: Part = Part {
    refdes: Fact::c("N500", folder!("silicon.rf: 'HAGAR direct-conversion RF IC N500'")),
    fit: Fitment::Alternatives {
        parts: &[
            PartRef::Rf(&mad::HAGAR3_4370667),
            PartRef::Rf(&mad::HAGAR4_4370731),
            PartRef::Rf(&mad::HAGAR5_4370781),
        ],
        default: 0,
        ev: Ev::s(folder!(
            "silicon.rf: Hagar 3 on the EDMS 8.0 list, Hagar 4 and Hagar 5 on others; a machine fits the first [S]"
        )),
    },
    attach: &[Attach::Mad(MadPoint::RfBus)],
    ev: Ev::c(folder!(
        "silicon.rf: 'PLL in HAGAR, programmed over a serial bus' (the system chapter pp. 42-44)"
    )),
};

/// The node: MAD2WD1 v16 rom6 with CCONT 2I, its power companion.
pub static NODE: Node = Node {
    id: "mad",
    silicon: &mad::MAD2WD1_V16_ROM6,
    companions: &[Companion {
        part: &mad::CCONT_2I,
        setup: CompanionSetup::Unrecorded(NO_SETUP),
    }],
    parts: &[&D301, &D302, &N100, &N200, &LCD, &N500],
    links: &[],
    lights: &[],
};

/// The NOR, laid from the build: the MCU image and a language pack.
pub static NOR: MediaSlot = MediaSlot {
    name: "nor",
    node: &NODE,
    kind: MediaKind::Parts(&[&D301]),
    source: MediaSource::Build(ImageRole::Mcu),
    ev: Ev::c(folder!(
        "firmware.layout: the MCU image laid from 0x200000, a language pack at 0x330000 or 0x340000 (census:dct3); \
         the pack's own image beside the MCU's on one medium is design:media's to say"
    )),
};

/// The EEPROM records: a region of the NOR (the EEPROM is emulated in the flash), kept per handset.
pub static EEPROM: MediaSlot = MediaSlot {
    name: "eeprom",
    node: &NODE,
    kind: MediaKind::Region {
        of: &NOR,
        offset: Fact::Unknown("the emulated EEPROM's place in the flash is not in the chapters read"),
        bytes: Fact::Unknown("the emulated EEPROM's size is not in the chapters read"),
    },
    source: MediaSource::Handset,
    ev: Ev::c(folder!(
        "memory.eeprom: 'EEPROM is software emulated in the flash memory'; memory.flash: a write-protection circuit under \
         MAD2WD1 control guards the emulated EEPROM (the system chapter pp. 5, 34, 36-37)"
    )),
};

/// The DSP's mask ROM: on the die, in no package. The person supplies it, read from their own handset.
pub static DSP_ROM: MediaSlot = MediaSlot {
    name: "dsp.rom",
    node: &NODE,
    kind: MediaKind::OnDie {
        bytes: Fact::d(
            163_840,
            folder!("silicon.dsp: 80 kW of 16-bit words by the 8210-class manuals, 160 KiB [D]"),
        ),
    },
    source: MediaSource::User,
    ev: Ev::d(
        "design:architecture: the mask ROM is in no package (the folder's firmware.dsp, census:dct3); the slot runs its own \
         code only where the person supplies it -- the medium the catalogue's offer reads, mad.dsp.rom",
    ),
};

/// The media slots.
pub static MEDIA: [&MediaSlot; 3] = [&NOR, &EEPROM, &DSP_ROM];

/// G502, the 26 MHz VCTCXO: the reference, as on the DCT-4 boards; HAGAR divides it to the 13 MHz system clock.
static VCTCXO: Clock = Clock {
    id: "vctcxo",
    role: ClockRole::Reference,
    hz: Fact::c(
        26_000_000,
        folder!(
            "silicon.clocks: 'VCTCXO 26 MHz G502'; the 13 MHz system clock 'made by a divide-by-2 inside the HAGAR RF \
             ASIC from the 26 MHz VCXO' (the system chapter p. 29)"
        ),
    ),
    source: ClockSource::Crystal,
};

/// B200, the 32.768 kHz crystal CCONT runs the sleep clock and the RTC on.
static SLEEPCLK: Clock = Clock {
    id: "sleepclk",
    role: ClockRole::Sleep,
    hz: Fact::c(
        32_768,
        folder!("silicon.clocks: '32 kHz sleep clock from CCONT (crystal 32.768 kHz, B200), also the RTC's time base'"),
    ),
    source: ClockSource::Crystal,
};

/// The clock graph.
static CLOCKS: ClockGraph = ClockGraph {
    master_hz: Fact::s(
        2_340_000_000,
        "design:architecture's base kept: 26 MHz is 90 ticks and the 13 MHz system clock 180; the DSP's 45.5 MHz (13 MHz x 7/2, \
         the folder's silicon.clocks) is 360/7 -- a rational domain (design:architecture) [D]; one step a DCT-3 \
         family's convention to set",
    ),
    clocks: &[&VCTCXO, &SLEEPCLK],
};

/// The board: the system/RF module (UP4 I-IV, UD4, UG4 on PCB UB4) as its parts lists fit it.
pub static NHM5: Board = Board {
    id: "nhm5",
    title: "Nokia 3310 (NHM-5) (a sketch)",
    hwid: Fact::Unknown(
        "DCT-3 names a module and a PCB version, not a HWID: modules UP4 I-IV, UD4, UG4 on PCB UB4 v08-v12 (the \
         folder's boards.engine, boards.hwid); a board key by module is design:part-substitution's (design:architecture)",
    ),
    nodes: &[&NODE],
    links: &[],
    clocks: &CLOCKS,
    bands: Fact::c(
        &[Band::Egsm900, Band::Dcs1800],
        folder!("identity.radio: 'dual band E-GSM 900 / GSM 1800' (the general chapter pp. 3, 8)"),
    ),
    step_node: &NODE,
    ui_node: &NODE,
    // no key set: the matrix's positions are not in the cells read; the power key is CCONT's (parts.keypad)
    keys: &Keypad::NONE,
    battery: None,
    draw_ma: Fact::Unknown("nothing measures it"),
    legality: &[],
    bulletins: &[],
    connectors: &[],
    poses: &[],
};

/// NHM-5, the Nokia 3310 (and 3315): one board sketched, never registered.
pub static PRODUCT: Product = Product {
    designator: "NHM-5",
    names: &["Nokia 3310", "Nokia 3315"],
    label: Fact::c(
        "DCT3",
        "the product catalog, its folder dct3/3310-nhm5, identity.label (its statements' label token)",
    ),
    parent: None,
    aliases: &[],
    boards: &[&NHM5],
    pairings: &[],
    builds: &[],
    variants: &[],
    reference_variant: None,
    default_skin: None,
    radio: Fact::c(&[RadioSystem::Gsm], folder!("summary.radio, identity.radio")),
    abilities: Abilities::unread("not read for this sketch"),
    legality: &[],
};
