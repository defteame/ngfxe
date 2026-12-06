// SPDX-License-Identifier: MPL-2.0

//! DCT-3 packages and their neighbours, built in code from the measurements of the DCT-3 corpus and the formats' specs;
//! none of this shares code with the parsers it feeds, and nothing is cut from firmware — every "image" is synthetic
//! filler around the structures being tested.
//!
//! | builder | spec | validated by |
//! |---|---|---|
//! | [`gzip_member`] | RFC 1952 member (optional `FNAME`), raw DEFLATE through `miniz_oxide`'s compressor | the corpus: 36 Freeman chains, every member's CRC-32 and ISIZE |
//! | `zipcrypto_encrypt`, [`nfp`] | APPNOTE §6.1 encryption; the NFP writer classes A (`0x0B14`/`0x0003`) and B (`0x0014`/`0x0001`) | the corpus: the NFP packages' headers |
//! | [`ia_sqlite`] | a SQLite 3 file (fileformat2): page 1's schema row and table-leaf pages with overflow chains | the corpus: the collection's `_meta.sqlite` (314 rows) |
//! | [`fiasco`], [`fiasco_block`] | `0x0B` ‖ address u24be ‖ dchk ‖ length u24be ‖ hchk ‖ data | the corpus: every FIASCO file's blocks and sums |
//! | [`version_block`], [`mcu_image`] | the 32-byte version block at `0x1FC` in synthetic filler | the corpus: the MCU files' blocks |
//! | [`ne`] | a 16-bit NE whose image (one segment, optionally with relocations) ends where asked | the corpus: 64 NE stubs, four image ends |
//! | [`ne_zip_sfx`], [`winzip_overlay_pe`], [`winzip_section_pe`] | zips after a stub, offsets counting it (`zip -A`), WinZip SE settings | the corpus: 99 zip self-extractors |
//! | [`wise_pe`], [`wise_pe_padded`] | a PE whose overlay is the Wise header, three strings, and DEFLATE streams each followed by its CRC-32 (after a zero byte, padded) | the corpus: 20 Wise installers |
//! | [`freeman`] | a Freeman installer of either build: stub, trailer, FI record, program, the gzip package with its table | the corpus: 36 Freeman installers |

use crate::reference::crc32;

fn put16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn put32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

// ---- gzip -----------------------------------------------------------------------------------------------------------

/// One gzip member of `data`: `FNAME` when `name` is given, `MTIME` 0, `XFL` 2, `OS` `os` (the corpus's Freeman
/// installers write `FLG` 0, `XFL` 2 and `OS` 0 or 11).
#[must_use]
pub fn gzip_member(data: &[u8], name: Option<&str>, os: u8) -> Vec<u8> {
    let mut out = vec![0x1F, 0x8B, 8, if name.is_some() { 0x08 } else { 0 }, 0, 0, 0, 0, 2, os];
    if let Some(n) = name {
        out.extend_from_slice(n.as_bytes());
        out.push(0);
    }
    out.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(data, 6));
    put32(&mut out, crc32(data));
    put32(&mut out, data.len() as u32);
    out
}

// ---- ZipCrypto and NFP packages -------------------------------------------------------------------------------------

/// The three ZipCrypto key registers, written from APPNOTE §6.1 (the encryption direction).
#[derive(Clone)]
struct Zc([u32; 3]);

fn crc_byte(x: u32, b: u8) -> u32 {
    let mut c = (x ^ u32::from(b)) & 0xFF;
    for _ in 0..8 {
        c = if c & 1 == 1 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
    }
    (x >> 8) ^ c
}

impl Zc {
    fn new(password: &[u8]) -> Zc {
        let mut z = Zc([0x1234_5678, 0x2345_6789, 0x3456_7890]);
        for &b in password {
            z.feed(b);
        }
        z
    }

