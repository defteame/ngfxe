// SPDX-License-Identifier: MPL-2.0

//! RH-64 (Nokia 1600): one board, the family's small colour phone without files, browser, packet data or Java.
//!
//! **The board** (the drawings' "1jv_50e", which the 1110 shares) is the UPP2M v2 with nothing but its flash beside it
//! on the memory bus, and three parts no other board here fits:
//!
//! | Position | Part | Model |
//! |---|---|---|
//! | D2800, the die | UPP2M V2 10x10 | `upp2m-v2` |
//! | D2200, the power chip | UEMCLite V2.2 | `uemclite` |
//! | D3000, the flash | 32 Mbit, 1.8 V, VFBGA44 | `nor::NOR_2MX16_VFBGA44` |
//! | N7600, the radio chip | HUGIN + (PMB3258 V1.1), no reset line | `hugin` |
//! | H2400, the display module | NAXOS, 98 x 70 cells, all of them painted | `st7628` |
//! | N2150, the loudspeaker amplifier | TPA2010D1, its shutdown on GenIO 14 | `amplifier`: its level in the mix |
//!
//! One loudspeaker serves as the earpiece, the hands-free speaker and the ringer: two switches on GenIO 15 put the
//! power chip's earpiece output on it past the amplifier. The drawings put the flash's write protect on GenIO 23 and
//! the radio's transmitter on GenIO 5; the FM radio's lines are named, but nothing is fitted on them.
//!
//! **The End key is the power key.** The board has one key on the power chip's input, and the drawings name it "End".
//! The scroll key's middle has a contact of its own on the board (S2421, port 0 bit 0 to ground); 07.02's key scan
//! never looks at that line and its key table has no code for it \[C:fw\], so it is no key here.

use ngfxe_desc::companion::uem::{AdcReading, HeadsetLevels, SoundOutput, UemPin, UemSetup, VolumeRef};
use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{
    Abilities, Attach, Band, Board, Build, BuildIdentity, BuildKind, BuildPins, BuildStatus, Companion, CompanionPin,
    CompanionSetup, Connector, ConnectorKind, ConnectorPoint, Digest, DspDefaults, DspImpl, Ev, Fact, FilePin,
    FirmwarePairing, Fitment, ImageIdentity, ImageRole, ImageVersion, Key, KeyFunction, KeyWire, Keypad, LcdView,
    NavKey, NetProgram, Node, PackageForm, PackageRule, Part, PartRef, PmSource, PmSourceUse, PmicInput, PointAt,
    ProcedureId, Product, RadioSystem, SetKey, StoreArea, Variant, VariantBy,
};
use ngfxe_parts::{audio, nor, panels, power, rf, uem, upp};

use crate::shared;
use crate::shared::volume;

pub mod content;
pub mod settings;

/// Cites a cell of the 1600's catalog folder.
macro_rules! folder {
    ($cell:literal) => {
        concat!("the product catalog, its folder dct4/1600-rh64, ", $cell)
    };
}

/// The service manual's parts list.
const PARTS_LIST: &str = "doc:rh64/1600_rh-64_service_manual p. 33-34";
/// The drawings' sheets: the main chips and the keys (p. 2), the sound, the lights and the display (p. 3), the radio
/// (p. 4).
const DRAWING: &str = "doc:rh64/Schematics 1.0 2005-07-12 RH-64 RH-70 p. 2-4";
/// The headset socket on the drawings and in the manual's table of the system connector.
const HEADSET: &str = "doc:rh64/Schematics 1.0 2005-07-12 RH-64 RH-70 p. 2 (the socket's switch ties HEADINT to XEARP \
                       while no plug is in); doc:rh64/1600_rh-64_service_manual, the system module chapter p. 8-11 \
                       (XEARP biased to 0.8 V; the hook by heavy loading of the microphone's bias)";
/// The keypad on the drawings and in the newest build.
const KEYPAD: &str = "doc:rh64/Schematics 1.0 2005-07-12 RH-64 RH-70 p. 2-3; survey:firmware (7.02: the scan \
                      0x01106CDA and its table of the positions at 0x011CF142 give the same keys)";

/// D3000: the only memory outside the main chip. The board leaves the part's upper address lines open, so it answers
/// again every 4 MiB of chip select 0's window.
static FLASH: Part = Part {
    refdes: Fact::c("D3000", PARTS_LIST),
    fit: Fitment::One(PartRef::Mem(&nor::NOR_2MX16_VFBGA44)),
    attach: &[Attach::Upp(UppPoint::FlashCs0)],
    ev: Ev::c(PARTS_LIST),
};

