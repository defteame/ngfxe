// SPDX-License-Identifier: MPL-2.0

//! Data packages: `.dpc` archives, product INIs and variants, Care XML manifests, DCT-3 flash files, profiles, NFP
//! manifests.
//!
//! What a data package's files mean once the installer formats have produced them, down to the files the emulator's
//! factory takes for one variant (the MCU image container, the PPM, the content package) and the timings of its flash
//! sequence. `no_std + alloc`, no I/O: callers hand in bytes and file names.
//!
//! | FormatId | what | module |
//! |---|---|---|
//! | `dp.dpc` | DPcompactor LZMA-solid archives (`archive.dpc`, `flashfiles.dpc`, …) | [`dpc`] |
//! | `dp.product-type-ini` | `<type_u>.ini`: the flash-file templates and timings | [`manifest`] |
//! | `dp.product-code-ini` | `<code>.ini`: a variant's ids | [`manifest`] |
//! | `dp.vpl`, `dp.signature`, `dp.dcp-config`, `dp.variant-config` | the Care-era XML manifests: a variant's identity and files with their CRC-32s, the signature file (metadata), the DCP's platform declaration | [`care`] |
//! | `dp.dct3-market-ini` | the DCT-3 flash tool's market INI: the MCU file, each market's language pack and profile | [`dct3`] |
//! | `dp.pp.dct3` | the DCT-3 product profile word (eight hex digits) | [`dct3`] |
//! | `dp.flashupdate-ini` | the prommer's update configuration (`[DCT3Files]` among its lists) | [`dct3`] |
//! | `dp.pp`, `dp.ppu` | product profiles and their dictionaries, decoded together | [`profile`] |
//! | `dp.nfp-header`, `dp.nfp-index` | the CDMA NFP manifests (after the user's key), `Password=` never kept | [`nfp`] |
//!
//! The lenient INI reader is [`ini`], the small XML reader [`xml`]; the variant resolver ([`resolve::resolve`]) is a
//! pure function of the two manifests and the product folder's names (a [`resolve::Folder`]).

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

pub mod care;
pub mod dct3;
pub mod dpc;
pub mod ini;
pub mod manifest;
pub mod nfp;
pub mod profile;
pub mod resolve;
pub mod xml;

use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource};
use ngfxe_fw_core::format::{Container, Format};
use ngfxe_fw_core::read::read_all;
use ngfxe_fw_core::{Check, Diagnostic, Error, OpCtx, Source};

/// This family's FormatIds in one place: what a caller compares a node's format with.
pub mod ids {
    /// The family prefix of every id here.
    pub const FAMILY: &str = "dp";

    pub use crate::care::{DCP_CONFIG, SIGNATURE, VARIANT_CONFIG, VPL};
    pub use crate::dct3::{DCT3_MARKET_INI, FLASHUPDATE_INI, PP_DCT3};
    pub use crate::dpc::DPC;
    pub use crate::manifest::{PRODUCT_CODE_INI, PRODUCT_TYPE_INI};
    pub use crate::nfp::{NFP_HEADER, NFP_INDEX};
    pub use crate::profile::{PP, PPU};
}

/// This family's formats, in registration order.
#[must_use]
pub fn formats() -> Vec<Box<dyn Format>> {
    alloc::vec![
        Box::new(dpc::DpcFormat),
        Box::new(manifest::ProductTypeIniFormat),
        Box::new(manifest::ProductCodeIniFormat),
        Box::new(care::VplFormat),
        Box::new(care::SignatureFormat),
        Box::new(care::DcpConfigFormat),
        Box::new(care::VariantConfigFormat),
        Box::new(dct3::MarketIniFormat),
        Box::new(dct3::ProfileWordFormat),
        Box::new(dct3::FlashUpdateIniFormat),
        Box::new(profile::PpFormat),
        Box::new(profile::PpuFormat),
        Box::new(nfp::NfpHeaderFormat),
        Box::new(nfp::NfpIndexFormat),
    ]
}

/// The largest text file read whole: a DCT-3 configuration file, an NFP manifest, a product profile or its dictionary.
pub(crate) const TEXT_MAX: u64 = 1 << 20;

/// The whole of a text file, refused above [`TEXT_MAX`] (`what` names the limit in the refusal).
fn read_text<'a>(src: &'a Source, what: &'static str) -> Result<Cow<'a, [u8]>, Error> {
    read_all(src, TEXT_MAX, what)
}

/// A parsed manifest, configuration or profile as a container: nothing under it, only what its reader found.
#[derive(Debug, Default)]
pub(crate) struct Leaf {
    /// The checks behind its integrity.
    pub(crate) checks: Vec<Check>,
    /// What its reader noticed.
    pub(crate) diags: Vec<Diagnostic>,
}

impl Leaf {
    /// A leaf carrying its reader's diagnostics.
    pub(crate) fn with_diags(diags: Vec<Diagnostic>) -> Leaf {
        Leaf {
            checks: Vec::new(),
            diags,
        }
    }
}

impl Container for Leaf {
    fn entries(&self) -> &[Entry] {
        &[]
    }

    fn open_entry(&self, _i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        Err(Error::NotFound)
    }

    fn checks(&self) -> &[Check] {
        &self.checks
    }

    fn diagnostics(&self) -> &[Diagnostic] {
        &self.diags
    }
}
