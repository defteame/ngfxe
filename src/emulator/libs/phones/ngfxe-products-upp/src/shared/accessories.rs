// SPDX-License-Identifier: MPL-2.0

//! The accessories a person attaches at a board's connector ([`super::connectors`]). Their ids are final: replay logs,
//! scenarios and the app name them (`ngfxe_desc::connector`). They live here, not in `ngfxe-parts`, because the product
//! catalog's `hardware.yaml`, which names every `ngfxe-parts` literal, has no kind for an accessory.
//!
//! - Three pin accessories (charger, basic headset, SIM card): the whole state is one input of the power chip, held by
//!   the board's plug key of that function.
//! - Two with a model ([`AccessoryKind::Model`], fitted when the phone is made): the 3220's Fun Shell and the 5140's
//!   GPS shell.
//! - Five identified accessories ([`AccessoryKind::Identified`]), fitted when the phone is made: each names itself on
//!   the Pop-Port's accessory line with a class, type and version that every release build's table holds
//!   (`super::accessory_ids`), and is named as the phone's menus name it (the idle screen's icon, *Settings ›
//!   Enhancement settings*) \[C:run\].
//!
//! The stereo headset and the TTY adapter (HDA-10) are not offered: no identity is known for either (the phone offers
//! "Text phone" beside Headset for the identities 1.1, 1.3 and 5.0; `docs/reference/known-limitations.md`).

use ngfxe_desc::light::LightKind;
use ngfxe_desc::{Accessory, AccessoryKind, DrawnLight, Ev, KeyFunction};

/// A charger on the DC jack (the ACP-12 sold with the release phones): drives the power chip's charger input, VCHAR
/// (the board's `charger` key).
pub static CHARGER: Accessory = Accessory {
    id: "charger",
    title: "Charger",
    kind: AccessoryKind::Pin(KeyFunction::Charger),
    drawn_lights: &[],
    ev: Ev::c("survey:content (the charger: VCHAR's level, a pin accessory)"),
};

/// A basic headset on the Pop-Port (HS-5, HDB-4; no identification on the accessory line): pulls the accessory line,
/// HEADINT, to about 0 V; its button is the hook (the board's `headset` key).
pub static HEADSET: Accessory = Accessory {
    id: "headset",
    title: "Headset",
    kind: AccessoryKind::Pin(KeyFunction::Headset),
    drawn_lights: &[],
    ev: Ev::c("survey:content (a non-ACI accessory pulls the line to about 0 V; the run's headset icon)"),
};

/// The SIM card in its holder, seen by the power chip's card detect: the board's `simout` key released (pressed, the
/// card is out).
pub static SIM_CARD: Accessory = Accessory {
    id: "sim-card",
    title: "SIM card",
    kind: AccessoryKind::Pin(KeyFunction::SimOut),
    drawn_lights: &[],
    ev: Ev::c("survey:content (the SIM: card detect, a pin accessory)"),
};

/// The 3220's clip-on functional cover, the Xpress-on Fun Shell (type CC-140D). Its model is the cover's presence on
/// the contacts' bus (`ngfxe_part_input::cover`: supply, interrupt, address), not its software, LEDs or motion sensor.
/// The LEDs are drawn lights ([`FUN_SHELL_LEDS`]).
pub static FUN_SHELL: Accessory = Accessory {
    id: "fun-shell",
    title: "Fun Shell",
    kind: AccessoryKind::Model,
    drawn_lights: &FUN_SHELL_LEDS,
    ev: Ev::c(
        "survey:dossiers (the Xpress-on Fun Shell, type CC-140D, at the five functional-cover contacts); \
         survey:content: its presence modelled, its software not",
    ),
};