/// The display module behind H2400. The view is the whole glass, 98 x 70 cells, and the firmware paints all of them
/// (`ngfxe-part-display`'s panel row). Nokia gives the display as 96 x 68 pixels; whether the cover's window hides the
/// outer cells is not known.
static PANEL: Part = Part {
    refdes: Fact::c("H2400", DRAWING),
    fit: Fitment::One(PartRef::Panel(&panels::NAXOS_ST7628)),
    attach: &[Attach::Upp(UppPoint::Lcd {
        reset_genio: Fact::c(4, DRAWING),
        view: Fact::c(
            LcdView {
                org_row: 0,
                org_col: 0,
                rows: 70,
                cols: 98,
            },
            "survey:firmware (7.02: the driver's size is 98 x 70, 0x01103686, and its start-up clears columns 0 to 97 \
             of rows 0 to 69)",
        ),
    })],
    ev: Ev::c(
        "doc:rh64/Service Bulletins/SB-002 version 9 (2008-10-02): the spare part \"LCD PM 98x70 RGB CSTN COG Naxos \
         VE\"",
    ),
};

/// N2150 between the power chip's earpiece output and the loudspeaker: on while GenIO 14 is high, for the ringing
/// tones and the hands-free sound; GenIO 15's switches put the earpiece output on the loudspeaker past it.
static AMP: Part = Part {
    refdes: Fact::c("N2150", PARTS_LIST),
    fit: Fitment::One(PartRef::Amplifier(&audio::TPA2010D1)),
    attach: &[Attach::Upp(UppPoint::Amplifier {
        shutdown_genio: Fact::c(
            14,
            "doc:rh64/Schematics 1.0 2005-07-12 RH-64 RH-70 p. 3 (GENIO(14) on N2150's shutdown); survey:firmware \
             (7.02: its pin table 0x011C98FC names GenIO 14 the amplifier's)",
        ),
    })],
    ev: Ev::c(PARTS_LIST),
};

/// N7600 on the SCU's RF control bus: enable, data and clock, and no reset line.
static RF: Part = Part {
    refdes: Fact::c("N7600", PARTS_LIST),
    fit: Fitment::One(PartRef::Rf(&rf::HUGIN_PLUS_PMB3258)),
    attach: &[Attach::Upp(UppPoint::RfBusNoReset)],
    ev: Ev::c(PARTS_LIST),
};

/// The 1600's sounds at their defaults ([`volume`]). Its ringing tone rises: it opens at code 15 and steps up to 9,
/// which it holds after about 6 s \[C:run\].
static VOLUME: [VolumeRef; 3] = [
    volume::key_tones(SoundOutput::Ear, 6),
    volume::ringing(SoundOutput::Hf, 9),
    volume::call(7),
];

/// The board's setup of its UEMCLite: the family's charged battery and charger, and the 8310's kind of headset socket.
/// The power chip has no backup cell; the bits a charged one would show are the family's, which nothing found in 07.02
/// reads \[S\]. Its one light output feeds one driver whose current runs through the display's LEDs and then the keys':
/// both always light together.
static UEM_SETUP: UemSetup = UemSetup {
    adc: &[
        shared::uem::ADC_CHARGED_NOTHING_PLUGGED[0],
        // the accessory line while no plug is in
        AdcReading {
            channel: 5,
            value: HEADINT_NO_PLUG,
            ev: Ev::d(HEADSET),
        },
    ],
    charger: shared::uem::CHARGER_LEVELS,
    headset: HeadsetLevels {
        // a plug opens the switch, and the line rises to its supply
        detect_in: Fact::d(0x03F0, HEADSET),
        detect_out: Fact::d(HEADINT_NO_PLUG, HEADSET),
        ..shared::uem::HEADSET_LEVELS
    },
    backup: shared::uem::BACKUP_CHARGED,
    lights: Fact::c(
        shared::uem::DLIGHT_LIGHTS_BOTH,
        "doc:rh64/Schematics 1.0 2005-07-12 RH-64 RH-70 p. 3 (KDLIGHT enables N2400, whose output runs through the \
         display's LEDs and V2400, the keys')",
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

/// HEADINT at XEARP's bias: 0.8 V on the converter's 2.78 V scale.
const HEADINT_NO_PLUG: u16 = 0x0126;

const UPP: &str = "upp";

/// The headset socket: a four-pole plug with a switch of its own, beside the charger's.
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
            ev: Ev::c(HEADSET),
        },
        ConnectorPoint {
            line: "XMICP",
            node: UPP,
            at: PointAt::Companion {
                index: 0,
                pin: CompanionPin::Uem(UemPin::HookInt),
            },
            ev: Ev::c(HEADSET),
        },
    ],
    options: &[&shared::accessories::HEADSET],
    default: None,
    ev: Ev::c(HEADSET),
};