    fn feed(&mut self, plain: u8) {
        self.0[0] = crc_byte(self.0[0], plain);
        self.0[1] = self.0[1]
            .wrapping_add(self.0[0] & 0xFF)
            .wrapping_mul(0x0808_8405)
            .wrapping_add(1);
        self.0[2] = crc_byte(self.0[2], (self.0[1] >> 24) as u8);
    }

    fn key_byte(&self) -> u8 {
        let t = (self.0[2] | 2) & 0xFFFF;
        ((t * (t ^ 1)) >> 8) as u8
    }

    fn encrypt(&mut self, plain: u8) -> u8 {
        let c = plain ^ self.key_byte();
        self.feed(plain);
        c
    }
}

/// ZipCrypto-encrypts `body` (the member's compressed bytes) behind a 12-byte header whose first eleven bytes are
/// `salt` and whose twelfth is `check`.
#[must_use]
fn zipcrypto_encrypt(password: &[u8], salt: [u8; 11], check: u8, body: &[u8]) -> Vec<u8> {
    let mut z = Zc::new(password);
    let mut out = Vec::with_capacity(12 + body.len());
    for &b in salt.iter().chain(core::iter::once(&check)).chain(body.iter()) {
        out.push(z.encrypt(b));
    }
    out
}

/// The NFP writer class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NfpClass {
    /// Version made by `0x0B14`, flags `0x0003`.
    A,
    /// Version made by `0x0014`, flags `0x0001`.
    B,
}

/// One NFP member.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NfpMember {
    /// The name.
    pub name: String,
    /// The contents.
    pub data: Vec<u8>,
    /// Whether it is ZipCrypto-encrypted (a package can store certificates in the clear).
    pub encrypted: bool,
    /// A password of its own (as the corpus's one alternate-key member has); `None` = the package's.
    pub own_password: Option<Vec<u8>>,
}

