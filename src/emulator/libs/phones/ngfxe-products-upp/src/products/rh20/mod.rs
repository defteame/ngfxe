// SPDX-License-Identifier: MPL-2.0

//! RH-20 (Nokia 6220): three boards, one per HWID, and the pairing every RH-20 build runs under.
//!
//! The service bulletins name each HWID's changes:
//!
//! | HWID | D400, the UPP | D450, the combo memory |
//! |---|---|---|
//! | 0901 | UPP8M v3.01B2 `F751542A`, 4375017 | 4341501 COMBO 128M NOR + 8M SRAM TBGA48 |
//! | 0910 | UPP8M v3.5 `F751542I`, 4375019 (SB-012, 16.01.04) | (0901's) |
//! | 0913 | (0910's) | 4347029 COMBO 128M NOR + 16M UTRAM FBGA44 (SB-017, 01.04.04) |
//!
//! SB-012 also changes V300, G300 (the backup cell, for a lead-free part) and three chip arrays, which no bus
//! transaction reaches. No bulletin changes anything else, so the three nodes share every part but the UPP and the
//! combo: the UEM (UEMK_EDGE 4370959), panels, keypad, self-test wiring, FM receiver, camera and clocks.
//!
//! **Legality.** Neither bulletin gives a minimum MCU SW: SB-012 says "Old material in stock can be used", SB-017 that
//! the A-die combo "is interchangeable with M-die COMBO (4341501)". Nokia wrote a minimum where one applied (RH-19's
//! SB-015 on its A-die combo: "MCU SW version 5.02 or later must be used"; NHL-4J's SB-017 puts 3.62 on this same combo
//! for that product's software line). So every RH-20 build is legal on every RH-20 HWID, and no board carries a
//! minimum.
//!
//! **The default** is rh20-0901, first in the pairing: the baseline HWID, whose pin-level schematic the wiring was read
//! from and on which every golden was recorded. rh20-0913 is the bench unit, the project's physical RH-20 (UPP8M v3.5,
//! the A-die combo, 06.34), paired with 06.34 for validation (`--board rh20-0913`).

use ngfxe_desc::companion::uem::{SoundOutput, UemSetup, VolumeRef};
use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{
    Abilities, Attach, Band, BatteryPack, Board, Build, BuildPins, Companion, CompanionSetup, Digest, DspDefaults,
    DspImpl, Ev, Fact, FilePin, FirmwarePairing, Fitment, HwidRange, ImageIdentity, ImageRole, ImageVersion, Keypad,
    LcdView, NetProgram, Node, PackageForm, PackageRule, Part, PartRef, PmSource, PmSourceUse, ProcedureId, Product,
    RadioSystem, SetKey, Variant, VariantBy,
};
use ngfxe_parts::{camera, combo, fm, ir, panels, power, rf, uem, upp};

use crate::shared;
use crate::shared::builds::{self, Verified};
use crate::shared::volume;

pub mod accessory_ids;
pub mod content;

/// The external RAM chip select's base, on every board of this product.
const RAM_BASE: Fact<u32> = Fact::c(0x0300_0000, "prior:work (the MCU address space)");

/// D450 on HWID 0901 and 0910: the M-die combo. The window is the exact decode bound `0x00100004`, not padded: 04.07,
/// 04.08 and 05.15 zero four bytes at `0x03100000`, one past the part (ZI records at `0x016DF6E4`, `0x016E29A4`,
/// `0x016F0D3C`), and a window of exactly the part aborts the scatter loader's zero-fill before `main()`. The window is
/// heap, never code (the firmware scatter-loads its code into PDRAM).
static COMBO_M_DIE: Part = Part {
    refdes: Fact::c("D450", "survey:boards"),
    fit: Fitment::One(PartRef::Mem(&combo::COMBO_4341501)),
    attach: &[
        Attach::Upp(UppPoint::FlashCs0),
        Attach::Upp(UppPoint::ExtRam {
            base: RAM_BASE,
            window: Fact::c(0x0010_0004, "survey:boards (the ZI records)"),
        }),
    ],
    ev: Ev::c("survey:boards (HWID 0901 and 0910)"),
};

