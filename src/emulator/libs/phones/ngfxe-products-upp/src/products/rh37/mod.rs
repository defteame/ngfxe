// SPDX-License-Identifier: MPL-2.0

//! RH-37 (Nokia 3220): one board and the pairing its builds run under, written from the 6220's literals with the
//! 3220's parts and citations (the product catalog's folder `dct4/3220-rh37`).
//!
//! **The 6220's machine with the 3220's parts**: the same die in another package, the same kind of combo memory, the
//! same self-test connection table and camera control lines. New: the UEMEK, keys on pins and lines, the later DSP
//! generation's start and mailbox, the HELGO85, a content image laid by `dct4-image`, and a VGA sensor.
//!
//! | Position | Part | Code | Model |
//! |---|---|---|---|
//! | D2800, the die | UPP8M v3.5 LF, PBGA173 | 4371105 | `upp8m-v3.5-pbga173`: v3.5's blocks |
//! | D2200, the power chip | UEMEK v2.0 | 4376371 | `uemek` |
//! | N7500, the RF die | HELGO85 | 4371005 | `helgo` |
//! | D3000, the combo memory | 128 Mbit NOR + 16 Mbit UtRAM | 4347043 | the A-die's NOR, borrowed \[S\] |
//! | I008, the display | the Amazon active-matrix module | 4850833 | `amazon` |
//! | D1470, the camera accelerator | STV0900BE | 4377033 | `stv0900-3` \[S\] |
//! | I011, the camera module | VGA, 640 × 480 | 4858023 | a sensor's size behind the accelerator |
//!
//! **Absent**: FM receiver, infrared and Bluetooth; their options are left out. **The cover's contacts** (piece 7:
//! GenIO 18, 22, 2 and 25) are the connector `cover`: latches as on every other board with no cover (the default); with
//! the Fun Shell (`--fit cover=fun-shell`), the cover's presence and its open-drain bus on the board's pull-ups
//! (`ngfxe_part_input::cover`).
//!
//! **One board**: HWID 6253, the only hardware id the documents print (PWB 1cna_62 and later, with a new power switch).
//! Earlier boards print none \[U\]; the firmware does not see the power switch \[D\].

use ngfxe_desc::companion::uem::{LightOutput, SoundOutput, UemSetup, VolumeRef};
use ngfxe_desc::light::{self, Edge, Light, LightKind, LightPin, LightPlace, LightSource, PmicLight};
use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{
    Abilities, Attach, Band, Board, Build, BuildPins, Companion, CompanionSetup, Digest, DspDefaults, DspImpl, Ev,
    Fact, FilePin, FirmwarePairing, Fitment, HwidRange, ImageIdentity, ImageRole, ImageVersion, LcdView, NetProgram,
    Node, PackageForm, PackageRule, Part, PartRef, PmSource, PmSourceUse, ProcedureId, Product, RadioSystem, SetKey,
    Variant, VariantBy,
};
use ngfxe_parts::{camera, combo, panels, power, rf, uem, upp};

use crate::shared;
use crate::shared::builds::{self, Verified};
use crate::shared::volume;

pub mod accessories;
pub mod accessory_ids;
pub mod connectors;
pub mod content;
pub mod keypad;

/// Cites a cell of the 3220's catalog folder.
macro_rules! folder {
    ($cell:literal) => {
        concat!("the product catalog, its folder dct4/3220-rh37, ", $cell)
    };
}

/// The external RAM chip select's base.
const RAM_BASE: Fact<u32> = Fact::c(0x0300_0000, "prior:work; survey:boards");

/// D3000, combo 4347043: 128 Mbit NOR and 16 Mbit UtRAM; the builds' RAM areas end in its 2 MiB window.
static COMBO: Part = Part {
    refdes: Fact::c("D3000", folder!("memory.nand_combo (the parts list p.15)")),
    fit: Fitment::One(PartRef::Mem(&combo::COMBO_4347043)),
    attach: &[
        Attach::Upp(UppPoint::FlashCs0),
        Attach::Upp(UppPoint::ExtRam {
            base: RAM_BASE,
            window: Fact::c(
                0x0020_0000,
                "survey:dossiers (the builds' RAM areas end at 0x03200000: the 16 Mbit UtRAM's 2 MiB window)",
            ),
        }),
    ],
    ev: Ev::c("survey:dossiers"),
};

