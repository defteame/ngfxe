// SPDX-License-Identifier: MPL-2.0

//! The resolver's paths the registered catalogue cannot reach, on a synthetic catalogue: a pairing whose first board a
//! build is not legal on, a pairing none of whose boards admits the build, a catalogue inconsistency, the pinned buffer
//! sizes, and the rules no registered product carries (a product's HWID range and unsupported dies; the composition
//! rules). Expected texts are the resolver's refusal formats filled in by hand. And, on a catalogue of its own, one
//! build serving several products: the board's product chooses, else a product-type hint, else the resolution is
//! refused as ambiguous, naming every board; a build keyed by its main image; a twin sharing its parent's builds; an
//! alias read.

#![cfg(feature = "upp")] // the pinned entries are the upp family's

use ngfxe_catalogue::{CATALOGUE, Catalogue, FirmwareIdentity, RefusalKind, composition, legal};
use ngfxe_desc::companion::uem::UemSetup;
use ngfxe_desc::product::PARENT_DEPTH;
use ngfxe_desc::{
    Abilities, Alias, Board, Build, BuildIdentity, BuildKind, BuildPins, BuildStatus, ClockGraph, Companion,
    CompanionSetup, Component, Digest, DspDefaults, DspImpl, Ev, Fact, Family, FamilyStatus, FilePin, FirmwarePairing,
    HwidRange, ImageIdentity, ImageRole, ImageVersion, Legality, Node, PartRef, Product,
};
use ngfxe_parts::{panels, uem, upp};
use ngfxe_products_upp::shared::uem::{BACKUP_CHARGED, CHARGER_LEVELS, HEADSET_LEVELS};

#[path = "support/text.rs"]
mod text;

use text::told;

static SETUP: UemSetup = UemSetup {
    adc: &[],
    charger: CHARGER_LEVELS,
    headset: HEADSET_LEVELS,
    backup: BACKUP_CHARGED,
    lights: Fact::Unknown("synthetic"),
    thermometer: None,
    buzzer: None,
    fm_input: None,
    mic_gain: None,
    earpiece_below_db: None,
    volume: &[],
    scale: None,
    radio: &[],
};

static NODE_V35: Node = Node {
    id: "upp",
    silicon: &upp::UPP8M_V3_5,
    companions: &[Companion {
        part: &uem::UEMK_EDGE,
        setup: CompanionSetup::Uem(&SETUP),
    }],
    parts: &[],
    links: &[],
    lights: &[],
};

static NODE_V22: Node = Node {
    id: "upp",
    silicon: &upp::UPP8M_V2_2,
    companions: &[Companion {
        part: &uem::UEMK_4_4,
        setup: CompanionSetup::Uem(&SETUP),
    }],
    parts: &[],
    links: &[],
    lights: &[],
};

static CLOCKS: ClockGraph = ClockGraph {
    master_hz: Fact::Unknown("synthetic"),
    clocks: &[],
};

const HWID_1234: Fact<HwidRange> = Fact::c(
    HwidRange {
        first: "1234",
        last: "1234",
    },
    "ngfxe:synthetic",
);
const MIN_502: &[Legality] = &[Legality::min_sw(ImageRole::Mcu, None, "5.02", Ev::c("a test bulletin"))];

static A: Board = Board {
    id: "syn-a",
    title: "a synthetic revision with a minimum",
    hwid: HWID_1234,
    nodes: &[&NODE_V35],
    links: &[],
    clocks: &CLOCKS,
    bands: Fact::Unknown("synthetic"),
    step_node: &NODE_V35,
    ui_node: &NODE_V35,
    keys: &ngfxe_desc::Keypad::NONE,
    battery: None,
    draw_ma: Fact::Unknown("synthetic"),
    legality: MIN_502,
    bulletins: &[],
    connectors: &[],
    poses: &[],
};

static B: Board = Board {
    id: "syn-b",
    title: "a synthetic revision on the v2.2 die",
    hwid: Fact::c(
        HwidRange {
            first: "1300",
            last: "1300",
        },
        "ngfxe:synthetic",
    ),
    nodes: &[&NODE_V22],
    links: &[],
    clocks: &CLOCKS,
    bands: Fact::Unknown("synthetic"),
    step_node: &NODE_V22,
    ui_node: &NODE_V22,
    keys: &ngfxe_desc::Keypad::NONE,
    battery: None,
    draw_ma: Fact::Unknown("synthetic"),
    legality: &[],
    bulletins: &[],
    connectors: &[],
    poses: &[],
};