/// D450 on HWID 0913: the A-die combo (SB-017). The window is the part, which holds the four bytes past 1 MiB.
static COMBO_A_DIE: Part = Part {
    refdes: Fact::c("D450", "survey:boards"),
    fit: Fitment::One(PartRef::Mem(&combo::COMBO_4347029)),
    attach: &[
        Attach::Upp(UppPoint::FlashCs0),
        Attach::Upp(UppPoint::ExtRam {
            base: RAM_BASE,
            window: Fact::c(0x0020_0000, "survey:boards (the part, SB-017)"),
        }),
    ],
    ev: Ev::c("survey:boards (SB-017: HWID 0913)"),
};

/// The view: the whole 130 × 130 glass, controller cells 1..130 on both axes. The firmware's 128 × 128 frame is on
/// cells 2..129; its power-on clear writes every cell white and the frame never reaches the glass's edge, so the glass
/// shows a one-pixel white border round the frame \[C:run\]. One screen does reach it: on 04.08 the camera's photo
/// screen paints the border black, and the screens after keep it; 06.34 keeps it white \[C:run: the camera scenario's
/// frames\].
const VIEW_GLASS: Fact<LcdView> = Fact::c(
    LcdView {
        org_row: 1,
        org_col: 1,
        rows: 130,
        cols: 130,
    },
    "survey:boards (a 130 x 130 glass; the refresh sends dirty+2 / 2 / 0x81: the frame on cells 2..129); the controller's \
     whole RAM over 04.08's and 06.34's start-up screens, idle screens and main menus: the edge rows and columns 1 and \
     130 white from the power-on clear on [C:run]",
);

/// The display module: three field-interchangeable modules, none tied to a HWID (SB-029: the new Samsung module
/// 4850835 "is interchangeable with Seiko G10 (4850291) and Samsung X4 v6.0 (4850349)"); the firmware has a driver for
/// each controller. LDS172 is the default: both builds recognise it with one panel model. Reset is GenIO 4: the LDS172
/// resume path drives `hw_io_set(4, 0)` then `hw_io_set(4, 1)`, and the pin table puts GenIO 4 on PUPGENIOPSR1/PCR1
/// bit 4 (`0x016BB180`, measured).
static PANELS: Part = Part {
    refdes: Fact::c(
        "I004",
        "survey:boards (the LCD module, on the board-to-board connector X302)",
    ),
    fit: Fitment::Alternatives {
        parts: &[
            PartRef::Panel(&panels::LDS172),
            PartRef::Panel(&panels::X4),
            PartRef::Panel(&panels::SED15G10ITO),
        ],
        default: 0,
        ev: Ev::c(
            "survey:boards (SB-029; none HWID-tied; the default: both builds recognise \
             the LDS172)",
        ),
    },
    attach: &[Attach::Upp(UppPoint::Lcd {
        reset_genio: Fact::c(4, "survey:boards (the pin table at 0x016BB180)"),
        view: VIEW_GLASS,
    })],
    ev: Ev::c("survey:boards"),
};

/// D970, the camera accelerator on the UIF camera port. CE (and the sensor's XSHUTDOWN) is GenIO 26 by wire trace and
/// by the firmware's camera pin struct: RAM `0xD818` = {`0x0600F006`, `0x0C00`, 26}, initialised from flash
/// `0x016EFFCC`.
static CAMERA_HWA: Part = Part {
    refdes: Fact::c("D970", "survey:boards"),
    fit: Fitment::One(PartRef::CameraHwa(&camera::STV0900_V3_2)),
    attach: &[Attach::Upp(UppPoint::Camera {
        ce_genio: Fact::c(26, "survey:boards (the schematic p.4; the pin struct at RAM 0xD818)"),
    })],
    ev: Ev::c("survey:boards"),
};

