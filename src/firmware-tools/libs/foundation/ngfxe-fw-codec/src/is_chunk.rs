// SPDX-License-Identifier: MPL-2.0

//! InstallShield compressed files.
//!
//! A compressed file is a sequence of chunks, each a `u16le` length and that many bytes of an independent raw DEFLATE
//! stream with a fresh state; every non-final chunk inflates to one fixed size ([`CHUNK_OUT`] from InstallShield 6 on,
//! 10 KiB before: the installer reader's rule), the final one to the rest. All 2,706,148 intact chunks end with
//! `BFINAL` (`CheckKind::IsChunkFinal`) and none needs the NUL byte `unshield` appends, so none is appended. Input
//! bytes after a chunk's final block are reported in [`ChunkReport::trailing`] for the caller to judge.

use alloc::vec::Vec;
use core::ops::Range;

use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::decompress;
use miniz_oxide::inflate::core::inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
use ngfxe_fw_core::CodecId;

use crate::deflate::{failure, new_state};
use crate::{CodecError, reserve};

/// Output bytes of every non-final chunk.
pub const CHUNK_OUT: usize = 32 * 1024;

const CODEC: CodecId = CodecId::IS_CHUNK;

/// What one chunk did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChunkReport {
    /// Output bytes (32,768 for a non-final chunk).
    pub produced: usize,
    /// Input bytes the DEFLATE stream used.
    pub consumed: usize,
    /// Input bytes after the stream's final block.
    pub trailing: usize,
}

/// Inflates one chunk (the bytes after its `u16le` length) with a fresh state, appending its output to `out`.
///
/// # Errors
/// [`CodecError::Truncated`] when the chunk's stream has no final block (an `IsChunkFinal` failure);
/// [`CodecError::LengthMismatch`] when it inflates to more than 32 KiB (the one corrupt real chunk did);
/// [`CodecError::Corrupt`]; [`CodecError::NoMem`].
pub fn inflate_chunk(chunk: &[u8], out: &mut Vec<u8>) -> Result<ChunkReport, CodecError> {
    let start = out.len();
    reserve(out, CHUNK_OUT)?;
    out.resize(start.saturating_add(CHUNK_OUT), 0);
    let mut state = new_state();
    let window = out.get_mut(start..).unwrap_or_default();
    let (status, consumed, written) =
        decompress(&mut state, chunk, window, 0, TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF);
    out.truncate(start.saturating_add(written));
    match status {
        TINFLStatus::Done => Ok(ChunkReport {
            produced: written,
            consumed,
            trailing: chunk.len().saturating_sub(consumed),
        }),
        TINFLStatus::HasMoreOutput => Err(CodecError::LengthMismatch {
            codec: CODEC,
            expected: CHUNK_OUT as u64,
            actual: (CHUNK_OUT + 1) as u64,
        }),
        s => Err(failure(CODEC, s, consumed, written as u64)),
    }
}

/// The chunk data ranges of a compressed stream (`u16le` length + data, repeated to the end of `stream`).
///
/// # Errors
/// [`CodecError::Truncated`] when a length or a chunk runs past the end.
pub fn split_chunks(stream: &[u8]) -> Result<Vec<Range<usize>>, CodecError> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while at < stream.len() {
        let len = match stream.get(at..at.saturating_add(2)) {
            Some(&[a, b]) => usize::from(u16::from_le_bytes([a, b])),
            _ => {
                return Err(CodecError::Truncated {
                    codec: CODEC,
                    produced: at as u64,
                    expected: u64::MAX,
                });
            }
        };
        let data = at.saturating_add(2);
        let end = data.saturating_add(len);
        if end > stream.len() {
            return Err(CodecError::Truncated {
                codec: CODEC,
                produced: at as u64,
                expected: u64::MAX,
            });
        }
        out.try_reserve(1).map_err(|_| CodecError::NoMem { wanted: 1 })?;
        out.push(data..end);
        at = end;
    }
    Ok(out)
}
