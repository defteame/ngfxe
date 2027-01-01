// SPDX-License-Identifier: MPL-2.0

//! Nokia 6600 (NHL-10), the RoHS NH4_055 board with AMD flash. SB-054 introduces the lead-free parts from
//! HWID 8405. SB-073 replaces all four flash dies at HWID 8414 \[C:fw\]. The earlier boards, including the
//! printed circuit with two possible die revisions, are outside this record.
//!
//! The ROM occupies three chip selects. The extension and the 6 MiB C: drive share the fourth (CS1).
//! The camera uses the TCM8100MD model on CCP. The Bluetooth module is on the CBUS. The loudspeaker's amplifier N330
//! hangs on the power chip's HF output with the headset. The infrared transceiver is recorded only. The serial service
//! pads have no user socket.
//! The 5.53.0 global core and its Euro-A variant are the reference pair for tests.

use ngfxe_desc::media::{MediaKind, MediaSlot, MediaSource};
use ngfxe_desc::soc::tiku::PinUse;
use ngfxe_desc::soc::wd2::{Wd2Pin, Wd2Point};
use ngfxe_desc::{
    Abilities, Attach, Band, Board, Clock, ClockGraph, ClockRole, ClockSource, DspDefaults, DspImpl, Ev, Fact,
    FirmwarePairing, Fitment, HwidRange, ImageIdentity, ImageRole, LcdView, NetProgram, Node, Part, PartRef, Product,
    RadioSystem,
};
use ngfxe_parts::{audio, camera, ir, nor, panels, ram, rf, wd2, wireless};

mod build;
mod connectors;
mod content;
mod keypad;
mod power;

pub use build::{EURO_A, INDIA, V5_53_0};

const ROHS: &str = "doc:nhl10/SB/RoHS_compliant_components_for_NHL-10_version_2 p. 2 (NH4_055 from HWID 8405)";
const AMD: &str = "doc:nhl10/SB/HWID_version_8414 p. 1 (D314–D317, AMD 4347287 replaces ST 4347161)";
const BANKS: &str = "doc:nhl10/Schematics_4.0 p. 4 (D314, D316, D315, D317 on FLCS0X to FLCS3X), \
                     5.53.0 boot map at 0x64C [C:fw]";
const PARTS: &str = "doc:nhl10/Iss4/02-nhl10-partslist (NH4_055)";

macro_rules! flash {
    ($part:literal, $base:literal) => {
        Part {
            refdes: Fact::c($part, BANKS),
            fit: Fitment::One(PartRef::Mem(&nor::NOR_4347287)),
            attach: &[Attach::Wd2(Wd2Point::FlashBank {
                base: Fact::c($base, BANKS),
            })],
            ev: Ev::c(AMD),
        }
    };
}

static D314: Part = flash!("D314", 0);
static D316: Part = flash!("D316", 0x0200_0000);
static D315: Part = flash!("D315", 0x0400_0000);
static D317: Part = flash!("D317", 0x0600_0000);

static D312: Part = Part {
    refdes: Fact::c("D312", PARTS),
    fit: Fitment::One(PartRef::Mem(&ram::SDRAM_4347201)),
    attach: &[Attach::Wd2(Wd2Point::Sdram {
        base: Fact::c(
            0x0A00_0000,
            "survey:wd2-6600: 5.53.0 boot map at 0x64C, 16 MiB SDRAM [C:fw]",
        ),
    })],
    ev: Ev::c(ROHS),
};

const RF_LINES: &str = "doc:nhl10/Schematics_4.0 p. 6 (N601's RESET on GenIO 6, its TXP on GenIO 5)";

static N601: Part = Part {
    refdes: Fact::c("N601", PARTS),
    fit: Fitment::One(PartRef::Rf(&rf::MJOELNER_4380013)),
    attach: &[Attach::Wd2(Wd2Point::RfBus {
        reset: Fact::c(Wd2Pin::genio(6), RF_LINES),
        txp: Fact::c(Wd2Pin::genio(5), RF_LINES),
    })],
    ev: Ev::c(ROHS),
};

