// SPDX-License-Identifier: MPL-2.0

//! The later form of the DSP region, in the Series 30 builds of the 96 × 65 boards (the UPP family's page, the 2300):
//! the MCU unpacks the DSP's sections from a list and copies the vectors itself, so the region starts with that list's
//! address rather than with the vector table's byte count. The 1600's 07.02 keeps the earlier head, and its DSP unpacks
//! its sections itself, from a list of its own form ([`own_sections`]).
//!
//! | Fact | Rule | Evidence |
//! |---|---|---|
//! | the head | at `0x01000104` the DSP program address of the list (32 bits), at `0x01000108` the marker `0xFFFF`, at `0x0100010A` the vectors' byte count `0x00FF`, the vectors from `0x0100010C` | 05.60, 06.64, 08.11 \[C\] |
//! | a row of the list | three 32-bit words, most significant byte first: the source's distance from the list, the destination's DSP byte address, the kind (top byte) and the source's length; a zero distance ends the list | \[C\] |
//! | the kinds | 0 a copy, 2 packed by NRV2B with its 8-bit bit buffer | each packed row unpacks to its end marker with its whole source used \[C\] |
//! | the DSP's own list | rows of the destination's DSP byte address and the kind and length as above (two 32-bit words), each followed by its source and starting on a word; a destination of all ones ends it | 07.02's three rows \[C\] |
//!
//! Every value here is an address, a length, a count or a kind (public); the unpacked bytes are handed to the reader and
//! never kept.

use alloc::vec::Vec;

use ngfxe_bytes::endian::{be_u16, be_u32};

use super::{PROGRAM_BASE, REGION_START, program_of_flash};
use crate::facts::DCT4_LINK_BASE;

/// The marker after the list's address \[C\].
pub const MARKER: u16 = 0xFFFF;
/// The vectors' byte count in the later head: 32 records of 8 bytes less one \[C\].
pub const VECTOR_BYTES: u16 = 0x00FF;
/// The first vector record of the later form \[C\].
pub const VECTORS_AT: u32 = 0x0100_010C;
/// A row's bytes: three 32-bit words \[C\].
const ROW_BYTES: usize = 12;
/// The most rows a list may hold before it is taken as unreadable (the builds measured hold two).
const MAX_ROWS: usize = 16;
/// The most bytes one packed row may unpack to: the DSP's own memory is 1 MiB of program bytes.
const MAX_UNPACKED: usize = 1 << 20;

/// What a row does with its source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A copy.
    Copy,
    /// Packed by NRV2B, unpacked by [`nrv2b`].
    Nrv2b,
}

/// One row of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Row {
    /// The source's first flash byte.
    pub src: u32,
    /// The destination's DSP byte address.
    pub dst: u32,
    /// What the row does.
    pub kind: Kind,
    /// The source's bytes.
    pub len: u32,
}

/// The later head of an image linked at `0x01000000`: the list's DSP program address, if the region starts with one.
#[must_use]
pub fn list_of(image: &[u8]) -> Option<u32> {
    let off = REGION_START.wrapping_sub(DCT4_LINK_BASE) as usize;
    let list = be_u32(image, off)?;
    let marker = be_u16(image, off.checked_add(4)?)?;
    let vectors = be_u16(image, off.checked_add(6)?)?;
    (marker == MARKER && vectors == VECTOR_BYTES && list >= PROGRAM_BASE).then_some(list)
}

/// The rows of the list at DSP program address `list`, up to its end; `None` for a row of an unknown kind, a source
/// outside the image or a list longer than any measured.
#[must_use]
pub fn rows(image: &[u8], list: u32) -> Option<Vec<Row>> {
    let list_flash = list.wrapping_sub(PROGRAM_BASE).wrapping_add(DCT4_LINK_BASE);
    let base = list_flash.checked_sub(DCT4_LINK_BASE)? as usize;
    let mut out = Vec::new();
    for i in 0..=MAX_ROWS {
        let at = base.checked_add(i.checked_mul(ROW_BYTES)?)?;
        let dist = be_u32(image, at)?;
        if dist == 0 {
            return Some(out);
        }
        if i == MAX_ROWS {
            return None;
        }
        let dst = be_u32(image, at.checked_add(4)?)?;
        let word = be_u32(image, at.checked_add(8)?)?;
        let kind = match word >> 24 {
            0 => Kind::Copy,
            2 => Kind::Nrv2b,
            _ => return None,
        };
        let src = list_flash.checked_add(dist)?;
        let len = word & 0x00FF_FFFF;
        let lo = src.checked_sub(DCT4_LINK_BASE)? as usize;
        image.get(lo..lo.checked_add(len as usize)?)?;
        out.push(Row { src, dst, kind, len });
    }
    None
}

