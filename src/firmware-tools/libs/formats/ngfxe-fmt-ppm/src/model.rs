// SPDX-License-Identifier: MPL-2.0

//! The PPM/UCP window: header, chunks, sub-entries, checksums.
//!
//! ```text
//! header  v0 (0x2C): magic[4] ‖ banner[36] ‖ letter[4]          v1 (0x44): magic[4] ‖ banner[0x3C] ‖ letter[4]
//!         magic "PPM\0" big-endian, "\0MPP" little-endian (only the chunk tags are byte-reversed), "PPMV" (the
//!         firmware's lookup accepts it too); v1 when u32 +0x34 is 0 or FFFFFFFF, v0 otherwise (the other is tried
//!         when the chunk walk fails, as TriX does); a UCP's banner and letter are all zero
//! chunk   u32 checksum ‖ u32 len (the whole chunk) ‖ tag[4] ‖ id[8] ‖ sub-entries;  next at align4(chunk + len)
//!         checksum = Σ u32 (file byte order) over [chunk + 4, chunk + len), a stored 0 = not present (keep-zero)
//!         the walk ends at DUMFILE: {0, 0x24, tag 0, "DUMFILE\0", {0, 0x10, 0, 0}}
//! sub     u32 id ‖ u32 len (the whole entry) ‖ name[4] (natural order in both) ‖ flags[4] ‖ body;  next at align4
//!         terminator: id 0 with len 0x10 (or 0: FONT, ANIM; a length below 0x10 counts as 0x10)
//! ```
//!
//! The walk is bounded by the window and never panics: a chunk that leaves the window, a length below the chunk header
//! or a sub-entry list that does not end on its terminator is recorded, not guessed past. Chunks whose sub-lists do not
//! follow the grammar (the big-endian `CDB\0` of RH-20 letters `f`/`g`) are kept as opaque bodies. The firmware never
//! checks the chunk sums: they are reported, never a reason to refuse.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_fw_core::Endian;

/// The big-endian magic.
pub const MAGIC_BE: [u8; 4] = *b"PPM\0";
/// The little-endian magic (TIKU flash, SDK copies).
pub const MAGIC_LE: [u8; 4] = *b"\0MPP";
/// The other magic the firmware's PPM lookup accepts (`0x0145D0B4` in 04.08 \[C\]).
pub const MAGIC_V: [u8; 4] = *b"PPMV";
/// The v0 header's length.
pub const HEADER_V0: usize = 0x2C;
/// The v1 header's length.
pub const HEADER_V1: usize = 0x44;
/// A chunk header: checksum, length, tag, id.
pub const CHUNK_HDR: usize = 0x14;
/// A sub-entry header: id, length, name, flags.
pub const SUB_HDR: usize = 0x10;
/// The terminator chunk's length.
pub const DUMFILE_LEN: u32 = 0x24;
/// The most chunks walked.
pub const MAX_CHUNKS: usize = 4096;
/// The most sub-entries walked per chunk.
pub const MAX_SUBS: usize = 1 << 16;

/// Which magic opened the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Magic {
    /// `PPM\0`.
    Ppm,
    /// `PPMV`.
    PpmV,
    /// `\0MPP`.
    PpmLe,
}

/// The header.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Header {
    /// The magic.
    pub magic: Magic,
    /// The byte order.
    pub order: Endian,
    /// Its length: 0x2C (v0) or 0x44 (v1).
    pub len: usize,
    /// The banner's bytes (36 or 0x3C), padding included.
    pub banner: Vec<u8>,
    /// The letter's four bytes.
    pub letter: [u8; 4],
}

impl Header {
    /// The version: 0 or 1.
    #[must_use]
    pub fn version(&self) -> u8 {
        u8::from(self.len == HEADER_V1)
    }

    /// Whether banner and letter are all zero (a content package).
    #[must_use]
    pub fn is_ucp(&self) -> bool {
        self.banner.iter().all(|b| *b == 0) && self.letter == [0; 4]
    }

    /// The banner's text fields: split at `\n`, each cut at the first NUL or `0xFF` pad byte (field 0 the SW version `V
    /// a4.08`, field 1 the date when there is one, field 2 the type designator).
    #[must_use]
    pub fn banner_fields(&self) -> Vec<String> {
        let end = self
            .banner
            .iter()
            .position(|b| *b == 0 || *b == 0xFF)
            .unwrap_or(self.banner.len());
        self.banner
            .get(..end)
            .unwrap_or_default()
            .split(|b| *b == b'\n')
            .map(|f| f.iter().map(|b| char::from(*b)).collect())
            .collect()
    }