macro_rules! matrix {
    ($name:literal, $col:literal, $row:literal) => {
        Key {
            name: $name,
            functions: &[],
            wires: &[(UPP, KeyWire::Matrix { col: $col, row: $row })],
            ev: Ev::c(KEYPAD),
        }
    };
}

/// A plug named as a key.
macro_rules! plug {
    ($name:literal, $function:ident, $input:ident, $ev:expr) => {
        Key {
            name: $name,
            functions: &[KeyFunction::$function],
            wires: &[(UPP, KeyWire::Pmic(PmicInput::$input))],
            ev: $ev,
        }
    };
}

static KEYS: Keypad = Keypad {
    keys: &[
        matrix!("rsk", 1, 1),
        matrix!("lsk", 4, 1),
        matrix!("up", 2, 1),
        matrix!("down", 3, 1),
        matrix!("left", 4, 0),
        matrix!("right", 1, 0),
        matrix!("send", 3, 0),
        Key {
            name: "end",
            functions: &[KeyFunction::Power],
            wires: &[(UPP, KeyWire::Pmic(PmicInput::Pwronx))],
            ev: Ev::c(
                "doc:rh64/Schematics 2006-04-13 p. 2 (the switch on PWRONX: \"End, POWER KEY\"); survey:firmware \
                 (7.02: the scan's 21st position is read from the power chip, 0x01106CC6)",
            ),
        },
        matrix!("1", 1, 4),
        matrix!("2", 1, 3),
        matrix!("3", 1, 2),
        matrix!("4", 2, 4),
        matrix!("5", 2, 3),
        matrix!("6", 2, 2),
        matrix!("7", 3, 4),
        matrix!("8", 3, 3),
        matrix!("9", 3, 2),
        matrix!("*", 4, 4),
        matrix!("0", 4, 3),
        matrix!("#", 4, 2),
        plug!("charger", Charger, Charger, Ev::c(DRAWING)),
        plug!("headset", Headset, Headset, Ev::c(HEADSET)),
        plug!("hook", Hook, Hook, Ev::c(HEADSET)),
        plug!(
            "simout",
            SimOut,
            SimOut,
            Ev::d(
                "doc:rh64/Schematics 1.0 2005-07-12 RH-64 RH-70 p. 2 (the card-detect ball ends on a test point: \
                   a missing card shows by its silence alone)"
            )
        ),
    ],
    titles: &[],
    marks: &[],
    places: &[],
    nav: Fact::c(NavKey::Pad, folder!("lead.webp (one key with four arrows)")),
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
    silicon: &upp::UPP2M_V2,
    companions: &[Companion {
        part: &uem::UEMCLITE_2_2,
        setup: CompanionSetup::Uem(&UEM_SETUP),
    }],
    parts: &[&FLASH, &PANEL, &RF, &AMP],
    links: &shared::selftest::SELFTEST_NETS,
    lights: &[],
};

/// The only board: no document prints its hardware id.
pub static RH64_R1: Board = Board {
    id: "rh64-r1",
    title: "Nokia 1600 (RH-64)",
    hwid: Fact::Unknown("no document of the phone prints a hardware id"),
    nodes: &[&NODE],
    links: &[],
    clocks: &shared::clocks::GSM_26MHZ,
    bands: Fact::c(
        &[Band::Egsm900, Band::Dcs1800],
        folder!("identity.radio (doc:rh64/1600_rh-64_service_manual p. 17)"),
    ),
    step_node: &NODE,
    ui_node: &NODE,
    keys: &KEYS,
    battery: Some(&power::BL5C_900MAH),
    draw_ma: shared::uem::DRAW_MA,
    legality: &[],
    bulletins: &[],
    connectors: &[shared::connectors::CHARGER_JACK, HEADSET_JACK, shared::connectors::SIM],
    poses: &[],
};

