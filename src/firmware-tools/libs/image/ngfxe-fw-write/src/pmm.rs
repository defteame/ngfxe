// SPDX-License-Identifier: MPL-2.0

//! The PMM writer: `.pm` records (or the virgin set) → the flat PMM image the laying takes, matching the recorded flat
//! PMMs byte for byte. It shares no code with the reader (`ngfxe-fmt-pm`): the page and record grammar is written here
//! from its description, and the tests re-read every image it writes with the reader.
//!
//! The geometry is `ngfxe-fw-mcu`'s [`PmmGeometry`] (the type directory, the page-address table, the flash-device
//! records, the page classes and their sizes, read out of the MCU image). Device 0, the fitted Samsung part, is
//! used, which keeps the recorded PMMs byte for byte, unless the caller names the fitted flash's sectors
//! ([`Options::sectors`]): then the device record made for it. A geometry the image does not give is refused in the
//! recorded words.
//!
//! The packing (`EmulatorCompatible`):
//!
//! - records are grouped by their type's category; each category goes in ascending `(id, sub)` order into its pages in
//!   table order, and a record that does not fit before the page's last 16 bytes (`PAGE_TAIL_GUARD`) opens the next
//!   page;
//! - each page is `F0F0 0002 FFFF <status> <generation>` with its `F0F0` end marker, status `0xFFCC` (in use, the
//!   `0x0030` path; `0xFF30` on request) and generation 1;
//! - each record is `FF30 id sub FF FF len total`, its odd pad byte left erased;
//! - the first unused page of each written category is formatted as its spare (`0xFFFC`);
//! - the flat image (`--flat-out`) spans the lowest written page to the highest page end, `0xFF` elsewhere; the result
//!   carries its base (`0x01A00000`, the laying's default `--pmm-base`, whenever a category-2 record is written).
//!
//! The records: a `.pm`'s areas are PM record ids and its sub-indices theirs, checked against the target build's
//! directory before anything is written. An area that is no record id, or whose bytes exceed its quota, refuses the
//! whole file; a sub-index at or above the declared count is a warning (`W-SUBIDX`). The virgin set is every declared
//! sub-index of every category-0/1 id, the quota split evenly (the remainder to the lowest free sub-index),
//! zero-filled, with record 4's identity strings and a synthetic IMEI (`35150700` + `000000` + its Luhn digit, built at
//! run time) at `4/18`. `--sw-type` replaces record `4/15` with the plaintext the image's own
//! `ST_SW_TYPE_VALIDITY_TEST` expects (the boot ROM's cipher is modelled as the identity).
//!
//! Refusals carry the recorded words ([`PmmRefusal`]'s `Display`).

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_fw_mcu::pmdir::{GeometryError, PmDirectory, PmRecordType, PmmGeometry, SwTypeFound, find_sw_type};

/// The page magic and end marker.
pub const PAGE_MAGIC: u16 = 0xF0F0;
/// The PMM2 page version.
pub const PAGE_VERSION: u16 = 2;
/// The page header's length.
const PAGE_HDR_LEN: u32 = 0x0C;
/// The record header's length.
const REC_HDR_LEN: u32 = 0x10;
/// No record ends within this many bytes of its page's usable end (a defensive margin \[D\]).
const PAGE_TAIL_GUARD: u32 = REC_HDR_LEN;
/// The simple record's `fraglink`.
const FRAGLINK_SIMPLE: u8 = 0xFF;
/// The lowest record id.
const REC_ID_MIN: u32 = 1;
/// A live record: `0x0003 → 0x000C → 0x00C0` cleared from `0xFFFF`.
const STATUS_RECORD_LIVE: u16 = 0xFF30;
/// A formatted, unused page: `0x0003` cleared.
const STATUS_PAGE_FORMATTED: u16 = 0xFFFC;
/// The `--sw-type` record, `4/15`.
const SW_TYPE_REC: (u32, u32) = (4, 15);

/// `16 + len + (len & 1)`.
fn record_total(len: u32) -> u32 {
    REC_HDR_LEN.saturating_add(len).saturating_add(len & 1)
}

