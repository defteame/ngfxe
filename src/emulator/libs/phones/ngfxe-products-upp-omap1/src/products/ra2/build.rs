// SPDX-License-Identifier: MPL-2.0

//! The 9500's builds: how one's package is read, the variants held, and what the die of 4.55.01 is made from.
//!
//! A 9500 is flashed with four files, named by its product code's file: the modem's image, and the application engine's
//! core, language variant and user disk. A build's id has the modem's version, as every phone's; a person reads the
//! engine's (05.22(07) beside 4.55.01), which goes with it in the same package.

use ngfxe_desc::{
    Build, BuildIdentity, BuildKind, BuildPins, BuildStatus, ChipArea, CodeId, Digest, DspPlace, DspProgram, Ev, Fact,
    FilePin, ImageRole, ImageVersion, LoaderPin, MadeRecord, MailboxLayout, PackageForm, PackageRule, ProcedureId,
    SlotPath, SwVersion, Variant, VariantBy,
};
use ngfxe_parts::rx_tuning;

use super::profile;

/// What the 44.0 EMEA package says.
const PACKAGE_READ: &str = "ngfxe:ngfxe-fw extract of RA-2_v_44.0_CCS_emea.exe (its InstallShield set, then its \
                            mcusw.dpc): RA_2.ini (ImageFile=none, AdspFile=?, AdspCpFile=?, AdspCp2File=?), 25 product \
                            codes' <code>.ini, 23 of them for 05.22(07), each naming the modem's image ([Flashing] \
                            ImageFile) and the engine's core, variant and user disk ([ProductInfo] AdspSwId, AdspCpId, \
                            AdspCp2Id) by their whole file names [C:run]";

/// The catalog's row of the build.
const ROW: &str = folder!(
    "builds.yaml: the build e58784048f26c913b9a0d99a0c2b1dc748ea5f86e4a2fe6777696bb63b2072be (4.55.01, 06-10-2005), its \
     modem's image RA2_5227.5501 (2,409,508 bytes), its packages RA-2_v_44.0_CCS_emea.exe (77,775,736 bytes) and \
     RA2_522.7_1.0.exe"
);

/// The flash loader the engine's DiskOnChip is written with: the chip maker's own, for this chip on an OMAP1510. No
/// 9500 package holds it: the flashing tool brings it. Two of the 9300's packages do, and the two phones' engines are
/// one design with one chip.
const LOADER: Fact<LoaderPin> = Fact::c(
    LoaderPin {
        packages: &[
            FilePin {
                name: "RAE-6_ccs_apac_dp_v_1_0_MCUSW4_53.exe",
                digest: Digest {
                    size: 40_502_189,
                    sha256: "98a67436254412b75e4c48736a9f36478b2ac47d1cf30acafceb628697b2cd4a",
                },
            },
            FilePin {
                name: "RAE-6_ccs_euro_dp_v_1_2_MCUSW4_53.exe",
                digest: Digest {
                    size: 70_791_435,
                    sha256: "958b142cb7ee2a2ec73c7ccdbf03ce7ef027d5adcc0b96718d7bcad49b79c4b4",
                },
            },
        ],
        of: "Nokia 9300",
        members: &["RAE6n4530.adl", "RAE6n4534.adl"],
        digest: Digest {
            size: 98_307,
            sha256: "6e007c3cd634f74313fcd7e49c85739e8cecc95964a17b5bcac801994461d643",
        },
        area: ChipArea {
            image: 0x0280_0000,
            raw: 0x0500_0000,
        },
        elsewhere: &[
            ("RA2_4441.352", "RA-2_dp_euro1_v_35_0_SW_04_44_01.exe"),
            ("RA2n4441.c01", "RA-2_dp_euro1_v_35_0_SW_04_44_01.exe"),
            ("RA2_4510.390", "RA-2_dp_emea_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.c01", "RA-2_dp_emea_v_42_0_SW_04_51_00.exe"),
            // the files of these names in the two packages 41.0 were made for another build of the version
            ("RA2n4510.l101", "RA-2_dp_apac_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l102", "RA-2_dp_apac_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l104", "RA-2_dp_apac_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l105", "RA-2_dp_apac_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l106", "RA-2_dp_apac_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l107", "RA-2_dp_emea_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l108", "RA-2_dp_emea_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l109", "RA-2_dp_emea_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l110", "RA-2_dp_emea_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l112", "RA-2_dp_emea_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l113", "RA-2_dp_emea_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l114", "RA-2_dp_emea_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l115", "RA-2_dp_emea_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l116", "RA-2_dp_emea_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l117", "RA-2_dp_emea_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l118", "RA-2_dp_emea_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l119", "RA-2_dp_emea_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l121", "RA-2_dp_emea_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l122", "RA-2_dp_emea_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l125", "RA-2_dp_emea_v_42_0_SW_04_51_00.exe"),
            ("RA2n4510.l129", "RA-2_dp_emea_v_42_0_SW_04_51_00.exe"),
            // named by version 43.0 of the package, whose successors name RA2_4515.3901 in its place
            ("RA2_4515.390", "RA-2_v_44.0_CCS_emea.exe"),
            ("RA2_5221.4900", "RA-2_v_43.0_CCS_MCU_5.22_emea.exe"),
            ("RA2n5221.c01", "RA-2_v_43.0_CCS_MCU_5.22_emea.exe"),
            ("RA2_5227.5501", "RA-2_v_44.0_CCS_emea.exe"),
            ("RA2n5227.c01", "RA-2_v_44.0_CCS_emea.exe"),
            ("RA2n6270.l01", "RA-2_EMEA_45.0_ccs.exe"),
            ("RA2n6270.u01", "RA-2_EMEA_45.0_ccs.exe"),
        ],
    },
    "ngfxe:ngfxe-fw extract of both packages: the member is the flashing tool's OMAP1510_TOSHIBAMDOCG3_7.adl, byte for \
     byte [C:run]; the chip's division from the loader's record in the engine's core RA2n5221.C01, 40 MiB of images \
     over 80 MiB of the chip [C:fw]; the chip it writes is the one the engine starts from [C:run]",
);