static C: Board = Board {
    id: "syn-c",
    title: "a synthetic revision with no HWID",
    hwid: Fact::Unknown("synthetic"),
    nodes: &[&NODE_V35],
    links: &[],
    clocks: &CLOCKS,
    bands: Fact::Unknown("synthetic"),
    step_node: &NODE_V35,
    ui_node: &NODE_V35,
    keys: &ngfxe_desc::Keypad::NONE,
    battery: None,
    draw_ma: Fact::Unknown("synthetic"),
    legality: &[],
    bulletins: &[],
    connectors: &[],
    poses: &[],
};

static D: Board = Board {
    id: "syn-d",
    title: "a synthetic revision on the v2.2 die, in range",
    hwid: Fact::c(
        HwidRange {
            first: "1250",
            last: "1250",
        },
        "ngfxe:synthetic",
    ),
    nodes: &[&NODE_V22],
    links: &[],
    clocks: &CLOCKS,
    bands: Fact::Unknown("synthetic"),
    step_node: &NODE_V22,
    ui_node: &NODE_V22,
    keys: &ngfxe_desc::Keypad::NONE,
    battery: None,
    draw_ma: Fact::Unknown("synthetic"),
    legality: &[],
    bulletins: &[],
    connectors: &[],
    poses: &[],
};

/// Listed by a pairing, registered by no product.
static GHOST: Board = Board {
    id: "syn-ghost",
    title: "a board no product registers",
    hwid: Fact::Unknown("synthetic"),
    nodes: &[&NODE_V35],
    links: &[],
    clocks: &CLOCKS,
    bands: Fact::Unknown("synthetic"),
    step_node: &NODE_V35,
    ui_node: &NODE_V35,
    keys: &ngfxe_desc::Keypad::NONE,
    battery: None,
    draw_ma: Fact::Unknown("synthetic"),
    legality: &[],
    bulletins: &[],
    connectors: &[],
    poses: &[],
};

/// Registered by a product, listed by no pairing.
static ORPHAN: Board = Board {
    id: "syn-orphan",
    title: "a board no pairing lists",
    hwid: Fact::Unknown("synthetic"),
    nodes: &[&NODE_V35],
    links: &[],
    clocks: &CLOCKS,
    bands: Fact::Unknown("synthetic"),
    step_node: &NODE_V35,
    ui_node: &NODE_V35,
    keys: &ngfxe_desc::Keypad::NONE,
    battery: None,
    draw_ma: Fact::Unknown("synthetic"),
    legality: &[],
    bulletins: &[],
    connectors: &[],
    poses: &[],
};

static XX2: Product = Product {
    designator: "XX-2",
    names: &[],
    label: Fact::Unknown("a test product"),
    parent: None,
    aliases: &[],
    boards: &[&A, &B, &ORPHAN],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "XX-2",
        }],
        boards: &[&A, &B],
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
    radio: Fact::Unknown("synthetic"),
    abilities: Abilities::unread("synthetic"),
    legality: &[],
};

static XX3: Product = Product {
    designator: "XX-3",
    names: &[],
    label: Fact::Unknown("a test product"),
    parent: None,
    aliases: &[],
    boards: &[],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "XX-3",
        }],
        boards: &[&A],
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
    radio: Fact::Unknown("synthetic"),
    abilities: Abilities::unread("synthetic"),
    legality: &[],
};

static XX4: Product = Product {
    designator: "XX-4",
    names: &[],
    label: Fact::Unknown("a test product"),
    parent: None,
    aliases: &[],
    boards: &[],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "XX-4",
        }],
        boards: &[&GHOST],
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
    radio: Fact::Unknown("synthetic"),
    abilities: Abilities::unread("synthetic"),
    legality: &[],
};

static XX5: Product = Product {
    designator: "XX-5",
    names: &[],
    label: Fact::Unknown("a test product"),
    parent: None,
    aliases: &[],
    boards: &[&C, &D],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "XX-5",
        }],
        boards: &[&B, &C, &D, &A],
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
    radio: Fact::Unknown("synthetic"),
    abilities: Abilities::unread("synthetic"),
    legality: &[
        Legality::HwidRange {
            image: ImageRole::Mcu,
            range: HwidRange {
                first: "1200",
                last: "1299",
            },
            ev: Ev::c("the product bulletin"),
        },
        Legality::SoftwareUnsupportedDie {
            image: ImageRole::Mcu,
            die: &upp::UPP8M_V2_2,
            ev: Ev::c("the die bulletin"),
        },
    ],
};

/// A pairing without boards.
static XX6: Product = Product {
    designator: "XX-6",
    names: &[],
    label: Fact::Unknown("a test product"),
    parent: None,
    aliases: &[],
    boards: &[],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "XX-6",
        }],
        boards: &[],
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
    radio: Fact::Unknown("synthetic"),
    abilities: Abilities::unread("synthetic"),
    legality: &[],
};

