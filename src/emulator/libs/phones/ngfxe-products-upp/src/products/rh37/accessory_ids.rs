// SPDX-License-Identifier: MPL-2.0

//! The accessory identities the 3220's 06.22 knows, read from the table in its image \[C:fw\]
//! ([`crate::shared::accessory_ids`] says how a table is laid out).

use ngfxe_desc::{AccessoryTable, Ev};

use crate::shared::accessory_ids::id;

/// The 3220's 06.22.
pub static RH37_0622: AccessoryTable = AccessoryTable {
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
        id(2, 2, 1),
        id(1, 3, 1),
    ],
    ev: Ev::c(
        "survey:content (the accessory table, found by its first row); survey:content: 06.22's accessory table at 0x017DA6C4, twelve rows before its end [C:fw]",
    ),
};
