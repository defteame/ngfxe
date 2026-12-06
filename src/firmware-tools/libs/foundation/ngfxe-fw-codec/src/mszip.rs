// SPDX-License-Identifier: MPL-2.0

//! MS-CAB MSZIP.
//!
//! Every CFDATA block of an MSZIP folder is `"CK"` + one complete raw DEFLATE stream ending with `BFINAL = 1`
//! (949,432 of 949,432 real blocks). Block *n* inflates with the preceding 32 KiB of folder output as its dictionary.
//! So the decoder state is reset per block while the output window is carried; one continuous inflater
//! would stop after the first block. The CFDATA checksum is the walker's (`CheckKind::CfData`, a warning only);
//! this module decodes.
//!
//! [`MszipDecoder`] streams a folder through a 64 KiB ring, in bounded memory; on 1,180 of 1,180 real folders its
//! output equals a whole-folder decode into one buffer (the corpus trial keeps that decode as its oracle).

use alloc::boxed::Box;
use alloc::vec::Vec;

use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::{DecompressorOxide, decompress};
use ngfxe_fw_core::CodecId;

use crate::deflate::{RING, failure, new_state};
use crate::{CodecError, CodecLimits, zeroed};

/// The CFDATA signature that starts every MSZIP block.
pub const SIGNATURE: [u8; 2] = *b"CK";

/// The most output one MSZIP block may declare (`cbUncomp`).
pub const MAX_BLOCK_OUT: u16 = 32 * 1024;

const CODEC: CodecId = CodecId::MSZIP;

/// An MSZIP folder decoder over a 64 KiB ring (the window carries implicitly).
pub struct MszipDecoder {
    state: Box<DecompressorOxide>,
    ring: Vec<u8>,
    pos: usize,
    produced: u64,
    blocks: u32,
    limit: u64,
}

impl core::fmt::Debug for MszipDecoder {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("MszipDecoder")
            .field("blocks", &self.blocks)
            .field("produced", &self.produced)
            .finish_non_exhaustive()
    }
}

impl MszipDecoder {
    /// A decoder at the start of a folder; the folder's output may not exceed `limits.output`.
    ///
    /// # Errors
    /// [`CodecError::NoMem`] when the ring cannot be allocated.
    pub fn new(limits: &CodecLimits) -> Result<Self, CodecError> {
        Ok(MszipDecoder {
            state: new_state(),
            ring: zeroed(RING)?,
            pos: 0,
            produced: 0,
            blocks: 0,
            limit: limits.output,
        })
    }

    /// Decodes one block (its data starts with `CK`); it must inflate to exactly `uncompressed` bytes, delivered to
    /// `out` in one or two pieces.
    ///
    /// # Errors
    /// [`CodecError::BadSignature`] without `CK`; [`CodecError::Truncated`] when the block's DEFLATE stream is cut
    /// short (no `BFINAL`); [`CodecError::LengthMismatch`] when it inflates to another size;
    /// [`CodecError::OutputLimit`]; [`CodecError::Corrupt`]; whatever `out` returns. The bytes delivered before an
    /// error stay delivered; the error says how many ([`MszipDecoder::produced`]).
    pub fn decode_block(
        &mut self,
        block: &[u8],
        uncompressed: u16,
        out: &mut dyn FnMut(&[u8]) -> Result<(), CodecError>,
    ) -> Result<(), CodecError> {
        let Some(deflate) = block.strip_prefix(&SIGNATURE) else {
            return Err(CodecError::BadSignature { codec: CODEC });
        };
        if uncompressed > MAX_BLOCK_OUT {
            return Err(CodecError::BadParams {
                codec: CODEC,
                what: "cbUncomp above 32 KiB",
            });
        }
        if self.produced.saturating_add(u64::from(uncompressed)) > self.limit {
            return Err(CodecError::OutputLimit {
                codec: CODEC,
                limit: self.limit,
            });
        }
        self.state.init(); // state reset per block; the ring keeps the window
        let want = usize::from(uncompressed);
        let mut got = 0usize;
        let mut used = 0usize;
        loop {
            let rest = deflate.get(used..).unwrap_or_default();
            let (status, consumed, written) = decompress(&mut self.state, rest, &mut self.ring, self.pos, 0);
            used = used.saturating_add(consumed);
            if written > 0 {
                got = got.saturating_add(written);
                if got > want {
                    return Err(CodecError::LengthMismatch {
                        codec: CODEC,
                        expected: u64::from(uncompressed),
                        actual: got as u64,
                    });
                }
                let piece = self
                    .ring
                    .get(self.pos..self.pos.saturating_add(written))
                    .unwrap_or_default();
                out(piece)?;
                self.produced = self.produced.saturating_add(written as u64);
                self.pos = self.pos.wrapping_add(written) & (RING - 1);
            }
            match status {
                TINFLStatus::Done => break,
                TINFLStatus::HasMoreOutput => {}
                s => {
                    return Err(match failure(CODEC, s, used.saturating_add(2), self.produced) {
                        CodecError::Truncated { produced, .. } => CodecError::Truncated {
                            codec: CODEC,
                            produced,
                            expected: self.produced.saturating_add(want.saturating_sub(got) as u64),
                        },
                        other => other,
                    });
                }
            }
        }
        if got != want {
            return Err(CodecError::LengthMismatch {
                codec: CODEC,
                expected: u64::from(uncompressed),
                actual: got as u64,
            });
        }
        self.blocks = self.blocks.saturating_add(1);
        Ok(())
    }

    /// Output bytes so far.
    #[must_use]
    pub fn produced(&self) -> u64 {
        self.produced
    }

    /// Blocks decoded so far.
    #[must_use]
    pub fn blocks(&self) -> u32 {
        self.blocks
    }
}
