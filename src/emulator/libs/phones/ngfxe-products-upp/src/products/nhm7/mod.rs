// SPDX-License-Identifier: MPL-2.0

//! NHM-7 (Nokia 8310, Nokia 6500), LA5 parts-list issue 13.2 (HW 8.01–8.02).
//!
//! **An early phone's software.** Its package holds a main image and language packs, and no content pack: the pictures,
//! tones and games are in the main image, and the phone keeps no file system. The main image keeps its language packs
//! enciphered with its own key \[C:fw\], and its permanent memory is a store older than the other modelled phones'
//! (its pages open with `PMMCAT`), which the phone formats at its first start (`PACKAGE`).

use ngfxe_desc::companion::uem::{
    AdcReading, HeadsetLevels, LightOutput, LightRouting, SoundOutput, UemPin, UemSetup, VolumeRef,
};
use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{
    Abilities, Attach, Band, Board, Build, BuildIdentity, BuildKind, BuildPins, BuildStatus, Companion, CompanionPin,
    CompanionSetup, Connector, ConnectorKind, ConnectorPoint, Digest, DspDefaults, DspImpl, Ev, Fact, FilePin,
    FirmwarePairing, Fitment, HwidRange, ImageIdentity, ImageRole, ImageVersion, Key, KeyFunction, KeyWire, Keypad,
    LcdView, NavKey, NetProgram, Node, PackageForm, PackageRule, Part, PartRef, PmSource, PmSourceUse, PmicInput,
    PointAt, ProcedureId, Product, RadioSystem, SetKey, Variant, VariantBy,
};
use ngfxe_parts::{audio, fm, ir, nor, panels, power, rf, uem, upp};

use crate::shared;
use crate::shared::volume;

pub mod content;
pub mod settings;

/// Cites a cell of the 8310's product catalog folder.
macro_rules! folder {
    ($cell:literal) => {
        concat!("the product catalog, its folder dct4/8310-nhm7, ", $cell)
    };
}

const BRING_UP: &str = "ngfxe:docs/architecture/families/upp.md#early-upp-bring-up";
const PARTS_LIST: &str = "doc:nhm7/L3 L4 Issue 2 2002-03/4-NHM7PARTS pp.26–27";
/// The side keys: both on ROW0, volume up (S301) on COL1 and volume down (S302) on COL4.
const SIDE_KEYS: &str = "doc:nhm7/L3 L4 Issue 1 2001-10/trouble p.23 (Keypad faults 3: S301 on ROW0 and COL1, S302 on \
                         ROW0 and COL4); NHM-7 LA5 schematics, User Interface and Audio sheet 3";
const INFRARED: &str = "doc:NHM-7 LA5 schematics, Infrared module sheet 7, V351 and V350";
const HEADSET: &str = "doc:NHM-7 LA5 schematics, System connector sheet 2 and User Interface and Audio sheet 3";
/// The content types its firmware knows, read in 06.20, the newest: WAP's own, cards and calendar notes, none of a
/// multimedia message's.
const NO_MMS: &str = "the MCU image of 06.20: it names application/vnd.wap.wmlc, text/x-vcard and text/x-vcalendar, and \
                      nothing of application/vnd.wap.mms-message [C:fw]; the product catalog, its folder \
                      dct4/8310-nhm7, spec.media: picture messages, the text messages' kind [W]";
/// Its builds name no Java platform.
const NO_JAVA: &str = "the MCU image of 06.20: no MIDP, CLDC or MIDlet in it [C:fw]; the product catalog, its folder \
                       dct4/8310-nhm7: no firmware.java cell, which its census writes for each build that names one";
/// It has no file system: names, texts and notes are records of its permanent memory.
const NO_FILES: &str = "survey:boards (06.20 asked over its cable: no request of the file service is answered, by a \
                        file's number or by its path; its flash holds none of the stores the later models keep their \
                        files in) [C:run]";

/// Its browser: a WAP one.
const BROWSER: &str = "the MCU image of 06.20: it names application/vnd.wap.wmlc [C:fw]; the product catalog, its \
                       folder dct4/8310-nhm7, spec.media: a WAP 1.2.1 browser [W]";
