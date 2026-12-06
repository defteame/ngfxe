// SPDX-License-Identifier: MPL-2.0

//! PPM/UCP packages over their placements, and their chunks.
//!
//! From measurements: the language pack and the content package, one PPM grammar in both byte orders, as a data package
//! ships it (the window a Phoenix container's `@flash:cpu` view flattens to) and as a die holds it (the window at the
//! MCU header's `+0x8C`, its erased tail after the terminator). `no_std + alloc`, bounded, never panicking on hostile
//! input; the chunk bodies (text, fonts, tones, animations) are not decoded.
//!
//! DCT-3 language packs are the same v0 big-endian window: a FIASCO file's `@window` view (`ngfxe-fmt-phoenix`)
//! starts with `PPM\0`, the banner is the DCT-3 version block (`V  5.31\n08-03-02\n<type>\n(c) NMP.`, padded with NUL
//! and `0xFF`) and the letter follows at `+0x28`. On the DCT-3 collection every language pack's window parses so, and
//! all 11,573 chunk sums of its 1,685 PPM windows (the DCT-4 packages' among them) are good. A DCT-3 pack's base (its
//! CPU address) is the product's own: 16 values from `0x2B0000` to `0x530000`, none at `0x3D0000`, so no single base
//! may be assumed \[C\].
//!
//! | module | what |
//! |---|---|
//! | [`model`] | the header (v0/v1, `PPM\0`/`PPMV`/`\0MPP`), the chunk walk to `DUMFILE`, sub-entries, chunk sums |
//! | [`fman`] | a UCP's content list (`FMAN`): paths, names, data, types, attributes, the FileManager CRC |
//! | [`format`] | the registry handlers `ppm.window` and `ppm.window.le` |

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

pub mod fman;
pub mod format;
pub mod model;

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_fw_core::Endian;
use ngfxe_fw_core::format::Format;

pub use model::{Chunk, Header, Ppm, PpmError, Sub};

/// This family's FormatIds in one place: what a caller compares a node's format with.
pub mod ids {
    /// The family prefix of every id here.
    pub const FAMILY: &str = "ppm";

    pub use crate::format::{PPM_WINDOW, PPM_WINDOW_LE};
}

/// This family's formats.
#[must_use]
pub fn formats() -> Vec<Box<dyn Format>> {
    alloc::vec![
        Box::new(format::PpmFormat(Endian::Big)) as Box<dyn Format>,
        Box::new(format::PpmFormat(Endian::Little)),
    ]
}
