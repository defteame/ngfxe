// SPDX-License-Identifier: MPL-2.0

//! The accessory identities the 6020's two builds know, read from the table in each image \[C:fw\]
//! ([`crate::shared::accessory_ids`] says how a table is laid out).

use ngfxe_desc::{AccessoryTable, Ev};

use crate::shared::accessory_ids::id;

/// The 6020's 05.22.
pub static RM30_0522: AccessoryTable = AccessoryTable {
    ids: &[
        id(1, 1, 1),
        id(1, 2, 1),
        id(2, 0, 1),
        id(2, 1, 8),
        id(2, 1, 3),
        id(2, 1, 4),
        id(2, 1, 6),
        id(2, 1, 1),
        id(3, 0, 1),
        id(5, 0, 1),
        id(2, 2, 3),
        id(2, 2, 1),
        id(1, 3, 1),
    ],
    ev: Ev::c(
        "survey:content (the accessory table, found by its first row); survey:content: 05.22's accessory table at \
         0x0183625E, thirteen rows before its end [C:fw]",
    ),
};

/// The 6020's 03.52: 05.22's without (2, 1, 8) and (2, 1, 4), so the 5140's 3.17's.
pub static RM30_0352: AccessoryTable = AccessoryTable {
    ids: &[
        id(1, 1, 1),
        id(1, 2, 1),
        id(2, 0, 1),
        id(2, 1, 3),
        id(2, 1, 6),
        id(2, 1, 1),
        id(3, 0, 1),
        id(5, 0, 1),
        id(2, 2, 3),
        id(2, 2, 1),
        id(1, 3, 1),
    ],
    ev: Ev::c(
        "survey:content (the accessory table, found by its first row); survey:content: 03.52's accessory table at \
         0x0109C152, eleven rows before its end [C:fw]",
    ),
};