/// Why a packed source does not unpack.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UnpackError {
    /// The source ends before the end marker.
    #[error("the packed source ends before its end marker")]
    Short,
    /// A match reaches back before the first byte unpacked.
    #[error("a match reaches {0} bytes back, before the start")]
    Back(u32),
    /// The output grows past 1 MiB (`MAX_UNPACKED`).
    #[error("the unpacked bytes pass {MAX_UNPACKED}")]
    Long,
}

/// The bit reader of NRV2B's 8-bit form: a byte at a time, its bits from the most significant, a marker bit below them.
struct Bits<'s> {
    src: &'s [u8],
    at: usize,
    buf: u32,
}

impl Bits<'_> {
    fn bit(&mut self) -> Result<u32, UnpackError> {
        if self.buf & 0x7F == 0 {
            let b = *self.src.get(self.at).ok_or(UnpackError::Short)?;
            self.at = self.at.saturating_add(1);
            self.buf = u32::from(b).wrapping_mul(2) | 1;
        } else {
            self.buf = self.buf.wrapping_mul(2);
        }
        Ok((self.buf >> 8) & 1)
    }

    fn byte(&mut self) -> Result<u32, UnpackError> {
        let b = *self.src.get(self.at).ok_or(UnpackError::Short)?;
        self.at = self.at.saturating_add(1);
        Ok(u32::from(b))
    }

    /// A number in NRV2B's gamma code: one bit after another, each followed by a bit that ends it when set.
    fn gamma(&mut self, start: u32) -> Result<u32, UnpackError> {
        let mut v = start;
        loop {
            v = v.wrapping_mul(2).wrapping_add(self.bit()?);
            if self.bit()? != 0 {
                return Ok(v);
            }
        }
    }
}

/// Unpacks `src`, packed by NRV2B in its 8-bit form, to its end marker: a literal byte for each set flag bit, else a
/// match, its distance in gamma code and a byte (the previous distance where the code is 2), its length in two bits or
/// a gamma code, one longer past a distance of `0xD00`. The format is the public one of the NRV family.
///
/// # Errors
/// [`UnpackError`].
pub fn nrv2b(src: &[u8]) -> Result<Vec<u8>, UnpackError> {
    nrv2b_counted(src).map(|(out, _)| out)
}

/// [`nrv2b`], with how many bytes of `src` it read up to its end marker.
///
/// # Errors
/// [`UnpackError`].
pub fn nrv2b_counted(src: &[u8]) -> Result<(Vec<u8>, usize), UnpackError> {
    let mut b = Bits { src, at: 0, buf: 0 };
    let mut out: Vec<u8> = Vec::new();
    let mut last: u32 = 1;
    loop {
        while b.bit()? != 0 {
            out.push(b.byte()? as u8);
        }
        let code = b.gamma(1)?;
        let off = if code == 2 {
            last
        } else {
            let o = code.wrapping_sub(3).wrapping_mul(256).wrapping_add(b.byte()?);
            if o == u32::MAX {
                return Ok((out, b.at));
            }
            last = o.wrapping_add(1);
            last
        };
        let mut len = b.bit()?.wrapping_mul(2).wrapping_add(b.bit()?);
        if len == 0 {
            len = b.gamma(1)?.wrapping_add(2);
        }
        len = len.wrapping_add(u32::from(off > 0xD00)).wrapping_add(1);
        let back = usize::try_from(off).map_err(|_| UnpackError::Back(off))?;
        let from = out.len().checked_sub(back).ok_or(UnpackError::Back(off))?;
        if out.len().saturating_add(len as usize) > MAX_UNPACKED {
            return Err(UnpackError::Long);
        }
        for k in 0..len as usize {
            let v = *out.get(from.wrapping_add(k)).ok_or(UnpackError::Back(off))?;
            out.push(v);
        }
    }
}