/// I012, the camera module behind the accelerator (SB-028 declares 4858021 interchangeable with it).
static CAMERA_MODULE: Part = Part {
    refdes: Fact::c("I012", "survey:boards"),
    fit: Fitment::One(PartRef::CameraModule(&camera::CIF_4858003)),
    attach: &[Attach::Upp(UppPoint::CameraSensor)],
    ev: Ev::c("survey:boards"),
};

/// N500, the HELGO73A the parts list names, on the family's RF control bus ([`shared::rf`]).
static RF: Part = Part {
    refdes: Fact::c("N500", "survey:dsp (the parts list)"),
    fit: Fitment::One(PartRef::Rf(&rf::HELGO73A_4370949)),
    attach: &[shared::rf::RF_BUS],
    ev: Ev::c("survey:dsp; survey:boards (N500 HELGO73A, the RF section)"),
};

/// N350, the IrDA transceiver: PWDWN/SD on GENIO10 (UPP ball F10), active high. `irda_hal` makes GENIO10 an output and
/// drives it 0 to power the transceiver up (04.08 `0x013A6058`, from the power-up at `0x013A6090`) and 1 at close
/// (`0x013A60A0`, from `0x013A60CC`).
static IRDA: Part = Part {
    refdes: Fact::c("N350", "survey:boards"),
    fit: Fitment::One(PartRef::Ir(&ir::RPM960_H7E3A)),
    attach: &[Attach::Upp(UppPoint::Ir {
        sd_genio: Fact::c(10, "survey:boards (the parts list; the schematic sheet 2)"),
        sd_active_high: Fact::c(true, "survey:boards"),
    })],
    ev: Ev::c("survey:boards"),
};

/// N356, the FM receiver in 3-wire mode (W/R, CLOCK, DATA), its 32 kHz reference on GenIO 24.
static FM: Part = Part {
    refdes: Fact::c("N356", "survey:boards"),
    fit: Fitment::One(PartRef::Fm(&fm::TEA5767HN)),
    attach: &[Attach::Upp(UppPoint::Genio3Wire {
        wr: Fact::c(8, "survey:boards (the schematic sheet 7); survey:boards"),
        clk: Fact::c(11, "survey:boards (the schematic sheet 7); survey:boards"),
        data: Fact::c(12, "survey:boards (the schematic sheet 7); survey:boards"),
    })],
    ev: Ev::c("survey:boards"),
};

/// The 6220's sounds at their defaults ([`volume`]).
static VOLUME: [VolumeRef; 3] = [
    volume::key_tones(SoundOutput::Ear, 7),
    volume::ringing(SoundOutput::Xear, 4),
    volume::call(0xA),
];

/// The board's UEMK_EDGE setup: the shared scenario and levels ([`shared::uem`]) and DLIGHT on both LED groups:
/// "white LEDs are used for LCD and keypad lighting. Two LEDs are used for LCD lighting and eight LEDs for
/// keyboard. A step up DC-DC converter is used as a LED driver ... Driver is controlled by UEM via DLIGHT PWM output"
/// (the system module manual p.53: one TK11851, N300, EN on DLIGHT). The firmware agrees: it takes the display light
/// down at the timeout and leaves its keypad setting (KLIGHT) at 100 %, which lights nothing.
static UEM_SETUP: UemSetup = UemSetup {
    adc: &shared::uem::ADC_CHARGED_NOTHING_PLUGGED,
    charger: shared::uem::CHARGER_LEVELS,
    headset: shared::uem::HEADSET_LEVELS,
    backup: shared::uem::BACKUP_CHARGED,
    lights: Fact::c(shared::uem::DLIGHT_LIGHTS_BOTH, "survey:boards (N300)"),
    thermometer: None,
    buzzer: None,
    fm_input: None,
    mic_gain: None,
    earpiece_below_db: None,
    volume: &VOLUME,
    scale: None,
    radio: &volume::RADIO_BY_XEAR,
};

