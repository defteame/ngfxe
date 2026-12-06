// SPDX-License-Identifier: MPL-2.0

//! 7z archives (`7zFormat.txt` of the 7-Zip distribution, public domain), written from the spec rather than by a 7z
//! library: the 32-byte signature header (`7z\xBC\xAF\x27\x1C`, version 0.4, the start header's CRC-32 over the next
//! header's offset, size and CRC-32), the packed streams, then a plain (unencoded) header — `kMainStreamsInfo` with one
//! folder per block (a `Copy` coder, or an `LZMA` coder with its five property bytes), the sub-streams' sizes and
//! CRC-32s, and `kFilesInfo` with UTF-16 names and the empty-stream bits of directories. The Care packages' 7z
//! `archive.dpc` files are one solid LZMA block; the builder also writes non-solid archives and empty files so both
//! walks are tried. Its CRC-32s are the kit's bit-by-bit reference's ([`crate::reference::crc32`]), as the other
//! builders' are, never the parser's own `crc32fast`.

use lzma_rust2::{LzmaOptions, LzmaWriter};

use crate::reference::crc32;

/// A member: a file with its bytes, or a directory (`None`).
#[derive(Clone, Debug)]
pub struct Member {
    /// The name, `/`-separated.
    pub name: String,
    /// The bytes; `None` for a directory.
    pub data: Option<Vec<u8>>,
}

impl Member {
    /// A file.
    #[must_use]
    pub fn file(name: &str, data: &[u8]) -> Member {
        Member {
            name: name.to_owned(),
            data: Some(data.to_vec()),
        }
    }

    /// A directory.
    #[must_use]
    pub fn dir(name: &str) -> Member {
        Member {
            name: name.to_owned(),
            data: None,
        }
    }
}

/// How the blocks are coded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coding {
    /// `Copy` (method id `00`).
    Copy,
    /// `LZMA` (method id `03 01 01`), with a 1 MiB dictionary.
    Lzma,
}

/// 7-Zip's variable-length number.
fn number(out: &mut Vec<u8>, v: u64) {
    let mut first = 0u8;
    let mut mask = 0x80u8;
    let mut i = 0;
    while i < 8 {
        if v < (1u64 << (7 * (i + 1))) {
            first |= (v >> (8 * i)) as u8;
            break;
        }
        first |= mask;
        mask >>= 1;
        i += 1;
    }
    out.push(first);
    for j in 0..i {
        out.push((v >> (8 * j)) as u8);
    }
}

/// A raw LZMA stream of `payload` (no header, no end marker) and its five property bytes.
#[allow(clippy::large_stack_frames)]
fn lzma(payload: &[u8]) -> (Vec<u8>, [u8; 5]) {
    let mut opts = LzmaOptions::with_preset(6);
    opts.dict_size = 1 << 20;
    let mut props = [0u8; 5];
    props[0] = opts.get_props();
    props[1..].copy_from_slice(&opts.dict_size.to_le_bytes());
    let mut w = LzmaWriter::new_no_header(Vec::new(), &opts, false).expect("encoder");
    std::io::Write::write_all(&mut w, payload).expect("encode");
    (w.finish().expect("finish"), props)
}

