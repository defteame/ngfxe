// SPDX-License-Identifier: MPL-2.0

//! X381 carries the charger and four-wire headset. The service buses are on test pads.

use ngfxe_desc::companion::uem::UemPin;
use ngfxe_desc::{
    Accessory, AccessoryKind, CompanionPin, Connector, ConnectorKind, ConnectorPoint, Ev, KeyFunction, PointAt,
};

const X381: Ev = Ev::c("doc:nhl10/Schematics_4.0 p. 2 (X381), doc:nhl10/Iss4/07-nhl10-sysmod pp. 7, 15–16");
const HOLDER: Ev = Ev::d("doc:nhl10/Iss4/07-nhl10-sysmod (SIM interface via D190, detection as on other UEMK boards)");

const fn input(line: &'static str, pin: UemPin, ev: Ev) -> ConnectorPoint {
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

const fn accessory(id: &'static str, title: &'static str, function: KeyFunction, ev: Ev) -> Accessory {
    Accessory {
        id,
        title,
        kind: AccessoryKind::Pin(function),
        drawn_lights: &[],
        ev,
    }
}

static CHARGER: Accessory = accessory("charger", "Charger", KeyFunction::Charger, X381);
static HEADSET: Accessory = accessory("headset", "Headset", KeyFunction::Headset, X381);
static SIM: Accessory = accessory("sim-card", "SIM card", KeyFunction::SimOut, HOLDER);

pub(super) static CONNECTORS: [Connector; 3] = [
    Connector {
        id: "charger-jack",
        kind: ConnectorKind::DcJack,
        points: &[input("VCHAR", UemPin::Vchar, X381)],
        options: &[&CHARGER],
        default: None,
        ev: X381,
    },
    Connector {
        id: "headset-jack",
        kind: ConnectorKind::HeadsetJack,
        points: &[
            input("HEADINT", UemPin::HeadInt, X381),
            input("XMIC", UemPin::HookInt, X381),
        ],
        options: &[&HEADSET],
        default: None,
        ev: X381,
    },
    Connector {
        id: "sim",
        kind: ConnectorKind::SimHolder,
        points: &[input("SIMCardDet", UemPin::SimCardDet, HOLDER)],
        options: &[&SIM],
        default: Some(&SIM),
        ev: HOLDER,
    },
];