/// The 5140's clip-on functional cover, the Xpress-on GPS shell (type CC-70D): a GPS receiver powered from the phone.
/// Its model is the cover's side of the link and its push (`ngfxe_part_input::cover`, as for the Fun Shell), not the
/// receiver's answers.
pub static GPS_SHELL: Accessory = Accessory {
    id: "gps-shell",
    title: "GPS shell",
    kind: AccessoryKind::Model,
    drawn_lights: &[],
    ev: Ev::c(
        "survey:dossiers (the 5140's functional cover interface: the 3220's four lines, an active bottom cover); the \
         user guide 9231546's declaration of conformity names the product CC70D [W]; survey:content",
    ),
};

/// The runs that named the identified accessories \[C:run\].
const IDENTIFIED: &str = "survey:content (a build's table of the identities it knows: class, type, version); survey:content: on the 6220's 06.34, an accessory giving this identity is identified \
                          and named so by the phone (its icon; Settings › Enhancement settings) [C:run]; every release \
                          build's table holds it [C:fw]";

/// A headset that identifies itself (class 1, type 1, version 1): headset icon; Headset (and Text phone) under
/// Enhancement settings.
pub static IDENTIFIED_HEADSET: Accessory = Accessory {
    id: "identified-headset",
    title: "Identified headset",
    kind: AccessoryKind::Identified {
        class: 1,
        ty: 1,
        version: 1,
    },
    drawn_lights: &[],
    ev: Ev::c(IDENTIFIED),
};

/// A loopset for a hearing aid (class 1, type 2, version 1): loopset icon, named Loopset. The phone names 1.2 so;
/// `survey:content` reads the loopset as 3.0 \[S\].
pub static LOOPSET: Accessory = Accessory {
    id: "loopset",
    title: "Loopset",
    kind: AccessoryKind::Identified {
        class: 1,
        ty: 2,
        version: 1,
    },
    drawn_lights: &[],
    ev: Ev::c(IDENTIFIED),
};

/// A handsfree (class 2, type 0, version 1): car icon, named Handsfree (Default profile, Automatic answer).
pub static HANDSFREE: Accessory = Accessory {
    id: "handsfree",
    title: "Handsfree",
    kind: AccessoryKind::Identified {
        class: 2,
        ty: 0,
        version: 1,
    },
    drawn_lights: &[],
    ev: Ev::c(IDENTIFIED),
};

/// A car kit (class 2, type 1, version 1): car icon, named Handsfree, with Ignition detector among its settings.
pub static CAR_KIT: Accessory = Accessory {
    id: "car-kit",
    title: "Car kit",
    kind: AccessoryKind::Identified {
        class: 2,
        ty: 1,
        version: 1,
    },
    drawn_lights: &[],
    ev: Ev::c(IDENTIFIED),
};

/// A music stand (class 2, type 2, version 1): speaker icon, named Music stand.
pub static MUSIC_STAND: Accessory = Accessory {
    id: "music-stand",
    title: "Music stand",
    kind: AccessoryKind::Identified {
        class: 2,
        ty: 2,
        version: 1,
    },
    drawn_lights: &[],
    ev: Ev::c(IDENTIFIED),
};

/// The Fun Shell's LED colour: orange, about 590 nm \[S\], as the nearest sRGB orange (no sRGB colour is that light).
const FUN_SHELL_RGB: [u8; 3] = [255, 140, 0];

/// One LED of the Fun Shell's strip (`fun-shell.led-N`, N counted from the top of the cover's back, phone upright).
const fn led(id: &'static str) -> DrawnLight {
    DrawnLight {
        id,
        kind: LightKind::Cover,
        group: "fun-shell",
        rgb: Some(FUN_SHELL_RGB),
        part: "fun-shell",
        ev: Ev::d(
            "survey:dossiers (twelve orange LEDs, 590 nm, a retailer's listing: their number and colour); the strip \
             down the cover's back, top to bottom, the skin rh-37 fun-shell-red's back view (its picture)",
        ),
    }
}

