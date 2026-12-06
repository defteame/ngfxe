// SPDX-License-Identifier: MPL-2.0 AND BSD-2-Clause

//! RAR 2.9's decoder (the methods `0x31`–`0x35` of a RAR 4 file header whose coder version is 29 or 36): the LZ77
//! coder with its four Huffman codes, the PPMd blocks it switches into, and the RarVM's standard filters, recognised
//! by their programs' fingerprints and run natively (E8, E8E9, delta, RGB, audio) — no virtual machine; a member
//! decoded whole into memory, a solid run's history, codes, model and filters kept across its members.
//!
//! Ported from libarchive's RAR reader (`libarchive/archive_read_support_format_rar.c`, libarchive 3.8.9; the
//! BSD-2-Clause notice below, which this file keeps): its codes' parse (`parse_codes`), its decoding loop (`expand`,
//! `read_data_compressed`'s PPMd branch), its filters' parse (`read_filter`, `parse_filter`, `compile_program`,
//! `membr_next_rarvm_number`) and runs (`run_filters`, `execute_filter`, `execute_filter_e8`, `_delta`, `_rgb`,
//! `_audio`), over the same 256 KiB of VM memory; restated over a whole member: the stream decoded to its end, then
//! each filter run over its block of the unfiltered output, in the order the stream declared them. Its Huffman codes
//! decode through `huff`'s canonical tables, its PPMd blocks through `ppmd7`. Where libarchive keeps a member's codes,
//! offsets and filter programs across non-solid members, this starts each non-solid member afresh; where libarchive
//! refuses a solid member, this continues the run (its window, codes, model and programs). Nothing of RARLAB's UnRAR is
//! read or copied here (the licensing note).
//!
//! ```text
//! Copyright (c) 2003-2007 Tim Kientzle
//! Copyright (c) 2011 Andres Mejia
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
use alloc::vec;
use alloc::vec::Vec;

use super::DecodeError;
use super::huff::{Bits, Table};
use super::ppmd7::{ByteIn, Ppmd7, RangeDec};

const MAINCODE_SIZE: usize = 299;
const OFFSETCODE_SIZE: usize = 60;
const LOWOFFSETCODE_SIZE: usize = 17;
const LENGTHCODE_SIZE: usize = 28;
const HUFFMAN_TABLE_SIZE: usize = MAINCODE_SIZE + OFFSETCODE_SIZE + LOWOFFSETCODE_SIZE + LENGTHCODE_SIZE;
/// The bit lengths' code's symbols.
const MAX_SYMBOLS: usize = 20;

/// The history kept across a solid run's members: RAR 2.9's largest dictionary.
const DICTIONARY_MAX: usize = 0x40_0000;

const VM_MEMORY_SIZE: usize = 0x4_0000;
const PROGRAM_WORK_SIZE: usize = 0x3_C000;
const PROGRAM_SYSTEM_GLOBAL_SIZE: usize = 0x40;
const PROGRAM_USER_GLOBAL_SIZE: usize = 0x2000 - PROGRAM_SYSTEM_GLOBAL_SIZE;
/// The most filter programs a stream declares.
const PROGRAMS_MAX: usize = 1024;
/// The most filters waiting at once.
const FILTERS_MAX: usize = 8192;

/// The standard filters' programs, by their fingerprints (the program's CRC-32 with its length above it).
const FP_DELTA: u64 = 0x1D_0E06_077D;
const FP_E8: u64 = 0x35_AD57_6887;
const FP_E8E9: u64 = 0x39_3CD7_E57E;
const FP_RGB: u64 = 0x95_1C2C_5DC8;
const FP_AUDIO: u64 = 0xD8_BC85_E701;

const LENGTH_BASES: [u8; 28] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 14, 16, 20, 24, 28, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224,
];
const LENGTH_BITS: [u8; 28] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5,
];
const OFFSET_BASES: [u32; 60] = [
    0, 1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128, 192, 256, 384, 512, 768, 1024, 1536, 2048, 3072, 4096, 6144,
    8192, 12288, 16384, 24576, 32768, 49152, 65536, 98304, 131_072, 196_608, 262_144, 327_680, 393_216, 458_752,
    524_288, 589_824, 655_360, 720_896, 786_432, 851_968, 917_504, 983_040, 1_048_576, 1_310_720, 1_572_864, 1_835_008,
    2_097_152, 2_359_296, 2_621_440, 2_883_584, 3_145_728, 3_407_872, 3_670_016, 3_932_160,
];
const OFFSET_BITS: [u8; 60] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13, 14, 14, 15, 15,
    16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 18, 18, 18, 18, 18, 18, 18, 18, 18, 18, 18, 18,
];
const SHORT_BASES: [u8; 8] = [0, 4, 8, 16, 32, 64, 128, 192];
const SHORT_BITS: [u8; 8] = [2, 2, 3, 4, 5, 6, 6, 6];