static N380: Part = Part {
    refdes: Fact::c("N380", PARTS),
    fit: Fitment::One(PartRef::CurrentGauge(&ngfxe_parts::power::ZOCUS_C_4341705)),
    attach: &[Attach::Wd2(Wd2Point::Cbus {
        device: Fact::d(4, "survey:wd2-7610 (the same LM3820 on CBUS)"),
        id: Fact::s(
            0x0400,
            "survey:wd2-7610 (high byte 4 for the LM3820, low byte unmeasured)",
        ),
        interrupt: Some(Fact::d(
            Wd2Pin::gpio(8),
            "doc:nhl10/Schematics_4.0 (Zint on GPIO19, PDA lines start at 11)",
        )),
    })],
    ev: Ev::c(ROHS),
};

static I005: Part = Part {
    refdes: Fact::c("I005", PARTS),
    fit: Fitment::One(PartRef::Panel(&panels::TFT_4850343)),
    attach: &[Attach::Wd2(Wd2Point::Dif {
        view: Fact::c(
            LcdView {
                org_row: 0,
                org_col: 0,
                rows: 208,
                cols: 176,
            },
            "doc:nhl10/Iss4/07-nhl10-sysmod p. 13 (176 by 208 TFT)",
        ),
        reset: Fact::c(Wd2Pin::genio(4), "doc:nhl10/Schematics_4.0 p. 5 (RSTX)"),
    })],
    ev: Ev::c("doc:nhl10/Iss4/02-nhl10-partslist p. 6 (I005, 4850343)"),
};

static I015: Part = Part {
    refdes: Fact::c("I015", PARTS),
    fit: Fitment::One(PartRef::CameraModule(&camera::TCM8100MD_4858025)),
    attach: &[Attach::Wd2(Wd2Point::Ccp {
        clock: Fact::d(
            Wd2Pin::genio(3),
            "survey:wd2-6600: 5.53.0 campdd.pdd clears GenIO 3 for Extclk [C:fw]",
        ),
        i2c: Fact::c(
            [Wd2Pin::genio(23), Wd2Pin::genio(24)],
            "survey:wd2-6600: 5.53.0 campdd.pdd [C:fw] lets GenIO 23 go and waits for its high before each bit \
             (0x503DFC74), and puts and reads the bit on 24 (0x503DFD30, 0x503DFD04), as on the 7610",
        ),
        enable: Fact::d(
            Wd2Pin::gpio(10),
            "survey:wd2-6600: 5.53.0 campdd.pdd programs PDA line 10 [C:fw], Vctrl on schematic GPIO21, PDA lines start at 11",
        ),
    })],
    ev: Ev::c(ROHS),
};

/// NHL-10 schematic 4.0 sheet 3, N470. EN1 (A4) is GenIO 12, EN2 (A2) is GenIO 15 and LatchClk (C2) is grounded.
static N470: Part = Part {
    refdes: Fact::c("N470", PARTS),
    fit: Fitment::One(PartRef::MmcInterface(&ngfxe_parts::power::LP3928_4341761)),
    attach: &[Attach::Wd2(Wd2Point::MmcLp3928 {
        en1: Fact::c(Wd2Pin::genio(12), "doc:nhl10/Schematics_4.0 p. 3 (N470 A4)"),
        en2: Fact::c(Wd2Pin::genio(15), "doc:nhl10/Schematics_4.0 p. 3 (N470 A2)"),
    })],
    ev: Ev::c(ROHS),
};

