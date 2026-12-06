// SPDX-License-Identifier: MPL-2.0

//! PPM and UCP windows: the header (v0 `0x2C` or v1 `0x44`, big- or little-endian), chunks
//! `{u32 checksum, u32 len, tag[4] (reversed in LE), id[8], sub-entries}` with the checksum Σ u32 over
//! `[chunk + 4, chunk + len)` in the window's order ([`crate::reference::ppm_chunk_sum`]), sub-entries
//! `{u32 id, u32 len, name[4], flags[4], body}` padded to 4 (`0xFF` in `TEXT`, `0x00` elsewhere), each list closed by
//! `{0, 0x10 (0 in FONT), 0, 0}`, and the `DUMFILE` terminator. The UCP's `FMAN` entries, as measured: offsets
//! relative to entry + 0x10, the path at `0x30`, the name after it, the data after the name, UTF-16 in the window's
//! order with `align2(len + 1)` units, the CRC by [`crate::reference::fman_crc`] (folders `0x0000FFFF`). Validated by:
//! the chunk sums on every non-terminator chunk of 60 images and 647/647 in 53 PPMs, the CRC on 1,858/1,858 files,
//! 3,059/3,059 entries regenerated.

use crate::reference::{fman_crc, ppm_chunk_sum};

/// What a chunk's stored checksum holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sum {
    /// The computed sum.
    Correct,
    /// 0: "not present" (operator-tool UCPs).
    Zero,
    /// A wrong value.
    Wrong,
}

/// One sub-entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubSpec {
    /// The id.
    pub id: u32,
    /// The name (natural order in both byte orders).
    pub name: [u8; 4],
    /// The flags.
    pub flags: [u8; 4],
    /// The body.
    pub body: Vec<u8>,
}

/// One chunk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkSpec {
    /// The tag, natural order.
    pub tag: [u8; 4],
    /// The id stamp.
    pub id: [u8; 8],
    /// The sub-entries.
    pub subs: Vec<SubSpec>,
    /// The terminator's length field (`0x10`, or 0 in `FONT`); `None`: no terminator.
    pub terminator: Option<u32>,
    /// Raw bytes instead of a sub-entry list (the big-endian `CDB\0`).
    pub opaque: Option<Vec<u8>>,
    /// The stored checksum.
    pub sum: Sum,
}

impl ChunkSpec {
    /// A chunk of `subs` with the usual terminator and a correct sum.
    #[must_use]
    pub fn new(tag: &[u8; 4], id: &[u8], subs: Vec<SubSpec>) -> ChunkSpec {
        let mut i = [0u8; 8];
        i[..id.len().min(8)].copy_from_slice(&id[..id.len().min(8)]);
        ChunkSpec {
            tag: *tag,
            id: i,
            subs,
            terminator: Some(if tag == b"FONT" { 0 } else { 0x10 }),
            opaque: None,
            sum: Sum::Correct,
        }
    }
}

/// A window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowSpec {
    /// Big-endian (`PPM\0`) or little-endian (`\0MPP`).
    pub big_endian: bool,
    /// The `PPMV` magic instead of `PPM\0` (big-endian only).
    pub ppmv: bool,
    /// The v1 (`0x44`) header.
    pub v1: bool,
    /// The banner (padded with NUL to 36 or `0x3C` bytes).
    pub banner: Vec<u8>,
    /// The letter.
    pub letter: [u8; 4],
    /// The chunks.
    pub chunks: Vec<ChunkSpec>,
    /// `0xFF` bytes after the terminator (a die's erased window tail).
    pub tail: usize,
}

impl WindowSpec {
    /// A big-endian v0 language pack with a synthetic banner, letter `t`.
    #[must_use]
    pub fn ppm(chunks: Vec<ChunkSpec>) -> WindowSpec {
        WindowSpec {
            big_endian: true,
            ppmv: false,
            v1: false,
            banner: b"V z9.99\n01-01-01\nZZ-0\n(c) Test".to_vec(),
            letter: *b"t\0\0\0",
            chunks,
            tail: 0,
        }
    }

    /// A big-endian v0 content package (zero banner and letter) holding `entries`.
    #[must_use]
    pub fn ucp(entries: &[FmanEntry]) -> WindowSpec {
        WindowSpec {
            big_endian: true,
            ppmv: false,
            v1: false,
            banner: Vec::new(),
            letter: [0; 4],
            chunks: vec![fman_chunk(entries, true)],
            tail: 0,
        }
    }
}

fn word(big: bool, v: u32) -> [u8; 4] {
    if big { v.to_be_bytes() } else { v.to_le_bytes() }
}

fn chunk_bytes(c: &ChunkSpec, big: bool) -> Vec<u8> {
    let mut body = Vec::new();
    if let Some(raw) = &c.opaque {
        body.extend_from_slice(raw);
    } else {
        let pad = if &c.tag == b"TEXT" { 0xFF } else { 0x00 };
        for s in &c.subs {
            body.extend_from_slice(&word(big, s.id));
            body.extend_from_slice(&word(big, 0x10 + s.body.len() as u32));
            body.extend_from_slice(&s.name);
            body.extend_from_slice(&s.flags);
            body.extend_from_slice(&s.body);
            while body.len() % 4 != 0 {
                body.push(pad);
            }
        }
        if let Some(tl) = c.terminator {
            body.extend_from_slice(&word(big, 0));
            body.extend_from_slice(&word(big, tl));
            body.extend_from_slice(&[0; 8]);
        }
    }
    let tag = if big {
        c.tag
    } else {
        [c.tag[3], c.tag[2], c.tag[1], c.tag[0]]
    };
    let mut rest = Vec::new();
    rest.extend_from_slice(&word(big, 0x14 + body.len() as u32));
    rest.extend_from_slice(&tag);
    rest.extend_from_slice(&c.id);
    rest.extend_from_slice(&body);
    let sum = ppm_chunk_sum(&rest, big);
    let stored = match c.sum {
        Sum::Correct => sum,
        Sum::Zero => 0,
        Sum::Wrong => sum ^ 0x0101_0101,
    };
    let mut out = word(big, stored).to_vec();
    out.extend_from_slice(&rest);
    out
}

