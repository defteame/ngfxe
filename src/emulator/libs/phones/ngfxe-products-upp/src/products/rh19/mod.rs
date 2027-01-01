// SPDX-License-Identifier: MPL-2.0

//! RH-19 (Nokia 3100, Nokia 3120): one board and the pairing its builds run under, written from the 6610i's literals
//! with the 3100's citations (the product catalog's folder `dct4/3100-rh19`).
//!
//! **One product type, two names.** RH-19 was sold as the 3100 and, from April 2004 in Asia-Pacific, as the 3120: the
//! same system and user interface modules, the plastics apart (the general chapter p.1; the 3120's parts list p.5).
//! Its builds name the 3120 from 05.30.
//!
//! **The 6610i's engine with its own memory, radio and keys** (`super::rm37`), measured: the die (UPP8M v2.2), the
//! power chip's driver tables (the 37-row `uem_bits[]` and the 15-entry power-on table of 03.10, 03.51 and 05.02 are the
//! 6610i 03.10's byte for byte), the 25-row block table, the key-code table and the three panel drivers are the 6610i's
//! \[C:run\]. What differs:
//!
//! | Position | Part | Code | Model |
//! |---|---|---|---|
//! | D400, the die | UPP8M v2.2 F751986B (the baseband chapter says v2.6) | 4370931 | `upp8m-v2.2` |
//! | D200, the power chip | UEMK "W-DOG ENA" | 4376001 | `uemk-edge`, as UEMK 4.4 (4370825) |
//! | D450, the combo memory | 64 Mbit NOR + 4 Mbit SRAM, the M-die | 4341531 | `combo::COMBO_4341531` |
//! | N601, the RF die | MJOELNER F3 (PMB3346) | 4370867 | `mjoelner` |
//! | the display module | LDS172, Seiko Epson G10 or (from MCU SW 5.02) X4 | 9498029, 9498010 | `lds172`, `sed15g10ito`, `x4` |
//! | N150, the loudspeaker amplifier | LM4890, its shutdown on GenIO 14 | 4341221 | none: the power chip's outputs |
//!
//! No camera, FM receiver, infrared or Bluetooth: the camera and the FM radio came as Pop-Port headsets (the general
//! chapter p.9). The battery is the BL-5C (850 mAh) or BR-5C, with no backup cell (the schematic's VBACK test point is
//! not connected).
//!
//! **The memory.** The die is 8 MiB (64 Mbit), top-boot. Chip select 0 decodes 16 MiB, and a part with no address line
//! above its size answers in both halves: the node maps the upper 8 MiB onto the die. Each build checks the NOR's
//! identity against its own table and resets on a 128 Mbit part; the part's triple is a candidate of every build's
//! table (`ngfxe_parts::nor::NOR_COMBO_4341531`).
//!
//! **One board**: HWID 2701 to 2704, whose parts lists differ only in the power amplifier (QCPM-8893 on 2701 and 2702,
//! PF08125B-03 on 2703 and 2704), a part no bus transaction reaches. Later boards are not written: the A-die combo
//! 4347037 (MCU SW 5.02 or later, SB-015), the UEMC 4376401 (SB-026) and UPP8M v4.x 4377013 with MCU SW 6.11 or later
//! (SB-030), and the RoHS boards (HWID 3xxx, SB-022).

use ngfxe_desc::companion::uem::{SoundOutput, UemSetup, VolumeRef};
use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{
    Abilities, Attach, Band, Board, Build, BuildIdentity, BuildKind, BuildPins, BuildStatus, Companion, CompanionSetup,
    Digest, DspDefaults, DspImpl, Ev, Fact, FilePin, FirmwarePairing, Fitment, HwidRange, ImageIdentity, ImageRole,
    ImageVersion, LcdView, NetProgram, Node, PackageForm, PackageRule, Part, PartRef, PmSource, PmSourceUse,
    ProcedureId, Product, RadioSystem, SetKey, Variant, VariantBy,
};
use ngfxe_parts::{combo, panels, power, rf, uem, upp};

use crate::shared::{self, builds, volume};

pub mod content;
pub mod keypad;

/// Cites a cell of the 3100's catalog folder.
macro_rules! folder {
    ($cell:literal) => {
        concat!("the product catalog, its folder dct4/3100-rh19, ", $cell)
    };
}

