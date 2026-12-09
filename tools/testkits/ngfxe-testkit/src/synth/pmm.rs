// SPDX-License-Identifier: MPL-2.0

//! Permanent memory, synthesised:
//!
//! - **the geometry tables** an MCU image carries, laid into a synthetic image: `N × 10`-byte device records
//!   `{u16 first page, u8 class, {first, count} × 3, 0}` (optionally 2 bytes of padding), the page-address table (each
//!   device's category-0, -1 and -2 pages: two and then `c1` 8 KiB parameter sectors below the top, `c2` 64 KiB sectors
//!   from `0x01A00000` — the RH-20/RM-37 shape; with a fourth category, the later images' 12-byte records
//!   `{…, {first, count} × 4, 0}` and `c3` 64 KiB sectors from `0x01900000` — the 3220's shape, its content image's
//!   pages below category 2), the record-id list (`0` first; terminated or not), 12-byte descriptors, `2 × pages` class
//!   bytes and the 4-aligned class-size table `2^(13+k) − 14`. Validated by: both reference locators and a census on
//!   the corpus's images;
//! - **a PMM store**: pages `F0F0 0002 FFFF <status> <u32 generation>` with the `F0F0` end marker, records
//!   `{u16 status, u16 id, u16 sub, u8 fraglink, u8 FF, u32 len, u32 total}` with the odd pad byte `0xFF`, anything
//!   else erased. Validated by: 661/661 Nokia BE pages re-emitted byte-exact from their record lists;
//! - **FileManager objects** (record 157): the `0xE8`-byte object and a folder's child list (measured on the factory's
//!   stage-A dies);
//! - **`.pm` text**: `[area]` sections of `sub=HEX` lines, CRLF, optionally hard-wrapped.
//!
//! Every value is synthetic; no byte is cut from firmware.

/// The DCT-4 flash base.
pub const BASE: u32 = 0x0100_0000;

/// One device: `(cat0, cat1, cat2)` page counts — and `cat3`'s in the later images' records — and its class byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceSpec {
    /// Category-0 pages (8 KiB, at the top).
    pub cat0: u8,
    /// Category-1 pages (8 KiB, below them).
    pub cat1: u8,
    /// Category-2 pages (64 KiB, from `0x01A00000`).
    pub cat2: u8,
    /// Category-3 pages (64 KiB, from `0x01900000`), when the record carries a fourth category (12 bytes).
    pub cat3: Option<u8>,
    /// The class byte.
    pub class: u8,
}

/// One record type: `(id, quota, count_a, count_b, category)`.
pub type TypeSpec = (u16, u32, u16, u16, u8);

/// The tables to lay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TablesSpec {
    /// The devices.
    pub devices: Vec<DeviceSpec>,
    /// Two bytes of padding between the device records and the page table.
    pub pad: bool,
    /// The record types after the leading `0` (whose descriptor is all zero).
    pub types: Vec<TypeSpec>,
    /// The `0x0000` terminator after the id list.
    pub terminated: bool,
}

/// Where the tables went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tables {
    /// The first device record's image offset.
    pub devices_at: usize,
    /// The page table's image offset.
    pub table_at: usize,
    /// Every page base, in table order.
    pub pages: Vec<u32>,
    /// Each page's sector size.
    pub sectors: Vec<u32>,
    /// The id list's offset.
    pub ids_at: usize,
    /// The descriptors' offset.
    pub desc_at: usize,
    /// The class-size table's offset.
    pub sizes_at: usize,
    /// The first offset after the tables.
    pub end: usize,
}

impl TablesSpec {
    /// An RH-20 04.08-shaped directory: one device `(2, 6, 95)`, 2 bytes of padding, a terminated list of `n`
    /// types whose categories cycle 2, 2, 1, 0 (quota `64 × id`, `count_a = id % 7`).
    #[must_use]
    pub fn one_device(n: u16) -> TablesSpec {
        TablesSpec {
            devices: vec![DeviceSpec {
                cat0: 2,
                cat1: 6,
                cat2: 95,
                cat3: None,
                class: 5,
            }],
            pad: true,
            types: (1..=n)
                .map(|id| {
                    let cat = [2u8, 2, 1, 0][usize::from(id % 4)];
                    (id, 64 * u32::from(id), id % 7, 0, cat)
                })
                .collect(),
            terminated: true,
        }
    }
}

fn put(img: &mut [u8], at: usize, b: &[u8]) {
    img[at..at + b.len()].copy_from_slice(b);
}