/// Its browser is a WAP 1.2.1 one, for WML.
const NO_HTML: &str = "the MCU image of 06.20: no XHTML type in it, and text/html in WSP's list of assigned types \
                       alone [C:fw]; an HTML page as its site served it ends in the phone's \"File format \
                       unknown\" [C:run]; the product catalog, its folder dct4/8310-nhm7, spec.media: a WAP \
                       1.2.1 browser [W]";
/// A page opened before is shown again from its own memory.
const KEPT: &str = "survey:runs: 06.20: a small WML page opened, the phone switched off and on, the same address opened \
                    again: its browser shows the page of before and asks the network for nothing, until Clear the \
                    cache, the last line of Services [C:run]";

const FM_BUS: &str = "doc:nhm7/L3 L4 Issue 2 2002-03/3-NHM7SYS p.26 (FM radio digital interface)";

static FLASH: Part = Part {
    refdes: Fact::c("D450", PARTS_LIST),
    fit: Fitment::One(PartRef::Mem(&nor::NOR_4341207)),
    attach: &[Attach::Upp(UppPoint::FlashCs0)],
    ev: Ev::c(PARTS_LIST),
};

static LCD: Part = Part {
    refdes: Fact::s("LCD", BRING_UP),
    fit: Fitment::One(PartRef::Panel(&panels::DISPLAY_MONO_84X48)),
    attach: &[Attach::Upp(UppPoint::Lcd {
        reset_genio: Fact::s(4, BRING_UP),
        view: Fact::r(
            LcdView {
                org_row: 0,
                org_col: 0,
                rows: 48,
                cols: 84,
            },
            BRING_UP,
        ),
    })],
    ev: Ev::r(BRING_UP),
};

static RF: Part = Part {
    refdes: Fact::c("N600", PARTS_LIST),
    fit: Fitment::One(PartRef::Rf(&rf::HAGAR5_4370781)),
    attach: &[Attach::Upp(UppPoint::RfBus {
        reset_genio: Fact::r(6, "doc:NHM-7 LA5 schematics, GSM RF–BB Interface p.B–13"),
        reset_active_high: Fact::d(true, BRING_UP),
    })],
    ev: Ev::c(PARTS_LIST),
};

static IR: Part = Part {
    refdes: Fact::r("V351", INFRARED),
    fit: Fitment::One(PartRef::Ir(&ir::TFDU5102)),
    attach: &[Attach::Upp(UppPoint::Ir {
        sd_genio: Fact::r(10, INFRARED),
        sd_active_high: Fact::d(
            false,
            "doc:NHM-7 LA5 schematics sheet 7, V350 inverts GenIO10; TFDU5102 SD is active high",
        ),
    })],
    ev: Ev::r(INFRARED),
};

static FM: Part = Part {
    refdes: Fact::c("N356", PARTS_LIST),
    fit: Fitment::One(PartRef::Fm(&fm::TEA5757)),
    attach: &[Attach::Upp(UppPoint::FmWithStatus {
        wr: Fact::c(8, FM_BUS),
        clk: Fact::c(11, FM_BUS),
        data: Fact::c(12, FM_BUS),
        status: Fact::c(27, FM_BUS),
        reference: Fact::c(3, FM_BUS),
        reference_hz: Fact::d(74_713, BRING_UP),
    })],
    ev: Ev::c(FM_BUS),
};

/// The 8310's sounds at their defaults ([`volume`]).
static VOLUME: [VolumeRef; 2] = [volume::key_tones(SoundOutput::Ear, 6), volume::call(9)];

