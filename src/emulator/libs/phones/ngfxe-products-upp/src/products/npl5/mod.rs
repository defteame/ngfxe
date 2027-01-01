// SPDX-License-Identifier: MPL-2.0

//! NPL-5 (Nokia 5140): one board and the pairing its builds run under, written from the 3220's and the 6220's literals
//! with the 5140's citations (the product catalog's folder `dct4/5140-npl5`).
//!
//! **The 3220's engine with the 6220's user side**: the 3220's die in its 173-ball package, UEMEK, HELGO85, combo
//! 4347043 and both camera parts (`super::rh37`); the 6220's X4 display modules, FM receiver on three GenIOs and 5 × 5
//! keypad matrix (`super::rh20`), plus two keys on column 0; its own infrared transceiver on the 6220's shutdown line.
//! Its latest build, 3.17, ran on the 3220's board with the 6220's panel model to the idle screen, registered, took
//! keys and rang for a call; of its build's facts it needed only the later DSP generation's mailbox \[C:run\].
//!
//! | Position | Part | Code | Model |
//! |---|---|---|---|
//! | D400, the die | UPP8M v3.5 LF, PBGA173 | 4371105 | `upp8m-v3.5-pbga173` |
//! | D200, the power chip | UEMEK v1.1, from SB-013 v2.0 | 4371701, 4376371 | `uemek` (v2.0's) |
//! | N500, the RF die | HELGO85 | 4371005 | `helgo` |
//! | D450, the combo memory | 128 Mbit NOR + 16 Mbit UtRAM | 4347043 | the 3220's literal |
//! | the display module | Samsung X4 v6.0, X4 v9.0 | 4850349, 4850835 | `x4` |
//! | D970, the camera accelerator | STV0900BE | 4377033 | `stv0900-3` \[S\] |
//! | the camera module | VGA, 640 × 480 | 4858023 | a sensor's size behind the accelerator |
//! | N356, the FM receiver | TEA5767HN | 4341427 | the 3-wire receiver |
//! | N350, the IrDA transceiver | CIM-50M5A | 4860183 | the UPP's IR lines, SD on GenIO 10 |
//! | N302 and N303, the compass | MagIC 1.01 with HMC1052L | 4376003, 4342161 | `magic`, CBUS device 7 |
//!
//! **The cover's contacts** (GenIO 18, 22, 2 and 25, as on the 3220) are a connector that takes the GPS shell when the
//! phone is made (`--fit cover=gps-shell`); with none (the default) they rest at their idle levels.
//!
//! **One board**: the boards before HWID 1705, with UPP8M v3.5. The documents print only 1705, from which UPP8M v4.2E
//! (4377011) is fitted with UEMEK v2.0 (SB-025), a die revision with no block row here.

use ngfxe_desc::companion::uem::{LightOutput, RadioRef, SoundOutput, UemSetup, UemThermometer, VolumeRef};
use ngfxe_desc::light::{self, Edge, Light, LightKind, LightPlace, LightSource, PmicLight};
use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{
    Abilities, Attach, Band, Board, Build, BuildPins, Companion, CompanionSetup, Digest, DspDefaults, DspImpl, Ev,
    Fact, FilePin, FirmwarePairing, Fitment, ImageIdentity, ImageRole, ImageVersion, LcdView, MadeRecord, NetProgram,
    Node, PackageForm, PackageRule, Part, PartRef, PmSource, PmSourceUse, ProcedureId, Product, RadioSystem, SetKey,
    Variant, VariantBy,
};
use ngfxe_parts::{camera, combo, fm, ir, panels, power, rf, sensor, uem, upp};

use crate::shared;
use crate::shared::builds::{self, Verified};
use crate::shared::volume;

pub mod accessories;
pub mod accessory_ids;
pub mod connectors;
pub mod content;
pub mod keypad;
pub mod profile;

/// Cites a cell of the 5140's catalog folder.
macro_rules! folder {
    ($cell:literal) => {
        concat!("the product catalog, its folder dct4/5140-npl5, ", $cell)
    };
}

