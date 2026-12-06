// SPDX-License-Identifier: MPL-2.0

//! RAR archives for the RAR reader's tests: the RAR 4 and RAR 5 containers — their blocks, sizes, flags and CRCs, as
//! RARLAB's RAR 5.0 technical note and libarchive's RAR reader describe them — around members **stored**, or laid as a
//! **literal-only stream** under one fixed, hand-built code: every byte its own 8-bit codeword (RAR 2.9: 255 of them,
//! the byte `FF` and the end of the stream two 9-bit ones), behind the table that declares that code. There is no
//! compressor here and none may be added (nothing in git may be describable as a RAR-compatible archiver): nothing
//! finds a match or chooses a table, and a literal-only stream is longer than its bytes. What the reader's coders do
//! beyond literals — matches, PPMd, the filters — is read from real archives outside git (a corpus, a person's own
//! library), never made here.
//!
//! Validated by: Windows' bsdtar (libarchive 3.8.9) extracts every archive of `ngfxe-fmt-archive`'s synthetic tests
//! to the same bytes, RAR 4 and RAR 5, stored and literal-only, solid included where it reads solid archives (a
//! differential run outside git).

use crate::reference::crc32;

/// How a member's bytes are laid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lay {
    /// Stored as they are.
    Stored,
    /// A literal-only stream under the fixed code.
    Literal,
}

/// One member.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// The name, `/` between folders.
    pub name: String,
    /// The bytes (empty for a directory).
    pub data: Vec<u8>,
    /// How they are laid.
    pub lay: Lay,
    /// A directory.
    pub dir: bool,
    /// It continues the previous member's stream (a solid archive's later member).
    pub solid: bool,
    /// It continues in the next volume (its data here is all of it, flagged as cut).
    pub split: bool,
    /// Marked as a password's (its data laid as given: the reader must refuse it, never read it).
    pub encrypted: bool,
    /// The CRC-32 its header states, when not the bytes' own (a damaged member).
    pub crc: Option<u32>,
    /// Bytes laid as its packed data, marked compressed, in place of its own laid `lay` (a damaged stream, for the
    /// hostile tests).
    pub raw: Option<Vec<u8>>,
}

impl Member {
    /// A file laid `lay`.
    #[must_use]
    pub fn file(name: &str, data: &[u8], lay: Lay) -> Member {
        Member {
            name: name.to_owned(),
            data: data.to_vec(),
            lay,
            dir: false,
            solid: false,
            split: false,
            encrypted: false,
            crc: None,
            raw: None,
        }
    }

    /// A directory.
    #[must_use]
    pub fn dir(name: &str) -> Member {
        Member {
            dir: true,
            ..Member::file(name, &[], Lay::Stored)
        }
    }
}

/// The archive's own flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Archive {
    /// A volume of several.
    pub volume: bool,
    /// Its headers a password's (the reader refuses the archive).
    pub encrypted_headers: bool,
    /// Without its end block.
    pub no_end: bool,
}

// ---- the bits of a literal-only stream ----------------------------------------------------------------------------

/// Bits written most significant first, as both coders read them.
#[derive(Default)]
struct BitWriter {
    bytes: Vec<u8>,
    used: u32,
}

impl BitWriter {
    fn put(&mut self, value: u32, n: u32) {
        for k in (0..n).rev() {
            if self.used == 0 {
                self.bytes.push(0);
            }
            if (value >> k) & 1 != 0
                && let Some(last) = self.bytes.last_mut()
            {
                *last |= 0x80 >> self.used;
            }
            self.used = (self.used + 1) & 7;
        }
    }

    /// The bits in the last byte (8 when it is full).
    fn last_bits(&self) -> u32 {
        if self.used == 0 { 8 } else { self.used }
    }
}

/// RAR 2.9's literal-only stream for `data`: with its tables when `tables` (a member that starts a run,
/// or whose predecessor asked for new tables), then each byte, then the end of the member (symbol 256, "a new file
/// follows", and whether its tables are new: `next_tables`).
#[must_use]
pub fn rar29_literals(data: &[u8], tables: bool, next_tables: bool) -> Vec<u8> {
    let mut w = BitWriter::default();
    if tables {
        w.put(0, 1); // an LZ block, not PPMd
        w.put(0, 1); // the old lengths dropped
        // the precode's 20 lengths: 8 → 2, 9 → 2, 17 → 2, 18 → 3, 19 → 3
        for sym in 0..20u32 {
            let l = match sym {
                8 | 9 | 17 => 2,
                18 | 19 => 3,
                _ => 0,
            };
            w.put(l, 4);
        }
        // the precode's codewords (canonical: 8 00, 9 01, 17 10, 18 110, 19 111)
        let len8 = |w: &mut BitWriter| w.put(0b00, 2);
        let len9 = |w: &mut BitWriter| w.put(0b01, 2);
        let repeat = |w: &mut BitWriter, n: u32| {
            w.put(0b10, 2);
            w.put(n - 11, 7);
        };
        // the main code: 255 lengths of 8, two of 9, then 42 zeros; the offset, low offset and length codes: zeros
        len8(&mut w);
        repeat(&mut w, 138);
        repeat(&mut w, 116);
        len9(&mut w);
        len9(&mut w);
        w.put(0b111, 3);
        w.put(138 - 11, 7);
        w.put(0b110, 3);
        w.put(9 - 3, 3);
    }
    for &b in data {
        if b == 0xFF {
            w.put(0b1_1111_1110, 9);
        } else {
            w.put(u32::from(b), 8);
        }
    }
    w.put(0b1_1111_1111, 9); // symbol 256
    w.put(0, 1); // a new file follows
    w.put(u32::from(next_tables), 1);
    w.bytes
}