static UEM_SETUP: UemSetup = UemSetup {
    adc: &[
        shared::uem::ADC_CHARGED_NOTHING_PLUGGED[0],
        shared::uem::ADC_CHARGED_NOTHING_PLUGGED[1],
        AdcReading {
            channel: 6,
            value: 414,
            ev: Ev::d(BRING_UP),
        },
    ],
    charger: shared::uem::CHARGER_LEVELS,
    headset: HeadsetLevels {
        // X100 opens the HEADINT-to-XEARP contact on insertion. The accessory classifier then wants a count
        // of at least 736 (v06.04 at 0x01293138 and 0x01293C04).
        detect_in: Fact::d(0x03F0, BRING_UP),
        detect_out: Fact::d(0x0126, HEADSET),
        ..shared::uem::HEADSET_LEVELS
    },
    backup: shared::uem::BACKUP_CHARGED,
    lights: Fact::c(
        LightRouting {
            display: LightOutput::Klight,
            keypad: LightOutput::Klight,
        },
        "doc:nhm7/L3 L4 Issue 2 2002-03/3-NHM7SYS pp.19, 40–41",
    ),
    thermometer: None,
    buzzer: Some(&audio::BUZZER_5140211),
    fm_input: None,
    mic_gain: None,
    earpiece_below_db: None,
    volume: &VOLUME,
    scale: None,
    radio: &[],
};

const UPP: &str = "upp";

// The headset and charger use separate sockets on the X100 bottom assembly.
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

macro_rules! matrix {
    ($name:literal, $col:literal, $row:literal) => {
        matrix!($name, $col, $row, Ev::r(BRING_UP))
    };
    ($name:literal, $col:literal, $row:literal, $ev:expr) => {
        Key {
            name: $name,
            functions: &[],
            wires: &[(UPP, KeyWire::Matrix { col: $col, row: $row })],
            ev: $ev,
        }
    };
}

/// Its software looks at the power key about 0.65 s after its permanent memory is ready, and switches the phone off where
/// the key is up by then. Where the phone was stopped in the middle of tidying that memory, a start first finishes the
/// work: 0.7 s for a block to erase, about 0.11 ms for each word to copy. A whole block of 32,700 words to copy, with an
/// erase before it and one more as a margin, comes to 5.8 s; eight seconds leave room over that.
const START_HOLD: &str = "survey:boards (06.20: the key is wanted for 0.7 s on a fresh memory, for 1.4 s after a block \
                          erased first, for 2.0 s after 12,000 words copied first, and for 1.6 s at most on a phone \
                          with its 500 names, whose tidying copies 9,400 words [C:run]; for a whole block, 5.8 s [D]; \
                          held 6, 8 or 10 s, the phone shows and plays exactly what it does with 1 s, with the PIN \
                          typed and keys pressed while the key is held, on fresh, used, cut short and full memories, \
                          with the charger in, the PIN asked for and no SIM [C:run])";

static KEYS: Keypad = Keypad {
    keys: &[
        matrix!("volup", 1, 0, Ev::r(SIDE_KEYS)),
        matrix!("voldown", 4, 0, Ev::r(SIDE_KEYS)),
        matrix!("lsk", 1, 1),
        matrix!("1", 1, 2),
        matrix!("2", 1, 3),
        matrix!("3", 1, 4),
        matrix!("send", 2, 0),
        matrix!("up", 2, 1),
        matrix!("4", 2, 2),
        matrix!("5", 2, 3),
        matrix!("6", 2, 4),
        matrix!("end", 3, 0),
        matrix!("down", 3, 1),
        matrix!("7", 3, 2),
        matrix!("8", 3, 3),
        matrix!("9", 3, 4),
        matrix!("rsk", 4, 1),
        matrix!("*", 4, 2),
        matrix!("0", 4, 3),
        matrix!("#", 4, 4),
        Key {
            name: "power",
            functions: &[KeyFunction::Power],
            wires: &[(UPP, KeyWire::Pmic(PmicInput::Pwronx))],
            ev: Ev::d(BRING_UP),
        },
        Key {
            name: "charger",
            functions: &[KeyFunction::Charger],
            wires: &[(UPP, KeyWire::Pmic(PmicInput::Charger))],
            ev: Ev::d(BRING_UP),
        },
        Key {
            name: "headset",
            functions: &[KeyFunction::Headset],
            wires: &[(UPP, KeyWire::Pmic(PmicInput::Headset))],
            ev: Ev::r(HEADSET),
        },
        Key {
            name: "hook",
            functions: &[KeyFunction::Hook],
            wires: &[(UPP, KeyWire::Pmic(PmicInput::Hook))],
            ev: Ev::r(HEADSET),
        },
        Key {
            name: "simout",
            functions: &[KeyFunction::SimOut],
            wires: &[(UPP, KeyWire::Pmic(PmicInput::SimOut))],
            ev: Ev::d(BRING_UP),
        },
    ],
    titles: &[],
    marks: &[],
    places: &[],
    nav: Fact::c(NavKey::Apart, folder!("lead.webp (one key with two ends, up and down)")),
    typing: None,
    start_hold_ms: Fact::d(8_000, START_HOLD),
    off_hold_ms: Keypad::OFF_HOLD_MS,
    power: Keypad::POWER,
    telephone_start: None,
    photo_within_ms: None,
    second: Keypad::SECOND_READ,
    strokes: &[Keypad::PLUS],
};

