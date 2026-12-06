// SPDX-License-Identifier: MPL-2.0

//! Installer formats: PE and NE overlays, Freeman, zip self-extractors, Wise, InstallShield launchers and cabinets,
//! MS-CAB.
//!
//! The installers Nokia shipped its data packages in, read as data and never executed, down to the files of the
//! InstallShield set. `no_std + alloc`; every parser is bounded (limits refuse, never truncate), and hostile input
//! yields a typed error, never a panic.
//!
//! | FormatId | what | module |
//! |---|---|---|
//! | `installer.pe` | a PE image; the `@overlay` view | [`pe`] |
//! | `installer.ne` | a 16-bit NE executable: its image end and the `@overlay` view | [`ne`] |
//! | `installer.freeman` | the DCT-3 Freeman installers (NE and PE builds): the package's files by its table, `GzipCrc` | [`freeman`] |
//! | `installer.winzip-sfx`, `installer.ne-zip-sfx` | zip self-extractors: the `@zip` view (the `_winzip_` section or the overlay), the WinZip settings | [`winzip`] |
//! | `installer.wise` | Wise installers: the overlay's DEFLATE streams, each CRC-32-checked (`WiseCrc`) | [`wise`] |
//! | `installer.pftw4` | family A: `u32 L` + settings blob + MS-CAB (1,194 archive packages) | [`pftw`] |
//! | `installer.is-plain`, `installer.is-plainw` | families B, B′: the plain record chains (710 + 6) | [`plain`] |
//! | `installer.mscf` | MS-CAB: MSZIP, stored, LZX (feature `lzx`), checksums, salvage | [`mscf`] |
//! | `installer.isc` | the InstallShield set behind `@is` (a [`SetFormat`]; the major-5 layout's 10 KiB chunks too) | [`isc`] |
//! | `installer.isc-volume` | a lone `ISc(` volume | [`isc`] |
//!
//! A path through a family-A package reads `pkg.exe!/@overlay!/Disk1/@is/<IS dir>/<file>`; the cabinet's members are
//! windows of one decoded folder (a shared stream), the set's files are chunk-indexed.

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
#![cfg_attr(
    target_arch = "wasm32",
    expect(
        clippy::arc_with_non_send_sync,
        reason = "one pointer type on both targets; browser handles are !Send"
    )
)]

extern crate alloc;

pub mod freeman;
pub mod isc;
pub mod mscf;
pub mod ne;
pub mod pe;
pub mod pftw;
pub mod plain;
mod read;
pub mod winzip;
pub mod wise;

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_fw_core::format::{Format, SetFormat};

pub use isc::IsCabinet;
pub use mscf::Cabinet;

/// This family's FormatIds in one place, the set format's (`ISC`) among them: what a caller compares a node's format
/// with.
pub mod ids {
    /// The family prefix of every id here.
    pub const FAMILY: &str = "installer";

    pub use crate::freeman::FREEMAN;
    pub use crate::isc::{ISC, ISC_VOLUME};
    pub use crate::mscf::MSCF;
    pub use crate::ne::NE;
    pub use crate::pe::PE;
    pub use crate::pftw::PFTW4;
    pub use crate::plain::{IS_PLAIN, IS_PLAINW};
    pub use crate::winzip::{NE_ZIP_SFX, WINZIP_SFX};
    pub use crate::wise::WISE;
}

/// This family's formats, in registration order: the launcher families before the cabinet, so that a family-A overlay
/// is read by its structural rule and never as "the first MSCF".
#[must_use]
pub fn formats() -> Vec<Box<dyn Format>> {
    alloc::vec![
        Box::new(pe::PeFormat),
        Box::new(ne::NeFormat),
        Box::new(freeman::FreemanFormat),
        Box::new(winzip::WinzipSfxFormat),
        Box::new(winzip::NeZipSfxFormat),
        Box::new(wise::WiseFormat),
        Box::new(pftw::PftwFormat),
        Box::new(plain::PlainFormat(plain::Charset::Ansi)),
        Box::new(plain::PlainFormat(plain::Charset::Wide)),
        Box::new(mscf::MscfFormat),
        Box::new(isc::IscVolumeFormat),
    ]
}

/// This family's set formats: the InstallShield set (`@is`).
#[must_use]
pub fn set_formats() -> Vec<Box<dyn SetFormat>> {
    alloc::vec![Box::new(isc::IscSetFormat)]
}