/// Lays `spec`'s tables into `img` at `at` (4-aligned); the image must be long enough.
///
/// # Panics
/// When the tables do not fit or `at` is not 4-aligned.
#[must_use]
pub fn lay_tables(img: &mut [u8], at: usize, spec: &TablesSpec) -> Tables {
    assert!(at.is_multiple_of(4), "4-aligned tables");
    let n_dev = spec.devices.len();
    let four = spec.devices.iter().any(|d| d.cat3.is_some());
    let rec_len = if four { 12 } else { 10 };
    let rec_bytes = rec_len * n_dev + if spec.pad { 2 } else { 0 };
    let pre = (rec_bytes + 3) & !3; // the records end on the table, which is 4-aligned
    let devices_at = at + pre - rec_bytes;
    let table_at = at + pre;
    let mut p = devices_at;
    let mut first = 0u16;
    let mut pages = Vec::new();
    let mut sectors = Vec::new();
    let mut classes = Vec::new();
    for d in &spec.devices {
        let cat3 = d.cat3.unwrap_or(0);
        put(img, p, &first.to_be_bytes());
        img[p + 2] = d.class;
        put(img, p + 3, &[0, d.cat0, d.cat0, d.cat1, d.cat0 + d.cat1, d.cat2]);
        if four {
            put(img, p + 9, &[d.cat0 + d.cat1 + d.cat2, cat3]);
        }
        img[p + rec_len - 1] = 0;
        p += rec_len;
        first += u16::from(d.cat0) + u16::from(d.cat1) + u16::from(d.cat2) + u16::from(cat3);
        for i in 0..u32::from(d.cat0) {
            pages.push(0x0200_0000 - 0x4000 + 0x2000 * i);
            sectors.push(0x2000);
            classes.push(0u8);
        }
        for i in 0..u32::from(d.cat1) {
            pages.push(0x01FF_0000 + 0x2000 * i);
            sectors.push(0x2000);
            classes.push(0);
        }
        for i in 0..u32::from(d.cat2) {
            pages.push(0x01A0_0000 + 0x1_0000 * i);
            sectors.push(0x1_0000);
            classes.push(3);
        }
        for i in 0..u32::from(cat3) {
            pages.push(0x0190_0000 + 0x1_0000 * i);
            sectors.push(0x1_0000);
            classes.push(3);
        }
    }
    if spec.pad {
        put(img, p, &[0, 0]);
    }
    let mut q = table_at;
    for a in &pages {
        put(img, q, &a.to_be_bytes());
        q += 4;
    }
    let ids_at = q;
    let all: Vec<TypeSpec> = std::iter::once((0, 0, 0, 0, 0))
        .chain(spec.types.iter().copied())
        .collect();
    for t in &all {
        put(img, q, &t.0.to_be_bytes());
        q += 2;
    }
    if spec.terminated {
        put(img, q, &[0, 0]);
        q += 2;
    }
    let desc_at = q;
    for t in &all {
        let mut d = [0u8; 12];
        d[..4].copy_from_slice(&t.1.to_be_bytes());
        d[4..6].copy_from_slice(&t.2.to_be_bytes());
        d[6..8].copy_from_slice(&t.3.to_be_bytes());
        d[8] = t.4;
        put(img, q, &d);
        q += 12;
    }
    for c in &classes {
        img[q] = *c;
        q += 1;
    }
    for _ in &classes {
        img[q] = 0;
        q += 1;
    }
    q = (q + 3) & !3;
    let sizes_at = q;
    for k in 13..18u32 {
        put(img, q, &((1u32 << k) - 14).to_be_bytes());
        q += 4;
    }
    Tables {
        devices_at,
        table_at,
        pages,
        sectors,
        ids_at,
        desc_at,
        sizes_at,
        end: q,
    }
}

/// One record of a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecSpec {
    /// The raw status word (`0xFF30` live).
    pub status: u16,
    /// The id.
    pub id: u16,
    /// The sub-index.
    pub sub: u16,
    /// The fragment link (`0xFF` simple).
    pub fraglink: u8,
    /// The payload.
    pub payload: Vec<u8>,
    /// A total larger than the payload needs (reserved space), when set.
    pub total: Option<u32>,
}

impl RecSpec {
    /// A live simple record.
    #[must_use]
    pub fn live(id: u16, sub: u16, payload: &[u8]) -> RecSpec {
        RecSpec {
            status: 0xFF30,
            id,
            sub,
            fraglink: 0xFF,
            payload: payload.to_vec(),
            total: None,
        }
    }
}

/// One page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageSpec {
    /// Its base.
    pub addr: u32,
    /// Its sector size.
    pub sector: u32,
    /// Its raw status word (`0xFFCC` in use, `0xFFFC` formatted).
    pub status: u16,
    /// Its generation.
    pub generation: u32,
    /// The magic (`0xF0F0`).
    pub magic: u16,
    /// The version (2).
    pub version: u16,
    /// Whether the end marker is written.
    pub end_marker: bool,
    /// Its records.
    pub records: Vec<RecSpec>,
}