/// Why the writer refused: the recorded words in `Display`.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PmmRefusal {
    /// The image has no type directory.
    #[error("no PM type directory in this image")]
    NoDirectory,
    /// No page-address table ends where the id list starts.
    #[error("no PMM page address table before the id list")]
    NoPageTable,
    /// No run of device records accounts for the table.
    #[error(
        "no run of flash-device config records before the page table accounts for {n_pages} pages (searched {window} bytes back from 0x{table_off:X})"
    )]
    NoDevices {
        /// The table's pages.
        n_pages: usize,
        /// The window searched.
        window: usize,
        /// The table's image offset.
        table_off: usize,
    },
    /// A class size that is not `sector − 14`, or a table the image does not hold.
    #[error("size class {class} = {size} is not (sector - 14)")]
    SizeClass {
        /// The class.
        class: usize,
        /// Its size.
        size: u32,
    },
    /// A page whose class is not one of the five, or a table cut short (words of its own: the reference tools fail
    /// here with an index error).
    #[error("the page-class table does not describe page {page}")]
    PageClass {
        /// The page.
        page: usize,
    },
    /// A `.pm` area that is no record id of this image.
    #[error(".pm area {area} is not a PM record id in this image")]
    NotARecordId {
        /// The area.
        area: u32,
    },
    /// A `.pm` area over its quota.
    #[error(".pm area {area}: {bytes} B exceeds the {quota} B quota")]
    AreaQuota {
        /// The area.
        area: u32,
        /// Its bytes.
        bytes: u64,
        /// The quota.
        quota: u32,
    },
    /// A record id the directory does not declare.
    #[error("record id {id} is not in the type directory")]
    NotInDirectory {
        /// The id.
        id: u32,
    },
    /// A record id outside `1..=max`.
    #[error("record id {id} outside the valid 1..{max} range this build declares")]
    IdRange {
        /// The id.
        id: u32,
        /// The build's highest id.
        max: u16,
    },
    /// A category without room for its records.
    #[error("category {cat} ran out of pages")]
    OutOfPages {
        /// The category.
        cat: u8,
    },
    /// A record larger than a page (fragmenting is not synthesised).
    #[error(
        "record {id}/{sub} needs {need} B, page {page} holds {limit} B: this record must be fragmented, which the import does not synthesise"
    )]
    NeedsFragments {
        /// The id.
        id: u32,
        /// The sub-index.
        sub: u32,
        /// Its total.
        need: u64,
        /// The page.
        page: usize,
        /// What the page holds.
        limit: u32,
    },
    /// An id over its quota after the SW-type record replaced the `.pm`'s.
    #[error("record {id}: {used} B with the SW type exceeds the {quota} B quota")]
    SwTypeQuota {
        /// The id (4).
        id: u32,
        /// Its bytes.
        used: u64,
        /// The quota.
        quota: u32,
    },
    /// An id over its quota.
    #[error("record {id} uses {used} B of a {quota} B quota")]
    Quota {
        /// The id.
        id: u32,
        /// Its bytes.
        used: u64,
        /// The quota.
        quota: u32,
    },
    /// Fixed virgin fields over a quota.
    #[error("record {id}: fixed fields need {fixed} B of a {quota} B quota")]
    FixedFields {
        /// The id.
        id: u32,
        /// The fixed bytes.
        fixed: u64,
        /// The quota.
        quota: u32,
    },
    /// `--sw-type auto` on an image without the self-test.
    #[error(
        "this image runs no ST_SW_TYPE_VALIDITY_TEST (or its expected string was not found); --sw-type auto has nothing to provision"
    )]
    NoSwTypeTest,
    /// An SW type longer than the record holds.
    #[error("SW type '{0}' is longer than the 5 characters + NUL the record holds")]
    SwTypeTooLong(String),
    /// A sub-index or id wider than the record header's 16 bits.
    #[error("record {id}/{sub} does not fit the record header's 16-bit fields")]
    Wide {
        /// The id.
        id: u32,
        /// The sub-index.
        sub: u32,
    },
    /// No device record for the fitted flash (words of its own: the reference tools know device 0 alone).
    #[error("none of the image's {devices} flash-device config records lays its pages in the fitted flash's sectors")]
    NotFitted {
        /// The image's records.
        devices: usize,
    },
    /// Nothing to write (words of its own: the reference tools fail on an empty overlay).
    #[error("no record to write: the image would be empty")]
    Empty,
}

