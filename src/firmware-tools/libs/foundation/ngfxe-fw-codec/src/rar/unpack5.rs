// SPDX-License-Identifier: MPL-2.0 AND BSD-2-Clause

//! RAR 5's decoder (methods 1–5 of a RAR 5 file header): the LZ77 coder with its Huffman tables, its distance cache
//! and its filters (delta, E8, E8E9, ARM); a member decoded whole into memory, a solid run's history kept across its
//! members.
//!
//! Ported from libarchive's RAR 5 reader (`libarchive/archive_read_support_format_rar5.c`, libarchive 3.8.9; the
//! BSD-2-Clause notice below, which this file keeps): its table parse (`parse_tables`), its block header
//! (`parse_block_header`), its decoding loop (`do_uncompress_block`, `decode_code_length`, `copy_string`, the distance
//! cache), its filters' parse (`parse_filter`, `parse_filter_data`, `is_valid_filter_block_start`) and their runs
//! (`run_delta_filter`, `run_e8e9_filter`, `run_arm_filter`), restated over a whole member's bytes: where libarchive
//! streams through a circular window, this keeps the member's (and a solid run's earlier members') output as the
//! history, and runs every filter over the unfiltered output once the member is decoded — the same bytes, in the order
//! the filters were declared. The decode tables are `huff`'s. Nothing of RARLAB's UnRAR is read or copied here (the
//! licensing note).
//!
//! ```text
//! Copyright (c) 2018 Grzegorz Antoniak (http://antoniak.org)
//! All rights reserved.
//!
//! Redistribution and use in source and binary forms, with or without
//! modification, are permitted provided that the following conditions
//! are met:
//! 1. Redistributions of source code must retain the above copyright
//!    notice, this list of conditions and the following disclaimer.
//! 2. Redistributions in binary form must reproduce the above copyright
//!    notice, this list of conditions and the following disclaimer in the
//!    documentation and/or other materials provided with the distribution.
//!
//! THIS SOFTWARE IS PROVIDED BY THE AUTHOR(S) ``AS IS'' AND ANY EXPRESS OR
//! IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES
//! OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED.
//! IN NO EVENT SHALL THE AUTHOR(S) BE LIABLE FOR ANY DIRECT, INDIRECT,
//! INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT
//! NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
//! DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
//! THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
//! (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF
//! THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
//! ```

use alloc::boxed::Box;
use alloc::vec::Vec;

use super::DecodeError;
use super::huff::{Bits, Table};

/// The bit lengths' code's symbols.
const HUFF_BC: usize = 20;
/// The literals' and lengths' code's symbols.
const HUFF_NC: usize = 306;
/// The distance slots' code's symbols.
const HUFF_DC: usize = 64;
/// The low distance bits' code's symbols.
const HUFF_LDC: usize = 16;
/// The repeated distances' lengths' code's symbols.
const HUFF_RC: usize = 44;
/// Every code's bit lengths, as a block's table lays them.
const HUFF_TABLE_SIZE: usize = HUFF_NC + HUFF_DC + HUFF_LDC + HUFF_RC;

/// The filters RAR 5 declares (libarchive's `FILTER_TYPE`).
const FILTER_DELTA: u32 = 0;
const FILTER_E8: u32 = 1;
const FILTER_E8E9: u32 = 2;
const FILTER_ARM: u32 = 3;

/// The longest block a filter covers.
const FILTER_MAX: usize = 0x40_0000;

/// The four codes a block's table makes.
#[derive(Clone)]
struct Codes {
    ld: Table,
    dd: Table,
    ldd: Table,
    rd: Table,
}

/// A filter declared in the stream, its block's start relative to the member's start.
#[derive(Clone, Copy, Debug)]
struct Filter {
    kind: u32,
    channels: usize,
    start: usize,
    len: usize,
}

/// A block's bits: [`Bits`] with libarchive's guard that a read never starts past the block's `size` bytes.
struct Block<'b> {
    b: Bits<'b>,
    size: usize,
}