    /// The letter, cut at the first NUL or `0xFF` (`X`, `C`, `AA`; empty in a UCP).
    #[must_use]
    pub fn letter_text(&self) -> String {
        self.letter
            .iter()
            .take_while(|b| **b != 0 && **b != 0xFF)
            .map(|b| char::from(*b))
            .collect()
    }
}

/// One sub-entry.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Sub {
    /// Its offset in the window.
    pub at: usize,
    /// The id (a language number, a tone number, or a FourCC as `u32`).
    pub id: u32,
    /// The length field.
    pub len: u32,
    /// The name, natural order in both byte orders (`COMM`, `ENGL`).
    pub name: [u8; 4],
    /// The four flag bytes (`flags1` selects a TEXT body's coding).
    pub flags: [u8; 4],
    /// The body's range in the window.
    pub body: core::ops::Range<usize>,
}

impl Sub {
    /// The name as text.
    #[must_use]
    pub fn name_text(&self) -> String {
        self.name
            .iter()
            .take_while(|b| **b != 0)
            .map(|b| char::from(*b))
            .collect()
    }
}

/// How a chunk's sub-entry list read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SubList {
    /// Walked to its terminator.
    Terminated,
    /// Walked to the chunk's end without a terminator.
    Unterminated,
    /// Kept as opaque bytes: the list does not follow the grammar.
    Opaque,
}

/// A chunk's stored checksum against the computed one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChunkSum {
    /// The stored value.
    pub stored: u32,
    /// Σ u32 over `[chunk + 4, chunk + len)`.
    pub computed: u32,
}

impl ChunkSum {
    /// `Some(true)` when they agree, `Some(false)` when not, `None` for a stored 0 (not present).
    #[must_use]
    pub fn verdict(&self) -> Option<bool> {
        (self.stored != 0).then_some(self.stored == self.computed)
    }
}

/// One chunk.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Chunk {
    /// Its offset.
    pub at: usize,
    /// The length field.
    pub len: u32,
    /// The tag in natural order (`TEXT`; reversed on disk in LE windows).
    pub tag: [u8; 4],
    /// The id: an ASCII stamp (`JES0343`, `00.01.00`), NUL-padded.
    pub id: [u8; 8],
    /// The checksum.
    pub sum: ChunkSum,
    /// The sub-entries.
    pub subs: Vec<Sub>,
    /// How the list read.
    pub list: SubList,
}

impl Chunk {
    /// The tag as text (`CDB\0` → `CDB`).
    #[must_use]
    pub fn tag_text(&self) -> String {
        self.tag
            .iter()
            .take_while(|b| **b != 0)
            .map(|b| char::from(*b))
            .collect()
    }

    /// The id as text, cut at the first NUL.
    #[must_use]
    pub fn id_text(&self) -> String {
        self.id
            .iter()
            .take_while(|b| **b != 0)
            .map(|b| char::from(*b))
            .collect()
    }

    /// The window range of the whole chunk.
    #[must_use]
    pub fn range(&self) -> core::ops::Range<usize> {
        self.at..self.at.saturating_add(self.len as usize)
    }
}

/// What stopped the chunk walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum End {
    /// The `DUMFILE` terminator, ending at this offset.
    Dumfile(usize),
    /// A chunk that leaves the window, at its offset.
    Truncated(usize),
    /// A length below the chunk header, at its offset.
    BadLength(usize),
    /// The window ended between chunks, at this offset.
    Eof(usize),
    /// [`MAX_CHUNKS`] reached.
    TooMany,
}

/// A parsed window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ppm {
    /// The header.
    pub header: Header,
    /// The chunks, in window order (the terminator not included).
    pub chunks: Vec<Chunk>,
    /// What ended the walk.
    pub end: End,
    /// Bytes after the terminator.
    pub trailing: usize,
    /// Whether all trailing bytes are `0xFF` (an erased window tail, as a die holds it).
    pub trailing_erased: bool,
}

/// Why a window was not parsed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum PpmError {
    /// No PPM magic at offset 0.
    #[error("no PPM magic (PPM\\0, PPMV or \\0MPP) at offset 0")]
    NoMagic,
    /// Shorter than its header.
    #[error("{len} bytes: shorter than a PPM header")]
    Short {
        /// The window's length.
        len: usize,
    },
}

/// The magic at the start of `data`.
#[must_use]
pub fn magic(data: &[u8]) -> Option<Magic> {
    match data.get(..4)? {
        m if m == MAGIC_BE => Some(Magic::Ppm),
        m if m == MAGIC_V => Some(Magic::PpmV),
        m if m == MAGIC_LE => Some(Magic::PpmLe),
        _ => None,
    }
}

