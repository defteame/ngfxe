// SPDX-License-Identifier: MPL-2.0

//! RH-18 (Nokia 1100): the 2300's board less its FM receiver, its loudspeaker and two keys, with a buzzer and a
//! flashlight. The board is what its service manual and its software say; its build is 08.11 ([`V0811`]), laid from its
//! installer alone (`PACKAGE`).
//!
//! **What it is made of** (the parts list and the engine chapter of its service manual, issue 2):
//!
//! | Position | Part | Code | Model |
//! |---|---|---|---|
//! | D400, the die | UPP2M v1.0 F751627 | 4377005 | `upp2m-v1.0` |
//! | D200, the power chip | UEMK "W-DOG ENA" | 4370825 | `uemk-edge` |
//! | D450, the flash | 16 Mbit | 4341321 | `nor::NOR_4341321` |
//! | N600, the RF die | MJOELNER (PMB3347) | 4380015 | `mjoelner` |
//! | the display module | 96 x 65, one bit a cell | 4850341 | `s6b0727` |
//! | the buzzer | DNS07652 | 5140287 | `audio::BUZZER_5140287` |
//!
//! No RAM beside the die's own, no infrared, no FM receiver, no loudspeaker. Two yellow-green LEDs light the display
//! and the keys. It rings through its buzzer, on the power chip's buzzer driver.
//!
//! **Its keys** are the 2300's lines, each grounding a line of its own, less the 2300's left and right: ten on the
//! keypad's two ports and five on GenIO pins (`KEYS`). The key under the display is Menu, here `select`; C is `clear`.
//! The power key is on the front, over C.
//!
//! **One board**: HWID 0881 and 0882, the PWB 1aw_15, one HWID for each of the two engine modules. Later boards fit the
//! UPP2M v2, which needs version 6.64 or later; no document says from which HWID on.

use ngfxe_desc::companion::uem::{
    AdcReading, HeadsetLevels, LightOutput, LightRouting, SoundOutput, UemPin, UemSetup, VolumeRef,
};
use ngfxe_desc::light::{self, Edge, Light, LightKind, LightPlace, LightSource, PmicLight};
use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{
    Abilities, Attach, Band, Board, Build, BuildIdentity, BuildKind, BuildPins, BuildStatus, Companion, CompanionPin,
    CompanionSetup, Connector, ConnectorKind, ConnectorPoint, Digest, DspDefaults, DspImpl, Ev, Fact, FilePin,
    FirmwarePairing, Fitment, HwidRange, ImageIdentity, ImageRole, ImageVersion, Key, KeyFunction, KeyHalf, KeyPlace,
    KeySeat, KeySide, KeyTitle, KeyWire, Keypad, LcdView, NavKey, NetProgram, Node, PackageForm, PackageRule, Part,
    PartRef, PmSource, PmSourceUse, PmicInput, PointAt, ProcedureId, Product, RadioSystem, SetKey, Variant, VariantBy,
};
use ngfxe_parts::{audio, nor, panels, power, rf, uem, upp};

use crate::shared;
use crate::shared::volume;

pub mod content;
pub mod settings;

/// Cites a cell of the 1100's product catalog folder.
macro_rules! folder {
    ($cell:literal) => {
        concat!("the product catalog, its folder dct4/1100-rh18, ", $cell)
    };
}

/// Cites the service manual, levels 3 and 4, issue 2 (2004-07), by its file and page.
macro_rules! manual {
    ($at:literal) => {
        concat!("doc:rh18/L3 L4 Issue 2 2004-07 RH-18 RH-36 RH-38/", $at)
    };
}

/// Cites the schematics both phones share, set 5.0 (2004-09-07), by its page.
macro_rules! schematics {
    ($at:literal) => {
        concat!(
            "doc:rh18/Schematics 5.0 2004-09-07 RH-18 RM-4/1100_RH-18_2300_RM-4_schematics_V_5_0-Sep27-154001 ",
            $at
        )
    };
}

