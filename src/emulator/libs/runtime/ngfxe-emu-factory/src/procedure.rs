// SPDX-License-Identifier: MPL-2.0

//! The lay procedures: how the factory makes a die of a build, by the procedure its package rule names
//! (`PackageRule::procedure`). [`PROCEDURES`] has a row for each, and each has a module, which holds its row: the S40
//! lay ([`dct4`]), the image lay ([`dct4_image`]), the areas' lay ([`dct4_areas`]), the lay without a content
//! ([`dct4_ppm`]), the same with the full factory set ([`dct4_s30`]), the TIKU first boot ([`dct4_tiku`]) and, with the
//! feature `wd2`, the WD2 procedure (`dct4_wd2`), whose die is laid, then booted for its factory state and its first
//! boot; with `upp-omap1`, the lay of a phone with an application engine (`dct4_ape`).
//!
//! Each procedure's revision is its row of `ngfxe_emu_proto::factory::PROCEDURE_REVISIONS`, which hosts that do not
//! link the factory read. The key of a procedure with no row in [`PROCEDURES`] is refused (`crate::make::key`).

use ngfxe_desc::{Build, ImageRole, ProcedureId, Product};
use ngfxe_fw_facade::package::WithoutTypeFile;

use crate::error::FactoryError;
use crate::host::Host;
use crate::inputs::Files;
use crate::make::Options;
use crate::recipe::{BuildRecipe, Library};
use crate::stamp::{Key, Stamp};

pub mod dct4;
#[cfg(feature = "upp-omap1")]
pub mod dct4_ape;
pub mod dct4_areas;
pub mod dct4_image;
pub mod dct4_ppm;
pub mod dct4_s30;
pub mod dct4_tiku;
#[cfg(feature = "wd2")]
pub mod dct4_wd2;

/// How a procedure makes a recipe's die from its files under its key, writing the die, work files and stamp to the
/// cache. The files are the procedure's own: it lets them go once its inputs are read, before the phone runs.
pub(crate) type Make = fn(&BuildRecipe, &dyn Host, &Options, Files, Key) -> Result<Box<Stamp>, FactoryError>;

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
    /// ([`crate::revision_of_record`]). [`crate::FACTORY_REV`] for the five procedures whose last stage is the S40 lay's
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
    /// How a package of its builds that holds no product-type file of its product is read: by its family's rules for
    /// such a package, or not (no table).
    pub without_type_file: WithoutTypeFile,
    /// How it makes a die ([`crate::ensure`]'s).
    pub(crate) make: Make,
    /// Its recipe by name, for a procedure whose dies are made by name only (`ngfxe factory build <build>`) and are
    /// never among the reference recipes ([`crate::recipes`]); `None` where the recipe is the registered build's
    /// ([`crate::recipe::of`]).
    pub(crate) by_name: Option<ByName>,
}

/// The procedures this factory lays, one row each, each its module's (`ROW`): a family's procedure in bring-up only
/// with its family's feature (its revision's row in `ngfxe_emu_proto::factory::PROCEDURE_REVISIONS` stays either way).
pub static PROCEDURES: &[Procedure] = &[
    dct4::ROW,
    dct4_image::ROW,
    dct4_areas::ROW,
    dct4_ppm::ROW,
    dct4_s30::ROW,
    dct4_tiku::ROW,
    #[cfg(feature = "wd2")]
    dct4_wd2::ROW,
    #[cfg(feature = "upp-omap1")]
    dct4_ape::ROW,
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
    use ngfxe_catalogue::CATALOGUE;

    use super::*;

    /// Whether a registered build's package rule names the procedure `id`.
    fn named(id: &str) -> bool {
        CATALOGUE
            .builds()
            .any(|(p, b)| p.package_of(b).is_some_and(|(_, rule)| rule.procedure.0 == id))
    }

    /// Each row is found by its id and holds its protocol row's revision, in the protocol's order; every procedure a
    /// registered build names is laid here, so a procedure the protocol lists and this build leaves out (one in
    /// bring-up, built with its family alone) is no registered build's. With a family or without, the same holds.
    #[test]
    fn the_table_holds_the_protocol_s_revisions_and_every_registered_build_s_procedure() {
        for p in PROCEDURES {
            assert!(procedure(p.id).is_some_and(|q| core::ptr::eq(p, q)), "{}", p.id.0);
        }
        assert!(procedure(ProcedureId("dct3")).is_none());
        let protocol = ngfxe_emu_proto::factory::PROCEDURE_REVISIONS;
        let laid: Vec<(&str, u32)> = protocol
            .into_iter()
            .filter(|&(id, ..)| procedure(ProcedureId(id)).is_some())
            .map(|(id, revision, _)| (id, revision))
            .collect();
        let rows: Vec<(&str, u32)> = PROCEDURES.iter().map(|p| (p.id.0, p.revision)).collect();
        assert_eq!(rows, laid, "the table, against the protocol's rows it lays");
        for (id, ..) in protocol {
            assert!(
                procedure(ProcedureId(id)).is_some() || !named(id),
                "{id}: a registered build's procedure, laid by no row"
            );
        }
        for (p, b) in CATALOGUE.builds() {
            if let Some((_, rule)) = p.package_of(b) {
                assert!(
                    procedure(rule.procedure).is_some(),
                    "{}: {} has no row",
                    b.id,
                    rule.procedure.0
                );
            }
        }
    }

    /// The answers of the procedures every build lays, in the table's order before any family's own (a procedure in
    /// bring-up holds its answers in its module's tests); each procedure's dies keyed by the factory's revision where
    /// the protocol says so, else by its own.
    #[test]
    fn each_procedure_s_answers() {
        let answers: Vec<_> = PROCEDURES
            .iter()
            .map(|p| (p.id.0, p.boots, p.content, p.product_file, p.by_name.is_some()))
            .collect();
        let want = [
            ("dct4", true, Some(ImageRole::Ucp), true, false),
            ("dct4-image", true, Some(ImageRole::ContentImage), true, false),
            ("dct4-areas", true, Some(ImageRole::Ucp), true, false),
            ("dct4-ppm", true, None, false, false),
            ("dct4-s30", true, None, false, false),
            ("dct4-tiku", true, Some(ImageRole::Ucp), true, true),
        ];
        assert_eq!(answers.get(..want.len()), Some(&want[..]));
        for p in PROCEDURES {
            let of_record = if ngfxe_emu_proto::OF_FACTORY_REV.contains(&p.id.0) {
                crate::FACTORY_REV
            } else {
                p.revision
            };
            assert_eq!(p.of_record, of_record, "{}", p.id.0);
        }
    }
}
