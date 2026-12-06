// SPDX-License-Identifier: MPL-2.0 AND BSD-2-Clause

//! The two RAR coders' shared parts: a bit reader over a member's packed bytes, most significant bit first, and the
//! canonical Huffman decode table both coders build from a list of code lengths.
//!
//! Ported from libarchive's RAR 5 reader (`libarchive/archive_read_support_format_rar5.c`, libarchive 3.8.9:
//! `create_decode_tables`, `decode_number`; the BSD-2-Clause notice below, which this file keeps). RAR 2.9's codes are
//! canonical in the same order — by length, then by symbol, as libarchive's RAR reader assigns them (`create_code`) —
//! so its four codes decode through the same table here; where libarchive's RAR reader refuses an incomplete code
//! when it first builds its table, this table refuses it only where a stream reaches one of its holes.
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

use alloc::vec::Vec;

use super::DecodeError;

/// The most symbols a code has (RAR 5's literals and lengths; RAR 2.9's main code has 299).
pub(crate) const MAX_SYMBOLS: usize = 306;

/// Bits read past the packed bytes' end (as zeros) before a stream is cut short: a table look-up peeks ahead.
const SLACK_BITS: usize = 64;

/// A bit reader over a member's packed bytes, most significant bit first; bits past the end read as zeros, and a
/// position more than [`SLACK_BITS`] past it is the stream's end ([`Bits::overrun`]).
pub(crate) struct Bits<'b> {
    p: &'b [u8],
    /// The position, in bits.
    pos: usize,
}

impl<'b> Bits<'b> {
    /// A reader at the start of `p`.
    pub(crate) fn new(p: &'b [u8]) -> Bits<'b> {
        Bits { p, pos: 0 }
    }

    fn byte(&self, i: usize) -> u32 {
        u32::from(self.p.get(i).copied().unwrap_or(0))
    }

    /// The byte the position is in.
    pub(crate) fn in_addr(&self) -> usize {
        self.pos >> 3
    }

    /// The bit within it (0 the most significant).
    pub(crate) fn bit_addr(&self) -> u32 {
        (self.pos & 7) as u32
    }

    /// Moves to byte `addr`, bit `bit` of it.
    pub(crate) fn seek(&mut self, addr: usize, bit: u32) {
        self.pos = addr.saturating_mul(8).saturating_add(bit as usize & 7);
    }

    /// The next 16 bits, not consumed.
    pub(crate) fn peek16(&self) -> u32 {
        let i = self.in_addr();
        let v = (self.byte(i) << 16) | (self.byte(i.saturating_add(1)) << 8) | self.byte(i.saturating_add(2));
        (v >> 8u32.saturating_sub(self.bit_addr())) & 0xFFFF
    }

    /// The next 32 bits, not consumed.
    pub(crate) fn peek32(&self) -> u32 {
        let i = self.in_addr();
        let mut v = (self.byte(i) << 24)
            | (self.byte(i.saturating_add(1)) << 16)
            | (self.byte(i.saturating_add(2)) << 8)
            | self.byte(i.saturating_add(3));
        let b = self.bit_addr();
        if b > 0 {
            v = (v << b) | (self.byte(i.saturating_add(4)) >> 8u32.saturating_sub(b));
        }
        v
    }

    /// Consumes `n` bits.
    pub(crate) fn skip(&mut self, n: u32) {
        self.pos = self.pos.saturating_add(n as usize);
    }

    /// `n` (0–16) bits, consumed.
    pub(crate) fn take(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        let v = self.peek16() >> 16u32.saturating_sub(n);
        self.skip(n);
        v
    }

    /// To the next byte's start.
    pub(crate) fn align(&mut self) {
        self.pos = self.pos.saturating_add(7) & !7;
    }

    /// Whether the position has run past the bytes and their slack: the stream is cut short.
    pub(crate) fn overrun(&self) -> bool {
        self.pos > self.p.len().saturating_mul(8).saturating_add(SLACK_BITS)
    }

    /// The bytes' length.
    pub(crate) fn len(&self) -> usize {
        self.p.len()
    }

    /// The error of a stream cut short, where it is.
    pub(crate) fn check(&self) -> Result<(), DecodeError> {
        if self.overrun() {
            Err(DecodeError::Data("the member's packed data ends early"))
        } else {
            Ok(())
        }
    }
}

/// A canonical Huffman code's decode table (libarchive's `struct decode_table`).
#[derive(Clone)]
pub(crate) struct Table {
    size: usize,
    decode_len: [u32; 16],
    decode_pos: [u32; 16],
    quick_bits: u32,
    /// The quick look-up's lengths and symbols, by the next `quick_bits` bits (on the heap: a table is built per
    /// block).
    quick_len: Vec<u8>,
    quick_num: Vec<u16>,
    /// The symbols in code order.
    decode_num: Vec<u16>,
}

impl Table {
    /// The table of the code whose bit lengths (0–15) are `lengths`, its quick look-up `quick_bits` (≤ 10) wide
    /// (libarchive's `create_decode_tables`, with 3.8.9's refusal of an over-subscribed code).
    ///
    /// # Errors
    /// [`DecodeError`] for more lengths than a code has, or an over-subscribed code.
    pub(crate) fn new(lengths: &[u8], quick_bits: u32) -> Result<Table, DecodeError> {
        let size = lengths.len();
        if size > MAX_SYMBOLS {
            return Err(DecodeError::Data("a Huffman code with too many symbols"));
        }
        let quick_bits = quick_bits.clamp(1, 10);
        let mut t = Table {
            size,
            decode_len: [0; 16],
            decode_pos: [0; 16],
            quick_bits,
            quick_len: alloc::vec![0; 1 << quick_bits],
            quick_num: alloc::vec![0; 1 << quick_bits],
            decode_num: alloc::vec![0; MAX_SYMBOLS],
        };
        let mut lc = [0u32; 16];
        for &l in lengths {
            if let Some(c) = lc.get_mut(usize::from(l & 15)) {
                *c = c.saturating_add(1);
            }
        }
        lc[0] = 0;
        // the code space each length takes, the first code of each length, and where its symbols start
        let mut upper: u32 = 0;
        let (mut prev_pos, mut prev_lc) = (0u32, 0u32);
        for (i, ((len, pos), &c)) in t
            .decode_len
            .iter_mut()
            .zip(t.decode_pos.iter_mut())
            .zip(lc.iter())
            .enumerate()
            .skip(1)
        {
            upper = upper.saturating_add(c);
            *len = upper << 16usize.saturating_sub(i);
            *pos = prev_pos.saturating_add(prev_lc);
            (prev_pos, prev_lc) = (*pos, c);
            upper <<= 1;
        }
        // after the loop `upper` is the sum of each code's 2^(16 - length): over 2^16 the code is over-subscribed
        if upper > 1 << 16 {
            return Err(DecodeError::Data("an over-subscribed Huffman code"));
        }
        let mut next = t.decode_pos;
        for (i, &l) in lengths.iter().enumerate() {
            let l = usize::from(l & 15);
            if l == 0 {
                continue;
            }
            if let Some(p) = next.get_mut(l) {
                if let Some(slot) = t.decode_num.get_mut(*p as usize) {
                    *slot = i as u16;
                }
                *p = p.saturating_add(1);
            }
        }
        let quick = 1usize << quick_bits;
        let mut cur = 1usize;
        for code in 0..quick {
            let field = (code as u32) << 16u32.saturating_sub(quick_bits);
            while cur < 16 && t.decode_len.get(cur).is_some_and(|&l| field >= l) {
                cur = cur.saturating_add(1);
            }
            let base = t.decode_len.get(cur.saturating_sub(1)).copied().unwrap_or(0);
            let dist = field.wrapping_sub(base) >> 16u32.saturating_sub(cur as u32);
            let p = (t.decode_pos.get(cur & 15).copied().unwrap_or(0) as usize).wrapping_add(dist as usize);
            let num = if cur < 16 && p < size {
                t.decode_num.get(p).copied().unwrap_or(0)
            } else {
                0
            };
            if let (Some(ql), Some(qn)) = (t.quick_len.get_mut(code), t.quick_num.get_mut(code)) {
                *ql = cur as u8;
                *qn = num;
            }
        }
        Ok(t)
    }

