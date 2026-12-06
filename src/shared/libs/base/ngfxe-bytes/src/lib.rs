// SPDX-License-Identifier: MPL-2.0

//! Byte sources and readers: `ReadAt` sources, endian reads, hex, Base64, percent-encoding and C number syntax.
//!
//! [`Source`] (`Arc<dyn ReadAt>`) is the IO type of both tracks: random access, immutable, its length known up front,
//! a hole kept apart from written `0xFF` ([`Extent`]), and a [`ReadAt::drive`] hook through which a progressive source
//! decodes under the caller's cancellation, progress and limits ([`DriveCtx`]).
//!
//! - [`Memory`], [`Window`], [`Concat`], [`Sparse`]: sources that need no host and no decoder; [`read_whole`] for a
//!   reader that must hold a source whole.
//! - [`ByteStream`]: bytes read once, in order.
//! - [`endian`]: big- and little-endian reads at fixed offsets, in an order chosen at run time too ([`endian::Order`]),
//!   and a little-endian [`endian::Cursor`].
//! - [`hex`], [`base64`], [`percent`]: hexadecimal, Base64 and percent-encoding, read and written.
//! - [`cnum`]: the C runtime's number syntax as MSVC's runtime reads it (`strtoul`, `strtoull`, `strtol`, `strtod`,
//!   `sscanf`'s `%x` and `%u`; measured). Its `strtod` is the crate's only floating point.
//!
//! Each bit reader stays with its format (RAR's in `ngfxe-fw-codec`, CSN.1's in `ngfxe-gsm`, GIF's LZW in
//! `ngfxe-transcode`).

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

use alloc::borrow::Cow;
use alloc::vec::Vec;

pub mod base64;
pub mod cnum;
pub mod endian;
mod error;
pub mod hex;
pub mod percent;
mod source;
mod stream;

pub use error::IoError;
pub use source::{Concat, Memory, Sparse, SparseExtent, Unreadable, Window};
pub use stream::ByteStream;

/// A shared, immutable, random-access byte source.
pub type Source = alloc::sync::Arc<dyn ReadAt>;

/// `Send` natively, no bound on `wasm32` (browser handles are `!Send`).
#[cfg(not(target_arch = "wasm32"))]
pub trait MaybeSend: Send {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send + ?Sized> MaybeSend for T {}
/// `Send` natively, no bound on `wasm32` (browser handles are `!Send`).
#[cfg(target_arch = "wasm32")]
pub trait MaybeSend {}
#[cfg(target_arch = "wasm32")]
impl<T: ?Sized> MaybeSend for T {}

/// `Send + Sync` natively, no bound on `wasm32`.
#[cfg(not(target_arch = "wasm32"))]
pub trait MaybeSendSync: Send + Sync {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send + Sync + ?Sized> MaybeSendSync for T {}
/// `Send + Sync` natively, no bound on `wasm32`.
#[cfg(target_arch = "wasm32")]
pub trait MaybeSendSync {}
#[cfg(target_arch = "wasm32")]
impl<T: ?Sized> MaybeSendSync for T {}

/// What a read costs; decides block sizes and whether a probe reads the tail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Cost {
    /// Bytes already in memory.
    Memory,
    /// A local host file, a callback or a browser `Blob`.
    Local,
    /// Bytes that must be decoded first (inflate, LZMA, chunks).
    Decode,
}

/// One run of a source: written data, or a hole that reads as `fill` but was never written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Extent {
    /// Data up to `end` (exclusive).
    Data {
        /// End of the run (exclusive).
        end: u64,
    },
    /// A hole up to `end` (exclusive) that reads as `fill`.
    Hole {
        /// End of the run (exclusive).
        end: u64,
        /// The byte a read inside the hole returns (`0xFF` for every flash space).
        fill: u8,
    },
}

impl Extent {
    /// The exclusive end of the run.
    #[must_use]
    pub const fn end(self) -> u64 {
        match self {
            Extent::Data { end } | Extent::Hole { end, .. } => end,
        }
    }
}

/// A stable per-session identity of a source, used as a block-cache key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceUid(pub u64);

