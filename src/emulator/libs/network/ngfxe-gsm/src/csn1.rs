// SPDX-License-Identifier: MPL-2.0

//! CSN.1 bit strings: the rest octets of System Information and assignment messages (3GPP TS 44.018 s10.5.2) and the
//! RLC/MAC control messages (TS 44.060 s11).
//!
//! Bits go most significant first, from bit 8 of the first octet. In rest octets, L and H are the padding pattern's
//! bit at that position and its complement (44.018 s10.5.2): spare padding is 0x2B repeated, so trailing L bits read
//! as padding.
//!
//! Past the end, a write sets `over` and writes nothing, a read yields 0 bits and sets `over`; the position stays.

use crate::PAD;

/// The padding pattern's bit at bit position `pos`.
const fn padbit(pos: u32) -> u32 {
    (PAD as u32 >> (7 - (pos & 7))) & 1
}

/// A CSN.1 writer.
#[derive(Debug)]
pub struct CsnWriter<'a> {
    o: &'a mut [u8],
    /// Index of the next bit, 0 being bit 8 of the first octet.
    pub pos: u32,
    /// A write went past the end.
    pub over: bool,
}

impl<'a> CsnWriter<'a> {
    /// Starts writing at `o`, first filled with the padding pattern if `pad` (rest octets), else with zeros.
    pub fn new(o: &'a mut [u8], pad: bool) -> CsnWriter<'a> {
        o.fill(if pad { PAD } else { 0 });
        CsnWriter { o, pos: 0, over: false }
    }

    fn put1(&mut self, bit: u32) {
        let byte = (self.pos >> 3) as usize;
        let sh = 7 - (self.pos & 7);
        if byte >= self.o.len() {
            self.over = true;
            return;
        }
        self.o[byte] = ((u32::from(self.o[byte]) & !(1 << sh)) | ((bit & 1) << sh)) as u8;
        self.pos += 1;
    }

    /// `nbits` of `v`, most significant first.
    pub fn put(&mut self, v: u32, nbits: u32) {
        let mut n = nbits;
        while n > 0 {
            n -= 1;
            self.put1((v >> n) & 1);
        }
    }

    /// L: the padding pattern's bit at the position.
    #[allow(non_snake_case, reason = "CSN.1's own name for the value")]
    pub fn L(&mut self) {
        self.put1(padbit(self.pos));
    }

    /// H: the complement of the padding pattern's bit at the position.
    #[allow(non_snake_case, reason = "CSN.1's own name for the value")]
    pub fn H(&mut self) {
        self.put1(padbit(self.pos) ^ 1);
    }
}

/// A CSN.1 reader.
#[derive(Clone, Debug)]
pub struct CsnReader<'a> {
    o: &'a [u8],
    /// Index of the next bit, 0 being bit 8 of the first octet.
    pub pos: u32,
    /// A read went past the end.
    pub over: bool,
}

impl<'a> CsnReader<'a> {
    /// Reads `o` from its first bit.
    #[must_use]
    pub const fn new(o: &'a [u8]) -> CsnReader<'a> {
        CsnReader { o, pos: 0, over: false }
    }

    /// `nbits` bits, most significant first; 0 bits past the end, with `over` set.
    pub fn get(&mut self, nbits: u32) -> u32 {
        let mut v = 0u32;
        let mut n = nbits;
        while n > 0 {
            n -= 1;
            let byte = (self.pos >> 3) as usize;
            let sh = 7 - (self.pos & 7);
            if byte >= self.o.len() {
                self.over = true;
                v <<= 1;
                continue;
            }
            v = (v << 1) | ((u32::from(self.o[byte]) >> sh) & 1);
            self.pos += 1;
        }
        v
    }

    /// An L/H bit: true for H.
    #[allow(non_snake_case, reason = "CSN.1's own name for the value")]
    pub fn getH(&mut self) -> bool {
        let p = padbit(self.pos);
        self.get(1) != p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_and_h_follow_the_padding_pattern() {
        let mut o = [0u8; 2];
        let mut w = CsnWriter::new(&mut o, true);
        for _ in 0..8 {
            w.L();
        }
        w.H();
        w.put(0b101, 3);
        assert!(!w.over);
        assert_eq!(o[0], PAD, "a string of L reads as padding");
        // bit 8 of the second octet: pad bit 0 is 0, so H is 1; then 101; then the pattern's bits 4..7
        assert_eq!(o[1], 0b1101_1011);
        let mut r = CsnReader::new(&o);
        for _ in 0..8 {
            assert!(!r.getH());
        }
        assert!(r.getH());
        assert_eq!(r.get(3), 0b101);
    }

    #[test]
    fn past_the_end_the_position_stays() {
        let mut o = [0u8; 1];
        let mut w = CsnWriter::new(&mut o, false);
        w.put(0x1FF, 9);
        assert!(w.over);
        assert_eq!(w.pos, 8);
        assert_eq!(o[0], 0xFF);
        let mut r = CsnReader::new(&o);
        assert_eq!(r.get(10), 0xFF << 2);
        assert!(r.over);
        assert_eq!(r.pos, 8);
    }
}