static N430: Part = Part {
    refdes: Fact::c("N430", PARTS),
    fit: Fitment::One(PartRef::Bluetooth(&wireless::LRB5_0700101)),
    attach: &[
        Attach::Wd2(Wd2Point::Pins {
            carries: PinUse::Bluetooth,
            pins: Fact::Unknown(
                "doc:nhl10/Schematics_4.0 p. 3 gives GenIO 19 and 20 for the USART, 21 and 22 for LPRFSync and \
                 LPRFInt. There is no PCM connection in this arrangement",
            ),
        }),
        Attach::Wd2(Wd2Point::CbusBluetooth {
            device: Fact::d(
                5,
                "doc:nhl10/Schematics_4.0 p. 3 (N430 pins 36, 35, 34 on CBUS), baseband troubleshooting pp. 11–12 \
                 (UEMK, ZOCUS and Bluetooth). 5.53.0's btldd.ldd reads and writes device 5",
            ),
            interrupt: Fact::c(
                Wd2Pin::genio(22),
                "doc:nhl10/Schematics_4.0 p. 3 (LPRFInt); 5.53.0's btldd.ldd serves it on GenIO line 4, routed to 22",
            ),
        }),
    ],
    ev: Ev::c(ROHS),
};

static V370: Part = Part {
    refdes: Fact::c("V370", PARTS),
    fit: Fitment::One(PartRef::Ir(&ir::TFDU5102)),
    attach: &[Attach::Wd2(Wd2Point::Pins {
        carries: PinUse::Ir,
        pins: Fact::d(
            &[Wd2Pin::gpio(0), Wd2Pin::gpio(1), Wd2Pin::gpio(18)],
            "doc:nhl10/Schematics_4.0 pp. 2–3 (IrRx, IrTx via UEMK and IrSD on GPIO29, PDA line 18)",
        ),
    })],
    ev: Ev::c("doc:nhl10/Iss4/07-nhl10-sysmod p. 13 and parts list (V370, 4860101)"),
};

/// The loudspeaker's amplifier. 5.53.0 has its pin high while a sound goes to the loudspeaker and low while one goes to
/// the headset, both on the power chip's HF \[C:run\].
static N330: Part = Part {
    refdes: Fact::c("N330", PARTS),
    fit: Fitment::One(PartRef::Amplifier(&audio::LM4890_HF)),
    attach: &[Attach::Wd2(Wd2Point::Pins {
        carries: PinUse::Amplifier,
        pins: Fact::c(
            &[Wd2Pin::genio(8)],
            "doc:nhl10/Schematics_4.0 p. 2 (its shutdown over J330 to GenIO 8)",
        ),
    })],
    ev: Ev::c("doc:nhl10/Iss4/07-nhl10-sysmod p. 7 and pp. 14–16 (the integrated handsfree's amplifier)"),
};

/// D100. The RoHS change introduces v3.2E (4377007). The later flash bulletin keeps the die \[C:fw\].
pub static NODE: Node = Node {
    id: "wd2",
    silicon: &wd2::UPP_WD2_V3_2E,
    companions: &[power::D190],
    parts: &[
        &D314, &D316, &D315, &D317, &D312, &N601, &N380, &I005, &I015, &N430, &V370, &N470, &N330,
    ],
    links: &power::NETS,
    lights: &power::LIGHTS,
};

/// The full-size MMC socket X472 behind N470. Its removable card is supplied separately.
pub static MMC: MediaSlot = MediaSlot {
    name: "mmc",
    node: &NODE,
    kind: MediaKind::Card {
        at: Attach::Wd2(Wd2Point::Mmc),
    },
    source: MediaSource::Handset,
    ev: Ev::c("doc:nhl10/Schematics_4.0 (full-size MMC via LP3928, EN1 and EN2 on GenIO 12 and 15)"),
};

static REFERENCE: Clock = Clock {
    id: "reference",
    role: ClockRole::Reference,
    hz: Fact::c(26_000_000, "doc:nhl10/Iss4/07-nhl10-sysmod (26 MHz reference)"),
    source: ClockSource::Crystal,
};

static MCU: Clock = Clock {
    id: "mcu",
    role: ClockRole::Mcu,
    hz: Fact::d(
        104_000_000,
        "survey:wd2-6600: 5.53.0 boot writes MCUPLL 0x6210 or 0x2210 by die revision [C:fw]. Both give 26 MHz × 4",
    ),
    source: ClockSource::Derived(&REFERENCE),
};

