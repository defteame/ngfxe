// SPDX-License-Identifier: MPL-2.0

//! RM-4 (Nokia 2300): the first phone here on a UPP2M, and the first of Nokia's Series 30. The board is what its service
//! manual and its software say; its build is 08.11 ([`V0811`]), laid from its installer alone (`PACKAGE`).
//!
//! **What it is made of** (the parts list, the engine chapter and the schematics of its service manual):
//!
//! | Position | Part | Code | Model |
//! |---|---|---|---|
//! | D400, the die | UPP2M v1.0 F751627 | 4377005 | `upp2m-v1.0` |
//! | D200, the power chip | UEMK "W-DOG ENA" | 4370825 | `uemk-edge` |
//! | D450, the flash | 16 Mbit | 4341373 | `nor::NOR_4341373` |
//! | N600, the RF die | MJOELNER (PMB3347) | 4370999 | `mjoelner` |
//! | N360, the FM receiver | TEA5767HN | 4341427 | `fm::TEA5767HN` |
//! | the display module | 96 x 65, one bit a cell | 4850365 | `s6b0727` |
//! | N180, the loudspeaker amplifier | LM4890, its shutdown on GenIO 14 | 4341429 | `amplifier`: its level in the mix |
//!
//! No RAM beside the die's own, no infrared, no Bluetooth, no camera. Two white LEDs light the display and the keys, and
//! there is no buzzer: it rings through the loudspeaker.
//!
//! **Its keys have no matrix.** Each grounds a line of its own: twelve on the keypad's two ports and six on GenIO pins,
//! each pin with an interrupt line (`KEYS`). The key under the display is Nokia's Navi key, here `select`; the 4-way
//! pad's left and right are what the manual calls the soft keys; C is `clear`. The power key is on the front, right of
//! the pad, C left of it.
//!
//! **One board**: HWID 0532 to 0572, the FM receiver TEA5767HN's. The boards before 0532 fit another receiver, the
//! TEA5777, which nothing here models. Later boards fit the UPP2M v2, which needs version 6.64 or later; no document
//! says from which HWID on.

use ngfxe_desc::companion::uem::{
    AdcReading, FmInput, HeadsetLevels, LightOutput, LightRouting, SoundOutput, UemPin, UemSetup, VolumeRef,
};
use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{
    Abilities, Attach, Band, Board, Build, BuildIdentity, BuildKind, BuildPins, BuildStatus, Companion, CompanionPin,
    CompanionSetup, Connector, ConnectorKind, ConnectorPoint, Digest, DspDefaults, DspImpl, Ev, Fact, FilePin,
    FirmwarePairing, Fitment, HwidRange, ImageIdentity, ImageRole, ImageVersion, Key, KeyFunction, KeyHalf, KeyPlace,
    KeySeat, KeySide, KeyTitle, KeyWire, Keypad, LcdView, NavKey, NetProgram, Node, PackageForm, PackageRule, Part,
    PartRef, PmSource, PmSourceUse, PmicInput, PointAt, ProcedureId, Product, RadioSystem, SetKey, Variant, VariantBy,
};
use ngfxe_parts::{audio, fm, nor, panels, power, rf, uem, upp};

use crate::shared;
use crate::shared::volume;

pub mod content;
pub mod settings;

/// Cites a cell of the 2300's product catalog folder.
macro_rules! folder {
    ($cell:literal) => {
        concat!("the product catalog, its folder dct4/2300-rm4, ", $cell)
    };
}

/// Cites the service manual, levels 3 and 4, issue 1 (2004-02), by its file and page.
macro_rules! manual {
    ($at:literal) => {
        concat!("doc:rh18/L3 L4 Issue 1 2004-02 RM-4 RM-5/", $at)
    };
}

const PARTS_LIST: &str = manual!("02-rm4-parts p.14");

/// D450: 2 MiB, all the phone's storage.
static FLASH: Part = Part {
    refdes: Fact::c("D450", PARTS_LIST),
    fit: Fitment::One(PartRef::Mem(&nor::NOR_4341373)),
    attach: &[Attach::Upp(UppPoint::FlashCs0)],
    ev: Ev::c(folder!(
        "memory.flash: FLASH 1MX16 1.8/1.8V VFBGA44, D450, 4341373 (the parts list p.14)"
    )),
};