/// One row's bytes at its destination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unpacked {
    /// The destination's DSP byte address.
    pub dst: u32,
    /// The bytes, copied or unpacked.
    pub bytes: Vec<u8>,
}

/// Every row of the list at `list`, its bytes copied or unpacked; `None` where the list does not read or a packed
/// source does not unpack.
#[must_use]
pub fn sections(image: &[u8], list: u32) -> Option<Vec<Unpacked>> {
    rows(image, list)?
        .into_iter()
        .map(|r| {
            let lo = r.src.checked_sub(DCT4_LINK_BASE)? as usize;
            let src = image.get(lo..lo.checked_add(r.len as usize)?)?;
            let bytes = match r.kind {
                Kind::Copy => src.to_vec(),
                Kind::Nrv2b => nrv2b(src).ok()?,
            };
            Some(Unpacked { dst: r.dst, bytes })
        })
        .collect()
}

/// The destination that ends a list the DSP unpacks itself \[C\].
pub const OWN_END: u32 = 0xFFFF_FFFF;

/// The sections of a list the DSP unpacks itself, `code` its bytes from its first row on (the 1600's 07.02: its reset
/// handler calls its unpacker with the list's program address in AC0, `boot::Boot::own_list`): rows of the
/// destination's DSP byte address and the kind and length as in the MCU's list, each followed by its source and
/// starting on a word; a destination of all ones ends it \[C\]. `None` where the list does not read: a row of an
/// unknown kind, a source past `code`, a packed source that does not unpack or leaves bytes over, no row, or more rows
/// than any list measured.
#[must_use]
pub fn own_sections(code: &[u8]) -> Option<Vec<Unpacked>> {
    let mut out = Vec::new();
    let mut at = 0usize;
    for _ in 0..=MAX_ROWS {
        let dst = be_u32(code, at)?;
        if dst == OWN_END {
            return (!out.is_empty()).then_some(out);
        }
        let word = be_u32(code, at.checked_add(4)?)?;
        let len = (word & 0x00FF_FFFF) as usize;
        let from = at.checked_add(8)?;
        let to = from.checked_add(len)?;
        let src = code.get(from..to)?;
        let bytes = match word >> 24 {
            0 => src.to_vec(),
            2 => match nrv2b_counted(src).ok()? {
                (b, used) if used == len => b,
                _ => return None,
            },
            _ => return None,
        };
        out.push(Unpacked { dst, bytes });
        at = to.checked_add(to & 1)?;
    }
    None
}

/// The DSP program address the later head's vectors are copied from in flash: the program view of [`VECTORS_AT`].
#[must_use]
pub const fn vectors_program() -> u32 {
    program_of_flash(VECTORS_AT)
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)] // a hand-made stream
mod tests {
    use super::*;

    /// Literals, a match of the previous distance, a long match and the end marker, packed by hand bit by bit.
    #[test]
    fn a_hand_packed_stream_unpacks() {
        // flags: 1 (literal 'A'), 1 (literal 'B'), 0 then gamma 3 (bits 1,1 -> 1*2+1=3, end) and byte 0x00 -> distance
        // 1; length bits 0,1 -> 1, so 2 bytes; then 0, gamma 2 (bits 0,1) -> the previous distance, length 0,1 -> 2
        // bytes; then 0 and gamma 0x1000000 + byte 0xFF -> the end marker
        let src = build(&[
            Op::Lit(b'A'),
            Op::Lit(b'B'),
            Op::Match { dist: 1, len: 2 },
            Op::Again { len: 2 },
            Op::End,
        ]);
        assert_eq!(nrv2b(&src).unwrap(), b"ABBBBB".to_vec());
    }