impl Block<'_> {
    fn guard(&self) -> Result<(), DecodeError> {
        if self.b.in_addr() >= self.size {
            Err(DecodeError::Data("a block ends early"))
        } else {
            Ok(())
        }
    }

    fn bits16(&self) -> Result<u32, DecodeError> {
        self.guard()?;
        Ok(self.b.peek16())
    }

    fn bits32(&self) -> Result<u32, DecodeError> {
        self.guard()?;
        Ok(self.b.peek32())
    }

    fn take(&mut self, n: u32) -> Result<u32, DecodeError> {
        self.guard()?;
        Ok(self.b.take(n))
    }

    fn symbol(&mut self, t: &Table) -> Result<u16, DecodeError> {
        self.guard()?;
        t.symbol(&mut self.b)
    }
}

/// A block's tables, read at its start (libarchive's `parse_tables`).
fn parse_tables(blk: &mut Block<'_>, p: &[u8]) -> Result<Codes, DecodeError> {
    const ESCAPE: u8 = 15;
    let mut lengths = [0u8; HUFF_BC];
    let mut w = 0usize;
    let mut i = 0usize;
    let mut mask = 0xF0u8;
    let mut shift = 4u32;
    let nibble = |i: &mut usize, mask: &mut u8, shift: &mut u32| -> u8 {
        let v = (p.get(*i).copied().unwrap_or(0) & *mask) >> *shift;
        if *mask == 0x0F {
            *i = i.wrapping_add(1);
        }
        *mask ^= 0xFF;
        *shift ^= 4;
        v
    };
    while w < HUFF_BC {
        if i >= blk.size {
            return Err(DecodeError::Data("truncated Huffman tables"));
        }
        let v = nibble(&mut i, &mut mask, &mut shift);
        if v == ESCAPE {
            let n = nibble(&mut i, &mut mask, &mut shift);
            if n == 0 {
                if let Some(l) = lengths.get_mut(w) {
                    *l = ESCAPE;
                }
                w = w.wrapping_add(1);
            } else {
                for _ in 0..usize::from(n) + 2 {
                    if w >= HUFF_BC {
                        break;
                    }
                    if let Some(l) = lengths.get_mut(w) {
                        *l = 0;
                    }
                    w = w.wrapping_add(1);
                }
            }
        } else {
            if let Some(l) = lengths.get_mut(w) {
                *l = v;
            }
            w = w.wrapping_add(1);
        }
    }
    blk.b.seek(i, shift ^ 4);
    let bd = Table::new(&lengths, 7)?;
    let mut table = [0u8; HUFF_TABLE_SIZE];
    let mut i = 0usize;
    while i < HUFF_TABLE_SIZE {
        let num = blk.symbol(&bd)?;
        if num < 16 {
            if let Some(t) = table.get_mut(i) {
                *t = num as u8;
            }
            i = i.wrapping_add(1);
        } else {
            let n = blk.bits16()?;
            let n = if num == 16 || num == 18 {
                blk.b.skip(3);
                (n >> 13).wrapping_add(3)
            } else {
                blk.b.skip(7);
                (n >> 9).wrapping_add(11)
            };
            let fill = if num < 18 {
                if i == 0 {
                    return Err(DecodeError::Data("a Huffman table repeats a length before the first"));
                }
                table.get(i.wrapping_sub(1)).copied().unwrap_or(0)
            } else {
                0
            };
            for _ in 0..n {
                if i >= HUFF_TABLE_SIZE {
                    break;
                }
                if let Some(t) = table.get_mut(i) {
                    *t = fill;
                }
                i = i.wrapping_add(1);
            }
        }
    }
    let (nc, rest) = table.split_at(HUFF_NC);
    let (dc, rest) = rest.split_at(HUFF_DC);
    let (ldc, rc) = rest.split_at(HUFF_LDC);
    Ok(Codes {
        ld: Table::new(nc, 10)?,
        dd: Table::new(dc, 7)?,
        ldd: Table::new(ldc, 7)?,
        rd: Table::new(rc, 7)?,
    })
}