/// The records the factory makes for the modem's permanent memory: the three bands' receive tuning its DSP needs, PM
/// record 1's subs 0, 4 and 8, made from the emulated board ([`rx_tuning`]), and record 4, the product profile
/// ([`profile`]), by which the engine knows the phone's keyboard.
static MADE: [MadeRecord; 6] = [
    rx_tuning::RX_TUNING[0],
    rx_tuning::RX_TUNING[1],
    rx_tuning::RX_TUNING[2],
    profile::PROFILE[0],
    profile::PROFILE[1],
    profile::PROFILE[2],
];

/// How a 9500's package is read: a Data Package whose product folder names four files per product code. The die is laid
/// by `dct4-ape`: the modem's image on its NOR, the engine's three files on its DiskOnChip, by the chip's own loader.
/// The modem's permanent memory is given the records a phone gets at its making and does not write itself ([`MADE`]).
pub(super) static PACKAGE: PackageRule = PackageRule {
    form: PackageForm::DataPackage,
    variant: VariantBy::ProductFile,
    sw_type: None,
    pm_sources: Fact::Unknown(
        "dct4-ape lays its die from the installer and the loader alone and reads no product file: whether the phone \
         would take one's records is not tried",
    ),
    made: Fact::d(
        &MADE,
        "ngfxe:the die of 4.55.01, both processors running [C:run]: on an empty permanent memory the modem starts, \
         but its receiver reads one good block of the cell's five and the phone finds no network; with the receive \
         tuning's three records it is registered on the default cell 7 s after its phone part is switched on, takes a \
         text and rings. They are RH-20's, for the same RF die, made from the emulated board's model (rx_tuning), no \
         phone's own [D]. Record 4, the product profile: the items of RA2nxxxx.P01.pp, which the package names for \
         product code 0516733, read item by item [C:fw], but the keyboard's, which is the drawn phone's (profile) [D]",
    ),
    settings: None,
    first_start: Some(Fact::c(super::first_start::RA2_RULE, super::first_start::FIRST_START)),
    loader: Some(LOADER),
    procedure: ProcedureId("dct4-ape"),
    content_id: None,
    ev: Ev::c(PACKAGE_READ),
};

/// Euro English: product codes 0516733 and 0516926 (South Africa), the engine's variant `RA2n5227.l01` and its user
/// disk `RA2n5227.u01`. The reference variant.
///
/// It starts in English: its partition 3 is `001V`, Symbian's language 1, and the loader starts partition 3 of a phone
/// whose modem's permanent memory names no language, as a new one's. Its second language, partition `0x21`, is `018V`,
/// Dutch. 272 of its 276 default resources are byte for byte the English ones (`.r01`) of the variant `.l18` \[C:fw\].
pub static EURO_ENGLISH: Variant = Variant {
    code: Fact::s(
        "0516733",
        "ngfxe:ngfxe-fw extract of RA-2_v_44.0_CCS_emea.exe: 0516733.ini ('Euro English') and 0516926.ini \
         ('Euro-english - SA') name RA2n5227.l01 and RA2n5227.u01 [C:run]; chosen: the lower of the two [S]",
    ),
    group: Fact::c("Euro English", PACKAGE_READ),
    operator: None,
    packs: &[(
        ImageRole::Ape,
        Fact::c(
            "01",
            "ngfxe:ngfxe-fw extract of RA-2_v_44.0_CCS_emea.exe: 0516733.ini's AdspCpId RA2n5227.l01 and AdspCp2Id \
             RA2n5227.u01, the two files' suffix [C:run]",
        ),
    )],
    version: None,
    ev: Ev::s(
        "ngfxe:ngfxe-fw extract of RA-2_v_44.0_CCS_emea.exe [C:run]; chosen: a Euro variant, as the other phones' \
         references are, the one with the lowest product code",
    ),
};

