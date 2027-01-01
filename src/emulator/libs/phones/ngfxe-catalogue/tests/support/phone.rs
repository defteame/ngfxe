// SPDX-License-Identifier: MPL-2.0

//! **A phone added** (the add-a-phone acceptance cases): `XX-4JX`, a product written as `cargo xtask new-product`
//! writes one and filled as the release phones' packages fill theirs, the 7250i's shape on a synthetic designator so it
//! is never the real phone. Three boards by HWID, each a revision key (`xx4jx-1040`, `xx4jx-1455`, `xx4jx-1465`), on
//! the 6610i's board literals (the three phones' parts are the 6610i's, byte for byte); the companion's interchangeable
//! alternate recorded on the board that brings it, not modelled (case 15); a combo's minimum software on the third
//! (`Legality::MinSw`, case 14); the 6610i's package rule (`SwTypeRule::FromImage`, the variant from the product file,
//! case 16); the pairing's DSP rule `All(Lle)` and the built-in landmark set by its key alone, no printed path (case
//! 18); no default skin (case 12); and one **verified** build whose DSP default is `Lle` (no override) and whose
//! program no stand-in admits (case 2): the 7250i 5.41's identity and program, its die a synthetic digest. Its boards'
//! machine digests are pinned in its family, as `new-product --pin` writes them (case 5).
//!
//! [`WITH_A_PHONE`] is the catalogue with it beside the `upp` family: the tests that hold a rule over every registered
//! product run the same rule over it, so a phone added edits no test code.

#![allow(dead_code)] // each test binary that includes this module reads part of it

use ngfxe_catalogue::Catalogue;
use ngfxe_desc::{
    Abilities, Board, Build, BuildIdentity, BuildKind, BuildPins, BuildStatus, Digest, DspDefaults, DspImpl, Ev, Fact,
    Family, FamilyStatus, FilePin, FirmwarePairing, HwidRange, ImageIdentity, ImageRole, ImageVersion, Legality,
    PackageForm, PackageRule, PartRef, ProcedureId, Product, RadioSystem, SetKey, SwTypeRule, VariantBy,
};
use ngfxe_parts::combo;
use ngfxe_products_upp::products::rm37::RM37;

/// The phone's designator: the 7250i's shape, never its name.
pub(crate) const DESIGNATOR: &str = "XX-4JX";

/// HWID 1040: the 6610i's board literals, as the three phones' packages start from them.
pub(crate) static XX4JX_1040: Board = Board {
    id: "xx4jx-1040",
    title: "a phone added (XX-4JX), HWID 1040",
    hwid: Fact::c(
        HwidRange::one("1040"),
        "survey:dossiers (the 7250i's first HWID, its shape)",
    ),
    ..RM37
};

/// HWID 1455: the power chip's interchangeable alternate recorded, not modelled: the board is modelled as the part it
/// names, and the alternate moves no machine.
pub(crate) static XX4JX_1455: Board = Board {
    id: "xx4jx-1455",
    title: "a phone added (XX-4JX), HWID 1455",
    hwid: Fact::c(HwidRange::one("1455"), "survey:dossiers"),
    bulletins: &[Ev::c(
        "survey:dossiers: from HWID 1455 the power chip may be 4376001, interchangeable with 4370825, whose \
         descriptor table is byte-identical: recorded as an alternate, answered as 4370825",
    )],
    ..RM37
};

/// HWID 1465: the combo 4347029, which needs MCU SW 4.63 or later.
pub(crate) static XX4JX_1465: Board = Board {
    id: "xx4jx-1465",
    title: "a phone added (XX-4JX), HWID 1465",
    hwid: Fact::c(HwidRange::one("1465"), "survey:dossiers"),
    legality: &[Legality::min_sw(
        ImageRole::Mcu,
        Some(PartRef::Mem(&combo::COMBO_4347029)),
        "4.63",
        Ev::c("survey:dossiers (the combo 4347029 needs MCU SW G4.63 or later)"),
    )],
    ..RM37
};

/// The 6610i's package rule (its SW type from the image's own test, the variant from the product file).
pub(crate) static PACKAGE: PackageRule = PackageRule {
    form: PackageForm::DataPackage,
    variant: VariantBy::ProductFile,
    sw_type: Some(SwTypeRule::FromImage),
    pm_sources: Fact::Unknown("not laid here"),
    made: Fact::Unknown("not laid here"),
    settings: None,
    first_start: None,
    loader: None,
    procedure: ProcedureId("dct4"),
    content_id: None,
    ev: Ev::c("survey:dossiers (RM-37's package rule with FromImage)"),
};

/// The verified build's program: the 7250i 5.41's, which no stand-in admits.
pub(crate) const PROGRAM: &str = "b38d01a04e47d07290ca77e6cd33263e7fdf5f42182128d7fab6b78ce9a64900";