static CLOCKS: ClockGraph = ClockGraph {
    master_hz: Fact::d(
        2_340_000_000,
        "design:architecture WD2 master clock, 45/2 ticks per MCU cycle and 90 per system timer count",
    ),
    clocks: &[&REFERENCE, &MCU],
};

/// NH4_055 with four AMD dies. The hardware id is a revision code, independent of the firmware version.
pub static NHL10_8414: Board = Board {
    id: "nhl10-8414",
    title: "Nokia 6600 (NHL-10), HWID 8414",
    hwid: Fact::c(HwidRange::one("8414"), AMD),
    nodes: &[&NODE],
    links: &[],
    clocks: &CLOCKS,
    bands: Fact::c(
        &[Band::Egsm900, Band::Dcs1800, Band::Pcs1900],
        "doc:nhl10/Iss4/01-nhl10-gen (three GSM bands)",
    ),
    step_node: &NODE,
    ui_node: &NODE,
    keys: &keypad::KEYPAD,
    battery: Some(&ngfxe_parts::power::BL5C),
    // the UPP boards' stand-in: an idle phone camped on a cell
    draw_ma: Fact::s(
        15,
        "survey:boards (an idle phone camped on a cell; nothing measures it)",
    ),
    legality: &[],
    bulletins: &[Ev::c(ROHS), Ev::c(AMD)],
    connectors: &connectors::CONNECTORS,
    poses: &[],
};

const GENERAL: &str = "doc:nhl10/Iss4/01-nhl10-gen pp. 6–7 (MIDP 2.0, WAP 2.0 xHTML browser and messaging)";

