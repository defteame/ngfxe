// SPDX-License-Identifier: MPL-2.0

//! The YAML the product catalog is written in: `ngfxe-yaml`'s subset (the data's `SCHEMA.md` states it), written as
//! [`emit`] does, the schema saying which strings are paragraphs; and the subset's cases for the catalog browser
//! (`cases`).

pub use ngfxe_yaml::*;

pub(crate) mod cases;