/// Builds the window.
#[must_use]
pub fn window(spec: &WindowSpec) -> Vec<u8> {
    let big = spec.big_endian;
    let mut v = if !big {
        b"\0MPP".to_vec()
    } else if spec.ppmv {
        b"PPMV".to_vec()
    } else {
        b"PPM\0".to_vec()
    };
    let banner_len = if spec.v1 { 0x3C } else { 36 };
    let mut banner = spec.banner.clone();
    banner.resize(banner_len, 0);
    v.extend_from_slice(&banner);
    v.extend_from_slice(&spec.letter);
    for c in &spec.chunks {
        v.extend_from_slice(&chunk_bytes(c, big));
    }
    v.extend_from_slice(&word(big, 0));
    v.extend_from_slice(&word(big, 0x24));
    v.extend_from_slice(&[0; 4]);
    v.extend_from_slice(b"DUMFILE\0");
    v.extend_from_slice(&word(big, 0));
    v.extend_from_slice(&word(big, 0x10));
    v.extend_from_slice(&[0; 8]);
    v.resize(v.len() + spec.tail, 0xFF);
    v
}

/// One content-list entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FmanEntry {
    /// The folder path (`/Gallery/Tones/`; empty at the root).
    pub path: String,
    /// The name.
    pub name: String,
    /// The bytes (empty for a folder).
    pub data: Vec<u8>,
    /// The type (2 = folder).
    pub typ: u32,
    /// The attributes.
    pub attrs: [u8; 4],
    /// `(year, month, day, hour, minute, second)`.
    pub time: (u16, u8, u8, u8, u8, u8),
}

impl FmanEntry {
    /// A file.
    #[must_use]
    pub fn file(path: &str, name: &str, typ: u32, data: &[u8]) -> FmanEntry {
        FmanEntry {
            path: path.to_owned(),
            name: name.to_owned(),
            data: data.to_vec(),
            typ,
            attrs: [1, 0, 0, 0],
            time: (2003, 11, 3, 10, 2, 0),
        }
    }

    /// A folder.
    #[must_use]
    pub fn folder(path: &str, name: &str) -> FmanEntry {
        FmanEntry {
            typ: 2,
            attrs: [0; 4],
            ..FmanEntry::file(path, name, 2, &[])
        }
    }
}

fn utf16(s: &str, big: bool) -> (Vec<u8>, u32) {
    let mut units: Vec<u16> = s.encode_utf16().collect();
    units.push(0);
    if !units.len().is_multiple_of(2) {
        units.push(0);
    }
    let bytes = units
        .iter()
        .flat_map(|u| if big { u.to_be_bytes() } else { u.to_le_bytes() })
        .collect();
    (bytes, units.len() as u32)
}

/// The `FMAN` chunk (id `00.01.00`) of `entries`.
#[must_use]
pub fn fman_chunk(entries: &[FmanEntry], big: bool) -> ChunkSpec {
    let subs = entries
        .iter()
        .map(|e| {
            let (path, path_units) = utf16(&e.path, big);
            let (name, name_units) = utf16(&e.name, big);
            let name_off = 0x30 + 2 * path_units;
            let data_off = name_off + 2 * name_units;
            let crc = if e.typ == 2 {
                0x0000_FFFF
            } else {
                u32::from(fman_crc(&e.data))
            };
            let mut b = Vec::new();
            for v in [
                name_off,
                name_units,
                data_off,
                e.data.len() as u32,
                0x30,
                path_units,
                crc,
                0,
            ] {
                b.extend_from_slice(&word(big, v));
            }
            let (y, mo, d, h, mi, s) = e.time;
            b.extend_from_slice(&if big { y.to_be_bytes() } else { y.to_le_bytes() });
            b.extend_from_slice(&[mo, d, h, mi, s, 0]);
            b.extend_from_slice(&word(big, e.typ));
            b.extend_from_slice(&e.attrs);
            b.extend_from_slice(&path);
            b.extend_from_slice(&name);
            b.extend_from_slice(&e.data);
            while b.len() % 4 != 0 {
                b.push(0);
            }
            SubSpec {
                id: 1,
                name: [0; 4],
                flags: [0; 4],
                body: b,
            }
        })
        .collect();
    ChunkSpec::new(b"FMAN", b"00.01.00", subs)
}

#[cfg(test)]
mod tests {
    use super::{ChunkSpec, FmanEntry, SubSpec, WindowSpec, window};

    #[test]
    fn windows_have_their_header_and_terminator() {
        let w = window(&WindowSpec::ppm(vec![ChunkSpec::new(
            b"TEXT",
            b"XYZ0001",
            vec![SubSpec {
                id: 1,
                name: *b"ENGL",
                flags: [0x80, 0, 0, 0],
                body: vec![0, 1, 0, 2, 0],
            }],
        )]));
        assert_eq!(&w[..4], b"PPM\0");
        assert_eq!(&w[w.len() - 0x18..w.len() - 0x10], b"DUMFILE\0");
        let u = window(&WindowSpec::ucp(&[
            FmanEntry::folder("/Gallery/", "Tones"),
            FmanEntry::file("/Gallery/Tones/", "a.mid", 0x40002, b"MThd"),
        ]));
        assert_eq!(&u[0x2C + 8..0x2C + 12], b"FMAN");
        assert!(u[4..0x2C].iter().all(|b| *b == 0));
    }
}
