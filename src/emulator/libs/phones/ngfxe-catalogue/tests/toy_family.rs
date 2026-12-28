// SPDX-License-Identifier: MPL-2.0

//! **A toy family resolves with `upp` off** (the seam's proof): what this build models is the union of the enabled
//! families' [`Capabilities`], data each family declares beside its products, so a family that shares a kind with
//! another (here the ARM7TDMI of the UPP line, which DCT-3's MAD dies carry too) is covered by its own row whatever
//! else the build enables, and nothing in the catalogue asks for a family's feature. The toy is a MAD-line phone of one
//! node (a die of its own, an ARM7TDMI and no DSP, a UEM-lineage companion) in a family of its own; its catalogue
//! resolves it, and the build's own catalogue refuses it.
//!
//! `cargo xtask check-features` runs this test with the catalogue's `upp` off (`--no-default-features`, the default
//! tier); the fast tier runs it with `upp` on.

use ngfxe_catalogue::{CATALOGUE, Catalogue, FirmwareIdentity, RefusalKind, modelled};
use ngfxe_desc::companion::uem::UemSetup;
use ngfxe_desc::soc::mad::MadRevFacts;
use ngfxe_desc::{
    Abilities, Board, Capabilities, ClockGraph, Companion, CompanionLineage, CompanionSetup, CoreFacts, CoreIds,
    CoreKind, DspDefaults, DspImpl, Endian, Ev, Fact, Family, FamilyStatus, FirmwarePairing, ImageIdentity, ImageRole,
    Keypad, ModelKey, Node, Product, SiliconRev, SocFacts, SocKind,
};
use ngfxe_parts::uem::UEMK_EDGE;
use ngfxe_products_upp::shared::uem::{BACKUP_CHARGED, CHARGER_LEVELS, HEADSET_LEVELS};

/// The toy's die: a MAD-line die of its own with the ARM7TDMI the UPP line's dies carry too.
static TOY_DIE: SiliconRev = SiliconRev {
    id: "toy-mad-v1",
    title: "a toy MAD-line die",
    soc: SocKind::Mad,
    marking: Fact::Unknown("a toy"),
    nokia_code: Fact::Unknown("a toy"),
    process: Fact::Unknown("a toy"),
    package: Fact::Unknown("a toy"),
    cores: &[CoreFacts {
        kind: Fact::c(CoreKind::Arm7tdmi, "ngfxe:synthetic"),
        endian: Fact::c(Endian::Be32, "ngfxe:synthetic"),
        ids: CoreIds::None,
    }],
    dsps: &[],
    facts: SocFacts::Mad(MadRevFacts {
        blocks: Fact::Unknown("a toy"),
        ext_bytes: Fact::Unknown("a toy"),
        irq_lines: Fact::Unknown("a toy"),
    }),
};

/// The toy's companion setup (the UEM lineage's shape, the upp family's levels borrowed).
static SETUP: UemSetup = UemSetup {
    adc: &[],
    charger: CHARGER_LEVELS,
    headset: HEADSET_LEVELS,
    backup: BACKUP_CHARGED,
    lights: Fact::Unknown("a toy"),
    thermometer: None,
    buzzer: None,
    fm_input: None,
    mic_gain: None,
    earpiece_below_db: None,
    volume: &[],
    scale: None,
    radio: &[],
};

static NODE: Node = Node {
    id: "mad",
    silicon: &TOY_DIE,
    companions: &[Companion {
        part: &UEMK_EDGE,
        setup: CompanionSetup::Uem(&SETUP),
    }],
    parts: &[],
    links: &[],
    lights: &[],
};

static CLOCKS: ClockGraph = ClockGraph {
    master_hz: Fact::Unknown("a toy"),
    clocks: &[],
};

static BOARD: Board = Board {
    id: "toy-1",
    title: "a toy phone of the toy family",
    hwid: Fact::Unknown("a toy"),
    nodes: &[&NODE],
    links: &[],
    clocks: &CLOCKS,
    bands: Fact::Unknown("a toy"),
    step_node: &NODE,
    ui_node: &NODE,
    keys: &Keypad::NONE,
    battery: None,
    draw_ma: Fact::Unknown("a toy"),
    legality: &[],
    bulletins: &[],
    connectors: &[],
    poses: &[],
};

static PRODUCT: Product = Product {
    designator: "TOY-1",
    names: &["a toy"],
    label: Fact::Unknown("a toy"),
    parent: None,
    aliases: &[],
    boards: &[&BOARD],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "TOY-1",
        }],
        boards: &[&BOARD],
        package: None,
        landmarks: None,
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::c("ngfxe:synthetic"),
    }],
    builds: &[],
    variants: &[],
    reference_variant: None,
    default_skin: None,
    radio: Fact::Unknown("a toy"),
    abilities: Abilities::unread("a toy"),
    legality: &[],
};

/// What the toy family's crates would model: its line and its die, the ARM7TDMI, the UEM lineage and its model.
const TOY_CAPABILITIES: Capabilities = Capabilities {
    socs: &[SocKind::Mad],
    silicon: &["toy-mad-v1"],
    cores: &[(CoreKind::Arm7tdmi, Endian::Be32)],
    megacells: &[],
    dsps: &[],
    stand_ins: &[],
    companions: &[CompanionLineage::Uem],
    battery_charge: &[],
    models: &[ModelKey("uemk-edge")],
    bands: &[],
    procedures: &[],
    max_nodes: 1,
    ev: Ev::c("ngfxe:synthetic"),
};