/// The most bytes one literal block carries: a block's size field holds at most three bytes.
const BLOCK_DATA: usize = 1 << 20;

/// RAR 5's literal-only stream for `data`: blocks of at most 1 MiB, the first with its
/// table when `table`, the last flagged so, each byte its own 8-bit codeword.
#[must_use]
pub fn rar5_literals(data: &[u8], table: bool) -> Vec<u8> {
    let chunks: Vec<&[u8]> = if data.is_empty() {
        vec![data]
    } else {
        data.chunks(BLOCK_DATA).collect()
    };
    let last = chunks.len() - 1;
    let mut out = Vec::new();
    for (i, chunk) in chunks.iter().enumerate() {
        out.extend(rar5_block(chunk, table && i == 0, i == last));
    }
    out
}

/// One literal block: its header, then (with `table`) the table, then the bytes.
fn rar5_block(data: &[u8], table: bool, last: bool) -> Vec<u8> {
    let mut w = BitWriter::default();
    if table {
        // the bit lengths' code's 20 lengths, a nibble each: 8 → 1, 17 → 2, 19 → 2
        for sym in 0..20u32 {
            let l = match sym {
                8 => 1,
                17 | 19 => 2,
                _ => 0,
            };
            w.put(l, 4);
        }
        // its codewords (canonical: 8 0, 17 10, 19 11): 256 lengths of 8, then 174 zeros
        w.put(0, 1);
        w.put(0b10, 2);
        w.put(138 - 11, 7);
        w.put(0b10, 2);
        w.put(117 - 11, 7);
        w.put(0b11, 2);
        w.put(138 - 11, 7);
        w.put(0b11, 2);
        w.put(36 - 11, 7);
    }
    for &b in data {
        w.put(u32::from(b), 8);
    }
    let bit_size = w.last_bits();
    let size = w.bytes.len();
    let (count, size_bytes): (u8, Vec<u8>) = if size < 0x100 {
        (0, vec![size as u8])
    } else if size < 0x1_0000 {
        (1, (size as u16).to_le_bytes().to_vec())
    } else {
        (2, (size as u32).to_le_bytes()[..3].to_vec())
    };
    let flags = (u8::from(table) << 7) | (u8::from(last) << 6) | (count << 3) | ((bit_size - 1) as u8);
    let check = size_bytes.iter().fold(0x5A ^ flags, |a, b| a ^ b);
    let mut out = vec![flags, check];
    out.extend_from_slice(&size_bytes);
    out.extend_from_slice(&w.bytes);
    out
}

// ---- RAR 4 ----------------------------------------------------------------------------------------------------------

fn put16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn put32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

/// A RAR 4 block: its CRC (the low half of the CRC-32 of the rest), type, flags and size, then `rest`.
fn block4(kind: u8, flags: u16, rest: &[u8]) -> Vec<u8> {
    let size = u16::try_from(7 + rest.len()).unwrap_or(u16::MAX);
    let mut b = vec![kind];
    put16(&mut b, flags);
    put16(&mut b, size);
    b.extend_from_slice(rest);
    let mut out = Vec::new();
    put16(&mut out, (crc32(&b) & 0xFFFF) as u16);
    out.extend_from_slice(&b);
    out
}