/// D450: 2 MiB, all the phone's storage.
static FLASH: Part = Part {
    refdes: Fact::c("D450", manual!("02-rh18-parts p.14")),
    fit: Fitment::One(PartRef::Mem(&nor::NOR_4341321)),
    attach: &[Attach::Upp(UppPoint::FlashCs0)],
    ev: Ev::c(manual!("02-rh18-parts p.14 (D450, NOR FLASH NMP DCT4 16MBIT 40MHZ)")),
};

/// The display module. 08.11 knows the 2300's three controllers and asks the module which one it has; the Samsung one
/// is fitted here, because it is the one 08.11 takes when none of the three answers. Which one a given phone carries is
/// not known.
static LCD: Part = Part {
    refdes: Fact::Unknown("the display module is an assembly of its own, 4850341, not on the parts list's board"),
    fit: Fitment::One(PartRef::Panel(&panels::S6B0727_YELLOW_GREEN)),
    attach: &[Attach::Upp(UppPoint::Lcd {
        reset_genio: Fact::r(4, schematics!("p.4 (H300 XRES: LCD_RESETX, GenIO 4)")),
        view: Fact::d(
            LcdView {
                org_row: 0,
                org_col: 0,
                rows: 65,
                cols: 96,
            },
            "ngfxe:docs/architecture/families/upp.md#the-96-x-65-monochrome-display (the 2300's 8.11 sends 65 rows of \
             96 cells from page 0 and column 0 on; the 1100's driver is the same, lcd_s6b0727 among its three)",
        ),
    })],
    ev: Ev::c(manual!(
        "07-rh18-engine p.24 (a black and white 96x65 full dot matrix display); 02-rh18-parts p.7 (I006, 4850341)"
    )),
};

/// N600, as on the 2300: the line's sense is the 3100's.
static RF: Part = Part {
    refdes: Fact::c("N600", manual!("02-rh18-parts p.15")),
    fit: Fitment::One(PartRef::Rf(&rf::MJOELNER_4380015)),
    attach: &[Attach::Upp(UppPoint::RfBus {
        reset_genio: Fact::r(6, manual!("07-rh18-engine p.30 (RESETX from GENIO6)")),
        reset_active_high: Fact::d(
            true,
            "survey:runs (the 3100's builds drive the same line low with their first clear of the bank and never raise \
             it, and the phone receives) [C:run]; the 1100's is the 2300's [D]",
        ),
    })],
    ev: Ev::c(manual!(
        "02-rh18-parts p.15 (N600, MJOLNER RF ASIC PMB3347 LFBGA80, 4380015)"
    )),
};

/// X102 is the 2300's connector: the plug opens a contact between HEADINT and the earpiece line.
const HEADSET: &str = manual!("07-rh18-engine p.15 to 16 and p.19 (X102, HeadInt and HookInt on the UEM)");

/// The 1100's sounds at their defaults ([`volume`]): its key tones and its call on the earpiece. Its ringing tones are
/// the buzzer's, which no amplifier code sets.
static VOLUME: [VolumeRef; 2] = [volume::key_tones(SoundOutput::Ear, 6), volume::call(9)];

/// The power chip's setup: the 2300's ([`shared::uem`], its headset's levels), and the buzzer.
static UEM_SETUP: UemSetup = UemSetup {
    adc: &[
        shared::uem::ADC_CHARGED_NOTHING_PLUGGED[0],
        AdcReading {
            channel: 5,
            value: 0x0126,
            ev: Ev::d(HEADSET),
        },
    ],
    charger: shared::uem::CHARGER_LEVELS,
    headset: HeadsetLevels {
        detect_in: Fact::d(0x03F0, HEADSET),
        detect_out: Fact::d(0x0126, HEADSET),
        ..shared::uem::HEADSET_LEVELS
    },
    backup: shared::uem::BACKUP_CHARGED,
    // its software writes the level alone, as the 2300's 08.11 does
    lights: Fact::c(
        LightRouting {
            display: LightOutput::DlightLevel,
            keypad: LightOutput::DlightLevel,
        },
        manual!(
            "07-rh18-engine p.24 (two yellow-green LEDs light the display and the keys: no keyboard light of its own)"
        ),
    ),
    thermometer: None,
    // the ringing tones: a buzzer on the UEM's Buzz0 (the engine chapter p.21)
    buzzer: Some(&audio::BUZZER_5140287),
    fm_input: None,
    mic_gain: None,
    earpiece_below_db: None,
    volume: &VOLUME,
    scale: None,
    radio: &[],
};

