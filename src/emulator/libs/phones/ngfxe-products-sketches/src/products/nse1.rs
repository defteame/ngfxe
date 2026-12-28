// SPDX-License-Identifier: MPL-2.0

//! A DCT-3 sketch: the Nokia 5110 (NSE-1), on MAD2, the two-board phones' ASIC, in two silicon sets by module, so two
//! boards: the UP8R module's MAD2 rom3 with CCONT 2F, COBBA_GJ b07 and PLUSSA, and the UP8P module's MAD2 rom4 v14 with
//! CCONT 2H, COBBA_GJ b09 and SUMMA v2. Both fit an 8 Mbit NOR at 0x200000, a 512 kbit SRAM, an 84 x 48 chip-on-glass
//! panel on the UI module and a separate 16 kbit serial EEPROM on MCU general-purpose pins, which the firmware drives
//! bit by bit. COBBA_GJ meets the die on a parallel bus (its radio data) beside a serial PCM link.
//!
//! Written from the product catalog's folder `dct3/5110-nse1` (the L3/L4 manual's Issue 2 of 1999-04: the system
//! chapter with MAD2's pin list and the six parts lists, the UI module chapter; and the census of its five builds),
//! each fact citing its cell. A board is one parts list: UP8R layout 15's (layouts 16 and 17 and UP8S layout 09 carry
//! the same rom3 set) and UP8P layout 01's (UP8S layout 16 carries the same rom4 set, its RF die not read). rom4 is the
//! only mask-ROM generation with a public dump, so the DSP's own code can run only on the second board, from the
//! person's dump.
//!
//! **What the types could not say**:
//! - The board is named by its module and layout, not a HWID; no board key names one.
//! - The power key, "a micro switch on ROW4, also wired to CCONT", is a key of two wires the key set can say, but its
//!   matrix column is not in the cells read and a `KeyWire::Matrix` has no unknown column, so no key set is written.
//! - CRFU1a, the UHF front end beside PLUSSA, is a second RF die with no second point.
//! - The MCU-DSP interface's name and the C54x megacell's map.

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
        concat!("the product catalog, its folder dct3/5110-nse1, ", $cell)
    };
}

/// Why no setup of CCONT is recorded.
const NO_SETUP: Ev = Ev::u(
    "no CCONT backend exists (ngfxe-pmic-ccont, at DCT-3's start), so no setup of it has a shape yet: \
     CompanionSetup::Ccont comes with it (design:architecture)",
);

// --- what both boards fit ------------------------------------------------------------------------------------------

