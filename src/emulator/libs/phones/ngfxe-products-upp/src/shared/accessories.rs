// SPDX-License-Identifier: MPL-2.0

//! The accessories a person attaches at a board's connector ([`super::connectors`]). Their ids are final: replay logs,
//! scenarios and the app name them (`ngfxe_desc::connector`). They live here, not in `ngfxe-parts`, because the product
//! catalog's `hardware.yaml`, which names every `ngfxe-parts` literal, has no kind for an accessory.
//!
//! - Three pin accessories (charger, basic headset, SIM card): the whole state is one input of the power chip, held by
//!   the board's plug key of that function.
//! - Five identified accessories ([`AccessoryKind::Identified`]), fitted when the phone is made: each names itself on
//!   the Pop-Port's accessory line with a class, type and version that every release build's table holds
//!   (`super::accessory_ids`), and is named as the phone's menus name it (the idle screen's icon, *Settings ›
//!   Enhancement settings*) \[C:run\].
//!
//! An accessory of one phone alone is in its folder: the 3220's Fun Shell and the 5140's GPS shell
//! (`products/<slug>/accessories.rs`), each with a model ([`AccessoryKind::Model`]) and fitted when the phone is made.
//!
//! The stereo headset and the TTY adapter (HDA-10) are not offered: no identity is known for either (the phone offers
//! "Text phone" beside Headset for the identities 1.1, 1.3 and 5.0; `docs/reference/known-limitations.md`).

use ngfxe_desc::{Accessory, AccessoryKind, Ev, KeyFunction};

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

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::vec::Vec;

    use ngfxe_desc::Accessory;

    /// Every accessory a board of the family takes, each once.
    fn all() -> Vec<&'static Accessory> {
        let mut all: Vec<&'static Accessory> = Vec::new();
        let boards = crate::PRODUCTS.iter().flat_map(|p| p.boards);
        for a in boards.flat_map(|b| b.connectors).flat_map(|c| c.options) {
            if !all.iter().any(|x| core::ptr::eq(*x, *a)) {
                all.push(a);
            }
        }
        all.sort_by_key(|a| a.id);
        all
    }

    /// The family's accessories, those in a phone's folder among them: the ids are kebab-case and unique; each pin
    /// accessory has its own function, the shells are models, and each identified accessory has its own identity.
    #[test]
    fn the_catalogue_is_three_pin_accessories_the_shells_and_the_identified() {
        let all = all();
        let ids: Vec<&str> = all.iter().map(|a| a.id).collect();
        assert_eq!(
            ids,
            [
                "car-kit",
                "charger",
                "fun-shell",
                "gps-shell",
                "handsfree",
                "headset",
                "identified-headset",
                "loopset",
                "music-stand",
                "sim-card"
            ]
        );
        let mut idents: Vec<_> = all.iter().filter_map(|a| a.kind.identity()).collect();
        assert_eq!(idents.len(), 5);
        idents.sort_by_key(|i| (i.class, i.ty, i.version));
        idents.dedup();
        assert_eq!(idents.len(), 5, "one identity each");
        for a in &all {
            assert!(ngfxe_desc::connector::is_id(a.id), "{}", a.id);
            assert!(
                a.kind.is_model() || a.kind.function().is_some_and(ngfxe_desc::KeyFunction::is_plug),
                "{}",
                a.id
            );
        }
        let model = |id: &str| all.iter().any(|a| a.id == id && a.kind.is_model());
        assert!(model("fun-shell") && model("gps-shell"), "the shells are models");
        let fs: Vec<_> = all.iter().filter_map(|a| a.kind.function()).collect();
        assert_eq!(fs.len(), 3, "three pin accessories");
        assert!((1..fs.len()).all(|i| !fs[..i].contains(&fs[i])), "one function each");
    }

    /// Only the Fun Shell has drawn lights.
    #[test]
    fn no_accessory_but_the_fun_shell_has_drawn_lights() {
        assert!(all().iter().all(|a| a.drawn_lights.is_empty() == (a.id != "fun-shell")));
    }
}
