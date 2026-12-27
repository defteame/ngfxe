// SPDX-License-Identifier: MPL-2.0

//! The recipes of the built-in sets, one module each (`recipe.rs`): `cargo xtask gen signatures` derives the crate's
//! `src/sig/sets/<name>.rs` from each (`signature_sets.rs`), and `sets.rs` holds every committed variant to its
//! recipe. A new set is a recipe module listed in [`ALL`], then `cargo xtask gen signatures` with the corpus.

#[path = "recipes/dct4.rs"]
mod dct4;
#[path = "recipes/dct4_0620.rs"]
mod dct4_0620;
#[path = "recipes/dct4_0622.rs"]
mod dct4_0622;
#[path = "recipes/dct4_uem.rs"]
mod dct4_uem;

use crate::recipe::SigRecipe;

/// Every recipe, in the order the generator writes the sets.
pub(crate) const ALL: &[&SigRecipe<'static>] = &[
    &dct4::DCT4,
    &dct4_uem::DCT4_UEM,
    &dct4_0622::DCT4_0622,
    &dct4_0620::DCT4_0620,
];