/// The four codes a table read makes.
struct Codes {
    main: Table,
    offset: Table,
    lowoffset: Table,
    length: Table,
}

/// A filter program the stream declared: its fingerprint, how often used, its last block's length.
#[derive(Clone, Copy)]
struct Program {
    fingerprint: u64,
    usage: u32,
    old_length: u32,
}

/// A filter waiting for its block: its program, its registers, its block (a place in the run's output).
#[derive(Clone, Copy)]
struct Filter {
    fingerprint: u64,
    registers: [u32; 8],
    start: u64,
    length: u32,
}

/// The bytes a filter's record carries, read bit by bit (libarchive's `memory_bit_reader`): zeros past the end.
struct MemBits<'b> {
    bytes: &'b [u8],
    at: usize,
    bits: u64,
    avail: u32,
    eof: bool,
}

impl MemBits<'_> {
    fn bits(&mut self, n: u32) -> u32 {
        while self.avail < n && self.at < self.bytes.len() {
            self.bits = (self.bits << 8) | u64::from(self.bytes.get(self.at).copied().unwrap_or(0));
            self.at = self.at.wrapping_add(1);
            self.avail = self.avail.wrapping_add(8);
        }
        if n > self.avail {
            self.eof = true;
            return 0;
        }
        self.avail = self.avail.wrapping_sub(n);
        ((self.bits >> self.avail) & (1u64 << n).wrapping_sub(1)) as u32
    }

    /// `membr_next_rarvm_number`.
    fn number(&mut self) -> u32 {
        match self.bits(2) {
            0 => self.bits(4),
            1 => {
                let v = self.bits(8);
                if v >= 16 {
                    v
                } else {
                    0xFFFF_FF00 | (v << 4) | self.bits(4)
                }
            }
            2 => self.bits(16),
            _ => self.bits(32),
        }
    }
}

/// The stream's bytes as PPMd's range decoder reads them: eight bits at a time from the bit reader.
struct PpmdIn<'a, 'b> {
    b: &'a mut Bits<'b>,
}

impl ByteIn for PpmdIn<'_, '_> {
    fn byte(&mut self) -> u8 {
        self.b.take(8) as u8
    }
}

/// RAR 2.9's decoder over one solid run (module docs).
pub struct Decoder {
    /// The run's output so far, unfiltered (its first `base` bytes dropped: the history is the dictionary).
    out: Vec<u8>,
    /// The run's position of `out[0]`.
    base: u64,
    codes: Option<Box<Codes>>,
    lengthtable: [u8; HUFFMAN_TABLE_SIZE],
    oldoffset: [u32; 4],
    lastoffset: u32,
    lastlength: u32,
    lastlowoffset: u32,
    numlowoffsetrepeats: u32,
    start_new_table: bool,
    is_ppmd_block: bool,
    ppmd: Option<Box<Ppmd7>>,
    range: Option<RangeDec>,
    ppmd_escape: u8,
    /// The PPMd model's memory the stream last asked for (`dictionary_size`).
    ppmd_size: u32,
    programs: Vec<Program>,
    filters: Vec<Filter>,
    last_filter: usize,
    vm: Vec<u8>,
    /// The most memory a PPMd model may take (the caller's limit).
    ppmd_max: u64,
}

impl Decoder {
    /// A decoder at a run's start, its PPMd models at most `ppmd_max` bytes.
    #[must_use]
    pub fn new(ppmd_max: u64) -> Decoder {
        Decoder {
            out: Vec::new(),
            base: 0,
            codes: None,
            lengthtable: [0; HUFFMAN_TABLE_SIZE],
            oldoffset: [0; 4],
            lastoffset: 0,
            lastlength: 0,
            lastlowoffset: 0,
            numlowoffsetrepeats: 0,
            start_new_table: true,
            is_ppmd_block: false,
            ppmd: None,
            range: None,
            ppmd_escape: 2,
            ppmd_size: 0,
            programs: Vec::new(),
            filters: Vec::new(),
            last_filter: 0,
            vm: Vec::new(),
            ppmd_max,
        }
    }

    /// The run's position of the next byte decoded.
    fn position(&self) -> u64 {
        self.base.wrapping_add(self.out.len() as u64)
    }