/// Cites the 5140's dossier, with the part a fact rests on.
macro_rules! note {
    ($what:literal) => {
        concat!("survey:dossiers ", $what)
    };
}

/// The external RAM chip select's base.
const RAM_BASE: Fact<u32> = Fact::c(0x0300_0000, "prior:work; survey:boards");

/// D450, combo 4347043: 128 Mbit NOR and 16 Mbit UtRAM; the builds' RAM areas end in its 2 MiB window.
static COMBO: Part = Part {
    refdes: Fact::c("D450", folder!("memory.flash (the parts list p.20, p.50)")),
    fit: Fitment::One(PartRef::Mem(&combo::COMBO_4347043)),
    attach: &[
        Attach::Upp(UppPoint::FlashCs0),
        Attach::Upp(UppPoint::ExtRam {
            base: RAM_BASE,
            window: Fact::c(
                0x0020_0000,
                folder!("firmware.ram (the builds' RAM areas end at 0x03200000: the 16 Mbit UtRAM's 2 MiB window)"),
            ),
        }),
    ],
    ev: Ev::c(folder!(
        "memory.flash: combo 4347043 (alternative 4347111, interchangeable)"
    )),
};

/// The view: the whole 130 × 130 glass, cells 1..130. 3.17's X4 driver (one of the 6220's three) paints the 128 × 128
/// frame on cells 2..129 and its power-on clear leaves the glass's edge white, a one-pixel border \[C:run\].
const VIEW: Fact<LcdView> = Fact::c(
    LcdView {
        org_row: 1,
        org_col: 1,
        rows: 130,
        cols: 130,
    },
    "survey:boards (the 6220's view); survey:dossiers (3.17 paints 16,384 cells on the X4 model; a 130 x 130 glass); \
     the controller's whole RAM over 3.17's start-up screen, idle screen and main menu: the edge rows and columns 1 and \
     130 white [C:run]",
);

/// The display module: the 6220's Samsung X4 v6.0 (4850349) or X4 v9.0 (4850835), both on the X4 controller
/// (`survey:dossiers`: the spare-parts lists). 3.17 recognises the X4 on reset line GenIO 4; its pin table is the
/// 6220's \[C:run\].
static PANEL: Part = Part {
    refdes: Fact::Unknown("the module is a spare part of the documents read, not a position of the parts list"),
    fit: Fitment::One(PartRef::Panel(&panels::X4)),
    attach: &[Attach::Upp(UppPoint::Lcd {
        reset_genio: Fact::c(
            4,
            "survey:dossiers (the pin table the 6220's); survey:dossiers (the X4 recognised) [C:run]",
        ),
        view: VIEW,
    })],
    ev: Ev::c("survey:dossiers (the 6220's modules 4850349 and 4850835, both the X4 controller)"),
};

/// D970, the camera accelerator STV0900BE on the UIF camera port: CE on GenIO 26, its other control lines on GenIO 27,
/// 28 and 3, GenIO 1 enabling the regulators (the system module chapter p.28, table 14) \[C:fw\].
static CAMERA_HWA: Part = Part {
    refdes: Fact::c("D970", folder!("silicon.companions (the parts list p.20, p.23)")),
    fit: Fitment::One(PartRef::CameraHwa(&camera::STV0900BE)),
    attach: &[Attach::Upp(UppPoint::Camera {
        ce_genio: Fact::c(
            26,
            note!(
                "(the system module chapter p.28, table 14: GenIO 26 the CE of the accelerator and the camera) [C:fw]"
            ),
        ),
    })],
    ev: Ev::c(folder!(
        "silicon.companions: camera HW accelerator STV0900BE (D970, 4377033)"
    )),
};