impl From<GeometryError> for PmmRefusal {
    /// The geometry's refusal in the recorded words.
    fn from(e: GeometryError) -> Self {
        match e {
            GeometryError::NoDirectory => PmmRefusal::NoDirectory,
            GeometryError::NoPageTable => PmmRefusal::NoPageTable,
            GeometryError::NoDevices {
                n_pages,
                window,
                table_off,
            } => PmmRefusal::NoDevices {
                n_pages,
                window,
                table_off,
            },
            GeometryError::SizeClass { class, size } => PmmRefusal::SizeClass { class, size },
            GeometryError::PageClass { page } => PmmRefusal::PageClass { page },
            GeometryError::NotFitted { devices } => PmmRefusal::NotFitted { devices },
        }
    }
}

/// The type of the record id `id` (a `.pm` area), the list's leading `0` included.
fn type_of(directory: &PmDirectory, id: u32) -> Option<&PmRecordType> {
    directory.get(u16::try_from(id).ok()?)
}

/// The never-erased ids (categories 0 and 1), ascending.
fn never_erased_ids(geom: &PmmGeometry) -> Vec<u16> {
    let mut v = geom.ids_in_category(0);
    v.extend(geom.ids_in_category(1));
    v.sort_unstable();
    v
}

/// A record to write: a PM record id, a sub-index and its bytes (a neutral form; the `.pm` reader's types stay in
/// `ngfxe-fmt-pm`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PmRecord<'a> {
    /// The record id (a `.pm` area).
    id: u32,
    /// The sub-index.
    sub: u32,
    /// The payload.
    payload: &'a [u8],
}

/// A `.pm` file's areas as the writer takes them: area → sub-index → bytes.
pub type PmAreas<'a> = BTreeMap<u32, BTreeMap<u32, &'a [u8]>>;

/// A finding the writer reports without refusing.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Warning {
    /// `W-SUBIDX` or `I-QUOTA`.
    pub code: &'static str,
    /// The recorded words.
    pub message: String,
}

/// The status of an in-use page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PageStatus {
    /// `0x0003 → 0x0030`: `0xFFCC` (the default; which the firmware uses first is open).
    #[default]
    Active30,
    /// `0x0003 → 0x000C → 0x00C0`: `0xFF30`.
    ActiveC0,
}

impl PageStatus {
    /// The raw status word.
    #[must_use]
    pub const fn word(self) -> u16 {
        match self {
            PageStatus::Active30 => 0xFFCC,
            PageStatus::ActiveC0 => 0xFF30,
        }
    }

    /// The decoded state.
    #[must_use]
    pub const fn state(self) -> u16 {
        match self {
            PageStatus::Active30 => 0x0030,
            PageStatus::ActiveC0 => 0x00C0,
        }
    }
}

/// The writer's options (the recorded PMMs' defaults).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// The in-use pages' status.
    pub page_status: PageStatus,
    /// The page generation counter.
    pub generation: u32,
    /// Formatted spare pages per written category.
    pub spare_pages: usize,
    /// Record `4/15`: `None`, the image's own (`Some(SwType::Auto)`), or a given text.
    pub sw_type: Option<SwType>,
    /// The fitted flash's erase sectors, each one's address and length, by which the image's device record is chosen
    /// ([`PmmGeometry::fitted`]); none: device 0, the reference tools' choice.
    pub sectors: Vec<(u32, u32)>,
}

impl Options {
    /// `img`'s geometry on the flash these options name.
    fn geometry(&self, img: &[u8]) -> Result<PmmGeometry, GeometryError> {
        let geom = PmmGeometry::from_image(img)?;
        if self.sectors.is_empty() {
            Ok(geom)
        } else {
            geom.fitted(&self.sectors)
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Options {
            page_status: PageStatus::Active30,
            generation: 1,
            spare_pages: 1,
            sw_type: None,
            sectors: Vec::new(),
        }
    }
}

/// Where record `4/15`'s SW type comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwType {
    /// The expected string of the image's own `ST_SW_TYPE_VALIDITY_TEST`.
    Auto,
    /// This text.
    Text(String),
}

