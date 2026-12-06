// SPDX-License-Identifier: MPL-2.0

//! Symbian images: EKA1/EKA2 ROM and extension-ROM headers, ROM directories, ROFS/ROFx listings.
//!
//! What a BB5 package's Symbian partitions are: the core ROM's header (the kernel, the time, the base and size, demand
//! paging), an extension ROM's header and its link to the core, a ROFS or ROFx image's header, and their trees, listed
//! (names, sizes, addresses), each file's bytes a window of the image where they lie in it. Re-implemented from the EPL
//! `e32rom.h`/`rofs.h` layouts as measured on the images; `no_std + alloc`, bounded and typed, never panicking on
//! hostile input.
//!
//! | module | what |
//! |---|---|
//! | [`rom`] | `TRomHeader` (EKA1, EKA2) and `TExtensionRomHeader` (both), the kernel discriminator, the link rule |
//! | [`romdir`] | the root directory list and the `TRomDir`/`TRomEntry` tree over windows of a virtual memory |
//! | [`rofs`] | `TRofsHeader`, the `TRofsDir`/`TRofsEntry` tree, the ROFx origin |
//! | [`format`] | the registry handlers and their containers; the version files' facts |

#![no_std]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]
#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects
)]

extern crate alloc;

pub mod format;
pub mod rofs;
pub mod rom;
pub mod romdir;

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_fw_core::format::Format;

pub use format::{ImageFormat, ImageKind, Summary, summarise};

/// This family's FormatIds in one place: what a caller compares a node's format with.
pub mod ids {
    /// The family prefix of every id here.
    pub const FAMILY: &str = "symbian";

    pub use crate::format::{EXT_ROM_EKA1, EXT_ROM_EKA2, ROFS, ROFX, ROM_EKA1, ROM_EKA2};
}

/// This family's formats, in registration order.
#[must_use]
pub fn formats() -> Vec<Box<dyn Format>> {
    ImageKind::ALL
        .into_iter()
        .map(|k| Box::new(ImageFormat(k)) as Box<dyn Format>)
        .collect()
}