/// The display module. Every build knows three controllers and asks the module which one it has; the Samsung one is
/// fitted here, because it is the one 8.11 takes when none of the three answers. Which one a given phone carries is not
/// known.
static LCD: Part = Part {
    refdes: Fact::Unknown("the display module is an assembly of its own, 4850365, not on the parts list's board"),
    fit: Fitment::One(PartRef::Panel(&panels::S6B0727)),
    attach: &[Attach::Upp(UppPoint::Lcd {
        reset_genio: Fact::r(4, manual!("09-rm4-Schematics p.7, p.12 (LCD_RESETX)")),
        view: Fact::d(
            LcdView {
                org_row: 0,
                org_col: 0,
                rows: 65,
                cols: 96,
            },
            "ngfxe:docs/architecture/families/upp.md#the-96-x-65-monochrome-display (8.11 sends 65 rows of 96 cells \
             from page 0 and column 0 on)",
        ),
    })],
    ev: Ev::c(folder!(
        "parts.display: B&W 96x65 full dot matrix LCD (the engine chapter p.29)"
    )),
};

/// N600. The line's sense is the 3100's: its manual calls the same line active low, and its software holds it low while
/// the phone receives.
static RF: Part = Part {
    refdes: Fact::c("N600", PARTS_LIST),
    fit: Fitment::One(PartRef::Rf(&rf::MJOELNER_4370999)),
    attach: &[Attach::Upp(UppPoint::RfBus {
        reset_genio: Fact::r(6, manual!("09-rm4-Schematics p.18 (GENIO(6), RESETX_MJOEL)")),
        reset_active_high: Fact::d(
            true,
            "survey:runs (the 3100's builds drive the same line low with their first clear of the bank and never raise \
             it, and the phone receives) [C:run]; the 2300's are its neighbours' [D]",
        ),
    })],
    ev: Ev::c(folder!(
        "silicon.rf: Mjoelner RF ASIC PMB3347 LFBGA80, N600, 4370999 (the parts list p.14)"
    )),
};

const FM_BUS: &str = manual!("08-rm4-engine p.26 (bus enable GENIO 8, data GENIO 12, clock GENIO 11)");
/// The receiver's sound goes to the companion's MIC3, and 08.11 opens that route for the radio.
const FM_AUDIO: &str = manual!(
    "08-rm4-engine p.25 to 26 (the radio's output, single ended to MIC3P, routed inside the UEM to HF and HFCM)"
);

/// N360, from the board 1fg_07 (HWID 0532) on. Its reference clock, 13 MHz, comes from GenIO 3.
static FM: Part = Part {
    refdes: Fact::c("N360", folder!("parts.fm (the bulletin of the new FM radio chip, p.1)")),
    fit: Fitment::One(PartRef::Fm(&fm::TEA5767HN)),
    attach: &[Attach::Upp(UppPoint::Genio3Wire {
        wr: Fact::c(8, FM_BUS),
        clk: Fact::c(11, FM_BUS),
        data: Fact::c(12, FM_BUS),
    })],
    ev: Ev::c(folder!(
        "parts.fm: FM receiver TEA5767HN (4341427) from PWB 1fg_07, HWID 0532"
    )),
};

/// N180 between the power chip's HF and HFCM outputs and the loudspeaker: on while GenIO 14 is high, for the ringing
/// tones and the hands-free sound.
static AMP: Part = Part {
    refdes: Fact::c("N180", PARTS_LIST),
    fit: Fitment::One(PartRef::Amplifier(&audio::LM4890_RM4)),
    attach: &[Attach::Upp(UppPoint::Amplifier {
        shutdown_genio: Fact::c(
            14,
            manual!("08-rm4-engine p.17, table 12 (GENIO[14] on the Boomer's shutdown); 09-rm4-Schematics p.14 (N180)"),
        ),
    })],
    ev: Ev::c(PARTS_LIST),
};

/// X102 is the 3310's connector: the plug opens a contact between HEADINT and the earpiece line.
const HEADSET: &str = manual!("09-rm4-Schematics p.6 (X102, HEADINT through R123); 08-rm4-engine p.20, figure 3");