/// The SW-type record: `{u32 0, u32 0, sw[6] NUL-padded, u16 BE byte sum of the first 14}`.
///
/// # Errors
/// [`PmmRefusal::SwTypeTooLong`] above five characters.
pub fn sw_type_payload(text: &str) -> Result<[u8; 16], PmmRefusal> {
    let sw = text.as_bytes();
    if sw.len() > 5 {
        return Err(PmmRefusal::SwTypeTooLong(String::from(text)));
    }
    let mut out = [0u8; 16];
    for (slot, b) in out.iter_mut().skip(8).zip(sw) {
        *slot = *b;
    }
    let sum = out.iter().take(14).fold(0u16, |a, b| a.wrapping_add(u16::from(*b)));
    let [hi, lo] = sum.to_be_bytes();
    if let Some(s) = out.get_mut(14) {
        *s = hi;
    }
    if let Some(s) = out.get_mut(15) {
        *s = lo;
    }
    Ok(out)
}

/// A page the writer formatted.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PageOut {
    /// Its page-table index.
    pub page: usize,
    /// Its category.
    pub cat: u8,
    /// Its base.
    pub addr: u32,
    /// Its sector.
    pub sector: u32,
    /// Its usable size.
    pub usable: u32,
    /// Its status word.
    pub status_word: u16,
    /// Its state.
    pub state: u16,
    /// Its records.
    pub records: usize,
}

/// A record the writer placed (no payload: unit data stay out of every report).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RecordOut {
    /// The id.
    pub id: u16,
    /// The sub-index.
    pub sub: u16,
    /// The payload length.
    pub len: u32,
    /// Its total.
    pub total: u32,
    /// Its category.
    pub cat: u8,
    /// Its page.
    pub page: usize,
    /// Its address.
    pub addr: u32,
}

/// A written PMM image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    /// The flat image's base (`--flat-out`'s "base").
    pub base: u32,
    /// The flat image, `0xFF` outside the written pages.
    pub flat: Vec<u8>,
    /// The pages, by page index.
    pub pages: Vec<PageOut>,
    /// The records in the order they were placed.
    pub records: Vec<RecordOut>,
    /// The findings, in the recorded order.
    pub warnings: Vec<Warning>,
    /// The SW type the image's self-test expects, when `--sw-type auto` found it.
    pub sw_type: Option<SwTypeFound>,
}

impl Written {
    /// The recorded summary (the stdout after the `flat ->` line, without the synthetic-IMEI line): the page table, the
    /// totals, the warnings.
    #[must_use]
    pub fn summary(&self) -> Vec<String> {
        let mut out = Vec::new();
        out.push(format!(
            "{:<5} {:<4} {:<12} {:<7} {:<7} {:<6} {}",
            "page", "cat", "addr", "usable", "status", "recs", "state"
        ));
        for p in &self.pages {
            let addr = format!("0x{:08X}", p.addr);
            let status = format!("0x{:04X}", p.status_word);
            out.push(format!(
                "{:<5} {:<4} {addr:<12} {:<7} {status:<7} {:<6} 0x{:04X}",
                p.page, p.cat, p.usable, p.records, p.state
            ));
        }
        out.push(String::new());
        let mut by_cat: BTreeMap<u8, u64> = BTreeMap::new();
        for r in &self.records {
            let e = by_cat.entry(r.cat).or_default();
            *e = e.saturating_add(u64::from(r.total));
        }
        let cats: Vec<String> = by_cat.iter().map(|(c, n)| format!("cat {c}: {n} B")).collect();
        out.push(format!(
            "{} records, {} payload bytes, {} bytes on flash ({})",
            self.records.len(),
            self.records.iter().map(|r| u64::from(r.len)).sum::<u64>(),
            self.records.iter().map(|r| u64::from(r.total)).sum::<u64>(),
            cats.join(", ")
        ));
        for w in &self.warnings {
            out.push(format!("  {} {}", w.code, w.message));
        }
        out
    }
}

/// The `.pm`'s areas checked against the directory, in `(area, sub)` order.
fn records_from_pm<'a>(
    areas: &PmAreas<'a>,
    geom: &PmmGeometry,
    warn: &mut Vec<Warning>,
) -> Result<Vec<PmRecord<'a>>, PmmRefusal> {
    let mut out = Vec::new();
    for (&area, subs) in areas {
        let e = type_of(&geom.directory, area).ok_or(PmmRefusal::NotARecordId { area })?;
        let cnt = e.capacity().max(1);
        let total: u64 = subs.values().map(|v| v.len() as u64).sum();
        if total > u64::from(e.quota) {
            return Err(PmmRefusal::AreaQuota {
                area,
                bytes: total,
                quota: e.quota,
            });
        }
        for (&sub, payload) in subs {
            if sub >= u32::from(cnt) {
                warn.push(Warning {
                    code: "W-SUBIDX",
                    message: format!("record {area} sub {sub} >= declared count {cnt}"),
                });
            }
            out.push(PmRecord { id: area, sub, payload });
        }
    }
    Ok(out)
}