/// The Fun Shell's twelve LEDs, top to bottom. The machine never drives them (the cover's own processor does, and its
/// software is not modelled); the app draws them for its illustration of wave messaging, on a view that shows the
/// cover.
pub static FUN_SHELL_LEDS: [DrawnLight; 12] = [
    led("fun-shell.led-1"),
    led("fun-shell.led-2"),
    led("fun-shell.led-3"),
    led("fun-shell.led-4"),
    led("fun-shell.led-5"),
    led("fun-shell.led-6"),
    led("fun-shell.led-7"),
    led("fun-shell.led-8"),
    led("fun-shell.led-9"),
    led("fun-shell.led-10"),
    led("fun-shell.led-11"),
    led("fun-shell.led-12"),
];

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::vec::Vec;

    use ngfxe_desc::Accessory;

    use super::{
        CAR_KIT, CHARGER, FUN_SHELL, GPS_SHELL, HANDSFREE, HEADSET, IDENTIFIED_HEADSET, LOOPSET, MUSIC_STAND, SIM_CARD,
    };

    /// The five identified accessories.
    const IDENTIFIED: [&Accessory; 5] = [&IDENTIFIED_HEADSET, &LOOPSET, &HANDSFREE, &CAR_KIT, &MUSIC_STAND];

    /// Every accessory: three pin accessories, two shells, five identified.
    const ALL: [&Accessory; 10] = [
        &CHARGER,
        &HEADSET,
        &SIM_CARD,
        &FUN_SHELL,
        &GPS_SHELL,
        &IDENTIFIED_HEADSET,
        &LOOPSET,
        &HANDSFREE,
        &CAR_KIT,
        &MUSIC_STAND,
    ];

    /// The ids are kebab-case and unique; each pin accessory has its own function, the shells are models, and each
    /// identified accessory has its own identity.
    #[test]
    fn the_catalogue_is_three_pin_accessories_the_shells_and_the_identified() {
        let ids: Vec<&str> = ALL.iter().map(|a| a.id).collect();
        assert_eq!(
            ids,
            [
                "charger",
                "headset",
                "sim-card",
                "fun-shell",
                "gps-shell",
                "identified-headset",
                "loopset",
                "handsfree",
                "car-kit",
                "music-stand"
            ]
        );
        let mut idents: Vec<_> = IDENTIFIED.iter().filter_map(|a| a.kind.identity()).collect();
        assert_eq!(idents.len(), 5);
        idents.sort_by_key(|i| (i.class, i.ty, i.version));
        idents.dedup();
        assert_eq!(idents.len(), 5, "one identity each");
        for a in ALL {
            assert!(ngfxe_desc::connector::is_id(a.id), "{}", a.id);
            assert!(
                a.kind.is_model() || a.kind.function().is_some_and(ngfxe_desc::KeyFunction::is_plug),
                "{}",
                a.id
            );
        }
        assert!(FUN_SHELL.kind.is_model());
        assert!(GPS_SHELL.kind.is_model());
        let mut fs: Vec<_> = ALL.iter().filter_map(|a| a.kind.function()).collect();
        fs.dedup();
        assert_eq!(fs.len(), 3, "one function each");
    }

    /// The Fun Shell's twelve LEDs are its drawn lights, top to bottom, in its part and group; no other accessory has
    /// drawn lights.
    #[test]
    fn the_fun_shell_s_twelve_leds_are_its_drawn_lights() {
        let leds = FUN_SHELL.drawn_lights;
        assert_eq!(leds.len(), 12);
        for (k, l) in leds.iter().enumerate() {
            assert_eq!(l.id, alloc::format!("fun-shell.led-{}", k + 1));
            assert_eq!((l.group, l.part), ("fun-shell", "fun-shell"));
            assert_eq!(l.kind, ngfxe_desc::light::LightKind::Cover);
            assert_eq!(l.rgb, Some([255, 140, 0]));
        }
        assert!(
            ALL.iter()
                .filter(|a| a.id != "fun-shell")
                .all(|a| a.drawn_lights.is_empty())
        );
    }
}