/// The VGA camera module (4858023) behind the accelerator, the 3220's.
static CAMERA_MODULE: Part = Part {
    refdes: Fact::Unknown("the module is a spare part of the documents read, not a position of the parts list"),
    fit: Fitment::One(PartRef::CameraModule(&camera::VGA_4858023)),
    attach: &[Attach::Upp(UppPoint::CameraSensor)],
    ev: Ev::c("survey:dossiers (the 3220's two parts: STV0900BE and the VGA module 4858023)"),
};

/// N500, the HELGO85 on the family's RF control bus and reset line ([`shared::rf`]); 3.17 tunes, receives and
/// registers on it \[C:run\].
static RF: Part = Part {
    refdes: Fact::c("N500", folder!("silicon.rf (the parts list p.23-24)")),
    fit: Fitment::One(PartRef::Rf(&rf::HELGO85_4371005)),
    attach: &[shared::rf::RF_BUS],
    ev: Ev::c(folder!("silicon.rf: HELGO85 PBFREE TFBGA88, 4371005 (N500)")),
};

/// N350, the IrDA transceiver on the UPP's IR lines, SD on GenIO 10, active high. 3.17's IrDA HAL is the 6220's: it
/// drives GenIO 10 to 0 to power the transceiver up and to 1 to shut it (`0x01159BBA`, `0x01159BFC`; RH-20 04.08
/// `0x013A6058`, `0x013A60A0`) \[C:run\].
static IRDA: Part = Part {
    refdes: Fact::c("N350", folder!("parts.irda")),
    fit: Fitment::One(PartRef::Ir(&ir::CIM_50M5A)),
    attach: &[Attach::Upp(UppPoint::Ir {
        sd_genio: Fact::c(10, note!("(3.17's IrDA HAL, the 6220's) [C:run]")),
        sd_active_high: Fact::c(true, note!("(0 powers it up, 1 shuts it) [C:run]")),
    })],
    ev: Ev::c(note!("(the IrDA HAL, the catalog's parts.irda)")),
};

/// N302 with N303, the compass (`ngfxe-part-sensor`'s `magic`): the MagIC 1.01 reading the HMC1052L, a CBUS device
/// beside the UEMEK. 3.17 reads its presence at every start, and the compass application measures every 24 ms or so
/// \[C:run\]; heading, field and turn are a person's settings.
static COMPASS: Part = Part {
    refdes: Fact::c("N302", note!("(the parts list: N302 MAGIC 1.01, N303 HMC1052L) [C:fw]")),
    fit: Fitment::One(PartRef::Compass(&sensor::MAGIC_1_01)),
    attach: &[Attach::Upp(UppPoint::Cbus {
        device: Fact::c(
            7,
            note!("(3.17's MagIC wrappers call the CBUS driver with device 7, 0x010EE150 and 0x010EE194) [C:run]"),
        ),
    })],
    ev: Ev::c(note!(
        "(the system module chapter pp.38, 43-64: the MagIC a CBUS slave beside the UEMEK, sharing CBUSCLK, CBUSDA and \
         CBUSENX) [C:fw]"
    )),
};

/// N356, the FM receiver in 3-wire mode on the 6220's lines, its 32 kHz reference on GenIO 24 (the system module
/// chapter p.29, table 15) \[C:fw\]. It works on 3.17.
static FM: Part = Part {
    refdes: Fact::c("N356", folder!("parts.fm (the parts list p.23-24)")),
    fit: Fitment::One(PartRef::Fm(&fm::TEA5767HN)),
    attach: &[Attach::Upp(UppPoint::Genio3Wire {
        wr: Fact::c(
            8,
            note!("(the system module chapter p.29, table 15: GenIO 8 FMWrEn) [C:fw]"),
        ),
        clk: Fact::c(
            11,
            note!("(the system module chapter p.29, table 15: GenIO 11 FMCtrlClk) [C:fw]"),
        ),
        data: Fact::c(
            12,
            note!("(the system module chapter p.29, table 15: GenIO 12 FMCtrlDa) [C:fw]"),
        ),
    })],
    ev: Ev::c(folder!("parts.fm: TEA5767HN LQFP40 (N356, 4341427)")),
};

