// SPDX-License-Identifier: MPL-2.0

//! The 7710's builds: how one's package is read, the variant held, and what the die of 2.300 is made from.
//!
//! A 7710 is flashed with three files, named by its product code's file: the modem's image, and the application
//! engine's core and language variant. The user disk is a part of the core, not a file of its own as on the 9500. A
//! build's id has the modem's version, as every phone's; a person reads the engine's (04.10.0 beside 2.300), which goes
//! with it in the same package.

use ngfxe_desc::{
    AccessoryIdentity, AccessoryTable, Build, BuildIdentity, BuildKind, BuildPins, BuildStatus, ChipArea, CodeId,
    Digest, DspPlace, DspProgram, Ev, Fact, FilePin, ImageRole, ImageVersion, LoaderPin, MadeRecord, MailboxLayout,
    PackageForm, PackageRule, ProcedureId, SlotPath, SwVersion, Variant, VariantBy,
};
use ngfxe_parts::rx_tuning;

use super::profile;

/// What the 5.1 EMEA package says.
const PACKAGE_READ: &str = "ngfxe:ngfxe-fw extract of RM-12_DP_EMEA_v5.1.exe (its InstallShield set): RM_12.ini \
                            (ImageFile=?, AdspFile=?, AdspCPFile=?), 66 product codes' <code>.ini, each naming the \
                            modem's image and the engine's core and variant ([ProductInfo] McuSwId, AdspSwId, \
                            AdspCpId) by their whole file names [C:run]";

/// The catalog's row of the build.
const ROW: &str = folder!(
    "builds.yaml: the build da1d38aba98416e6815136d427070a9d26d0b7903cf158f218fbe7311befac20 (2.300, 08-06-05), its \
     modem's image rm12pr410002.300 (2,397,832 bytes), in three packages, RM-12_DP_EMEA_v5.1.exe (53,593,606 bytes) \
     the latest"
);

/// The package every file is taken from.
const EMEA_V5_1: FilePin = FilePin {
    name: "RM-12_DP_EMEA_v5.1.exe",
    digest: Digest {
        size: 53_593_606,
        sha256: "70c94ebe0fbc4820c555ad5e04efb4d4f96545e9052f8092c8643868e6b6bc7d",
    },
};

/// The flash loader the engine's DiskOnChip is written with: the chip maker's own, for this chip on an OMAP1510. The
/// phone's own package holds it, so no other phone's is asked for.
const LOADER: Fact<LoaderPin> = Fact::c(
    LoaderPin {
        packages: &[EMEA_V5_1],
        of: "Nokia 7710",
        members: &["OMAP1510_TOSHIBAMDOCG3_7.adl"],
        digest: Digest {
            size: 102_759,
            sha256: "33c963daa99eef00e08c19d27f4f8f5f3e53cc1ddef5dda7bc5eb3fbeb790435",
        },
        area: ChipArea {
            image: 0x02B0_0000,
            raw: 0x0550_0000,
        },
        elsewhere: &[],
    },
    "ngfxe:ngfxe-fw extract of RM-12_DP_EMEA_v5.1.exe: the member beside the product codes' files [C:run]; the chip's \
     division from the loader's record in the engine's core RM12mPR4.10.0.c1u, 43 MiB of images over 85 MiB of the \
     chip [C:fw]; the chip it writes is the one the engine starts from [C:run]",
);

/// The records the factory makes for the modem's permanent memory: the three bands' receive tuning its DSP needs, PM
/// record 1's subs 0, 4 and 8, made from the emulated board ([`rx_tuning`]), and record 4, the product profile
/// ([`profile`]).
static MADE: [MadeRecord; 6] = [
    rx_tuning::RX_TUNING[0],
    rx_tuning::RX_TUNING[1],
    rx_tuning::RX_TUNING[2],
    profile::PROFILE[0],
    profile::PROFILE[1],
    profile::PROFILE[2],
];

/// How a 7710's package is read: a Data Package whose product folder names three files per product code. The die is
/// laid by `dct4-ape`: the modem's image on its NOR, the engine's two files on its DiskOnChip, by the chip's own
/// loader.
///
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
        "ngfxe:the modem's 2.300 on an empty permanent memory [C:run]: it starts and searches every band, but its \
         receiver reads none of the cell's blocks; with the receive tuning's three records it reads 643 of 643, and \
         the phone is registered, calls and takes texts. They are RH-20's, for the same RF die, made from the \
         emulated board's model (rx_tuning), no phone's own [D]. Record 4, the product profile: \
         the items of rm12pr410002.300_default.pp, read item by item [C:fw]; the package names no profile for \
         product code 0630809, the file is the default by its name (profile) [D]",
    ),
    settings: None,
    first_start: Some(Fact::c(super::first_start::RM12_RULE, super::first_start::FIRST_START)),
    loader: Some(LOADER),
    procedure: ProcedureId("dct4-ape"),
    content_id: None,
    ev: Ev::c(PACKAGE_READ),
};