/// What a progressive source may ask of the operation that drives it: cancellation, progress, and the limits it is
/// charged against before it allocates. The VFS implements it over `OpCtx`. It has no key lookup: key-gated producers
/// (the NFP packages) take their key from `OpCtx`.
pub trait DriveCtx {
    /// Whether the operation was cancelled; checked at most every 1 MiB of output or per record.
    fn cancelled(&self) -> bool;
    /// Progress of a stage (`"<family>.<step>"`); called wherever `cancelled` is.
    fn progress(&self, stage: &'static str, done: u64, total: u64);
    /// Charges `bytes` to the budget `what` before allocating; refusal is [`IoError::LimitExceeded`].
    ///
    /// # Errors
    /// [`IoError::LimitExceeded`] when the budget would be exceeded.
    fn charge(&self, what: &'static str, bytes: u64) -> Result<(), IoError>;
    /// Returns a charge made with [`DriveCtx::charge`].
    fn release(&self, what: &'static str, bytes: u64);
}

/// A drive context that is never cancelled, reports nothing and charges nothing: the robustness path of a bare
/// `read_at` beyond a progressive source's high-water mark ("Drive").
#[derive(Clone, Copy, Debug, Default)]
pub struct NoDrive;

impl DriveCtx for NoDrive {
    fn cancelled(&self) -> bool {
        false
    }
    fn progress(&self, _stage: &'static str, _done: u64, _total: u64) {}
    fn charge(&self, _what: &'static str, _bytes: u64) -> Result<(), IoError> {
        Ok(())
    }
    fn release(&self, _what: &'static str, _bytes: u64) {}
}

/// A random-access, immutable byte source.
///
/// Guarantees of every implementation: the bytes never change during the source's life; `read_at` takes `&self`
/// and may be called from several threads; a short read happens only at the end of the data and `off >= len`
/// returns `Ok(0)`; `extent_at(off)` returns the maximal run of one kind containing `off`.
pub trait ReadAt: MaybeSendSync {
    /// The final length, known up front for every kind.
    fn len(&self) -> u64;

    /// Whether the source holds no bytes.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Reads up to `buf.len()` bytes at `off`; returns the count, short only at the end of the data.
    ///
    /// # Errors
    /// Whatever the backing store reports ([`IoError`]).
    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError>;

    /// Fills `buf` from `off` or fails with [`IoError::UnexpectedEof`].
    ///
    /// # Errors
    /// [`IoError::UnexpectedEof`] when the source ends first; any error of [`ReadAt::read_at`].
    fn read_exact_at(&self, off: u64, buf: &mut [u8]) -> Result<(), IoError> {
        let wanted = buf.len() as u64;
        let mut done = 0usize;
        while done < buf.len() {
            let at = off.checked_add(done as u64).ok_or(IoError::UnexpectedEof {
                offset: off,
                wanted,
                len: self.len(),
            })?;
            let rest = buf.get_mut(done..).unwrap_or_default();
            let n = self.read_at(at, rest)?;
            if n == 0 {
                return Err(IoError::UnexpectedEof {
                    offset: off,
                    wanted,
                    len: self.len(),
                });
            }
            done = done.saturating_add(n);
        }
        Ok(())
    }

    /// The whole source as a slice, when it is in memory (the zero-copy fast path).
    fn as_slice(&self) -> Option<&[u8]> {
        None
    }

    /// What a read costs.
    fn cost(&self) -> Cost {
        Cost::Memory
    }

    /// The run containing `off`; `off >= len` answers `Data { end: len }`.
    fn extent_at(&self, off: u64) -> Extent {
        let _ = off;
        Extent::Data { end: self.len() }
    }

    /// Makes `[0, upto)` readable, doing the decode work under `cx`; a no-op for random-access kinds.
    ///
    /// # Errors
    /// Cancellation, a refused charge or a decode failure of a progressive source.
    fn drive(&self, upto: u64, cx: &dyn DriveCtx) -> Result<(), IoError> {
        let _ = (upto, cx);
        Ok(())
    }

    /// A stable per-session id used as a block-cache key; `None` for kinds that are never cached.
    fn uid(&self) -> Option<SourceUid> {
        None
    }
}

/// A source's bytes whole: its slice when it is in memory ([`ReadAt::as_slice`], borrowed), else a copy in a buffer
/// allocated fallibly.
///
/// # Errors
/// [`IoError::NoMem`] for a source longer than this host's memory can address or a buffer the allocator refuses; what
/// the source reports.
pub fn read_whole(src: &dyn ReadAt) -> Result<Cow<'_, [u8]>, IoError> {
    if let Some(all) = src.as_slice() {
        return Ok(Cow::Borrowed(all));
    }
    let len = src.len();
    let n = usize::try_from(len).map_err(|_| IoError::NoMem { wanted: len })?;
    let mut out = Vec::new();
    out.try_reserve_exact(n).map_err(|_| IoError::NoMem { wanted: len })?;
    out.resize(n, 0);
    src.read_exact_at(0, &mut out)?;
    Ok(Cow::Owned(out))
}

#[cfg(test)]
mod tests;