/// D450: combo 4341531, 64 Mbit NOR and 4 Mbit SRAM. The RAM window is the part: 512 KiB at `0x03000000`.
static COMBO: Part = Part {
    refdes: Fact::c("D450", folder!("memory.nand_combo (the parts list p.17)")),
    fit: Fitment::One(PartRef::Mem(&combo::COMBO_4341531)),
    attach: &[
        Attach::Upp(UppPoint::FlashCs0),
        Attach::Upp(UppPoint::ExtRam {
            base: Fact::c(0x0300_0000, "prior:work; survey:boards"),
            window: Fact::c(
                0x0008_0000,
                "survey:boards (the part: \"4 Mbit muxed SRAM\", the baseband chapter p.9; the builds touch nothing \
                 past it)",
            ),
        }),
    ],
    ev: Ev::c(folder!(
        "memory.nand_combo: COMBO 64M NOR + 4M SRAM, 4Mx16 / 256kx16, D450, 4341531 (the parts list p.17)"
    )),
};

/// The display module: one of three on the 6610i's controllers. Bulletin SB-016 lists the Seiko Epson G10, Philips
/// and Seiko Epson X4 modules (9498029, 9498010), the X4 needing MCU SW 5.02 or later: 03.10 carries the lds172 and
/// sed15g10ito drivers and no x4, 06.31 all three. The LDS172 is the Philips module \[D\] (the other two are named).
/// Its reset is GenIO 4 (the schematic p.5, RESX). The view is the whole 130 × 130 glass, cells 1..130: both builds
/// paint the 128 × 128 frame on cells 2..129, and the power-on clear leaves the glass's edge white, a one-pixel border
/// round the frame \[C:run\].
static PANELS: Part = Part {
    refdes: Fact::Unknown("the display module is a part of the user interface module, not of the parts list's PWB"),
    fit: Fitment::Alternatives {
        parts: &[
            PartRef::Panel(&panels::LDS172),
            PartRef::Panel(&panels::SED15G10ITO),
            PartRef::Panel(&panels::X4),
        ],
        default: 0,
        ev: Ev::c(
            "survey:boards (SB-016: the G10, Philips and X4 modules, the X4 from MCU SW 5.02; the builds' drivers: \
             lds172 and sed15g10ito in every build, x4 from 05.02); the vendor of a given unit's module [U]",
        ),
    },
    attach: &[Attach::Upp(UppPoint::Lcd {
        reset_genio: Fact::c(4, "survey:boards (the schematic p.5: RESX on GENIO(31:0) member 4)"),
        view: Fact::c(
            LcdView {
                org_row: 1,
                org_col: 1,
                rows: 130,
                cols: 130,
            },
            "survey:boards (a 130 x 130 glass: the baseband chapter p.6, p.25; the 6610i's three drivers); the \
             controller's whole RAM over 06.31's and 03.10's start-up screens, idle screens and main menus: the \
             frame on cells 2..129, the edge rows and columns 1 and 130 white from the power-on clear on [C:run]",
        ),
    })],
    ev: Ev::c(folder!(
        "parts.display: 130 x 130 colour LCD, 4096 colours (the baseband chapter p.6, p.25)"
    )),
};

/// The RF die on the SCU's RF control bus, its reset on GenIO 6. The baseband chapter calls the line "active low"
/// (p.34); the builds make it an output, drive it low with their first clear of GenIO bank 0 and never raise it, and
/// the phone receives, so the die is not held in reset by a low line: the reset is taken active high, as the 6610i's
/// \[D\]. Unlike the 6610i's and the 6220's boots, the 3100's never pulse it.
const RF_BUS: Attach = Attach::Upp(UppPoint::RfBus {
    reset_genio: Fact::c(
        6,
        "survey:boards (the baseband chapter p.34: RESET, GENIO(6), UPP to Mjoelner)",
    ),
    reset_active_high: Fact::d(
        true,
        "survey:boards (the manual says active low); survey:runs (06.31 and 03.10 make GenIO 6 an output and drive it \
         low with their first bank-0 clear, before any RF bus access, and never raise it through boot and idle) \
         [C:run]; a phone receives so, so a low line releases the die [D]",
    ),
});

