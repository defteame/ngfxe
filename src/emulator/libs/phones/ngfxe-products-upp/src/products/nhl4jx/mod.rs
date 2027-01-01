// SPDX-License-Identifier: MPL-2.0

//! NHL-4JX (Nokia 7250i): three boards, one per HWID, and the pairing its builds run under, written from the 6610i's
//! literals with the 7250i's citations (the product catalog's folder `dct4/7250i-nhl4jx`).
//!
//! **The 6610i's machine, measured**: every 7250i part runs on the 6610i's board (`super::rm37`), and the tables the
//! firmware drives them by (the power chip's 37-entry `uem_bits[]`, the key-code table, the camera's pin structure, the
//! self-test `hw_st` tables) are byte-identical to 6610i 03.10's in the 7250i's 5.41 and 4.22 \[C:run\]. Its latest
//! build, 5.41, ran on the 6610i's board to the idle screen, registered, made and took a call, played tones and
//! received a text message, its network events line for line and its menus screen for screen the 6610i 04.40's. So
//! the boards are the 6610i's literals, changed where the 7250i's documents say a HWID differs:
//!
//! | HWID | N500, the RF die | D200, the power chip | D450, the combo memory |
//! |---|---|---|---|
//! | 1040 | HLGA618A, 4370895 | UEMK 4.4, 4370825 | 4341445 (also 4341501), 128 Mbit NOR + 8 Mbit SRAM |
//! | 1455 | HELGO73A, 4370949 (SB-014: TB3_14, a new shield and VCO) | 4370825, or 4376001 "interchangeable" | (1040's) |
//! | 1465 | (1455's) | (1455's) | 4347029, 128 Mbit NOR + 16 Mbit UtRAM, MCU SW G4.63 or later (SB-019) |
//!
//! HLGA618A and HELGO73A are rows of one radio model. 4376001 has no part row: it is recorded on the boards that may
//! carry it and answered as 4370825, whose descriptor table it shares. HWID 1465's later VCTCXO (SB-017, whose PDF
//! does not open) is a part no bus transaction reaches. The die UPP8M v2.6 (4370931), "backwards compatible with" v2.2,
//! is treated as on the 6610i: not modelled (`super::rm37`).
//!
//! **The default** is `nhl4jx-1040`, first in the pairing: the baseline HWID with the 6610i's parts, wiring and RAM
//! window, on which each build's reference die is laid and its goldens recorded. Its machine digest differs from
//! `rm37`'s by what the 7250i's documents add: the bands and the IrDA module's name and code.
//!
//! **The connectors** are the family's three on each board (`shared::connectors::CONNECTORS`). The folder's
//! `parts.connector` names the Pop-Port and no charging plug, but RM-37's manual, which serves the 7250 line, gives the
//! same DC connector and Pop-Port (its system module chapter p.25-26).

use ngfxe_desc::companion::uem::{SoundOutput, UemSetup, VolumeRef};
use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{
    Abilities, Attach, Band, Board, Build, BuildPins, Companion, CompanionSetup, Digest, DspDefaults, DspImpl, Ev,
    Fact, FilePin, FirmwarePairing, Fitment, HwidRange, ImageIdentity, ImageRole, ImageVersion, LcdView, Legality,
    NetProgram, Node, PackageForm, PackageRule, Part, PartRef, PmSource, PmSourceUse, ProcedureId, Product,
    RadioSystem, SetKey, SwTypeRule, Variant, VariantBy,
};
use ngfxe_parts::{camera, combo, fm, ir, panels, power, rf, uem, upp};

use crate::shared;
use crate::shared::builds::{self, Verified};
use crate::shared::volume;

pub mod content;

/// Cites a cell of the 7250i's catalog folder.
macro_rules! folder {
    ($cell:literal) => {
        concat!("the product catalog, its folder dct4/7250i-nhl4jx, ", $cell)
    };
}

/// The external RAM chip select's base, on every board of this product.
const RAM_BASE: Fact<u32> = Fact::c(0x0300_0000, "prior:work; survey:boards");

