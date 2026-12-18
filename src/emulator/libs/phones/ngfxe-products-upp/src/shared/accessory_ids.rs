// SPDX-License-Identifier: MPL-2.0

//! The accessory identities each build's firmware knows on the Pop-Port's accessory line, read from the table in its
//! image \[C:fw\]. An identified accessory ([`ngfxe_desc::AccessoryKind::Identified`]) is fitted only on a build whose
//! table holds its identity; a build whose table is not read takes none.
//!
//! A row is 22 bytes: class, type, version, then the masks that turn the accessory's input bits into phone events; a row
//! of `0xFF 0xFF` ends the table. Every release build holds the five offered identities (1.1, 1.2, 2.0, 2.1 version 1,
//! 2.2 version 1); later builds add newer car kit (2.1) and 2.2 versions, and 1.3.

use ngfxe_desc::{AccessoryIdentity, AccessoryTable, Ev};

/// One row's identity.
const fn id(class: u8, ty: u8, version: u8) -> AccessoryIdentity {
    AccessoryIdentity { class, ty, version }
}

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

/// The 6610i's four builds and the 7250i's 5.41.
pub static RM37_NHL4: AccessoryTable = AccessoryTable {
    ids: &[
        id(1, 1, 1),
        id(1, 2, 1),
        id(2, 0, 1),
        id(2, 1, 1),
        id(3, 0, 1),
        id(5, 0, 1),
        id(2, 2, 1),
    ],
    ev: Ev::c(
        "survey:content (the accessory table, found by its first row); survey:content: the same seven rows in RM-37 03.10 (0x015E4440), 04.10 (0x015E8F74), 04.20 (0x015EBF88), \
         04.40 (0x015EBEC8) and NHL-4JX 5.41 (0x015EBF8C) [C:fw]; the car kit (2.1) identified on 03.10, 04.40 and 5.41, \
         its icon shown [C:run]",
    ),
};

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

/// The 5140's 3.17.
pub static NPL5_0317: AccessoryTable = AccessoryTable {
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
        "survey:content (the accessory table, found by its first row); survey:content: 3.17's accessory table at 0x017BE5A2, eleven rows before its end [C:fw]",
    ),
};

#[cfg(test)]
mod tests {
    use super::*;

    /// Every release build's table holds the five identities the catalogue offers.
    #[test]
    fn every_table_holds_the_five_offered() {
        for t in [
            &RH20_0408, &RH20_0634, &RM37_NHL4, &RH37_0622, &RM30_0522, &RM30_0352, &NPL5_0317,
        ] {
            for i in [id(1, 1, 1), id(1, 2, 1), id(2, 0, 1), id(2, 1, 1), id(2, 2, 1)] {
                assert!(t.holds(i), "{i:?}");
            }
        }
    }
}
