// SPDX-License-Identifier: MPL-2.0

//! A one-node NAND BB5 sketch: the Nokia 5800 XpressMusic (RM-356), of the largest one-node class (RAPIDO YAWE on
//! MuxOneNAND). A RAPIDO YAWE V1.13 runs WCDMA, GSM/EDGE and S60 5th on one ARM11-class core, with AVILMAS and BETTY
//! (the later revisions of Retu's and Tahvo's lineages) on its CBUS. There is no NOR: one package holds 1 Gbit of DDR
//! and a 2 Gbit "M3" MuxOneNAND, the medium the die boots from and the build is laid on (its table of contents at
//! 0x80000). A 640 × 360 panel sits behind a display buffer the die feeds over ViSSI, and there is a microSD card.
//!
//! Written from the product catalog's folder `bb5/5800-xpressmusic-rm356` (depth full: the L3/L4 manual's issue 4
//! with the system module chapter and the variants' first pages; the schematics 1.0 and 2.0; the census of its 16
//! builds), each fact citing its cell.
//!
//! **What the types could not say**:
//! - The ARM1136 (no `CoreKind` for it) and the "UMA 2.5" DSP megacell (no `DspKind`).
//! - The DDR + MuxOneNAND package: two records at one position.
//! - Where the table of contents sits and the XSR layer under it: the layout's to say.
//! - The keys. There is no matrix: a few keys through an I/O expander on I²C, a resistive touch window and the power key
//!   on AVILMA's PWRONX. No `KeyWire` names a key behind a controller, and no key set holds a pointer.
//! - The I²C and SPI population, parts of no kind the sketches fit: the touch controller, the I/O expander, the
//!   sensors, the LED controller and the GPS on I²C; the camera processor and the WLAN module, which take their code
//!   from the host over SPI.
//! - The display buffer's chip, unnamed, and the TV-out's graphics engine.
//! - The companions' setups: no model of them exists.
//!
//! Nothing of BB5's security is written, a partition's name at most.

use ngfxe_desc::media::{MediaKind, MediaSlot, MediaSource};
use ngfxe_desc::soc::rap::RapPoint;
use ngfxe_desc::{
    Abilities, Attach, Band, Board, Clock, ClockGraph, ClockRole, ClockSource, Companion, CompanionSetup, Ev, Fact,
    Fitment, ImageRole, Keypad, Node, Part, PartRef, Product, RadioSystem,
};
use ngfxe_parts::sketches::rap;

/// A citation of this product's catalog folder at the cell `$cell`.
macro_rules! folder {
    ($cell:literal) => {
        concat!("the product catalog, its folder bb5/5800-xpressmusic-rm356, ", $cell)
    };
}

/// Why no setup of a BB5 companion is recorded.
const NO_SETUP: Ev = Ev::u(
    "no BB5 companion backend exists (ngfxe-pmic-retu and ngfxe-pmic-tahvo, at BB5's start; AVILMAS and BETTY their \
     revisions' rows), so no setup of it has a shape yet: design:architecture",
);

/// D3000's DDR die, on the die's memory interface.
static D3000_DDR: Part = Part {
    refdes: Fact::c("D3000", folder!("memory.nand_combo: 'one combo D3000'")),
    fit: Fitment::One(PartRef::Mem(&rap::COMBO_K5W2G1GACD_DDR)),
    attach: &[Attach::Rap(RapPoint::MemDram)],
    ev: Ev::c(folder!(
        "memory.nand_combo: 'one combo D3000 = 1 Gbit DDR + 2 Gbit M3 NAND; no internal mass memory' (the system chapter \
         pp. 211, 233) -- one package, two records: its MuxOneNAND die the next"
    )),
};

/// D3000's MuxOneNAND die: the medium the die boots from.
static D3000_ONENAND: Part = Part {
    refdes: Fact::c("D3000", folder!("memory.nand_combo: 'one combo D3000'")),
    fit: Fitment::One(PartRef::Nand(&rap::ONENAND_2G_K5W2G1GACD)),
    attach: &[Attach::Rap(RapPoint::MemNand)],
    ev: Ev::c(folder!(
        "memory.flash: \"2 Gbit 'M3' (MuxedMassMemory, NAND) inside the combo D3000 ... no NOR\"; silicon.family, 'by \
         the images: a cellular engine on MuxOneNAND, no application engine' (census:bb5)"
    )),
};

/// The display: the 640 × 360 panel behind its display buffer, which the die feeds over ViSSI and LoSSI.
static DISPLAY: Part = Part {
    refdes: Fact::Unknown("no parts list is read for this product: the display module's position is not"),
    fit: Fitment::One(PartRef::Panel(&rap::NHD_640X360)),
    attach: &[Attach::Rap(RapPoint::Vissi)],
    ev: Ev::c(folder!(
        "parts.display: 'the RAPIDO feeds an external display buffer with 8 Mbit display RAM over ViSSI-12 (image data; \
         nets DISPC_DATA_LCD0-17, HSYNC, VSYNC, PCLK) and LoSSI (commands); buffer to panel by CDP (Compact Display \
         Port)' (the system chapter pp. 225, 229-231)"
    )),
};

/// The node: RAPIDO YAWE V1.13 with AVILMAS (in Retu's role, first) and BETTY (in Tahvo's), both on its CBUS.
pub static NODE: Node = Node {
    id: "rap",
    silicon: &rap::RAPIDO_YAWE_V1_13,
    companions: &[
        Companion {
            part: &rap::AVILMAS_1,
            setup: CompanionSetup::Unrecorded(NO_SETUP),
        },
        Companion {
            part: &rap::BETTY_2,
            setup: CompanionSetup::Unrecorded(NO_SETUP),
        },
    ],
    parts: &[&D3000_DDR, &D3000_ONENAND, &DISPLAY],
    links: &[],
    lights: &[],
};

