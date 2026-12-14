// SPDX-License-Identifier: MPL-2.0

//! The generators (the usage's section of that name; each one's `--check` is a step of the fast tier): the ones that
//! are their crates' pairs of tests (`pairs`), and xtask's own -- `gen crates`, `gen products`, `gen env` (what they
//! share, a generated block or file, is `crate::util::generated`) and `gen emulation` with the tables written from the
//! product catalog's facts (`emulation`). `gen` is a reserved word of the 2024 edition: the module's name is written
//! raw.

pub(crate) mod crates;
pub(crate) mod emulation;
pub(crate) mod env;
pub(crate) mod pairs;
pub(crate) mod products;
pub(crate) mod thanks;