impl PageSpec {
    /// An in-use page with `records`.
    #[must_use]
    pub fn active(addr: u32, sector: u32, records: Vec<RecSpec>) -> PageSpec {
        PageSpec {
            addr,
            sector,
            status: 0xFFCC,
            generation: 1,
            magic: 0xF0F0,
            version: 2,
            end_marker: true,
            records,
        }
    }
}

/// The total of a record: `16 + len + (len & 1)`, or the spec's override.
#[must_use]
fn total_of(r: &RecSpec) -> u32 {
    r.total
        .unwrap_or(16 + r.payload.len() as u32 + (r.payload.len() as u32 & 1))
}

/// A flat store of `len` bytes at `base`: the pages written, the rest `0xFF`. Answers the image and each record's
/// header address.
///
/// # Panics
/// When a page or record does not fit.
#[must_use]
pub fn store(base: u32, len: usize, pages: &[PageSpec]) -> (Vec<u8>, Vec<Vec<u32>>) {
    let mut img = vec![0xFFu8; len];
    let mut addrs = Vec::new();
    for p in pages {
        let o = (p.addr - base) as usize;
        put(&mut img, o, &p.magic.to_be_bytes());
        put(&mut img, o + 2, &p.version.to_be_bytes());
        put(&mut img, o + 6, &p.status.to_be_bytes());
        put(&mut img, o + 8, &p.generation.to_be_bytes());
        if p.end_marker {
            put(&mut img, o + p.sector as usize - 2, &0xF0F0u16.to_be_bytes());
        }
        let mut at = o + 12;
        let mut page_addrs = Vec::new();
        for r in &p.records {
            put(&mut img, at, &r.status.to_be_bytes());
            put(&mut img, at + 2, &r.id.to_be_bytes());
            put(&mut img, at + 4, &r.sub.to_be_bytes());
            img[at + 6] = r.fraglink;
            img[at + 7] = 0xFF;
            put(&mut img, at + 8, &(r.payload.len() as u32).to_be_bytes());
            let total = total_of(r);
            put(&mut img, at + 12, &total.to_be_bytes());
            put(&mut img, at + 16, &r.payload);
            page_addrs.push(base + at as u32);
            at += total as usize;
        }
        addrs.push(page_addrs);
    }
    (img, addrs)
}

/// A FileManager object (record 157's payload): `name` as UCS-2BE in `0xC8` bytes, the timestamp, `size`, the data
/// sub-index and record, `typ`, `parent`, attributes, flags 0, and a folder's child list `{u32 length, u32 3,
/// {u16 1, u16 id} …}` when `children` is not empty.
#[must_use]
pub fn object(name: &str, typ: u32, parent: u32, size: u32, data_sub: u16, children: &[u16]) -> Vec<u8> {
    let mut p = vec![0u8; 0xE8];
    for (i, u) in name.encode_utf16().take(99).enumerate() {
        put(&mut p, 2 * i, &u.to_be_bytes());
    }
    put(&mut p, 0xC8, &2004u16.to_be_bytes());
    put(&mut p, 0xCA, &[5, 6, 7, 8, 9, 0]);
    put(&mut p, 0xD0, &size.to_be_bytes());
    put(&mut p, 0xD4, &data_sub.to_be_bytes());
    put(&mut p, 0xD6, &158u16.to_be_bytes());
    put(&mut p, 0xD8, &typ.to_be_bytes());
    put(&mut p, 0xDC, &parent.to_be_bytes());
    put(&mut p, 0xE0, &[1, 0, 0, 0]);
    if !children.is_empty() {
        let len = 8 + 4 * children.len() as u32;
        p.extend_from_slice(&len.to_be_bytes());
        p.extend_from_slice(&3u32.to_be_bytes());
        for c in children {
            p.extend_from_slice(&1u16.to_be_bytes());
            p.extend_from_slice(&c.to_be_bytes());
        }
    }
    p
}

/// A fragment index (a master record's payload): `{u16 count, u16 FFFF, u32 address × count}`.
#[must_use]
pub fn fragment_index(addrs: &[u32]) -> Vec<u8> {
    let mut v = (addrs.len() as u16).to_be_bytes().to_vec();
    v.extend_from_slice(&[0xFF, 0xFF]);
    for a in addrs {
        v.extend_from_slice(&a.to_be_bytes());
    }
    v
}

