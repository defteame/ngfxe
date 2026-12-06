// SPDX-License-Identifier: MPL-2.0

//! The entropy-coded segment's bit writer and the sinks its bytes go to.

use alloc::vec::Vec;

use crate::Codes;

/// Where a stream's bytes go, in order.
pub trait Sink {
    /// One byte, appended.
    fn put(&mut self, byte: u8);

    /// A 16-bit word, most significant byte first (a marker, a segment's length, a frame's size).
    fn put16(&mut self, word: u16) {
        let [hi, lo] = word.to_be_bytes();
        self.put(hi);
        self.put(lo);
    }
}

impl Sink for Vec<u8> {
    fn put(&mut self, byte: u8) {
        self.push(byte);
    }
}

impl<S: Sink + ?Sized> Sink for &mut S {
    fn put(&mut self, byte: u8) {
        (**self).put(byte);
    }
}

/// A sink over a caller's buffer that never writes past its end: a byte beyond it is counted and dropped, and the
/// stream is then too long ([`Bounded::written`]).
#[derive(Debug)]
pub struct Bounded<'a> {
    buf: &'a mut [u8],
    len: usize,
    overflowed: bool,
}

impl<'a> Bounded<'a> {
    /// An empty stream at the start of `buf`, its capacity `buf.len()`.
    #[must_use]
    pub fn new(buf: &'a mut [u8]) -> Bounded<'a> {
        Bounded {
            buf,
            len: 0,
            overflowed: false,
        }
    }

    /// The stream's length, or `None` once a byte did not fit.
    #[must_use]
    pub fn written(&self) -> Option<usize> {
        (!self.overflowed).then_some(self.len)
    }
}

impl Sink for Bounded<'_> {
    fn put(&mut self, byte: u8) {
        if let Some(slot) = self.buf.get_mut(self.len) {
            *slot = byte;
        } else {
            self.overflowed = true;
        }
        self.len = self.len.saturating_add(1);
    }
}

/// `n` low bits set (`n` up to 32).
fn low_bits(n: u32) -> u32 {
    1u32.checked_shl(n).map_or(u32::MAX, |b| b.wrapping_sub(1))
}

/// The entropy-coded bits (T.81 F.1.2.3): most significant first, a `00` stuffed after every `FF` byte, the last byte
/// padded with 1-bits ([`BitWriter::finish`]).
#[derive(Debug)]
pub struct BitWriter<S> {
    sink: S,
    /// The bits not yet written, below 2^`held`.
    acc: u32,
    /// How many: fewer than 8 between calls.
    held: u32,
}

impl<S: Sink> BitWriter<S> {
    /// A writer that starts on a byte boundary of `sink`.
    #[must_use]
    pub const fn new(sink: S) -> BitWriter<S> {
        BitWriter { sink, acc: 0, held: 0 }
    }

    /// The low `len` bits of `value` (`len` up to 32; nothing when 0), most significant first.
    pub fn put_bits(&mut self, value: u32, len: u32) {
        let mut len = len.min(32);
        while len != 0 {
            let take = len.min(8);
            len = len.saturating_sub(take);
            let chunk = value.checked_shr(len).unwrap_or(0) & low_bits(take);
            self.acc = self.acc.wrapping_shl(take) | chunk;
            self.held = self.held.saturating_add(take);
            while self.held >= 8 {
                self.held = self.held.saturating_sub(8);
                let byte = (self.acc.checked_shr(self.held).unwrap_or(0) & 0xFF) as u8;
                self.sink.put(byte);
                if byte == 0xFF {
                    self.sink.put(0x00);
                }
            }
            self.acc &= low_bits(self.held);
        }
    }

    /// `symbol`'s Huffman code.
    pub fn put_code(&mut self, codes: &Codes, symbol: u8) {
        let (code, len) = codes.get(symbol);
        self.put_bits(u32::from(code), u32::from(len));
    }

    /// The last byte padded with 1-bits, and the sink back, on a byte boundary.
    #[must_use]
    pub fn finish(mut self) -> S {
        if self.held != 0 {
            let pad = 8u32.saturating_sub(self.held);
            self.put_bits(low_bits(pad), pad);
        }
        self.sink
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;
    use crate::DC_LUMA;

    #[test]
    fn bits_go_most_significant_first_and_pad_with_ones() {
        let mut w = BitWriter::new(Vec::new());
        w.put_bits(0b101, 3);
        w.put_bits(0b0, 1);
        w.put_bits(0b1_1000_0111, 9);
        // 1010 1100 0011 1 + 111 padding
        assert_eq!(w.finish(), [0b1010_1100, 0b0011_1111]);
        // nothing to pad on a boundary, and a length of 0 writes nothing
        let mut w = BitWriter::new(Vec::new());
        w.put_bits(0xAB, 8);
        w.put_bits(0x1234, 0);
        assert_eq!(w.finish(), [0xAB]);
    }

    #[test]
    fn an_ff_is_followed_by_00() {
        let mut w = BitWriter::new(Vec::new());
        w.put_bits(0xFFF, 12);
        w.put_bits(0, 4);
        assert_eq!(w.finish(), [0xFF, 0x00, 0xF0]);
        // the padding stuffs too
        let mut w = BitWriter::new(Vec::new());
        w.put_bits(0b111, 3);
        assert_eq!(w.finish(), [0xFF, 0x00]);
    }

    #[test]
    fn only_the_low_bits_are_written() {
        let mut w = BitWriter::new(Vec::new());
        w.put_bits(0xFFFF_FF05, 4);
        w.put_bits(u32::MAX, 32);
        w.put_bits(0, 4);
        // 0101 1111, then 24 ones, then 1111 0000
        assert_eq!(w.finish(), [0x5F, 0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0xF0]);
    }

    #[test]
    fn a_code_is_its_tables() {
        let codes = Codes::new(&DC_LUMA);
        let mut w = BitWriter::new(Vec::new());
        w.put_code(&codes, 11); // 1_1111_1110
        w.put_code(&codes, 0); // 00
        w.put_code(&codes, 12); // nothing
        assert_eq!(w.finish(), [0xFF, 0x00, 0b0001_1111]);
    }

    #[test]
    fn a_bounded_sink_refuses_what_does_not_fit() {
        let mut buf = [0u8; 3];
        let mut s = Bounded::new(&mut buf);
        s.put16(0xFFD8);
        s.put(1);
        assert_eq!(s.written(), Some(3));
        s.put(2);
        assert_eq!(s.written(), None);
        assert_eq!(buf, [0xFF, 0xD8, 1]);
        // the bits through a borrowed sink
        let mut v = vec![0x55];
        let mut w = BitWriter::new(&mut v);
        w.put_bits(0x3, 2);
        let _ = w.finish();
        assert_eq!(v, [0x55, 0xFF, 0x00]);
    }
}