/// N601, the MJOELNER F3 (PMB3346); bulletin SB-018 changes it to F7 (4380065, later 4380061) with no software
/// condition.
static RF: Part = Part {
    refdes: Fact::c("N601", folder!("silicon.rf (the parts list p.17, p.20)")),
    fit: Fitment::One(PartRef::Rf(&rf::MJOELNER_F3_4370867)),
    attach: &[RF_BUS],
    ev: Ev::c(folder!("silicon.rf: MJOELNER RF ASIC, LFBGA80, N601, 4370867")),
};

/// The 3100's sounds at their defaults ([`volume`]).
static VOLUME: [VolumeRef; 3] = [
    volume::key_tones(SoundOutput::Ear, 5),
    volume::ringing(SoundOutput::Xear, 4),
    volume::call(8),
];

/// The board's UEMK setup: the family's scenario and levels ([`shared::uem`]) and DLIGHT on both LED groups: DLIGHT
/// enables the TK11851 step-up converter that drives the two display and six keypad LEDs (the baseband chapter p.30;
/// the schematic p.5), as on the 6610i. The backup bits are the family's charged cell's, though the board fits no cell
/// (VBACK is not connected) \[S\]: neither build's self-test table has the backup test that reads them; all its
/// power-up tests pass, unforced \[C:run\].
static UEM_SETUP: UemSetup = UemSetup {
    adc: &shared::uem::ADC_CHARGED_NOTHING_PLUGGED,
    charger: shared::uem::CHARGER_LEVELS,
    headset: shared::uem::HEADSET_LEVELS,
    backup: shared::uem::BACKUP_CHARGED,
    lights: Fact::d(
        shared::uem::DLIGHT_LIGHTS_BOTH,
        folder!("parts.lights (the baseband chapter p.30; the schematic p.5: N300 on DLIGHT)"),
    ),
    thermometer: None,
    buzzer: None,
    fm_input: None,
    mic_gain: None,
    earpiece_below_db: None,
    volume: &VOLUME,
    scale: None,
    radio: &[],
};

/// D200, UEMK 4376001 "W-DOG ENA", answered as UEMK 4.4 (4370825): its builds' UEM driver tables are the 6610i's.
const UEMK: Companion = Companion {
    part: &uem::UEMK_4_4,
    setup: CompanionSetup::Uem(&UEM_SETUP),
};

/// The board's UPP node: UPP8M v2.2 with the UEMK, the combo, the panels and the RF die.
static NODE: Node = Node {
    id: "upp",
    silicon: &upp::UPP8M_V2_2,
    companions: &[UEMK],
    parts: &[&COMBO, &PANELS, &RF],
    links: &shared::selftest::SELFTEST_NETS,
    lights: &[],
};

/// The three bands.
const BANDS: Fact<&[Band]> = Fact::c(
    &[Band::Egsm900, Band::Dcs1800, Band::Pcs1900],
    folder!("identity.radio: E-GSM 900 / GSM 1800 / GSM 1900 triple band (the general chapter p.5, p.7)"),
);

/// The power chip, recorded: 4376001 on every HWID of the parts list, answered as UEMK 4.4.
const UEMK_4376001: Ev = Ev::c(
    "the parts list p.17: D200 UEMK W-DOG ENA 4376001 on HWID 2701-2704, answered as UEMK 4.4 4370825: the UEM \
     driver's 37-row uem_bits[] and 15-entry power-on table of 03.10, 03.51 and 05.02 are the 6610i 03.10's byte for \
     byte (survey:boards) [C:run]",
);

/// SB-018: the RF die.
const SB_018: Ev = Ev::c(
    "SB-018 (version 3): N601 Mjoelner F3 4370867 -> F7 4380065, later 4380061, R628 changed, no software condition \
     (survey:boards)",
);

/// HWID 2701 to 2704.
pub static RH19_2701: Board = Board {
    id: "rh19-2701",
    title: "Nokia 3100 (RH-19), HWID 2701–2704",
    hwid: Fact::c(
        HwidRange {
            first: "2701",
            last: "2704",
        },
        folder!("boards.hwid (the parts list's HWID columns 2701 to 2704, p.6, p.16-17, p.20)"),
    ),
    nodes: &[&NODE],
    links: &[],
    clocks: &shared::clocks::GSM_26MHZ,
    bands: BANDS,
    step_node: &NODE,
    ui_node: &NODE,
    keys: &keypad::KEYPAD_RH19,
    // 850 mAh, as the baseband chapter rates it (p.13)
    battery: Some(&power::BL5C_UPP),
    draw_ma: shared::uem::DRAW_MA,
    legality: &[],
    bulletins: &[UEMK_4376001, SB_018],
    connectors: &shared::connectors::CONNECTORS,
    poses: &[],
};