/// Euro 1: product codes 0519382 and 0630809, the engine's variant `RM12mPR4.10.0.V01` with English, French and
/// German. The reference variant.
///
/// It starts in English: the variant's list of languages marks it as the default (`Languages.txt`: `01,d`), and the
/// core's saved setting names none (`DispLang=0`) \[C:fw\].
pub static EURO_1: Variant = Variant {
    code: Fact::s(
        "0630809",
        "ngfxe:ngfxe-fw extract of RM-12_DP_EMEA_v5.1.exe: 0519382.ini and 0630809.ini ('Euro1') name \
         RM12mPR4.10.0.V01 [C:run]; chosen: the first in the package's own list of labels, rm_12lbl.ini [S]",
    ),
    group: Fact::c("Euro1", PACKAGE_READ),
    operator: None,
    packs: &[(
        ImageRole::Ape,
        Fact::c(
            "01",
            "ngfxe:ngfxe-fw extract of RM-12_DP_EMEA_v5.1.exe: 0630809.ini's AdspCpId RM12mPR4.10.0.V01, the file's \
             suffix [C:run]",
        ),
    )],
    version: None,
    ev: Ev::s(
        "ngfxe:ngfxe-fw extract of RM-12_DP_EMEA_v5.1.exe [C:run]; chosen: a Euro variant that starts in English, as \
         the other phones' references are",
    ),
};

/// What the die of 2.300 is made from: the 5.1 EMEA package, the modem's image and the engine's core and variant, in
/// the order the loader writes them.
static PINS_V2_300: BuildPins = BuildPins {
    package: EMEA_V5_1,
    variant_package: None,
    container: None,
    members: &[
        (ImageRole::Mcu, "rm12pr410002.300"),
        (ImageRole::Ape, "RM12mPR4.10.0.c1u"),
        (ImageRole::Ape, "RM12mPR4.10.0.V01"),
    ],
    pack_digests: &[
        Digest {
            size: 27_552_553,
            sha256: "5c218fe7797edc0cdfc5d5aa307c5aedbd1ce58240d6e9888866f2e9fb47296d",
        },
        Digest {
            size: 786_521,
            sha256: "4ae29f84d35f61d11a4cc97d2e1e493c38e7bcabab3bf71cad0dfd11dff77eff",
        },
    ],
    product_file: None,
    mcu: Some(Digest {
        size: 2_396_144,
        sha256: "da1d38aba98416e6815136d427070a9d26d0b7903cf158f218fbe7311befac20",
    }),
    board: &super::RM12_R1,
    settings: Fact::Unknown("nothing measures it: the factory writes no record of ngfxe's own on this build"),
    ev: Ev::c(ROW),
};

/// One row of the modem's accessory table.
const fn accessory(class: u8, ty: u8, version: u8) -> AccessoryIdentity {
    AccessoryIdentity { class, ty, version }
}

/// The accessories the modem's 2.300 knows on the Pop-Port's accessory line, 22 bytes a row as on the other UPP phones.
static ACCESSORY_IDS: AccessoryTable = AccessoryTable {
    ids: &[
        accessory(1, 1, 1),
        accessory(1, 2, 1),
        accessory(2, 0, 1),
        accessory(2, 1, 3),
        accessory(2, 1, 6),
        accessory(2, 1, 1),
        accessory(3, 0, 1),
        accessory(5, 0, 1),
        accessory(2, 2, 1),
        accessory(1, 3, 1),
    ],
    ev: Ev::c("survey:7710 (the modem software, V2.300: the table at `0x012439D6`, ten rows before its end) [C:fw]"),
};

/// The modem's 2.300 (dated 08-06-05) with the engine's 04.10.0 of 30-09-05: so say the modem image's identity block
/// and the core's `\System\Versions\sw.txt` (`V 04.10.0`) \[C:fw\]. `Bringup`: both processors start on the die its
/// pins give, the engine from its DiskOnChip, and the die `dct4-ape` r3 makes from them is pinned
/// (`tests/tests/omap1_factory.rs`) \[C:run: behaviour 41\].
pub static V2_300: Build = Build {
    id: "rm12-v02300",
    kind: BuildKind::Retail,
    title: "7710 RM-12, V 04.10.0",
    identity: BuildIdentity::WithEngine {
        images: &[ImageVersion {
            role: ImageRole::Mcu,
            designator: "RM-12",
            version: SwVersion::MajorMinor { major: 2, minor: 300 },
        }],
        engine: "04.10.0",
    },
    variants: &[&EURO_1],
    content: Some(&super::content::RM12_V2_300),
    pins: Some(&PINS_V2_300),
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
            CodeId::of_hex("ee8a0e81764ea05684f6c39cf84d81b7783deb16288e1b9d6d6ef98a6aa2a9ff"),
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
            "ngfxe:ngfxe-fw-mcu (`dsp::mailbox`): the MCU's MDI descriptor in this image, at 0x012396A0, names the \
             cursors at 0x050005DC-0x050005E2, the frame counter at 0x05000844 and ring sizes 250 and 500, the layout \
             of the 9500's modem [C:fw]; with it both sides take the other's messages [C:run]; the window as there \
             [D], the silicon's size [U]",
        ),
        ev: Ev::c(folder!(
            "builds.yaml: the modem image's one DSP program, which its die's one Lead3 runs [C:run]"
        )),
    }],
    accessory_ids: Some(&ACCESSORY_IDS),
    status: BuildStatus::Bringup {
        die: Some("47df76230024951483f5acafa5cc24c59e721263ded281fce2a12b19a9b2ddea"),
        bare_die: None,
        media: &[(
            "ape.nand",
            "a10f1f8f192f85395e4e6a0167d384faae26ebaa30d5014c41b35972cb572d1e",
        )],
    },
    ev: Ev::c(ROW),
};