static FAMILY: Family = Family {
    name: "synthetic",
    products: &[&XX2, &XX3, &XX4, &XX5, &XX6],
    status: FamilyStatus::Sketch,
    machine_digests: &[],
    capabilities: ngfxe_products_upp::CAPABILITIES,
};
static SYN: Catalogue = Catalogue { families: &[&FAMILY] };

fn ident<'a>(product: &'a str, version: Option<&'a str>) -> FirmwareIdentity<'a> {
    FirmwareIdentity {
        product: Some(product),
        version,
        product_type: None,
        key: None,
    }
}

#[test]
fn the_first_legal_board_of_the_pairing() {
    // syn-a needs 5.02: an older build falls through to syn-b, a newer one gets syn-a
    let r = SYN.resolve(&ident("XX-2", Some("4.00")), None).expect("resolves");
    assert_eq!(
        (r.board.id, r.silicon.id, r.companion.part.id),
        ("syn-b", "upp8m-v2.2", "uemk-4.4")
    );
    assert!(r.paired && !r.board_given);
    let r = SYN.resolve(&ident("XX-2", Some("6.00")), None).expect("resolves");
    assert_eq!(r.board.id, "syn-a");
    // --board does not waive the minimum
    let e = SYN
        .resolve(&ident("XX-2", Some("4.00")), Some("syn-a"))
        .expect_err("refused");
    assert_eq!(e.kind, RefusalKind::Illegal);
    assert_eq!(
        e.why,
        "board syn-a, HWID 1234 needs MCU SW 5.02 or later (a test bulletin); this build is V 4.00"
    );
}

#[test]
fn no_board_admits_the_build() {
    let e = SYN.resolve(&ident("XX-3", Some("4.00")), None).expect_err("refused");
    assert_eq!(e.kind, RefusalKind::Illegal);
    assert_eq!(
        e.why,
        "no board of product XX-3 admits V 4.00 -- board syn-a, HWID 1234 needs MCU SW 5.02 or later (a test \
         bulletin); this build is V 4.00"
    );
    let e = SYN.resolve(&ident("XX-3", None), None).expect_err("refused");
    assert_eq!(
        e.why,
        "no board of product XX-3 admits V (none) -- board syn-a needs MCU SW 5.02 or later (a test bulletin), and \
         this build's version '(none)' does not read as one"
    );
}

#[test]
fn an_inconsistent_catalogue_is_refused() {
    let e = SYN.resolve(&ident("XX-4", Some("1.00")), None).expect_err("refused");
    assert_eq!(e.kind, RefusalKind::Inconsistent);
    assert_eq!(
        e.why,
        "catalogue: product XX-4 pairs with board 'syn-ghost', which does not exist"
    );
    // a pairing with no board is UNSUPPORTED
    let e = SYN.resolve(&ident("XX-6", Some("1.00")), None).expect_err("refused");
    assert_eq!(e.kind, RefusalKind::NoPairing);
    assert_eq!(
        e.why,
        "no board is registered for product XX-6; name one with --board (--board list)"
    );
}

#[test]
fn the_product_rules() {
    // syn-b is outside the HWID range, syn-c has none, syn-d fits the unsupported die: syn-a is the first legal board
    let r = SYN.resolve(&ident("XX-5", Some("9.99")), None).expect("resolves");
    assert_eq!(r.board.id, "syn-a");
    let e = SYN
        .resolve(&ident("XX-5", Some("9.99")), Some("syn-b"))
        .expect_err("refused");
    assert_eq!(
        e.why,
        "board syn-b, HWID 1300, is outside the HWIDs 1200..1299 that XX-5 software runs on (the product bulletin)"
    );
    let e = SYN
        .resolve(&ident("XX-5", Some("9.99")), Some("syn-c"))
        .expect_err("refused");
    assert_eq!(
        e.why,
        "board syn-c documents no HWID, and XX-5 software runs only on HWIDs 1200..1299 (the product bulletin)"
    );
    let e = SYN
        .resolve(&ident("XX-5", Some("9.99")), Some("syn-d"))
        .expect_err("refused");
    assert_eq!(
        e.why,
        "XX-5 software does not support silicon upp8m-v2.2, which board syn-d fits (the die bulletin)"
    );
}