/// The pack every RH-20 board is sold with: the BLD-3, 780 mAh.
const BATTERY: Option<&BatteryPack> = Some(&power::BLD3_780MAH);

/// The key set of every RH-20 board ([`shared::keypad`]): the 22 matrix keys, copper on the PWB under the keymat
/// assembly (item I002), and the UEM inputs named as keys, all wired to the `upp` node.
const KEYS: &Keypad = &Keypad {
    second: Keypad::SECOND_MISSED,
    ..shared::keypad::KEYPAD_22
};

/// The companion every RH-20 board fits.
const UEMK_EDGE: Companion = Companion {
    part: &uem::UEMK_EDGE,
    setup: CompanionSetup::Uem(&UEM_SETUP),
};

/// HWID 0901's UPP node: UPP8M v3.01B2 with the M-die combo.
static NODE_0901: Node = Node {
    id: "upp",
    silicon: &upp::UPP8M_V3_01B2,
    companions: &[UEMK_EDGE],
    parts: &[
        &COMBO_M_DIE,
        &PANELS,
        &CAMERA_HWA,
        &CAMERA_MODULE,
        &IRDA,
        &FM,
        &RF,
        &shared::audio::HEADSET_AMP,
    ],
    links: &shared::selftest::SELFTEST_NETS,
    lights: &[],
};

/// HWID 0910's UPP node: UPP8M v3.5 (SB-012) with the M-die combo.
static NODE_0910: Node = Node {
    id: "upp",
    silicon: &upp::UPP8M_V3_5,
    companions: &[UEMK_EDGE],
    parts: &[
        &COMBO_M_DIE,
        &PANELS,
        &CAMERA_HWA,
        &CAMERA_MODULE,
        &IRDA,
        &FM,
        &RF,
        &shared::audio::HEADSET_AMP,
    ],
    links: &shared::selftest::SELFTEST_NETS,
    lights: &[],
};

/// HWID 0913's UPP node: UPP8M v3.5 with the A-die combo (SB-017).
static NODE_0913: Node = Node {
    id: "upp",
    silicon: &upp::UPP8M_V3_5,
    companions: &[UEMK_EDGE],
    parts: &[
        &COMBO_A_DIE,
        &PANELS,
        &CAMERA_HWA,
        &CAMERA_MODULE,
        &IRDA,
        &FM,
        &RF,
        &shared::audio::HEADSET_AMP,
    ],
    links: &shared::selftest::SELFTEST_NETS,
    lights: &[],
};

/// SB-012 (v1 16.01.04, v2 05.07.04).
const SB_012: Ev = Ev::c(
    "SB-012 (16.01.04, v2 05.07.04): D400 UPP8M v3.01B2 F751542A 4375017 -> v3.5 F751542I 4375019; V300, G300 \
     (lead-free) and three chip arrays, which no bus transaction reaches (survey:boards)",
);

/// SB-017 (v1 01.04.04, v2 05.07.04).
const SB_017: Ev = Ev::c(
    "SB-017 (01.04.04, v2 05.07.04): D450 4341501 (M-die) -> 4347029 (A-die), interchangeable \
     (survey:boards)",
);

/// The three bands every board tunes.
const BANDS: Fact<&[Band]> = Fact::c(
    &[Band::Egsm900, Band::Dcs1800, Band::Pcs1900],
    "survey:boards (the board profiles' band-set row: RH-20 EGSM900/1800/1900 + EDGE, its service manual \
     p.10; N700 4350427 PW AMP PF09003BN 900/1800/1900MHZ)",
);