/// How an RH-19 build's package is read: a Data Package (the later ones with their members in a solid `archive.dpc`)
/// whose members a product code's `.ini` names (its language and content packs), laid by
/// `dct4-areas`: the S40 lay's stages, each laying where the containers' areas put it. The language and content packs'
/// window is `0x01550000..=0x0167FFFF` and the permanent memory starts at `0x01680000`, right above it; the S40 lay's
/// 2 MiB window from `0x01550000` would erase its first 832 KiB. The MCU container also erases `0x01EB0000..=
/// 0x01FEFFFF`, which on the 8 MiB part is the copy of `0x016B0000..=0x017EFFFF` above the die; the lay takes the
/// permanent memory's area as the first one above the window and leaves that copy out. No build runs a SW-type
/// self-test, so no record is derived from the image.
static PACKAGE: PackageRule = PackageRule {
    form: PackageForm::DataPackage,
    variant: VariantBy::ProductFile,
    sw_type: None,
    pm_sources: Fact::s(
        &[
            PmSourceUse {
                source: PmSource::ProductFile,
                dsp: &[DspImpl::Lle],
            },
            PmSourceUse {
                source: PmSource::Bare,
                dsp: &[DspImpl::Lle],
            },
        ],
        "survey:boards (06.31 laid with 3100.PM's store and without it, and 03.10 laid from its installer alone, each \
         starts to the idle screen on its DSP's own code and registers by 175 M steps on the Mjoelner model [C:run]; \
         06.31 laid without it, its receive tuning made, calls, texts and attaches to GPRS [C:run])",
    ),
    made: Fact::d(
        &shared::tuning::mjoelner::RX_TUNING,
        "survey:boards: the DSP's own code asks PM record 1 for 14 subs at its start, its receive tuning among them \
         (subs 0, 4 and 8); laid without them, each sub is answered as absent and 06.31's bare die does not register \
         in 600 M steps; made from the Mjoelner model (shared::tuning::mjoelner, each word's basis there), with them \
         06.31's and 03.10's dies register by 175 M steps, inside the scenario tier's timeouts [C:run, D]",
    ),
    settings: None,
    first_start: None,
    loader: None,
    procedure: ProcedureId("dct4-areas"),
    content_id: Some(Fact::c(
        "x?1",
        "survey:boards (the product codes' PpmId and ContentPackageId: content `x`, the pack's letter, `1` in 255 of \
         06.31's codes, over 18 language packs, and in 94 of 03.10's, over 10; the other codes name an operator's \
         content)",
    )),
    ev: Ev::c(
        "survey:boards (the packages: 06.31's installation set with its members in archive.dpc, 439 product codes; \
         03.10's loose, 111; the MCU container's and the packs' erase areas) [C:run]",
    ),
};

/// Euro C Latin, White: product code 0511529, language pack `c`, content `xc1`. The reference variant \[S\]: a Euro-C
/// code of the package, as the 6610i's reference is its Euro-C.
pub static EURO_C_WHITE: Variant = Variant {
    code: Fact::s(
        "0511529",
        "survey:boards (the packages' 0511529.ini: ProductType RH-19, Euro-C, white); chosen: the Euro-C Latin code",
    ),
    group: Fact::c(
        "Euro C Latin, White",
        "survey:boards (06.31's 0511529.ini's Description; 03.10's spells it EURO-C White, Latin)",
    ),
    operator: None,
    packs: &[
        (ImageRole::Ppm, Fact::c("c", "survey:boards (0511529.ini's PpmId)")),
        (
            ImageRole::Ucp,
            Fact::c("xc1", "survey:boards (0511529.ini's ContentPackageId)"),
        ),
    ],
    version: None,
    ev: Ev::s("survey:boards (the variant of the reference die)"),
};

/// The product file a reference die is written from: the corpus's `3100.PM`, whose RF tuning area has the Mjoelner
/// phones' shape.
const PM: FilePin = FilePin {
    name: "3100.PM",
    digest: Digest {
        size: 3036,
        sha256: "82bb50288ae3933e33000cc5804d965232edfcf07a3ffa82cd234e6d87228f74",
    },
};