/// D450 on HWID 1040 and 1455: combo 4341445 (also 4341501, interchangeable), the 6610i's part with its window
/// (`super::rm37`); 5.41 ran on that decode to the idle screen, calls and text messages.
static COMBO_SRAM8: Part = Part {
    refdes: Fact::c("D450", folder!("memory.nand_combo (Z/02-nhl4jx-parts p.9)")),
    fit: Fitment::One(PartRef::Mem(&combo::COMBO_4341445)),
    attach: &[
        Attach::Upp(UppPoint::FlashCs0),
        Attach::Upp(UppPoint::ExtRam {
            base: RAM_BASE,
            window: Fact::c(
                0x0010_0000,
                "survey:boards (the 6610i's decode); survey:dossiers (the 7250i 5.41 on it)",
            ),
        }),
    ],
    ev: Ev::c(folder!(
        "memory.nand_combo: 4341445, also 4341501, TBGA48 (Z/02-nhl4jx-parts p.9)"
    )),
};

/// D450 on HWID 1465: combo 4347029, 128 Mbit NOR + 16 Mbit UtRAM (SB-019), replacing 4341445. The window is the
/// part, as on the 6220's HWID 0913 (`super::rh20`).
static COMBO_UTRAM16: Part = Part {
    refdes: Fact::c("D450", folder!("memory.nand_combo (SB-019)")),
    fit: Fitment::One(PartRef::Mem(&combo::COMBO_4347029)),
    attach: &[
        Attach::Upp(UppPoint::FlashCs0),
        Attach::Upp(UppPoint::ExtRam {
            base: RAM_BASE,
            window: Fact::c(0x0020_0000, "survey:boards (the part, as RH-20's SB-017)"),
        }),
    ],
    ev: Ev::c(folder!(
        "memory.nand_combo, boards.hwid: 4347029 'COMBO 128M NOR + 16M UTRAM FBGA44' (SB-019, 04.11.04)"
    )),
};

/// The display module, "LCD MOD/JAMES 130X130 COG COLOUR" (4850291). The builds have the 6610i's three drivers
/// (lds172, sed15g10ITO, x4); on the 6610i's board 5.41 recognised the LDS172 and painted the screen \[C:run\]. Reset
/// line and view are the 6610i's.
static PANELS: Part = Part {
    refdes: Fact::c("I005", folder!("parts.display (Z/02-nhl4jx-parts p.5)")),
    fit: Fitment::Alternatives {
        parts: &[
            PartRef::Panel(&panels::LDS172),
            PartRef::Panel(&panels::X4),
            PartRef::Panel(&panels::SED15G10ITO),
        ],
        default: 0,
        ev: Ev::c(
            "survey:dossiers (5.41's three drivers, the 6610i's; the LDS172 recognised); the vendor of a given unit's \
             module [U]",
        ),
    },
    attach: &[Attach::Upp(UppPoint::Lcd {
        reset_genio: Fact::c(4, "survey:boards (the 6610i's line; survey:dossiers: the same part)"),
        view: Fact::c(
            LcdView {
                org_row: 1,
                org_col: 1,
                rows: 130,
                cols: 130,
            },
            "survey:boards; survey:dossiers (the 6610i's part, a 130 x 130 glass); the controller's whole RAM over 5.41's \
             start-up screen, idle screen and main menu: the frame on cells 2..129, the edge rows and columns 1 and 130 \
             white [C:run]",
        ),
    })],
    ev: Ev::c("survey:dossiers (the display: the 6610i's part)"),
};

/// The camera accelerator (D970, 4370955) on the UIF serial bus. Its CE is GenIO 26: the firmware's camera pin
/// structure is the 6610i's byte for byte in 5.41 and 4.22.
static CAMERA_HWA: Part = Part {
    refdes: Fact::c("D970", folder!("silicon.companions (Z/02-nhl4jx-parts p.9)")),
    fit: Fitment::One(PartRef::CameraHwa(&camera::STV0900_V3_1)),
    attach: &[Attach::Upp(UppPoint::Camera {
        ce_genio: Fact::c(26, "survey:dossiers (the pin structure, the 6610i's byte for byte)"),
    })],
    ev: Ev::c(folder!("silicon.companions: STV0900V3_1 D970 4370955")),
};