/// A flat image under construction: the written pages' bytes, `0xFF` elsewhere.
struct Overlay {
    segments: BTreeMap<u32, Vec<u8>>,
}

impl Overlay {
    fn blank(&mut self, addr: u32, len: u32) {
        self.segments.insert(addr, alloc::vec![0xFF; len as usize]);
    }

    fn write(&mut self, addr: u32, data: &[u8]) {
        for (start, buf) in &mut self.segments {
            if let Some(off) = addr.checked_sub(*start).map(|o| o as usize)
                && off < buf.len()
                && let Some(dst) = buf.get_mut(off..off.saturating_add(data.len()))
            {
                dst.copy_from_slice(data);
                return;
            }
        }
    }

    fn to_flat(&self) -> Option<(u32, Vec<u8>)> {
        let lo = *self.segments.keys().next()?;
        let hi = self
            .segments
            .iter()
            .map(|(a, b)| u64::from(*a).saturating_add(b.len() as u64))
            .max()?;
        let mut flat = alloc::vec![0xFFu8; usize::try_from(hi.saturating_sub(u64::from(lo))).ok()?];
        for (a, b) in &self.segments {
            let off = a.saturating_sub(lo) as usize;
            flat.get_mut(off..off.saturating_add(b.len()))?.copy_from_slice(b);
        }
        Some((lo, flat))
    }
}

fn format_page(ovl: &mut Overlay, addr: u32, sector: u32, status: u16, generation: u32) {
    let mut hdr = [0u8; 12];
    hdr[..2].copy_from_slice(&PAGE_MAGIC.to_be_bytes());
    hdr[2..4].copy_from_slice(&PAGE_VERSION.to_be_bytes());
    hdr[4..6].copy_from_slice(&[0xFF, 0xFF]);
    hdr[6..8].copy_from_slice(&status.to_be_bytes());
    hdr[8..12].copy_from_slice(&generation.to_be_bytes());
    ovl.write(addr, &hdr);
    ovl.write(addr.saturating_add(sector).saturating_sub(2), &PAGE_MAGIC.to_be_bytes());
}