/// One `.pm` section: the area and its `(sub, bytes)` entries.
pub type PmArea = (u32, Vec<(u32, Vec<u8>)>);

/// `.pm` text of `areas`, CRLF, upper-case hex, a blank line between sections; entry lines longer than `wrap`
/// characters continue on bare hex lines.
#[must_use]
pub fn pm_text(areas: &[PmArea], wrap: Option<usize>) -> Vec<u8> {
    let mut s = String::new();
    for (area, recs) in areas {
        s.push_str(&format!("[{area}]\r\n"));
        for (sub, bytes) in recs {
            let hex: String = bytes.iter().map(|b| format!("{b:02X}")).collect();
            let line = format!("{sub}={hex}");
            match wrap {
                Some(w) if line.len() > w => {
                    let (a, rest) = line.split_at(w);
                    s.push_str(a);
                    s.push_str("\r\n");
                    for c in rest.as_bytes().chunks(w) {
                        s.push_str(std::str::from_utf8(c).unwrap_or(""));
                        s.push_str("\r\n");
                    }
                }
                _ => {
                    s.push_str(&line);
                    s.push_str("\r\n");
                }
            }
        }
        s.push_str("\r\n");
    }
    s.into_bytes()
}

/// Where [`crowd`]'s one page is, and its sector.
pub const CROWD_PAGE: u32 = 0x0101_0000;
/// Its records.
pub const CROWD_RECORDS: usize = 4095;

/// A crafted flash image of 128 KiB: PMM tables whose page table names one page in it 500 times, and pages that lie over
/// it, and a page full of empty live records no directory has. A reader that reads a page each time it is named holds some
/// 500 times the flash, and more with what it says of each record.
#[must_use]
pub fn crowd() -> Vec<u8> {
    let mut img = vec![0xFFu8; 0x2_0000];
    let spec = TablesSpec {
        devices: vec![DeviceSpec {
            cat0: 2,
            cat1: 253,
            cat2: 255,
            cat3: None,
            class: 5,
        }],
        ..TablesSpec::one_device(20)
    };
    let t = lay_tables(&mut img, 0x1000, &spec);
    // category 2 starts with the progression a table is known by, its pages outside this image; category 1 with pages of
    // 8 KiB in the one page, from the last down; every other is the one page
    let classes = t.desc_at + 12 * (spec.types.len() + 1);
    for i in 0..t.pages.len() {
        if (255..265).contains(&i) {
            continue;
        }
        let (addr, class) = match i {
            2..10 => (CROWD_PAGE + 0xE000 - 0x2000 * (i as u32 - 2), 0u8),
            _ => (CROWD_PAGE, 3),
        };
        put(&mut img, t.table_at + 4 * i, &addr.to_be_bytes());
        img[classes + i] = class;
    }
    let page = (CROWD_PAGE - BASE) as usize;
    put(&mut img, page, &[0xF0, 0xF0, 0, 2, 0xFF, 0xFF, 0xFF, 0xCF, 0, 0, 0, 1]);
    for r in 0..CROWD_RECORDS {
        // live, of an id past the directory's
        let rec = [
            0xFF,
            0x30,
            0x7F,
            0xFF,
            (r >> 8) as u8,
            r as u8,
            0xFF,
            0xFF,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            16,
        ];
        put(&mut img, page + 12 + 16 * r, &rec);
    }
    put(&mut img, page + 0xFFFE, &[0xF0, 0xF0]);
    img
}

#[cfg(test)]
mod tests {
    use super::{PageSpec, RecSpec, TablesSpec, lay_tables, object, pm_text, store};

    #[test]
    fn tables_store_objects_and_text() {
        let mut img = vec![0x5Au8; 0x4000];
        let t = lay_tables(&mut img, 0x1000, &TablesSpec::one_device(80));
        assert_eq!(t.pages.len(), 103);
        assert_eq!(t.table_at % 4, 0);
        assert_eq!(t.sizes_at % 4, 0);
        let (s, addrs) = store(
            0x01FF_0000,
            0x1_0000,
            &[PageSpec::active(
                0x01FF_0000,
                0x2000,
                vec![RecSpec::live(4, 3, b"abc"), RecSpec::live(4, 4, b"")],
            )],
        );
        assert_eq!(&s[..4], &[0xF0, 0xF0, 0, 2]);
        assert_eq!(addrs[0], [0x01FF_000C, 0x01FF_0000 + 12 + 20]);
        assert_eq!(object("x", 2, 0x0FFF_FFFF, 0, 0, &[1, 2]).len(), 0xE8 + 16);
        assert_eq!(pm_text(&[(1, vec![(0, vec![0xAB])])], None), b"[1]\r\n0=AB\r\n\r\n");
    }
}
