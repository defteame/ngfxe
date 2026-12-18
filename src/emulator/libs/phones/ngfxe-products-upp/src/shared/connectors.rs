// SPDX-License-Identifier: MPL-2.0

//! The connectors of the family's boards: the Pop-Port, the DC charging jack and the SIM holder, each with the lines
//! behind it on the board's `upp` node and the accessories it takes ([`super::accessories`]). The ids are final:
//! `pop-port`, `charger-jack`, `sim`.
//!
//! The RH-20's and the RM-37's system module chapters give the same DC connector (pin 1 VCHAR, pin 2 CHGND) and the
//! same 14-pin Pop-Port (`survey:content`: the same connector on all six), and both boards take the ACP-12 charger.
//! The 7250i's three boards take [`CONNECTORS`] too \[D\]: their folder's `parts.connector` cell names the Pop-Port,
//! and RM-37's manual, which serves the 7250 line, gives the same DC connector and Pop-Port. The 3220 and the 5140, on
//! the UEMEK, take [`POP_PORT_UEMEK`] with the jack and the holder, and each adds its cover's contacts on the same four
//! GenIO lines. A new board takes [`CONNECTORS`] where its `parts.connector` cell, or a manual that serves it, names a
//! Pop-Port and a charging plug, else [`POP_PORT`] and [`SIM`] alone.
//!
//! They are in a frontend's order: the charger, the headset, the SIM card.

use super::accessories as accessory;
use ngfxe_desc::companion::uem::UemPin;
use ngfxe_desc::{CompanionPin, Connector, ConnectorKind, ConnectorPoint, Ev, PointAt};

/// The node the lines reach: each board's UPP node.
const UPP: &str = "upp";

/// A line to a pin of the node's power chip, its first companion.
const fn uem(line: &'static str, pin: UemPin, ev: Ev) -> ConnectorPoint {
    ConnectorPoint {
        line,
        node: UPP,
        at: PointAt::Companion {
            index: 0,
            pin: CompanionPin::Uem(pin),
        },
        ev,
    }
}

/// The DC charging jack: pin 1, VCHAR, the power chip's charger input.
pub const CHARGER_JACK: Connector = Connector {
    id: "charger-jack",
    kind: ConnectorKind::DcJack,
    points: &[uem(
        "VCHAR",
        UemPin::Vchar,
        Ev::c(
            "survey:dossiers (the parts table's connectors row: the Pop-Port and a DC jack on both); the system module \
             chapters, RH-20 p.19 and RM-37 p.25: the DC connector, pin 1 VCHAR, pin 2 CHGND",
        ),
    )],
    options: &[&accessory::CHARGER],
    default: None,
    ev: Ev::c(
        "survey:content (each guide charges with the ACP-12, a DC plug); the catalog's `parts.connector` cell of \
         RH-20 (the Pop-Port and a charging plug socket); RM-37's system module chapter p.25 (the DC connector)",
    ),
};

/// The Pop-Port's options: a basic headset, plugged in while the phone runs, and the five identified accessories,
/// fitted when the phone is made.
const POP_PORT_OPTIONS: &[&ngfxe_desc::Accessory] = &[
    &accessory::HEADSET,
    &accessory::IDENTIFIED_HEADSET,
    &accessory::LOOPSET,
    &accessory::HANDSFREE,
    &accessory::CAR_KIT,
    &accessory::MUSIC_STAND,
];

/// The accessory supply's switch on the UEM boards: GenIO 0.
const VOUT_GENIO0: &str = "survey:content (the accessory supply, Vout on pin 4, from a regulator the main chip enables \
                           with GenIO 0: RH-20's troubleshooting chapter p.48); survey:content: GenIO 0 set after the \
                           accessory line's six reads and cleared when the accessory is given up, on 04.08, 06.34, \
                           RM-37 03.10 and 04.40 and NHL-4JX 5.41 [C:run]";

/// The Pop-Port: charging pads on VCHAR, the accessory line (ACI) on HEADINT, the accessory supply (VOUT) switched by
/// GenIO 0, the external microphone's lines on HookInt, and FBUS on the node's `fbus` host port.
pub const POP_PORT: Connector = Connector {
    id: "pop-port",
    kind: ConnectorKind::PopPort,
    points: &[
        uem(
            "CHARGE",
            UemPin::Vchar,
            Ev::d(
                "survey:content (pin 1 charge in, pin 2 its ground); the system module chapter's Pop-Port functions: \
                 pads for two-wire charging in cradles — the board's one charger input, VCHAR",
            ),
        ),
        uem(
            "ACI",
            UemPin::HeadInt,
            Ev::c(
                "survey:content (the accessory line, pin 3, is the power chip's HEADINT input on these boards; RH-20's \
                 system module chapter p.33, p.37)",
            ),
        ),
        uem(
            "XMIC",
            UemPin::HookInt,
            Ev::c(
                "survey:content (the headset's button sets HookInt); RH-20's system module chapter p.32: the \
                 external microphone's lines, pins 9-10, shorted by the button, move HookInt",
            ),
        ),
        ConnectorPoint {
            line: "FBUS",
            node: UPP,
            at: PointAt::Port { name: "fbus" },
            ev: Ev::c(
                "survey:content (pins 6-7, FBUS receive and transmit at 115 kbit/s); the node's `fbus` host port, \
                 where `--fbus-tcp` plugs in (survey:content)",
            ),
        },
        ConnectorPoint {
            line: "VOUT",
            node: UPP,
            at: PointAt::Pin { pin: 0 },
            ev: Ev::c(VOUT_GENIO0),
        },
    ],
    options: POP_PORT_OPTIONS,
    default: None,
    ev: Ev::c(
        "survey:content (the Pop-Port's 14 lines, the same connector on all six release phones; RH-20's system \
         module chapter p.20-21, RM-37's p.25-26)",
    ),
};