/// A block's header (libarchive's `parse_block_header`): its flags, its data's size, and the header's length.
fn block_header(p: &[u8]) -> Result<(u8, usize, usize), DecodeError> {
    let flags = *p.first().ok_or(DecodeError::Data("a block header ends early"))?;
    let cksum = *p.get(1).ok_or(DecodeError::Data("a block header ends early"))?;
    let count = usize::from((flags >> 3) & 7);
    if count > 2 {
        return Err(DecodeError::Data(
            "a block header's size field is longer than three bytes",
        ));
    }
    let mut size = 0usize;
    for k in 0..=count {
        size |= usize::from(
            *p.get(k.wrapping_add(2))
                .ok_or(DecodeError::Data("a block header ends early"))?,
        ) << k.wrapping_mul(8);
    }
    let want = 0x5A ^ flags ^ (size as u8) ^ ((size >> 8) as u8) ^ ((size >> 16) as u8);
    if want != cksum {
        return Err(DecodeError::Check("a block header's checksum"));
    }
    Ok((flags, size, 3 + count))
}

/// A match's length from its length code (libarchive's `decode_code_length`).
fn code_length(blk: &mut Block<'_>, code: u16) -> Result<usize, DecodeError> {
    let code = u32::from(code);
    let (lbits, mut length) = if code < 8 {
        (0, 2 + code)
    } else {
        let lbits = (code / 4).wrapping_sub(1);
        (lbits, ((4 | (code & 3)) << lbits).wrapping_add(2))
    };
    if lbits > 0 {
        length = length.wrapping_add(blk.take(lbits)?);
    }
    Ok(length as usize)
}

/// A filter's 1–4 byte number (libarchive's `parse_filter_data`).
fn filter_data(blk: &mut Block<'_>) -> Result<usize, DecodeError> {
    let bytes = blk.take(2)?.wrapping_add(1);
    let mut data = 0usize;
    for i in 0..bytes {
        let byte = blk.bits16()? >> 8;
        data |= (byte as usize) << i.wrapping_mul(8);
        blk.b.skip(8);
    }
    Ok(data)
}

/// RAR 5's decoder over one solid run (module docs).
pub struct Decoder {
    /// The run's output so far, unfiltered: the history matches copy from (cut to the window between members).
    out: Vec<u8>,
    codes: Option<Box<Codes>>,
    dist_cache: [usize; 4],
    last_len: usize,
}

impl Default for Decoder {
    fn default() -> Self {
        Decoder::new()
    }
}

impl Decoder {
    /// A decoder at a run's start.
    #[must_use]
    pub fn new() -> Decoder {
        Decoder {
            out: Vec::new(),
            codes: None,
            dist_cache: [0; 4],
            last_len: 0,
        }
    }

    /// Decodes one member's packed bytes `packed` to its `size` bytes, its matches reaching back at most `window`
    /// bytes; `solid`: the member continues the run (its history, its tables), else the run starts again.
    ///
    /// # Errors
    /// [`DecodeError`] in words: a stream that does not decode, a match beyond the history or the dictionary, a filter
    /// out of its member, a member that decodes to another length.
    pub fn member(&mut self, packed: &[u8], size: usize, solid: bool, window: usize) -> Result<Vec<u8>, DecodeError> {
        if !solid {
            *self = Decoder::new();
        }
        // the history a match can reach: the window before this member's start
        if self.out.len() > window {
            let drop = self.out.len().wrapping_sub(window);
            self.out.drain(..drop);
        }
        let start = self.out.len();
        let end = start.checked_add(size).ok_or(DecodeError::Limit("a member's size"))?;
        self.out
            .try_reserve(size)
            .map_err(|_| DecodeError::Limit("memory for a member"))?;
        let mut filters: Vec<Filter> = Vec::new();
        let mut at = 0usize;
        loop {
            let header = packed
                .get(at..)
                .ok_or(DecodeError::Data("the member's data ends early"))?;
            let (flags, block_size, header_len) = block_header(header)?;
            let data_at = at.wrapping_add(header_len);
            let data = packed
                .get(data_at..data_at.saturating_add(block_size))
                .ok_or(DecodeError::Data("a block runs past the member's data"))?;
            let mut blk = Block {
                b: Bits::new(data),
                size: block_size,
            };
            if flags & 0x80 != 0 {
                self.codes = Some(Box::new(parse_tables(&mut blk, data)?));
            }
            let codes = self
                .codes
                .take()
                .ok_or(DecodeError::Data("a block without tables before any"))?;
            let bit_size = u32::from(flags & 7) + 1;
            let r = self.block(&mut blk, &codes, bit_size, start, end, window, &mut filters);
            self.codes = Some(codes);
            r?;
            at = data_at.wrapping_add(block_size);
            if flags & 0x40 != 0 || at >= packed.len() {
                break;
            }
        }
        if self.out.len() != end {
            return Err(DecodeError::Data(
                "the member decodes to another length than its header states",
            ));
        }
        let raw = self
            .out
            .get(start..end)
            .ok_or(DecodeError::Data("the member's output"))?;
        let mut done = raw.to_vec();
        for f in &filters {
            run_filter(f, raw, &mut done)?;
        }
        Ok(done)
    }