/// The 2300's sounds at their defaults ([`volume`]): its ringing tone goes out on the loudspeaker's line at code 1.
static VOLUME: [VolumeRef; 3] = [
    volume::key_tones(SoundOutput::Ear, 6),
    volume::ringing(SoundOutput::Hf, 1),
    volume::call(9),
];

/// The power chip's setup: the family's scenario and levels ([`shared::uem`]). The headset's levels are the 8310's,
/// whose connector is the same kind: 0.8 V on the line with nothing plugged in, and the line pulled up with a plug in
/// \[D\]. The backup bits are the family's charged cell's \[S\].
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
    // its software writes the level alone (the page's "The 2300's light")
    lights: Fact::c(
        LightRouting {
            display: LightOutput::DlightLevel,
            keypad: LightOutput::DlightLevel,
        },
        folder!("parts.lights (the engine chapter p.28: two white LEDs on DLIGHT light the display and the keys)"),
    ),
    thermometer: None,
    buzzer: None,
    fm_input: Some(Fact::c(FmInput::Mic3, FM_AUDIO)),
    mic_gain: None,
    earpiece_below_db: None,
    volume: &VOLUME,
    scale: None,
    radio: &[],
};

const UPP: &str = "upp";

/// The headset's socket in X102. The FM receiver's aerial is the headset's own wire.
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

/// The engine chapter's table of the keys, and the lines 8.11 sets up for them.
const KEY_TABLE: &str = manual!("08-rm4-engine p.27 (table 18); 09-rm4-Schematics p.7");

/// Nokia's picture of its front.
const FRONT: &str = folder!("lead.webp (the front: C upper left of the pad, the power key upper right)");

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
        pin!("left", 28),
        line!("right", 1, 2),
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
            ev: Ev::r(manual!("09-rm4-Schematics p.7 (PWRONX)")),
        },
        pmic!(
            "charger",
            Charger,
            Ev::r(manual!("09-rm4-Schematics p.6 (VCHAR, F100)"))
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
        title: "Navi key",
        ev: Ev::c("web: the User Guide for Nokia 2300, 9310750 Issue 1, p.12 (the keys: 2. Navi key)"),
    }],
    marks: &[],
    places: &[
        KeySeat {
            name: "clear",
            place: KeyPlace::Beside {
                side: KeySide::Left,
                half: KeyHalf::Upper,
            },
            ev: Ev::c(FRONT),
        },
        KeySeat {
            name: "power",
            place: KeyPlace::Beside {
                side: KeySide::Right,
                half: KeyHalf::Upper,
            },
            ev: Ev::c(FRONT),
        },
    ],
    nav: Fact::c(
        NavKey::Pad,
        folder!("lead.webp (one key with four arrows, under the Navi key)"),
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
    parts: &[&FLASH, &LCD, &RF, &FM, &AMP],
    links: &shared::selftest::SELFTEST_NETS,
    lights: &[],
};

/// The bulletin of the new FM radio chip: the board 1fg_07 from HWID 0532 on.
const NEW_FM: Ev = Ev::c(folder!(
    "parts.fm and boards.hwid (the bulletin New FM radio chip (4341427) p.1): N360 TEA5777 -> TEA5767HN from HWID 0532"
));

/// The bulletin of the new radio chip.
const NEW_RF: Ev = Ev::c(folder!(
    "silicon.rf (the bulletin New Mjolner version (F7) version 2 p.1): N600 F6 -> F7 from HWID 0526, no software \
     condition"
));

/// HWID 0532 to 0572.
pub static RM4_0532: Board = Board {
    id: "rm4-0532",
    title: "Nokia 2300 (RM-4), HWID 0532-0572",
    hwid: Fact::c(
        HwidRange {
            first: "0532",
            last: "0572",
        },
        folder!("boards.hwid: PWB 1fg_05 -> 1fg_07 (HWID 0532, FM chip); 1fg_08 -> 1fg_10 (HWID 0571 / 0572)"),
    ),
    nodes: &[&NODE],
    links: &[],
    clocks: &shared::clocks::GSM_26MHZ,
    bands: Fact::c(
        &[Band::Egsm900, Band::Dcs1800],
        folder!("identity.radio: GSM 900/1800 dual band, EGSM (the general chapter p.5)"),
    ),
    step_node: &NODE,
    ui_node: &NODE,
    keys: &KEYS,
    // 850 mAh (the general chapter p.9)
    battery: Some(&power::BL5C_UPP),
    draw_ma: shared::uem::DRAW_MA,
    legality: &[],
    bulletins: &[NEW_FM, NEW_RF],
    connectors: &[shared::connectors::CHARGER_JACK, HEADSET_JACK, shared::connectors::SIM],
    poses: &[],
};