const UPP: &str = "upp";

/// The headset's socket in X102.
static HEADSET_JACK: Connector = Connector {
    id: "headset-jack",
    kind: ConnectorKind::HeadsetJack,
    points: &[
        ConnectorPoint {
            line: "HEADINT",
            node: UPP,
            at: PointAt::Companion {
                index: 0,
                pin: CompanionPin::Uem(UemPin::HeadInt),
            },
            ev: Ev::r(HEADSET),
        },
        ConnectorPoint {
            line: "XMICP",
            node: UPP,
            at: PointAt::Companion {
                index: 0,
                pin: CompanionPin::Uem(UemPin::HookInt),
            },
            ev: Ev::r(HEADSET),
        },
    ],
    options: &[&shared::accessories::HEADSET],
    default: None,
    ev: Ev::r(HEADSET),
};

/// The engine chapter's table of the keys.
const KEY_TABLE: &str = manual!("07-rh18-engine p.23 (table 16)");

/// Nokia's picture of its front.
const FRONT: &str = folder!(
    "lead.webp (the front: the power key over C left of the Menu key, the up key over the down key right of it)"
);

/// A key on a line of the keypad's ports.
macro_rules! line {
    ($name:literal, $port:literal, $bit:literal) => {
        Key {
            name: $name,
            functions: &[],
            wires: &[(UPP, KeyWire::Line { port: $port, bit: $bit })],
            ev: Ev::c(KEY_TABLE),
        }
    };
}

/// A key on a GenIO pin.
macro_rules! pin {
    ($name:literal, $pin:literal) => {
        Key {
            name: $name,
            functions: &[],
            wires: &[(
                UPP,
                KeyWire::Pin {
                    bank: $pin / 16,
                    line: $pin % 16,
                },
            )],
            ev: Ev::c(KEY_TABLE),
        }
    };
}

/// A plug or the power key, on the power chip.
macro_rules! pmic {
    ($name:literal, $at:ident, $ev:expr) => {
        Key {
            name: $name,
            functions: &[KeyFunction::$at],
            wires: &[(UPP, KeyWire::Pmic(PmicInput::$at))],
            ev: $ev,
        }
    };
}