/// HWID 0901: the baseline.
pub static RH20_0901: Board = Board {
    id: "rh20-0901",
    title: "Nokia 6220 (RH-20), HWID 0901",
    hwid: Fact::c(HwidRange::one("0901"), "survey:boards"),
    nodes: &[&NODE_0901],
    links: &[],
    clocks: &shared::clocks::GSM_26MHZ,
    bands: BANDS,
    step_node: &NODE_0901,
    ui_node: &NODE_0901,
    keys: KEYS,
    battery: BATTERY,
    draw_ma: shared::uem::DRAW_MA,
    legality: &[],
    bulletins: &[],
    connectors: &shared::connectors::CONNECTORS,
    poses: &[],
};

/// HWID 0910: the UPP8M v3.5 revision (SB-012).
pub static RH20_0910: Board = Board {
    id: "rh20-0910",
    title: "Nokia 6220 (RH-20), HWID 0910",
    hwid: Fact::c(HwidRange::one("0910"), "survey:boards"),
    nodes: &[&NODE_0910],
    links: &[],
    clocks: &shared::clocks::GSM_26MHZ,
    bands: BANDS,
    step_node: &NODE_0910,
    ui_node: &NODE_0910,
    keys: KEYS,
    battery: BATTERY,
    draw_ma: shared::uem::DRAW_MA,
    legality: &[],
    bulletins: &[SB_012],
    connectors: &shared::connectors::CONNECTORS,
    poses: &[],
};

/// HWID 0913: the A-die combo revision (SB-017), the bench unit.
pub static RH20_0913: Board = Board {
    id: "rh20-0913",
    title: "Nokia 6220 (RH-20), HWID 0913 (the bench unit)",
    hwid: Fact::c(HwidRange::one("0913"), "survey:boards"),
    nodes: &[&NODE_0913],
    links: &[],
    clocks: &shared::clocks::GSM_26MHZ,
    bands: BANDS,
    step_node: &NODE_0913,
    ui_node: &NODE_0913,
    keys: KEYS,
    battery: BATTERY,
    draw_ma: shared::uem::DRAW_MA,
    legality: &[],
    bulletins: &[SB_012, SB_017],
    connectors: &shared::connectors::CONNECTORS,
    poses: &[],
};

/// How an RH-20 build's package is read: a Data Package whose members Phoenix's resolver names for the product code of
/// the person's `.pm`, laid by the DCT-4 procedure. Its product file needs no SW-type record (`ngfxe-fw pm import`
/// without `--sw-type`). A die is laid from the product file or without one. Without one, the factory lays what the
/// DSP's own code needs at the first start and the phone does not write itself: the three bands' receive tuning, PM
/// record 1's subs 0, 4 and 8, made from the emulated board ([`shared::tuning`]). The phone writes the rest at its
/// first start.
static PACKAGE: PackageRule = PackageRule {
    form: PackageForm::DataPackage,
    variant: VariantBy::ProductFile,
    sw_type: None,
    pm_sources: Fact::c(
        &[
            PmSourceUse {
                source: PmSource::ProductFile,
                dsp: &[DspImpl::Hle, DspImpl::Lle],
            },
            PmSourceUse {
                source: PmSource::Bare,
                dsp: &[DspImpl::Hle, DspImpl::Lle],
            },
        ],
        "survey:dossiers (every RH-20 build laid without a product file passes the factory's three stage \
         checks and starts to the idle screen); tests/tests/factory.rs (built_bare: each build laid from its \
         installer alone, held to its pinned digest); survey:firmware (the scenario tiers on those dies, \
         with the DSP stand-in and, with the receiver's tuning the factory makes, under --dsp lle: survey:dossiers's \
         note, the network scenarios run for run the reference dies' verdicts) [C:run]",
    ),
    made: Fact::d(
        &shared::tuning::RX_TUNING,
        "survey:firmware; survey:dossiers: the DSP asks PM \
         record 1 for 18 subs at its start; without subs 0, 4 and 8 its AGC's gain tables stay zero and the \
         receiver never locks under --dsp lle; made from the emulated board's model and the service manual's \
         typical AFC values (survey:boards), each value's basis in shared::tuning [C:run, D, R]",
    ),
    settings: None,
    first_start: None,
    loader: None,
    procedure: ProcedureId("dct4"),
    content_id: None,
    ev: Ev::c(
        "survey:boards (the 04.08 package: rh2040pra04.080, the variant's .ucp_g and g packs, 6220.pm; \
         the factory's recipe fields); src/firmware-tools/libs/formats/ngfxe-fmt-dp/tests/corpus.rs (the \
         rh20_408 product folder's variant g resolves to the recipe's MCU, PPM and content files)",
    ),
};

