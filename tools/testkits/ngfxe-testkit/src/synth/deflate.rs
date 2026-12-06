// SPDX-License-Identifier: MPL-2.0

//! A reference DEFLATE encoder (RFC 1951): stored blocks and fixed-Huffman blocks with LZ77 matches, where a match may
//! reach into a *preset history* — the bytes before the stream, which is how MSZIP blocks reference the previous
//! block's output. Written from the RFC's tables; it shares nothing with `miniz_oxide`, so a decoder bug cannot hide
//! behind an encoder with the same bug.

/// One LZ77 piece.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    /// A literal byte.
    Lit(u8),
    /// A copy of `len` (3..=258) bytes from `dist` (1..=32768) bytes back.
    Copy {
        /// Length.
        len: u16,
        /// Distance.
        dist: u16,
    },
}

/// The largest match distance DEFLATE allows.
pub const WINDOW: usize = 32 * 1024;

const LEN_BASE: [(u16, u8); 29] = [
    (3, 0),
    (4, 0),
    (5, 0),
    (6, 0),
    (7, 0),
    (8, 0),
    (9, 0),
    (10, 0),
    (11, 1),
    (13, 1),
    (15, 1),
    (17, 1),
    (19, 2),
    (23, 2),
    (27, 2),
    (31, 2),
    (35, 3),
    (43, 3),
    (51, 3),
    (59, 3),
    (67, 4),
    (83, 4),
    (99, 4),
    (115, 4),
    (131, 5),
    (163, 5),
    (195, 5),
    (227, 5),
    (258, 0),
];

const DIST_BASE: [(u16, u8); 30] = [
    (1, 0),
    (2, 0),
    (3, 0),
    (4, 0),
    (5, 1),
    (7, 1),
    (9, 2),
    (13, 2),
    (17, 3),
    (25, 3),
    (33, 4),
    (49, 4),
    (65, 5),
    (97, 5),
    (129, 6),
    (193, 6),
    (257, 7),
    (385, 7),
    (513, 8),
    (769, 8),
    (1025, 9),
    (1537, 9),
    (2049, 10),
    (3073, 10),
    (4097, 11),
    (6145, 11),
    (8193, 12),
    (12289, 12),
    (16385, 13),
    (24577, 13),
];

/// An LSB-first bit writer.
#[derive(Debug, Default)]
struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl Bits {
    fn put(&mut self, value: u32, bits: u32) {
        self.acc |= u64::from(value) << self.n;
        self.n += bits;
        while self.n >= 8 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.n -= 8;
        }
    }

    /// A Huffman code, most significant bit first.
    fn code(&mut self, code: u32, len: u32) {
        let mut rev = 0u32;
        for i in 0..len {
            rev |= ((code >> i) & 1) << (len - 1 - i);
        }
        self.put(rev, len);
    }

    fn align(&mut self) {
        if self.n > 0 {
            self.out.push(self.acc as u8);
            self.acc = 0;
            self.n = 0;
        }
    }

    fn finish(mut self) -> Vec<u8> {
        self.align();
        self.out
    }
}

fn lit_len_symbol(bits: &mut Bits, sym: u16) {
    let s = u32::from(sym);
    match sym {
        0..=143 => bits.code(0x30 + s, 8),
        144..=255 => bits.code(0x190 + (s - 144), 9),
        256..=279 => bits.code(s - 256, 7),
        _ => bits.code(0xC0 + (s - 280), 8),
    }
}

fn put_piece(bits: &mut Bits, p: Piece) {
    match p {
        Piece::Lit(b) => lit_len_symbol(bits, u16::from(b)),
        Piece::Copy { len, dist } => {
            // 258 has its own code (285, no extra bits); 227..=257 use 284 with 5 extra bits
            let li = if len == 258 {
                28
            } else {
                LEN_BASE[..28]
                    .iter()
                    .rposition(|&(base, _)| base <= len)
                    .expect("len is 3..=258")
            };
            let (lbase, lextra) = LEN_BASE[li];
            lit_len_symbol(bits, 257 + li as u16);
            bits.put(u32::from(len - lbase), u32::from(lextra));
            let di = DIST_BASE
                .iter()
                .rposition(|&(base, _)| base <= dist)
                .expect("dist is 1..=32768");
            let (dbase, dextra) = DIST_BASE[di];
            bits.code(di as u32, 5);
            bits.put(u32::from(dist - dbase), u32::from(dextra));
        }
    }
}

/// One fixed-Huffman block holding `pieces`, padded to a byte boundary.
#[must_use]
pub fn fixed_block(pieces: &[Piece], last: bool) -> Vec<u8> {
    let mut bits = Bits::default();
    bits.put(u32::from(last), 1);
    bits.put(1, 2); // BTYPE 01: fixed Huffman
    for &p in pieces {
        put_piece(&mut bits, p);
    }
    lit_len_symbol(&mut bits, 256); // end of block
    bits.finish()
}

/// Stored blocks carrying `data` (at most 65,535 bytes each); the last block has `BFINAL` when `last`.
#[must_use]
pub fn stored_blocks(data: &[u8], last: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 5 * (data.len() / 65_535 + 1));
    let mut chunks: Vec<&[u8]> = data.chunks(65_535).collect();
    if chunks.is_empty() {
        chunks.push(&[]);
    }
    let n = chunks.len();
    for (i, c) in chunks.into_iter().enumerate() {
        let mut bits = Bits::default();
        bits.put(u32::from(last && i + 1 == n), 1);
        bits.put(0, 2); // BTYPE 00: stored
        out.extend(bits.finish());
        let len = c.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(c);
    }
    out
}

