// SPDX-License-Identifier: MPL-2.0

//! The 3220's connectors ([`CONNECTORS_RH37`]): the UEMEK boards' three ([`crate::shared::connectors`]) and its cover's
//! contacts.

use ngfxe_desc::{Connector, ConnectorKind, Ev};

use crate::shared::accessories as accessory;
use crate::shared::connectors::{CHARGER_JACK, POP_PORT_UEMEK, SIM, genio};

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

/// The 3220's: the jack, [`POP_PORT_UEMEK`], the SIM holder and [`COVER`].
pub static CONNECTORS_RH37: [Connector; 4] = [CHARGER_JACK, POP_PORT_UEMEK, SIM, COVER];