/// The 1600's packages: the data package's installer, its product-type file `RH_64.INI` naming a main image, a language
/// pack's template and a NAI file's (`NaiFile1`), each product code's file the pack and the NAI file it takes; laid by
/// the Series 30 procedure, without a product file.
static PACKAGE: PackageRule = PackageRule {
    form: PackageForm::DataPackage,
    variant: VariantBy::ProductFile,
    sw_type: None,
    pm_sources: Fact::s(
        &[PmSourceUse {
            source: PmSource::Bare,
            dsp: &[DspImpl::Lle],
        }],
        "survey:runs (07.02 laid from its package alone formats its store at its first start, and after the full \
         factory set starts to the idle screen, registers, calls and texts both ways [C:run])",
    ),
    made: Fact::d(
        &[],
        "survey:runs (the phone finds the cell, reads a -62 dBm cell as -62 and registers without a tuning record in \
         its store: its DSP keeps its own level tables [C:run])",
    ),
    settings: None,
    first_start: None,
    loader: None,
    procedure: ProcedureId("dct4-s30"),
    content_id: None,
    ev: Ev::c(
        "survey:firmware (07.02's package: RH_64.INI names rh64_07.020, rh64_07.02? and rh640_nai7.02?; 333 product \
         codes, each naming a pack and a NAI file of the same letter; no content file; the containers' erase areas)",
    ),
};

/// Euro AA: product code 0525087, language pack and NAI file `aa`. The reference variant \[S\]: the lowest of the
/// package's European codes; it names no product profile, so the factory writes none.
pub static EURO_AA: Variant = Variant {
    code: Fact::s(
        "0525087",
        "survey:firmware (the package's 0525087.ini: ProductType RH-64, EURO AA - Latin); chosen: the lowest European \
         code",
    ),
    group: Fact::c("EURO AA - Latin", "survey:firmware (0525087.ini's Description)"),
    operator: None,
    packs: &[(ImageRole::Ppm, Fact::c("aa", "survey:firmware (0525087.ini's PpmId)"))],
    version: None,
    ev: Ev::s("survey:firmware (the variant of the reference die)"),
};

/// What 07.02's die is made of: the data package v34.00's members, loose.
static PINS_0702: BuildPins = BuildPins {
    package: FilePin {
        name: "RH-64_dp_v_34_00_MCUSW7_02.exe",
        digest: Digest {
            size: 101_746_600,
            sha256: "c9da64c75d43dbdbfc3cf4e9093ca01c6a072853e7e25633c74344f582b31b87",
        },
    },
    variant_package: None,
    container: None,
    members: &[
        (ImageRole::Mcu, "rh64_07.020"),
        (ImageRole::Ppm, "rh64_07.02aa"),
        (ImageRole::Nai, "rh640_nai7.02aa"),
    ],
    pack_digests: &[
        Digest {
            size: 1_638_335,
            sha256: "53d808ba7cba88fd011a37f55d1b0dddf022d6c84c46aec4219e7ccefacc608a",
        },
        Digest {
            size: 141_653,
            sha256: "21a2f0ac5049ee28fe634e69775b064ebde8d774b9ef1a45552df3510f490556",
        },
    ],
    product_file: None,
    mcu: Some(Digest {
        size: 1_925_856,
        sha256: "0f77b05b6632e30615958d51a82dd9355343c1faab82ab9d98513b06d66c0836",
    }),
    board: &RH64_R1,
    settings: Fact::d(&settings::AUTO_UPDATE_RH64, shared::settings::AUTO_UPDATE_OLDER_WHY),
    ev: Ev::c(
        "survey:firmware (the package as the library holds it, its members for 0525087.ini; the MCU image decrypted, its \
         SHA-256 the catalog's key) [C:run]",
    ),
};

/// MCU SW 07.02 (dated 10-12-07), the newest: laid from its installer alone (`ngfxe factory build rh64-v0702`), its DSP
/// running its own code.
pub static V0702: Build = Build {
    id: "rh64-v0702",
    kind: BuildKind::Retail,
    title: "1600 RH-64, MCU 07.02",
    identity: BuildIdentity::Images(&[ImageVersion::mcu("RH-64", 7, 2)]),
    variants: &[&EURO_AA],
    content: None,
    pins: Some(&PINS_0702),
    landmarks: None,
    dsp: None,
    dsp_programs: &[shared::dsp::program(
        "05255e9735ba99178e7f256c88d39a59e85a318fd668f1a12260adf7ba5f972e",
        323_324,
    )],
    accessory_ids: None,
    // the factory's die from the installer alone, which the scenarios' goldens were recorded on
    status: BuildStatus::Bringup {
        die: Some("9bcbb52c1e4b7f0ad0827ab4e499ff40923451f66be6b30514ecee85ebffa9e5"),
        bare_die: None,
        media: &[],
    },
    ev: Ev::c(folder!(
        "builds.yaml: the build 0f77b05b6632e30615958d51a82dd9355343c1faab82ab9d98513b06d66c0836 (MCU 7.02)"
    )),
};