    /// One block's symbols (libarchive's `do_uncompress_block`), the output never past the member's `end`.
    #[allow(clippy::too_many_arguments)]
    fn block(
        &mut self,
        blk: &mut Block<'_>,
        c: &Codes,
        bit_size: u32,
        start: usize,
        end: usize,
        window: usize,
        filters: &mut Vec<Filter>,
    ) -> Result<(), DecodeError> {
        loop {
            let (addr, bit) = (blk.b.in_addr(), blk.b.bit_addr());
            if addr > blk.size.saturating_sub(1) || (addr.wrapping_add(1) == blk.size && bit >= bit_size) {
                return Ok(());
            }
            let num = blk.symbol(&c.ld)?;
            if num < 256 {
                if self.out.len() >= end {
                    return Err(DecodeError::Data("the member decodes past its size"));
                }
                self.out.push(num as u8);
            } else if num >= 262 {
                let mut len = code_length(blk, num.wrapping_sub(262))?;
                let slot = usize::from(blk.symbol(&c.dd)?);
                let (dbits, mut dist) = if slot < 4 {
                    (0u32, 1 + slot)
                } else {
                    let dbits = (slot / 2).wrapping_sub(1) as u32;
                    (dbits, ((2 | (slot & 1)) << dbits).wrapping_add(1))
                };
                if dbits > 0 {
                    if dbits >= 4 {
                        if dbits > 4 {
                            let add = blk.bits32()?;
                            blk.b.skip(dbits.wrapping_sub(4));
                            dist = dist.wrapping_add(((add >> 36u32.wrapping_sub(dbits)) << 4) as usize);
                        }
                        let low = usize::from(blk.symbol(&c.ldd)?);
                        if dist >= (i32::MAX as usize).saturating_sub(low.wrapping_add(1)) {
                            return Err(DecodeError::Data("a distance overflows"));
                        }
                        dist = dist.wrapping_add(low);
                    } else {
                        dist = dist.wrapping_add(blk.take(dbits)? as usize);
                    }
                }
                if dist > 0x100 {
                    len = len.wrapping_add(1);
                    if dist > 0x2000 {
                        len = len.wrapping_add(1);
                        if dist > 0x40000 {
                            len = len.wrapping_add(1);
                        }
                    }
                }
                self.dist_cache = [dist, self.dist_cache[0], self.dist_cache[1], self.dist_cache[2]];
                self.last_len = len;
                self.copy(len, dist, end, window)?;
            } else if num == 256 {
                // a filter, over a block of the member's output still to come
                let block_start = filter_data(blk)?;
                let block_length = filter_data(blk)?;
                let kind = blk.bits16()? >> 13;
                blk.b.skip(3);
                let at = self
                    .out
                    .len()
                    .wrapping_sub(start)
                    .checked_add(block_start)
                    .ok_or(DecodeError::Data("a filter's start"))?;
                let after_last = filters.last().is_none_or(|f| at >= f.start.wrapping_add(f.len));
                if !(4..=FILTER_MAX).contains(&block_length)
                    || kind > FILTER_ARM
                    || !after_last
                    || block_length > window >> 1
                {
                    return Err(DecodeError::Data("an invalid filter"));
                }
                let channels = if kind == FILTER_DELTA {
                    (blk.take(5)? as usize).wrapping_add(1)
                } else {
                    0
                };
                filters.push(Filter {
                    kind,
                    channels,
                    start: at,
                    len: block_length,
                });
            } else if num == 257 {
                if self.last_len != 0 {
                    self.copy(self.last_len, self.dist_cache[0], end, window)?;
                }
            } else {
                // 258..=261: a distance of the cache, moved to its front
                let idx = usize::from(num.wrapping_sub(258));
                if let Some(q) = self.dist_cache.get_mut(..=idx) {
                    q.rotate_right(1);
                }
                let dist = self.dist_cache[0];
                let slot = blk.symbol(&c.rd)?;
                let len = code_length(blk, slot)?;
                self.last_len = len;
                self.copy(len, dist, end, window)?;
            }
        }
    }