/// The camera module, CIF 4858003 (later 4858021).
static CAMERA_MODULE: Part = Part {
    refdes: Fact::Unknown("the parts list's row is not read here for its position"),
    fit: Fitment::One(PartRef::CameraModule(&camera::CIF_4858003)),
    attach: &[Attach::Upp(UppPoint::CameraSensor)],
    ev: Ev::c(folder!("parts.camera: module 4858003 (later 4858021)")),
};

/// N500 on HWID 1040: HLGA618A, on the family's RF control bus ([`shared::rf`]).
static RF_1040: Part = Part {
    refdes: Fact::c("N500", folder!("silicon.rf (SB-014)")),
    fit: Fitment::One(PartRef::Rf(&rf::HLGA618A_4370895)),
    attach: &[shared::rf::RF_BUS],
    ev: Ev::c(folder!(
        "silicon.rf: HWID 1040 HELGA618A TFA3F N500 4370895 (SB-014 p.1-2)"
    )),
};

/// N500 from HWID 1455: HELGO73A, a row of the same radio model.
static RF_1455: Part = Part {
    refdes: Fact::c("N500", folder!("silicon.rf (SB-014)")),
    fit: Fitment::One(PartRef::Rf(&rf::HELGO73A_4370949)),
    attach: &[shared::rf::RF_BUS],
    ev: Ev::c(folder!(
        "silicon.rf: HWID 1455 HELGO73A TFC4B N500 4370949 (SB-014 p.1-2: Helga usable on 1455, Helgo not on 1040)"
    )),
};

/// The IrDA transceiver on the UPP's IR lines, its SD on GENIO10, active high, as on the 6610i's board.
static IRDA: Part = Part {
    refdes: Fact::c("N350", folder!("parts.irda")),
    fit: Fitment::One(PartRef::Ir(&ir::CIM_50M5)),
    attach: &[Attach::Upp(UppPoint::Ir {
        sd_genio: Fact::c(10, "survey:boards (the 6610i's line); survey:dossiers"),
        sd_active_high: Fact::c(true, "survey:boards"),
    })],
    ev: Ev::c("survey:dossiers (the 6610i's part on the UPP's IR block)"),
};

/// The FM receiver (N356, 4341427) in 3-wire mode on the 6610i's lines.
static FM: Part = Part {
    refdes: Fact::c("N356", folder!("parts.fm (Z/02-nhl4jx-parts p.10)")),
    fit: Fitment::One(PartRef::Fm(&fm::TEA5767HN)),
    attach: &[Attach::Upp(UppPoint::Genio3Wire {
        wr: Fact::c(8, "survey:boards"),
        clk: Fact::c(11, "survey:boards"),
        data: Fact::c(12, "survey:boards"),
    })],
    ev: Ev::c("survey:dossiers (TEA5767HN 4341427 on the 6610i's lines)"),
};

/// The 7250i's sounds at their defaults ([`volume`]).
static VOLUME: [VolumeRef; 3] = [
    volume::key_tones(SoundOutput::Ear, 7),
    volume::ringing(SoundOutput::Xear, 3),
    volume::call(0xC),
];

/// The board's UEMK 4.4 setup: the shared scenario and levels ([`shared::uem`]) and DLIGHT on both LED groups. 5.41
/// drives DLIGHT alone for both, as the 6610i's firmware does; the system-module chapter's KLIGHT is not followed, as
/// on the 6610i.
static UEM_SETUP: UemSetup = UemSetup {
    adc: &shared::uem::ADC_CHARGED_NOTHING_PLUGGED,
    charger: shared::uem::CHARGER_LEVELS,
    headset: shared::uem::HEADSET_LEVELS,
    backup: shared::uem::BACKUP_CHARGED,
    lights: Fact::c(
        shared::uem::DLIGHT_LIGHTS_BOTH,
        "survey:dossiers (5.41's LIGHTS lines) [C:run]",
    ),
    thermometer: None,
    buzzer: None,
    fm_input: None,
    mic_gain: None,
    earpiece_below_db: None,
    volume: &VOLUME,
    scale: None,
    radio: &volume::RADIO_BY_XEAR,
};