    /// Decodes one member's packed bytes `packed` to its `size` bytes; `solid`: the member continues the run, else the
    /// run starts again.
    ///
    /// # Errors
    /// [`DecodeError`] in words: a stream that does not decode, a match beyond the history, a filter this reader does
    /// not run or outside its member, a member that decodes to another length.
    pub fn member(&mut self, packed: &[u8], size: u64, solid: bool) -> Result<Vec<u8>, DecodeError> {
        if !solid {
            *self = Decoder::new(self.ppmd_max);
        } else {
            // a member after one that ended in a PPMd block reads its tables again: the range coder ended with it
            if self.is_ppmd_block {
                self.start_new_table = true;
            }
            if self.out.len() > DICTIONARY_MAX {
                let drop = self.out.len().wrapping_sub(DICTIONARY_MAX);
                self.out.drain(..drop);
                self.base = self.base.wrapping_add(drop as u64);
            }
        }
        let start = self.position();
        let end = start.checked_add(size).ok_or(DecodeError::Limit("a member's size"))?;
        let want = usize::try_from(size).map_err(|_| DecodeError::Limit("a member's size"))?;
        self.out
            .try_reserve(want)
            .map_err(|_| DecodeError::Limit("memory for a member"))?;
        let mut b = Bits::new(packed);
        self.decode(&mut b, end)?;
        if self.position() != end {
            return Err(DecodeError::Data(
                "the member decodes to another length than its header states",
            ));
        }
        self.output(start, end)
    }

    /// The stream's symbols to the member's end `end` (libarchive's `expand` and `read_data_compressed`).
    fn decode(&mut self, b: &mut Bits<'_>, end: u64) -> Result<(), DecodeError> {
        loop {
            b.check()?;
            if self.start_new_table {
                self.parse_codes(b)?;
            }
            if self.is_ppmd_block {
                if self.position() >= end {
                    return Ok(());
                }
                if !self.ppmd_symbol(b, end)? {
                    return Ok(());
                }
                continue;
            }
            // the member's bytes are all here and its stream spent: no end marker follows
            if self.position() >= end && b.in_addr() >= b.len() {
                return Ok(());
            }
            let codes = self.codes.take().ok_or(DecodeError::Data("a block without tables"))?;
            let r = self.lz_symbol(b, &codes, end);
            if self.codes.is_none() {
                self.codes = Some(codes);
            }
            if !r? {
                return Ok(());
            }
        }
    }

    /// One LZ symbol (libarchive's `expand`); `false` at the member's end marker.
    fn lz_symbol(&mut self, b: &mut Bits<'_>, c: &Codes, end: u64) -> Result<bool, DecodeError> {
        let symbol = c.main.symbol(b)?;
        let (offs, len) = if symbol < 256 {
            self.literal(symbol as u8, end)?;
            return Ok(true);
        } else if symbol == 256 {
            let newfile = b.take(1) == 0;
            if newfile {
                self.start_new_table = b.take(1) != 0;
                return Ok(false);
            }
            self.start_new_table = true;
            return Ok(true);
        } else if symbol == 257 {
            self.read_filter(b)?;
            return Ok(true);
        } else if symbol == 258 {
            if self.lastlength == 0 {
                return Ok(true);
            }
            (self.lastoffset, self.lastlength)
        } else if symbol <= 262 {
            let idx = usize::from(symbol.wrapping_sub(259));
            let offs = self.oldoffset.get(idx).copied().unwrap_or(0);
            let lensym = usize::from(c.length.symbol(b)?);
            let (base, bits) = LENGTH_BASES
                .get(lensym)
                .zip(LENGTH_BITS.get(lensym))
                .ok_or(DecodeError::Data("a length symbol out of range"))?;
            let len = u32::from(*base).wrapping_add(2).wrapping_add(b.take(u32::from(*bits)));
            if let Some(q) = self.oldoffset.get_mut(..=idx) {
                q.rotate_right(1);
            }
            self.oldoffset[0] = offs;
            (offs, len)
        } else if symbol <= 270 {
            let k = usize::from(symbol.wrapping_sub(263));
            let (base, bits) = SHORT_BASES
                .get(k)
                .zip(SHORT_BITS.get(k))
                .ok_or(DecodeError::Data("a short offset out of range"))?;
            let offs = u32::from(*base).wrapping_add(1).wrapping_add(b.take(u32::from(*bits)));
            self.oldoffset.rotate_right(1);
            self.oldoffset[0] = offs;
            (offs, 2)
        } else {
            let k = usize::from(symbol.wrapping_sub(271));
            let (base, bits) = LENGTH_BASES
                .get(k)
                .zip(LENGTH_BITS.get(k))
                .ok_or(DecodeError::Data("a length symbol out of range"))?;
            let mut len = u32::from(*base).wrapping_add(3).wrapping_add(b.take(u32::from(*bits)));
            let offsym = usize::from(c.offset.symbol(b)?);
            let (obase, obits) = OFFSET_BASES
                .get(offsym)
                .zip(OFFSET_BITS.get(offsym))
                .ok_or(DecodeError::Data("an offset symbol out of range"))?;
            let mut offs = obase.wrapping_add(1);
            let obits = u32::from(*obits);
            if obits > 0 {
                if offsym > 9 {
                    if obits > 4 {
                        offs = offs.wrapping_add(b.take(obits.wrapping_sub(4)) << 4);
                    }
                    if self.numlowoffsetrepeats > 0 {
                        self.numlowoffsetrepeats = self.numlowoffsetrepeats.wrapping_sub(1);
                        offs = offs.wrapping_add(self.lastlowoffset);
                    } else {
                        let low = u32::from(c.lowoffset.symbol(b)?);
                        if low == 16 {
                            self.numlowoffsetrepeats = 15;
                            offs = offs.wrapping_add(self.lastlowoffset);
                        } else {
                            offs = offs.wrapping_add(low);
                            self.lastlowoffset = low;
                        }
                    }
                } else {
                    offs = offs.wrapping_add(b.take(obits));
                }
            }
            if offs >= 0x40000 {
                len = len.wrapping_add(1);
            }
            if offs >= 0x2000 {
                len = len.wrapping_add(1);
            }
            self.oldoffset.rotate_right(1);
            self.oldoffset[0] = offs;
            (offs, len)
        };
        self.lastoffset = offs;
        self.lastlength = len;
        self.copy(offs, len, end)?;
        Ok(true)
    }