/// A 160-byte buffer: a pairing's board list longer than 159 bytes is cut there.
#[test]
fn the_board_list_of_a_refusal_is_cut_at_159_bytes() {
    static LONG: [Board; 8] = [
        long("syn-long-board-number-01-abcdefgh"),
        long("syn-long-board-number-02-abcdefgh"),
        long("syn-long-board-number-03-abcdefgh"),
        long("syn-long-board-number-04-abcdefgh"),
        long("syn-long-board-number-05-abcdefgh"),
        long("syn-long-board-number-06-abcdefgh"),
        long("syn-long-board-number-07-abcdefgh"),
        long("syn-long-board-number-08-abcdefgh"),
    ];
    const fn long(id: &'static str) -> Board {
        Board {
            id,
            title: "long",
            hwid: Fact::Unknown("synthetic"),
            nodes: &[],
            links: &[],
            clocks: &CLOCKS,
            bands: Fact::Unknown("synthetic"),
            step_node: &NODE_V35,
            ui_node: &NODE_V35,
            keys: &ngfxe_desc::Keypad::NONE,
            battery: None,
            draw_ma: Fact::Unknown("synthetic"),
            legality: &[],
            bulletins: &[],
            connectors: &[],
            poses: &[],
        }
    }
    static BOARDS: [&Board; 8] = [
        &LONG[0], &LONG[1], &LONG[2], &LONG[3], &LONG[4], &LONG[5], &LONG[6], &LONG[7],
    ];
    static P: FirmwarePairing = FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "XX-7",
        }],
        boards: &BOARDS,
        package: None,
        landmarks: None,
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::c("ngfxe:synthetic"),
    };
    let joined: Vec<&str> = LONG.iter().map(|b| b.id).collect();
    let joined = joined.join(", ");
    assert!(joined.len() > 159);
    let why = legal(&XX2, &P, Some("1.00"), &A).expect_err("refused");
    assert_eq!(
        why,
        format!(
            "XX-7 firmware does not run on board syn-a (a synthetic revision with a minimum): its boards are {}",
            &joined[..159]
        )
    );
    // and the whole reason is cut at 255 bytes (a 256-byte buffer)
    static WIDE: Board = Board {
        id: "syn-wide",
        title: "a title as long as a paragraph, to push the reason past the 256 bytes of the caller's buffer: \
                abcdefghijklmnopqrstuvwxyz abcdefghijklmnopqrstuvwxyz abcdefghijklmnopqrstuvwxyz",
        hwid: Fact::Unknown("synthetic"),
        nodes: &[],
        links: &[],
        clocks: &CLOCKS,
        bands: Fact::Unknown("synthetic"),
        step_node: &NODE_V35,
        ui_node: &NODE_V35,
        keys: &ngfxe_desc::Keypad::NONE,
        battery: None,
        draw_ma: Fact::Unknown("synthetic"),
        legality: &[],
        bulletins: &[],
        connectors: &[],
        poses: &[],
    };
    let why = legal(&XX2, &P, Some("1.00"), &WIDE).expect_err("refused");
    assert_eq!(why.len(), 255);
    assert!(why.starts_with("XX-7 firmware does not run on board syn-wide (a title as long as a paragraph"));
}

#[test]
fn board_list_of_minimums_and_orphans() {
    let list = SYN.board_list();
    // syn-a: legal for XX-2 (its default), XX-3 (its default) and XX-5, with its minimum; the products space-separated
    assert!(
        list.contains("  syn-a      a synthetic revision with a minimum\n"),
        "{list}"
    );
    assert!(
        list.contains(
            "             legal for: XX-2 (its default) XX-3 (its default) XX-5, MCU SW 5.02 or later (a test bulletin)\n"
        ),
        "{list}"
    );
    assert!(list.contains("  syn-orphan a board no pairing lists\n"), "{list}");
    assert!(
        list.contains("             legal for: no registered product\n"),
        "{list}"
    );
}