static KEYS: Keypad = Keypad {
    keys: &[
        line!("select", 0, 0),
        line!("clear", 1, 4),
        pin!("up", 25),
        line!("down", 0, 4),
        pin!("1", 27),
        line!("2", 1, 5),
        line!("3", 0, 1),
        line!("4", 1, 1),
        line!("5", 1, 3),
        line!("6", 1, 0),
        line!("7", 0, 5),
        line!("8", 0, 3),
        line!("9", 0, 2),
        pin!("*", 21),
        pin!("0", 1),
        pin!("#", 20),
        Key {
            name: "power",
            functions: &[KeyFunction::Power],
            wires: &[(UPP, KeyWire::Pmic(PmicInput::Pwronx))],
            ev: Ev::r(schematics!("p.5 (S319, PWRON KEY, to PWRONX)")),
        },
        pmic!(
            "charger",
            Charger,
            Ev::r(manual!("07-rh18-engine p.12 (the charger's control in the UEM)"))
        ),
        pmic!("headset", Headset, Ev::r(HEADSET)),
        pmic!("hook", Hook, Ev::r(HEADSET)),
        pmic!(
            "simout",
            SimOut,
            Ev::d("survey:content (the SIM: the family's card detect, from the battery's BSI line)")
        ),
    ],
    titles: &[KeyTitle {
        name: "select",
        title: "Menu",
        ev: Ev::c(KEY_TABLE),
    }],
    marks: &[],
    places: &[
        KeySeat {
            name: "power",
            place: KeyPlace::Beside {
                side: KeySide::Left,
                half: KeyHalf::Upper,
            },
            ev: Ev::c(FRONT),
        },
        KeySeat {
            name: "clear",
            place: KeyPlace::Beside {
                side: KeySide::Left,
                half: KeyHalf::Lower,
            },
            ev: Ev::c(FRONT),
        },
        KeySeat {
            name: "up",
            place: KeyPlace::Beside {
                side: KeySide::Right,
                half: KeyHalf::Upper,
            },
            ev: Ev::c(FRONT),
        },
        KeySeat {
            name: "down",
            place: KeyPlace::Beside {
                side: KeySide::Right,
                half: KeyHalf::Lower,
            },
            ev: Ev::c(FRONT),
        },
    ],
    nav: Fact::c(
        NavKey::Apart,
        folder!("lead.webp (up and down are two keys, right of the Menu key)"),
    ),
    typing: None,
    start_hold_ms: Keypad::START_HOLD_MS,
    off_hold_ms: Keypad::OFF_HOLD_MS,
    power: Keypad::POWER,
    telephone_start: None,
    photo_within_ms: None,
    second: Keypad::SECOND_READ,
    strokes: &[Keypad::PLUS],
};

static NODE: Node = Node {
    id: UPP,
    silicon: &upp::UPP2M_V1_0,
    companions: &[Companion {
        part: &uem::UEMK_4_4,
        setup: CompanionSetup::Uem(&UEM_SETUP),
    }],
    parts: &[&FLASH, &LCD, &RF],
    links: &shared::selftest::SELFTEST_NETS,
    lights: &LIGHTS,
};

/// The board's lights: the display's and the keys' LEDs on one line, DLIGHT, and the flashlight on KLIGHT, each lit by
/// its level alone, the flashlight at any level above 0 \[C:fw, C:run\]. None signals.
pub static LIGHTS: [Light; 3] = [
    Light {
        id: light::DISPLAY,
        kind: LightKind::Display,
        group: light::DISPLAY,
        leds: 2,
        rgb: None,
        place: LightPlace::FRONT,
        signals: false,
        source: LightSource::Output(PmicLight::Uem(LightOutput::DlightLevel)),
        ev: Ev::c(manual!(
            "07-rh18-engine p.24 (two side-firing yellow-green LEDs light the display and the keys, on DLIGHT)"
        )),
    },
    Light {
        id: light::KEYPAD,
        kind: LightKind::Keypad,
        group: light::KEYPAD,
        leds: 0,
        rgb: None,
        place: LightPlace::FRONT,
        signals: false,
        source: LightSource::Output(PmicLight::Uem(LightOutput::DlightLevel)),
        ev: Ev::c(manual!(
            "07-rh18-engine p.24 (no keyboard light of its own: the display's LEDs light the keys)"
        )),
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
        source: LightSource::Output(PmicLight::Uem(LightOutput::KlightLevel)),
        ev: Ev::c(concat!(
            schematics!("p.4 (V321, the flashlight's white LED, from the UEM's KLIGHT through L300 and R309)"),
            "; ",
            manual!("07-rh18-engine p.21 (the flashlight: 20 mA at 25 C, 6 mA at 85 C)"),
            "; survey:boards (08.11 lights it by DriverPWMR 7:4 alone, never DriverR bit 1, at a level it sets from \
             the battery's voltage and temperature for a mean current of 0.95 x 20 mA to 25 C, 0.25 mA less a \
             degree above) [C:fw, C:run]; its span on the top edge chosen [S]"
        )),
    },
];

/// The flashlight's light id.
pub const TORCH: &str = "torch";

