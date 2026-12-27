// SPDX-License-Identifier: MPL-2.0

//! The accessory identities the 6220's two builds know, read from the table in each image \[C:fw\]
//! ([`crate::shared::accessory_ids`] says how a table is laid out).

use ngfxe_desc::{AccessoryTable, Ev};

use crate::shared::accessory_ids::id;

/// The 6220's 04.08.
pub static RH20_0408: AccessoryTable = AccessoryTable {
    ids: &[
        id(1, 1, 1),
        id(1, 2, 1),
        id(2, 0, 1),
        id(2, 1, 1),
        id(3, 0, 1),
        id(5, 0, 1),
        id(2, 2, 1),
        id(1, 3, 1),
    ],
    ev: Ev::c(
        "survey:content (the accessory table, found by its first row); survey:content: 04.08's accessory table at 0x016E102C, eight rows before its end [C:fw]",
    ),
};

/// The 6220's 06.34.
pub static RH20_0634: AccessoryTable = AccessoryTable {
    ids: &[
        id(1, 1, 1),
        id(1, 2, 1),
        id(2, 0, 1),
        id(2, 1, 3),
        id(2, 1, 6),
        id(2, 1, 1),
        id(3, 0, 1),
        id(5, 0, 1),
        id(2, 2, 1),
        id(1, 3, 1),
    ],
    ev: Ev::c(
        "survey:content (the accessory table, found by its first row); survey:content: 06.34's accessory table at 0x01718580, ten rows before its end [C:fw]; each of 1.1, 1.2, \
         1.3, 2.0, 2.1 (versions 1, 3, 6), 2.2 and 5.0 identified on a run, its icon and its Enhancement settings \
         shown [C:run]",
    ),
};