/// The 5140's sounds at their defaults ([`volume`]).
static VOLUME: [VolumeRef; 3] = [
    volume::key_tones(SoundOutput::Ear, 9),
    volume::ringing(SoundOutput::Pa, 16),
    volume::call(4),
];

/// The FM radio on the loudspeaker, device 2's `0x15` 0x38C0 and `0x17` 0x0FDF, and on a headset, its `0x16` 0xF8E7.
static RADIO: [RadioRef; 2] = [
    volume::radio_loudspeaker(SoundOutput::Pa, 14, 15, 0),
    // through the receiver's own input: out on HF, the attenuator at its loudest
    RadioRef {
        name: "the radio on a headset",
        output: SoundOutput::Hf,
        input: None,
        code: Fact::c(7, volume::RADIO_RUN),
        below_db: Fact::s(0, volume::RADIO_LEVEL),
    },
];

/// The board's UEMEK setup: the family's scenario and levels ([`shared::uem`]), as on the 3220, and DLIGHT on both LED
/// groups, whose sinks hang on the VLED converter CALLED1 enables (the system module chapter pp.68–70; the schematic's
/// UI page, traced by eye) \[C:fw, D\].
static UEM_SETUP: UemSetup = UemSetup {
    adc: &shared::uem::ADC_CHARGED_NOTHING_PLUGGED,
    charger: shared::uem::CHARGER_LEVELS,
    headset: shared::uem::HEADSET_LEVELS,
    backup: shared::uem::BACKUP_CHARGED,
    lights: Fact::d(
        shared::uem::DLIGHT_LIGHTS_BOTH,
        note!("(the display's, the keypad's and the spirit level's LEDs on DLIGHT; KLIGHT drives nothing) [C:fw, D]"),
    ),
    thermometer: Some(&THERMOMETER),
    buzzer: None,
    fm_input: None,
    mic_gain: None,
    earpiece_below_db: None,
    volume: &VOLUME,
    scale: None,
    radio: &RADIO,
};

/// The thermometer: the NTC at the foot of a divider from VANA, its ends on channel 7 and the UEMEK's slot 14, read by
/// 3.17's routine `0x01163BBC` (five samples each) \[C:fw\]. The node puts 25 °C on both channels at power-on: if
/// 3.17's first reading after a start is no temperature (both ends equal, every channel's default), it latches an
/// error and shows "-°C" until the next start \[C:run\].
static THERMOMETER: UemThermometer = UemThermometer {
    supply_channel: Fact::c(
        7,
        note!("(3.17's logical input 11, channel 7 by its A/D library's switch 0x011590CC) [C:fw]"),
    ),
    sense_channel: Fact::c(
        14,
        note!("(3.17's logical input 16, the UEMEK's slot 14 by its A/D library's switch 0x011590CC) [C:fw]"),
    ),
    supply_reading: Fact::s(
        800,
        note!("(the supply end's level: any above the sense end's serves) [S]"),
    ),
    r_top_ohm: Fact::c(
        68_000,
        note!("(3.17's routine 0x01163BBC: 68000.0, the divider's resistor) [C:fw]"),
    ),
    r25_ohm: Fact::c(
        10_000,
        note!("(3.17's routine 0x01163BBC: 10000.0, the NTC at 25 C) [C:fw]"),
    ),
    beta_k: Fact::c(
        3380,
        note!("(3.17's routine 0x01163BBC: 3380.0 and 3380/298.15, the NTC's B) [C:fw]"),
    ),
};

/// D200, UEMEK v2.0 (4376371), fitted from SB-013 (15.11.04) on and interchangeable with the first boards' v1.1
/// (4371701, recorded as the board's bulletin).
const UEMEK: Companion = Companion {
    part: &uem::UEMEK_2_0,
    setup: CompanionSetup::Uem(&UEM_SETUP),
};