    /// One PPMd symbol and what its escape codes ask (libarchive's `read_data_compressed`); `false` at the end of the
    /// PPMd data.
    fn ppmd_symbol(&mut self, b: &mut Bits<'_>, end: u64) -> Result<bool, DecodeError> {
        let sym = self.ppmd_next(b)?;
        if sym != self.ppmd_escape {
            self.literal(sym, end)?;
            return Ok(true);
        }
        match self.ppmd_next(b)? {
            0 => self.start_new_table = true,
            2 => return Ok(false),
            // a filter's record, its bytes the model's symbols (where libarchive's reader stops: "Parsing filters is
            // unsupported")
            3 => self.read_filter_ppmd(b)?,
            4 => {
                let mut offs = 0u32;
                for _ in 0..3 {
                    offs = (offs << 8) | u32::from(self.ppmd_next(b)?);
                }
                let len = u32::from(self.ppmd_next(b)?);
                self.copy(offs.wrapping_add(2), len.wrapping_add(32), end)?;
            }
            5 => {
                let len = u32::from(self.ppmd_next(b)?);
                self.copy(1, len + 4, end)?;
            }
            _ => self.literal(sym, end)?,
        }
        Ok(true)
    }

    /// The PPMd model's next symbol.
    fn ppmd_next(&mut self, b: &mut Bits<'_>) -> Result<u8, DecodeError> {
        b.check()?;
        let (Some(model), Some(rc)) = (self.ppmd.as_mut(), self.range.as_mut()) else {
            return Err(DecodeError::Data("a PPMd block without its model"));
        };
        model
            .decode(rc, &mut PpmdIn { b })?
            .ok_or(DecodeError::Data("an invalid PPMd symbol"))
    }

    /// The codes at a table's start (libarchive's `parse_codes`): a PPMd block's parameters, or the LZ codes.
    fn parse_codes(&mut self, b: &mut Bits<'_>) -> Result<(), DecodeError> {
        self.codes = None;
        b.align();
        self.is_ppmd_block = b.take(1) != 0;
        if self.is_ppmd_block {
            self.parse_ppmd(b)?;
        } else {
            self.parse_lz(b)?;
        }
        self.start_new_table = false;
        Ok(())
    }

    /// A PPMd block's parameters: a new model, or the model continued with a new range decoder.
    fn parse_ppmd(&mut self, b: &mut Bits<'_>) -> Result<(), DecodeError> {
        {
            let flags = b.take(7);
            if flags & 0x20 != 0 {
                self.ppmd_size = b.take(8).wrapping_add(1) << 20;
            }
            let carried = self.ppmd.as_ref().map_or(0, |m| m.init_esc());
            let mut esc = None;
            if flags & 0x40 != 0 {
                let e = b.take(8) as u8;
                self.ppmd_escape = e;
                esc = Some(e);
                if let Some(m) = self.ppmd.as_mut() {
                    m.set_init_esc(e);
                }
            } else {
                self.ppmd_escape = 2;
            }
            if flags & 0x20 != 0 {
                let mut max_order = (flags & 0x1F).wrapping_add(1);
                if max_order > 16 {
                    max_order = max_order.wrapping_sub(16).wrapping_mul(3).wrapping_add(16);
                }
                if max_order == 1 {
                    return Err(DecodeError::Data("a PPMd block of order one"));
                }
                if self.ppmd_size == 0 {
                    return Err(DecodeError::Data("a PPMd block of no memory"));
                }
                if u64::from(self.ppmd_size) > self.ppmd_max {
                    return Err(DecodeError::Limit("a PPMd model's memory"));
                }
                self.ppmd = None;
                let init_esc = esc.map_or(carried, u32::from);
                self.ppmd = Some(Ppmd7::new(self.ppmd_size, max_order, init_esc)?);
            } else if self.ppmd.is_none() {
                return Err(DecodeError::Data("a PPMd block that continues no model"));
            }
            self.range = Some(RangeDec::new(&mut PpmdIn { b })?);
        }
        Ok(())
    }