/// Greedy LZ77 over `data`, matches allowed into `history` (at most the last 32 KiB of it) and into `data` itself.
/// A hash chain of at most `max_chain` candidates per position keeps it fast on test-sized inputs.
#[must_use]
pub fn lz77(history: &[u8], data: &[u8], max_chain: usize) -> Vec<Piece> {
    let h = &history[history.len().saturating_sub(WINDOW)..];
    let buf: Vec<u8> = h.iter().chain(data).copied().collect();
    let start = h.len();
    let hash = |i: usize| -> usize {
        ((usize::from(buf[i]) << 10) ^ (usize::from(buf[i + 1]) << 5) ^ usize::from(buf[i + 2])) & 0x7FFF
    };
    let mut head = vec![usize::MAX; 0x8000];
    let mut prev = vec![usize::MAX; buf.len()];
    let insert = |head: &mut Vec<usize>, prev: &mut Vec<usize>, i: usize| {
        if i + 2 < buf.len() {
            let k = hash(i);
            prev[i] = head[k];
            head[k] = i;
        }
    };
    for i in 0..start {
        insert(&mut head, &mut prev, i);
    }
    let mut out = Vec::new();
    let mut i = start;
    while i < buf.len() {
        let mut best = (0usize, 0usize);
        if i + 2 < buf.len() {
            let mut cand = head[hash(i)];
            let mut steps = 0;
            while cand != usize::MAX && steps < max_chain && i - cand <= WINDOW {
                let max = (buf.len() - i).min(258);
                let mut l = 0;
                while l < max && buf[cand + l] == buf[i + l] {
                    l += 1;
                }
                if l > best.0 {
                    best = (l, i - cand);
                }
                cand = prev[cand];
                steps += 1;
            }
        }
        if best.0 >= 3 {
            out.push(Piece::Copy {
                len: best.0 as u16,
                dist: best.1 as u16,
            });
            for k in i..i + best.0 {
                insert(&mut head, &mut prev, k);
            }
            i += best.0;
        } else {
            out.push(Piece::Lit(buf[i]));
            insert(&mut head, &mut prev, i);
            i += 1;
        }
    }
    out
}

/// A complete raw DEFLATE stream of `data` in one fixed-Huffman final block, matches allowed into `history`.
#[must_use]
pub fn raw_fixed(history: &[u8], data: &[u8]) -> Vec<u8> {
    fixed_block(&lz77(history, data, 64), true)
}

/// Replays `pieces` after `history` (a naive decoder for this module's own tests).
#[must_use]
pub fn replay(history: &[u8], pieces: &[Piece]) -> Vec<u8> {
    let mut buf = history.to_vec();
    for p in pieces {
        match *p {
            Piece::Lit(b) => buf.push(b),
            Piece::Copy { len, dist } => {
                for _ in 0..len {
                    let b = buf[buf.len() - usize::from(dist)];
                    buf.push(b);
                }
            }
        }
    }
    buf.split_off(history.len())
}

#[cfg(test)]
mod tests {
    use super::{Piece, fixed_block, lz77, raw_fixed, replay, stored_blocks};
    use crate::rng::Rng;
    use miniz_oxide::inflate::decompress_to_vec;

    #[test]
    fn fixed_blocks_inflate_to_the_input() {
        let mut r = Rng::seeded(5);
        for n in [0usize, 1, 2, 3, 100, 5000, 70_000] {
            let data = r.text(n);
            let enc = raw_fixed(&[], &data);
            assert_eq!(decompress_to_vec(&enc).unwrap(), data, "n = {n}");
        }
        let noise = r.bytes(40_000);
        assert_eq!(decompress_to_vec(&raw_fixed(&[], &noise)).unwrap(), noise);
    }

    #[test]
    fn every_length_and_distance_code_round_trips() {
        const DISTS: [u16; 31] = [
            1, 2, 3, 4, 5, 8, 9, 16, 17, 32, 33, 64, 65, 128, 129, 256, 257, 512, 513, 1024, 1025, 2048, 2049, 4096,
            4097, 8192, 8193, 16384, 16385, 24577, 32768,
        ];
        let mut pieces = Vec::new();
        let mut r = Rng::seeded(11);
        for _ in 0..33_000 {
            pieces.push(Piece::Lit(r.u8()));
        }
        for (i, len) in (3..=258u16).enumerate() {
            pieces.push(Piece::Copy {
                len,
                dist: DISTS[i % DISTS.len()],
            });
        }
        let expect = replay(&[], &pieces);
        let enc = fixed_block(&pieces, true);
        assert_eq!(decompress_to_vec(&enc).unwrap(), expect);
    }

    #[test]
    fn stored_blocks_round_trip() {
        let data = Rng::seeded(2).bytes(150_000);
        assert_eq!(decompress_to_vec(&stored_blocks(&data, true)).unwrap(), data);
        assert_eq!(decompress_to_vec(&stored_blocks(&[], true)).unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn matches_reach_into_the_history() {
        let history = Rng::seeded(3).text(10_000);
        let data = history[4000..6000].to_vec();
        let pieces = lz77(&history, &data, 64);
        assert!(
            pieces
                .iter()
                .any(|p| matches!(p, Piece::Copy { dist, .. } if usize::from(*dist) > 0))
        );
        assert_eq!(replay(&history, &pieces), data);
    }
}
