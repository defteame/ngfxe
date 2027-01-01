// SPDX-License-Identifier: MPL-2.0

//! The global V 5.53.0 core and its Euro-A variant, from the two packages that hold them: the core's own package has
//! variants for Asia and the Pacific only, and the later one with Europe's has no core. Other cores from the same
//! release have their own keys.

use ngfxe_desc::{
    Build, BuildIdentity, BuildKind, BuildPins, BuildStatus, CodeId, Digest, DspPlace, DspProgram, Ev, Fact, FilePin,
    ImageRole, ImageVersion, MailboxLayout, PackageForm, PackageRule, ProcedureId, SlotPath, SwVersion, Variant,
    VariantBy,
};
use ngfxe_parts::rx_tuning;

const CORE: &str = "NHL105530.C1";
const VARIANT: &str = "NHL105530.02";
const BUILD: &str = "the product catalog, its folder dct4/6600-nhl10, builds.yaml (5.53.0 global core NHL105530.C1, \
                     key 43c7abce…, 30-12-04)";
const INI: &str = "survey:wd2-6600: the EUR 5.06 Data Package for V 5.53.0, NHL-10/0508522.ini (ImageFile, PpmId, Description) [C:fw]";
const INI_5_0: &str =
    "survey:wd2-6600: the EUR 5.0 Data Package for V 5.53.0, NHL-10/0514186.ini (ImageFile, PpmId, Description) [C:fw]";

pub(super) static PACKAGE: PackageRule = PackageRule {
    form: PackageForm::DataPackage,
    variant: VariantBy::ProductFile,
    sw_type: None,
    pm_sources: Fact::Unknown("the sources the phone starts from have not been verified"),
    made: Fact::d(
        &rx_tuning::mjoelner::RX_TUNING,
        "survey:wd2-6600: 5.53.0's DSP program steps the Mjoelner's gain by the same fifteen words as RH-19's (flash \
         0x13F2C) and starts from the same values 0x0945, 0xFE88 and 0x0C5A (flash 0xA720, 0xA726, 0x4C1C2) [C:fw], so \
         it takes RH-19's records, made from the emulated board's model (rx_tuning) [D]",
    ),
    settings: None,
    first_start: Some(Fact::c(
        crate::first_start::rule(&crate::first_start::NHL10),
        crate::first_start::FIRST_START,
    )),
    loader: None,
    procedure: ProcedureId("dct4-wd2"),
    content_id: None,
    ev: Ev::c(INI),
};

/// Euro-A: English, French and German. Use the lowest of its three product codes in the EUR 5.06 package.
pub static EURO_A: Variant = Variant {
    code: Fact::s(
        "0508522",
        "survey:wd2-6600: EUR 5.06 INI files 0508522, 0508523 and 0520734 name the same variant [C:fw]",
    ),
    group: Fact::c("Euro-A", INI),
    operator: None,
    packs: &[(ImageRole::Ppm, Fact::c("02", INI))],
    version: None,
    ev: Ev::c(INI),
};

/// India, A3. The reference variant until Euro-A: an image made then is named by it.
pub static INDIA: Variant = Variant {
    code: Fact::s(
        "0514186",
        "survey:wd2-6600: EUR 5.0 INI files 0514186, 0514187 and 0516497 name the same variant [C:fw]",
    ),
    group: Fact::c("India", INI_5_0),
    operator: None,
    packs: &[(ImageRole::Ppm, Fact::c("A3", INI_5_0))],
    version: None,
    ev: Ev::c(INI_5_0),
};

static PINS: BuildPins = BuildPins {
    package: FilePin {
        name: "NHL-10_dp_EUR_v_5_0_MCUSW5_53_0.exe",
        digest: Digest {
            size: 27_726_012,
            sha256: "9fc22709f74846b92a110d3c4d7b500db4995dc503524005f25c0237c110b5d6",
        },
    },
    variant_package: Some(FilePin {
        name: "NHL-10_dp_EUR_v_5_06_MCUSW5_53_0.exe",
        digest: Digest {
            size: 46_717_186,
            sha256: "cf4e4d7c44b10127f5ee7a5e87a9b643fb8f4e6ddc8723542bd7b036d8a60f91",
        },
    }),
    container: None,
    members: &[(ImageRole::Mcu, CORE), (ImageRole::Ppm, VARIANT)],
    pack_digests: &[Digest {
        size: 1_349_397,
        sha256: "301fff553373fe9cfb69670a37c18b2df54c77ef95dc7bc0cd3dfe74741d46b8",
    }],
    product_file: None,
    mcu: Some(Digest {
        size: 0x29_C000,
        sha256: "43c7abce4ce9cec9ae80dd201cbdc9f15c1651fee4a4a62276c0cd3487bf54ed",
    }),
    board: &super::NHL10_8414,
    settings: Fact::Unknown("the factory has not pinned the settings for this build"),
    ev: Ev::c(BUILD),
};

/// The global release dated 30 December 2004. `Bringup`: the die `dct4-wd2` r6 makes from its pins is pinned
/// (`tests/tests/wd2_factory.rs`) \[C:run: behaviour 44\]. No screen goldens are recorded yet.
pub static V5_53_0: Build = Build {
    id: "nhl10-v5.53.0",
    kind: BuildKind::Retail,
    title: "6600 NHL-10, V 5.53.0",
    identity: BuildIdentity::Images(&[ImageVersion {
        role: ImageRole::Mcu,
        designator: "NHL-10",
        version: SwVersion::ShortDotted {
            major: 5,
            minor: 53,
            patch: 0,
            padded: false,
        },
    }]),
    variants: &[&EURO_A, &INDIA],
    content: Some(&super::content::NHL10_5_53_0),
    pins: Some(&PINS),
    landmarks: None,
    dsp: None,
    dsp_programs: &[DspProgram {
        slot: SlotPath("wd2.dsp"),
        place: Fact::d(
            DspPlace {
                flash: 0xA000,
                bytes: Some(349_982),
            },
            BUILD,
        ),
        code: Fact::d(
            CodeId::of_hex("740f9bf2ef0f6fe088b6bd6e47ce8095fe5f52357e2fdf3ceb70d8b72d309767"),
            BUILD,
        ),
        ev: Ev::c("survey:wd2-6600: 5.53.0 DSP start at 0x5289D624 [C:fw], loading one Lead3 from flash 0xA000"),
        mailbox: Fact::s(
            MailboxLayout {
                m2d_slots: 250,
                d2m_slots: 250,
                cursors: 0x3E8,
                frame_counter: 0x650,
                window: 0x1000,
            },
            "survey:wd2-6600: 5.53.0 uses the same API RAM and doorbell as 4.0421.4 [C:fw]. Its ring layout stands in until measured",
        ),
    }],
    accessory_ids: None,
    status: BuildStatus::Bringup {
        die: Some("924f41880d3e894ea06fdd4e2d7dc37ed6ace2e32fd757365508094c5f2ef70d"),
        bare_die: None,
        media: &[],
    },
    ev: Ev::c(BUILD),
};