/// The boards' UPP node: UPP8M v3.5 in its 173-ball package with the UEMEK, the HELGO85 and the 16 Mbit UtRAM combo.
/// The self-test wiring is the 6220's (the `hw_st` connection and function tables byte-identical) \[C:run\].
static NODE: Node = Node {
    id: "upp",
    silicon: &upp::UPP8M_V3_5_PBGA173,
    companions: &[UEMEK],
    parts: &[&COMBO, &PANEL, &CAMERA_HWA, &CAMERA_MODULE, &IRDA, &FM, &COMPASS, &RF],
    links: &shared::selftest::SELFTEST_NETS,
    lights: &LIGHTS,
};

/// The boards' lights: the display's and the keypad's LEDs on one line, DLIGHT, and the torch on CALLED2, which 3.17
/// lights through `DriverR` bit 5 while `#` is held \[C:run\]. KLIGHT drives nothing on NPL-5 (the schematic's UI page)
/// \[D\]. The spirit level's LED (V319) lights with the display's and has no row: it fits none of the light kinds \[D\].
/// None signals, so the stage's default is Minimal.
pub static LIGHTS: [Light; 3] = [
    Light {
        id: light::DISPLAY,
        kind: LightKind::Display,
        group: light::DISPLAY,
        leds: 0,
        rgb: None,
        place: LightPlace::FRONT,
        signals: false,
        source: LightSource::Output(PmicLight::Uem(LightOutput::Dlight)),
        ev: Ev::c(
            "the system module chapter pp.69-70 (the display's and the air bubble's LEDs: DLIGHT, a BJT current sink \
             from VLED) [C:fw]; survey:dossiers",
        ),
    },
    Light {
        id: light::KEYPAD,
        kind: LightKind::Keypad,
        group: light::KEYPAD,
        leds: 0,
        rgb: None,
        place: LightPlace::FRONT,
        signals: false,
        source: LightSource::Output(PmicLight::Uem(LightOutput::Dlight)),
        ev: Ev::c(
            "the system module chapter p.69 (the keyboard's LEDs: the DLIGHT line common to the display's and the \
             keypad's illumination) [C:fw]; survey:dossiers",
        ),
    },
    Light {
        id: TORCH,
        kind: LightKind::Torch,
        group: TORCH,
        leds: 1,
        rgb: None,
        place: LightPlace {
            edge: Edge::Top,
            from: 40,
            to: 60,
        },
        signals: false,
        source: LightSource::Output(PmicLight::Uem(LightOutput::Called2)),
        ev: Ev::c(
            "the system module chapter p.71 (the flashlight: CallLED2, 20 mA) and the parts list (V318, white, \
             20 mA) [C:fw]; survey:dossiers (3.17: DriverR bit 5 when # is held) [C:run]; its span on the top \
             edge chosen [S]",
        ),
    },
];

/// The torch's light id.
pub const TORCH: &str = "torch";

/// The three bands.
const BANDS: Fact<&[Band]> = Fact::c(
    &[Band::Egsm900, Band::Dcs1800, Band::Pcs1900],
    folder!("identity.radio: tri-band EGSM 900 / GSM 1800 / GSM 1900 (the general chapter p.3, p.9)"),
);

/// SB-013 (15.11.04): the power chip.
const SB_013: Ev = Ev::c(
    "SB-013 (15.11.04): D200 UEMEK v1.1 4371701 -> UEMEK v2.0 4376371, interchangeable; old material may be used \
     (the product catalog, its folder dct4/5140-npl5, silicon.pmic); answered by v2.0's part, whose \
     version 3.17's accessory layer takes (survey:dossiers) [C:fw, C:run]",
);