/// How an RM-4 build's package is read: a Data Package with a main image and language packs, and no content. A product
/// code's `.ini` names the language pack by two letters. Laid by `dct4-s30`: the main image, one language pack and
/// nothing else, so that the phone formats its own permanent memory at its first start, then the full factory set, which
/// the package asks for (`FactorySetLevel=0`) and which gives the phone its profiles and its ringing tone.
static PACKAGE: PackageRule = PackageRule {
    form: PackageForm::DataPackage,
    variant: VariantBy::ProductFile,
    sw_type: None,
    pm_sources: Fact::s(
        &[PmSourceUse {
            source: PmSource::Bare,
            dsp: &[DspImpl::Lle],
        }],
        "survey:boards (08.11 laid from its installer alone formats its store at its first start, and after the full \
         factory set starts to the idle screen, registers and takes a call [C:run])",
    ),
    made: Fact::d(
        &[],
        "survey:boards (the phone finds the cell, registers and takes a call without a tuning record in its store \
         [C:run])",
    ),
    settings: None,
    first_start: None,
    loader: None,
    procedure: ProcedureId("dct4-s30"),
    content_id: None,
    ev: Ev::c(
        "survey:boards (08.11's package: RM_4.INI names a main image and a language pack's template; 109 product \
         codes, 30 language packs, no content file; the containers' erase areas) [C:run]",
    ),
};

/// Euro AE: product code 0512113, language pack `ae`. The reference variant \[S\]: the lowest of the package's European
/// codes, its pack with English, French, German and Italian.
pub static EURO_AE: Variant = Variant {
    code: Fact::s(
        "0512113",
        "survey:boards (the package's 0512113.ini: ProductType RM-4, EURO AE - Latin); chosen: the lowest European code",
    ),
    group: Fact::c("EURO AE - Latin", "survey:boards (0512113.ini's Description)"),
    operator: None,
    packs: &[(ImageRole::Ppm, Fact::c("ae", "survey:boards (0512113.ini's PpmId)"))],
    version: None,
    ev: Ev::s("survey:boards (the variant of the reference die)"),
};

/// What 08.11's die is made of: the data package v35.00's members, loose.
static PINS_0811: BuildPins = BuildPins {
    package: FilePin {
        name: "72441760_RM-4_dp_v_35_00_MCUSW8_11.exe",
        digest: Digest {
            size: 16_088_018,
            sha256: "26d2f31e9745fefa0cc025ddc307d82011992ba2d9ba87fb1a5156edd7e2bf75",
        },
    },
    variant_package: None,
    container: None,
    members: &[(ImageRole::Mcu, "rm4_08.110"), (ImageRole::Ppm, "rm4_08.11ae")],
    pack_digests: &[Digest {
        size: 394_425,
        sha256: "ac521a6dff7cd2a02f31e863c38909075d3642f089bd43c3cef1bae39c503df2",
    }],
    product_file: None,
    mcu: Some(Digest {
        size: 1_554_872,
        sha256: "288580a4198168865989afaa6d08ceefde5f090016266bf3b0bf5f2b5a875f51",
    }),
    board: &RM4_0532,
    settings: Fact::d(&settings::AUTO_UPDATE_RM4, shared::settings::AUTO_UPDATE_OLDER_WHY),
    ev: Ev::c(
        "survey:boards (the package as the library holds it, its members for 0512113.ini; the MCU image decrypted, its \
         SHA-256 the catalog's key) [C:run]",
    ),
};

