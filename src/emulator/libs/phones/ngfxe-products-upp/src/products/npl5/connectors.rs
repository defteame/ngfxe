// SPDX-License-Identifier: MPL-2.0

//! The 5140's connectors ([`CONNECTORS_NPL5`]): the UEMEK boards' three ([`crate::shared::connectors`]) and its cover's
//! contacts.

use ngfxe_desc::{Connector, ConnectorKind, Ev};

use crate::shared::accessories as accessory;
use crate::shared::connectors::{CHARGER_JACK, POP_PORT_UEMEK, SIM, genio};

/// The 5140's cover lines.
const COVER_LINES: &str = "survey:dossiers (SDA on GenIO 22, SCL on GenIO 2, the interrupt on GenIO 25, VOUT \
                           switched by GenIO 18: the service manual's FCI section [C:fw])";

/// The 5140's functional-cover contacts: the 3220's four lines on the same GenIOs, five pads on the UI board for an
/// active bottom cover, behind an FCI interface chip. The GPS shell fits here when the phone is made
/// (`--fit cover=gps-shell`); none by default.
pub const COVER: Connector = Connector {
    id: "cover",
    kind: ConnectorKind::FunctionalCover,
    points: &[
        genio("SCL", 2, Ev::c(COVER_LINES)),
        genio("SDA", 22, Ev::c(COVER_LINES)),
        genio("INT", 25, Ev::c(COVER_LINES)),
        genio("VOUT", 18, Ev::c(COVER_LINES)),
    ],
    options: &[&accessory::GPS_SHELL],
    default: None,
    ev: Ev::c(
        "survey:dossiers (the service manual's FCI section, table 13 and figure 11: five contact pads, the FCI ASIP; \
         the 3220's bus code on the same four lines in 3.17)",
    ),
};

/// The 5140's: the jack, [`POP_PORT_UEMEK`], the SIM holder and [`COVER`].
pub static CONNECTORS_NPL5: [Connector; 4] = [CHARGER_JACK, POP_PORT_UEMEK, SIM, COVER];
