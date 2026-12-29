// SPDX-License-Identifier: MPL-2.0

//! Symbian images: EKA1/EKA2 ROM and extension-ROM headers, ROM directories, ROFS/ROFx listings; permanent file stores and
//! their databases.
//!
//! What a BB5 package's Symbian partitions are: the core ROM's header (the kernel, the time, the base and size, demand
//! paging), an extension ROM's header and its link to the core, a ROFS or ROFx image's header, and their trees, listed
//! (names, sizes, addresses), each file's bytes a window of the image where they lie in it. Re-implemented from the EPL
//! `e32rom.h`/`rofs.h` layouts as measured on the images; `no_std + alloc`, bounded and typed, never panicking on
//! hostile input. The stores are the files the system keeps its own data in.
//!
//! | module | what |
//! |---|---|
//! | [`rom`] | `TRomHeader` (EKA1, EKA2) and `TExtensionRomHeader` (both), the kernel discriminator, the link rule |
//! | [`romdir`] | the root directory list and the `TRomDir`/`TRomEntry` tree over windows of a virtual memory |
//! | [`image`] | an EKA1 executable's `TRomImageHeader`, its exports and its DLL reference table, over the same memory |
//! | [`rofs`] | `TRofsHeader`, the `TRofsDir`/`TRofsEntry` tree, the ROFx origin |
//! | [`ape`] | the header before a DCT-4 communicator's images (a core ROM, an extension, a loader), stored or deflated |
//! | [`store`] | a permanent file store's streams, a direct one's, and the values in one |
//! | [`database`] | the tables and rows of a database in a store |
//! | [`scsu`] | the compressed text both hold |
//! | [`format`] | the registry handlers and their containers; the version files' facts and the resources' languages; a ROM placed in pieces by a layout rule |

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

pub mod ape;
pub mod database;
pub mod format;
pub mod image;
pub mod rofs;
pub mod rom;
pub mod romdir;
pub mod scsu;
pub mod store;

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_fw_core::format::Format;

pub use format::{ImageFormat, ImageKind, Layout, Piece, RomLayout, Summary, resource_language, summarise};

/// This family's FormatIds in one place: what a caller compares a node's format with.
pub mod ids {
    /// The family prefix of every id here.
    pub const FAMILY: &str = "symbian";

    pub use crate::ape::APE_IMAGE;
    pub use crate::format::{EXT_ROM_EKA1, EXT_ROM_EKA2, ROFS, ROFX, ROM_EKA1, ROM_EKA2};
}

/// This family's formats, in registration order: every image read as one run from its node's start, then the header a
/// DCT-4 communicator's images stand behind.
#[must_use]
pub fn formats() -> Vec<Box<dyn Format>> {
    ImageKind::ALL
        .into_iter()
        .map(|k| Box::new(ImageFormat(k, None)) as Box<dyn Format>)
        .chain([Box::new(ape::ApeImageFormat) as Box<dyn Format>])
        .collect()
}

/// [`formats`] with a layout rule ([`Layout`]): a core ROM the rule places in pieces of its node is walked through
/// them, and an extension ROM the rule finds inside a node is claimed there (`ngfxe-fw-facade`'s default registry
/// gives the rule of a WD2 core's flash space).
#[must_use]
pub fn formats_with(layout: Layout) -> Vec<Box<dyn Format>> {
    ImageKind::ALL
        .into_iter()
        .map(|k| Box::new(ImageFormat(k, Some(layout))) as Box<dyn Format>)
        .chain([Box::new(ape::ApeImageFormat) as Box<dyn Format>])
        .collect()
}