/// A RAR 4 archive of `members`.
#[must_use]
pub fn rar4(members: &[Member], a: Archive) -> Vec<u8> {
    let mut out = b"Rar!\x1A\x07\x00".to_vec();
    let main_flags = u16::from(a.volume) | (u16::from(a.encrypted_headers) << 7);
    out.extend(block4(0x73, main_flags, &[0; 6]));
    // the stream's tables come again after a member that is not continued
    for (i, m) in members.iter().enumerate() {
        let next_solid = members.get(i + 1).is_some_and(|n| n.solid);
        let packed = match (m.dir, m.lay, &m.raw) {
            (true, _, _) => Vec::new(),
            (false, _, Some(raw)) => raw.clone(),
            (false, Lay::Stored, None) => m.data.clone(),
            (false, Lay::Literal, None) => rar29_literals(&m.data, !m.solid, !next_solid),
        };
        let compressed = m.raw.is_some() || m.lay == Lay::Literal;
        let mut flags: u16 = 0x8000;
        flags |= if m.dir { 0x00E0 } else { 0x0040 };
        if m.solid {
            flags |= 0x0010;
        }
        if m.split {
            flags |= 0x0002;
        }
        if m.encrypted {
            flags |= 0x0004;
        }
        let mut rest = Vec::new();
        put32(&mut rest, packed.len() as u32);
        put32(&mut rest, m.data.len() as u32);
        rest.push(2); // Windows
        put32(&mut rest, m.crc.unwrap_or_else(|| crc32(&m.data)));
        put32(&mut rest, 0x5A21_0000); // a DOS time
        rest.push(if m.dir { 20 } else { 29 });
        rest.push(if compressed && !m.dir { 0x33 } else { 0x30 });
        put16(&mut rest, m.name.len() as u16);
        put32(&mut rest, if m.dir { 0x10 } else { 0x20 });
        rest.extend_from_slice(m.name.replace('/', "\\").as_bytes());
        out.extend(block4(0x74, flags, &rest));
        out.extend_from_slice(&packed);
    }
    if !a.no_end {
        out.extend(block4(0x7B, 0x4000, &[]));
    }
    out
}

// ---- RAR 5 ----------------------------------------------------------------------------------------------------------

fn vint(v: &mut Vec<u8>, mut x: u64) {
    loop {
        let b = (x & 0x7F) as u8;
        x >>= 7;
        if x == 0 {
            v.push(b);
            return;
        }
        v.push(b | 0x80);
    }
}

/// A RAR 5 header block: CRC-32 ‖ size ‖ `body` (its type, flags and fields), the data area not included.
fn block5(body: &[u8]) -> Vec<u8> {
    let mut sized = Vec::new();
    vint(&mut sized, body.len() as u64);
    sized.extend_from_slice(body);
    let mut out = Vec::new();
    put32(&mut out, crc32(&sized));
    out.extend_from_slice(&sized);
    out
}

/// A RAR 5 archive of `members`.
#[must_use]
pub fn rar5(members: &[Member], a: Archive) -> Vec<u8> {
    let mut out = b"Rar!\x1A\x07\x01\x00".to_vec();
    if a.encrypted_headers {
        // the archive encryption header: version 0, flags 0, a KDF count, a salt
        let mut body = Vec::new();
        vint(&mut body, 4);
        vint(&mut body, 0);
        vint(&mut body, 0);
        vint(&mut body, 0);
        body.push(15);
        body.extend_from_slice(&[0x11; 16]);
        out.extend(block5(&body));
    }
    let mut main = Vec::new();
    vint(&mut main, 1); // the main header
    vint(&mut main, 0);
    vint(
        &mut main,
        u64::from(a.volume) | (u64::from(members.iter().any(|m| m.solid)) << 2),
    );
    out.extend(block5(&main));
    for m in members {
        let packed = match (m.dir, m.lay, &m.raw) {
            (true, _, _) => Vec::new(),
            (false, _, Some(raw)) => raw.clone(),
            (false, Lay::Stored, None) => m.data.clone(),
            (false, Lay::Literal, None) => rar5_literals(&m.data, !m.solid),
        };
        let compressed = m.raw.is_some() || m.lay == Lay::Literal;
        let mut extra = Vec::new();
        if m.encrypted {
            // an encryption record: its size, its type (1), then fields the reader never reads
            let rec = [1u8, 0, 0, 15, 0x22, 0x22, 0x22, 0x22];
            vint(&mut extra, rec.len() as u64);
            extra.extend_from_slice(&rec);
        }
        let mut body = Vec::new();
        vint(&mut body, 2); // a file header
        let mut flags = 0x0002u64; // a data area
        if !extra.is_empty() {
            flags |= 0x0001;
        }
        if m.split {
            flags |= 0x0010;
        }
        vint(&mut body, flags);
        if !extra.is_empty() {
            vint(&mut body, extra.len() as u64);
        }
        vint(&mut body, packed.len() as u64);
        let file_flags = if m.dir { 0x0001 } else { 0x0004 };
        vint(&mut body, file_flags);
        vint(&mut body, m.data.len() as u64);
        vint(&mut body, if m.dir { 0x10 } else { 0x20 });
        if !m.dir {
            put32(&mut body, m.crc.unwrap_or_else(|| crc32(&m.data)));
        }
        let method = if compressed && !m.dir { 3u64 } else { 0 };
        vint(&mut body, (u64::from(m.solid) << 6) | (method << 7));
        vint(&mut body, 0); // Windows
        vint(&mut body, m.name.len() as u64);
        body.extend_from_slice(m.name.as_bytes());
        body.extend_from_slice(&extra);
        out.extend(block5(&body));
        out.extend_from_slice(&packed);
    }
    if !a.no_end {
        let mut end = Vec::new();
        vint(&mut end, 5);
        vint(&mut end, 0);
        vint(&mut end, u64::from(a.volume));
        out.extend(block5(&end));
    }
    out
}