/// The Pop-Port of the UEMEK boards (RH-37, NPL-5, RM-30): [`POP_PORT`]'s lines, with the accessory supply switched by
/// the power chip's own output, [`UemPin::Vout`].
pub const POP_PORT_UEMEK: Connector = Connector {
    points: &[
        POP_PORT.points[0],
        POP_PORT.points[1],
        POP_PORT.points[2],
        POP_PORT.points[3],
        uem(
            "VOUT",
            UemPin::Vout,
            Ev::c(
                "survey:content (Vout, the accessory supply on pin 4); survey:content: the UEMEK's second device's register 0x19 bit 7, written right after the accessory \
                 line's six reads on RH-37 06.22 and NPL-5 3.17, no GenIO moving [C:run]",
            ),
        ),
    ],
    ..POP_PORT
};

/// The SIM holder: the card detect is the power chip's SIMCardDet (derived from the battery's BSI line). The SIM card
/// is in it when the phone is made (`--sim none` fits none).
pub const SIM: Connector = Connector {
    id: "sim",
    kind: ConnectorKind::SimHolder,
    points: &[uem(
        "SIMCardDet",
        UemPin::SimCardDet,
        Ev::c(
            "survey:content (the SIM: card detect); RH-20's system module chapter p.30: SIMCardDet, to the UEM, \
             derived from the BSI line",
        ),
    )],
    options: &[&accessory::SIM_CARD],
    default: Some(&accessory::SIM_CARD),
    ev: Ev::c("survey:content (the SIM in its holder; the session's `--sim`)"),
};

/// A line to a GenIO pin of the node's SoC.
const fn genio(line: &'static str, pin: u8, ev: Ev) -> ConnectorPoint {
    ConnectorPoint {
        line,
        node: UPP,
        at: PointAt::Pin { pin },
        ev,
    }
}

/// The traced lines of the cover's contacts.
const COVER_LINES: &str = "survey:dossiers (the five pads J2412 GND, J2413 INT, J2414 SCL, J2415 SDA, J2416 \
                           VOUT on the schematic's sheet A-6, the IP4501 between them and the UPP's GenIO pins); \
                           survey:content, measured on 06.22";

/// The 3220's functional-cover contacts, behind the IP4501 interface chip (the pull-ups are the phone's): a bus the
/// phone bit-bangs (SCL on GenIO 2, SDA on GenIO 22), the interrupt (FCINT on GenIO 25) and the cover's supply switch
/// (VOUT on GenIO 18). The Fun Shell fits here when the phone is made (`--fit cover=fun-shell`); none by default.
pub const COVER: Connector = Connector {
    id: "cover",
    kind: ConnectorKind::FunctionalCover,
    points: &[
        genio("SCL", 2, Ev::c(COVER_LINES)),
        genio("SDA", 22, Ev::c(COVER_LINES)),
        genio("INT", 25, Ev::c(COVER_LINES)),
        genio("VOUT", 18, Ev::c(COVER_LINES)),
    ],
    options: &[&accessory::FUN_SHELL],
    default: None,
    ev: Ev::c(
        "survey:dossiers (five contacts for a functional cover on the battery side, under the \
         C-cover; the CC-140D Fun Shell fits them); survey:content",
    ),
};

/// The 5140's functional-cover contacts: the 3220's four lines on the same GenIOs, five pads on the UI board for an
/// active bottom cover, behind an FCI interface chip. The GPS shell fits here when the phone is made
/// (`--fit cover=gps-shell`); none by default.
pub const COVER_5140: Connector = Connector {
    id: "cover",
    kind: ConnectorKind::FunctionalCover,
    points: &[
        genio("SCL", 2, Ev::c(COVER_LINES_5140)),
        genio("SDA", 22, Ev::c(COVER_LINES_5140)),
        genio("INT", 25, Ev::c(COVER_LINES_5140)),
        genio("VOUT", 18, Ev::c(COVER_LINES_5140)),
    ],
    options: &[&accessory::GPS_SHELL],
    default: None,
    ev: Ev::c(
        "survey:dossiers (the service manual's FCI section, table 13 and figure 11: five contact pads, the FCI ASIP; \
         the 3220's bus code on the same four lines in 3.17)",
    ),
};

/// The 5140's cover lines.
const COVER_LINES_5140: &str = "survey:dossiers (SDA on GenIO 22, SCL on GenIO 2, the interrupt on GenIO 25, VOUT \
                                switched by GenIO 18: the service manual's FCI section [C:fw])";

/// The family's boards' connectors: the DC jack, the Pop-Port, the SIM holder.
pub static CONNECTORS: [Connector; 3] = [CHARGER_JACK, POP_PORT, SIM];

/// An UEMEK board's without a cover (the 6020's): the jack, [`POP_PORT_UEMEK`] and the SIM holder.
pub static CONNECTORS_UEMEK: [Connector; 3] = [CHARGER_JACK, POP_PORT_UEMEK, SIM];

/// The 3220's: the jack, [`POP_PORT_UEMEK`], the SIM holder and [`COVER`].
pub static CONNECTORS_COVER: [Connector; 4] = [CHARGER_JACK, POP_PORT_UEMEK, SIM, COVER];

/// The 5140's: the jack, [`POP_PORT_UEMEK`], the SIM holder and [`COVER_5140`].
pub static CONNECTORS_5140: [Connector; 4] = [CHARGER_JACK, POP_PORT_UEMEK, SIM, COVER_5140];