/// The original Series 60 Nokia 6600, in the WD2 family.
pub static PRODUCT: Product = Product {
    designator: "NHL-10",
    names: &["Nokia 6600"],
    label: Fact::c(
        "DCT-4",
        "the product catalog, its folder dct4/6600-nhl10, identity.label",
    ),
    parent: None,
    aliases: &[],
    boards: &[&NHL10_8414],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "NHL-10",
        }],
        boards: &[&NHL10_8414],
        package: Some(&build::PACKAGE),
        landmarks: None,
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::c("census:dct4 (NHL-10 core images), one Lead3 running the DSP program at flash 0xA000"),
    }],
    builds: &[&V5_53_0],
    variants: &[&EURO_A, &INDIA],
    reference_variant: Some(&EURO_A),
    default_skin: Some("nhl-10/champagne"),
    radio: Fact::c(
        &[RadioSystem::Gsm, RadioSystem::Gprs],
        "doc:nhl10/Iss4/01-nhl10-gen (GPRS multislot class 6, class B)",
    ),
    abilities: Abilities {
        multimedia: Fact::c(true, GENERAL),
        java: Fact::c(true, GENERAL),
        browser: Fact::c(true, GENERAL),
        html: Fact::c(true, GENERAL),
        pages_end_browser: Fact::c(
            true,
            "survey:wd2-6600: 5.53.0 in coding scheme CS-4: a page of 122 KB as its site sends it, which it lays out for \
             some two minutes, ended its browser 80 s after the last key, 20 s after the screen saver came: in 11 of 11 \
             loads on three timeslots and in one on one; with a key every 25 s it stayed, and with the screen saver on \
             before the page was whole; pages of 20 and 40 KB ended it in none of 20; converted, that of 122 KB in none \
             of 10 [C:run]",
        ),
        pages_slow: Fact::Unknown("not measured"),
        cache_menu: Fact::c(
            None,
            "survey:runs: a small WML page opened, the phone switched off and on, the same address opened again: its \
             browser asks the network for it again [C:run]",
        ),
        long_start_s: Fact::Unknown("no start of a minute was seen"),
        files: Fact::c(true, "doc:nhl10/Repair_Hints_3.0 p. 9 (C: drive on flash)"),
        lists: Fact::Unknown("its lists are read from its files, none was asked for over a cable"),
        contacts_in: Fact::Unknown("its lists are read from its files, none was asked for over a cable"),
        card_menu: Fact::c(
            "Menu › Tools › File mngr., then press right to reach the memory card",
            "survey:wd2-6600: 5.53.0's menus walked with a card of files in its slot [C:run]",
        ),
        card_apps_numbered: Fact::c(
            true,
            "survey:wd2-6600: 5.53.0 with four apps put on its card and opened there: 15 of 32 stood in its menu under a \
             number, each by its name after one restart; over Bluetooth 120 of 120 by their names at once [C:run]",
        ),
        broadcast_menu: Fact::c(
            "Messaging › Options › Cell broadcast",
            "survey:runs: V 5.53.0's factory die: Menu, Messaging, Options, Cell broadcast lists the topics; its \
             Options have Subscribe, Topic and Settings, where Reception is off at first [C:run]",
        ),
        broadcast_topic_first: Fact::c(
            true,
            "survey:runs: V 5.53.0's factory die never shows one sent before its topic was on [C:run]",
        ),
        mail: Fact::c(
            NetProgram::Sent,
            "survey:wd2-6600: 5.53.0's message application has mailboxes by POP3 and IMAP4 and sends by SMTP; \
             WPEMailAdapter.dll makes a mailbox of client provisioning's applications 25 and 110 or 143 [C:fw]; with \
             the mailbox the operator's settings made 5.53.0 fetched an e-mail and its picture, answered it, and \
             sent the picture on octet for octet the same [C:run]",
        ),
        stream: Fact::c(
            NetProgram::Chosen("RealOne › Options › Settings › Connection › Network"),
            "survey:wd2-6600: 5.53.0's RealOne Player plays the operator's stream from a link on a page once its \
             access point is chosen, None at first [C:run]; its ROM has no provisioning adapter for a player (the \
             access point's, the browser's and e-mail's alone) [C:fw]",
        ),
        special_texts: Fact::c(
            &["card", "entry", "tone", "picture", "bookmark"],
            "survey:runs: V 5.53.0's factory die: each sent, opened, saved and found again in Contacts, Calendar, \
             Gallery and Bookmarks; a group's logo is refused (Message format not supported); an operator's logo is \
             saved but never shown on the network 001 01, as the idle screen looks for its file without the country \
             code's leading zeros [C:run]",
        ),
        port_wait_s: Fact::c(
            0,
            "survey:runs: the notice of a multimedia message, a business card and a service message, each sent while \
             it was off, are fetched or in the Inbox after the power key [C:run]",
        ),
        first_settings_s: Fact::Unknown("no first start of a new one was seen to need longer than its later starts"),
        download_slots: Fact::c(
            3,
            "survey:wd2-6600: 5.53.0, multislot class 6, in coding scheme CS-4: 122 KB come whole in 19.6 s on three \
             timeslots and in 59.5 s on one, the operator's home page as fast [C:run]",
        ),
        sync: Fact::c(
            NetProgram::Sent,
            "survey:wd2-6600: 5.53.0's program Sync speaks SyncML 1.1 over HTTP; wpds.dll makes a profile of client \
             provisioning's application w5 [C:fw]; with the profile the operator's settings made 5.53.0 exchanged \
             contacts, meetings and to-dos both ways, new, changed and deleted ones [C:run]",
        ),
        flash_texts: Fact::c(
            true,
            "survey:runs: a text of class 0 opens on the screen with its sender and its words as it comes, with no \
             key pressed; after Exit it isn't in the Inbox, and Options has Save [C:run]",
        ),
        upload_menu: Fact::c(
            "Gallery › Images › Options › Image uploader",
            "survey:wd2-6600: 5.53.0 uploaded one picture and two marked ones to a server of the emulated network, whose \
             http:// address was typed into the program's settings [C:run]",
        ),
    },
    legality: &[],
};