/// A 7z archive of `members`: one block for all files when `solid`, else one per file (empty files and
/// directories are empty streams).
///
/// # Panics
/// If the encoder fails (it does not on in-memory output).
#[must_use]
pub fn build(members: &[Member], coding: Coding, solid: bool) -> Vec<u8> {
    let streams: Vec<&Vec<u8>> = members
        .iter()
        .filter_map(|m| m.data.as_ref())
        .filter(|d| !d.is_empty())
        .collect();
    let groups: Vec<Vec<&Vec<u8>>> = if solid {
        if streams.is_empty() {
            Vec::new()
        } else {
            vec![streams.clone()]
        }
    } else {
        streams.iter().map(|s| vec![*s]).collect()
    };
    // the packed streams
    let mut packed = Vec::new();
    let mut pack_sizes = Vec::new();
    let mut coders = Vec::new();
    for g in &groups {
        let plain: Vec<u8> = g.iter().flat_map(|s| s.iter().copied()).collect();
        let (bytes, props) = match coding {
            Coding::Copy => (plain.clone(), None),
            Coding::Lzma => {
                let (b, p) = lzma(&plain);
                (b, Some(p))
            }
        };
        pack_sizes.push(bytes.len() as u64);
        packed.extend(bytes);
        coders.push((props, plain.len() as u64));
    }
    // the header
    let mut h = vec![0x01]; // kHeader
    if !groups.is_empty() {
        h.push(0x04); // kMainStreamsInfo
        h.push(0x06); // kPackInfo
        number(&mut h, 0);
        number(&mut h, groups.len() as u64);
        h.push(0x09); // kSize
        for s in &pack_sizes {
            number(&mut h, *s);
        }
        h.push(0x00);
        h.push(0x07); // kUnPackInfo
        h.push(0x0B); // kFolder
        number(&mut h, groups.len() as u64);
        h.push(0x00); // not external
        for (props, _) in &coders {
            number(&mut h, 1); // one coder
            match props {
                None => {
                    h.push(0x01);
                    h.push(0x00);
                }
                Some(p) => {
                    h.push(0x23); // id size 3, has properties
                    h.extend_from_slice(&[0x03, 0x01, 0x01]);
                    number(&mut h, 5);
                    h.extend_from_slice(p);
                }
            }
        }
        h.push(0x0C); // kCodersUnPackSize
        for (_, n) in &coders {
            number(&mut h, *n);
        }
        h.push(0x00);
        h.push(0x08); // kSubStreamsInfo
        h.push(0x0D); // kNumUnPackStream
        for g in &groups {
            number(&mut h, g.len() as u64);
        }
        h.push(0x09); // kSize: every sub-stream but the last of each folder
        for g in &groups {
            for s in &g[..g.len() - 1] {
                number(&mut h, s.len() as u64);
            }
        }
        h.push(0x0A); // kCRC
        h.push(0x01); // all defined
        for g in &groups {
            for s in g {
                h.extend_from_slice(&crc32(s).to_le_bytes());
            }
        }
        h.push(0x00);
        h.push(0x00);
    }
    h.push(0x05); // kFilesInfo
    number(&mut h, members.len() as u64);
    let empty: Vec<bool> = members
        .iter()
        .map(|m| m.data.as_ref().is_none_or(Vec::is_empty))
        .collect();
    if empty.iter().any(|e| *e) {
        let bits = bitfield(&empty);
        h.push(0x0E); // kEmptyStream
        number(&mut h, bits.len() as u64);
        h.extend(bits);
        let files: Vec<bool> = members
            .iter()
            .filter(|m| m.data.as_ref().is_none_or(Vec::is_empty))
            .map(|m| m.data.is_some())
            .collect();
        let bits = bitfield(&files);
        h.push(0x0F); // kEmptyFile
        number(&mut h, bits.len() as u64);
        h.extend(bits);
    }
    let mut names = vec![0x00]; // not external
    for m in members {
        for u in m.name.encode_utf16() {
            names.extend_from_slice(&u.to_le_bytes());
        }
        names.extend_from_slice(&[0, 0]);
    }
    h.push(0x11); // kName
    number(&mut h, names.len() as u64);
    h.extend(names);
    h.push(0x00);
    h.push(0x00);
    // the signature header
    let mut start = Vec::new();
    start.extend_from_slice(&(packed.len() as u64).to_le_bytes());
    start.extend_from_slice(&(h.len() as u64).to_le_bytes());
    start.extend_from_slice(&crc32(&h).to_le_bytes());
    let mut out = vec![0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C, 0, 4];
    out.extend_from_slice(&crc32(&start).to_le_bytes());
    out.extend(start);
    out.extend(packed);
    out.extend(h);
    out
}

/// Bits, most significant first, padded to a byte.
fn bitfield(v: &[bool]) -> Vec<u8> {
    let mut out = vec![0u8; v.len().div_ceil(8)];
    for (i, b) in v.iter().enumerate() {
        if *b {
            out[i / 8] |= 0x80 >> (i % 8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Coding, Member, build, number};

    #[test]
    fn numbers_and_headers() {
        let mut v = Vec::new();
        number(&mut v, 0x7F);
        number(&mut v, 0x80);
        number(&mut v, 0x1234_5678);
        // 0x12345678 needs 29 bits: four extra bytes, the first byte 0xF0 with no bits of the value left
        assert_eq!(v, [0x7F, 0x80, 0x80, 0xF0, 0x78, 0x56, 0x34, 0x12]);
        let a = build(&[Member::file("a.txt", b"hello"), Member::dir("d")], Coding::Copy, true);
        assert_eq!(&a[..6], &[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]);
        assert_eq!(&a[32..37], b"hello");
    }
}