/// Euro G, the reference variant: the product code `6220.pm` carries, language and content packs `g`.
pub static EURO_G: Variant = Variant {
    code: Fact::c("0510966", "survey:boards (6220.pm's product code)"),
    group: Fact::c("Euro G", "survey:boards (0510966.ini)"),
    operator: None,
    packs: &[
        (ImageRole::Ppm, Fact::c("g", "survey:boards (0510966.ini's PpmId)")),
        (
            ImageRole::Ucp,
            Fact::c("g", "survey:boards (0510966.ini's ContentPackageId)"),
        ),
    ],
    version: None,
    ev: Ev::c("survey:boards (the variant letter of the six recipes)"),
};

/// The product file every RH-20 reference die is written from.
const PM: FilePin = FilePin {
    name: "6220.pm",
    digest: Digest {
        size: 3861,
        sha256: "3b73475a72bf4c6ce58c4a5a174f71e16cebb9e1b3e48c042e747bba62dd7298",
    },
};

/// 04.08's decrypted MCU image, by its SHA-256: the library census's key for the build.
const MCU_0408: &str = "f6da8fae5d7dd752e8f09ed97f625281e656c43d3fdfc3792620047a9212742a";
/// 06.34's.
const MCU_0634: &str = "7819cd5092e959ec5d34c467a44b8ce55cd0b0227310c443adc188883ad14fca";

/// 04.08's DSP program identity, the library census's, as the catalog's row states it (`dct4/6220-rh20`'s
/// `builds.yaml`; the catalog test holds them equal).
const DSP_0408: &str = "c15c726b62790972404dce51c80a33cfb08b638b1219f22fa8b75a7955e199ff";
/// 06.34's.
const DSP_0634: &str = "517612079484c6be58f5877395dfaadc3d5db2947e15fb19a8ab4e6714e209e7";
/// The length of both, in bytes: the region from `0x104` to the byte before the MCU's entry at `0x90000`.
const DSP_BYTES: u32 = 589_564;

/// What 04.08's reference die is made of.
static PINS_0408: BuildPins = BuildPins {
    package: FilePin {
        name: "rh20_408.exe",
        digest: Digest {
            size: 40_512_759,
            sha256: "d59095c71d87ef70eb3fcb7ac01644ea50274737d39b4bba90e1f70e64e1b0c8",
        },
    },
    variant_package: None,
    container: None,
    members: &[
        (ImageRole::Mcu, "rh2040pra04.080"),
        (ImageRole::Ucp, "rh2040_04.08.ucp_g"),
        (ImageRole::Ppm, "rh2040_04.08g"),
    ],
    pack_digests: &[
        Digest {
            size: 766_539,
            sha256: "4f914766cb118efb39a657cec2f09950b6233709ea0d1811d6cd91a7bc814dd6",
        },
        Digest {
            size: 1_156_659,
            sha256: "404ca85cad89337dc48884478804f70d81e5f94f4f2301c828110572bc77730e",
        },
    ],
    product_file: Some(PM),
    mcu: Some(Digest {
        size: 7_279_756,
        sha256: MCU_0408,
    }),
    board: &RH20_0901,
    settings: Fact::d(&shared::settings::AUTO_UPDATE_10, shared::settings::AUTO_UPDATE_WHY),
    ev: Ev::c(
        "survey:boards; the factory's recipe of record (once tests/scenarios/builds.toml's); the stamp of ngfxe factory build \
         rh20-0408 (its inputs' sizes and SHA-256s, the MCU image's) [C:run]",
    ),
};

