// SPDX-License-Identifier: MPL-2.0

//! Raw DEFLATE over `miniz_oxide` (the adopted `no_std` inflater, exact on 1,180 MSZIP folders and 2.7 M InstallShield
//! chunks), streaming through a 64 KiB ring ([`Inflater`]), and raw DEFLATE held in a source: read whole at open
//! ([`Inflater::read_from`]) and replayed as a progressive stream ([`InflateFactory`]).

mod source;

pub use source::{End, InflateFactory, SourceEnd};

use alloc::boxed::Box;
use alloc::vec::Vec;

use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::inflate_flags::TINFL_FLAG_HAS_MORE_INPUT;
use miniz_oxide::inflate::core::{DecompressorOxide, decompress};
use ngfxe_fw_core::CodecId;

use crate::{CodecError, CodecLimits, zeroed};

/// The size of the streaming ring: a power of two holding more than the 32 KiB DEFLATE window. An [`Inflater`] holds
/// one, so it counts in the working set of every producer that inflates.
pub const RING: usize = 64 * 1024;

/// Compressed input per read: this module's readers, and the producers that feed an [`Inflater`] themselves (the NFP
/// package's decrypting reader).
pub const INPUT_CHUNK: usize = 64 << 10;

/// The codec a raw DEFLATE stream reports (RFC 1951).
const CODEC: CodecId = CodecId::DEFLATE;

/// Maps a failed `miniz_oxide` status.
pub(crate) fn failure(codec: CodecId, status: TINFLStatus, input_offset: usize, produced: u64) -> CodecError {
    match status {
        TINFLStatus::FailedCannotMakeProgress | TINFLStatus::NeedsMoreInput => CodecError::Truncated {
            codec,
            produced,
            expected: u64::MAX,
        },
        _ => CodecError::Corrupt {
            codec,
            input_offset: input_offset as u64,
            produced,
        },
    }
}

/// A fresh decompressor on the heap (the state holds ~10 KB of Huffman tables).
pub(crate) fn new_state() -> Box<DecompressorOxide> {
    Box::default()
}

/// What one [`Inflater::feed`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fed {
    /// Input bytes consumed.
    pub consumed: usize,
    /// Whether the stream ended.
    pub done: bool,
}

/// A streaming DEFLATE decoder over a 64 KiB ring: bounded memory whatever the stream's size, output delivered in
/// pieces through a callback.
pub struct Inflater {
    state: Box<DecompressorOxide>,
    ring: Vec<u8>,
    pos: usize,
    produced: u64,
    limit: u64,
    done: bool,
}

impl core::fmt::Debug for Inflater {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Inflater")
            .field("produced", &self.produced)
            .field("done", &self.done)
            .finish_non_exhaustive()
    }
}

impl Inflater {
    /// A decoder whose total output may not exceed `limits.output`.
    ///
    /// # Errors
    /// [`CodecError::NoMem`] when the ring cannot be allocated.
    pub fn new(limits: &CodecLimits) -> Result<Self, CodecError> {
        Ok(Inflater {
            state: new_state(),
            ring: zeroed(RING)?,
            pos: 0,
            produced: 0,
            limit: limits.output,
            done: false,
        })
    }

    /// Decodes from `input`, delivering output to `out`; `more_input` says whether input follows this slice.
    ///
    /// # Errors
    /// [`CodecError::Truncated`] when the input ends before the stream (and `more_input` is false),
    /// [`CodecError::OutputLimit`], [`CodecError::Corrupt`], or whatever `out` returns.
    pub fn feed(
        &mut self,
        input: &[u8],
        more_input: bool,
        out: &mut dyn FnMut(&[u8]) -> Result<(), CodecError>,
    ) -> Result<Fed, CodecError> {
        let codec = CODEC;
        if self.done {
            return Ok(Fed {
                consumed: 0,
                done: true,
            });
        }
        let flags = if more_input { TINFL_FLAG_HAS_MORE_INPUT } else { 0 };
        let mut used = 0usize;
        loop {
            let rest = input.get(used..).unwrap_or_default();
            let (status, consumed, written) = decompress(&mut self.state, rest, &mut self.ring, self.pos, flags);
            used = used.saturating_add(consumed);
            if written > 0 {
                self.produced = self.produced.saturating_add(written as u64);
                if self.produced > self.limit {
                    return Err(CodecError::OutputLimit {
                        codec,
                        limit: self.limit,
                    });
                }
                let piece = self
                    .ring
                    .get(self.pos..self.pos.saturating_add(written))
                    .unwrap_or_default();
                out(piece)?;
                self.pos = self.pos.wrapping_add(written) & (RING - 1);
            }
            match status {
                TINFLStatus::Done => {
                    self.done = true;
                    return Ok(Fed {
                        consumed: used,
                        done: true,
                    });
                }
                TINFLStatus::HasMoreOutput => {}
                TINFLStatus::NeedsMoreInput => {
                    return Ok(Fed {
                        consumed: used,
                        done: false,
                    });
                }
                s => return Err(failure(codec, s, used, self.produced)),
            }
        }
    }

    /// Output bytes so far.
    #[must_use]
    pub fn produced(&self) -> u64 {
        self.produced
    }

    /// Whether the stream ended.
    #[must_use]
    pub fn is_done(&self) -> bool {
        self.done
    }
}