/// D200, UEMK 4.4 (4370825), on every board.
const UEMK: Companion = Companion {
    part: &uem::UEMK_4_4,
    setup: CompanionSetup::Uem(&UEM_SETUP),
};

/// HWID 1040's UPP node: UPP8M v2.2 with UEMK 4.4, the HLGA618A and the 8 Mbit SRAM combo.
static NODE_1040: Node = Node {
    id: "upp",
    silicon: &upp::UPP8M_V2_2,
    companions: &[UEMK],
    parts: &[
        &COMBO_SRAM8,
        &PANELS,
        &CAMERA_HWA,
        &CAMERA_MODULE,
        &IRDA,
        &FM,
        &RF_1040,
        &shared::audio::HEADSET_AMP,
    ],
    links: &shared::selftest::SELFTEST_NETS,
    lights: &[],
};

/// HWID 1455's UPP node: the HELGO73A (SB-014).
static NODE_1455: Node = Node {
    id: "upp",
    silicon: &upp::UPP8M_V2_2,
    companions: &[UEMK],
    parts: &[
        &COMBO_SRAM8,
        &PANELS,
        &CAMERA_HWA,
        &CAMERA_MODULE,
        &IRDA,
        &FM,
        &RF_1455,
        &shared::audio::HEADSET_AMP,
    ],
    links: &shared::selftest::SELFTEST_NETS,
    lights: &[],
};

/// HWID 1465's UPP node: the HELGO73A and the 16 Mbit UtRAM combo (SB-019).
static NODE_1465: Node = Node {
    id: "upp",
    silicon: &upp::UPP8M_V2_2,
    companions: &[UEMK],
    parts: &[
        &COMBO_UTRAM16,
        &PANELS,
        &CAMERA_HWA,
        &CAMERA_MODULE,
        &IRDA,
        &FM,
        &RF_1455,
        &shared::audio::HEADSET_AMP,
    ],
    links: &shared::selftest::SELFTEST_NETS,
    lights: &[],
};

/// The three bands, as the general chapter names them.
const BANDS: Fact<&[Band]> = Fact::c(
    &[Band::Egsm900, Band::Dcs1800, Band::Pcs1900],
    folder!("identity.radio: EGSM 900 / GSM 1800 / GSM 1900 triple band (Z/01-nhl4jx-genl p.3, p.6, p.8)"),
);

/// SB-014 (06.04.04, v2 29.06.05), from HWID 1455: the RF die, the VCO, the system module's PWB and its shield.
const SB_014: Ev = Ev::c(folder!(
    "silicon.rf, boards.hwid: SB-014 (06.04.04, v2 29.06.05), from HWID 1455: N500 HELGA618A TFA3F 4370895 -> \
     HELGO73A TFC4B 4370949 (Helga usable on 1455, Helgo not on 1040); G500, the VCO, 4350315 -> 4350421; the PWB \
     TB3_14 and a new shield (Z-SB/New HWID version 1455 p.1-2)"
));

/// The power chip's alternate from HWID 1455 (SB-014), answered as the part it names.
const SB_014_UEMK: Ev = Ev::c(
    "SB-014 (06.04.04, v2 29.06.05): from HWID 1455 the power chip D200 may be UEMK 4376001, interchangeable with \
     4370825 (the product catalog, its folder dct4/7250i-nhl4jx, silicon.pmic); no part row: answered as 4370825, \
     whose uem_bits[] table 5.41 shares byte for byte (survey:dossiers)",
);

/// SB-017 (19.08.04), from HWID 1465: the VCTCXO, a part no bus transaction reaches.
const SB_017: Ev = Ev::c(folder!(
    "boards.hwid: SB-017 (19.08.04), from HWID 1465: the VCTCXO changed; the bulletin's PDF does not open, so its \
     position, codes and markings are not read"
));