static NODE: Node = Node {
    id: UPP,
    silicon: &upp::UPP8M_V1_1,
    companions: &[Companion {
        part: &uem::UEM_4370805,
        setup: CompanionSetup::Uem(&UEM_SETUP),
    }],
    parts: &[&FLASH, &LCD, &RF, &IR, &FM],
    links: &shared::selftest::SELFTEST_NETS,
    lights: &[],
};

/// The single NHM-7 configuration used for bring-up.
pub static NHM7_0801: Board = Board {
    id: "nhm7-0801",
    title: "Nokia 8310 (NHM-7), HWID 0801–0802",
    hwid: Fact::c(
        HwidRange {
            first: "0801",
            last: "0802",
        },
        PARTS_LIST,
    ),
    nodes: &[&NODE],
    links: &[],
    clocks: &shared::clocks::GSM_26MHZ,
    bands: Fact::c(
        &[Band::Egsm900, Band::Dcs1800],
        "the NHM-7 product catalog, identity.radio",
    ),
    step_node: &NODE,
    ui_node: &NODE,
    keys: &KEYS,
    battery: Some(&power::BLB2_750MAH),
    draw_ma: shared::uem::DRAW_MA,
    legality: &[],
    bulletins: &[],
    connectors: &[shared::connectors::CHARGER_JACK, HEADSET_JACK, shared::connectors::SIM],
    poses: &[],
};

/// How an NHM-7 build's package is read: an early Data Package. Its installation set keeps the phone's files in a
/// folder of their own; the type file names a main image and a language pack's template, and no content; a product
/// code's `.ini` names the language pack by its letter. Laid by `dct4-ppm`: the main image, one language pack and
/// nothing else, so that the phone formats its own permanent memory at its first start. The records are never laid from
/// a product file: the store is older than the format the writer of the other phones' stores writes.
static PACKAGE: PackageRule = PackageRule {
    form: PackageForm::DataPackage,
    variant: VariantBy::ProductFile,
    sw_type: None,
    pm_sources: Fact::s(
        &[PmSourceUse {
            source: PmSource::Bare,
            dsp: &[DspImpl::Lle],
        }],
        "survey:boards (06.20 laid from its installer alone starts to the idle screen on its DSP's own code, formats \
         its store, registers, calls both ways and sends and takes texts [C:run])",
    ),
    made: Fact::d(
        &[],
        "survey:boards: the DSP's own code asks PM record 1 for its receive tuning (subs 0 and 4) at its start, and \
         without them keeps the gain tables in its own data; a cell at -62 dBm reads -61 with those tables and with \
         records made from the Hagar model, and the phone registers in both cases [C:run]",
    ),
    settings: Some(Fact::d(
        &settings::SETTINGS_NHM7,
        "ngfxe:tests/tests/factory/unregistered.rs, early_built (06.04's image, both records in its store). Both are \
         06.20's own (ngfxe_products_upp::products::nhm7::settings). With them 06.04, 06.01, 05.80 and 05.57 take the \
         network's time and call by the voice tag of a name on the card; 06.04 without them does neither, and its \
         full factory set writes both in the same form; 05.57 writes 66/26 itself, the same [C:run]",
    )),
    first_start: None,
    loader: None,
    procedure: ProcedureId("dct4-ppm"),
    content_id: None,
    ev: Ev::c(
        "survey:boards (06.20's package: the product's files in a folder of the installation set, 213 product codes, \
         16 language packs, no content file; the containers' erase areas) [C:run]",
    ),
};

