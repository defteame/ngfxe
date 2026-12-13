// SPDX-License-Identifier: MPL-2.0

//! NHM-7 (Nokia 8310, Nokia 6500), LA5 parts-list issue 13.2 (HW 8.01–8.02).

use ngfxe_desc::companion::uem::{AdcReading, HeadsetLevels, LightOutput, LightRouting, UemPin, UemSetup};
use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{
    Attach, Band, Board, Companion, CompanionPin, CompanionSetup, Connector, ConnectorKind, ConnectorPoint,
    DspDefaults, DspImpl, Ev, Fact, FirmwarePairing, Fitment, HwidRange, ImageIdentity, ImageRole, Key, KeyFunction,
    KeyWire, Keypad, LcdView, Node, Part, PartRef, PmicInput, PointAt, Product, RadioSystem, SetKey,
};
use ngfxe_parts::{fm, ir, nor, panels, power, rf, uem, upp};

use crate::shared;

pub mod content;

const BRING_UP: &str = "ngfxe:docs/architecture/families/upp.md#early-upp-bring-up";
const PARTS_LIST: &str = "doc:nhm7/L3 L4 Issue 2 2002-03/4-NHM7PARTS pp.26–27";
const SIDE_KEYS: &str = "doc:NHM-7 LA5 schematics, User Interface and Audio sheet 3, S301/S302 through Z301";
const INFRARED: &str = "doc:NHM-7 LA5 schematics, Infrared module sheet 7, V351 and V350";
const HEADSET: &str = "doc:NHM-7 LA5 schematics, System connector sheet 2 and User Interface and Audio sheet 3";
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

static KEYS: Keypad = Keypad {
    keys: &[
        matrix!("volup", 1, 0, Ev::r(SIDE_KEYS)),
        matrix!("voldown", 0, 0, Ev::r(SIDE_KEYS)),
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
        package: None,
        landmarks: Some(SetKey("dct4")),
        landmarks_path: None,
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::d(
            "the product catalog, its folder dct4/8310-nhm7, builds.yaml: its builds' images spell NHM-7; a build \
             nobody verified runs the DSP's own code; the image platform's landmark set by its key, to be measured on \
             its builds",
        ),
    }],
    builds: &[],
    variants: &[],
    reference_variant: None,
    default_skin: None,
    radio: Fact::c(&[RadioSystem::Gsm, RadioSystem::Gprs], BRING_UP),
    legality: &[],
};