    /// The LZ codes, read as their lengths' changes against the last table's.
    fn parse_lz(&mut self, b: &mut Bits<'_>) -> Result<(), DecodeError> {
        {
            self.lastlowoffset = 0;
            self.numlowoffsetrepeats = 0;
            if b.take(1) == 0 {
                self.lengthtable = [0; HUFFMAN_TABLE_SIZE];
            }
            let mut bitlengths = [0u8; MAX_SYMBOLS];
            let mut i = 0usize;
            while i < MAX_SYMBOLS {
                let l = b.take(4) as u8;
                if let Some(x) = bitlengths.get_mut(i) {
                    *x = l;
                }
                i = i.wrapping_add(1);
                if l == 0xF {
                    let zeros = b.take(4) as usize;
                    if zeros > 0 {
                        i = i.wrapping_sub(1);
                        for _ in 0..zeros.wrapping_add(2) {
                            if i >= MAX_SYMBOLS {
                                break;
                            }
                            if let Some(x) = bitlengths.get_mut(i) {
                                *x = 0;
                            }
                            i = i.wrapping_add(1);
                        }
                    }
                }
            }
            let pre = Table::new(&bitlengths, 7)?;
            let mut i = 0usize;
            while i < HUFFMAN_TABLE_SIZE {
                b.check()?;
                let val = pre.symbol(b)?;
                if val < 16 {
                    if let Some(x) = self.lengthtable.get_mut(i) {
                        *x = x.wrapping_add(val as u8) & 0xF;
                    }
                    i = i.wrapping_add(1);
                } else {
                    let n = if val == 16 || val == 18 {
                        b.take(3).wrapping_add(3)
                    } else {
                        b.take(7).wrapping_add(11)
                    };
                    let fill = if val < 18 {
                        if i == 0 {
                            return Err(DecodeError::Data("a Huffman table repeats a length before the first"));
                        }
                        self.lengthtable.get(i.wrapping_sub(1)).copied().unwrap_or(0)
                    } else {
                        0
                    };
                    for _ in 0..n {
                        if i >= HUFFMAN_TABLE_SIZE {
                            break;
                        }
                        if let Some(x) = self.lengthtable.get_mut(i) {
                            *x = fill;
                        }
                        i = i.wrapping_add(1);
                    }
                }
            }
            let (main, rest) = self.lengthtable.split_at(MAINCODE_SIZE);
            let (offset, rest) = rest.split_at(OFFSETCODE_SIZE);
            let (lowoffset, length) = rest.split_at(LOWOFFSETCODE_SIZE);
            self.codes = Some(Box::new(Codes {
                main: Table::new(main, 10)?,
                offset: Table::new(offset, 7)?,
                lowoffset: Table::new(lowoffset, 7)?,
                length: Table::new(length, 7)?,
            }));
        }
        Ok(())
    }

    /// A literal byte, never past the member's end.
    fn literal(&mut self, v: u8, end: u64) -> Result<(), DecodeError> {
        if self.position() >= end {
            return Err(DecodeError::Data("the member decodes past its size"));
        }
        self.out.push(v);
        Ok(())
    }

    /// `len` bytes copied from `offs` back (libarchive's `lzss_emit_match`), never past the member's end.
    fn copy(&mut self, offs: u32, len: u32, end: u64) -> Result<(), DecodeError> {
        let dist = offs as usize;
        if dist == 0 || dist > self.out.len() {
            return Err(DecodeError::Data("a match reaches before the data's start"));
        }
        if self.position().saturating_add(u64::from(len)) > end {
            return Err(DecodeError::Data("the member decodes past its size"));
        }
        for _ in 0..len {
            let byte = self.out.get(self.out.len().wrapping_sub(dist)).copied().unwrap_or(0);
            self.out.push(byte);
        }
        Ok(())
    }

    /// A filter's record (libarchive's `read_filter`): its flags and length, then its bytes.
    fn read_filter(&mut self, b: &mut Bits<'_>) -> Result<(), DecodeError> {
        let flags = b.take(8) as u8;
        let mut length = usize::from(flags & 7) + 1;
        if length == 7 {
            length = (b.take(8) as usize).wrapping_add(7);
        } else if length == 8 {
            length = b.take(16) as usize;
        }
        let mut code = Vec::with_capacity(length);
        for _ in 0..length {
            code.push(b.take(8) as u8);
        }
        b.check()?;
        self.parse_filter(&code, flags)
    }