/// The pins' evidence.
const PINS_EV: Ev = Ev::c(
    "survey:boards (the packages as the library holds them, their members for 0511529.ini; the MCU images \
     decrypted, their SHA-256 the catalog's keys) [C:run]",
);

/// What 06.31's reference die is made of: the 10.00 package, its members in `archive.dpc`.
static PINS_0631: BuildPins = BuildPins {
    package: FilePin {
        name: "RH-19dp_v_10.00__mcu06.31.exe",
        digest: Digest {
            size: 15_446_787,
            sha256: "7bb55b7c510490b30aada6b0d872614685ac8e6655415a0cf3946da747c5ab18",
        },
    },
    variant_package: None,
    container: Some("archive.dpc"),
    members: &[
        (ImageRole::Mcu, "rh19__06.310"),
        (ImageRole::Ucp, "rh19__06.31.ucp_xc1"),
        (ImageRole::Ppm, "rh19__06.31c"),
    ],
    pack_digests: &[
        Digest {
            size: 463_923,
            sha256: "c1e5d21994a2a2e7c3f72d13a745e855831c052c4a1cdbf203e75ebf452ac684",
        },
        Digest {
            size: 1_121_787,
            sha256: "bd352651c22c09525b71aad8bc2b14a59ef8fcfdf349e0bb1dadcd25547c15c8",
        },
    ],
    product_file: Some(PM),
    mcu: Some(Digest {
        size: 5_515_988,
        sha256: "885166e8f939d641be4dc80a922bcb3ff5cea32565e9dfbe3bbf9e7af9567ebd",
    }),
    board: &RH19_2701,
    settings: Fact::d(&shared::settings::AUTO_UPDATE_10, shared::settings::AUTO_UPDATE_WHY),
    ev: PINS_EV,
};

/// What 03.10's die is made of: the 2.02 package's members, loose. The package holds no product file, so its die is laid
/// without one and the phone formats its own store.
static PINS_0310: BuildPins = BuildPins {
    package: FilePin {
        name: "RH-19dp_v_2.02_mcu03.51-Oct29-124038.exe",
        digest: Digest {
            size: 40_451_959,
            sha256: "b6ca3ff971677e8e17c43f9b7edf534fd1b6c508394407660daa8bb4339ce6c8",
        },
    },
    variant_package: None,
    container: None,
    members: &[
        (ImageRole::Mcu, "rh19__03.100"),
        (ImageRole::Ucp, "rh19__03.10.ucp_xc1"),
        (ImageRole::Ppm, "rh19__03.10c"),
    ],
    pack_digests: &[
        Digest {
            size: 466_901,
            sha256: "23fa9c40a993f639676399e99e79bb2314fb89e14c955c89b6422c62a7977b97",
        },
        Digest {
            size: 1_112_703,
            sha256: "4d13dd031531e0e07b347d5a4c4cfbda124367e6575b854f2d37743b5ff1e3ce",
        },
    ],
    product_file: None,
    mcu: Some(Digest {
        size: 5_477_704,
        sha256: "837e2f2a751c58b1c149c107ed56e4bae8b6bfad4cdca6059176cc6a973dd899",
    }),
    board: &RH19_2701,
    settings: Fact::d(&shared::settings::AUTO_UPDATE_10, shared::settings::AUTO_UPDATE_WHY),
    ev: PINS_EV,
};

/// The golden shard of the menu set `rh19` (the 3100's own menus: no camera, no radio).
const SHARD: &str = "tests/golden/scenarios/upp/rh19.json";

/// MCU SW 06.31 (dated 25-11-05), the newest, which names the phone a 3120 as well. Verified on its DSP's own code: its
/// die is the factory's, laid with 3100.PM's store (`ngfxe factory build rh19-v0631`; without the product file
/// `rh19-v0631-bare`, a die of its own).
pub static V0631: Build = Build {
    id: "rh19-v0631",
    kind: BuildKind::Retail,
    title: "3100 RH-19, MCU 06.31",
    identity: BuildIdentity::Images(&[ImageVersion::mcu("RH-19", 6, 31)]),
    variants: &[&EURO_C_WHITE],
    content: Some(&content::RH19_0631),
    pins: Some(&PINS_0631),
    landmarks: None,
    dsp: None,
    dsp_programs: &[shared::dsp::program(
        "1b3cfd4288686e47a8a5f4e872f7c0ab7ef5d4aa187cabd49776f8f8ffffc512",
        373_244,
    )],
    accessory_ids: None,
    status: BuildStatus::Verified {
        die: "41bee2c26440783049490e04c4b05761c4287ca93b3b0ff803fe4eb3a1e270d9",
        shard: SHARD,
        bare_die: Some("b018f6cfb23e178d1d38bf2754929e1269f7828431c0bd73bab3094217f5d0dc"),
        dsp: builds::OWN_CODE,
    },
    ev: Ev::c(folder!(
        "builds.yaml: the build 885166e8f939d641be4dc80a922bcb3ff5cea32565e9dfbe3bbf9e7af9567ebd (MCU 06.31)"
    )),
};