    /// `len` bytes copied from `dist` back (libarchive's `copy_string`, an overlapping copy byte by byte).
    fn copy(&mut self, len: usize, dist: usize, end: usize, window: usize) -> Result<(), DecodeError> {
        if dist == 0 || dist > self.out.len() || dist > window {
            return Err(DecodeError::Data("a match reaches before the data's start"));
        }
        if self.out.len().saturating_add(len) > end {
            return Err(DecodeError::Data("the member decodes past its size"));
        }
        for _ in 0..len {
            let byte = self.out.get(self.out.len().wrapping_sub(dist)).copied().unwrap_or(0);
            self.out.push(byte);
        }
        Ok(())
    }
}

/// A filter run over its block of the member's unfiltered output `raw`, its result written into `out` (libarchive's
/// `run_delta_filter`, `run_e8e9_filter`, `run_arm_filter`).
fn run_filter(f: &Filter, raw: &[u8], out: &mut [u8]) -> Result<(), DecodeError> {
    let block = raw
        .get(f.start..f.start.wrapping_add(f.len))
        .ok_or(DecodeError::Data("a filter's block lies past its member's end"))?;
    let dst = out
        .get_mut(f.start..f.start.wrapping_add(f.len))
        .ok_or(DecodeError::Data("a filter's block lies past its member's end"))?;
    let le32 = |at: usize| -> u32 {
        let mut v = [0u8; 4];
        for (k, x) in v.iter_mut().enumerate() {
            *x = block.get(at.wrapping_add(k)).copied().unwrap_or(0);
        }
        u32::from_le_bytes(v)
    };
    match f.kind {
        FILTER_DELTA => {
            let mut src = 0usize;
            for ch in 0..f.channels {
                let mut prev = 0u8;
                let mut dest = ch;
                while dest < f.len {
                    prev = prev.wrapping_sub(block.get(src).copied().unwrap_or(0));
                    if let Some(d) = dst.get_mut(dest) {
                        *d = prev;
                    }
                    src = src.wrapping_add(1);
                    dest = dest.wrapping_add(f.channels);
                }
            }
        }
        FILTER_E8 | FILTER_E8E9 => {
            const FILE_SIZE: u32 = 0x100_0000;
            let mut i = 0usize;
            while i.wrapping_add(4) < f.len {
                let byte = block.get(i).copied().unwrap_or(0);
                i = i.wrapping_add(1);
                if byte == 0xE8 || (f.kind == FILTER_E8E9 && byte == 0xE9) {
                    let offset = (i.wrapping_add(f.start) as u32) % FILE_SIZE;
                    let addr = le32(i);
                    let write = if addr & 0x8000_0000 != 0 {
                        (addr.wrapping_add(offset) & 0x8000_0000 == 0).then(|| addr.wrapping_add(FILE_SIZE))
                    } else {
                        (addr.wrapping_sub(FILE_SIZE) & 0x8000_0000 != 0).then(|| addr.wrapping_sub(offset))
                    };
                    if let (Some(v), Some(d)) = (write, dst.get_mut(i..i.wrapping_add(4))) {
                        d.copy_from_slice(&v.to_le_bytes());
                    }
                    i = i.wrapping_add(4);
                }
            }
        }
        FILTER_ARM => {
            let mut i = 0usize;
            while i.wrapping_add(3) < f.len {
                if block.get(i.wrapping_add(3)).copied() == Some(0xEB) {
                    let mut offset = le32(i) & 0x00FF_FFFF;
                    offset = offset.wrapping_sub((i.wrapping_add(f.start) / 4) as u32);
                    let v = (offset & 0x00FF_FFFF) | 0xEB00_0000;
                    if let Some(d) = dst.get_mut(i..i.wrapping_add(4)) {
                        d.copy_from_slice(&v.to_le_bytes());
                    }
                }
                i = i.wrapping_add(4);
            }
        }
        _ => return Err(DecodeError::Data("a filter RAR 5 does not have")),
    }
    Ok(())
}