#[test]
fn composition_rules() {
    static PAIRED: Board = Board {
        id: "syn-paired",
        title: "a die that needs a companion it has",
        hwid: Fact::Unknown("synthetic"),
        nodes: &[&NODE_V35],
        links: &[],
        clocks: &CLOCKS,
        bands: Fact::Unknown("synthetic"),
        step_node: &NODE_V35,
        ui_node: &NODE_V35,
        keys: &ngfxe_desc::Keypad::NONE,
        battery: None,
        draw_ma: Fact::Unknown("synthetic"),
        legality: &[Legality::Pairing {
            a: Component::Silicon(&upp::UPP8M_V3_5),
            b: Component::Companion(&uem::UEMK_EDGE),
            ev: Ev::c("a pairing bulletin"),
        }],
        bulletins: &[],
        connectors: &[],
        poses: &[],
    };
    static UNPAIRED: Board = Board {
        id: "syn-unpaired",
        title: "a die without the companion it needs",
        hwid: Fact::Unknown("synthetic"),
        nodes: &[&NODE_V35],
        links: &[],
        clocks: &CLOCKS,
        bands: Fact::Unknown("synthetic"),
        step_node: &NODE_V35,
        ui_node: &NODE_V35,
        keys: &ngfxe_desc::Keypad::NONE,
        battery: None,
        draw_ma: Fact::Unknown("synthetic"),
        legality: &[Legality::Pairing {
            a: Component::Silicon(&upp::UPP8M_V3_5),
            b: Component::Companion(&uem::UEMK_4_4),
            ev: Ev::c("a pairing bulletin"),
        }],
        bulletins: &[],
        connectors: &[],
        poses: &[],
    };
    assert_eq!(composition(&PAIRED), Ok(()));
    assert_eq!(
        composition(&UNPAIRED),
        Err(String::from(
            "board syn-unpaired fits silicon upp8m-v3.5 without companion uemk-4.4 (a pairing bulletin)"
        ))
    );
    // a strap for a die the board does not fit (a part the node does not carry is not fitted: the rule holds)
    static STRAPPED: Board = Board {
        id: "syn-strap",
        title: "a strap without its die",
        hwid: Fact::Unknown("synthetic"),
        nodes: &[&NODE_V35],
        links: &[],
        clocks: &CLOCKS,
        bands: Fact::Unknown("synthetic"),
        step_node: &NODE_V35,
        ui_node: &NODE_V35,
        keys: &ngfxe_desc::Keypad::NONE,
        battery: None,
        draw_ma: Fact::Unknown("synthetic"),
        legality: &[Legality::Strap {
            strap: PartRef::Panel(&panels::X4),
            die: &upp::UPP8M_V2_2,
            ev: Ev::c("a strap bulletin"),
        }],
        bulletins: &[],
        connectors: &[],
        poses: &[],
    };
    assert_eq!(composition(&STRAPPED), Ok(()));
    // every registered board keeps its composition rules
    for b in CATALOGUE.boards() {
        assert_eq!(composition(b), Ok(()), "{}", b.id);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// One build, several products. No registered build serves two products and none has an alias, so the resolver's choice
// among the products a build serves is proven on a catalogue of its own: `XX-7`'s image is listed under three types,
// `XX-7`, `XX-8` (one build, one key, an id under each) and the twin `XX-7X`, which shares its parent's builds and
// nothing else; `XX-9` answers to the alias `XX-9A`.

/// The one node of the shared-build catalogue's boards.
static SHARED_NODES: [&Node; 1] = [&NODE_V35];

/// A board of the shared-build catalogue: one node, no minimum.
const fn shared_board(id: &'static str, title: &'static str) -> Board {
    Board {
        id,
        title,
        hwid: Fact::Unknown("synthetic"),
        nodes: &SHARED_NODES,
        links: &[],
        clocks: &CLOCKS,
        bands: Fact::Unknown("synthetic"),
        step_node: &NODE_V35,
        ui_node: &NODE_V35,
        keys: &ngfxe_desc::Keypad::NONE,
        battery: None,
        draw_ma: Fact::Unknown("synthetic"),
        legality: &[],
        bulletins: &[],
        connectors: &[],
        poses: &[],
    }
}

static E: Board = shared_board("syn-e", "XX-7's first revision");
static F: Board = shared_board("syn-f", "XX-7's second revision");
static G: Board = shared_board("syn-g", "XX-8's revision");
static H: Board = shared_board("syn-h", "the twin XX-7X's revision");
static I: Board = shared_board("syn-i", "XX-9's revision");

/// Two synthetic keys: what a plaintext main image's SHA-256 looks like.
const KEY_1: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const KEY_2: &str = "2222222222222222222222222222222222222222222222222222222222222222";

/// The pins of a synthetic build: its plaintext main image's digest (`key`), its die laid on `board`.
const fn pins(key: &'static str, board: &'static Board) -> BuildPins {
    const FILE: FilePin = FilePin {
        name: "synthetic",
        digest: Digest { size: 0, sha256: "" },
    };
    BuildPins {
        package: FILE,
        variant_package: None,
        container: None,
        members: &[],
        pack_digests: &[],
        product_file: Some(FILE),
        mcu: Some(Digest { size: 1, sha256: key }),
        board,
        settings: Fact::d(&[], "ngfxe:synthetic"),
        ev: Ev::c("ngfxe:synthetic"),
    }
}

static PINS_1: BuildPins = pins(KEY_1, &E);
static PINS_2: BuildPins = pins(KEY_2, &E);
static PINS_1_XX8: BuildPins = pins(KEY_1, &G);

/// `XX-7`'s image at MCU SW `major.minor`.
const fn image(major: u16, minor: u16) -> [ImageVersion; 1] {
    [ImageVersion::mcu("XX-7", major, minor)]
}

static IMAGE_100: [ImageVersion; 1] = image(1, 0);
static IMAGE_200: [ImageVersion; 1] = image(2, 0);

/// A synthetic build: its id, its image, its pins where it is keyed.
const fn shared_build(id: &'static str, images: &'static [ImageVersion], pins: Option<&'static BuildPins>) -> Build {
    Build {
        id,
        kind: BuildKind::Retail,
        title: id,
        identity: BuildIdentity::Images(images),
        variants: &[],
        content: None,
        pins,
        landmarks: None,
        dsp: None,
        dsp_programs: &[],
        accessory_ids: None,
        status: BuildStatus::Unverified,
        ev: Ev::c("ngfxe:synthetic"),
    }
}

/// Two builds spell 1.00 (a version does not identify a build); their keys tell them apart.
static XX7_100_A: Build = shared_build("xx7-v0100", &IMAGE_100, Some(&PINS_1));
static XX7_100_B: Build = shared_build("xx7-v0100-p22222222", &IMAGE_100, Some(&PINS_2));
static XX7_200: Build = shared_build("xx7-v0200", &IMAGE_200, None);
/// The build `XX7_100_A` is, listed under `XX-8` (one key, an id under each type).
static XX8_100: Build = shared_build("xx8-v0100", &IMAGE_100, Some(&PINS_1_XX8));

/// A pairing of `XX-7`'s image on `boards`, its DSP rule `dsp`.
const fn pairing_of_xx7(boards: &'static [&'static Board], dsp: DspImpl) -> FirmwarePairing {
    FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "XX-7",
        }],
        boards,
        package: None,
        landmarks: None,
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(dsp),
        ev: Ev::c("ngfxe:synthetic"),
    }
}