/// MCU SW 03.10 (dated 08-08-03), the first, verified as 06.31 is: its die is the factory's, laid from its installer
/// alone (its package holds no product file).
pub static V0310: Build = Build {
    id: "rh19-v0310",
    kind: BuildKind::Retail,
    title: "3100 RH-19, MCU 03.10",
    identity: BuildIdentity::Images(&[ImageVersion::mcu("RH-19", 3, 10)]),
    variants: &[&EURO_C_WHITE],
    content: Some(&content::RH19_0310),
    pins: Some(&PINS_0310),
    landmarks: None,
    dsp: None,
    dsp_programs: &[shared::dsp::program(
        "795c0cfa4cf966f2c62840a056aeadb8953585eca5454c0c1a65ac69b666d031",
        372_732,
    )],
    accessory_ids: None,
    status: BuildStatus::Verified {
        die: "e64ca55ff1b12601cd81d81aff297c78489ee249116d48de78b205dea8a9a55e",
        shard: SHARD,
        bare_die: None,
        dsp: builds::OWN_CODE,
    },
    ev: Ev::c(folder!(
        "builds.yaml: the build 837e2f2a751c58b1c149c107ed56e4bae8b6bfad4cdca6059176cc6a973dd899 (MCU 03.10)"
    )),
};

/// RH-19, the Nokia 3100 and the Nokia 3120.
pub static PRODUCT: Product = Product {
    designator: "RH-19",
    names: &["Nokia 3100", "Nokia 3120"],
    label: Fact::c(
        "DCT-4",
        "the product catalog, its folder dct4/3100-rh19, identity.label (its statements' label token)",
    ),
    parent: None,
    aliases: &[],
    boards: &[&RH19_2701],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "RH-19",
        }],
        boards: &[&RH19_2701],
        package: Some(&PACKAGE),
        landmarks: Some(SetKey("dct4")),
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::c(
            "the product catalog, its folder dct4/3100-rh19, builds.yaml: its builds' images spell RH-19; the built-in \
             landmark set resolves its six landmarks in every build read (survey:boards) [C:run]; no stand-in serves \
             its DSP programs: the DSP's own code",
        ),
    }],
    builds: &[&V0631, &V0310],
    variants: &[&EURO_C_WHITE],
    reference_variant: Some(&EURO_C_WHITE),
    default_skin: Some("rh-19/blue"),
    radio: Fact::c(
        &[RadioSystem::Gsm, RadioSystem::Gprs],
        folder!("identity.radio: E-GSM 900 / GSM 1800 / GSM 1900 triple band; GPRS (the general chapter p.5, p.7)"),
    ),
    abilities: Abilities {
        cache_menu: Fact::c(
            Some("Services › Clear the cache"),
            "survey:runs: 06.31: a small WML page opened, the phone switched off and on, the same address opened \
             again: its browser shows the page of before and asks the network for nothing; the last line of Services \
             is Clear the cache [C:run]",
        ),
        ..shared::content::all_abilities(
            "the product catalog, its folder dct4/3100-rh19, firmware.java: MIDP 1.0, CLDC 1.0 [C:fw]",
            "the product catalog, its folder dct4/3100-rh19, spec.media: an XHTML browser [W]",
            3,
            Fact::c(
                NetProgram::No,
                "survey:firmware: 03.10 and 06.31's images name no protocol of an e-mail program (SMTP, POP3, IMAP4) and \
                 no Java suite for e-mail [C:fw]",
            ),
            Fact::c(
                NetProgram::No,
                "survey:firmware: the texts of 06.31's menus: none of a Sync program, which the 6220's has [C:fw]",
            ),
        )
    },
    legality: &[],
};