/// D211, the flash, on the chip select ROM1SelX: one of two packages in the parts lists.
static D211: Part = Part {
    refdes: Fact::c(
        "D211",
        folder!("memory.flash: 'position D211 per the flash programming text' (p. 45)"),
    ),
    fit: Fitment::Alternatives {
        parts: &[PartRef::Mem(&mad::NOR_4340261), PartRef::Mem(&mad::NOR_4340377)],
        default: 0,
        ev: Ev::s(folder!(
            "memory.flash: the parts lists print 4340261 or 4340377, 8 Mbit each (the system chapter pp. 94, 108); a \
             machine fits the first [S]"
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
        "memory.flash: 'chip select ROM1SelX (ROM2SelX is an extra one); external address space 4 MB on MCUAd0-21, \
         16-bit data bus' (the system chapter pp. 39, 44)"
    )),
};

/// The SRAM, on the chip select RAMSelX.
static SRAM: Part = Part {
    refdes: Fact::Unknown("the parts list row gives the SRAM no position"),
    fit: Fitment::One(PartRef::Mem(&mad::SRAM_4340273)),
    attach: &[Attach::Mad(MadPoint::Sram {
        base: Fact::Unknown("no base address is printed, and the images are not read for one"),
    })],
    ev: Ev::c(folder!(
        "memory.ram: 'chip select RAMSelX; contents lost when VBB is switched off' (pp. 39, 44, 108)"
    )),
};

/// The serial EEPROM, on MAD2's general-purpose pins MCUGenIO0, 2 and 3.
static EEPROM_PART: Part = Part {
    refdes: Fact::Unknown("the parts lists give the EEPROM no position"),
    fit: Fitment::One(PartRef::Eeprom(&mad::EEPROM_4343280)),
    attach: &[Attach::Mad(MadPoint::Eeprom {
        genio: Fact::c(
            &[0, 2, 3],
            folder!(
                "memory.eeprom: 'on MAD2 general-purpose pins MCUGenIO0/2/3 (labelled EEPROM in the pin list)' (pp. 40, 43)"
            ),
        ),
    })],
    ev: Ev::c(folder!(
        "memory.eeprom: 'a separate serial EEPROM, accessed through a serial bus' holding the system and tuning \
         parameters, user settings, a scratch pad and the short code memory (p. 44); bit-banged, its bus (I2C) not \
         named [D]"
    )),
};

/// CHAPS: the charging switch on CCONT's charger control; a part on the companion's pins, at no point of the die.
static CHAPS: Part = Part {
    refdes: Fact::Unknown("the parts list row gives CHAPS no position"),
    fit: Fitment::One(PartRef::Charger(&mad::CHAPS_4370165)),
    attach: &[],
    ev: Ev::c(folder!(
        "silicon.pmic: 'CCONT provides ... the charger PWM; CHAPS is the charging switch and charges the RTC backup \
         battery' (pp. 12, 29, 46); no pin of the die is named for it"
    )),
};

/// The LCD module GD40 on the UI module: on MAD2's serial bus with its chip select, its command/data line on the
/// keypad's row 5 and its reset on MCUGenIO5.
static LCD: Part = Part {
    refdes: Fact::Unknown("the UI module chapter gives the LCD module no position"),
    fit: Fitment::One(PartRef::Panel(&mad::LCD_GD40)),
    attach: &[Attach::Mad(MadPoint::Lcd {
        reset_genio: Fact::c(
            5,
            folder!("parts.display: 'LCD reset on MCUGenIO5' (MAD2's pin list, pp. 36-37)"),
        ),
        cd: Fact::c(
            "Row5LCDCD",
            folder!("parts.display: 'on the MAD2 side: LCDCSX, Row5LCDCD' (pp. 36-37)"),
        ),
        view: Fact::d(
            LcdView {
                org_row: 0,
                org_col: 0,
                rows: 48,
                cols: 84,
            },
            folder!(
                "parts.display: an 84 x 48 full dot matrix on an 84 x 48 display RAM -- the glass shows it whole [D]"
            ),
        ),
    })],
    ev: Ev::c(folder!(
        "parts.display: 'module GD40 ... serial interface SCLK (max 4.0 MHz), SDA, LCDCDX (control/data), LCDCSX, \
         LCDRSTX' (the UI module chapter pp. 6-8)"
    )),
};

/// Why the RF die sits on the RF control bus: the folder names its PLLs, not the pins that program them.
const RF_EV: Ev = Ev::d(folder!(
    "silicon.rf: the PLL die of the module's RF section (the parts lists pp. 73, 107-108); that the MCU programs its \
     PLL over the MAD's serial bus is the one-board phones' statement for theirs, carried over [D]"
));

/// Where COBBA_GJ meets MAD2: its parallel bus for the radio's data, beside a serial PCM link.
const COBBA_LINK: &[Attach] = &[Attach::Mad(MadPoint::Codec {
    bus: Fact::c(
        CodecBus::Parallel,
        folder!(
            "silicon.companions: 'two interfaces to MAD2 - a parallel one for RF data (address, 12-bit data, read/write \
             and data-available strobes) and a serial PCM one' (pp. 13, 42, 45)"
        ),
    ),
})];

// --- UP8R: MAD2 rom3 -----------------------------------------------------------------------------------------------

/// COBBA_GJ b07 on MAD2's parallel bus and its serial PCM link.
static COBBA_B07: Part = Part {
    refdes: Fact::Unknown("the parts list row gives COBBA no position"),
    fit: Fitment::One(PartRef::Codec(&mad::COBBA_GJ_B07)),
    attach: COBBA_LINK,
    ev: Ev::c(folder!(
        "silicon.companions: 'Cobba_gj b07 TQFP64, code 4370317 (with Mad2 rom3)' (pp. 80, 101)"
    )),
};

/// PLUSSA, the rom3 lists' PLL die.
static PLUSSA: Part = Part {
    refdes: Fact::Unknown("the parts list row gives PLUSSA no position"),
    fit: Fitment::One(PartRef::Rf(&mad::PLUSSA_4370273)),
    attach: &[Attach::Mad(MadPoint::RfBus)],
    ev: RF_EV,
};

/// The UP8R module's node: MAD2 rom3 with CCONT 2F.
pub static NODE_UP8R: Node = Node {
    id: "mad",
    silicon: &mad::MAD2_ROM3,
    companions: &[Companion {
        part: &mad::CCONT_2F,
        setup: CompanionSetup::Unrecorded(NO_SETUP),
    }],
    parts: &[&D211, &SRAM, &EEPROM_PART, &COBBA_B07, &CHAPS, &LCD, &PLUSSA],
    links: &[],
    lights: &[],
};

// --- UP8P: MAD2 rom4 v14 -------------------------------------------------------------------------------------------

/// COBBA_GJ b09 on MAD2's parallel bus and its serial PCM link.
static COBBA_B09: Part = Part {
    refdes: Fact::Unknown("the parts list row gives COBBA no position"),
    fit: Fitment::One(PartRef::Codec(&mad::COBBA_GJ_B09)),
    attach: COBBA_LINK,
    ev: Ev::c(folder!(
        "silicon.companions: 'Cobba_gj b09 TQFP64, code 4370363 (with Mad2 rom4 v14)' (pp. 73, 108)"
    )),
};

/// SUMMA v2, the UP8P list's RF die in PLUSSA's place.
static SUMMA: Part = Part {
    refdes: Fact::Unknown("the parts list row gives SUMMA no position"),
    fit: Fitment::One(PartRef::Rf(&mad::SUMMA_V2_4370351)),
    attach: &[Attach::Mad(MadPoint::RfBus)],
    ev: RF_EV,
};

/// The UP8P module's node: MAD2 rom4 v14 with CCONT 2H.
pub static NODE_UP8P: Node = Node {
    id: "mad",
    silicon: &mad::MAD2_ROM4_V14,
    companions: &[Companion {
        part: &mad::CCONT_2H,
        setup: CompanionSetup::Unrecorded(NO_SETUP),
    }],
    parts: &[&D211, &SRAM, &EEPROM_PART, &COBBA_B09, &CHAPS, &LCD, &SUMMA],
    links: &[],
    lights: &[],
};

// --- the media ------------------------------------------------------------------------------------------------------

/// Why the NOR is the build's.
const NOR_EV: Ev = Ev::c(folder!(
    "firmware.layout: the MCU image laid from 0x200000, the language packs at 0x2B0000 (census:dct3); the \
     pack's own image beside the MCU's on one medium is design:media's to say"
));

/// Why the EEPROM is the handset's.
const EEPROM_EV: Ev = Ev::c(folder!(
    "memory.eeprom: the unit's system and tuning parameters, user settings, scratch pad and short code memory (p. 44); \
     memory.user_drive: 'user data is in the EEPROM'"
));

/// Why the DSP's mask ROM is the person's.
const DSP_ROM_EV: Ev = Ev::d(
    "design:architecture: the mask ROM is in no package (the folder's firmware.dsp, census:dct3); the slot runs its own \
     code only where the person supplies it -- the medium the catalogue's offer reads, mad.dsp.rom",
);

/// The UP8R board's NOR.
pub static NOR_UP8R: MediaSlot = MediaSlot {
    name: "nor",
    node: &NODE_UP8R,
    kind: MediaKind::Parts(&[&D211]),
    source: MediaSource::Build(ImageRole::Mcu),
    ev: NOR_EV,
};

/// The UP8R board's EEPROM: a separate part, kept per handset.
pub static EEPROM_UP8R: MediaSlot = MediaSlot {
    name: "eeprom",
    node: &NODE_UP8R,
    kind: MediaKind::Parts(&[&EEPROM_PART]),
    source: MediaSource::Handset,
    ev: EEPROM_EV,
};

/// The UP8R board's DSP mask ROM, rom3: no dump of it is known.
pub static DSP_ROM_UP8R: MediaSlot = MediaSlot {
    name: "dsp.rom",
    node: &NODE_UP8R,
    kind: MediaKind::OnDie {
        bytes: Fact::Unknown("rom3's size is in no document read"),
    },
    source: MediaSource::User,
    ev: DSP_ROM_EV,
};

/// The UP8R board's media slots.
pub static MEDIA_UP8R: [&MediaSlot; 3] = [&NOR_UP8R, &EEPROM_UP8R, &DSP_ROM_UP8R];

/// The UP8P board's NOR.
pub static NOR_UP8P: MediaSlot = MediaSlot {
    name: "nor",
    node: &NODE_UP8P,
    kind: MediaKind::Parts(&[&D211]),
    source: MediaSource::Build(ImageRole::Mcu),
    ev: NOR_EV,
};

/// The UP8P board's EEPROM.
pub static EEPROM_UP8P: MediaSlot = MediaSlot {
    name: "eeprom",
    node: &NODE_UP8P,
    kind: MediaKind::Parts(&[&EEPROM_PART]),
    source: MediaSource::Handset,
    ev: EEPROM_EV,
};

/// The UP8P board's DSP mask ROM, rom4: the only generation with a public dump.
pub static DSP_ROM_UP8P: MediaSlot = MediaSlot {
    name: "dsp.rom",
    node: &NODE_UP8P,
    kind: MediaKind::OnDie {
        bytes: Fact::Unknown(
            "rom4's size is in no document of the folder (the catalog's inventory gives 68 kW, read on other MAD2 \
             phones)",
        ),
    },
    source: MediaSource::User,
    ev: DSP_ROM_EV,
};

/// The UP8P board's media slots.
pub static MEDIA_UP8P: [&MediaSlot; 3] = [&NOR_UP8P, &EEPROM_UP8P, &DSP_ROM_UP8P];

// --- the boards -----------------------------------------------------------------------------------------------------

/// The 13 MHz VCTCXO: the reference and the system clock.
static VCTCXO: Clock = Clock {
    id: "vctcxo",
    role: ClockRole::Reference,
    hz: Fact::c(
        13_000_000,
        folder!(
            "silicon.clocks: '13 MHz system clock from the 13 MHz VCXO'; 'VCTCXO 13.0 MHz' in the parts list (pp. 35, 107)"
        ),
    ),
    source: ClockSource::Crystal,
};

/// The 32.768 kHz crystal CCONT runs the sleep clock and the RTC on.
static SLEEPCLK: Clock = Clock {
    id: "sleepclk",
    role: ClockRole::Sleep,
    hz: Fact::c(
        32_768,
        folder!(
            "silicon.clocks: '32 kHz sleep clock from CCONT, also the RTC's time base; crystal 32.768 kHz' (p. 35)"
        ),
    ),
    source: ClockSource::Crystal,
};

/// The clock graph.
static CLOCKS: ClockGraph = ClockGraph {
    master_hz: Fact::s(
        2_340_000_000,
        "design:architecture's base kept: the 13 MHz system clock is 180 ticks, the MCU's 6.5 MHz 360 and the DSP's 52 MHz 45 \
         (the folder's silicon.clocks) [D]; one step a DCT-3 family's convention to set",
    ),
    clocks: &[&VCTCXO, &SLEEPCLK],
};

/// Why a DCT-3 board has no HWID.
const NO_HWID: &str = "DCT-3 names a module and a layout, not a HWID (the folder's boards.hwid: six parts lists by \
                       module and layout); a board key by module is design:part-substitution's (design:architecture)";

/// The bands: GSM 900.
const BANDS: Fact<&[Band]> = Fact::d(
    &[Band::Pgsm900],
    folder!("identity.radio: 'GSM 900; GSM phase 2, power class 4' -- a 1998 phone's GSM 900, the primary band [D]"),
);

/// The UP8R module's board (parts list UP8R layout 15): MAD2 rom3, CCONT 2F, COBBA_GJ b07, PLUSSA.
pub static NSE1_UP8R: Board = Board {
    id: "nse1-up8r",
    title: "Nokia 5110 (NSE-1), module UP8R: MAD2 rom3 (a sketch)",
    hwid: Fact::Unknown(NO_HWID),
    nodes: &[&NODE_UP8R],
    links: &[],
    clocks: &CLOCKS,
    bands: BANDS,
    step_node: &NODE_UP8R,
    ui_node: &NODE_UP8R,
    // no key set: the power key's matrix column is not in the cells read
    keys: &Keypad::NONE,
    battery: None,
    draw_ma: Fact::Unknown("nothing measures it"),
    legality: &[],
    bulletins: &[],
    connectors: &[],
    poses: &[],
};

/// The UP8P module's board (parts list UP8P layout 01): MAD2 rom4 v14, CCONT 2H, COBBA_GJ b09, SUMMA v2.
pub static NSE1_UP8P: Board = Board {
    id: "nse1-up8p",
    title: "Nokia 5110 (NSE-1), module UP8P: MAD2 rom4 (a sketch)",
    hwid: Fact::Unknown(NO_HWID),
    nodes: &[&NODE_UP8P],
    links: &[],
    clocks: &CLOCKS,
    bands: BANDS,
    step_node: &NODE_UP8P,
    ui_node: &NODE_UP8P,
    // no key set: the power key's matrix column is not in the cells read
    keys: &Keypad::NONE,
    battery: None,
    draw_ma: Fact::Unknown("nothing measures it"),
    legality: &[],
    bulletins: &[],
    connectors: &[],
    poses: &[],
};

/// NSE-1, the Nokia 5110: two boards sketched, one per silicon set, never registered.
pub static PRODUCT: Product = Product {
    designator: "NSE-1",
    names: &["Nokia 5110"],
    label: Fact::c(
        "DCT3",
        "the product catalog, its folder dct3/5110-nse1, identity.label (its statements' label token)",
    ),
    parent: None,
    aliases: &[],
    boards: &[&NSE1_UP8R, &NSE1_UP8P],
    pairings: &[],
    builds: &[],
    variants: &[],
    reference_variant: None,
    default_skin: None,
    radio: Fact::c(&[RadioSystem::Gsm], folder!("summary.radio, identity.radio")),
    abilities: Abilities::unread("not read for this sketch"),
    legality: &[],
};