/// What the verified build's die is made of.
pub(crate) static PINS: BuildPins = BuildPins {
    package: FilePin {
        name: "XX-4JX_dp.exe",
        digest: Digest {
            size: 1,
            sha256: "0101010101010101010101010101010101010101010101010101010101010101",
        },
    },
    variant_package: None,
    container: None,
    members: &[(ImageRole::Mcu, "xx4jx05.410")],
    pack_digests: &[],
    product_file: Some(FilePin {
        name: "XX4JX.PM",
        digest: Digest {
            size: 1,
            sha256: "0202020202020202020202020202020202020202020202020202020202020202",
        },
    }),
    mcu: Some(Digest {
        size: 6_279_409,
        sha256: "0303030303030303030303030303030303030303030303030303030303030303",
    }),
    board: &XX4JX_1040,
    settings: Fact::d(&[], "ngfxe:synthetic"),
    ev: Ev::c("a test's"),
};

/// MCU SW 05.41, verified, its DSP default its pairing's rule (`Lle`: no override) and its program one no stand-in
/// admits (add-a-phone case 2).
pub(crate) static V0541: Build = Build {
    id: "xx4jx-v0541",
    kind: BuildKind::Retail,
    title: "XX-4JX, MCU 05.41",
    identity: BuildIdentity::Images(&[ImageVersion::mcu(DESIGNATOR, 5, 41)]),
    variants: &[],
    content: None,
    pins: Some(&PINS),
    landmarks: None,
    dsp: None,
    dsp_programs: &[ngfxe_products_upp::shared::dsp::program(PROGRAM, 524_028)],
    accessory_ids: None,
    status: BuildStatus::Verified {
        die: "0404040404040404040404040404040404040404040404040404040404040404",
        shard: "tests/golden/scenarios/upp/rm37.json",
        bare_die: None,
        dsp: DspDefaults::All(DspImpl::Lle),
    },
    ev: Ev::c("a test's"),
};

/// The phone.
pub(crate) static PRODUCT: Product = Product {
    designator: DESIGNATOR,
    names: &["a phone added"],
    label: Fact::c("DCT-4", "a test's"),
    parent: None,
    aliases: &[],
    boards: &[&XX4JX_1040, &XX4JX_1455, &XX4JX_1465],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: DESIGNATOR,
        }],
        boards: &[&XX4JX_1040, &XX4JX_1455, &XX4JX_1465],
        package: Some(&PACKAGE),
        landmarks: Some(SetKey("dct4")),
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::d("a test's: what new-product writes (design:architecture)"),
    }],
    builds: &[&V0541],
    variants: &[],
    reference_variant: None,
    default_skin: None,
    radio: Fact::d(&[RadioSystem::Gsm, RadioSystem::Gprs], "a test's"),
    abilities: Abilities::unread("a test's"),
    legality: &[],
};

/// The twin's designator: a regional type that shares the phone's builds (`cargo xtask new-product XX-4JXT --parent
/// XX-4JX`; the 5100's `NPM-6X` beside `NPM-6`, add-a-phone case 13).
pub(crate) const TWIN: &str = "XX-4JXT";

/// The twin's one board: its own, a revision key of its own slug.
pub(crate) static XX4JXT_R1: Board = Board {
    id: "xx4jxt-r1",
    title: "a phone added's twin (XX-4JXT)",
    hwid: Fact::Unknown("a test's"),
    ..RM37
};

/// The twin, as `new-product --parent` writes it and its filler fills it: its parent, no build of its own, its own
/// board, and its own pairing whose MCU image spells the parent's designator.
pub(crate) static TWIN_PRODUCT: Product = Product {
    designator: TWIN,
    names: &["a phone added's twin"],
    label: Fact::c("DCT-4", "a test's"),
    parent: Some(&PRODUCT),
    aliases: &[],
    boards: &[&XX4JXT_R1],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: DESIGNATOR,
        }],
        boards: &[&XX4JXT_R1],
        package: Some(&PACKAGE),
        landmarks: Some(SetKey("dct4")),
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::d("a test's: what new-product --parent writes (design:architecture)"),
    }],
    builds: &[],
    variants: &[],
    reference_variant: None,
    default_skin: None,
    radio: Fact::d(&[RadioSystem::Gsm, RadioSystem::Gprs], "a test's"),
    abilities: Abilities::unread("a test's"),
    legality: &[],
};

/// Its boards' pins, the twin's among them, as `new-product --pin` records them: the 6610i's board's machine, which
/// none of the four moves (an id, a title, a HWID, a bulletin and a minimum reach no machine).
pub(crate) const PINS_TSV: &str = "# a phone added's boards' machine digests\nxx4jx-1040\t45596a3f696bf4a3\n\
                                   xx4jx-1455\t45596a3f696bf4a3\nxx4jx-1465\t45596a3f696bf4a3\n\
                                   xx4jxt-r1\t45596a3f696bf4a3\n";

/// The phone's family: the `upp` family's capabilities, its products the phone and its twin.
pub(crate) static FAMILY: Family = Family {
    name: "a phone added",
    products: &[&PRODUCT, &TWIN_PRODUCT],
    status: FamilyStatus::Supported,
    capabilities: ngfxe_products_upp::CAPABILITIES,
    machine_digests: &[ngfxe_desc::DigestPins::recorded(PINS_TSV)],
};

/// The catalogue with the phone and its twin beside the `upp` family.
pub(crate) static WITH_A_PHONE: Catalogue = Catalogue {
    families: &[&ngfxe_products_upp::FAMILY, &FAMILY],
};
