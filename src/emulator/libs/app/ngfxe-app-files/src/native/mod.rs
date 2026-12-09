// SPDX-License-Identifier: MPL-2.0

//! On a person's computer (feature `native`): files written where they say and never over another ([`disk`]), and the
//! files helper, the process the desktop app reads a phone's files in ([`helper`], its messages [`wire`]). A file as the
//! command line prints it ([`listed`]).

#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "the native layer writes a person's files and runs the helper's threads and clock (module docs)"
)]

pub mod disk;
pub mod helper;
pub mod wire;

pub use ngfxe_fw_media::json::Listed;

use crate::reader::Row;

/// `row` as the command line prints it (`ngfxe.files.entry/1`).
#[must_use]
pub fn listed(row: &Row) -> Listed {
    Listed::from(&row.entry)
}
