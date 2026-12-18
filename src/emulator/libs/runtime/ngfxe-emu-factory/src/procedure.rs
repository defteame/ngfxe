// SPDX-License-Identifier: MPL-2.0

//! The lay procedures: how the factory makes a die of a build, by the procedure its package rule names
//! (`PackageRule::procedure`). [`PROCEDURES`] has a row for each, and each has a module: the S40 lay ([`dct4`]), the
//! image lay ([`dct4_image`]), the areas' lay ([`dct4_areas`]), the lay without a content ([`dct4_ppm`]), the same with
//! the full factory set ([`dct4_s30`]) and the TIKU first boot ([`dct4_tiku`]).
//!
//! Each procedure's revision is its row of `ngfxe_emu_proto::factory::PROCEDURE_REVISIONS`, which hosts that do not
//! link the factory read. The key of a procedure with no row in [`PROCEDURES`] is refused (`crate::make::key`).

use ngfxe_desc::{Build, ImageRole, ProcedureId, Product};

use crate::FACTORY_REV;
use crate::error::FactoryError;
use crate::host::Host;
use crate::inputs::Files;
use crate::make::Options;
use crate::recipe::{BuildRecipe, Library};
use crate::stamp::{Key, Stamp};

pub mod dct4;
pub mod dct4_areas;
pub mod dct4_image;
pub mod dct4_ppm;
pub mod dct4_s30;
pub mod dct4_tiku;

/// How a procedure makes a recipe's die from its files under its key, writing the die, work files and stamp to the
/// cache.
pub(crate) type Make = fn(&BuildRecipe, &dyn Host, &Options, &Files, Key) -> Result<Box<Stamp>, FactoryError>;

/// A registered build's recipe, its files where the library keeps them, for a procedure whose dies are made by name
/// only.
pub(crate) type ByName = fn(&'static Product, &'static Build, &dyn Library) -> Option<BuildRecipe>;

/// A lay procedure: a row of [`PROCEDURES`].
pub struct Procedure {
    /// Its id, as a package rule names it.
    pub id: ProcedureId,
    /// Its revision, bumped by any change to how its dies are made (its row of
    /// `ngfxe_emu_proto::factory::PROCEDURE_REVISIONS`).
    pub revision: u32,
    /// The revision its dies are keyed and named by: the key's `factory`, the published image's `r<N>`
    /// ([`crate::revision_of_record`]). [`FACTORY_REV`] for the five procedures whose last stage is the S40 lay's
    /// (`ngfxe_emu_proto::OF_FACTORY_REV`), its own revision for every other.
    pub of_record: u32,
    /// Whether its die is made by booting the phone (its stages run sessions).
    pub boots: bool,
    /// The image role of its content member: the content pack ([`ImageRole::Ucp`]), which the first boot extracts, or
    /// the content image ([`ImageRole::ContentImage`]), laid at its own address; `None` for a lay that lays no content.
    pub content: Option<ImageRole>,
    /// Whether it lays a product file's records. Where it doesn't, an image has no other form: it is named by its
    /// build's id alone, not `-bare`.
    pub product_file: bool,
    /// How it makes a die ([`crate::ensure`]'s).
    pub(crate) make: Make,
    /// Its recipe by name, for a procedure whose dies are made by name only (`ngfxe factory build <build>`) and are
    /// never among the reference recipes ([`crate::recipes`]); `None` where the recipe is the registered build's
    /// ([`crate::recipe::of`]).
    pub(crate) by_name: Option<ByName>,
}

/// The procedures this factory lays, one row each.
pub static PROCEDURES: [Procedure; 6] = [
    Procedure {
        id: dct4::PROCEDURE,
        revision: dct4::REVISION,
        of_record: FACTORY_REV,
        boots: true,
        content: Some(ImageRole::Ucp),
        product_file: true,
        make: dct4::build,
        by_name: None,
    },
    Procedure {
        id: dct4_image::PROCEDURE,
        revision: dct4_image::REVISION,
        of_record: FACTORY_REV,
        boots: true,
        content: Some(ImageRole::ContentImage),
        product_file: true,
        make: dct4_image::build,
        by_name: None,
    },
    Procedure {
        id: dct4_areas::PROCEDURE,
        revision: dct4_areas::REVISION,
        of_record: FACTORY_REV,
        boots: true,
        content: Some(ImageRole::Ucp),
        product_file: true,
        make: dct4_areas::build,
        by_name: None,
    },
    Procedure {
        id: dct4_ppm::PROCEDURE,
        revision: dct4_ppm::REVISION,
        of_record: FACTORY_REV,
        boots: true,
        content: None,
        product_file: false,
        make: dct4_ppm::build,
        by_name: None,
    },
    Procedure {
        id: dct4_s30::PROCEDURE,
        revision: dct4_s30::REVISION,
        of_record: FACTORY_REV,
        boots: true,
        content: None,
        product_file: false,
        make: dct4_s30::build,
        by_name: None,
    },
    Procedure {
        id: dct4_tiku::PROCEDURE,
        revision: dct4_tiku::REVISION,
        of_record: dct4_tiku::REVISION,
        boots: true,
        content: Some(ImageRole::Ucp),
        product_file: true,
        make: dct4_tiku::build,
        by_name: Some(dct4_tiku::recipe),
    },
];

/// The row of the lay procedure `id`; `None` for a procedure this factory does not lay.
#[must_use]
pub(crate) fn procedure(id: ProcedureId) -> Option<&'static Procedure> {
    PROCEDURES.iter().find(|p| p.id == id)
}

/// The revision `ngfxe_emu_proto::factory::PROCEDURE_REVISIONS` gives the lay procedure `p`; a procedure without a
/// row there fails the build at compile time.
const fn revision_of(p: ProcedureId) -> u32 {
    match ngfxe_emu_proto::factory::procedure_revision(p.0) {
        Some(r) => r,
        None => panic!("a lay procedure without its row in ngfxe_emu_proto::factory::PROCEDURE_REVISIONS"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each row is found by its id and matches the protocol's revisions, and each procedure's answers hold.
    #[test]
    fn the_table_is_each_procedure_s_answers() {
        for p in &PROCEDURES {
            assert!(procedure(p.id).is_some_and(|q| core::ptr::eq(p, q)), "{}", p.id.0);
        }
        assert!(procedure(ProcedureId("dct3")).is_none());
        let rows: Vec<(&str, u32)> = PROCEDURES.iter().map(|p| (p.id.0, p.revision)).collect();
        assert_eq!(rows, ngfxe_emu_proto::factory::PROCEDURE_REVISIONS);
        let answers: Vec<_> = PROCEDURES
            .iter()
            .map(|p| (p.id.0, p.boots, p.content, p.product_file, p.by_name.is_some()))
            .collect();
        assert_eq!(
            answers,
            [
                ("dct4", true, Some(ImageRole::Ucp), true, false),
                ("dct4-image", true, Some(ImageRole::ContentImage), true, false),
                ("dct4-areas", true, Some(ImageRole::Ucp), true, false),
                ("dct4-ppm", true, None, false, false),
                ("dct4-s30", true, None, false, false),
                ("dct4-tiku", true, Some(ImageRole::Ucp), true, true),
            ]
        );
        for p in &PROCEDURES {
            let of_record = if ngfxe_emu_proto::OF_FACTORY_REV.contains(&p.id.0) {
                FACTORY_REV
            } else {
                p.revision
            };
            assert_eq!(p.of_record, of_record, "{}", p.id.0);
        }
    }
}
