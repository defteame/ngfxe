// SPDX-License-Identifier: MPL-2.0

//! A BB5 sketch: the Nokia 5500 Sport (RM-86), a RAPGSM (an ARM926 and a Lead3 PH3) running S60 on the RAP alone, with
//! the Retu/Tahvo pair, a stacked 2 × 256 Mbit NOR + 256 Mbit DDR and a microSD card. Its build is one image on the
//! NOR, its partitions behind a table of contents (at 0x400, tagged "RAP3", on this phone's builds: the layout's place,
//! not the die's); its DSP's program is the DSP0 partition (`DspProgramHome::Partition`). BB5's master base is
//! 2.496 GHz.
//!
//! Sources: its level 3/4 parts list (the hardware matrix's 5500 row: exact descriptions, no part codes) and a reading
//! of its image, from this product's package, the only BB5 firmware read; its die's core and DSP from the product
//! catalog's RAPGSM folders. The images are plaintext, but every partition is certificate-signed and the unit's
//! security area is a credential only Nokia could mint. A faithful BB5 security model is out of scope
//! (`scope:bb5-security`), and nothing here models it.
//!
//! **What the types could not say**:
//! - The package's two NOR dies: a `MemPackage` holds one, so they are folded into one record.
//! - Where the table of contents sits: the build's layout, given only in the evidence text.

use ngfxe_desc::media::{MediaKind, MediaSlot, MediaSource};
use ngfxe_desc::soc::rap::RapPoint;
use ngfxe_desc::{
    Abilities, Attach, Board, Clock, ClockGraph, ClockRole, ClockSource, Companion, CompanionSetup, Ev, Fact, Fitment,
    ImageRole, Node, Part, PartRef, Product,
};
use ngfxe_parts::sketches::rap;

/// The matrix row every board fact below was read from.
const ROW: &str = "survey:boards (the hardware matrix's 5500 RM-86 row: the component parts list pp.27-40, \
                   ICs pp.33-34, 36)";

/// Why no setup of a BB5 companion is recorded.
const NO_SETUP: Ev = Ev::u(
    "no BB5 companion backend exists (ngfxe-pmic-retu and ngfxe-pmic-tahvo, design:architecture), so no setup of it has a \
     shape yet; survey:boards",
);

/// D3000, the stacked NOR + DDR, on the RAP's memory interface: its NOR side and its DRAM side, one point per die.
static D3000: Part = Part {
    refdes: Fact::c("D3000", ROW),
    fit: Fitment::One(PartRef::Mem(&rap::COMBO_2X256M_NOR_256M_DDR)),
    attach: &[Attach::Rap(RapPoint::MemNor), Attach::Rap(RapPoint::MemDram)],
    ev: Ev::c(ROW),
};

/// The node: RAPGSM V1.1 with Retu (the PMIC, first) and Tahvo.
pub static NODE: Node = Node {
    id: "rap",
    silicon: &rap::RAPGSM_V1_1,
    companions: &[
        Companion {
            part: &rap::RETU_3_02,
            setup: CompanionSetup::Unrecorded(NO_SETUP),
        },
        Companion {
            part: &rap::TAHVO_5_2_LF,
            setup: CompanionSetup::Unrecorded(NO_SETUP),
        },
    ],
    parts: &[&D3000],
    links: &[],
    lights: &[],
};

/// The NOR: the build's one image, partitions behind a table of contents where this build's layout puts it (a fact of
/// the layout, not the die, given in the evidence text).
pub static NOR: MediaSlot = MediaSlot {
    name: "nor",
    node: &NODE,
    kind: MediaKind::Parts(&[&D3000]),
    source: MediaSource::Build(ImageRole::Mcu),
    ev: Ev::c(
        "prior:work: the build is one image on NOR with a TOC at flash 0x400 tagged 'RAP3' -- MCUSW and \
         SOS+CORE1 (the EKA2 ROM at virtual 0xF80F1000), SOS+ISASW, DSP0, PMM, KEYS, PAPUBKEYS (prior:work); the \
         TOC at 0x400 the layout's place on these builds, one of ten over the library (census:bb5)",
    ),
};

/// The microSD card, X3200.
pub static CARD: MediaSlot = MediaSlot {
    name: "card",
    node: &NODE,
    kind: MediaKind::Card {
        at: Attach::Rap(RapPoint::Card),
    },
    source: MediaSource::Handset,
    ev: Ev::c("survey:boards (5500 RM-86: 'microSD conn (X3200)')"),
};

/// The media slots.
pub static MEDIA: [&MediaSlot; 2] = [&NOR, &CARD];

/// G7501, the 38.4 MHz VCTCXO: BB5's system clock.
static VCTCXO: Clock = Clock {
    id: "vctcxo",
    role: ClockRole::Reference,
    hz: Fact::c(
        38_400_000,
        "survey:boards (5500 RM-86: 'VCTCXO 38.4MHZ (G7501)'); prior:work (BB5's 38.4 MHz)",
    ),
    source: ClockSource::Crystal,
};

/// The clock graph: BB5's master base, a 38.4 MHz step of 65 ticks.
static CLOCKS: ClockGraph = ClockGraph {
    master_hz: Fact::d(
        2_496_000_000,
        "design:architecture (the TimeBase row, its base-clock rule): a BB5 board's base is 2.496 GHz, LCM(26 MHz, \
         38.4 MHz) -- the 38.4 MHz reference 65 ticks, the radio frame clocks whole --, the toy phone node's \
         (design:architecture) [D]; design:architecture's 2.34 GHz is 60.9375 ticks of 38.4 MHz",
    ),
    clocks: &[&VCTCXO],
};

/// The board.
pub static RM86: Board = Board {
    id: "rm86",
    title: "Nokia 5500 Sport (RM-86) (a sketch)",
    hwid: Fact::Unknown("the parts list read names no HWID (survey:boards, hwid_variants n/a)"),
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
    bulletins: &[],
    connectors: &[],
    poses: &[],
};

/// RM-86, the Nokia 5500 Sport: one board sketched, never registered.
pub static PRODUCT: Product = Product {
    designator: "RM-86",
    names: &["Nokia 5500 Sport"],
    label: Fact::c(
        "BB5.0",
        "the product catalog, its folder bb5/5500-sport-rm86, identity.label (its statements' label token)",
    ),
    parent: None,
    aliases: &[],
    boards: &[&RM86],
    pairings: &[],
    builds: &[],
    variants: &[],
    reference_variant: None,
    default_skin: None,
    radio: Fact::Unknown("not read for this sketch"),
    abilities: Abilities::unread("not read for this sketch"),
    legality: &[],
};