    /// A filter's record inside a PPMd block: the record [`Decoder::read_filter`] reads, its bytes PPMd's symbols.
    fn read_filter_ppmd(&mut self, b: &mut Bits<'_>) -> Result<(), DecodeError> {
        let flags = self.ppmd_next(b)?;
        let mut length = usize::from(flags & 7) + 1;
        if length == 7 {
            length = usize::from(self.ppmd_next(b)?) + 7;
        } else if length == 8 {
            let hi = usize::from(self.ppmd_next(b)?);
            length = (hi << 8) | usize::from(self.ppmd_next(b)?);
        }
        let mut code = Vec::with_capacity(length);
        for _ in 0..length {
            code.push(self.ppmd_next(b)?);
        }
        self.parse_filter(&code, flags)
    }

    /// A filter's record parsed (libarchive's `parse_filter`, `compile_program`).
    fn parse_filter(&mut self, bytes: &[u8], flags: u8) -> Result<(), DecodeError> {
        let bad = DecodeError::Data("an invalid filter record");
        let mut br = MemBits {
            bytes,
            at: 0,
            bits: 0,
            avail: 0,
            eof: false,
        };
        let mut num = if flags & 0x80 != 0 {
            let n = br.number();
            if n == 0 {
                self.filters.clear();
                self.programs.clear();
                0
            } else {
                (n as usize).wrapping_sub(1)
            }
        } else {
            self.last_filter
        };
        if flags & 0x80 != 0 {
            if num > self.programs.len() {
                return Err(bad);
            }
            self.last_filter = num;
        }
        if num > self.programs.len() {
            num = self.programs.len();
        }
        if let Some(p) = self.programs.get_mut(num) {
            p.usage = p.usage.wrapping_add(1);
        }
        let mut start = u64::from(br.number()).wrapping_add(self.position());
        if flags & 0x40 != 0 {
            start = start.wrapping_add(258);
        }
        let length = if flags & 0x20 != 0 {
            br.number()
        } else {
            self.programs.get(num).map_or(0, |p| p.old_length)
        };
        if length as usize > VM_MEMORY_SIZE {
            return Err(bad);
        }
        let mut registers = [0u32; 8];
        registers[3] = PROGRAM_WORK_SIZE as u32;
        registers[4] = length;
        registers[5] = self.programs.get(num).map_or(0, |p| p.usage);
        registers[7] = VM_MEMORY_SIZE as u32;
        if flags & 0x10 != 0 {
            let mask = br.bits(7);
            for (i, r) in registers.iter_mut().take(7).enumerate() {
                if mask & (1 << i) != 0 {
                    *r = br.number();
                }
            }
        }
        if num >= self.programs.len() {
            let len = br.number() as usize;
            if len == 0 || len > 0x1_0000 {
                return Err(bad);
            }
            let mut code = Vec::with_capacity(len);
            for _ in 0..len {
                code.push(br.bits(8) as u8);
            }
            let xor = code.iter().skip(1).fold(0u8, |a, x| a ^ x);
            if code.first() != Some(&xor) {
                return Err(bad);
            }
            // the program's static data, unused by the standard filters, is skipped as its bits are read
            let fingerprint = u64::from(ngfxe_digest::crc32(&code)) | ((len as u64) << 32);
            if self.programs.len() >= PROGRAMS_MAX {
                return Err(DecodeError::Limit("filter programs"));
            }
            self.programs.push(Program {
                fingerprint,
                usage: 0,
                old_length: 0,
            });
            num = self.programs.len().wrapping_sub(1);
        }
        if let Some(p) = self.programs.get_mut(num) {
            p.old_length = length;
        }
        if flags & 0x08 != 0 {
            let globals = br.number() as usize;
            if globals > PROGRAM_USER_GLOBAL_SIZE {
                return Err(bad);
            }
            for _ in 0..globals {
                br.bits(8);
            }
        }
        if br.eof {
            return Err(bad);
        }
        let fingerprint = self.programs.get(num).map_or(0, |p| p.fingerprint);
        if self.filters.len() >= FILTERS_MAX {
            return Err(DecodeError::Limit("filters waiting"));
        }
        self.filters.push(Filter {
            fingerprint,
            registers,
            start,
            length,
        });
        Ok(())
    }

