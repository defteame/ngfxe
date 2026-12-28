// SPDX-License-Identifier: MPL-2.0

//! The WD2 sketch: the Nokia 6600 (NHL-10), HWID 8214. One node: UPP_WD2 v3.2, an MMU ARM9 (not measured on this die:
//! v3.2E's TI915T chosen \[S\], an ARM926EJ-S the other candidate) running little-endian beside one Lead3; four 64 Mbit
//! NOR dies, 128 Mbit of SDRAM and an MMC card.
//!
//! Sources: its level 3/4 parts list and three service bulletins (the hardware matrix's 6600 row) and a reading of its
//! image (NHL105530.C1). ngfxe's survey `survey:tiku-wd2` measured this product's 3.42.1 and 5.53 cores among seven
//! (the product catalog's data/dct4/6600-nhl10/); its results are written here and on the die: the SDRAM's base, the
//! core, the MDI with its API RAM and where the DSP's program starts. The PWB NH4_055 lists D100 twice (v2.4 "requires
//! R263 fitted, R264 removed", v3.2 "requires R264 fitted, R263 removed"), and the HWID 8214 bulletin makes v3.2 the
//! die; HWID 8414 then replaces the ST NOR dies with AMD ones, "NOT interchangeable". This board is v3.2 with ST dies.
//!
//! **What the types could not say**:
//! - The die is a fitment alternative on NH4_055, but a node holds one silicon revision.
//! - The strap that must match the die (R263/R264) has no part kind, so `Legality::Strap` cannot be written; two
//!   products' bulletins also disagree on its direction.
//! - The node's internal wiring is not read, and an empty `links` cannot say "unknown".
//! - No pairing is written: the image's identity is `sw.txt` plus an ISA banner, not a DCT-4 designator.

use ngfxe_desc::companion::uem::{ChargerLevels, HeadsetLevels, UemSetup};
use ngfxe_desc::media::{MediaKind, MediaSlot, MediaSource};
use ngfxe_desc::soc::wd2::Wd2Point;
use ngfxe_desc::{
    Abilities, Attach, Board, Clock, ClockGraph, ClockRole, ClockSource, Companion, CompanionSetup, Ev, Fact, Fitment,
    HwidRange, ImageRole, Node, Part, PartRef, Product,
};
use ngfxe_parts::sketches::wd2;
use ngfxe_parts::uem;

/// The matrix row every board fact below was read from.
const ROW: &str = "survey:boards (the hardware matrix's 6600 NHL-10 row: the parts list pp.20-21, 44-45; \
                   the HWID 8214, HWID 8414 and SDRAM bulletins)";

/// Which NOR die decodes at which bank: one die per chip select, not in reference order (the second bank is D316's,
/// the third D315's).
const BANKS: &str = "prior:work: the banks are the boot table's (flash 0x64C: 0, 0x02000000 with the \
                     PPM, 0x04000000, 0x06000000) [C]; one die per chip select by the schematics -- FLCS0X D314, \
                     FLCS1X D316, FLCS2X D315, FLCS3X D317 --, and the service manual's flashing log gives the same \
                     address ranges: 0x00xxxxxx D314, 0x02xxxxxx D316, 0x04xxxxxx D315, 0x06xxxxxx D317 [C] (the \
                     catalog's data/dct4/6600-nhl10/, memory.flash: the schematics pp.3-4, the baseband \
                     troubleshooting chapter p.9)";

/// D314, the first NOR die, on chip select 0.
static D314: Part = Part {
    refdes: Fact::c("D314", ROW),
    fit: Fitment::One(PartRef::Mem(&wd2::NOR_64M_ST)),
    attach: &[Attach::Wd2(Wd2Point::FlashBank {
        base: Fact::c(0x0000_0000, BANKS),
    })],
    ev: Ev::c(ROW),
};

/// D315, on chip select 2: the third bank.
static D315: Part = Part {
    refdes: Fact::c("D315", ROW),
    fit: Fitment::One(PartRef::Mem(&wd2::NOR_64M_ST)),
    attach: &[Attach::Wd2(Wd2Point::FlashBank {
        base: Fact::c(0x0400_0000, BANKS),
    })],
    ev: Ev::c(ROW),
};

