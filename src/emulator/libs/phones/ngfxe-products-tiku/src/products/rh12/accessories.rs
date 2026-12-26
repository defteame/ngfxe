// SPDX-License-Identifier: MPL-2.0

//! The accessories that name themselves on the 6230's accessory line, and the identities its software knows. The ids,
//! titles and identities are the ones the older phones' Pop-Ports have, so a script, a replay log and the apps name
//! them alike.
//!
//! 05.50's table is in its image \[C:fw\]: rows of 22 bytes, each a class, a type and a version, then the masks that turn
//! the accessory's inputs into phone events; a row of `0xFF 0xFF` ends it. It has the older builds' rows but the class 3
//! one. An accessory is fitted only on a build whose table holds its identity.

use ngfxe_desc::{Accessory, AccessoryIdentity, AccessoryKind, AccessoryTable, Ev};

/// One row's identity.
const fn id(class: u8, ty: u8, version: u8) -> AccessoryIdentity {
    AccessoryIdentity { class, ty, version }
}

/// 05.50's.
pub static V0550: AccessoryTable = AccessoryTable {
    ids: &[
        id(1, 1, 1),
        id(1, 2, 1),
        id(2, 0, 1),
        id(2, 1, 3),
        id(2, 1, 6),
        id(2, 1, 1),
        id(5, 0, 1),
        id(2, 2, 1),
        id(1, 3, 1),
    ],
    ev: Ev::c("survey:firmware: 05.50's accessory table at 0x7310E0, nine rows before its end [C:fw]"),
};

/// An accessory of version 1 that names itself with `class` and `ty`.
const fn identified(id: &'static str, title: &'static str, class: u8, ty: u8) -> Accessory {
    Accessory {
        id,
        title,
        kind: AccessoryKind::Identified { class, ty, version: 1 },
        drawn_lights: &[],
        ev: Ev::c("survey:firmware: the identity is in 05.50's accessory table (0x7310E0) [C:fw]"),
    }
}

/// A headset that names itself: headset icon.
pub static IDENTIFIED_HEADSET: Accessory = identified("identified-headset", "Identified headset", 1, 1);

/// A loopset for a hearing aid.
pub static LOOPSET: Accessory = identified("loopset", "Loopset", 1, 2);

/// A handsfree.
pub static HANDSFREE: Accessory = identified("handsfree", "Handsfree", 2, 0);

/// A car kit.
pub static CAR_KIT: Accessory = identified("car-kit", "Car kit", 2, 1);

/// A music stand.
pub static MUSIC_STAND: Accessory = identified("music-stand", "Music stand", 2, 2);

#[cfg(test)]
mod tests {
    use super::{CAR_KIT, HANDSFREE, IDENTIFIED_HEADSET, LOOPSET, MUSIC_STAND, V0550};

    /// 05.50's table holds each accessory the Pop-Port offers.
    #[test]
    fn the_software_knows_each_accessory() {
        for a in [&IDENTIFIED_HEADSET, &LOOPSET, &HANDSFREE, &CAR_KIT, &MUSIC_STAND] {
            let i = a.kind.identity().expect("an identified accessory");
            assert!(V0550.holds(i), "{}", a.id);
        }
    }
}