/// MCU SW 08.11 (dated 19-06-06), the newest: laid from its installer alone (`ngfxe factory build rm4-v0811`), its DSP
/// running its own code.
pub static V0811: Build = Build {
    id: "rm4-v0811",
    kind: BuildKind::Retail,
    title: "2300 RM-4, MCU 08.11",
    identity: BuildIdentity::Images(&[ImageVersion::mcu("RM-4", 8, 11)]),
    variants: &[&EURO_AE],
    content: None,
    pins: Some(&PINS_0811),
    landmarks: None,
    dsp: None,
    dsp_programs: &[shared::dsp::program(
        "00d1add9b02f41f236e33393105a3251dd0af279e1e05060a9d269c4a981e0e3",
        315_644,
    )],
    accessory_ids: None,
    status: BuildStatus::Bringup {
        die: Some("fb006412ce656cbeb60bdfffd6c98889c8bc8e509090b6c3a63b716b6f767d0a"),
        bare_die: None,
        media: &[],
    },
    ev: Ev::c(folder!(
        "builds.yaml: the build 288580a4198168865989afaa6d08ceefde5f090016266bf3b0bf5f2b5a875f51 (MCU 8.11)"
    )),
};

/// The content types its firmware knows: none. A multimedia message's arrival is a line of its trace alone.
const NO_MMS: &str = "the MCU image of 08.11: no content type in it, no application/ or text/ [C:fw]; a multimedia \
                      message's arrival is a line of its trace, MMS notification received (0x01064BBC) [C:fw]; \
                      ngfxe:docs/architecture/families/upp.md#the-2300";
/// Its builds name no Java platform.
const NO_JAVA: &str = "the MCU image of 08.11: no MIDP, CLDC or MIDlet in it [C:fw]; \
                       ngfxe:docs/architecture/families/upp.md#the-2300";
/// It has no browser.
const NO_HTML: &str = "the MCU image of 08.11: no WAP, WML or HTML in it, and no content type [C:fw]; \
                       ngfxe:docs/architecture/families/upp.md#the-2300";
/// It has no file system: its flash holds the software and the store of records.
const NO_FILES: &str = "a die laid from 8.11's package: the main image, one language pack and the store of records \
                        (0x011F0000 to 0x011FBFFF, below the unit area; the firmware addresses the top 64 KiB at \
                        0x017F0000, the part's copy below 0x01800000), nothing else [C:run]; the MCU image of 08.11: \
                        no OBEX in it [C:fw]; \
                        ngfxe:docs/architecture/families/upp.md#the-2300";

/// RM-4 (Nokia 2300).
pub static PRODUCT: Product = Product {
    designator: "RM-4",
    names: &["Nokia 2300"],
    label: Fact::c(
        "DCT-4",
        "the product catalog, its folder dct4/2300-rm4, identity.label (its statements' label token)",
    ),
    parent: None,
    aliases: &[],
    boards: &[&RM4_0532],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "RM-4",
        }],
        boards: &[&RM4_0532],
        package: Some(&PACKAGE),
        landmarks: Some(SetKey("dct4")),
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::d(
            "the product catalog, its folder dct4/2300-rm4, builds.yaml: its builds' images spell RM-4; a build nobody \
             verified runs the DSP's own code; the image platform's landmark set by its key, to be measured on its \
             builds",
        ),
    }],
    builds: &[&V0811],
    variants: &[&EURO_AE],
    reference_variant: Some(&EURO_AE),
    default_skin: Some("rm-4/white"),
    radio: Fact::c(
        &[RadioSystem::Gsm],
        folder!("summary.radio (gsm); its software has no GPRS: no packet service among 8.11's tasks and menus [C:fw]"),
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
            "survey:runs: 08.11's factory die: Menu, Messages, Info service, the fourteenth item [C:run]",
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

    /// The eighteen keys take every line the manual's table names, and no line twice. 8.11 sets up the same: both
    /// ports' six lines, and the pins 1, 20, 21, 25, 27 and 28 \[C:fw\].
    #[test]
    fn every_line_the_firmware_sets_up_is_one_key_s() {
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
        let ports: Vec<(u8, u8)> = (0..2).flat_map(|p| (0..6).map(move |b| (p, b))).collect();
        assert_eq!(lines, ports);
        assert_eq!(pins, [1, 20, 21, 25, 27, 28]);
    }
}