    /// A symbol read from `b` (libarchive's `decode_number`).
    ///
    /// # Errors
    /// [`DecodeError`] where the bits reach no code (a hole of an incomplete code).
    pub(crate) fn symbol(&self, b: &mut Bits<'_>) -> Result<u16, DecodeError> {
        let len = |i: usize| self.decode_len.get(i).copied().unwrap_or(u32::MAX);
        let field = b.peek16() & 0xFFFE;
        if field < len(self.quick_bits as usize) {
            let code = (field >> 16u32.saturating_sub(self.quick_bits)) as usize;
            b.skip(u32::from(self.quick_len.get(code).copied().unwrap_or(0)));
            return Ok(self.quick_num.get(code).copied().unwrap_or(0));
        }
        if field >= len(15) {
            // past every code: a hole of an incomplete code (libarchive reads its first symbol there)
            return Err(DecodeError::Data("a code the stream's Huffman table does not have"));
        }
        let bits = ((self.quick_bits as usize).saturating_add(1)..15)
            .find(|&i| field < len(i))
            .unwrap_or(15);
        b.skip(bits as u32);
        let dist = field.wrapping_sub(len(bits.saturating_sub(1))) >> 16u32.saturating_sub(bits as u32);
        let pos = (self.decode_pos.get(bits).copied().unwrap_or(0) as usize).wrapping_add(dist as usize);
        if pos >= self.size {
            return Err(DecodeError::Data("a code the stream's Huffman table does not have"));
        }
        Ok(self.decode_num.get(pos).copied().unwrap_or(0))
    }
}