/// The boards before HWID 1705: UPP8M v3.5 (4371105) with UEMEK v1.1, from SB-013 v2.0.
pub static NPL5_R1: Board = Board {
    id: "npl5-r1",
    title: "Nokia 5140 (NPL-5), the boards before HWID 1705",
    hwid: Fact::Unknown(
        "the documents print HWID 1705 alone, from which UPP8M v4.2E is fitted (SB-025); the boards before it, which \
         carry UPP8M v3.5, print none (the catalog's boards.hwid)",
    ),
    nodes: &[&NODE],
    links: &[],
    clocks: &shared::clocks::GSM_26MHZ,
    bands: BANDS,
    step_node: &NODE,
    ui_node: &NODE,
    keys: &keypad::KEYPAD_NPL5,
    // 760 mAh, as the general chapter rates it
    battery: Some(&power::BL5B),
    draw_ma: shared::uem::DRAW_MA,
    legality: &[],
    bulletins: &[SB_013],
    // the Pop-Port and DC jack of the folder's `parts.connector`, the SIM holder, and the cover's contacts
    connectors: &connectors::CONNECTORS_NPL5,
    poses: &[],
};

/// The records the factory makes for a die laid without a product file: PM record 1's receive tuning for the DSP's own
/// code ([`shared::tuning`], as for RH-20 and RH-37) and record 4, the reference variant's whole product profile, which
/// also makes the phone name itself a 5140 ([`profile`]).
static MADE: [MadeRecord; 6] = [
    shared::tuning::RX_TUNING[0],
    shared::tuning::RX_TUNING[1],
    shared::tuning::RX_TUNING[2],
    profile::PROFILE[0],
    profile::PROFILE[1],
    profile::PROFILE[2],
];

/// How an NPL-5 build's package is read: a Data Package in the 6220's form (an installation set, members loose, no
/// `.dpc`) whose members Phoenix's resolver names for a product code's `.ini` (its language and content packs), laid by
/// `dct4-areas`: the S40 lay's stages (the phone's first boot extracts the content pack), each laying where the
/// containers' areas put it, the window to `0x019AFFFF` and the permanent memory from `0x019B0000` \[C:run\]. No product
/// file is known for the 5140 (names only), so every build's die is laid from its package alone, with the records the
/// factory makes ([`MADE`]). The stand-in does not serve the later DSP generation's program, so only the DSP's own
/// code runs.
static PACKAGE: PackageRule = PackageRule {
    form: PackageForm::DataPackage,
    variant: VariantBy::ProductFile,
    sw_type: None,
    pm_sources: Fact::c(
        &[PmSourceUse {
            source: PmSource::Bare,
            dsp: &[DspImpl::Lle],
        }],
        "survey:dossiers (3.17's die without a product file: with record 1's receive tuning laid at \
         0x019B0000 it registers on the DSP's own code; without it it reaches its idle screen and never camps) [C:run]",
    ),
    made: Fact::d(
        &MADE,
        "survey:dossiers: the later DSP generation asks PM record 1 for its receive tuning \
         and without it keeps its AGC's tables zero; RH-20's law, made from the emulated board's model \
         (shared::tuning); survey:dossiers (3.17 registers with a record 1, not without) [C:run, D]; record 4, the \
         product profile: the firmware's default with the items of the profile DP 18.0 names for product code \
         0514552 (euro.pp), read item by item from the package; its item 15 chooses the 5140's names where the \
         default chooses the 5140b's (profile) [C, C:run]",
    ),
    settings: None,
    first_start: None,
    loader: None,
    procedure: ProcedureId("dct4-areas"),
    content_id: None,
    ev: Ev::c(
        "survey:dossiers (DP 18.0: an installation set, 122 .ini files of which 111 product codes name \
         NPL-5, 11 language packs and 35 content packs; the MCU container's and the packs' erase areas) [C:run]",
    ),
};