/// Euro-C, Dark: product code 0504485, language pack `c`. The reference variant \[S\]: a Euro-C code of the package, as
/// the 6610i's and the 3100's references are.
pub static EURO_C_DARK: Variant = Variant {
    code: Fact::s(
        "0504485",
        "survey:boards (the package's 0504485.ini: ProductType NHM-7, Euro-C Dark); chosen: a Euro-C code",
    ),
    group: Fact::c("Euro-C Dark", "survey:boards (0504485.ini's Description)"),
    operator: None,
    packs: &[(ImageRole::Ppm, Fact::c("c", "survey:boards (0504485.ini's PpmId)"))],
    version: None,
    ev: Ev::s("survey:boards (the variant of the reference die)"),
};

/// What 06.20's die is made of: the DP 15.0 package's members, loose.
static PINS_0620: BuildPins = BuildPins {
    package: FilePin {
        name: "NHM-7_dp_v_15.0_MCUSW6_20.exe",
        digest: Digest {
            size: 19_262_233,
            sha256: "9c124cdaf67c5dcb6e8e94908db71f5774a86dcd40edd63282f8e11e7ab99dfa",
        },
    },
    variant_package: None,
    container: None,
    members: &[(ImageRole::Mcu, "nhm75506.200"), (ImageRole::Ppm, "nhm75506.20c")],
    pack_digests: &[Digest {
        size: 917_535,
        sha256: "b98185ccac9b34c08edeae89e6fd572f9b37172901417cccedb072100400206d",
    }],
    product_file: None,
    mcu: Some(Digest {
        size: 5_306_892,
        sha256: "fc125c78f490dd7a20c8f032d95ef4cbd3420dee9a8e9fcfe333a367bc6ee45a",
    }),
    board: &NHM7_0801,
    settings: Fact::d(&settings::SETTINGS_NHM7, settings::SETTINGS_NHM7_WHY),
    ev: Ev::c(
        "survey:boards (the package as the library holds it, its members for 0504485.ini; the MCU image decrypted, its \
         SHA-256 the catalog's key) [C:run]",
    ),
};

/// The golden shard of the menu set `nhm7` (the one-bit screen, two soft keys, a main menu of one item a page).
const SHARD: &str = "tests/golden/scenarios/upp/nhm7.json";

/// MCU SW 06.20 (dated 16-04-03), the newest: verified on the factory's die, laid from its installer alone (`ngfxe
/// factory build nhm7-v0620`), its DSP running its own code.
pub static V0620: Build = Build {
    id: "nhm7-v0620",
    kind: BuildKind::Retail,
    title: "8310 NHM-7, MCU 06.20",
    identity: BuildIdentity::Images(&[ImageVersion::mcu("NHM-7", 6, 20)]),
    variants: &[&EURO_C_DARK],
    content: Some(&content::NHM7_0620),
    pins: Some(&PINS_0620),
    // its own landmark set: the DCT-4 set's windows don't match its reset routine (0x012D7454), which every assertion
    // that ends this software goes through; its assert handler can return, so the set leaves it out [C:fw]
    landmarks: Some(SetKey("dct4_0620")),
    dsp: None,
    dsp_programs: &[shared::dsp::program(
        "3988c9bb4999e206c9a115ab0caccd3c72aeca65668a6b25ed5b5d55303eec5c",
        327_420,
    )],
    accessory_ids: None,
    status: BuildStatus::Verified {
        die: "4e074854996aa621692fc2f430a34d6282a487b79860925693d8f1a136b84087",
        shard: SHARD,
        bare_die: None,
        dsp: DspDefaults::All(DspImpl::Lle),
    },
    ev: Ev::c(folder!(
        "builds.yaml: the build fc125c78f490dd7a20c8f032d95ef4cbd3420dee9a8e9fcfe333a367bc6ee45a (MCU 06.20)"
    )),
};