/// The bulletin of the PWB 1aw_15.
const PWB_15: Ev = Ev::c("doc:rh18/Service Bulletins/PWB version changed from 09 to 15 p.1 (SB-024: 1aw_09 -> 1aw_15)");

/// HWID 0881 and 0882: the PWB 1aw_15 in either engine module.
pub static RH18_0881: Board = Board {
    id: "rh18-0881",
    title: "Nokia 1100 (RH-18), HWID 0881-0882",
    hwid: Fact::c(
        HwidRange {
            first: "0881",
            last: "0882",
        },
        "doc:rh18/Service Bulletins/PWB version changed from 09 to 15 p.1 (HWID 0881 in module 0201973, 0882 in \
         0202128)",
    ),
    nodes: &[&NODE],
    links: &[],
    clocks: &shared::clocks::GSM_26MHZ,
    bands: Fact::c(
        &[Band::Egsm900, Band::Dcs1800],
        manual!("01-rh18-general p.9 (RH-18: EGSM 900 and GSM 1800)"),
    ),
    step_node: &NODE,
    ui_node: &NODE,
    keys: &KEYS,
    // 850 mAh (the engine chapter p.22)
    battery: Some(&power::BL5C_UPP),
    draw_ma: shared::uem::DRAW_MA,
    legality: &[],
    bulletins: &[PWB_15],
    connectors: &[shared::connectors::CHARGER_JACK, HEADSET_JACK, shared::connectors::SIM],
    poses: &[],
};

/// How an RH-18 build's package is read: the 2300's form. A Data Package with a main image and language packs, and no
/// content; a product code's `.ini` names the language pack by two letters. Laid by `dct4-s30`: the main image, one
/// language pack and nothing else, so that the phone formats its own permanent memory at its first start, then the full
/// factory set, which the package asks for (`FactorySetLevel=0`).
static PACKAGE: PackageRule = PackageRule {
    form: PackageForm::DataPackage,
    variant: VariantBy::ProductFile,
    sw_type: None,
    pm_sources: Fact::s(
        &[PmSourceUse {
            source: PmSource::Bare,
            dsp: &[DspImpl::Lle],
        }],
        "survey:boards (the 2300's 8.11 laid from its installer alone formats its store at its first start; the 1100's \
         8.11 the same, and after the full factory set starts to the idle screen and registers [C:run])",
    ),
    made: Fact::d(
        &[],
        "survey:boards (the 2300's 8.11 finds the cell, registers and takes a call without a tuning record in its \
         store [C:run])",
    ),
    settings: None,
    first_start: None,
    loader: None,
    procedure: ProcedureId("dct4-s30"),
    content_id: None,
    ev: Ev::c(
        "survey:boards (8.11's package: RH_18.INI: ImageFile rh18_08.110, PPMFile rh18_08.11?, FactorySetLevel 0; \
         231 product codes, 30 language packs, no content file) [C:run]",
    ),
};

/// Euro AE: product code 0510227, language pack `ae`. The reference variant \[S\]: the package's lowest code, its pack
/// with English, French, German and Italian, as the 2300's.
pub static EURO_AE: Variant = Variant {
    code: Fact::s(
        "0510227",
        "survey:boards (the package's 0510227.ini: ProductType RH-18, EURO AE - Latin); chosen: the lowest code",
    ),
    group: Fact::c("EURO AE - Latin", "survey:boards (0510227.ini's Description)"),
    operator: None,
    packs: &[(ImageRole::Ppm, Fact::c("ae", "survey:boards (0510227.ini's PpmId)"))],
    version: None,
    ev: Ev::s("survey:boards (the variant of the reference die)"),
};