/// SB-019 (04.11.04), from HWID 1465: the combo memory.
const SB_019: Ev = Ev::c(folder!(
    "memory.nand_combo, boards.hwid: SB-019 (04.11.04), from HWID 1465: D450 4341445 (also 4341501) 'COMBO NMP DCT4 \
     128M NOR + 8M SRAM' TBGA48 -> 4347029 'COMBO 128M NOR + 16M UTRAM FBGA44', which needs MCU SW G4.63 or later \
     (Z-SB/Combo Memory (D450) changed_alt p.1)"
));

/// HWID 1040: the baseline.
pub static NHL4JX_1040: Board = Board {
    id: "nhl4jx-1040",
    title: "Nokia 7250i (NHL-4JX), HWID 1040",
    hwid: Fact::c(HwidRange::one("1040"), folder!("boards.hwid (SB-014)")),
    nodes: &[&NODE_1040],
    links: &[],
    clocks: &shared::clocks::GSM_26MHZ,
    bands: BANDS,
    step_node: &NODE_1040,
    ui_node: &NODE_1040,
    keys: &shared::keypad::KEYPAD_22,
    // 720 mAh, as the manual the 7250 line shares rates it
    battery: Some(&power::BLD3_720MAH),
    draw_ma: shared::uem::DRAW_MA,
    legality: &[],
    bulletins: &[],
    connectors: &shared::connectors::CONNECTORS,
    poses: &[],
};

/// HWID 1455: the HELGO73A, TB3_14, the power chip's alternate (SB-014).
pub static NHL4JX_1455: Board = Board {
    id: "nhl4jx-1455",
    title: "Nokia 7250i (NHL-4JX), HWID 1455",
    hwid: Fact::c(HwidRange::one("1455"), folder!("boards.hwid (SB-014)")),
    nodes: &[&NODE_1455],
    links: &[],
    clocks: &shared::clocks::GSM_26MHZ,
    bands: BANDS,
    step_node: &NODE_1455,
    ui_node: &NODE_1455,
    keys: &shared::keypad::KEYPAD_22,
    battery: Some(&power::BLD3_720MAH),
    draw_ma: shared::uem::DRAW_MA,
    legality: &[],
    bulletins: &[SB_014, SB_014_UEMK],
    connectors: &shared::connectors::CONNECTORS,
    poses: &[],
};

/// HWID 1465: a new VCTCXO (SB-017) and, by SB-019, the combo 4347029, which needs MCU SW G4.63 or later.
pub static NHL4JX_1465: Board = Board {
    id: "nhl4jx-1465",
    title: "Nokia 7250i (NHL-4JX), HWID 1465",
    hwid: Fact::c(
        HwidRange::one("1465"),
        folder!("boards.hwid (SB-017, whose PDF does not open)"),
    ),
    nodes: &[&NODE_1465],
    links: &[],
    clocks: &shared::clocks::GSM_26MHZ,
    bands: BANDS,
    step_node: &NODE_1465,
    ui_node: &NODE_1465,
    keys: &shared::keypad::KEYPAD_22,
    battery: Some(&power::BLD3_720MAH),
    draw_ma: shared::uem::DRAW_MA,
    legality: &[Legality::min_sw(
        ImageRole::Mcu,
        Some(PartRef::Mem(&combo::COMBO_4347029)),
        "4.63",
        Ev::c(folder!(
            "boards.hwid: combo 4347029 needs MCU SW G4.63 or later (SB-019, Combo Memory (D450) changed_alt p.1)"
        )),
    )],
    bulletins: &[SB_014, SB_014_UEMK, SB_017, SB_019],
    connectors: &shared::connectors::CONNECTORS,
    poses: &[],
};

