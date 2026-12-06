// SPDX-License-Identifier: MPL-2.0

//! Bounded decompressors: MSZIP, InstallShield chunks, deflate, LZMA with the exact size, LZX, RAR.
//!
//! The sums and hashes are `ngfxe-digest`'s. Every decoder here is bounded by an explicit output limit and allocates
//! input-sized buffers fallibly (`try_reserve_exact`); none panics on hostile input, byte-scans or guesses.
//!
//! - [`deflate`]: raw DEFLATE over `miniz_oxide`, streamed through a 64 KiB ring or read whole and replayed;
//! - [`gzip`]: gzip's member header and trailer around a raw DEFLATE stream;
//! - [`mszip`]: MS-CAB MSZIP, the decoder reset per block and the 32 KiB window carried;
//! - [`is_chunk`]: InstallShield compressed files, independent raw DEFLATE per chunk, no NUL appended;
//! - [`lzma`]: LZMA-alone for `.dpc`, always with the exact output size;
//! - [`lzx`]: MS-CAB LZX for the InstallShield engine cabinets (feature `lzx`, which links `std`);
//! - [`rar`]: RAR 2.9's and RAR 5's coders (ports of libarchive's readers, their notices kept in the files).
//!
//! A compiled-out codec keeps its entry points and answers [`CodecError::Unsupported`] with the missing feature (`cfg`
//! removes an implementation, never a name).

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
#[cfg(feature = "lzx")]
extern crate std;

pub mod deflate;
mod error;
pub mod gzip;
pub mod is_chunk;
pub mod lzma;
pub mod lzx;
pub mod mszip;
pub mod rar;

pub use error::CodecError;

/// The limits a decode runs under: the most output it may produce and the working set (dictionaries, rings, whole
/// folders) it may allocate, charged before allocating.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodecLimits {
    /// The most output bytes.
    pub output: u64,
    /// The largest working set in bytes.
    pub working_set: u64,
}

impl CodecLimits {
    /// The codec limits of an operation's [`ngfxe_fw_core::Limits`]: output up to the per-node materialisation
    /// limit, working set up to `decoder_working_set`.
    #[must_use]
    pub const fn from_limits(l: &ngfxe_fw_core::Limits) -> Self {
        CodecLimits {
            output: l.node_bytes,
            working_set: l.decoder_working_set,
        }
    }
}

impl Default for CodecLimits {
    fn default() -> Self {
        CodecLimits::from_limits(&ngfxe_fw_core::Limits::desktop())
    }
}

/// Reserves exactly `n` more bytes in `v`, fallibly.
pub(crate) fn reserve(v: &mut alloc::vec::Vec<u8>, n: usize) -> Result<(), CodecError> {
    v.try_reserve_exact(n)
        .map_err(|_| CodecError::NoMem { wanted: n as u64 })
}

/// A zeroed heap buffer of `n` bytes, fallibly.
pub(crate) fn zeroed(n: usize) -> Result<alloc::vec::Vec<u8>, CodecError> {
    let mut v = alloc::vec::Vec::new();
    reserve(&mut v, n)?;
    v.resize(n, 0);
    Ok(v)
}
