// SPDX-License-Identifier: MPL-2.0

//! The 6230's connectors ([`CONNECTORS_RH12`]): the DC charging jack, the Pop-Port and the SIM holder, each with its
//! lines on the board's node and the accessories it takes. The ids are the ones every phone's connectors and
//! accessories have (`charger-jack`, `pop-port`, `sim`; `charger`, `headset`, `sim-card`), so a script, a replay log
//! and the apps name them alike.
//!
//! The three accessories are each one input of the power chip, held by the plug key of that function
//! ([`super::keypad`]). The accessories that identify themselves on the accessory line are not offered: the node does
//! not answer on that line yet. Nor is a line of the Pop-Port's USB and FBUS pair written here: both run through the
//! USB transceiver, which no model has.

use ngfxe_desc::companion::uem::UemPin;
use ngfxe_desc::{
    Accessory, AccessoryKind, CompanionPin, Connector, ConnectorKind, ConnectorPoint, Ev, KeyFunction, PointAt,
};

/// A line to a pin of the node's UEME, its first companion.
const fn ueme(line: &'static str, pin: UemPin, ev: Ev) -> ConnectorPoint {
    ConnectorPoint {
        line,
        node: "tiku",
        at: PointAt::Companion {
            index: 0,
            pin: CompanionPin::Uem(pin),
        },
        ev,
    }
}

/// A charger on the DC jack: the UEME's VCHAR.
static CHARGER: Accessory = Accessory {
    id: "charger",
    title: "Charger",
    kind: AccessoryKind::Pin(KeyFunction::Charger),
    drawn_lights: &[],
    ev: Ev::c("doc:rh12/SM p.9 (the chargers the phone takes: ACP-7, -8, -9, -12 and others, two-wire charging)"),
};

/// A basic headset on the Pop-Port (one that does not identify itself): it pulls the accessory line to about 0 V, its
/// button is the hook, and its wire is the FM radio's antenna.
static HEADSET: Accessory = Accessory {
    id: "headset",
    title: "Headset",
    kind: AccessoryKind::Pin(KeyFunction::Headset),
    drawn_lights: &[],
    ev: Ev::c(
        "doc:rh12/SM pp.28-29 (an accessory's insertion seen by HeadInt) and p.21 (the headset's wires the FM \
         antenna); survey:boards (an accessory that does not identify itself pulls the line to about 0 V)",
    ),
};

/// The SIM card in its holder: the `simout` key released.
static SIM_CARD: Accessory = Accessory {
    id: "sim-card",
    title: "SIM card",
    kind: AccessoryKind::Pin(KeyFunction::SimOut),
    drawn_lights: &[],
    ev: Ev::c("doc:rh12/SM p.25 (the card seen by SIMCardDet)"),
};

/// The three boards' connectors, in a frontend's order.
pub static CONNECTORS_RH12: [Connector; 3] = [
    Connector {
        id: "charger-jack",
        kind: ConnectorKind::DcJack,
        points: &[ueme(
            "VCHAR",
            UemPin::Vchar,
            Ev::c("doc:rh12/SM pp.18-19 (the charger's voltage on the UEME's VCHAR input)"),
        )],
        options: &[&CHARGER],
        default: None,
        ev: Ev::c("doc:rh12/SM pp.18-19 (the charger's connection)"),
    },
    Connector {
        id: "pop-port",
        kind: ConnectorKind::PopPort,
        points: &[
            ueme(
                "ACI",
                UemPin::HeadInt,
                Ev::c("doc:rh12/SM pp.28-29, figure 14 (the accessory line on the UEME's HEADINT)"),
            ),
            ueme(
                "XMIC",
                UemPin::HookInt,
                Ev::d(
                    "survey:firmware: 05.50's accessory server reads the headset's button on A/D channel 13 (0xB1048), \
                     the UEM family's HookInt",
                ),
            ),
        ],
        options: &[&HEADSET],
        default: None,
        ev: Ev::c("doc:rh12/SM pp.28-30 (the Pop-Port: the accessory line, Vout, FBUS and USB)"),
    },
    Connector {
        id: "sim",
        kind: ConnectorKind::SimHolder,
        points: &[ueme(
            "SIMCardDet",
            UemPin::SimCardDet,
            Ev::c("doc:rh12/SM p.25 (SIMCardDet, derived from the battery's BSI line)"),
        )],
        options: &[&SIM_CARD],
        default: Some(&SIM_CARD),
        ev: Ev::c("doc:rh12/SM p.25 (the SIM's interface through the UEME)"),
    },
];

#[cfg(test)]
mod tests {
    use super::CONNECTORS_RH12;
    use crate::products::rh12::keypad::KEYPAD_RH12;

    /// Each accessory is carried by a plug key of the board, and every plug key by one accessory.
    #[test]
    fn every_plug_has_its_key() {
        let mut carried = 0;
        for a in CONNECTORS_RH12.iter().flat_map(|c| c.options) {
            let f = a.kind.function().expect("a pin accessory");
            let (_, k) = KEYPAD_RH12.with(f).expect("a key holds the function");
            assert!(k.is_plug(), "{}", k.name);
            carried += 1;
        }
        assert_eq!(carried, KEYPAD_RH12.keys.iter().filter(|k| k.is_plug()).count());
    }
}