/// 07.02's tasks: calls, texts, tones, the SIM, the battery and the cable's bus.
const TASKS: &str = "the product catalog, its folder dct4/1600-rh64, firmware.tasks: none of the 22 tasks of its \
                     software serves it [C:fw]";

/// RH-64 (Nokia 1600).
pub static PRODUCT: Product = Product {
    designator: "RH-64",
    names: &["Nokia 1600"],
    label: Fact::c(
        "DCT-4",
        "the product catalog, its folder dct4/1600-rh64, identity.label (its statements' label token)",
    ),
    parent: None,
    aliases: &[],
    boards: &[&RH64_R1],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "RH-64",
        }],
        boards: &[&RH64_R1],
        package: Some(&PACKAGE),
        landmarks: Some(SetKey("dct4")),
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::d(
            "the product catalog, its folder dct4/1600-rh64, builds.yaml: its builds' images spell RH-64; a build \
             nobody verified runs the DSP's own code; the image platform's landmark set by its key, to be measured on \
             its builds",
        ),
    }],
    builds: &[&V0702],
    variants: &[&EURO_AA],
    reference_variant: Some(&EURO_AA),
    default_skin: Some("rh-64/silver"),
    radio: Fact::c(
        &[RadioSystem::Gsm],
        "the product catalog, its folder dct4/1600-rh64, identity.radio; firmware.tasks: no packet-data task [C:fw]",
    ),
    abilities: Abilities {
        multimedia: Fact::c(false, TASKS),
        java: Fact::c(false, TASKS),
        browser: Fact::c(false, TASKS),
        html: Fact::c(false, TASKS),
        pages_end_browser: Fact::c(false, TASKS),
        pages_slow: Fact::Unknown("not measured: it has no browser"),
        cache_menu: Fact::Unknown("no browser"),
        long_start_s: Fact::Unknown("no start of a minute was seen"),
        files: Fact::c(false, TASKS),
        lists: shared::content::CONTACTS_ALONE,
        contacts_in: Fact::c(
            Some(StoreArea {
                at: 0x003C_0000,
                len: 0x0003_0000,
            }),
            "survey:firmware: 07.02's answer to a computer has 16 bytes for a contact's name and copies up to 16 \
             letters of two bytes into them [C:fw]; asked for a name of eight letters or more it restarts now and \
             then [C:run]; the area its flashing erases for the records it keeps, the three pages below the last \
             block, whose contacts are those it gives over its cable: ngfxe:tests/tests/personal_data.rs [C:run]",
        ),
        card_menu: Fact::Unknown("no slot for a memory card"),
        card_apps_numbered: Fact::Unknown("no slot for a memory card"),
        broadcast_menu: Fact::c(
            "Messages › Message settings › Info service",
            "survey:runs: 07.02's factory die: Menu, Messages, Message settings, Info service [C:run]",
        ),
        broadcast_topic_first: Fact::c(
            false,
            "survey:runs: 07.02's factory die shows one sent before its topic was on too [C:run]",
        ),
        mail: Fact::c(NetProgram::No, TASKS),
        stream: Fact::c(NetProgram::No, shared::content::NO_STREAM),
        special_texts: Fact::c(
            &["card", "entry", "tone", "picture"],
            "survey:runs: V 07.02: each sent, announced and opened, with Save offered or the picture shown; a \
             group's logo and a bookmark come as a text that cannot be displayed; the operator's logo is opened, \
             saved and activated, but the idle screen goes on showing the network's name [C:run]",
        ),
        port_wait_s: Fact::c(
            0,
            "survey:runs: a business card sent while it was off is kept after the power key [C:run]",
        ),
        first_settings_s: Fact::Unknown("no first start of a new one was seen to need longer than its later starts"),
        download_slots: Fact::Unknown(shared::content::NO_PACKET_DATA),
        sync: Fact::c(NetProgram::No, TASKS),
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

    /// 07.02 scans columns 1 to 4 and rows 0 to 4; its table has a key at each of the twenty positions but column 2 of
    /// row 0 \[C:fw\].
    #[test]
    fn every_position_the_firmware_has_a_key_at_is_one_key_s() {
        let mut at: Vec<(u8, u8)> = KEYS
            .keys
            .iter()
            .filter_map(|k| match k.wires {
                [(_, KeyWire::Matrix { col, row })] => Some((*col, *row)),
                _ => None,
            })
            .collect();
        at.sort_unstable();
        let keyed: Vec<(u8, u8)> = (1..=4)
            .flat_map(|col| (0..=4).map(move |row| (col, row)))
            .filter(|at| *at != (2, 0))
            .collect();
        assert_eq!(at, keyed);
    }
}