/// The view: the whole 130 × 130 glass, controller cells 1..130 on both axes. 06.22 clears all 132 × 132 cells in each
/// screen's background colour and paints its 128 × 128 frame on cells 2..129, so the glass's edge is a one-pixel border
/// in that colour: white on the start-up screens and in the menus, black under the idle screen's wallpaper \[C:run\].
const VIEW: Fact<LcdView> = Fact::c(
    LcdView {
        org_row: 1,
        org_col: 1,
        rows: 130,
        cols: 130,
    },
    "survey:dossiers (a 130 x 130 glass); 06.22 over the controller's whole RAM: each screen clears all 132 x 132 cells \
     in its background colour and paints its frame on rows and columns 2..129, the edge rows and columns 1 and 130 white \
     on the start-up screens and in the main menu, black at the idle screen [C:run]",
);

/// I008, the Amazon module on the UIF's 9-bit link. Its reset line is the 6220's GenIO 4: on that wiring the builds'
/// Amazon driver brought the panel up and painted it \[C:run, D\].
static PANEL: Part = Part {
    refdes: Fact::c("I008", folder!("parts.display (the parts list p.6)")),
    fit: Fitment::One(PartRef::Panel(&panels::AMAZON_4850833)),
    attach: &[Attach::Upp(UppPoint::Lcd {
        reset_genio: Fact::d(
            4,
            "survey:dossiers (the panel out of reset on the 6220's line, survey:boards, in the run)",
        ),
        view: VIEW,
    })],
    ev: Ev::c("survey:dossiers"),
};

/// D1470, the camera accelerator STV0900BE on the UIF camera port and the 6220's control lines; GenIO 1 enables the
/// camera's regulator (`survey:dossiers`: the schematic's sheet A-5 \[C:fw\], its tracing \[D\]).
static CAMERA_HWA: Part = Part {
    refdes: Fact::c("D1470", folder!("silicon.companions (the parts list p.15)")),
    fit: Fitment::One(PartRef::CameraHwa(&camera::STV0900BE)),
    attach: &[Attach::Upp(UppPoint::Camera {
        ce_genio: Fact::c(
            26,
            "survey:dossiers (the schematic's sheet A-5: the 6220's control lines, GenIO 26, 27, 28 and 3)",
        ),
    })],
    ev: Ev::c("survey:dossiers"),
};

/// I011, the VGA camera module (4858023), behind the accelerator's v3.x model.
static CAMERA_MODULE: Part = Part {
    refdes: Fact::c("I011", folder!("parts.camera (the parts list p.6)")),
    fit: Fitment::One(PartRef::CameraModule(&camera::VGA_4858023)),
    attach: &[Attach::Upp(UppPoint::CameraSensor)],
    ev: Ev::c("survey:dossiers"),
};

/// N7500, the HELGO85 on the family's RF control bus and reset line ([`shared::rf`]); the 3220's builds tune, receive
/// and register on it \[C:run\].
static RF: Part = Part {
    refdes: Fact::c("N7500", folder!("silicon.rf (the parts list pp.16-17)")),
    fit: Fitment::One(PartRef::Rf(&rf::HELGO85_4371005)),
    attach: &[shared::rf::RF_BUS],
    ev: Ev::c("survey:dossiers"),
};

/// The 3220's sounds at their defaults ([`volume`]).
static VOLUME: [VolumeRef; 3] = [
    volume::key_tones(SoundOutput::Ear, 7),
    volume::ringing(SoundOutput::Pa, 19),
    volume::call(8),
];