static XX7: Product = Product {
    designator: "XX-7",
    names: &[],
    label: Fact::Unknown("a test product"),
    parent: None,
    aliases: &[],
    boards: &[&E, &F],
    pairings: &[pairing_of_xx7(&[&E, &F], DspImpl::Lle)],
    builds: &[&XX7_100_A, &XX7_100_B, &XX7_200],
    variants: &[],
    reference_variant: None,
    default_skin: None,
    radio: Fact::Unknown("synthetic"),
    abilities: Abilities::unread("synthetic"),
    legality: &[],
};

/// Another type listing the same build: its pairing declares the DSP `Null` (what `declared_null` follows).
static XX8: Product = Product {
    designator: "XX-8",
    names: &[],
    label: Fact::Unknown("a test product"),
    parent: None,
    aliases: &[],
    boards: &[&G],
    pairings: &[pairing_of_xx7(&[&G], DspImpl::Null)],
    builds: &[&XX8_100],
    variants: &[],
    reference_variant: None,
    default_skin: None,
    radio: Fact::Unknown("synthetic"),
    abilities: Abilities::unread("synthetic"),
    legality: &[],
};

/// The twin: it shares `XX-7`'s builds and nothing else (its board and pairing are its own).
static XX7X: Product = Product {
    designator: "XX-7X",
    names: &[],
    label: Fact::Unknown("a test product"),
    parent: Some(&XX7),
    aliases: &[],
    boards: &[&H],
    pairings: &[pairing_of_xx7(&[&H], DspImpl::Lle)],
    builds: &[],
    variants: &[],
    reference_variant: None,
    default_skin: None,
    radio: Fact::Unknown("synthetic"),
    abilities: Abilities::unread("synthetic"),
    legality: &[],
};

/// A product whose images also spell `XX-9A`.
static XX9: Product = Product {
    designator: "XX-9",
    names: &[],
    label: Fact::Unknown("a test product"),
    parent: None,
    aliases: &[Alias {
        designator: "XX-9A",
        ev: Ev::c("ngfxe:synthetic"),
    }],
    boards: &[&I],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "XX-9",
        }],
        boards: &[&I],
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
    radio: Fact::Unknown("synthetic"),
    abilities: Abilities::unread("synthetic"),
    legality: &[],
};

static SHARED_FAMILY: Family = Family {
    name: "synthetic",
    products: &[&XX7, &XX8, &XX7X, &XX9],
    status: FamilyStatus::Sketch,
    machine_digests: &[],
    capabilities: ngfxe_products_upp::CAPABILITIES,
};
static SHARED: Catalogue = Catalogue {
    families: &[&SHARED_FAMILY],
};

/// The designators of the products `pairings_of` finds.
fn served(designator: &str) -> Vec<&'static str> {
    SHARED
        .pairings_of(designator)
        .iter()
        .map(|(p, _)| p.designator)
        .collect()
}