/// NHM-7 (Nokia 8310, Nokia 6500).
pub static PRODUCT: Product = Product {
    designator: "NHM-7",
    names: &["Nokia 8310", "Nokia 6500"],
    label: Fact::c(
        "DCT-4",
        "the product catalog, its folder dct4/8310-nhm7, identity.label (its statements' label token)",
    ),
    parent: None,
    aliases: &[],
    boards: &[&NHM7_0801],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "NHM-7",
        }],
        boards: &[&NHM7_0801],
        package: Some(&PACKAGE),
        landmarks: Some(SetKey("dct4")),
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::d(
            "the product catalog, its folder dct4/8310-nhm7, builds.yaml: its builds' images spell NHM-7; a build \
             nobody verified runs the DSP's own code; the image platform's landmark set by its key, to be measured on \
             its builds",
        ),
    }],
    builds: &[&V0620],
    variants: &[&EURO_C_DARK],
    reference_variant: Some(&EURO_C_DARK),
    default_skin: Some("nhm-7/blue"),
    radio: Fact::c(&[RadioSystem::Gsm, RadioSystem::Gprs], BRING_UP),
    abilities: Abilities {
        multimedia: Fact::c(false, NO_MMS),
        java: Fact::c(false, NO_JAVA),
        browser: Fact::c(true, BROWSER),
        html: Fact::c(false, NO_HTML),
        pages_end_browser: Fact::c(false, NO_HTML),
        pages_slow: Fact::Unknown("not measured: its browser reads WML alone"),
        cache_menu: Fact::c(Some("Services › Clear the cache"), KEPT),
        long_start_s: Fact::Unknown("no start of a minute was seen"),
        files: Fact::c(false, NO_FILES),
        lists: shared::content::ALL_LISTS,
        contacts_in: shared::content::CONTACTS_ASKED,
        card_menu: Fact::Unknown("no slot for a memory card"),
        card_apps_numbered: Fact::Unknown("no slot for a memory card"),
        broadcast_menu: Fact::c(
            "Messages › Info messages",
            "survey:runs: 06.20's factory die: Menu, Messages, Info messages has Info service (off at first), Topics \
             and Language [C:run]",
        ),
        broadcast_topic_first: Fact::c(
            false,
            "survey:runs: 06.20's factory die shows one sent before its topic was on too [C:run]",
        ),
        mail: Fact::c(
            NetProgram::No,
            "survey:firmware: 06.20's image names no protocol of an e-mail program (SMTP, POP3, IMAP4) [C:fw]; it runs \
             no Java",
        ),
        stream: Fact::c(NetProgram::No, shared::content::NO_STREAM),
        special_texts: Fact::c(
            &["card", "entry", "tone", "logo", "group-logo", "picture", "bookmark"],
            "survey:runs: V 06.20: each sent, announced and opened; the operator's logo then on the idle screen in \
             place of the name, the group's saved to a caller group [C:run]",
        ),
        port_wait_s: Fact::c(
            0,
            "survey:runs: a business card sent while it was off is kept after the power key [C:run]",
        ),
        first_settings_s: Fact::Unknown("no first start of a new one was seen to need longer than its later starts"),
        download_slots: Fact::c(
            1,
            "survey:runs: 06.20's factory die in coding scheme CS-4: the text of a small page is there 2.4 s after the \
             first packet access on three timeslots and 2.1 s after it on one, the page with its pictures after 3.0 \
             and 2.8 s (means of four starts); it has no Java app to load [C:run]",
        ),
        sync: Fact::c(
            NetProgram::No,
            "survey:firmware: the texts of 06.20's menus: none of a Sync program [C:fw]",
        ),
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

    /// The keypad is 5 rows by 4 columns, all of it used: 06.20 scans columns 1 to 4 and rows 0 to 4 (`0x012D7E42`)
    /// and never drives column 0, so a key there would do nothing \[C:fw\].
    #[test]
    fn every_position_the_firmware_scans_is_one_key_s() {
        let mut at: Vec<(u8, u8)> = KEYS
            .keys
            .iter()
            .filter_map(|k| match k.wires {
                [(_, KeyWire::Matrix { col, row })] => Some((*col, *row)),
                _ => None,
            })
            .collect();
        at.sort_unstable();
        let scanned: Vec<(u8, u8)> = (1..=4).flat_map(|col| (0..=4).map(move |row| (col, row))).collect();
        assert_eq!(at, scanned);
    }
}