    /// The member's output from `start` to `end`: the run's output with each filter that starts in it run over its
    /// block (libarchive's `run_filters`), the filters after it kept for the next member.
    fn output(&mut self, start: u64, end: u64) -> Result<Vec<u8>, DecodeError> {
        let at = |p: u64| usize::try_from(p.wrapping_sub(self.base)).map_err(|_| DecodeError::Limit("a member's size"));
        let raw = self
            .out
            .get(at(start)?..at(end)?)
            .ok_or(DecodeError::Data("the member's output"))?
            .to_vec();
        let mut done = raw.clone();
        let mut last_end = start;
        let mut keep = Vec::new();
        for f in core::mem::take(&mut self.filters) {
            if f.start >= end {
                keep.push(f);
                continue;
            }
            let block_end = f.start.wrapping_add(u64::from(f.length));
            if f.start < last_end || block_end > end {
                return Err(DecodeError::Data(
                    "a filter's block lies outside its member or over another's",
                ));
            }
            let from = at(start)?;
            let (s, e) = (at(f.start)?.wrapping_sub(from), at(block_end)?.wrapping_sub(from));
            let block = raw.get(s..e).ok_or(DecodeError::Data("a filter's block"))?;
            if self.vm.is_empty() {
                self.vm = vec![0u8; VM_MEMORY_SIZE + 4];
            }
            if let Some(m) = self.vm.get_mut(..block.len()) {
                m.copy_from_slice(block);
            }
            let (addr, len) = execute(&f, &mut self.vm, s)?;
            if len != block.len() {
                return Err(DecodeError::Data("a filter's output is not its block's length"));
            }
            let result = self
                .vm
                .get(addr..addr.wrapping_add(len))
                .ok_or(DecodeError::Data("a filter's output lies outside its memory"))?;
            done.get_mut(s..s.wrapping_add(len))
                .ok_or(DecodeError::Data("a filter's output lies outside its member"))?
                .copy_from_slice(result);
            last_end = block_end;
        }
        self.filters = keep;
        Ok(done)
    }
}

/// A standard filter run (libarchive's `execute_filter`) over the VM memory holding its block, at member offset `pos`:
/// where its output lies in that memory, and its length.
fn execute(f: &Filter, vm: &mut [u8], pos: usize) -> Result<(usize, usize), DecodeError> {
    let length = f.registers[4] as usize;
    let bad = DecodeError::Data("a filter's parameters");
    match f.fingerprint {
        FP_DELTA => {
            let channels = f.registers[0] as usize;
            if length > PROGRAM_WORK_SIZE / 2 {
                return Err(bad);
            }
            let mut src = 0usize;
            // a channel past the block's length writes nothing
            for i in 0..channels.min(length) {
                let mut last = 0u8;
                let mut idx = i;
                while idx < length {
                    if src >= length {
                        return Err(bad);
                    }
                    last = last.wrapping_sub(vm.get(src).copied().unwrap_or(0));
                    if let Some(d) = vm.get_mut(length.wrapping_add(idx)) {
                        *d = last;
                    }
                    src = src.wrapping_add(1);
                    idx = idx.wrapping_add(channels);
                }
            }
            Ok((length, length))
        }
        FP_E8 | FP_E8E9 => {
            let e9 = f.fingerprint == FP_E8E9;
            const FILE_SIZE: u32 = 0x100_0000;
            if length > PROGRAM_WORK_SIZE || length <= 4 {
                return Err(bad);
            }
            let read32 = |vm: &[u8], at: usize| -> u32 {
                let mut v = [0u8; 4];
                for (k, x) in v.iter_mut().enumerate() {
                    *x = vm.get(at.wrapping_add(k)).copied().unwrap_or(0);
                }
                u32::from_le_bytes(v)
            };
            let mut i = 0usize;
            while i <= length.wrapping_sub(5) {
                let byte = vm.get(i).copied().unwrap_or(0);
                if byte == 0xE8 || (e9 && byte == 0xE9) {
                    let currpos = (pos as u32).wrapping_add(i as u32).wrapping_add(1);
                    let address = read32(vm, i.wrapping_add(1)) as i32;
                    let write = if address < 0 && currpos >= (!(address as u32)).wrapping_add(1) {
                        Some((address as u32).wrapping_add(FILE_SIZE))
                    } else if address >= 0 && (address as u32) < FILE_SIZE {
                        Some((address as u32).wrapping_sub(currpos))
                    } else {
                        None
                    };
                    if let (Some(v), Some(d)) = (write, vm.get_mut(i.wrapping_add(1)..i.wrapping_add(5))) {
                        d.copy_from_slice(&v.to_le_bytes());
                    }
                    i = i.wrapping_add(4);
                }
                i = i.wrapping_add(1);
            }
            Ok((0, length))
        }
        FP_RGB => {
            let stride = f.registers[0] as usize;
            let byteoffset = f.registers[1] as usize;
            if length > PROGRAM_WORK_SIZE / 2 || stride > length || length < 3 || byteoffset > 2 {
                return Err(bad);
            }
            let dst = length;
            let mut src = 0usize;
            for i in 0..3 {
                let mut byte = 0u8;
                // `prev` is the destination index `stride` bytes back; it counts while it lies in the destination
                let mut prev = (dst.wrapping_add(i) as isize).wrapping_sub(stride as isize);
                let mut j = i;
                while j < length {
                    if src >= dst {
                        return Err(bad);
                    }
                    if prev >= dst as isize {
                        let p0 = i32::from(vm.get(prev as usize).copied().unwrap_or(0));
                        let p3 = i32::from(vm.get((prev as usize).wrapping_add(3)).copied().unwrap_or(0));
                        let b = i32::from(byte);
                        let d1 = p3.wrapping_sub(p0).unsigned_abs();
                        let d2 = b.wrapping_sub(p0).unsigned_abs();
                        let d3 = p3.wrapping_sub(p0).wrapping_add(b).wrapping_sub(p0).unsigned_abs();
                        if d1 > d2 || d1 > d3 {
                            byte = if d2 <= d3 { p3 as u8 } else { p0 as u8 };
                        }
                    }
                    byte = byte.wrapping_sub(vm.get(src).copied().unwrap_or(0));
                    src = src.wrapping_add(1);
                    if let Some(d) = vm.get_mut(dst.wrapping_add(j)) {
                        *d = byte;
                    }
                    prev = prev.wrapping_add(3);
                    j = j.wrapping_add(3);
                }
            }
            let mut i = byteoffset;
            while i.wrapping_add(2) < length {
                let at = dst.wrapping_add(i);
                let mid = vm.get(at.wrapping_add(1)).copied().unwrap_or(0);
                if let Some(d) = vm.get_mut(at) {
                    *d = d.wrapping_add(mid);
                }
                if let Some(d) = vm.get_mut(at.wrapping_add(2)) {
                    *d = d.wrapping_add(mid);
                }
                i = i.wrapping_add(3);
            }
            Ok((length, length))
        }
        FP_AUDIO => {
            let channels = f.registers[0] as usize;
            if length > PROGRAM_WORK_SIZE / 2 {
                return Err(bad);
            }
            let dst = length;
            let mut src = 0usize;
            for i in 0..channels.min(length) {
                let mut s = Audio::default();
                let mut j = i;
                while j < length {
                    if src >= dst {
                        return Err(bad);
                    }
                    let delta = vm.get(src).copied().unwrap_or(0) as i8;
                    src = src.wrapping_add(1);
                    let byte = s.next(delta);
                    if let Some(d) = vm.get_mut(dst.wrapping_add(j)) {
                        *d = byte;
                    }
                    j = j.wrapping_add(channels);
                }
            }
            Ok((length, length))
        }
        _ => Err(DecodeError::Data(
            "a filter program RAR's standard filters do not include",
        )),
    }
}