#[test]
fn a_build_serves_every_product_whose_pairing_or_alias_accepts_it() {
    assert_eq!(served("XX-7"), ["XX-7", "XX-8", "XX-7X"]);
    assert_eq!(served("XX-9"), ["XX-9"]);
    assert_eq!(served("XX-9A"), ["XX-9"]); // the alias
    assert!(served("XX-8").is_empty()); // no image spells the type's own designator
    // the reference products' builds serve one product each
    for designator in ["RH-20", "RM-37"] {
        let found: Vec<&str> = CATALOGUE
            .pairings_of(designator)
            .iter()
            .map(|(p, _)| p.designator)
            .collect();
        assert_eq!(found, [designator]);
    }
}

#[test]
fn with_nothing_to_say_which_the_resolution_is_ambiguous_naming_every_board() {
    let want = "XX-7 firmware is a build of products XX-7, XX-8 and XX-7X, and nothing says which it runs as; name its \
                board with --board: syn-e, syn-f (XX-7); syn-g (XX-8); syn-h (XX-7X)";
    for hint in [None, Some("XX-99"), Some("XX-9")] {
        let e = SHARED
            .resolve(&told("XX-7", "1.00", hint, None), None)
            .expect_err("refused");
        assert_eq!(
            (e.kind, e.kind.code(), e.why.as_str()),
            (RefusalKind::Ambiguous, "ERR_INVAL", want),
            "{hint:?}"
        );
    }
    // with an unknown board, the board is refused
    let e = SHARED
        .resolve(&told("XX-7", "1.00", None, None), Some("no-such-board"))
        .expect_err("refused");
    assert_eq!(e.kind, RefusalKind::NoSuchBoard);
}

#[test]
fn the_board_chooses_its_own_product_s_pairing() {
    for (board, product) in [
        ("syn-e", "XX-7"),
        ("syn-f", "XX-7"),
        ("syn-g", "XX-8"),
        ("syn-h", "XX-7X"),
    ] {
        // the board decides, whatever the hint says
        for hint in [None, Some("XX-8"), Some("XX-7X")] {
            let r = SHARED
                .resolve(&told("XX-7", "2.00", hint, None), Some(board))
                .expect("resolves");
            assert_eq!(
                (r.board.id, r.product.map(|p| p.designator), r.paired, r.board_given),
                (board, Some(product), true, true)
            );
            assert!(r.pairing.is_some_and(|f| f.runs_on(board)));
        }
    }
    // a board none of their pairings lists is illegal for each, and the refusal names all their boards
    let e = SHARED
        .resolve(&told("XX-7", "1.00", None, None), Some("syn-i"))
        .expect_err("refused");
    assert_eq!(e.kind, RefusalKind::Illegal);
    assert_eq!(
        e.why,
        "XX-7 firmware does not run on board syn-i (XX-9's revision): its boards are syn-e, syn-f, syn-g, syn-h"
    );
    // a hint naming one of them judges by that product's pairing alone
    let e = SHARED
        .resolve(&told("XX-7", "1.00", Some("XX-8"), None), Some("syn-i"))
        .expect_err("refused");
    assert_eq!(
        e.why,
        "XX-7 firmware does not run on board syn-i (XX-9's revision): its boards are syn-g"
    );
}

#[test]
fn a_product_type_hint_chooses_without_a_board() {
    for (hint, board, product) in [
        ("XX-7", "syn-e", "XX-7"),
        ("XX-8", "syn-g", "XX-8"),
        ("XX-7X", "syn-h", "XX-7X"),
    ] {
        let r = SHARED
            .resolve(&told("XX-7", "2.00", Some(hint), None), None)
            .expect("resolves");
        assert_eq!(
            (r.board.id, r.product.map(|p| p.designator), r.paired, r.board_given),
            (board, Some(product), true, false)
        );
    }
    // the alias: an image spelling `XX-9A` is XX-9's, one product, no hint needed
    let r = SHARED
        .resolve(&told("XX-9A", "1.00", None, None), None)
        .expect("resolves");
    assert_eq!((r.board.id, r.product.map(|p| p.designator)), ("syn-i", Some("XX-9")));
    // with one product a hint changes nothing, even one naming another product
    let r = SHARED
        .resolve(&told("XX-9", "1.00", Some("XX-7"), None), None)
        .expect("resolves");
    assert_eq!(r.product.map(|p| p.designator), Some("XX-9"));
}