/// D316, on chip select 1: the second bank, which holds the user's drive.
static D316: Part = Part {
    refdes: Fact::c("D316", ROW),
    fit: Fitment::One(PartRef::Mem(&wd2::NOR_64M_ST)),
    attach: &[Attach::Wd2(Wd2Point::FlashBank {
        base: Fact::c(0x0200_0000, BANKS),
    })],
    ev: Ev::c(ROW),
};

/// D317, on chip select 3.
static D317: Part = Part {
    refdes: Fact::c("D317", ROW),
    fit: Fitment::One(PartRef::Mem(&wd2::NOR_64M_ST)),
    attach: &[Attach::Wd2(Wd2Point::FlashBank {
        base: Fact::c(0x0600_0000, BANKS),
    })],
    ev: Ev::c(ROW),
};

/// D312, the SDRAM: 4341605, or its interchangeable successor 4347185.
static D312: Part = Part {
    refdes: Fact::c("D312", ROW),
    fit: Fitment::Alternatives {
        parts: &[PartRef::Mem(&wd2::SDRAM_4341605), PartRef::Mem(&wd2::SDRAM_4347185)],
        default: 0,
        ev: Ev::c(
            "survey:boards (the SDRAM bulletin: 4341605 superseded by 4347185, interchangeable; \
             the parts list's own part first)",
        ),
    },
    attach: &[Attach::Wd2(Wd2Point::Sdram {
        base: Fact::c(
            0x0A00_0000,
            "survey:tiku-wd2: the boot code's physical-map table has one RAM row, SDRAM at 0x0A000000, 16 MiB, \
             on this product's 3.42.1 and 5.53 images among five (the catalog's data/dct4/6600-nhl10/, \
             firmware.record); the other 16 MiB row, at 0x0D000000 (prior:work), is a device window",
        ),
    })],
    ev: Ev::c(ROW),
};

/// The board's UEMK setup: nothing is read, and the type admits a setup of unknown facts.
static UEM_SETUP: UemSetup = UemSetup {
    adc: &[],
    charger: ChargerLevels {
        vchar_in: Fact::Unknown("no firmware of this family has run: the charger thresholds are not read"),
        vchar_out: Fact::Unknown("no firmware of this family has run: the charger thresholds are not read"),
        ichar_on: Fact::Unknown("no firmware of this family has run: the charger thresholds are not read"),
        ichar_off: Fact::Unknown("no firmware of this family has run: the charger thresholds are not read"),
    },
    headset: HeadsetLevels {
        detect_in: Fact::Unknown("the accessory levels are not read"),
        detect_out: Fact::Unknown("the accessory levels are not read"),
        hook_open: Fact::Unknown("the accessory levels are not read"),
        hook_up: Fact::Unknown("the accessory levels are not read"),
        hook_down: Fact::Unknown("the accessory levels are not read"),
    },
    backup: Fact::Unknown("prior:work gives a backup cell of 20 h; what UEMStatusR shows for it is not read"),
    lights: Fact::Unknown("which UEM light output drives which LEDs is not read"),
    thermometer: None,
    buzzer: None,
    fm_input: None,
    mic_gain: None,
    earpiece_below_db: None,
    volume: &[],
    scale: None,
    radio: &[],
};

/// The node: UPP_WD2 v3.2 with UEMK 4.4, the companion part the RM-37 board fits (4370825, "UEMK 4.4 W-DOG ENA
/// TO21"), so the same literal.
pub static NODE: Node = Node {
    id: "wd2",
    silicon: &wd2::UPP_WD2_V3_2,
    companions: &[Companion {
        part: &uem::UEMK_4_4,
        setup: CompanionSetup::Uem(&UEM_SETUP),
    }],
    parts: &[&D314, &D315, &D316, &D317, &D312],
    links: &[],
    lights: &[],
};

