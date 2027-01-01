// SPDX-License-Identifier: MPL-2.0

//! The die factory: recipes from the catalogue, the build procedures, content extraction, the factory set, stamps, the
//! die cache. A build's die is made in process by its package rule's procedure: the tools' facade takes the inputs out
//! of the Data Package, and the session runs the phone (a bring-up die is laid without a run).
//!
//! Host-free: no file, clock, thread or environment here. `ngfxe factory` is the native host and the web's worker the
//! other. One build runs on the calling thread; a host builds several in parallel.

pub mod error;
pub mod host;
pub mod inputs;
pub mod make;
pub mod personal;
pub mod procedure;
#[cfg(not(target_arch = "wasm32"))]
pub mod profile;
pub mod recipe;
pub mod set;
pub mod stages;
pub mod stamp;
pub mod support;
pub mod unlisted;
pub mod unpack;
pub mod variant;
#[cfg(feature = "watch")]
pub mod watch;

pub use error::{FactoryError, Stage};
pub use host::{FileError, Host, Progress};
pub use make::{
    CANCELLED, Options, Ready, Status, die_path, ensure, medium_path, profile_path, read_stamp, rev_dir, stamp_path,
};
pub use ngfxe_emu_proto::FACTORY_REV;
pub use recipe::{
    BuildRecipe, Library, NoLibrary, Root, Trust, find, for_variant, recipe, recipes, recipes_bare, runs_here,
};
pub use stamp::Stamp;
pub use variant::{NOT_FULLY_TESTED, NOT_TESTED, NOT_TRIALLED, Variant, VariantStamp};

/// The revision of the lay procedure `p` ([`procedure::Procedure::revision`]); `None` for a procedure this factory does
/// not lay.
#[must_use]
pub(crate) fn procedure_revision(p: ngfxe_desc::ProcedureId) -> Option<u32> {
    procedure::procedure(p).map(|x| x.revision)
}

/// The revision that names a die of the lay procedure `p` as this ngfxe's: its key's `factory` and its published
/// image's `r<N>` ([`pair_of`], [`procedure::Procedure::of_record`]). [`FACTORY_REV`] for the four procedures whose
/// last stage is the S40 lay's (`ngfxe_emu_proto::OF_FACTORY_REV`), the procedure's own revision for the others; `None`
/// for a procedure this factory does not lay. The cache keeps every die under `r<FACTORY_REV>` ([`rev_dir`]): a new
/// procedure revision moves its dies' keys, and they are made again in place.
#[must_use]
pub fn revision_of_record(p: ngfxe_desc::ProcedureId) -> Option<u32> {
    procedure::procedure(p).map(|x| x.of_record)
}

/// The machine-behaviour number of a die of `r`: its board's, declared by the board's node crate
/// (`ngfxe_emu_session::board_behaviour`), so a change to one line's machines moves only that line's dies. `None` for a
/// board whose node crate this build does not link.
#[must_use]
pub fn behaviour_of(r: &BuildRecipe) -> Option<u32> {
    ngfxe_emu_session::board_behaviour(r.board)
}

/// This ngfxe's pair for a die of `r`: [`revision_of_record`] and [`behaviour_of`], its key's `factory` and `machine`
/// and the `r<N>-m<M>` in its published image's id (`ngfxe_images::manifest::image_id`). A die whose stamp holds
/// another pair is another ngfxe's. `None` where either is unknown to this build.
#[must_use]
pub fn pair_of(r: &BuildRecipe) -> Option<(u32, u32)> {
    Some((revision_of_record(r.procedure)?, behaviour_of(r)?))
}

/// Whether the lay procedure `p` boots the phone while its die is made ([`procedure::Procedure::boots`]). A procedure
/// this factory does not lay counts as booting; its key is refused anyway.
#[must_use]
pub(crate) fn boots(p: ngfxe_desc::ProcedureId) -> bool {
    procedure::procedure(p).is_none_or(|x| x.boots)
}

/// The machine-behaviour number of the reference boards (the UPP node's). A die's own is its board's
/// ([`behaviour_of`]), its stamp's `machine`.
pub use ngfxe_emu_session::MACHINE_BEHAVIOUR;

/// A registered board's machine-behaviour number by its id: what a host that holds only a build's board records (the
/// scenario goldens' `_behaviour`).
pub use ngfxe_emu_session::behaviour_of_board;

// The Send rule: a build runs on any thread.
const _: () = {
    const fn send<T: Send>() {}
    send::<BuildRecipe>();
    send::<Stamp>();
    send::<FactoryError>();
};

/// The lay procedures of this build whose dies have a pair of their own ([`pair_of`]): each one's id and pair, once, in
/// the catalogue's order. The procedures of `ngfxe_emu_proto::OF_FACTORY_REV` have the one pair every other image is
/// judged by, and are not among them. Native alone: a page reads them from `lays.json`.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn own_pairs() -> Vec<(&'static str, (u32, u32))> {
    let mut out: Vec<(&'static str, (u32, u32))> = Vec::new();
    for (_, b) in ngfxe_catalogue::CATALOGUE.builds() {
        let Some(r) = recipe(b.id, &NoLibrary) else { continue };
        let id = r.procedure.0;
        if ngfxe_emu_proto::OF_FACTORY_REV.contains(&id) || out.iter().any(|(p, _)| *p == id) {
            continue;
        }
        out.extend(pair_of(&r).map(|pair| (id, pair)));
    }
    out
}