#[test]
fn a_build_is_keyed_by_its_main_image_and_a_twin_shares_its_parent_s() {
    let build =
        |id: FirmwareIdentity<'_>, board: &str| SHARED.resolve(&id, Some(board)).expect("resolves").build.map(|b| b.id);
    // 1.00 names two builds of XX-7: by version alone, neither; by key, each
    assert_eq!(build(told("XX-7", "1.00", None, None), "syn-e"), None);
    assert_eq!(
        build(told("XX-7", "1.00", None, Some(KEY_1)), "syn-e"),
        Some("xx7-v0100")
    );
    assert_eq!(
        build(told("XX-7", "1.00", None, Some(KEY_2)), "syn-f"),
        Some("xx7-v0100-p22222222")
    );
    // a key no build of the product carries matches none, whatever the version
    let key_3 = "3333333333333333333333333333333333333333333333333333333333333333";
    assert_eq!(build(told("XX-7", "2.00", None, Some(key_3)), "syn-e"), None);
    assert_eq!(build(told("XX-7", "1.00", None, Some(key_3)), "syn-e"), None);
    // the other type's row of the same build
    assert_eq!(build(told("XX-7", "1.00", None, None), "syn-g"), Some("xx8-v0100"));
    assert_eq!(
        build(told("XX-7", "1.00", None, Some(KEY_1)), "syn-g"),
        Some("xx8-v0100")
    );
    assert_eq!(build(told("XX-7", "2.00", None, None), "syn-g"), None);
    // the twin shares its parent's builds: 2.00 by version, 1.00 by key
    assert_eq!(build(told("XX-7", "2.00", None, None), "syn-h"), Some("xx7-v0200"));
    assert_eq!(
        build(told("XX-7", "1.00", None, Some(KEY_2)), "syn-h"),
        Some("xx7-v0100-p22222222")
    );
    // and nothing else: its boards and its pairing are its own
    assert!(XX7X.boards.iter().all(|b| !XX7.boards.iter().any(|p| p.id == b.id)));
    let shared: Vec<&str> = XX7X.shared_builds().map(|b| b.id).collect();
    assert_eq!(shared, ["xx7-v0100", "xx7-v0100-p22222222", "xx7-v0200"]);
    // the catalogue's lookups: one key, an id under each type that lists it; a version naming two builds names none
    let keyed: Vec<(&str, &str)> = SHARED
        .builds_keyed(KEY_1)
        .iter()
        .map(|(p, b)| (p.designator, b.id))
        .collect();
    assert_eq!(keyed, [("XX-7", "xx7-v0100"), ("XX-8", "xx8-v0100")]);
    assert!(SHARED.build_of("XX-7", "1.00").is_none());
    let one = SHARED.build_of("XX-7", "2.00").map(|(p, b)| (p.designator, b.id));
    assert_eq!(one, Some(("XX-7", "xx7-v0200"))); // the parent's row, which the twin shares
}

#[test]
fn a_declared_null_follows_the_resolved_pairing() {
    let null = |board: &str| {
        let r = SHARED
            .resolve(&told("XX-7", "3.00", None, None), Some(board))
            .expect("resolves");
        ngfxe_catalogue::dsp::declared_null(r.board, r.build, r.pairing)
    };
    // XX-8's pairing declares the DSP `Null`; XX-7's, listed first, does not
    assert_eq!(null("syn-g"), ["upp.dsp"]);
    assert!(null("syn-e").is_empty());
    assert!(null("syn-h").is_empty());
}

/// Every product's parent is a registered product of its family and never itself, a chain of parents ends within
/// [`PARENT_DEPTH`], and the child's pairings accept the images its parent's builds spell.
fn parents_hold(catalogue: &Catalogue) {
    for family in catalogue.families {
        for p in family.products {
            let Some(parent) = p.parent else { continue };
            assert!(
                family.products.iter().any(|q| std::ptr::eq(*q, parent)),
                "{}: its parent {} is not of its family",
                p.designator,
                parent.designator
            );
            assert!(!std::ptr::eq(*p, parent), "{}", p.designator);
            let chain = std::iter::successors(p.parent, |q| q.parent)
                .take(PARENT_DEPTH + 1)
                .count();
            assert!(
                chain <= PARENT_DEPTH,
                "{}: a chain of parents past {PARENT_DEPTH}",
                p.designator
            );
            for b in parent.builds {
                let d = b.mcu_designator().expect("an MCU image");
                assert!(
                    catalogue.pairings_of(d).iter().any(|(q, _)| std::ptr::eq(*q, *p)),
                    "{}: no pairing of its accepts {}'s build {}",
                    p.designator,
                    parent.designator,
                    b.id
                );
            }
        }
    }
}

#[test]
fn a_parent_is_a_product_of_its_own_whose_builds_its_twin_accepts() {
    parents_hold(&SHARED);
    parents_hold(&CATALOGUE);
}