/// The MuxOneNAND, laid from the build's core image through its flash algorithm's translation layer.
pub static ONENAND: MediaSlot = MediaSlot {
    name: "onenand",
    node: &NODE,
    kind: MediaKind::Parts(&[&D3000_ONENAND]),
    source: MediaSource::Build(ImageRole::Mcu),
    ev: Ev::c(folder!(
        "firmware.layout: 'devices the blocks address: CMT MuxOneNAND; the table of contents at CMT 0x80000'; the \
         partitions ADA, RAP3NAND, SOS*DSP0, SOS*ISASW, SOS+CORE, SOS+ROFS1-3, SOS-USER ... written on it; 'flash \
         algorithms XSR 1.5' (census:bb5) -- the XSR layer and the table's place the layout's (design:media, design:factory-inputs)"
    )),
};

/// The microSD card, hot-swapped in X3200 on the die's MMC/SD interface.
pub static CARD: MediaSlot = MediaSlot {
    name: "card",
    node: &NODE,
    kind: MediaKind::Card {
        at: Attach::Rap(RapPoint::Card),
    },
    source: MediaSource::Handset,
    ev: Ev::c(folder!(
        "memory.card: 'microSD, hot swap, door switch ... on the RAPIDO's MMC/SD interface; reader X3200; support up to \
         16 GB' (the general chapter p. 18; the system chapter pp. 218, 240)"
    )),
};

/// The media slots.
pub static MEDIA: [&MediaSlot; 2] = [&ONENAND, &CARD];

/// G7501, the 38.4 MHz VCTCXO: BB5's RF and system clock.
static VCTCXO: Clock = Clock {
    id: "vctcxo",
    role: ClockRole::Reference,
    hz: Fact::c(
        38_400_000,
        folder!("silicon.clocks: '38.4 MHz RF clock from the VCTCXO G7501' (the system chapter p. 216)"),
    ),
    source: ClockSource::Crystal,
};

/// B2200, the 32.768 kHz crystal AVILMA runs the sleep clock and the RTC on.
static SLEEPCLK: Clock = Clock {
    id: "sleepclk",
    role: ClockRole::Sleep,
    hz: Fact::c(
        32_768,
        folder!("silicon.clocks: '32.768 kHz from AVILMA with the crystal B2200' (the system chapter pp. 216-217)"),
    ),
    source: ClockSource::Crystal,
};

/// The clock graph: BB5's master base.
static CLOCKS: ClockGraph = ClockGraph {
    master_hz: Fact::d(
        2_496_000_000,
        "design:architecture (the TimeBase row, its base-clock rule): a BB5 board's base is 2.496 GHz, LCM(26 MHz, \
         38.4 MHz) -- the 38.4 MHz reference 65 ticks, the radio frame clocks whole [D]",
    ),
    clocks: &[&VCTCXO, &SLEEPCLK],
};

/// The system/RF module 2JD.
pub static RM356: Board = Board {
    id: "rm356",
    title: "Nokia 5800 XpressMusic (RM-356) (a sketch)",
    hwid: Fact::Unknown(
        "'no HWID table in the documents read' (the folder's boards.hwid); the system/RF module 2JD (schematics for \
         2JD_08b and 2JD_11b)",
    ),
    nodes: &[&NODE],
    links: &[],
    clocks: &CLOCKS,
    bands: Fact::c(
        &[Band::Gsm850, Band::Egsm900, Band::Dcs1800, Band::Pcs1900],
        folder!("identity.radio: 'EGSM 850/900/1800/1900 + WCDMA 900/2100' (the general chapter pp. 17-19)"),
    ),
    step_node: &NODE,
    ui_node: &NODE,
    // no key set: no matrix -- keys through an I/O expander, a touch window, the power key on AVILMA (parts.keypad); a
    // key behind a controller has no key wire
    keys: &Keypad::NONE,
    battery: None,
    draw_ma: Fact::Unknown("nothing measures it"),
    legality: &[],
    bulletins: &[],
    connectors: &[],
    poses: &[],
};

/// RM-356, the Nokia 5800 XpressMusic: one board sketched, never registered.
pub static PRODUCT: Product = Product {
    designator: "RM-356",
    names: &["Nokia 5800 XpressMusic"],
    label: Fact::c(
        "BB5",
        "the product catalog, its folder bb5/5800-xpressmusic-rm356, identity.label ('In BB5, two main \
         clocks ...': its statements' label token)",
    ),
    parent: None,
    aliases: &[],
    boards: &[&RM356],
    pairings: &[],
    builds: &[],
    variants: &[],
    reference_variant: None,
    default_skin: None,
    radio: Fact::c(
        &[
            RadioSystem::Gsm,
            RadioSystem::Gprs,
            RadioSystem::Egprs,
            RadioSystem::Wcdma,
        ],
        folder!(
            "summary.radio, identity.radio: 'EGSM 850/900/1800/1900 + WCDMA 900/2100; HSDPA up to 3.6 Mbit/s; GPRS/EGPRS \
             class B MSC 32' (the general chapter pp. 17-19)"
        ),
    ),
    abilities: Abilities::unread("not read for this sketch"),
    legality: &[],
};