/// Euro-A, red: product code 0514552, language and content packs `a`. The reference variant \[S\]: the package's first
/// Euro-A code, by the 3220's rule (`super::rh37`).
pub static EURO_A: Variant = Variant {
    code: Fact::s(
        "0514552",
        "survey:dossiers (DP 18.0's 0514552.ini: ProductType NPL-5, Euro-A, red); chosen: the first \
         Euro-A code",
    ),
    group: Fact::c("NPL-5 Euro-A, Red", "survey:dossiers (0514552.ini's Description)"),
    operator: None,
    packs: &[
        (ImageRole::Ppm, Fact::c("a", "survey:dossiers (0514552.ini's PpmId)")),
        (
            ImageRole::Ucp,
            Fact::c("a", "survey:dossiers (0514552.ini's ContentPackageId)"),
        ),
    ],
    version: None,
    ev: Ev::s("survey:dossiers (the variant of the reference die: no product file names one)"),
};

/// What 3.17's die is made from: DP 18.0 (EURO)'s members for product code 0514552, no product file.
static PINS_0317: BuildPins = BuildPins {
    package: FilePin {
        name: "NPL-5_v_18_0_EURO_mcusw_3_17-Apr22-105316.exe",
        digest: Digest {
            size: 50_089_464,
            sha256: "7a24b420ab4d7263c48bc725182a3a8558e3c60148e6431338514974d8a84f89",
        },
    },
    variant_package: None,
    container: None,
    members: &[
        (ImageRole::Mcu, "npl4_npl5_50pra3.170"),
        (ImageRole::Ucp, "npl4_npl5_50_3.17.ucp_a"),
        (ImageRole::Ppm, "npl4_npl5_50_3.17a"),
    ],
    pack_digests: &[
        Digest {
            size: 935_573,
            sha256: "fd0f46ed01b118ba230325c449193176dbb9e2f7872b0338410e6ba51af7f4b3",
        },
        Digest {
            size: 1_339_065,
            sha256: "a325697a6af4b57e15920cafd9f969ae6a215a4bba9557b78332c464e01deb1f",
        },
    ],
    product_file: None,
    mcu: Some(Digest {
        size: 8_224_868,
        sha256: "690dd5c5b12aed7b78f33dc610640cfceb4e10aae893d89939c2b11fc3f0891b",
    }),
    board: &NPL5_R1,
    settings: Fact::d(&shared::settings::AUTO_UPDATE_12, shared::settings::AUTO_UPDATE_WHY),
    ev: Ev::c(note!(
        "(DP 18.0, SB-020 of 22.04.05: the installation set's members for 0514552.ini; the MCU image decrypted and \
         verifying, its checksum closing) [C:run]"
    )),
};

/// The golden shard of the menu set `npl5` (the 5140's own menus: the five-way key's select opens the menu,
/// Applications is its ninth item).
const SHARD: &str = "tests/golden/scenarios/upp/npl5.json";

/// MCU SW 3.17 (dated 17-02-05), **verified**: the 5140's latest retail build. Its program is the later DSP
/// generation's, with the later MDI layout (`MAILBOX_RINGS_250_500`: the MCU's descriptor names it, and with it the
/// probe's dialogue completed) \[C:run\]. Its only die is laid by `dct4-areas` from the package alone (`bare_die` is
/// `None`). On the DSP's own code, its only mode, it boots, takes keys, makes and takes calls, plays tones, sends and
/// takes text messages and opens a GPRS session; its torch, compass, thermometer, FM radio and infrared work.
pub static V0317: Build = Verified {
    id: "npl5-v0317",
    title: "5140 NPL-5, MCU 03.17",
    images: &[ImageVersion::mcu("NPL-5", 3, 17)],
    variants: &[&EURO_A],
    content: &content::NPL5_0317,
    pins: &PINS_0317,
    recorded_dsp: builds::OWN_CODE,
    dsp_programs: &[shared::dsp::program_with(
        "e1ce2c512230d5d8fac7c46009fb44efdd2ceb9b384a9f42d862505c14656375",
        589_564,
        shared::dsp::MAILBOX_RINGS_250_500,
    )],
    accessory_ids: &accessory_ids::NPL5_0317,
    die: "ae7db99b4b97e03055d9d349bc59ffcbb74063d328f9335116da2e2cee9fd832",
    bare_die: None,
    shard: SHARD,
    ev: Ev::c(
        "the product catalog, its folder dct4/5140-npl5, builds.yaml: the build \
         690dd5c5b12aed7b78f33dc610640cfceb4e10aae893d89939c2b11fc3f0891b (MCU 3.17); survey:dossiers (its die by \
         ngfxe factory build: dct4-areas r1, 61 content files extracted, the factory set answered, the phone off; it \
         starts to its idle screen, registers, takes keys and rings for a call on the DSP's own code) [C:run]; re-made \
         under the thermometer reading 25 °C from power-on, one byte of the permanent memory moved (design:architecture; \
         survey:dossiers) [C:run]; survey:dossiers (the Verified bar met on the DSP's own code, its shard the npl5 set's) \
         [C:run]; re-made with the product profile naming the phone a 5140 (profile): the permanent memory's record 4 \
         laid, 304 bytes of the die moved, every checkpoint of its shard met, Gammu's identify answering NPL-5 [C:run]; \
         re-made with the whole profile of product code 0514552, six items more (profile) [C:run]",
    ),
}
.build();

