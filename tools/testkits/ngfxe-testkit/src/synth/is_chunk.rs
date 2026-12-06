// SPDX-License-Identifier: MPL-2.0

//! InstallShield compressed-file chunk streams: the file split into 32 KiB pieces, each an independent raw DEFLATE
//! stream with its own `BFINAL`, stored as `u16le` length + stream. Validated by: 2,706,148 of 2,706,149 real chunks
//! end with `BFINAL`, non-final chunks inflate to exactly 32,768 bytes.

use super::deflate::{fixed_block, lz77, stored_blocks};

/// Output bytes per chunk (major 6 and later).
pub const CHUNK_OUT: usize = 32 * 1024;
/// Output bytes per chunk below major 6 \[C\] (the 13 InstallShield 5 sets of the DCT-3 corpus).
pub const CHUNK_OUT_V5: usize = 10 * 1024;

/// How each chunk is coded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChunkCoding {
    /// The reference fixed-Huffman encoder.
    Fixed,
    /// Stored blocks.
    Stored,
    /// `miniz_oxide`'s compressor at this level (dynamic Huffman blocks, as real chunks mostly are).
    Miniz(u8),
}

/// The chunk stream of `data`.
///
/// # Panics
/// When a chunk's stream does not fit a `u16` length (it always does for 32 KiB of input).
#[must_use]
pub fn stream(data: &[u8], coding: ChunkCoding) -> Vec<u8> {
    stream_of(data, coding, CHUNK_OUT)
}

/// The chunk stream of `data` in chunks of `chunk_out` output bytes ([`CHUNK_OUT`], or [`CHUNK_OUT_V5`] below
/// major 6).
///
/// # Panics
/// When a chunk's stream does not fit a `u16` length.
#[must_use]
pub fn stream_of(data: &[u8], coding: ChunkCoding, chunk_out: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for chunk in data.chunks(chunk_out) {
        let deflate = match coding {
            ChunkCoding::Fixed => fixed_block(&lz77(&[], chunk, 64), true),
            ChunkCoding::Stored => stored_blocks(chunk, true),
            ChunkCoding::Miniz(level) => miniz_oxide::deflate::compress_to_vec(chunk, level),
        };
        let len = u16::try_from(deflate.len()).expect("a 32 KiB chunk's stream fits u16");
        out.extend_from_slice(&len.to_le_bytes());
        out.extend(deflate);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{ChunkCoding, stream};
    use crate::rng::Rng;

    #[test]
    fn chunks_are_independent_streams() {
        let data = Rng::seeded(8).text(100_000);
        for coding in [ChunkCoding::Fixed, ChunkCoding::Stored, ChunkCoding::Miniz(6)] {
            let s = stream(&data, coding);
            let mut at = 0;
            let mut out = Vec::new();
            while at < s.len() {
                let len = usize::from(u16::from_le_bytes([s[at], s[at + 1]]));
                let chunk = &s[at + 2..at + 2 + len];
                out.extend(miniz_oxide::inflate::decompress_to_vec(chunk).unwrap());
                at += 2 + len;
            }
            assert_eq!(out, data, "{coding:?}");
        }
    }
}
