// SPDX-License-Identifier: MPL-2.0

//! The accessory only the 5140 takes, at its cover's contacts ([`super::connectors`]): the GPS shell. What more phones
//! take is in [`crate::shared::accessories`].

use ngfxe_desc::{Accessory, AccessoryKind, Ev};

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