    #[test]
    fn the_dsps_own_list_reads_row_by_row_to_its_end() {
        let packed = build(&[Op::Lit(b'A'), Op::Match { dist: 1, len: 2 }, Op::End]);
        let mut list = Vec::new();
        // a copy of three bytes, padded to a word, then the packed row, then the end
        list.extend_from_slice(&0x0001_8B00u32.to_be_bytes());
        list.extend_from_slice(&3u32.to_be_bytes());
        list.extend_from_slice(b"xyz\0");
        list.extend_from_slice(&0x0004_0104u32.to_be_bytes());
        list.extend_from_slice(&(0x0200_0000 | packed.len() as u32).to_be_bytes());
        list.extend_from_slice(&packed);
        if packed.len() % 2 == 1 {
            list.push(0);
        }
        list.extend_from_slice(&OWN_END.to_be_bytes());
        let s = own_sections(&list).unwrap();
        assert_eq!(
            s,
            [
                Unpacked {
                    dst: 0x0001_8B00,
                    bytes: b"xyz".to_vec()
                },
                Unpacked {
                    dst: 0x0004_0104,
                    bytes: b"AAA".to_vec()
                }
            ]
        );
        // a packed row with a byte over its end marker, and a list with no row, do not read
        let mut over = Vec::new();
        over.extend_from_slice(&0x0004_0104u32.to_be_bytes());
        over.extend_from_slice(&(0x0200_0000 | (packed.len() as u32 + 1)).to_be_bytes());
        over.extend_from_slice(&packed);
        over.push(0);
        if (packed.len() + 1) % 2 == 1 {
            over.push(0);
        }
        over.extend_from_slice(&OWN_END.to_be_bytes());
        assert_eq!(own_sections(&over), None);
        assert_eq!(own_sections(&OWN_END.to_be_bytes()), None);
    }

    #[test]
    fn a_match_before_the_start_and_a_short_source_are_refused() {
        assert_eq!(
            nrv2b(&build(&[Op::Match { dist: 3, len: 2 }])),
            Err(UnpackError::Back(3))
        );
        assert_eq!(nrv2b(&build(&[Op::Lit(b'A')])), Err(UnpackError::Short));
    }

    enum Op {
        Lit(u8),
        Match { dist: u32, len: u32 },
        Again { len: u32 },
        End,
    }

    /// The writer the reader is the inverse of: flag bits in bytes from the most significant, each byte placed where
    /// the reader asks for it.
    fn build(ops: &[Op]) -> Vec<u8> {
        let mut w = Writer::default();
        for op in ops {
            match *op {
                Op::Lit(b) => {
                    w.bit(1);
                    w.byte(b);
                }
                Op::Match { dist, len } => {
                    w.bit(0);
                    let d = dist - 1;
                    w.gamma(d / 256 + 3);
                    w.byte((d % 256) as u8);
                    w.len(len);
                }
                Op::Again { len } => {
                    w.bit(0);
                    w.gamma(2);
                    w.len(len);
                }
                Op::End => {
                    w.bit(0);
                    w.gamma(0x0100_0002);
                    w.byte(0xFF);
                }
            }
        }
        w.finish()
    }

    #[derive(Default)]
    struct Writer {
        out: Vec<u8>,
        flag_at: Option<usize>,
        nbits: u32,
    }

    impl Writer {
        fn bit(&mut self, b: u8) {
            if self.flag_at.is_none() || self.nbits == 8 {
                self.flag_at = Some(self.out.len());
                self.out.push(0);
                self.nbits = 0;
            }
            let at = self.flag_at.unwrap();
            self.out[at] |= b << (7 - self.nbits);
            self.nbits += 1;
        }
        fn byte(&mut self, b: u8) {
            self.out.push(b);
        }
        fn gamma(&mut self, v: u32) {
            // the bits below the leading one, each followed by 0, the last by 1
            let n = 31 - v.leading_zeros();
            for k in (0..n).rev() {
                self.bit(((v >> k) & 1) as u8);
                self.bit(u8::from(k == 0));
            }
        }
        fn len(&mut self, len: u32) {
            // lengths 1 to 3 in two bits (a stored length one short of the bytes copied)
            let l = len - 1;
            self.bit(((l >> 1) & 1) as u8);
            self.bit((l & 1) as u8);
        }
        fn finish(self) -> Vec<u8> {
            self.out
        }
    }
}