/// NPL-5, the Nokia 5140.
pub static PRODUCT: Product = Product {
    designator: "NPL-5",
    names: &["Nokia 5140"],
    label: Fact::c(
        "DCT-4",
        "the product catalog, its folder dct4/5140-npl5, identity.label (its statements' label token)",
    ),
    parent: None,
    aliases: &[],
    boards: &[&NPL5_R1],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "NPL-5",
        }],
        boards: &[&NPL5_R1],
        package: Some(&PACKAGE),
        landmarks: Some(SetKey("dct4")),
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::c(
            "the product catalog, its folder dct4/5140-npl5, builds.yaml: its builds' images spell NPL-5 \
             (and name NPL-4 beside it); the built-in landmark set resolves its six landmarks in 3.17, 3.15 and 3.10 \
             (survey:dossiers) [C:run]; its programs are the later DSP generation's, which the \
             stand-in does not serve (survey:dossiers): the DSP's own code (design:architecture)",
        ),
    }],
    builds: &[&V0317],
    variants: &[&EURO_A],
    reference_variant: Some(&EURO_A),
    // the catalog's lead picture: the blue front, the larger of the package's two [S]
    default_skin: Some("npl-5/blue"),
    radio: Fact::c(
        &[RadioSystem::Gsm, RadioSystem::Gprs, RadioSystem::Egprs],
        folder!("identity.radio: HSCSD, GPRS class 10, EGPRS (EDGE) class 6 (the general chapter p.3, p.9, p.11-12)"),
    ),
    abilities: Abilities {
        cache_menu: Fact::c(
            None,
            "survey:runs: a small WML page opened, the phone switched off and on, the same address opened again: its \
             browser asks the network for it again [C:run]",
        ),
        ..shared::content::all_abilities(
            "the product catalog, its folder dct4/5140-npl5, firmware.java: MIDP 1.0 2.0, CLDC 1.1 [C:fw]",
            "the product catalog, its folder dct4/5140-npl5, spec.media: an XHTML browser [W]",
            3,
            Fact::c(
                NetProgram::Sent,
                "survey:firmware: 03.17's preinstalled Java program E-mail 5.01, by POP3 and IMAP4, sending by SMTP \
                 [C:fw]; with the operator's settings saved it fetches a mail by IMAP4, shows it and sends an answer by \
                 SMTP, at a date in 2026 too [C:run]",
            ),
            Fact::c(
                NetProgram::SENT_ALONE_BESIDE,
                "survey:runs: 03.17: Organiser, Synchronisation: the settings saved from the operator's message; contacts \
                 and calendar then the same as the service's, new ones in both directions, twice [C:run]; without a \
                 hardware version the phone starts again as a session begins, with one it goes through; settings that \
                 come beside an earlier set are kept as a second one, and the first stays the active one [C:run]",
            ),
        )
    },
    legality: &[],
};