static TOY: Family = Family {
    name: "toy",
    products: &[&PRODUCT],
    status: FamilyStatus::Bringup,
    machine_digests: &[],
    capabilities: TOY_CAPABILITIES,
};

/// The toy family alone: what a build of the toy family would enable.
static TOY_ONLY: Catalogue = Catalogue { families: &[&TOY] };

/// A family that runs the ARM7TDMI and nothing else: a core crate shared with another family.
static ARM: Family = Family {
    name: "a test's core",
    products: &[],
    status: FamilyStatus::Bringup,
    machine_digests: &[],
    capabilities: Capabilities {
        cores: &[(CoreKind::Arm7tdmi, Endian::Be32)],
        max_nodes: 1,
        ..Capabilities::NONE
    },
};

/// The toy family with no core crate of its own.
static TOY_NO_CORE: Family = Family {
    capabilities: Capabilities {
        cores: &[],
        ..TOY_CAPABILITIES
    },
    ..TOY
};

const IDENTITY: FirmwareIdentity<'static> = FirmwareIdentity {
    product: Some("TOY-1"),
    version: Some("1.00"),
    product_type: None,
    key: None,
};

/// The toy's catalogue resolves its board by the image's identity, and by `--board`, whatever this build enables.
#[test]
fn the_toy_family_resolves_its_board_whatever_the_build_enables() {
    let r = TOY_ONLY.resolve(&IDENTITY, None).expect("the toy resolves");
    assert_eq!((r.board.id, r.node.id, r.silicon.id), ("toy-1", "mad", "toy-mad-v1"));
    assert_eq!(TOY_ONLY.modelled(&BOARD), Ok(()));
    let named = TOY_ONLY.resolve(&IDENTITY, Some("toy-1")).expect("--board toy-1");
    assert_eq!(named.board.id, "toy-1");
}

/// The build's own catalogue has no family that builds the MAD line, so it refuses the toy: with `upp` on, the UPP
/// family's ARM7TDMI does not make a MAD die run.
#[test]
fn the_build_s_own_catalogue_refuses_the_toy_in_words() {
    let why = "board toy-1 (a toy phone of the toy family) cannot run in this build: its node 'mad' is MAD silicon \
               (toy-mad-v1), and no node crate models that SoC line";
    assert_eq!(modelled(&BOARD), Err(String::from(why)));
    let e = CATALOGUE.resolve(&IDENTITY, Some("toy-1")).expect_err("not registered");
    assert_eq!(e.kind, RefusalKind::NoSuchBoard, "{}", e.why);
}

/// A kind two families share is covered by either: the toy's core by a family that runs only it.
#[test]
fn a_core_two_families_share_is_answered_by_either() {
    static ALONE: Catalogue = Catalogue {
        families: &[&TOY_NO_CORE],
    };
    let alone = &ALONE;
    assert_eq!(
        alone.modelled(&BOARD),
        Err(String::from(
            "board toy-1 (a toy phone of the toy family) cannot run in this build: silicon toy-mad-v1 carries an \
             ARM7TDMI (BE-32) core, and no core crate runs it"
        ))
    );
    static SHARED: Catalogue = Catalogue {
        families: &[&TOY_NO_CORE, &ARM],
    };
    let shared = &SHARED;
    assert_eq!(shared.modelled(&BOARD), Ok(()));
    assert!(shared.resolve(&IDENTITY, None).is_ok());
}

/// A die of a modelled line that no node crate has a revision row for is refused for its die, never built as another
/// die of its line.
#[test]
fn a_die_with_no_revision_row_is_refused_for_its_die() {
    let rowless: &'static Family = Box::leak(Box::new(Family {
        capabilities: Capabilities {
            silicon: &["toy-mad-v2"],
            ..TOY_CAPABILITIES
        },
        ..TOY
    }));
    let catalogue = Catalogue {
        families: Box::leak(Box::new([rowless])),
    };
    let why = "board toy-1 (a toy phone of the toy family) cannot run in this build: its node 'mad' is MAD silicon, \
               and its die toy-mad-v1 has no block revision in this build";
    assert_eq!(catalogue.modelled(&BOARD), Err(String::from(why)));
    let e = catalogue.resolve(&IDENTITY, None).expect_err("refused");
    assert_eq!((e.kind, e.why.as_str()), (RefusalKind::Unmodelled, why));
}

/// With `upp` off the build enables no family: the catalogue is empty, and a UPP board is refused at its line, as every
/// line no enabled family builds is, never with a word about a feature.
#[cfg(not(feature = "upp"))]
#[test]
fn with_upp_off_the_build_enables_no_family() {
    use ngfxe_products_upp::products::rh20::RH20_0901;
    assert!(CATALOGUE.families.is_empty());
    assert_eq!(CATALOGUE.boards().count(), 0);
    assert_eq!(
        modelled(&RH20_0901),
        Err(String::from(
            "board rh20-0901 (Nokia 6220 (RH-20), HWID 0901) cannot run in this build: its node 'upp' is UPP silicon \
             (upp8m-v3.01b2), and no node crate models that SoC line"
        ))
    );
}
