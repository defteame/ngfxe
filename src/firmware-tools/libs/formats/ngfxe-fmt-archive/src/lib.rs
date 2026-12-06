// SPDX-License-Identifier: MPL-2.0

//! General archives: zip, CDMA NFP packages (ZipCrypto), 7z, gzip, RAR, the Internet Archive's upload database.
//!
//! The general-purpose archives the firmware library and the data packages use. `no_std + alloc`; every parser is
//! bounded and hostile input yields a typed error, never a panic.
//!
//! | FormatId | what | module |
//! |---|---|---|
//! | `archive.zip` | zip-lite: the end record from the end, zip64, CP437/UTF-8 names, stored and deflated members, each with its listed CRC-32 (`ZipCrc`) | [`zip`] |
//! | `archive.7z` | 7-Zip archives (the 7z-format `.dpc`): probed always, opened with the `sevenz` feature (std); solid blocks as shared streams decoded progressively | [`sevenz`] |
//! | `archive.zip.nfp` | CDMA NFP packages: the listing without a key, ZipCrypto with a user key accepted on fingerprint and check bytes | [`nfp`], [`zipcrypto`] |
//! | `archive.gzip` | gzip files: every member walked and checked (`GzipCrc`), the concatenated output as one entry | [`gzip`] |
//! | `archive.ia-meta` | the Internet Archive's upload database: a leaf-page record carver, the per-file names, sizes and MD5s | [`ia_meta`] |
//! | `archive.rar` | RAR 4 and RAR 5 archives: stored members as windows, compressed members through their solid run's shared stream (RAR 2.9's coder with its PPMd blocks and standard filters; RAR 5's coder and filters), each held to its CRC-32 | [`rar`] |
//!
//! MS-CAB is `installer.mscf` in `ngfxe-fmt-installer`.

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
#[cfg(feature = "sevenz")]
extern crate std;

pub mod gzip;
pub mod ia_meta;
pub mod nfp;
pub mod rar;
pub mod sevenz;
pub mod zip;
pub mod zipcrypto;

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_fw_core::format::Format;

/// This family's FormatIds in one place: what a caller compares a node's format with.
pub mod ids {
    /// The family prefix of every id here.
    pub const FAMILY: &str = "archive";

    pub use crate::gzip::GZIP;
    pub use crate::ia_meta::IA_META;
    pub use crate::nfp::ZIP_NFP;
    pub use crate::rar::RAR;
    pub use crate::sevenz::SEVENZ;
    pub use crate::zip::ZIP;
}

/// This family's formats, in registration order (an NFP package outranks the plain zip it also is by confidence, 85
/// over 80, not by order).
#[must_use]
pub fn formats() -> Vec<Box<dyn Format>> {
    alloc::vec![
        Box::new(zip::ZipFormat),
        Box::new(sevenz::SevenZFormat),
        Box::new(nfp::NfpFormat::new()),
        Box::new(gzip::GzipFormat),
        Box::new(ia_meta::IaMetaFormat),
        Box::new(rar::RarFormat),
    ]
}