/// An NFP package: a zip of deflated members, the encrypted ones with ZipCrypto under `password` (or their own).
#[must_use]
pub fn nfp(members: &[NfpMember], password: &[u8], class: NfpClass, seed: u64) -> Vec<u8> {
    let mut rng = crate::Rng::seeded(seed);
    let (made_by, enc_flags) = match class {
        NfpClass::A => (0x0B14u16, 0x0003u16),
        NfpClass::B => (0x0014u16, 0x0001u16),
    };
    let mut out = Vec::new();
    let mut central = Vec::new();
    for m in members {
        let crc = crc32(&m.data);
        let deflated = miniz_oxide::deflate::compress_to_vec(&m.data, 9);
        let (flags, body) = if m.encrypted {
            let salt: [u8; 11] = rng.bytes(11).try_into().unwrap_or([0; 11]);
            let pw = m.own_password.as_deref().unwrap_or(password);
            (enc_flags, zipcrypto_encrypt(pw, salt, (crc >> 24) as u8, &deflated))
        } else {
            (0u16, deflated)
        };
        let local = out.len() as u32;
        put32(&mut out, 0x0403_4B50);
        put16(&mut out, 20);
        put16(&mut out, flags);
        put16(&mut out, 8);
        put16(&mut out, 0x6000); // 12:00:00
        put16(&mut out, 0x3121); // 2004-09-01
        put32(&mut out, crc);
        put32(&mut out, body.len() as u32);
        put32(&mut out, m.data.len() as u32);
        put16(&mut out, m.name.len() as u16);
        put16(&mut out, 0);
        out.extend_from_slice(m.name.as_bytes());
        out.extend_from_slice(&body);
        put32(&mut central, 0x0201_4B50);
        put16(&mut central, made_by);
        put16(&mut central, 20);
        put16(&mut central, flags);
        put16(&mut central, 8);
        put16(&mut central, 0x6000);
        put16(&mut central, 0x3121);
        put32(&mut central, crc);
        put32(&mut central, body.len() as u32);
        put32(&mut central, m.data.len() as u32);
        put16(&mut central, m.name.len() as u16);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put32(&mut central, 0x20);
        put32(&mut central, local);
        central.extend_from_slice(m.name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend(central);
    put32(&mut out, 0x0605_4B50);
    put16(&mut out, 0);
    put16(&mut out, 0);
    put16(&mut out, members.len() as u16);
    put16(&mut out, members.len() as u16);
    put32(&mut out, cd_size);
    put32(&mut out, cd_offset);
    put16(&mut out, 0);
    out
}

// ---- the Internet Archive's upload database -------------------------------------------------------------------------

/// One uploaded file's record: its key, size, MD5 and upload date; `secret` is written as the `authorization`
/// header (a synthetic credential the reader must drop).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IaRow {
    /// The S3 key.
    pub key: String,
    /// The size.
    pub size: u64,
    /// The MD5.
    pub md5: [u8; 16],
    /// A synthetic credential for the `authorization` header.
    pub secret: String,
}

fn varint(v: u64) -> Vec<u8> {
    if v <= 0x7F {
        return vec![v as u8];
    }
    if v > 0x00FF_FFFF_FFFF_FFFF {
        let mut out = Vec::new();
        let mut rest = v >> 8;
        let mut groups = [0u8; 8];
        for g in groups.iter_mut().rev() {
            *g = (rest & 0x7F) as u8 | 0x80;
            rest >>= 7;
        }
        out.extend_from_slice(&groups);
        out.push(v as u8);
        return out;
    }
    let mut groups = Vec::new();
    let mut rest = v;
    while rest > 0 {
        groups.push((rest & 0x7F) as u8);
        rest >>= 7;
    }
    groups.reverse();
    let n = groups.len();
    for (i, g) in groups.iter_mut().enumerate() {
        if i + 1 < n {
            *g |= 0x80;
        }
    }
    groups
}

/// A SQLite column value.
enum Col<'a> {
    Null,
    Int(i64),
    Real(f64),
    Text(&'a [u8]),
    Blob(&'a [u8]),
}

fn record(cols: &[Col<'_>]) -> Vec<u8> {
    let mut types = Vec::new();
    let mut body = Vec::new();
    for c in cols {
        match c {
            Col::Null => types.extend(varint(0)),
            Col::Int(v) => {
                types.extend(varint(6));
                body.extend_from_slice(&v.to_be_bytes());
            }
            Col::Real(r) => {
                types.extend(varint(7));
                body.extend_from_slice(&r.to_bits().to_be_bytes());
            }
            Col::Text(t) => {
                types.extend(varint(13 + 2 * t.len() as u64));
                body.extend_from_slice(t);
            }
            Col::Blob(b) => {
                types.extend(varint(12 + 2 * b.len() as u64));
                body.extend_from_slice(b);
            }
        }
    }
    // the header length counts itself: one byte while it stays below 128
    let mut out = varint(types.len() as u64 + 1);
    out.extend(types);
    out.extend(body);
    out
}

/// A SQLite 3 database (page size 1,024) holding the upload table `s3api_per_key_metadata` with `rows`, one row per
/// table-leaf page, each header blob long enough to need an overflow page.
#[must_use]
pub fn ia_sqlite(rows: &[IaRow]) -> Vec<u8> {
    const PS: usize = 1024;
    let usable = PS;
    let max_local = usable - 35;
    let min_local = ((usable - 12) * 32 / 255) - 23;
    let sql = b"CREATE TABLE s3api_per_key_metadata\n            (\n                s3key blob,\n                headers blob,\n                live_date real,\n                old_version_of blob,\n                primary key (s3key),\n                unique (s3key)\n            )";
    // pages: 1 = schema, then per row a leaf page and its overflow pages
    let mut pages: Vec<Vec<u8>> = vec![vec![0u8; PS]];
    let mut leaf_cells: Vec<(usize, Vec<u8>)> = Vec::new(); // (page index, cell bytes)
    let schema = record(&[
        Col::Text(b"table"),
        Col::Text(b"s3api_per_key_metadata"),
        Col::Text(b"s3api_per_key_metadata"),
        Col::Int(2),
        Col::Text(sql),
    ]);
    let mut schema_cell = varint(schema.len() as u64);
    schema_cell.extend(varint(1));
    schema_cell.extend(&schema);
    for (i, r) in rows.iter().enumerate() {
        let md5: String = r.md5.iter().map(|b| format!("{b:02x}")).collect();
        let key_uri: String = r
            .key
            .bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || b"._-".contains(&b) {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect();
        let headers = format!(
            "ETag: \"{md5}\"\naccept: */*\nauthorization: LOW {secret}\ncontent-length: {size}\nhost: s3.us.archive.org\nx-archive-meta01-subject: uri(firmware)\nx-archive-queue-derive: 0\nx-file-name: uri({key_uri})\nx-file-size: {size}\nx-ias3-encoded-key: {key}\nx-upload-date: 2020-11-03T16:23:06.000Z\n{pad}\n",
            secret = r.secret,
            size = r.size,
            key = r.key,
            pad = "x-padding: ".to_string() + &"z".repeat(900),
        );
        let rec = record(&[
            Col::Blob(r.key.as_bytes()),
            Col::Blob(headers.as_bytes()),
            Col::Real(1_604_420_635.889_993),
            Col::Null,
        ]);
        let p = rec.len();
        let local = if p <= max_local {
            p
        } else {
            let k = min_local + (p - min_local) % (usable - 4);
            if k <= max_local { k } else { min_local }
        };
        let leaf = pages.len();
        pages.push(vec![0u8; PS]);
        let mut cell = varint(p as u64);
        cell.extend(varint(i as u64 + 1));
        cell.extend_from_slice(&rec[..local]);
        if local < p {
            let mut rest = &rec[local..];
            let first_overflow = pages.len() + 1; // 1-based page number of the next page
            cell.extend_from_slice(&(first_overflow as u32).to_be_bytes());
            while !rest.is_empty() {
                let take = rest.len().min(usable - 4);
                let mut page = vec![0u8; PS];
                let next = if take < rest.len() { pages.len() as u32 + 2 } else { 0 };
                page[..4].copy_from_slice(&next.to_be_bytes());
                page[4..4 + take].copy_from_slice(&rest[..take]);
                pages.push(page);
                rest = &rest[take..];
            }
        }
        leaf_cells.push((leaf, cell));
    }
    // lay out the leaves: header at 0 (page 1: after the 100-byte file header), one cell at the page's end
    let lay = |page: &mut Vec<u8>, hdr: usize, cell: &[u8]| {
        let start = PS - cell.len();
        page[start..].copy_from_slice(cell);
        page[hdr] = 0x0D;
        page[hdr + 3..hdr + 5].copy_from_slice(&1u16.to_be_bytes());
        page[hdr + 5..hdr + 7].copy_from_slice(&(start as u16).to_be_bytes());
        page[hdr + 8..hdr + 10].copy_from_slice(&(start as u16).to_be_bytes());
    };
    lay(&mut pages[0], 100, &schema_cell);
    for (leaf, cell) in &leaf_cells {
        lay(&mut pages[*leaf], 0, cell);
    }
    let count = pages.len() as u32;
    let p1 = &mut pages[0];
    p1[..16].copy_from_slice(b"SQLite format 3\0");
    p1[16..18].copy_from_slice(&(PS as u16).to_be_bytes());
    p1[18] = 1;
    p1[19] = 1;
    p1[20] = 0;
    p1[21] = 64;
    p1[22] = 32;
    p1[23] = 32;
    p1[28..32].copy_from_slice(&count.to_be_bytes());
    p1[44..48].copy_from_slice(&4u32.to_be_bytes());
    p1[56..60].copy_from_slice(&1u32.to_be_bytes());
    pages.concat()
}

// ---- FIASCO and DCT-3 images -------------------------------------------------------------------------------------

fn sum8(b: &[u8]) -> u8 {
    b.iter().fold(0u8, |s, &x| s.wrapping_add(x))
}

/// One FIASCO block of `data` at flash address `address`.
#[must_use]
pub fn fiasco_block(address: u32, data: &[u8]) -> Vec<u8> {
    let mut b = vec![0x0B];
    b.extend_from_slice(&address.to_be_bytes()[1..]);
    b.push(sum8(data).wrapping_neg());
    b.extend_from_slice(&(data.len() as u32).to_be_bytes()[1..]);
    b.push(sum8(&b[1..8]) ^ 0xFF);
    b.extend_from_slice(data);
    b
}

/// The FIASCO stream of `image` at flash address `address`, in blocks of `block` bytes (the last one shorter).
#[must_use]
pub fn fiasco(image: &[u8], address: u32, block: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, c) in image.chunks(block).enumerate() {
        out.extend(fiasco_block(address + (i * block) as u32, c));
    }
    out
}

/// The 32-byte version block: `V ` version `\n` date `\n` product `\n(c) NMP.` NUL-padded (`version` is the
/// five-character field, `05.84` or ` 5.31`).
#[must_use]
pub fn version_block(version: &str, date: &str, product: &str) -> [u8; 32] {
    let t = format!("V {version}\n{date}\n{product}\n(c) NMP.");
    let mut w = [0u8; 32];
    let n = t.len().min(32);
    w[..n].copy_from_slice(&t.as_bytes()[..n]);
    w
}

/// A synthetic DCT-3 image of `len` bytes (pseudo-random filler, never firmware) with `block` at `at`.
#[must_use]
pub fn mcu_image(len: usize, block: &[u8; 32], at: usize, seed: u64) -> Vec<u8> {
    let mut img = crate::Rng::seeded(seed).bytes(len);
    img[at..at + 32].copy_from_slice(block);
    img
}

// ---- NE stubs -----------------------------------------------------------------------------------------------------

/// A 16-bit NE executable whose image ends at `image_end` (a multiple of 16, at least 0x220): one code segment
/// from 0x200, with `relocs` relocation records after it (the segment's `0x0100` flag), and no resources.
#[must_use]
pub fn ne(image_end: usize, relocs: u16) -> Vec<u8> {
    let reloc_bytes = if relocs > 0 { 2 + 8 * usize::from(relocs) } else { 0 };
    let seg_start = 0x200usize;
    let seg_len = image_end - seg_start - reloc_bytes;
    let mut b = vec![0u8; image_end];
    b[0] = b'M';
    b[1] = b'Z';
    b[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    let e = 0x80;
    b[e..e + 2].copy_from_slice(b"NE");
    b[e + 2] = 5;
    b[e + 0x1C..e + 0x1E].copy_from_slice(&1u16.to_le_bytes()); // one segment
    b[e + 0x22..e + 0x24].copy_from_slice(&0x40u16.to_le_bytes()); // segment table
    b[e + 0x24..e + 0x26].copy_from_slice(&0x48u16.to_le_bytes()); // resource table = resident names: none
    b[e + 0x26..e + 0x28].copy_from_slice(&0x48u16.to_le_bytes());
    b[e + 0x32..e + 0x34].copy_from_slice(&4u16.to_le_bytes()); // 16-byte sectors
    b[e + 0x36] = 2; // Windows
    let st = e + 0x40;
    b[st..st + 2].copy_from_slice(&((seg_start >> 4) as u16).to_le_bytes());
    b[st + 2..st + 4].copy_from_slice(&(seg_len as u16).to_le_bytes());
    b[st + 4..st + 6].copy_from_slice(&(if relocs > 0 { 0x0100u16 } else { 0 }).to_le_bytes());
    for (i, x) in b[seg_start..seg_start + seg_len].iter_mut().enumerate() {
        *x = 0x90 ^ (i as u8);
    }
    if relocs > 0 {
        let r = seg_start + seg_len;
        b[r..r + 2].copy_from_slice(&relocs.to_le_bytes());
        for x in &mut b[r + 2..r + reloc_bytes] {
            *x = 0x5A;
        }
    }
    b
}

// ---- zip self-extractors ------------------------------------------------------------------------------------------

/// The WinZip Self-Extractor settings before a zip: the default folder, the copyright line, two empty strings and
/// the command line, each NUL-terminated.
#[must_use]
pub fn winzip_settings(folder: &str) -> Vec<u8> {
    let mut s = Vec::new();
    for part in [
        folder.as_bytes(),
        b"\xA9 WinZip Computing, Inc.   www.winzip.com",
        b"",
        b"",
        b"-win32 -le -d* -overwrite",
    ] {
        s.extend_from_slice(part);
        s.push(0);
    }
    s
}

/// A 16-bit NE stub whose overlay is the WinZip settings and a zip whose offsets count the stub (`zip -A`).
#[must_use]
pub fn ne_zip_sfx(entries: &[super::zip::Entry], folder: &str) -> Vec<u8> {
    let mut prefix = ne(0x59E0, 3);
    prefix.extend(winzip_settings(folder));
    super::zip::build(entries, &prefix)
}

/// A PE launcher whose overlay is the WinZip settings and a zip whose offsets count the file from its start.
#[must_use]
pub fn winzip_overlay_pe(entries: &[super::zip::Entry], folder: &str) -> Vec<u8> {
    let probe = super::pe::build(&super::pe::PeSpec::launcher(Vec::new()));
    let mut prefix = probe.bytes.clone();
    prefix.extend(winzip_settings(folder));
    let z = super::zip::build(entries, &prefix);
    let overlay = z[probe.bytes.len()..].to_vec();
    super::pe::build(&super::pe::PeSpec::launcher(overlay)).bytes
}

/// A PE whose last section, `_winzip_`, holds the WinZip settings and a zip padded with zeros to the section's end,
/// its offsets counting the file from its start.
#[must_use]
pub fn winzip_section_pe(entries: &[super::zip::Entry], folder: &str) -> Vec<u8> {
    let settings = winzip_settings(folder);
    let plain = super::zip::build(entries, &[]);
    let body_len = settings.len() + plain.len();
    let section = |raw: Vec<u8>| {
        let mut spec = super::pe::PeSpec::launcher(Vec::new());
        spec.sections.push(super::pe::Section {
            name: *b"_winzip_",
            raw,
        });
        spec
    };
    let first = super::pe::build(&section(vec![0u8; body_len]));
    let raw_ptr = first.overlay_offset - body_len.div_ceil(0x200) * 0x200;
    let mut prefix = vec![0u8; raw_ptr];
    prefix.extend(&settings);
    let z = super::zip::build(entries, &prefix);
    let mut raw = settings;
    raw.extend_from_slice(&z[prefix.len()..]);
    super::pe::build(&section(raw)).bytes
}

// ---- Wise ---------------------------------------------------------------------------------------------------------

/// A PE launcher whose overlay is a Wise installer's: the fixed header (`0x5C` bytes), three strings, and each of
/// `files` as a raw DEFLATE stream followed by its CRC-32.
#[must_use]
pub fn wise_pe(files: &[Vec<u8>]) -> Vec<u8> {
    wise_pe_padded(files, &[])
}

/// [`wise_pe`] with one zero byte between the DEFLATE stream and the CRC-32 of the files whose indices `padded`
/// lists (16 streams of 6 of the corpus's 20 Wise installers).
#[must_use]
pub fn wise_pe_padded(files: &[Vec<u8>], padded: &[usize]) -> Vec<u8> {
    let mut o = vec![0u8; 0x5C];
    o[1] = 0x38;
    o[0x5A] = 8;
    o[0x5B] = 0x64;
    o.extend_from_slice(b"MS Sans Serif\0Synthetic Installation\0Initializing Wise Installation Wizard...\0");
    for (i, f) in files.iter().enumerate() {
        o.extend(miniz_oxide::deflate::compress_to_vec(f, 6));
        if padded.contains(&i) {
            o.push(0);
        }
        put32(&mut o, crc32(f));
    }
    super::pe::build(&super::pe::PeSpec::launcher(o)).bytes
}

// ---- Freeman ------------------------------------------------------------------------------------------------------

/// The Freeman build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FreemanBuild {
    /// The 16-bit NE build.
    Ne16,
    /// The 32-bit PE build.
    Pe32,
}

/// One file of a Freeman package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreemanFile {
    /// Its name.
    pub name: String,
    /// Its (build machine) source path.
    pub path: String,
    /// Its bytes.
    pub data: Vec<u8>,
}

/// A Freeman installer to build.
#[derive(Clone, Debug)]
pub struct FreemanSpec {
    /// The build.
    pub build: FreemanBuild,
    /// The package title.
    pub title: String,
    /// The stored files.
    pub files: Vec<FreemanFile>,
    /// Zero bytes after the header member (1–50 measured on 9 installers).
    pub gap_after_header: usize,
    /// Bytes cut from the end of the file (a download cut short).
    pub cut: usize,
}

const NE_TRAILER: &[u8; 16] = b"NB02\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF";

/// The PE build's trailer for an executable of `total` bytes (its last 16 included).
fn pe_trailer(total: usize, kind: u16) -> [u8; 16] {
    let mut t = [0u8; 16];
    t[0..4].copy_from_slice(&0x2AC5u32.to_le_bytes());
    t[4..6].copy_from_slice(&0x20u16.to_le_bytes());
    t[6..8].copy_from_slice(&kind.to_le_bytes());
    t[8..12].copy_from_slice(&(total as u32).to_le_bytes());
    t
}

/// A synthetic program of `len` bytes (`MZ`, filler) ending with `build`'s trailer.
fn program(len: usize, build: FreemanBuild, fill: u8) -> Vec<u8> {
    let mut p = vec![fill; len];
    p[0] = b'M';
    p[1] = b'Z';
    let t = match build {
        FreemanBuild::Ne16 => *NE_TRAILER,
        FreemanBuild::Pe32 => pe_trailer(len, 6),
    };
    p[len - 16..].copy_from_slice(&t);
    p
}

fn pstr(v: &mut Vec<u8>, s: &str) {
    v.push(s.len() as u8);
    v.extend_from_slice(s.as_bytes());
}

/// The package header (member 1): tag, title, count, records — the install program first (not stored), then the
/// stored files with their members' lengths, then a source entry (not stored) — and some script bytes.
fn freeman_header(build: FreemanBuild, title: &str, program_len: usize, files: &[(FreemanFile, usize)]) -> Vec<u8> {
    let (tag, title_at, pad) = match build {
        FreemanBuild::Ne16 => (0x10u8, 39usize, 0usize),
        FreemanBuild::Pe32 => (0x20, 49, 2),
    };
    let mut h = vec![0x2Eu8; title_at];
    h[0] = tag;
    pstr(&mut h, title);
    h.extend(vec![0u8; 2 + pad]);
    put32(&mut h, (files.len() + 2) as u32);
    let record = |h: &mut Vec<u8>, flags: u16, size: usize, csize: usize, path: &str, name: &str| {
        match build {
            FreemanBuild::Ne16 => {
                put16(h, flags);
                put32(h, 1);
                put32(h, size as u32);
                put32(h, csize as u32);
            }
            FreemanBuild::Pe32 => {
                put16(h, flags);
                put16(h, 0);
                put32(h, 1);
                put32(h, 0);
                put32(h, size as u32);
                put32(h, csize as u32);
            }
        }
        pstr(h, path);
        pstr(h, name);
    };
    record(&mut h, 0, program_len, 0, "c:\\temp\\install.exe", "install.exe");
    for (f, csize) in files {
        record(&mut h, 0, f.data.len(), *csize, &f.path, &f.name);
    }
    record(&mut h, 1, 0, 0, "m:\\build\\usr\\support.dll", "support.dll");
    h.extend_from_slice(b"$i\\script bytes that follow the table\0");
    h
}

/// Builds a Freeman installer.
#[must_use]
pub fn freeman(spec: &FreemanSpec) -> Vec<u8> {
    let program_len = 0x800;
    let install = program(program_len, spec.build, 0x31);
    let setup = program(0x6000, spec.build, 0x42);
    let os = if spec.build == FreemanBuild::Pe32 { 11 } else { 0 };
    let members: Vec<Vec<u8>> = spec.files.iter().map(|f| gzip_member(&f.data, None, os)).collect();
    let sized: Vec<(FreemanFile, usize)> = spec.files.iter().cloned().zip(members.iter().map(Vec::len)).collect();
    let header = freeman_header(spec.build, &spec.title, program_len, &sized);
    let mut package = gzip_member(&setup, None, os);
    package.extend(gzip_member(&header, None, os));
    package.extend(vec![0u8; spec.gap_after_header]);
    for m in &members {
        package.extend(m);
    }
    let fi_record = |length_at: usize, program_at: usize| {
        let mut fi = b"FICopying temporary support file. Please wait...\0".to_vec();
        fi.resize(program_at, 0);
        fi[length_at - 2..length_at].copy_from_slice(&0x1Eu16.to_le_bytes());
        fi[length_at..length_at + 4].copy_from_slice(&(program_len as u32).to_le_bytes());
        fi
    };
    let mut out = match spec.build {
        FreemanBuild::Ne16 => {
            let mut b = ne(0x37D0, 0);
            b.resize(0x3800, 0);
            b.extend_from_slice(NE_TRAILER);
            b.extend(fi_record(0x56, 0x130));
            b
        }
        FreemanBuild::Pe32 => {
            // the overlay: 16 zero bytes, the stub's trailer, the FI record (the program follows it)
            let probe = super::pe::build(&super::pe::PeSpec::launcher(Vec::new()));
            let trailer_at = probe.bytes.len() + 16;
            let mut o = vec![0u8; 16];
            o.extend_from_slice(&pe_trailer(trailer_at + 16, 7));
            o.extend(fi_record(0x5A, 0x134));
            super::pe::build(&super::pe::PeSpec::launcher(o)).bytes
        }
    };
    out.extend(install);
    out.extend(package);
    out.truncate(out.len() - spec.cut.min(out.len()));
    out
}

#[cfg(test)]
mod tests {
    use super::{gzip_member, varint, zipcrypto_encrypt};

    #[test]
    fn gzip_members_inflate() {
        let data = b"a synthetic payload a synthetic payload".repeat(20);
        let m = gzip_member(&data, Some("x.bin"), 0);
        assert_eq!(&m[..4], &[0x1F, 0x8B, 8, 8]);
        let body = &m[10 + 6..m.len() - 8];
        assert_eq!(miniz_oxide::inflate::decompress_to_vec(body).unwrap(), data);
    }

    #[test]
    fn varints_follow_the_file_format() {
        assert_eq!(varint(0x7F), [0x7F]);
        assert_eq!(varint(0x80), [0x81, 0x00]);
        assert_eq!(varint(u64::MAX).len(), 9);
    }

    #[test]
    fn zipcrypto_is_the_published_cipher() {
        // the first key byte of the empty password from the initial registers (APPNOTE §6.1): t = 0x7890 | 2
        let e = zipcrypto_encrypt(b"", [0; 11], 0, &[]);
        let t: u32 = (0x3456_7890 | 2) & 0xFFFF;
        assert_eq!(e[0], ((t * (t ^ 1)) >> 8) as u8);
    }
}