/// What 08.11's die is made of: the data package v35.00's members, loose.
static PINS_0811: BuildPins = BuildPins {
    package: FilePin {
        name: "76030454_RH-18_dp_v_35_00_MCUSW8_11.exe",
        digest: Digest {
            size: 15_080_307,
            sha256: "d8a62e0c5024f43cf8f73396972fe85770becafca4a9fb38bc42a2755848fd87",
        },
    },
    variant_package: None,
    container: None,
    members: &[(ImageRole::Mcu, "rh18_08.110"), (ImageRole::Ppm, "rh18_08.11ae")],
    pack_digests: &[Digest {
        size: 343_185,
        sha256: "2bec031629d7edafa532f2fb1ecac28e022ae52002e2331756b03d8e14e40d82",
    }],
    product_file: None,
    mcu: Some(Digest {
        size: 1_527_280,
        sha256: "1d154cbf1337e35e2e5d3ec5c842bcf1d9c3a99ee10c071be98b4e1f4c60b49e",
    }),
    board: &RH18_0881,
    settings: Fact::d(&settings::AUTO_UPDATE_RH18, shared::settings::AUTO_UPDATE_OLDER_WHY),
    ev: Ev::c(
        "survey:boards (the package as the library holds it, its members for 0510227.ini; the MCU image decrypted, \
         its SHA-256 the catalog's key) [C:run]",
    ),
};

/// MCU SW 08.11 (dated 19-06-06), the newest: laid from its installer alone (`ngfxe factory build rh18-v0811`), its DSP
/// running its own code.
pub static V0811: Build = Build {
    id: "rh18-v0811",
    kind: BuildKind::Retail,
    title: "1100 RH-18, MCU 08.11",
    identity: BuildIdentity::Images(&[ImageVersion::mcu("RH-18", 8, 11)]),
    variants: &[&EURO_AE],
    content: None,
    pins: Some(&PINS_0811),
    landmarks: None,
    dsp: None,
    dsp_programs: &[shared::dsp::program(
        "55798cd4a5812532bbebbd193e5f37f329c357a71173b6aaf52086345a30bdad",
        348_156,
    )],
    accessory_ids: None,
    status: BuildStatus::Bringup {
        die: Some("be760d01d51ee38e0ac3789fa97a149982986317494598ca130fbf778cda17ae"),
        bare_die: None,
        media: &[],
    },
    ev: Ev::c(folder!(
        "builds.yaml: the build 1d154cbf1337e35e2e5d3ec5c842bcf1d9c3a99ee10c071be98b4e1f4c60b49e (MCU 8.11)"
    )),
};

/// The content types its firmware knows: none. A multimedia message's arrival is a line of its trace alone.
const NO_MMS: &str = "the MCU image of 08.11: no content type in it, no application/ or text/ [C:fw]; a multimedia \
                      message's arrival is a line of its trace, MMS notification received [C:fw]; \
                      ngfxe:docs/architecture/families/upp.md#the-1100";
/// Its build names no Java platform.
const NO_JAVA: &str = "the MCU image of 08.11: no MIDP, CLDC or MIDlet in it [C:fw]; \
                       ngfxe:docs/architecture/families/upp.md#the-1100";
/// It has no browser.
const NO_HTML: &str = "the MCU image of 08.11: no WAP, WML or HTML in it, and no content type [C:fw]; \
                       ngfxe:docs/architecture/families/upp.md#the-1100";
/// It has no file system: its flash holds the software and the store of records.
const NO_FILES: &str = "the 8.11 package: a main image and language packs, no content file and no file system \
                        [C:fw]; the MCU image of 08.11: no OBEX in it [C:fw]; \
                        ngfxe:docs/architecture/families/upp.md#the-1100";