fn align4(x: usize) -> Option<usize> {
    x.checked_add(3).map(|v| v & !3)
}

fn sum32(order: Endian, data: &[u8]) -> u32 {
    data.chunks(4).fold(0u32, |acc, w| {
        let mut b = [0u8; 4];
        for (d, s) in b.iter_mut().zip(w) {
            *d = *s;
        }
        acc.wrapping_add(order.u32_from_bytes(b))
    })
}

/// Walks one chunk's sub-entries: `(subs, list)`.
fn subs(data: &[u8], order: Endian, start: usize, end: usize) -> (Vec<Sub>, SubList) {
    let mut out = Vec::new();
    let mut at = start;
    while at.checked_add(SUB_HDR).is_some_and(|e| e <= end) {
        if out.len() >= MAX_SUBS {
            return (out, SubList::Opaque);
        }
        let (Some(id), Some(len)) = (order.u32(data, at), order.u32(data, at.saturating_add(4))) else {
            return (out, SubList::Opaque);
        };
        let eff = (len as usize).max(SUB_HDR);
        if id == 0 && len <= SUB_HDR as u32 {
            // the terminator: it must end the chunk (after alignment)
            let after = at.saturating_add(eff);
            return if align4(after) == Some(end) || after == end {
                (out, SubList::Terminated)
            } else {
                (out, SubList::Opaque)
            };
        }
        let Some(stop) = at.checked_add(eff).filter(|s| *s <= end) else {
            return (out, SubList::Opaque);
        };
        let name: [u8; 4] = data
            .get(at.saturating_add(8)..at.saturating_add(12))
            .and_then(|b| b.try_into().ok())
            .unwrap_or([0; 4]);
        let flags: [u8; 4] = data
            .get(at.saturating_add(12)..at.saturating_add(16))
            .and_then(|b| b.try_into().ok())
            .unwrap_or([0; 4]);
        out.push(Sub {
            at,
            id,
            len,
            name,
            flags,
            body: at.saturating_add(SUB_HDR)..stop,
        });
        at = align4(stop).unwrap_or(end);
    }
    if at == end {
        (out, SubList::Unterminated)
    } else {
        (out, SubList::Opaque)
    }
}

/// Walks the chunks after a header of `hdr_len` bytes.
fn walk(data: &[u8], order: Endian, hdr_len: usize) -> (Vec<Chunk>, End) {
    let mut chunks = Vec::new();
    let mut at = hdr_len;
    loop {
        if chunks.len() >= MAX_CHUNKS {
            return (chunks, End::TooMany);
        }
        if at.checked_add(CHUNK_HDR).is_none_or(|e| e > data.len()) {
            return (chunks, End::Eof(at));
        }
        let (Some(stored), Some(len)) = (order.u32(data, at), order.u32(data, at.saturating_add(4))) else {
            return (chunks, End::Eof(at));
        };
        let raw_tag: [u8; 4] = data
            .get(at.saturating_add(8)..at.saturating_add(12))
            .and_then(|b| b.try_into().ok())
            .unwrap_or([0; 4]);
        let tag = match order {
            Endian::Big => raw_tag,
            Endian::Little => [raw_tag[3], raw_tag[2], raw_tag[1], raw_tag[0]],
        };
        if len == DUMFILE_LEN && tag == [0; 4] {
            let stop = at.saturating_add(DUMFILE_LEN as usize);
            return (
                chunks,
                if stop <= data.len() {
                    End::Dumfile(stop)
                } else {
                    End::Truncated(at)
                },
            );
        }
        if (len as usize) < CHUNK_HDR {
            return (chunks, End::BadLength(at));
        }
        let Some(stop) = at.checked_add(len as usize).filter(|s| *s <= data.len()) else {
            return (chunks, End::Truncated(at));
        };
        let id: [u8; 8] = data
            .get(at.saturating_add(12)..at.saturating_add(20))
            .and_then(|b| b.try_into().ok())
            .unwrap_or([0; 8]);
        let computed = sum32(order, data.get(at.saturating_add(4)..stop).unwrap_or_default());
        let opaque_tag = order == Endian::Big && &tag == b"CDB\0";
        let (sub_list, list) = if opaque_tag {
            (Vec::new(), SubList::Opaque)
        } else {
            subs(data, order, at.saturating_add(CHUNK_HDR), stop)
        };
        chunks.push(Chunk {
            at,
            len,
            tag,
            id,
            sum: ChunkSum { stored, computed },
            subs: sub_list,
            list,
        });
        at = align4(stop).unwrap_or(stop);
    }
}