/// What 06.34's reference die is made of.
static PINS_0634: BuildPins = BuildPins {
    package: FilePin {
        name: "RH-20_DP_ver_14_0_mcusw_06_34-Mar09-141258.exe",
        digest: Digest {
            size: 54_863_345,
            sha256: "72fbd1bc683d1d3d9bc9c9965de74a9a52159b518707fdca79689ac7cc44e9b5",
        },
    },
    variant_package: None,
    container: None,
    members: &[
        (ImageRole::Mcu, "rh2040pra06.340"),
        (ImageRole::Ucp, "rh2040_06.34.ucp_g"),
        (ImageRole::Ppm, "rh2040_06.34g"),
    ],
    pack_digests: &[
        Digest {
            size: 774_073,
            sha256: "4043d11ec11af9dfaa0d55fbfd55caae19d25228e6691f878e86fa6e803b250b",
        },
        Digest {
            size: 1_162_987,
            sha256: "d1fa8ecdefca37de148a508777a9b9e8f5a730aeea5b1ca9c17b90656a55d7dc",
        },
    ],
    product_file: Some(PM),
    mcu: Some(Digest {
        size: 7_513_848,
        sha256: MCU_0634,
    }),
    board: &RH20_0901,
    settings: Fact::d(&shared::settings::AUTO_UPDATE_12, shared::settings::AUTO_UPDATE_WHY),
    ev: Ev::c(
        "survey:boards; the factory's recipe of record (once tests/scenarios/builds.toml's); the stamp of ngfxe factory build \
         rh20-0634 (its inputs' sizes and SHA-256s, the MCU image's) [C:run]",
    ),
};

/// The golden shard of the menu set `rh20`: the menus the RH-20 builds' scenarios walk (`tests/scenarios/builds.toml`'s
/// `menus`).
const SHARD: &str = "tests/golden/scenarios/upp/rh20.json";

/// MCU SW 04.08.
pub static B0408: Build = Verified {
    id: "rh20-0408",
    title: "6220 RH-20, MCU 04.08",
    images: &[ImageVersion::mcu("RH-20", 4, 8)],
    variants: &[&EURO_G],
    content: &content::RH20_0408,
    pins: &PINS_0408,
    recorded_dsp: builds::STAND_IN,
    dsp_programs: &[shared::dsp::program(DSP_0408, DSP_BYTES)],
    accessory_ids: &accessory_ids::RH20_0408,
    die: "17180df39d3f91cb1aac7a4561605851084ff2083a2831143a8ed5a5e260da98",
    bare_die: Some("9a166f7d79bfb812a250bbce01980c3dd836fe3fdd98bcd28cda6c02f3f45411"),
    shard: SHARD,
    ev: Ev::c(
        "survey:boards (the 04.08 build's identity block \"V 04.08\", RH-20); its die the goldens' \
         (tests/golden/scenarios/upp/rh20.json _dies)",
    ),
}
.build();

/// MCU SW 06.34.
pub static B0634: Build = Verified {
    id: "rh20-0634",
    title: "6220 RH-20, MCU 06.34",
    images: &[ImageVersion::mcu("RH-20", 6, 34)],
    variants: &[&EURO_G],
    content: &content::RH20_0634,
    pins: &PINS_0634,
    recorded_dsp: builds::STAND_IN,
    dsp_programs: &[shared::dsp::program(DSP_0634, DSP_BYTES)],
    accessory_ids: &accessory_ids::RH20_0634,
    die: "8cfc899ab2033bbe7fa34b6cfa9222cbbfa740177bd46f485088c0d8544e8854",
    bare_die: Some("ade71dacf6760d777c4136312053ef560cbfdaae6ef336550d7a78f6606d7f05"),
    shard: SHARD,
    ev: Ev::c(
        "survey:boards (the 06.34 build, the bench unit's); its die the goldens' \
         (tests/golden/scenarios/upp/rh20.json _dies)",
    ),
}
.build();

