// SPDX-License-Identifier: MPL-2.0

//! The accessory identities each build's firmware knows on the Pop-Port's accessory line, read from the table in its
//! image \[C:fw\]. An identified accessory ([`ngfxe_desc::AccessoryKind::Identified`]) is fitted only on a build whose
//! table holds its identity; a build whose table is not read takes none.
//!
//! A row is 22 bytes: class, type, version, then the masks that turn the accessory's input bits into phone events; a row
//! of `0xFF 0xFF` ends the table. Every release build holds the five offered identities (1.1, 1.2, 2.0, 2.1 version 1,
//! 2.2 version 1); later builds add newer car kit (2.1) and 2.2 versions, and 1.3.
//!
//! A table that one phone's builds alone hold is in that phone's folder (`products/<slug>/accessory_ids.rs`).

use ngfxe_desc::{AccessoryIdentity, AccessoryTable, Ev};

/// One row's identity.
pub(crate) const fn id(class: u8, ty: u8, version: u8) -> AccessoryIdentity {
    AccessoryIdentity { class, ty, version }
}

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

#[cfg(test)]
mod tests {
    use super::id;

    /// The table of every build that has one read holds the five identities the catalogue offers.
    #[test]
    fn every_table_holds_the_five_offered() {
        let mut tables = 0;
        for b in crate::PRODUCTS.iter().flat_map(|p| p.builds) {
            let Some(t) = b.accessory_ids else { continue };
            tables += 1;
            for i in [id(1, 1, 1), id(1, 2, 1), id(2, 0, 1), id(2, 1, 1), id(2, 2, 1)] {
                assert!(t.holds(i), "{}: {i:?}", b.id);
            }
        }
        assert!(tables > 0, "no build has its table read");
    }
}