/// The flash: one A2 file laid across the four dies in flash order. It holds the boot code, the plaintext EKA1 ROM, the
/// enciphered ISA window with the DSP's program at its start (the hardware deciphers it on fetch, so the factory lays
/// plaintext) and Bluetooth blobs.
pub static NOR: MediaSlot = MediaSlot {
    name: "nor",
    node: &NODE,
    kind: MediaKind::Parts(&[&D314, &D316, &D315, &D317]),
    source: MediaSource::Build(ImageRole::Mcu),
    ev: Ev::d(
        "prior:work: one A2 file with the boot code, the EKA1 ROM (flash 0, 0x01700000 bytes on this product), \
         the encrypted ISA window and the BT blobs (prior:work) [C]; the DSP's program at the window's start, flash \
         0xA000 (survey:tiku-wd2) [C]; laid across the dies in flash order -- D314, D316, D315, D317 \
         -- [D]",
    ),
};

/// The MMC card.
pub static MMC: MediaSlot = MediaSlot {
    name: "mmc",
    node: &NODE,
    kind: MediaKind::Card {
        at: Attach::Wd2(Wd2Point::Mmc),
    },
    source: MediaSource::Handset,
    ev: Ev::d(
        "prior:work: the top-level interrupt controller has an MMC source (measured on this product's image) \
         [C]; the family's mass storage is an MMC card [D]",
    ),
};

/// The media slots.
pub static MEDIA: [&MediaSlot; 2] = [&NOR, &MMC];

/// The reference: 26 MHz at reset release.
static REFERENCE: Clock = Clock {
    id: "reference",
    role: ClockRole::Reference,
    hz: Fact::c(
        26_000_000,
        "prior:work: the clock at reset release is 26 MHz on this product",
    ),
    source: ClockSource::Crystal,
};

/// The clock graph. The MCU runs at up to 104 MHz and the DSP at up to 117 MHz, PLL outputs set by a model.
static CLOCKS: ClockGraph = ClockGraph {
    master_hz: Fact::s(
        2_340_000_000,
        "design:architecture's UPP base kept: 26 MHz is 90 ticks and 117 MHz 20; the 104 MHz MCU (prior:work) is 22.5 -- \
         exact as a rational domain, not integral [D]",
    ),
    clocks: &[&REFERENCE],
};

/// The HWID 8214 bulletin.
const SB_8214: Ev = Ev::c(
    "survey:boards (the HWID 8214 bulletin: UPP_WD2 v2.x 4370943 -> v3.2 4377001; R263 removed, R264 \
     added, 'to set UPP core 1.5V (v2.x needs 1.8V core, v3.x needs 1.5V)')",
);

/// HWID 8214 up to the NOR change of HWID 8414.
pub static NHL10_8214: Board = Board {
    id: "nhl10-8214",
    title: "Nokia 6600 (NHL-10), HWID 8214 (a sketch)",
    hwid: Fact::d(
        HwidRange {
            first: "8214",
            last: "8413",
        },
        "survey:boards: the HWID 8214 bulletin moves to v3.2, the HWID 8414 one changes the NOR dies \
         [C]; the range between them [D]",
    ),
    nodes: &[&NODE],
    links: &[],
    clocks: &CLOCKS,
    bands: Fact::Unknown("not read for this sketch: its PA/FEM part is not named here"),
    step_node: &NODE,
    ui_node: &NODE,
    // no key set for this sketch
    keys: &ngfxe_desc::Keypad::NONE,
    battery: None,
    draw_ma: Fact::Unknown("nothing measures it"),
    legality: &[],
    bulletins: &[SB_8214],
    connectors: &[],
    poses: &[],
};

/// NHL-10, the Nokia 6600: one board sketched, never registered.
pub static PRODUCT: Product = Product {
    designator: "NHL-10",
    names: &["Nokia 6600"],
    label: Fact::c(
        "DCT-4",
        "the product catalog, its folder dct4/6600-nhl10, identity.label (its statements' label token)",
    ),
    parent: None,
    aliases: &[],
    boards: &[&NHL10_8214],
    pairings: &[],
    builds: &[],
    variants: &[],
    reference_variant: None,
    default_skin: None,
    radio: Fact::Unknown("not read for this sketch"),
    abilities: Abilities::unread("not read for this sketch"),
    legality: &[],
};