/// How an NHL-4JX build's package is read: the 6610i's rule (`super::rm37`). Its builds run the 6610i's SW-type test,
/// and with no product file 5.41 stops at the firmware's service-required screen as 03.10 does, so the SW-type record
/// is written from the image.
static PACKAGE: PackageRule = PackageRule {
    form: PackageForm::DataPackage,
    variant: VariantBy::ProductFile,
    sw_type: Some(SwTypeRule::FromImage),
    pm_sources: Fact::c(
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
        "survey:boards; survey:dossiers (5.41 laid from 7250I.PM, and \
         without a product file -- the SW-type record derived from the image and the receive tuning made, laid \
         alone -- passes the factory's three stage checks, starts to the idle screen, registers on the DSP's own \
         code and meets the scenario goldens; the stand-in is refused, its program not admitted, survey:dossiers) \
         [C:run]",
    ),
    made: Fact::d(
        &shared::tuning::RX_TUNING,
        "survey:dossiers: the DSP's own code asks PM record 1 \
         for its receive tuning at its start, as the 6610i's does; laid without it, 5.41's receiver locks only \
         after 1.6 to 1.8 G steps, past the scenario tier's timeouts; with RH-20's receive tuning, made from the \
         emulated board's model (shared::tuning), it registers by 400 M steps and its bare die meets the goldens \
         [C:run, D, R]",
    ),
    settings: None,
    first_start: None,
    loader: None,
    procedure: ProcedureId("dct4"),
    content_id: None,
    ev: Ev::c(
        "survey:dossiers (Data Package installers, a product code's .ini per sales package; the SW-type test, the \
         6610i's rule)",
    ),
};

/// APAC-S Plum Malaysia, the reference variant: the product code `7250I.PM` carries (record 4/4), language and content
/// packs `s`.
pub static APAC_S_PLUM_MALAYSIA: Variant = Variant {
    code: Fact::c("0511304", "survey:boards (7250I.PM's product code)"),
    group: Fact::c("APAC-S Plum Malaysia", "survey:boards (0511304.ini)"),
    operator: None,
    packs: &[
        (ImageRole::Ppm, Fact::c("s", "survey:boards (0511304.ini's PpmId)")),
        (
            ImageRole::Ucp,
            Fact::c("s", "survey:boards (0511304.ini's ContentPackageId)"),
        ),
    ],
    version: None,
    ev: Ev::c("survey:boards (the variant of the reference die)"),
};

/// The product file every NHL-4JX reference die is written from.
const PM: FilePin = FilePin {
    name: "7250I.PM",
    digest: Digest {
        size: 3101,
        sha256: "4b40b8f6cd292377e36759560684c17666bdc50a8e9e3bfea9d7cb6ecd6d2fd3",
    },
};

/// What 5.41's reference die is made of: DP 9.0's members for product code 0511304.
static PINS_0541: BuildPins = BuildPins {
    package: FilePin {
        name: "NHL-4JX_dp_v_9[1].0_MCUSW5_41.exe",
        digest: Digest {
            size: 33_207_029,
            sha256: "b9ad02faf739115703fe82a51ea83cd837b704cfe27365853c49b22608c52cf4",
        },
    },
    variant_package: None,
    container: None,
    members: &[
        (ImageRole::Mcu, "nhl4jx05.410"),
        (ImageRole::Ucp, "nhl4jx05.41.ucp_s"),
        (ImageRole::Ppm, "nhl4jx05.41s"),
    ],
    pack_digests: &[
        Digest {
            size: 693_457,
            sha256: "f365c8d7418ccc209525c8bc98aa3bccb683b28c75e5f944f96a4162d354b70e",
        },
        Digest {
            size: 1_688_545,
            sha256: "e4d2cf22b49d265f4a38ba508ff26d09e72b055aea7373a211b9ccce11e57b63",
        },
    ],
    product_file: Some(PM),
    mcu: Some(Digest {
        size: 6_275_400,
        sha256: "c5645aff4e7e95594cd8fd7fb27bc63c4efea29342390e198d42aec09e57e78f",
    }),
    board: &NHL4JX_1040,
    settings: Fact::d(&shared::settings::AUTO_UPDATE_10, shared::settings::AUTO_UPDATE_WHY),
    ev: Ev::c(
        "survey:boards (the package and its members, the catalog's builds.yaml of dct4/7250i-nhl4jx); the \
         stamps of ngfxe factory build (their inputs' sizes and SHA-256s, the MCU image's) [C:run]",
    ),
};

