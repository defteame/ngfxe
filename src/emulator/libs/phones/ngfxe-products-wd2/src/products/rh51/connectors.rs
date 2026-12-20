// SPDX-License-Identifier: MPL-2.0

//! The 7610's connectors ([`CONNECTORS_RH51`]): the charging jack, the Pop-Port and the SIM holder, each with its lines
//! on the board's node and what it takes. The ids are the ones every phone's connectors and accessories have
//! (`charger-jack`, `pop-port`, `sim`; `charger`, `headset`, `sim-card`), so a script, a replay log and the apps name
//! them alike.
//!
//! The three accessories are each one input of the UEME, held by the plug key of that function ([`super::keypad`]).
//!
//! Not offered: accessories that identify themselves, which this phone cannot talk to (its Pop-Port is the reduced
//! one, with no ACI module behind its accessory line), and the camera's flash, which shares the headset's button line.
//! Not written: the Pop-Port's USB lines, which end in the USB device controller, a part with no model. FBUS is on the
//! board's test pads, not on this Pop-Port.

use ngfxe_desc::companion::uem::UemPin;
use ngfxe_desc::{
    Accessory, AccessoryKind, CompanionPin, Connector, ConnectorKind, ConnectorPoint, Ev, KeyFunction, PointAt,
};

/// A line to a pin of the node's UEME, its first companion.
const fn ueme(line: &'static str, pin: UemPin, ev: Ev) -> ConnectorPoint {
    ConnectorPoint {
        line,
        node: "wd2",
        at: PointAt::Companion {
            index: 0,
            pin: CompanionPin::Uem(pin),
        },
        ev,
    }
}

/// A charger: the voltage on the UEME's VCHARIN.
static CHARGER: Accessory = Accessory {
    id: "charger",
    title: "Charger",
    kind: AccessoryKind::Pin(KeyFunction::Charger),
    drawn_lights: &[],
    ev: Ev::c("doc:rh51/Iss3/07-rh51-sysmod p. 12 (two-wire chargers, the ACP-12 and the car's LCH-12)"),
};

/// The headset the phone takes, one that does not identify itself: it pulls the accessory line to about 0 V, and its
/// button moves HookInt.
static HEADSET: Accessory = Accessory {
    id: "headset",
    title: "Headset",
    kind: AccessoryKind::Pin(KeyFunction::Headset),
    drawn_lights: &[],
    ev: Ev::c(
        "doc:rh51/Iss3/07-rh51-sysmod p. 6 (monaural headsets on the Pop-Port, which cannot communicate with an ACI \
         accessory); survey:boards (an accessory that does not identify itself pulls the line to about 0 V)",
    ),
};

/// The SIM card in its holder: the `simout` key released.
static SIM_CARD: Accessory = Accessory {
    id: "sim-card",
    title: "SIM card",
    kind: AccessoryKind::Pin(KeyFunction::SimOut),
    drawn_lights: &[],
    ev: Ev::c("doc:rh51/Iss3/07-rh51-sysmod p. 14 (the SIM interface through the UEME)"),
};

/// The charger's line, from the jack and from the Pop-Port's first pin.
const CHARGE: &str = "doc:rh51/Schematics 5.0 sheets A-3 and A-4 (the jack X133's pin 1 and the Pop-Port X132's pin 1, \
                      joined, through F130 and L130 to the UEME's VCHARIN)";

/// The connectors, in a frontend's order.
pub static CONNECTORS_RH51: [Connector; 3] = [
    Connector {
        id: "charger-jack",
        kind: ConnectorKind::DcJack,
        points: &[ueme("VCHAR", UemPin::Vchar, Ev::c(CHARGE))],
        options: &[&CHARGER],
        default: None,
        ev: Ev::c("doc:rh51/Iss3/02-rh51-partslist p. 6 (I014 'DC-JACK', 5400243)"),
    },
    Connector {
        id: "pop-port",
        kind: ConnectorKind::PopPort,
        points: &[
            ueme("CHARGE", UemPin::Vchar, Ev::c(CHARGE)),
            ueme(
                "ACI",
                UemPin::HeadInt,
                Ev::c(
                    "doc:rh51/Schematics 5.0 sheets A-3 and A-4 (X132's pin 3, HEADINT, pulled up to VFLASH1 by R134, \
                     through L131 to the UEME's HEADINT)",
                ),
            ),
            ueme(
                "XMIC",
                UemPin::HookInt,
                Ev::c(
                    "doc:rh51/Schematics 5.0 sheets A-3 and A-4 (the headset microphone's bias, measured through R635, \
                     on HOOK=INT to the UEME's HOOKINT)",
                ),
            ),
            ueme(
                "VOUT",
                UemPin::Vout,
                Ev::c(concat!(
                    "doc:rh51/Schematics 5.0 sheets A-3 and A-4 (X132's pin 4, VOUT, the UEME's VAUX2 through L133, ",
                    "2.8 V with an accessory in) [C]; ",
                    builds!(
                        "(the accessory server sets bit 7 of the second device's register 0x19 at 0x5299F274, its own ",
                        "text for it 'VOut powerup') [C:fw]"
                    )
                )),
            ),
        ],
        options: &[&HEADSET],
        default: None,
        ev: Ev::c(
            "doc:rh51/Iss3/02-rh51-partslist p. 27 (X132 'SM SYSTEM CONNECTOR 14POL', 5460061); doc:rh51/Schematics 5.0 \
             sheet A-3 (its fourteen pins)",
        ),
    },
    Connector {
        id: "sim",
        kind: ConnectorKind::SimHolder,
        points: &[ueme(
            "SIMCardDet",
            UemPin::SimCardDet,
            Ev::d(concat!(
                "doc:rh51/Schematics 5.0 sheet A-4 (the holder X310 has no switch, and nothing on its side joins the ",
                "UEME's SIMCARDDET) [C]; ",
                builds!(
                    "(the SIM driver's interrupt routine at 0x5290EE88 reads UEMStatusR: with bit 2 set it goes on ",
                    "in the state it started in, with it clear it masks the card's three interrupts and stops) ",
                    "[C:fw]; "
                ),
                "so the bit stands for a card in the phone, as on the UEM family's boards, where it follows the ",
                "battery's BSI line (survey:boards)"
            )),
        )],
        options: &[&SIM_CARD],
        default: Some(&SIM_CARD),
        ev: Ev::c("doc:rh51/Iss3/02-rh51-partslist p. 27 (X310 'CONN SIM 2X3POL', 5469283)"),
    },
];

#[cfg(test)]
mod tests {
    use super::CONNECTORS_RH51;
    use crate::products::rh51::keypad::KEYPAD_RH51;

    /// Each accessory is held by a plug key of the board, and each plug key holds one accessory.
    #[test]
    fn every_plug_has_its_key() {
        let mut held = 0;
        for a in CONNECTORS_RH51.iter().flat_map(|c| c.options) {
            let f = a.kind.function().expect("a pin accessory");
            let (_, k) = KEYPAD_RH51.with(f).expect("a key holds the function");
            assert!(k.is_plug(), "{}", k.name);
            held += 1;
        }
        assert_eq!(held, KEYPAD_RH51.keys.iter().filter(|k| k.is_plug()).count());
    }
}
