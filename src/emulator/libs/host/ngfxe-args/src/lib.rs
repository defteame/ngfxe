// SPDX-License-Identifier: MPL-2.0

//! The session options as command-line arguments: `ngfxe run`'s. Every flag becomes one [`SessionOptions`] field.
//!
//! - [`native`]: `ngfxe run`'s spelling, a clap derive and the only source of its flags, with the option reference
//!   read from it ([`native::reference`]). [`native::SessionArgs`] flattens into `ngfxe run`.
//! - [`values`]: the value grammars under it: `--steps 60M`, `--net arfcn=5`, `--keys 250M:5`.
//!
//! This crate touches nothing of the host (the environment's roots are in `ngfxe_host::roots`).

pub mod native;
pub mod values;

pub use ngfxe_emu_proto::options::SessionOptions;