/// The board's UEMEK setup: the family's scenario and levels ([`shared::uem`]; the UEMEK's first device is the UEM's
/// file), on which the 3220's builds reach their idle screen, register and take a call \[C:run\]; DLIGHT lights both LED
/// groups ([`LIGHTS`]).
static UEM_SETUP: UemSetup = UemSetup {
    adc: &shared::uem::ADC_CHARGED_NOTHING_PLUGGED,
    charger: shared::uem::CHARGER_LEVELS,
    headset: shared::uem::HEADSET_LEVELS,
    backup: shared::uem::BACKUP_CHARGED,
    lights: Fact::d(
        shared::uem::DLIGHT_LIGHTS_BOTH,
        "survey:dossiers (the white LEDs: three for the display and two for the keypad on one step-up converter, \
         the keypad's switched by GenIO 19 and lit only with the display's light)",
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

/// The red grip LEDs: about 630 nm (`survey:dossiers`: the part types \[C:fw\], their colours \[W\]); that CIE 1931
/// colour clipped into sRGB is pure red \[D\].
const RED: Option<[u8; 3]> = Some([255, 0, 0]);
/// The yellow-green grip LEDs \[S\]: about 572 nm, just past sRGB's yellow (255, 241, 0 \[D\]) in CIE 1931. The phone
/// and its users call it green, and the two mixed yellow (`survey:dossiers` \[W\]), so it is a lime green that mixes
/// with the red in linear light to yellow (255, 225, 0).
const GREEN: Option<[u8; 3]> = Some([150, 255, 0]);

/// Span of the upper grips' three LEDs a side, percent of the phone's length from the top: high on the long edges
/// (`survey:dossiers`: the placement drawing \[C:fw\]), the translucent grip's span on the Fun Shell's front picture
/// (rows 170 to 604 of the phone's 25 to 1217) \[D\]. The skin package `rh-37`'s `lights` entries place the grip
/// lights on each picture by their outlines.
const UPPER: (u8, u8) = (12, 49);
/// Span of the lower grips' two LEDs a side: low on the long edges, rows 764 to 1124 of the same picture \[D\].
const LOWER: (u8, u8) = (62, 92);

/// One grip light: a signal LED group on a GenIO pin, gated by one of the UEMEK's dimmers.
macro_rules! grip {
    ($id:literal, $group:literal, $leds:literal, $rgb:expr, $edge:ident, $span:expr, $genio:literal, $dimmer:ident, $ev:literal) => {
        Light {
            id: $id,
            kind: LightKind::Signal,
            group: $group,
            leds: $leds,
            rgb: $rgb,
            place: LightPlace {
                edge: Edge::$edge,
                from: $span.0,
                to: $span.1,
            },
            signals: true,
            source: LightSource::Gated {
                pin: LightPin::genio($genio),
                output: PmicLight::Uem(LightOutput::$dimmer),
            },
            ev: Ev::d($ev),
        }
    };
}

/// HWID 6253's lights: the display's three white LEDs on DLIGHT; the keypad's two, switched by GenIO 19 and lit only
/// with the display's light (they hang on its step-up converter); and ten grip LEDs on eight GenIOs, each lit while its
/// pin is high and its group's dimmer conducts: KLIGHT for the upper grips, CALLED2 (the board's KLIGHT2) for the
/// lower. The pins are the firmware's light table's, identical in the five builds read \[C:run\], and the schematic's
/// \[C:fw\]; left and right follow the documents' front view \[D\]. The grips flash for calls and messages and to a
/// ringing tone's beat.
pub static LIGHTS: [Light; 10] = [
    Light {
        id: light::DISPLAY,
        kind: LightKind::Display,
        group: light::DISPLAY,
        leds: 3,
        rgb: None,
        place: LightPlace::FRONT,
        signals: false,
        source: LightSource::Output(PmicLight::Uem(LightOutput::Dlight)),
        ev: Ev::c(
            "survey:dossiers (the display's three white LEDs in the LCD module, on a step-up converter DLIGHT \
             switches and levels); survey:dossiers",
        ),
    },
    Light {
        id: light::KEYPAD,
        kind: LightKind::Keypad,
        group: light::KEYPAD,
        leds: 2,
        rgb: None,
        place: LightPlace::FRONT,
        signals: false,
        source: LightSource::Gated {
            pin: LightPin::genio(19),
            output: PmicLight::Uem(LightOutput::Dlight),
        },
        ev: Ev::c(
            "survey:dossiers (GenIO 19 lights only the two keypad LEDs, and only with DLIGHT on: they hang on the \
             display's converter; the schematic's sheet A-6 and the system module chapter) [C:fw]; survey:dossiers",
        ),
    },
    grip!(
        "grip.upper-left.red",
        "grip.upper-left",
        1,
        RED,
        Left,
        UPPER,
        11,
        Klight,
        "survey:dossiers (the light state's bit 10: GenIO 11, upper left, red; KLIGHT the upper grips' dimmer) [C:run]; \
         survey:dossiers [C:fw]; the side the documents' front view [D]"
    ),
    grip!(
        "grip.upper-left.green",
        "grip.upper-left",
        2,
        GREEN,
        Left,
        UPPER,
        8,
        Klight,
        "survey:dossiers (bit 9: GenIO 8, upper left, the two greens) [C:run]; survey:dossiers [C:fw]; the side [D]"
    ),
    grip!(
        "grip.upper-right.red",
        "grip.upper-right",
        1,
        RED,
        Right,
        UPPER,
        13,
        Klight,
        "survey:dossiers (bit 8: GenIO 13, upper right, red) [C:run]; survey:dossiers [C:fw]; the side [D]"
    ),
    grip!(
        "grip.upper-right.green",
        "grip.upper-right",
        2,
        GREEN,
        Right,
        UPPER,
        12,
        Klight,
        "survey:dossiers (bit 7: GenIO 12, upper right, the two greens) [C:run]; survey:dossiers [C:fw]; the side [D]"
    ),
    grip!(
        "grip.lower-left.red",
        "grip.lower-left",
        1,
        RED,
        Left,
        LOWER,
        17,
        Called2,
        "survey:dossiers (bit 4: GenIO 17, lower left, red; CALLED2 the lower grips' dimmer) [C:run]; survey:dossiers \
         [C:fw]; the side [D]"
    ),
    grip!(
        "grip.lower-left.green",
        "grip.lower-left",
        1,
        GREEN,
        Left,
        LOWER,
        21,
        Called2,
        "survey:dossiers (bit 3: GenIO 21, lower left, green) [C:run]; survey:dossiers [C:fw]; the side [D]"
    ),
    grip!(
        "grip.lower-right.red",
        "grip.lower-right",
        1,
        RED,
        Right,
        LOWER,
        15,
        Called2,
        "survey:dossiers (bit 6: GenIO 15, lower right, red) [C:run]; survey:dossiers [C:fw]; the side [D]"
    ),
    grip!(
        "grip.lower-right.green",
        "grip.lower-right",
        1,
        GREEN,
        Right,
        LOWER,
        16,
        Called2,
        "survey:dossiers (bit 5: GenIO 16, lower right, green) [C:run]; survey:dossiers [C:fw]; the side [D]"
    ),
];

/// D2200, UEMEK v2.0 (4376371).
const UEMEK: Companion = Companion {
    part: &uem::UEMEK_2_0,
    setup: CompanionSetup::Uem(&UEM_SETUP),
};

/// HWID 6253's UPP node: UPP8M v3.5 in its 173-ball package with the UEMEK, the HELGO85 and the 16 Mbit UtRAM combo.
/// The self-test wiring is the 6220's: the `hw_st` connection and function tables equal 04.08's byte for byte in 03.30,
/// 04.94, 05.90 and 06.22 \[C:run\].
static NODE_6253: Node = Node {
    id: "upp",
    silicon: &upp::UPP8M_V3_5_PBGA173,
    companions: &[UEMEK],
    parts: &[&COMBO, &PANEL, &CAMERA_HWA, &CAMERA_MODULE, &RF],
    links: &shared::selftest::SELFTEST_NETS,
    lights: &LIGHTS,
};

/// The three bands.
const BANDS: Fact<&[Band]> = Fact::c(
    &[Band::Egsm900, Band::Dcs1800, Band::Pcs1900],
    folder!("identity.radio: EGSM 900 / GSM 1800 / GSM 1900 triple band (the general chapter p.5, p.7)"),
);

/// HWID 6253: PWB 1cna_62 and later, with a new power switch.
pub static RH37_6253: Board = Board {
    id: "rh37-6253",
    title: "Nokia 3220 (RH-37), HWID 6253",
    hwid: Fact::c(
        HwidRange::one("6253"),
        folder!("boards.hwid: HWID 6253 = PWB 1cna_62 and later (the new power switch's bulletin p.1)"),
    ),
    nodes: &[&NODE_6253],
    links: &[],
    clocks: &shared::clocks::GSM_26MHZ,
    bands: BANDS,
    step_node: &NODE_6253,
    ui_node: &NODE_6253,
    keys: &keypad::KEYPAD_RH37,
    battery: Some(&power::BL5B),
    draw_ma: shared::uem::DRAW_MA,
    legality: &[],
    bulletins: &[],
    // the Pop-Port (no USB) and the charger plug of the folder's `parts.connector` (the system module chapter p.10,
    // p.36), the SIM holder, and the cover's contacts
    connectors: &connectors::CONNECTORS_RH37,
    poses: &[],
};

/// How an RH-37 build's package is read: a Data Package whose members Phoenix's resolver names for a product code, laid
/// by `dct4-image` (the language pack in the window the image's header names, the content image at its own address, no
/// extraction). No product file fits (06.22's directory refuses the corpus's `3220.pm`), so every build's die is laid
/// from its package alone, the factory making PM record 1's receive tuning for the DSP's own code ([`shared::tuning`],
/// as for RH-20). The later mailbox refuses the stand-in, so only the DSP's own code runs.
static PACKAGE: PackageRule = PackageRule {
    form: PackageForm::DataPackage,
    variant: VariantBy::ProductFile,
    sw_type: None,
    pm_sources: Fact::c(
        &[PmSourceUse {
            source: PmSource::Bare,
            dsp: &[DspImpl::Lle],
        }],
        "survey:boards; survey:dossiers (03.30, 04.94 and 06.22 laid by dct4-image from their installers alone, record 1's \
         receive tuning made, register on the DSP's own code) [C:run]",
    ),
    made: Fact::d(
        &shared::tuning::RX_TUNING,
        "survey:dossiers: the later DSP generation asks PM record 1 for the six's eighteen \
         subs and, answered 'not there', keeps its AGC's tables zero: 03.30 does not lock on the default cell \
         without them, every level from -50 to -90 dBm registers with them; RH-20's law, made from the emulated \
         board's model (shared::tuning) [C:run, D]",
    ),
    settings: None,
    first_start: None,
    loader: None,
    procedure: ProcedureId("dct4-image"),
    content_id: None,
    ev: Ev::c(
        "survey:dossiers (the package rule: Data Package installers, a product code's .ini naming its packs; the \
         content image laid at its own address, survey:firmware)",
    ),
};

/// EURO-A, black-silver: product code 0516203, language pack and content image `a`. The reference variant \[S\]: the
/// package's first EURO-A code.
pub static EURO_A: Variant = Variant {
    code: Fact::s(
        "0516203",
        "survey:boards (06.22's package, its 0516203.ini: ProductType RH-37, EURO-A); chosen: the first \
         EURO-A code",
    ),
    group: Fact::c("RH-37 3220 EURO-A, LATIN, black-silver", "survey:boards (0516203.ini)"),
    operator: None,
    packs: &[
        (ImageRole::Ppm, Fact::c("a", "survey:boards (0516203.ini's PpmId)")),
        (
            ImageRole::ContentImage,
            Fact::c("a", "survey:boards (0516203.ini's ContentPackageId)"),
        ),
    ],
    version: None,
    ev: Ev::s("survey:boards (the variant of the reference die: no product file names one)"),
};

/// What 06.22's die is made from: DP 10.0's members for product code 0516203, no product file.
static PINS_0622: BuildPins = BuildPins {
    package: FilePin {
        name: "104372149_RH-37dp_v_10[1].00_mcu06.22.exe",
        digest: Digest {
            size: 38_391_235,
            sha256: "961eeb1b4409f49e8444bb5ba69312479a7a5d8557954ec871c9df9f4fce8a27",
        },
    },
    variant_package: None,
    container: Some("archive.dpc"),
    members: &[
        (ImageRole::Mcu, "rh37__06.220"),
        (ImageRole::ContentImage, "rh37__06.22.image_a"),
        (ImageRole::Ppm, "rh37__06.22a"),
    ],
    pack_digests: &[
        Digest {
            size: 2_492_110,
            sha256: "8cae89e7cba573eb90457f81bd44cf58affdd9213bced3356fd4ba618d8cef50",
        },
        Digest {
            size: 1_576_053,
            sha256: "b2513245791ec887c6a9e14c9300b3f631e98e96ea9c73ec75759a6194355ea0",
        },
    ],
    product_file: None,
    mcu: Some(Digest {
        size: 8_392_280,
        sha256: "af5c49b5f77dfe34a01f8d6e379744c86b1b233cc319e517d229e9789c05ba50",
    }),
    board: &RH37_6253,
    settings: Fact::d(&shared::settings::AUTO_UPDATE_12, shared::settings::AUTO_UPDATE_WHY),
    ev: Ev::c(
        "survey:boards (the package, its MCU image); survey:dossiers (the \
         members); the stamps of ngfxe factory build [C:run]",
    ),
};

/// The golden shard of the menu set `rh37` (Series 40 second edition: the five-way key's select between the soft
/// keys).
const SHARD: &str = "tests/golden/scenarios/upp/rh37.json";

/// MCU SW 06.22, **verified**: the 3220's latest retail build, the build of its (product, die revision) that the
/// `Verified` bar names. Its program uses the later MDI layout. Its only die is laid by `dct4-image` from the package
/// alone (`bare_die` is `None`). On the DSP's own code, its only mode, it boots, takes keys, makes and takes calls, plays
/// tones, sends and takes text messages and opens a GPRS session (attach, PDP context, the operator's pages and its
/// gateway's form); its bursts' lead is measured, and its climbs take every uplink burst.
pub static V0622: Build = Build {
    // its own landmark set: the DCT-4 set's windows match neither its assert handler nor its reset routine
    landmarks: Some(SetKey("dct4_0622")),
    ..Verified {
        id: "rh37-v0622",
        title: "3220 RH-37, MCU 06.22",
        images: &[ImageVersion::mcu("RH-37", 6, 22)],
        variants: &[&EURO_A],
        content: &content::RH37_0622,
        pins: &PINS_0622,
        recorded_dsp: builds::OWN_CODE,
        dsp_programs: &[shared::dsp::program_with(
            "b687c113cc007fb9c932a76e0ca7bb1037d0a0c8049c64e65149bfae677bd775",
            596_476,
            shared::dsp::MAILBOX_RINGS_250_500,
        )],
        accessory_ids: &accessory_ids::RH37_0622,
        die: "4b37cb1bdd8fa7e461d9d7c296d77b44dcc16f5634a17d763db03047d2a42df8",
        bare_die: None,
        shard: SHARD,
        ev: Ev::c(
            "the product catalog, its folder dct4/3220-rh37, builds.yaml: the build \
         af5c49b5f77dfe34a01f8d6e379744c86b1b233cc319e517d229e9789c05ba50 (MCU 6.22); survey:dossiers (the \
         Verified bar met on the DSP's own code, its shard the rh37 set's) [C:run]",
        ),
    }
    .build()
};

/// MCU SW 04.94 (dated 30-06-05), **`Unverified`**: not the 3220's latest retail build, and with no pins no test runs
/// it (`ngfxe_tests::Builds::trialled`). Its program uses the later MDI layout, as 06.22's (`survey:dossiers`: the
/// MCU's descriptor is alike in 03.30, 04.94 and 06.22 \[C:fw\]). Its die, laid from its installer alone, registers on
/// the DSP's own code with its access burst at the nominal instant (06.22's HELGO85 lead holds for it). Under the
/// first layout its DSP posts nothing \[C:run\].
pub static V0494: Build = Build {
    id: "rh37-v0494",
    kind: ngfxe_desc::BuildKind::Retail,
    title: "3220 RH-37, MCU 04.94",
    identity: ngfxe_desc::BuildIdentity::Images(&[ImageVersion::mcu("RH-37", 4, 94)]),
    variants: &[],
    content: None,
    pins: None,
    landmarks: None,
    dsp: None,
    dsp_programs: &[shared::dsp::program_with(
        "9df80411516828f0ccbb571b2955541a6a8d7d05d4190f9a2b745940d31e7c5c",
        594_172,
        shared::dsp::MAILBOX_RINGS_250_500,
    )],
    accessory_ids: None,
    status: ngfxe_desc::BuildStatus::Unverified,
    ev: Ev::c(
        "the product catalog, its folder dct4/3220-rh37, builds.yaml: the build \
         4eec7f5e845a43b311e11a4ea0ebf2d23090dea427540f3fb4294e770e7dc6aa (MCU 4.94)",
    ),
};

/// MCU SW 03.30 (dated 12-07-04, the 3220's first), **`Unverified`** for [`V0494`]'s reasons, also on the later MDI
/// layout (`survey:dossiers` \[C:fw\]). Its die, laid as 04.94's (no `.dpc`: its members in the set's folder `RH-37`),
/// registers on the DSP's own code. With the HELGO85 lead fitted on 06.22 its bursts reach the cell 32 τ (2 quarter
/// bits) late, inside the receiver's search; why is not known \[C:run\].
pub static V0330: Build = Build {
    id: "rh37-v0330",
    kind: ngfxe_desc::BuildKind::Retail,
    title: "3220 RH-37, MCU 03.30",
    identity: ngfxe_desc::BuildIdentity::Images(&[ImageVersion::mcu("RH-37", 3, 30)]),
    variants: &[],
    content: None,
    pins: None,
    landmarks: None,
    dsp: None,
    dsp_programs: &[shared::dsp::program_with(
        "f8e08ef4e0de7cc006176a22cf9e5a8ec7594f1bf6539c228fe623576216c2c0",
        594_172,
        shared::dsp::MAILBOX_RINGS_250_500,
    )],
    accessory_ids: None,
    status: ngfxe_desc::BuildStatus::Unverified,
    ev: Ev::c(
        "the product catalog, its folder dct4/3220-rh37, builds.yaml: the build \
         e229d4e5071f6ce065c29aa082799fa49a06c2ec483e73ddf48b7e3412583a9d (MCU 3.30)",
    ),
};

/// RH-37, the Nokia 3220.
pub static PRODUCT: Product = Product {
    designator: "RH-37",
    names: &["Nokia 3220"],
    label: Fact::c(
        "DCT4.5",
        "the product catalog, its folder dct4/3220-rh37, identity.label (its statements' label token)",
    ),
    parent: None,
    aliases: &[],
    boards: &[&RH37_6253],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "RH-37",
        }],
        boards: &[&RH37_6253],
        package: Some(&PACKAGE),
        landmarks: Some(SetKey("dct4")),
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::c(
            "the product catalog, its folder dct4/3220-rh37, builds.yaml: its builds' images spell RH-37; \
             the later DSP generation's mailbox refuses the stand-in (survey:dossiers), so its builds run the DSP's \
             own code (design:architecture); the image platform's landmark set by its key (survey:dossiers: partial on \
             06.22)",
        ),
    }],
    builds: &[&V0622, &V0494, &V0330],
    variants: &[&EURO_A],
    reference_variant: Some(&EURO_A),
    default_skin: Some("rh-37/blue"),
    radio: Fact::c(
        &[RadioSystem::Gsm, RadioSystem::Gprs, RadioSystem::Egprs],
        folder!("identity.radio: GPRS class 10, EGPRS (EDGE) class 6, HSCSD/CSD (the general chapter p.5, p.7)"),
    ),
    abilities: Abilities {
        cache_menu: Fact::c(
            None,
            "survey:runs: a small WML page opened, the phone switched off and on, the same address opened again: its \
             browser asks the network for it again [C:run]",
        ),
        ..shared::content::all_abilities(
            "the product catalog, its folder dct4/3220-rh37, firmware.java: MIDP 1.0 2.0, CLDC 1.1 [C:fw]",
            "the product catalog, its folder dct4/3220-rh37, spec.media: an XHTML browser [W]",
            3,
            Fact::c(
                NetProgram::SentWith(
                    "If E-mail says it is invalid, set the phone's date to 2015, open it once, then set the date back.",
                ),
                "survey:firmware: 06.22's preinstalled Java program E-mail 5.05, by POP3 and IMAP4, sending by SMTP, \
                 signed, its maker's certificate ended on 2 January 2016 [C:fw]; with a later date its first opening says \
                 \"Invalid application\", and opened once with an earlier one it opens with a later one too; with the \
                 operator's settings saved it fetches a mail by IMAP4, shows it and sends an answer by SMTP [C:run]",
            ),
            Fact::c(
                NetProgram::SentAlone,
                "survey:runs: 06.22: Organiser, Synchronisation: the settings saved from the operator's message; contacts \
                 and calendar then the same as the service's, new ones in both directions, twice [C:run]; without a \
                 hardware version the phone starts again as a session begins, with one it goes through [C:run]",
            ),
        )
    },
    legality: &[],
};