/// RH-18 (Nokia 1100).
pub static PRODUCT: Product = Product {
    designator: "RH-18",
    names: &["Nokia 1100"],
    label: Fact::c(
        "DCT-4",
        "the product catalog, its folder dct4/1100-rh18, identity.label (its statements' label token)",
    ),
    parent: None,
    aliases: &[],
    boards: &[&RH18_0881],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "RH-18",
        }],
        boards: &[&RH18_0881],
        package: Some(&PACKAGE),
        landmarks: Some(SetKey("dct4")),
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::d(
            "the product catalog, its folder dct4/1100-rh18, builds.yaml: its builds' images spell RH-18; a build \
             nobody verified runs the DSP's own code; the image platform's landmark set by its key, to be measured on \
             its builds",
        ),
    }],
    builds: &[&V0811],
    variants: &[&EURO_AE],
    reference_variant: Some(&EURO_AE),
    default_skin: Some("rh-18/charcoal-light-grey"),
    radio: Fact::c(
        &[RadioSystem::Gsm],
        folder!(
            "summary.radio (gsm); its software has no GPRS: no packet service among 8.11's tasks, the word GPRS only \
             in a table of mode names [C:fw]"
        ),
    ),
    abilities: Abilities {
        multimedia: Fact::c(false, NO_MMS),
        java: Fact::c(false, NO_JAVA),
        browser: Fact::c(false, NO_HTML),
        html: Fact::c(false, NO_HTML),
        pages_end_browser: Fact::c(false, NO_HTML),
        pages_slow: Fact::Unknown("not measured: its browser reads WML alone"),
        cache_menu: Fact::Unknown("no browser"),
        long_start_s: Fact::Unknown("no start of a minute was seen"),
        files: Fact::c(false, NO_FILES),
        lists: shared::content::CONTACTS_ALONE,
        contacts_in: shared::content::CONTACTS_ASKED,
        card_menu: Fact::Unknown("no slot for a memory card"),
        card_apps_numbered: Fact::Unknown("no slot for a memory card"),
        broadcast_menu: Fact::c(
            "Messages › Info service",
            "survey:runs: 08.11's factory die: Menu, Messages, Info service, the twelfth item [C:run]",
        ),
        broadcast_topic_first: Fact::c(
            true,
            "survey:runs: 08.11's factory die never shows one sent before its topic was on [C:run]",
        ),
        mail: Fact::c(NetProgram::No, NO_HTML),
        stream: Fact::c(NetProgram::No, shared::content::NO_STREAM),
        special_texts: Fact::c(
            &["card", "entry", "tone", "picture"],
            "survey:runs: V 08.11: each sent, announced and opened, with Save offered or the picture shown; a \
             group's logo and a bookmark come as a text that cannot be displayed; the operator's logo is opened, \
             saved and activated, but the idle screen goes on showing the network's name [C:run]",
        ),
        port_wait_s: Fact::c(
            0,
            "survey:runs: a business card sent while it was off is kept after the power key [C:run]",
        ),
        first_settings_s: Fact::Unknown("no first start of a new one was seen to need longer than its later starts"),
        download_slots: Fact::Unknown(shared::content::NO_PACKET_DATA),
        sync: Fact::c(NetProgram::No, NO_HTML),
        flash_texts: Fact::c(
            true,
            "survey:runs: a text of class 0 stands on the screen with its words as it comes, with no key pressed; \
             Read opens it [C:run]",
        ),
        upload_menu: Fact::Unknown("no program that uploads pictures"),
    },
    legality: &[],
};

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::vec::Vec;

    use super::{KEYS, KeyWire};

    /// The sixteen keys take every line the manual's table names, and no line twice: the 2300's less port 1's bit 2 and
    /// the pin 28, its right and left.
    #[test]
    fn every_line_of_the_table_is_one_key_s() {
        let mut lines: Vec<(u8, u8)> = Vec::new();
        let mut pins: Vec<u32> = Vec::new();
        for k in KEYS.keys {
            for (_, wire) in k.wires {
                match wire {
                    KeyWire::Line { port, bit } => lines.push((*port, *bit)),
                    KeyWire::Pin { .. } => pins.push(wire.pin_index(16).expect("a pin of the die")),
                    _ => {}
                }
            }
        }
        lines.sort_unstable();
        pins.sort_unstable();
        let ports: Vec<(u8, u8)> = (0..2)
            .flat_map(|p| (0..6).map(move |b| (p, b)))
            .filter(|&l| l != (1, 2))
            .collect();
        assert_eq!(lines, ports);
        assert_eq!(pins, [1, 20, 21, 25, 27]);
    }
}