/// What the die of 4.55.01 is made from: the 44.0 EMEA package, the modem's image and the engine's core, variant and
/// user disk, in the order the loader writes them.
static PINS_V4_55_01: BuildPins = BuildPins {
    package: FilePin {
        name: "RA-2_v_44.0_CCS_emea.exe",
        digest: Digest {
            size: 77_775_736,
            sha256: "e8a495497bbe1591dbd1ec11650bcc63a69c0511496f75941ba9ea9e74b58054",
        },
    },
    variant_package: None,
    container: Some("mcusw.dpc"),
    members: &[
        (ImageRole::Mcu, "RA2_5227.5501"),
        (ImageRole::Ape, "RA2n5227.c01"),
        (ImageRole::Ape, "RA2n5227.l01"),
        (ImageRole::Ape, "RA2n5227.u01"),
    ],
    pack_digests: &[
        Digest {
            size: 32_080_057,
            sha256: "4f2c36514132f0f11c4b0cf50c29fde8285cba45d9b4446c09036b418ce40a9c",
        },
        Digest {
            size: 3_424_425,
            sha256: "c7bbcbcbd73e56931bc620bb4cdb9fb97b047dc04831267578af32419bbfe48b",
        },
        Digest {
            size: 229_433,
            sha256: "7703c295e7ce38b322016f56943ceeb2b53c86f6faa1563ccfa485cf26b57209",
        },
    ],
    product_file: None,
    mcu: Some(Digest {
        size: 2_407_820,
        sha256: "e58784048f26c913b9a0d99a0c2b1dc748ea5f86e4a2fe6777696bb63b2072be",
    }),
    board: &super::RA2_R1,
    settings: Fact::Unknown("nothing measures it: the factory writes no record of ngfxe's own on this build"),
    ev: Ev::c(ROW),
};

/// The modem's 4.55.01 (dated 06-10-2005) with the engine's 05.22(07) of 03-11-05: so say the headers of its images in
/// the core `RA2n5227.c01` (`001C03110505.22(07)`, at `0x4D` of the file) and in the variant `RA2n5227.l01` \[C:fw\].
/// `Bringup`: both processors start on the die its pins give, the engine from its DiskOnChip, and the die `dct4-ape` r3
/// makes from them is pinned (`tests/tests/omap1_factory.rs`) \[C:run: behaviour 41\].
pub static V4_55_01: Build = Build {
    id: "ra2-v4.55.01",
    kind: BuildKind::Retail,
    title: "9500 RA-2, V 05.22(07)",
    identity: BuildIdentity::WithEngine {
        images: &[ImageVersion {
            role: ImageRole::Mcu,
            designator: "RA-2",
            version: SwVersion::ShortDotted {
                major: 4,
                minor: 55,
                patch: 1,
                padded: true,
            },
        }],
        engine: "05.22(07)",
    },
    variants: &[&EURO_ENGLISH],
    content: Some(&super::content::RA2_V4_55_01),
    pins: Some(&PINS_V4_55_01),
    landmarks: None,
    dsp: None,
    dsp_programs: &[DspProgram {
        slot: SlotPath("cmt.dsp"),
        place: Fact::d(
            DspPlace {
                flash: 0x104,
                bytes: Some(589_564),
            },
            folder!("builds.yaml: the build's program at 0x01000104, 589,564 bytes, its end found by rule [D]"),
        ),
        code: Fact::d(
            CodeId::of_hex("27ca7ef9c6c416fbee50bf34c724e758cf83df34a9a858982bddb115455cc871"),
            "census:dct4: the library census's row of the build's decrypted modem image, the SHA-256 of the program's \
             bytes, its end found by rule [D]",
        ),
        mailbox: Fact::c(
            MailboxLayout {
                m2d_slots: 250,
                d2m_slots: 500,
                cursors: 0x5DC,
                frame_counter: 0x844,
                window: 0x9E4,
            },
            "ngfxe:ngfxe-fw-mcu (`dsp::mailbox`): the MCU's MDI descriptor in this image, at 0x0123CE3C, names the \
             cursors at 0x050005DC-0x050005E2, the frame counter at 0x05000844 and ring sizes 250 and 500, the later \
             DSP generation's layout [C:fw]; the DSP's program posts through that ring, its head at word 0x62F0, and \
             with this layout both sides take the other's messages [C:run]; the window: the first layout's 0x7F0 with \
             every cell after the rings 500 bytes on [D], the silicon's size [U]",
        ),
        ev: Ev::c(folder!(
            "builds.yaml: the modem image's one DSP program, which its die's one Lead3 runs [C:run]"
        )),
    }],
    accessory_ids: None,
    status: BuildStatus::Bringup {
        die: Some("b87a2776592c4eddc383f32b0fedc6dec39afe44ba8bb72754e834a0e1c526ec"),
        bare_die: None,
        media: &[(
            "ape.nand",
            "fdf4e754c3b0a1f70ef1eb32147480ec86234922a5025dd65bf32f8907aa9f71",
        )],
    },
    ev: Ev::c(ROW),
};
