// SPDX-License-Identifier: MPL-2.0

//! The built-in landmark sets, one module each, as `cargo xtask gen signatures` writes them from their recipes (the
//! crate's `tests/support/recipes/`) and the corpus's donor images (`@generated`: edit the recipe, never a set). `cargo xtask gen signatures --check` (the
//! fast tier, with the corpus) re-derives every set and fails on any difference; `tests/sets.rs` holds each to its
//! recipe without the corpus. A set's module is listed here by hand, with its constant in [`BUILTIN`].

mod dct4;
mod dct4_0620;
mod dct4_0622;
mod dct4_uem;

pub use dct4::DCT4;
pub use dct4_0620::DCT4_0620;
pub use dct4_0622::DCT4_0622;
pub use dct4_uem::DCT4_UEM;

use super::SetDef;

/// Every built-in set, by its recipe's name.
pub const BUILTIN: &[(&str, &SetDef<'static>)] = &[
    ("dct4", &DCT4),
    ("dct4_uem", &DCT4_UEM),
    ("dct4_0622", &DCT4_0622),
    ("dct4_0620", &DCT4_0620),
];