/// Lays `records` into the device's pages.
///
/// # Errors
/// An id outside the directory or its range, a category out of pages, a record over a page, an id over its quota,
/// nothing to write.
fn build_store(
    records: &[PmRecord<'_>],
    geom: &PmmGeometry,
    opts: &Options,
    mut warnings: Vec<Warning>,
    sw_type: Option<SwTypeFound>,
) -> Result<Written, PmmRefusal> {
    let mut by_cat: BTreeMap<u8, Vec<PmRecord<'_>>> = BTreeMap::new();
    for r in records {
        let e = type_of(&geom.directory, r.id).ok_or(PmmRefusal::NotInDirectory { id: r.id })?;
        if r.id < REC_ID_MIN || r.id > u32::from(geom.rec_id_max) {
            return Err(PmmRefusal::IdRange {
                id: r.id,
                max: geom.rec_id_max,
            });
        }
        by_cat.entry(e.category).or_default().push(*r);
    }
    let mut ovl = Overlay {
        segments: BTreeMap::new(),
    };
    let mut pages_out: Vec<PageOut> = Vec::new();
    let mut records_out = Vec::new();
    let mut used_pages = alloc::collections::BTreeSet::new();
    for (&cat, recs) in &mut by_cat {
        let pages = geom.category_pages(cat);
        recs.sort_by_key(|r| (r.id, r.sub));
        let mut pi = 0usize;
        let mut cursor = 0u32;
        let mut page: Option<usize> = None;
        for r in recs.iter() {
            let (Ok(id16), Ok(sub16)) = (u16::try_from(r.id), u16::try_from(r.sub)) else {
                return Err(PmmRefusal::Wide { id: r.id, sub: r.sub });
            };
            let len = u32::try_from(r.payload.len()).map_err(|_| PmmRefusal::Wide { id: r.id, sub: r.sub })?;
            let need = record_total(len);
            let current = loop {
                let p = match page {
                    Some(p) => p,
                    None => {
                        let p = *pages.get(pi).ok_or(PmmRefusal::OutOfPages { cat })?;
                        let size = geom.page_size(p)?;
                        let limit = size.saturating_sub(PAGE_TAIL_GUARD);
                        if need > limit {
                            return Err(PmmRefusal::NeedsFragments {
                                id: r.id,
                                sub: r.sub,
                                need: u64::from(need),
                                page: p,
                                limit,
                            });
                        }
                        let base = geom.page_addr(p)?;
                        let sector = size.saturating_add(14);
                        ovl.blank(base, sector);
                        format_page(&mut ovl, base, sector, opts.page_status.word(), opts.generation);
                        used_pages.insert(p);
                        cursor = 0;
                        pages_out.push(PageOut {
                            page: p,
                            cat,
                            addr: base,
                            sector,
                            usable: size,
                            status_word: opts.page_status.word(),
                            state: opts.page_status.state(),
                            records: 0,
                        });
                        page = Some(p);
                        p
                    }
                };
                let size = geom.page_size(p)?;
                if u64::from(cursor).saturating_add(u64::from(need)) <= u64::from(size.saturating_sub(PAGE_TAIL_GUARD))
                {
                    break p;
                }
                pi = pi.saturating_add(1);
                page = None;
            };
            let addr = geom
                .page_addr(current)?
                .saturating_add(PAGE_HDR_LEN)
                .saturating_add(cursor);
            let mut hdr = [0u8; 16];
            hdr[..2].copy_from_slice(&STATUS_RECORD_LIVE.to_be_bytes());
            hdr[2..4].copy_from_slice(&id16.to_be_bytes());
            hdr[4..6].copy_from_slice(&sub16.to_be_bytes());
            hdr[6] = FRAGLINK_SIMPLE;
            hdr[7] = 0xFF;
            hdr[8..12].copy_from_slice(&len.to_be_bytes());
            hdr[12..16].copy_from_slice(&need.to_be_bytes());
            ovl.write(addr, &hdr);
            ovl.write(addr.saturating_add(REC_HDR_LEN), r.payload);
            cursor = cursor.saturating_add(need);
            if let Some(last) = pages_out.last_mut() {
                last.records = last.records.saturating_add(1);
            }
            records_out.push(RecordOut {
                id: id16,
                sub: sub16,
                len,
                total: need,
                cat,
                page: current,
                addr,
            });
        }
        // a log-structured category needs a spare page for compaction
        let spare: Vec<usize> = pages.iter().copied().filter(|p| !used_pages.contains(p)).collect();
        for &p in spare.iter().take(opts.spare_pages) {
            let size = geom.page_size(p)?;
            let base = geom.page_addr(p)?;
            let sector = size.saturating_add(14);
            ovl.blank(base, sector);
            format_page(&mut ovl, base, sector, STATUS_PAGE_FORMATTED, opts.generation);
            pages_out.push(PageOut {
                page: p,
                cat,
                addr: base,
                sector,
                usable: size,
                status_word: STATUS_PAGE_FORMATTED,
                state: 0x0003,
                records: 0,
            });
        }
    }
    // quota accounting, per record id
    let mut per_id: BTreeMap<u32, u64> = BTreeMap::new();
    for r in records {
        let e = per_id.entry(r.id).or_default();
        *e = e.saturating_add(r.payload.len() as u64);
    }
    for (&id, &used) in &per_id {
        let Some(t) = type_of(&geom.directory, id) else {
            continue;
        };
        if used > u64::from(t.quota) {
            return Err(PmmRefusal::Quota {
                id,
                used,
                quota: t.quota,
            });
        }
        if used < u64::from(t.quota) && t.category <= 1 {
            warnings.push(Warning {
                code: "I-QUOTA",
                message: format!("record {id} uses {used} of {} quota bytes", t.quota),
            });
        }
    }
    let (base, flat) = ovl.to_flat().ok_or(PmmRefusal::Empty)?;
    pages_out.sort_by_key(|p| p.page);
    Ok(Written {
        base,
        flat,
        pages: pages_out,
        records: records_out,
        warnings,
        sw_type,
    })
}

/// The SW-type record's payload and, for `auto`, where the expected text was found.
type SwTypeResolved = ([u8; 16], Option<SwTypeFound>);

/// Resolves the options' SW type against `img`: the payload and, for `auto`, where it was found; warns when the
/// directory's count for record 4 does not reach sub-index 15.
fn resolve_sw_type(
    img: &[u8],
    geom: &PmmGeometry,
    opts: &Options,
    warn: &mut Vec<Warning>,
) -> Result<Option<SwTypeResolved>, PmmRefusal> {
    let Some(sw) = &opts.sw_type else {
        return Ok(None);
    };
    let (text, found) = match sw {
        SwType::Auto => {
            let f = find_sw_type(img).ok_or(PmmRefusal::NoSwTypeTest)?;
            (f.text.clone(), Some(f))
        }
        SwType::Text(t) => (t.clone(), None),
    };
    let payload = sw_type_payload(&text)?;
    let (rid, sub) = SW_TYPE_REC;
    if let Some(cnt) = type_of(&geom.directory, rid).map(|e| e.capacity().max(1))
        && u32::from(cnt) <= sub
    {
        warn.push(Warning {
            code: "W-SUBIDX",
            message: format!("SW type at record {rid} sub {sub}, but the type directory declares count {cnt}"),
        });
    }
    Ok(Some((payload, found)))
}

/// `ngfxe-fw pm import --pm <areas> --image <img> [--sw-type …] --flat-out`: the `.pm`'s records laid into `img`'s
/// PMM.
///
/// # Errors
/// As [`PmmGeometry::from_image`], `records_from_pm`, the SW type and `build_store`.
pub fn import_pm(img: &[u8], areas: &PmAreas<'_>, opts: &Options) -> Result<Written, PmmRefusal> {
    let geom = opts.geometry(img)?;
    let mut warn = Vec::new();
    let (sw_payload, found) = match resolve_sw_type(img, &geom, opts, &mut warn)? {
        Some((payload, f)) => (Some(payload), f),
        None => (None, None),
    };
    let mut records = records_from_pm(areas, &geom, &mut warn)?;
    if let Some(payload) = &sw_payload {
        let (rid, sub) = SW_TYPE_REC;
        records.retain(|r| (r.id, r.sub) != SW_TYPE_REC);
        records.push(PmRecord { id: rid, sub, payload });
        let quota = type_of(&geom.directory, rid).map_or(0, |t| t.quota);
        let used: u64 = records
            .iter()
            .filter(|r| r.id == rid)
            .map(|r| r.payload.len() as u64)
            .sum();
        if used > u64::from(quota) {
            return Err(PmmRefusal::SwTypeQuota { id: rid, used, quota });
        }
    }
    build_store(&records, &geom, opts, warn, found)
}

/// The synthetic identity a virgin store carries (the recorded defaults; nothing here is a real unit's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VirginIdentity {
    /// The 8-digit type allocation code of the synthetic IMEI.
    pub imei_tac: String,
    /// Its 6-digit serial (all zero by default: synthetic).
    pub imei_serial: String,
    /// Where the IMEI goes.
    pub imei_at: (u32, u32),
    /// Record `4/3`.
    pub serial: String,
    /// Record `4/4`.
    pub product_code: String,
    /// Record `4/5`.
    pub basic_code: String,
    /// Record `4/6`.
    pub module_code: String,
    /// Record `4/9`.
    pub hwid: String,
    /// The filler of records of unknown layout (`0x00`, or `0xFF`).
    pub fill: u8,
}

