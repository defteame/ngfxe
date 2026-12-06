// SPDX-License-Identifier: MPL-2.0

//! Permanent memory, the privacy boundary: the `.pm` text, the PMM reader and the FileManager reader.
//!
//! From measurements; the reference tools' PMM and FileManager readers are its parity oracles. The page and record
//! reading shares no code with the writer (`ngfxe-fw-write`): the format is implemented twice from its description,
//! not round-tripped.
//!
//! | module | what |
//! |---|---|
//! | [`pmfile`] | the Phoenix `.pm` text (`[area]` sections, `sub = hex` entries), its values held as unit data |
//! | [`geometry`] | the PMM geometry located in a decrypted MCU image on the reader's own anchor: devices, pages, the type directory, the size classes |
//! | [`store`] | the page and record walk over a flat image with the reference PMM reader's findings (`E-…`, `W-…`) |
//! | [`filemanager`] | the FileManager over records 157/158: objects, paths, files (fragments joined), the reference FileManager reader's extraction and compare |
//! | [`format`] | the registry handlers `pm.pm-file` and `pm.pmm-pages` |
//!
//! `no_std + alloc`, host-free, bounded: every read is checked and hostile bytes give findings, never a panic.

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

pub mod filemanager;
pub mod format;
pub mod geometry;
pub mod pmfile;
pub mod store;

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_fw_core::format::Format;

pub use filemanager::{FileManager, Object};
pub use geometry::{Geometry, GeometryError};
pub use pmfile::PmFile;
pub use store::{Scan, Space, scan};

/// This family's FormatIds in one place: what a caller compares a node's format with.
pub mod ids {
    /// The family prefix of every id here.
    pub const FAMILY: &str = "pm";

    pub use crate::format::{PM_FILE, PMM_PAGES};
}

/// This family's formats.
#[must_use]
pub fn formats() -> Vec<Box<dyn Format>> {
    alloc::vec![
        Box::new(format::PmFileFormat) as Box<dyn Format>,
        Box::new(format::PmmPagesFormat),
    ]
}