impl Ppm {
    /// Parses a window: `data` starts with the magic; bytes after the terminator are counted as trailing (a die's
    /// erased window tail).
    ///
    /// # Errors
    /// [`PpmError`] when there is no magic or no room for a header.
    pub fn parse(data: &[u8]) -> Result<Ppm, PpmError> {
        let m = magic(data).ok_or(PpmError::NoMagic)?;
        let order = if m == Magic::PpmLe { Endian::Little } else { Endian::Big };
        if data.len() < HEADER_V0 {
            return Err(PpmError::Short { len: data.len() });
        }
        let v1_first = matches!(order.u32(data, 0x34), Some(0 | 0xFFFF_FFFF)) && data.len() >= HEADER_V1;
        let lens = if v1_first {
            [HEADER_V1, HEADER_V0]
        } else {
            [HEADER_V0, HEADER_V1]
        };
        let mut best: Option<(usize, Vec<Chunk>, End)> = None;
        for len in lens {
            if data.len() < len {
                continue;
            }
            let (chunks, end) = walk(data, order, len);
            let done = matches!(end, End::Dumfile(_));
            if best.is_none() || done {
                best = Some((len, chunks, end));
            }
            if done {
                break;
            }
        }
        let (len, chunks, end) = best.ok_or(PpmError::Short { len: data.len() })?;
        let banner = data.get(4..len.saturating_sub(4)).unwrap_or_default().to_vec();
        let letter: [u8; 4] = data
            .get(len.saturating_sub(4)..len)
            .and_then(|b| b.try_into().ok())
            .unwrap_or([0; 4]);
        let (trailing, trailing_erased) = match end {
            End::Dumfile(stop) => {
                let t = data.get(stop..).unwrap_or_default();
                (t.len(), t.iter().all(|b| *b == 0xFF))
            }
            _ => (0, true),
        };
        Ok(Ppm {
            header: Header {
                magic: m,
                order,
                len,
                banner,
                letter,
            },
            chunks,
            end,
            trailing,
            trailing_erased,
        })
    }

    /// Whether the walk ended on the terminator.
    #[must_use]
    pub fn complete(&self) -> bool {
        matches!(self.end, End::Dumfile(_))
    }

    /// The window's length: the terminator's end.
    #[must_use]
    pub fn len(&self) -> Option<usize> {
        match self.end {
            End::Dumfile(stop) => Some(stop),
            _ => None,
        }
    }

    /// Whether the window holds no chunk.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// The chunk with tag `tag`.
    #[must_use]
    pub fn chunk(&self, tag: &[u8; 4]) -> Option<&Chunk> {
        self.chunks.iter().find(|c| &c.tag == tag)
    }