/// MCU SW 05.41 (the catalog's build `c5645aff4e7e9559…`), verified: its reference die laid from `7250I.PM` and its die
/// without a product file, both pinned; its scenario goldens in the 6610i's `rm37` shard; its content caps measured on
/// the die (`survey:dossiers`). It runs its pairing's DSP default, the DSP's own code: the stand-in does not admit its
/// program.
pub static V0541: Build = Verified {
    id: "nhl4jx-v0541",
    title: "7250i NHL-4JX, MCU 05.41",
    images: &[ImageVersion::mcu("NHL-4JX", 5, 41)],
    variants: &[&APAC_S_PLUM_MALAYSIA],
    content: &content::NHL4JX_0541,
    pins: &PINS_0541,
    recorded_dsp: builds::OWN_CODE,
    dsp_programs: &[shared::dsp::program(
        "b38d01a04e47d07290ca77e6cd33263e7fdf5f42182128d7fab6b78ce9a64900",
        524_028,
    )],
    accessory_ids: &shared::accessory_ids::RM37_NHL4,
    die: "7ff62994bfacfe6589b9910a3ebe9b8d38e0f5010a3d0f9c4d698875077e8326",
    bare_die: Some("84f69542cd8f83293b2be25c066188d0b919dc5dce472393bf7844de62f63ab6"),
    shard: builds::SHARD_RM37,
    ev: Ev::c(
        "the product catalog, its folder dct4/7250i-nhl4jx, builds.yaml: the build \
         c5645aff4e7e95594cd8fd7fb27bc63c4efea29342390e198d42aec09e57e78f (MCU 5.41); survey:boards; survey:dossiers \
         (its dies, its scenario tier on the rm37 shard) [C:run]",
    ),
}
.build();

/// NHL-4JX, the Nokia 7250i.
pub static PRODUCT: Product = Product {
    designator: "NHL-4JX",
    names: &["Nokia 7250i"],
    label: Fact::c(
        "DCT-4",
        "the product catalog, its folder dct4/7250i-nhl4jx, identity.label (its statements' label token)",
    ),
    parent: None,
    aliases: &[],
    boards: &[&NHL4JX_1040, &NHL4JX_1455, &NHL4JX_1465],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "NHL-4JX",
        }],
        boards: &[&NHL4JX_1040, &NHL4JX_1455, &NHL4JX_1465],
        package: Some(&PACKAGE),
        landmarks: Some(SetKey("dct4")),
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::c(
            "the product catalog, its folder dct4/7250i-nhl4jx, builds.yaml: its builds' images spell \
             NHL-4JX; the built-in landmark set resolves its six landmarks in 5.41 (survey:dossiers); a build nobody \
             verified runs the DSP's own code (design:architecture), and none of its programs is one the stand-in admits \
             (survey:dossiers)",
        ),
    }],
    builds: &[&V0541],
    variants: &[&APAC_S_PLUM_MALAYSIA],
    reference_variant: Some(&APAC_S_PLUM_MALAYSIA),
    default_skin: Some("nhl-4jx/green"),
    radio: Fact::c(
        &[RadioSystem::Gsm, RadioSystem::Gprs],
        folder!("identity.radio: EGSM 900 / GSM 1800 / GSM 1900 triple band; GPRS (Z/01-nhl4jx-genl p.3)"),
    ),
    abilities: Abilities {
        cache_menu: Fact::c(
            Some("Services › Clear the cache"),
            "survey:runs: 05.41: a small WML page opened, the phone switched off and on, the same address opened \
             again: its browser shows the page of before and asks the network for nothing; the last line of Services \
             is Clear the cache [C:run]",
        ),
        ..shared::content::all_abilities(
            "the product catalog, its folder dct4/7250i-nhl4jx, firmware.java: MIDP 1.0, CLDC 1.0 [C:fw]",
            "the product catalog, its folder dct4/7250i-nhl4jx, spec.media: a browser for WML and XHTML pages [W]",
            3,
            Fact::c(
                NetProgram::No,
                "survey:firmware: 05.41's image names no protocol of an e-mail program (SMTP, POP3, IMAP4) and no Java \
                 suite for e-mail [C:fw]",
            ),
            Fact::c(
                NetProgram::Sent,
                "survey:runs: 05.41: Extras, Synchronisation: the operator's settings in the OTA settings format saved; \
                 contacts and calendar then the same as the service's, new ones in both directions, twice [C:run]",
            ),
        )
    },
    legality: &[],
};