/// The audio filter's predictor (libarchive's `struct audio_state`).
#[derive(Default)]
struct Audio {
    weight: [i8; 5],
    delta: [i16; 4],
    lastdelta: i8,
    error: [i32; 11],
    count: u32,
    lastbyte: u8,
}

impl Audio {
    /// One byte from its coded delta (libarchive's `execute_filter_audio`'s loop body).
    fn next(&mut self, delta: i8) -> u8 {
        self.delta[2] = self.delta[1];
        self.delta[1] = i16::from(self.lastdelta).wrapping_sub(self.delta[0]);
        self.delta[0] = i16::from(self.lastdelta);
        let pred = i32::from(self.lastbyte)
            .wrapping_mul(8)
            .wrapping_add(i32::from(self.weight[0]).wrapping_mul(i32::from(self.delta[0])))
            .wrapping_add(i32::from(self.weight[1]).wrapping_mul(i32::from(self.delta[1])))
            .wrapping_add(i32::from(self.weight[2]).wrapping_mul(i32::from(self.delta[2])))
            >> 3;
        let predbyte = (pred & 0xFF) as u8;
        let byte = predbyte.wrapping_sub(delta as u8);
        let prederror = i32::from(delta).wrapping_mul(8);
        let (d0, d1, d2) = (
            i32::from(self.delta[0]),
            i32::from(self.delta[1]),
            i32::from(self.delta[2]),
        );
        let add = [
            prederror.abs(),
            prederror.wrapping_sub(d0).abs(),
            prederror.wrapping_add(d0).abs(),
            prederror.wrapping_sub(d1).abs(),
            prederror.wrapping_add(d1).abs(),
            prederror.wrapping_sub(d2).abs(),
            prederror.wrapping_add(d2).abs(),
        ];
        for (e, a) in self.error.iter_mut().zip(add) {
            *e = e.wrapping_add(a);
        }
        self.lastdelta = byte.wrapping_sub(self.lastbyte) as i8;
        self.lastbyte = byte;
        let count = self.count;
        self.count = self.count.wrapping_add(1);
        if count & 0x1F == 0 {
            let mut idx = 0usize;
            for k in 1..7 {
                if self.error.get(k) < self.error.get(idx) {
                    idx = k;
                }
            }
            self.error = [0; 11];
            let w = |w: &mut i8, up: bool| {
                if up {
                    if *w < 16 {
                        *w = w.wrapping_add(1);
                    }
                } else if *w >= -16 {
                    *w = w.wrapping_sub(1);
                }
            };
            match idx {
                1 => w(&mut self.weight[0], false),
                2 => w(&mut self.weight[0], true),
                3 => w(&mut self.weight[1], false),
                4 => w(&mut self.weight[1], true),
                5 => w(&mut self.weight[2], false),
                6 => w(&mut self.weight[2], true),
                _ => {}
            }
        }
        byte
    }
}