    /// The languages: the `TEXT` chunk's sub-entry names other than `COMM` (match by name, never by
    /// id).
    #[must_use]
    pub fn languages(&self) -> Vec<String> {
        self.chunk(b"TEXT")
            .map(|c| {
                c.subs
                    .iter()
                    .map(Sub::name_text)
                    .filter(|n| n != "COMM" && !n.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The chunks whose stored sum disagrees with the computed one.
    #[must_use]
    pub fn bad_sums(&self) -> usize {
        self.chunks.iter().filter(|c| c.sum.verdict() == Some(false)).count()
    }
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use alloc::vec::Vec;

    use super::{End, Endian, Magic, Ppm, SubList, magic};

    /// A chunk with `subs` (name, body) and a terminator of length `tl`, in `order`.
    fn chunk(order: Endian, tag: &[u8; 4], subs: &[(&[u8; 4], &[u8])], tl: u32, sum_ok: bool) -> Vec<u8> {
        let w = |v: u32| match order {
            Endian::Big => v.to_be_bytes(),
            Endian::Little => v.to_le_bytes(),
        };
        let mut body = Vec::new();
        for (i, (name, b)) in subs.iter().enumerate() {
            body.extend_from_slice(&w(i as u32 + 1));
            body.extend_from_slice(&w(0x10 + b.len() as u32));
            body.extend_from_slice(*name);
            body.extend_from_slice(&[0x98, 0, 0, 0]);
            body.extend_from_slice(b);
            while body.len() % 4 != 0 {
                body.push(0xFF);
            }
        }
        body.extend_from_slice(&w(0));
        body.extend_from_slice(&w(tl));
        body.extend_from_slice(&[0; 8]);
        let mut head = Vec::new();
        head.extend_from_slice(&w(0x14 + body.len() as u32));
        let t = match order {
            Endian::Big => *tag,
            Endian::Little => [tag[3], tag[2], tag[1], tag[0]],
        };
        head.extend_from_slice(&t);
        head.extend_from_slice(b"V1.0\0\0\0\0");
        let mut all = head.clone();
        all.extend_from_slice(&body);
        let sum = all.chunks(4).fold(0u32, |a, c| {
            let v = [c[0], c[1], c[2], c[3]];
            a.wrapping_add(order.u32_from_bytes(v))
        });
        let mut out = w(if sum_ok { sum } else { sum ^ 1 }).to_vec();
        out.extend_from_slice(&all);
        out
    }

    fn window(order: Endian, chunks: &[Vec<u8>], tail: usize) -> Vec<u8> {
        let mut v = match order {
            Endian::Big => b"PPM\0".to_vec(),
            Endian::Little => b"\0MPP".to_vec(),
        };
        let mut banner = b"V a1.00\n01-02-03\nXX-9\n(c) Test".to_vec();
        banner.resize(36, 0);
        v.extend_from_slice(&banner);
        v.extend_from_slice(b"q\0\0\0");
        for c in chunks {
            v.extend_from_slice(c);
        }
        let w = |x: u32| match order {
            Endian::Big => x.to_be_bytes(),
            Endian::Little => x.to_le_bytes(),
        };
        v.extend_from_slice(&w(0));
        v.extend_from_slice(&w(0x24));
        v.extend_from_slice(&[0; 4]);
        v.extend_from_slice(b"DUMFILE\0");
        v.extend_from_slice(&w(0));
        v.extend_from_slice(&w(0x10));
        v.extend_from_slice(&[0; 8]);
        v.resize(v.len() + tail, 0xFF);
        v
    }

    #[test]
    fn a_window_walks_to_its_terminator_in_both_orders() {
        for order in [Endian::Big, Endian::Little] {
            let text = chunk(order, b"TEXT", &[(b"COMM", b"abc"), (b"ENGL", b"hello!")], 0x10, true);
            let font = chunk(order, b"FONT", &[(b"FNT1", &[1, 2, 3, 4])], 0, false);
            let w = window(order, &[text, font], 0x40);
            let p = Ppm::parse(&w).unwrap();
            assert_eq!(p.header.order, order);
            assert_eq!(p.header.version(), 0);
            assert!(p.complete());
            assert_eq!(p.len(), Some(w.len() - 0x40));
            assert_eq!((p.trailing, p.trailing_erased), (0x40, true));
            assert_eq!(p.chunks.len(), 2);
            assert_eq!(&p.chunks[0].tag, b"TEXT");
            assert_eq!(p.chunks[0].sum.verdict(), Some(true));
            assert_eq!(p.chunks[1].sum.verdict(), Some(false));
            assert_eq!(p.chunks[0].list, SubList::Terminated);
            assert_eq!(p.chunks[1].list, SubList::Terminated, "a terminator of length 0");
            assert_eq!(p.languages(), ["ENGL"]);
            assert_eq!(p.header.banner_fields()[..3], ["V a1.00", "01-02-03", "XX-9"]);
            assert_eq!(p.header.letter_text(), "q");
            assert!(!p.header.is_ucp());
            assert_eq!(p.bad_sums(), 1);
        }
    }

    #[test]
    fn magics_and_hostile_windows() {
        assert_eq!(magic(b"PPMV...."), Some(Magic::PpmV));
        assert_eq!(magic(b"\0MPP"), Some(Magic::PpmLe));
        assert_eq!(magic(b"MZ"), None);
        assert!(Ppm::parse(b"PPM\0").is_err());
        let mut w = window(
            Endian::Big,
            &[chunk(Endian::Big, b"TEXT", &[(b"ENGL", b"x")], 0x10, true)],
            0,
        );
        // a chunk that claims more than the window holds
        w[0x2C + 4..0x2C + 8].copy_from_slice(&0x10_0000u32.to_be_bytes());
        let p = Ppm::parse(&w).unwrap();
        assert!(matches!(p.end, End::Truncated(0x2C)));
        // a length below the chunk header
        w[0x2C + 4..0x2C + 8].copy_from_slice(&3u32.to_be_bytes());
        assert!(matches!(Ppm::parse(&w).unwrap().end, End::BadLength(0x2C)));
        // random bytes behind a magic never panic
        let mut r = 0x1234_5678u32;
        for n in [44usize, 45, 100, 300] {
            let mut v = b"PPM\0".to_vec();
            v.extend((0..n).map(|_| {
                r = r.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (r >> 16) as u8
            }));
            let _ = Ppm::parse(&v);
        }
    }
}
