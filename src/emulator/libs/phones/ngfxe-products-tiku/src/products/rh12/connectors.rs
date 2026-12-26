// SPDX-License-Identifier: MPL-2.0

//! The 6230's connectors ([`CONNECTORS_RH12`]): the DC charging jack, the Pop-Port and the SIM holder, each with its
//! lines on the board's node and the accessories it takes. The ids are the ones every phone's connectors and
//! accessories have (`charger-jack`, `pop-port`, `sim`; `charger`, `headset`, `sim-card`, `usb-cable`), so a script, a
//! replay log and the apps name them alike.
//!
//! The three pin accessories are each one input of the power chip, the USB cable the supply and data lines of the USB
//! transceiver, each held by the plug key of its function ([`super::keypad`]). The cable does not charge this phone: its
//! voltage goes to the transceiver and nowhere else, and the pin a charger feeds is another. Five more name themselves
//! on the accessory line ([`super::accessories`]). FBUS has the same two pins as USB's data; its own port stands beside
//! the cable's.

use ngfxe_desc::companion::uem::UemPin;
use ngfxe_desc::{
    Accessory, AccessoryKind, CompanionPin, Connector, ConnectorKind, ConnectorPoint, Ev, KeyFunction, PointAt,
};

use super::accessories::{CAR_KIT, HANDSFREE, IDENTIFIED_HEADSET, LOOPSET, MUSIC_STAND};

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

/// Where the Pop-Port's USB lines go.
const USB: Ev = Ev::c(
    "doc:rh12/schematics, sheet A-29 (X102's pin 5, Vbus, through L105 and R106, 33 Ohm, to the supply of the USB \
     transceiver N100, with R104, 220 kOhm, to ground, and to nothing else; its pins 6 and 7, D+ and D-, through R107 \
     to N100); doc:rh12/SM p.30 (the die's W2FC block and the transceiver, full speed)",
);

/// A line to the die's USB block, through the transceiver.
const fn usb(line: &'static str) -> ConnectorPoint {
    ConnectorPoint {
        line,
        node: "tiku",
        at: PointAt::Usb,
        ev: USB,
    }
}

/// A USB cable to a PC: its voltage and its two data lines. It is a plain one, which does not identify itself on the
/// accessory line.
static USB_CABLE: Accessory = Accessory {
    id: "usb-cable",
    title: "USB cable",
    kind: AccessoryKind::Pin(KeyFunction::UsbCable),
    drawn_lights: &[],
    ev: USB,
};

/// The SIM card in its holder: the `simout` key released. Its phone book has 100 names, the smallest usual size with
/// which 05.50's voice tags work. The phone says once, when it has read the card's names, that the contacts are ready,
/// and the voice part, started some 8 s after power-on, misses it on a card read by then: every cold start with 65 names
/// or fewer leaves "Contacts not ready" for good, every one with 70 or more does not. 100 leave 1.5 s to spare. The time
/// a real card takes over a command is not modelled; ten names fail with 10 ms for each command as well.
static SIM_CARD: Accessory = Accessory {
    id: "sim-card",
    title: "SIM card",
    kind: AccessoryKind::SimCard { names: 100 },
    drawn_lights: &[],
    ev: Ev::c(
        "doc:rh12/SM p.25 (the card seen by SIMCardDet); its 100 names [C:run: 05.50 from power-on with 10 to 250]",
    ),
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
            ueme(
                "VOUT",
                UemPin::Vout,
                Ev::c(
                    "doc:rh12/SM pp.28-30 (Vout, the accessory's supply); survey:firmware: the power chip's second \
                     device's register 0x19 bit 7, set right after 05.50's six reads of the accessory line and \
                     cleared when the accessory is given up, no GenIO moving [C:run]",
                ),
            ),
            usb("VBUS"),
            usb("D+"),
            usb("D-"),
        ],
        options: &[
            &HEADSET,
            &IDENTIFIED_HEADSET,
            &LOOPSET,
            &HANDSFREE,
            &CAR_KIT,
            &MUSIC_STAND,
            &USB_CABLE,
        ],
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

    /// Each pin accessory is carried by a plug key of the board, and every plug key by one accessory.
    #[test]
    fn every_plug_has_its_key() {
        let mut carried = 0;
        for a in CONNECTORS_RH12
            .iter()
            .flat_map(|c| c.options)
            .filter(|a| !a.kind.is_model())
        {
            let f = a.kind.function().expect("a pin accessory");
            let (_, k) = KEYPAD_RH12.with(f).expect("a key holds the function");
            assert!(k.is_plug(), "{}", k.name);
            carried += 1;
        }
        assert_eq!(carried, KEYPAD_RH12.keys.iter().filter(|k| k.is_plug()).count());
    }
}