impl Default for VirginIdentity {
    fn default() -> Self {
        let s = |t: &str| String::from(t);
        VirginIdentity {
            imei_tac: s("35150700"),
            imei_serial: s("000000"),
            imei_at: (4, 18),
            serial: s("SYNTHETIC0"),
            product_code: s("0000000"),
            basic_code: s("0000000"),
            module_code: s("0000000"),
            hwid: s("0900"),
            fill: 0x00,
        }
    }
}

/// The Luhn check digit of `digits` (ASCII in and out). `ngfxe_testkit::imei` has its own copy on purpose: it is the
/// oracle the virgin IMEI is checked against.
fn luhn_digit(digits: &[u8]) -> u8 {
    let mut total = 0u32;
    for (i, d) in digits.iter().rev().enumerate() {
        let mut v = u32::from(d.wrapping_sub(b'0'));
        if i % 2 == 0 {
            v = v.saturating_mul(2);
            if v > 9 {
                v = v.saturating_sub(9);
            }
        }
        total = total.saturating_add(v);
    }
    // (10 - total % 10) % 10, as an ASCII digit
    let c = (10u32.saturating_sub(total % 10)) % 10;
    b'0'.saturating_add(u8::try_from(c).unwrap_or(0))
}

/// `ngfxe-fw pm import --virgin --image <img> --flat-out`: every declared sub-index of every never-erased id, the
/// quota split evenly, the synthetic identity in record 4.
///
/// # Errors
/// As [`PmmGeometry::from_image`] and `build_store`; [`PmmRefusal::FixedFields`].
pub fn virgin(img: &[u8], id: &VirginIdentity, opts: &Options) -> Result<Written, PmmRefusal> {
    let geom = opts.geometry(img)?;
    let mut warn = Vec::new();
    let sw = resolve_sw_type(img, &geom, opts, &mut warn)?;
    let mut imei: Vec<u8> = id.imei_tac.bytes().chain(id.imei_serial.bytes()).collect();
    let check = luhn_digit(&imei);
    imei.push(check);
    imei.push(0);
    let (imei_rid, imei_sub) = id.imei_at;
    let with_nul = |s: &str| -> Vec<u8> { s.bytes().chain(core::iter::once(0)).collect() };
    let mut owned: Vec<(u32, u32, Vec<u8>)> = Vec::new();
    for rid in never_erased_ids(&geom) {
        let rid = u32::from(rid);
        let Some(e) = type_of(&geom.directory, rid) else {
            continue;
        };
        let quota = e.quota;
        let cnt = u32::from(e.capacity().max(1));
        let mut overrides: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
        if rid == 4 {
            overrides.insert(3, with_nul(&id.serial));
            overrides.insert(4, with_nul(&id.product_code));
            overrides.insert(5, with_nul(&id.basic_code));
            overrides.insert(6, with_nul(&id.module_code));
            overrides.insert(9, with_nul(&id.hwid));
            if let Some((payload, _)) = &sw {
                overrides.insert(SW_TYPE_REC.1, payload.to_vec());
            }
        }
        if rid == imei_rid {
            overrides.insert(imei_sub, imei.clone());
            if imei_sub >= cnt {
                warn.push(Warning {
                    code: "W-SUBIDX",
                    message: format!(
                        "IMEI at record {imei_rid} sub {imei_sub}, but the type directory declares count {cnt} (sub-indices 0..{})",
                        cnt.saturating_sub(1)
                    ),
                });
            }
        }
        let mut subs: Vec<u32> = (0..cnt).chain(overrides.keys().copied()).collect();
        subs.sort_unstable();
        subs.dedup();
        let fixed: u64 = overrides.values().map(|v| v.len() as u64).sum();
        let free: Vec<u32> = subs.iter().copied().filter(|s| !overrides.contains_key(s)).collect();
        let budget = u64::from(quota)
            .checked_sub(fixed)
            .ok_or(PmmRefusal::FixedFields { id: rid, fixed, quota })?;
        let n_free = free.len() as u64;
        let each = budget.checked_div(n_free).unwrap_or(0);
        let extra = budget.saturating_sub(each.saturating_mul(n_free));
        for s in subs {
            let payload = match overrides.remove(&s) {
                Some(v) => v,
                None => {
                    let n = each.saturating_add(if free.first() == Some(&s) { extra } else { 0 });
                    alloc::vec![id.fill; usize::try_from(n).unwrap_or(0)]
                }
            };
            owned.push((rid, s, payload));
        }
    }
    let records: Vec<PmRecord<'_>> = owned
        .iter()
        .map(|(id, sub, p)| PmRecord {
            id: *id,
            sub: *sub,
            payload: p,
        })
        .collect();
    let found = sw.and_then(|(_, f)| f);
    build_store(&records, &geom, opts, warn, found)
}

#[cfg(test)]
mod tests {
    use super::{luhn_digit, record_total, sw_type_payload};

    #[test]
    fn small_rules() {
        assert_eq!(record_total(0), 16);
        assert_eq!(record_total(5), 22);
        let p = sw_type_payload("ab12x").unwrap();
        assert_eq!(&p[8..14], b"ab12x\0");
        let sum: u16 = p[..14].iter().map(|b| u16::from(*b)).sum();
        assert_eq!(u16::from_be_bytes([p[14], p[15]]), sum);
        assert!(sw_type_payload("toolong").is_err());
        // a Luhn digit: the check digit of 7992739871 is 3 (the textbook example)
        assert_eq!(luhn_digit(b"7992739871"), b'3');
    }
}