/// RH-20, the Nokia 6220.
pub static PRODUCT: Product = Product {
    designator: "RH-20",
    names: &["Nokia 6220"],
    label: Fact::c(
        "DCT-4",
        "the product catalog, its folder dct4/6220-rh20, identity.label (its statements' label token)",
    ),
    parent: None,
    aliases: &[],
    boards: &[&RH20_0901, &RH20_0910, &RH20_0913],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "RH-20",
        }],
        boards: &[&RH20_0901, &RH20_0910, &RH20_0913],
        package: Some(&PACKAGE),
        landmarks: Some(SetKey("dct4")),
        landmarks_path: Some("data/signatures/rh20.toml"),
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::c(
            "survey:boards: every build names itself \"RH-20\" in its identity \
             block (all five corpus builds, 04.07 to 06.34, at 0x016DD5EC .. 0x01718130); every build legal on \
             every HWID; the landmark set resolves 6/6 in both targeted builds and in all 30 decrypted images; \
             a build no product lists runs the DSP's own code (design:architecture)",
        ),
    }],
    builds: &[&B0408, &B0634],
    variants: &[&EURO_G],
    reference_variant: Some(&EURO_G),
    default_skin: Some("rh-20/grey"),
    radio: Fact::c(
        &[RadioSystem::Gsm, RadioSystem::Gprs, RadioSystem::Egprs],
        "survey:boards (the board profiles' band-set row: RH-20 EGSM900/1800/1900 + EDGE, its service manual \
         p.10)",
    ),
    abilities: Abilities {
        port_wait_s: Fact::c(
            15,
            "survey:runs: a business card sent while it was off is taken and lost 8.7 s after the power key, 6 s \
             after it registers, and kept from 10.5 s on (06.34; 04.08 keeps one at 8.7 s). With this wait both keep \
             a card and a service message, and 06.34 takes a multimedia message at the first try [C:run]",
        ),
        cache_menu: Fact::c(
            None,
            "survey:runs: a small WML page opened, the phone switched off and on, the same address opened again: its \
             browser asks the network for it again [C:run]",
        ),
        ..shared::content::all_abilities(
            "the product catalog, its folder dct4/6220-rh20, firmware.java: MIDP 1.0, CLDC 1.0 [C:fw]",
            "the product catalog, its folder dct4/6220-rh20, spec.media: an XHTML browser [W]",
            3,
            Fact::c(
                NetProgram::Typed,
                "survey:firmware: 04.08's and 06.34's preinstalled Java program E-mail 4.12, by POP3 and IMAP4, \
                 sending by SMTP [C:fw]; its settings are its own, typed into one of five mailboxes: the operator's \
                 e-mail settings, saved, leave them empty; with a mailbox typed in it fetches a mail by IMAP4, shows \
                 it and sends an answer by SMTP, on both versions and at a date in 2026 too [C:run]",
            ),
            Fact::c(
                NetProgram::SENT_ALONE_BESIDE,
                "survey:runs: 06.34 and 04.08: Extras, Synchronisation: the settings saved from the operator's \
                 message; contacts and calendar then the same as the service's, new ones in both directions, twice \
                 [C:run]; 04.08's is left out for what a session cut off does to it (its content facts' `sync_off`) \
                 [C:run]; without a hardware version, which an image made without a product file lacks, the phone \
                 stops as a session begins; settings that come beside an earlier set are kept as a second one, and the \
                 first stays the active one [C:run]",
            ),
        )
    },
    legality: &[],
};
