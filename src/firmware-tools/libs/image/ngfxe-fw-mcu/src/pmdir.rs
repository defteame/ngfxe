// SPDX-License-Identifier: MPL-2.0

//! The PM record-type directory. The newer DCT-4 MCU images carry two index-parallel arrays:
//!
//! - a big-endian `u16` list of PM record ids, terminated by `0x0000` (in most images), whose first id is `0` too;
//! - a 12-byte descriptor per id: `u32be` quota in bytes, `u16be` count A (sub-indices or instances), `u16be` count B
//!   (a second dimension; one of A and B is 0 for most ids), `u8` storage category (0, 1 or 2; 3 in the later images),
//!   three zero bytes.
//!
//! The categories are where the firmware keeps a record: 0 the never-erased identity store (`0x01FFC000..`), 1 the
//! never-erased `0x01FF0000..0x01FFBFFF`, 2 the PMM (ids, sizes and categories confirmed, names not); in the later
//! images 3, the pages a content image lays (the 3220's `0x01D00000..0x01E5FFFF`, below category 2's
//! `0x01E60000..0x01FDFFFF` \[C:run\]: its page table). RH-20 04.08 carries 135 entries, the ids at `+0x6CE658` and the
//! descriptors at `+0x6CE768`. [`find`] finds a directory in 18 of the corpus's 30 plaintext siblings (every RH-20,
//! RM-37 and 7250i build, RH-30 from 03.12 on, 3100 03.51, 3100b), the two corpus images, the six factory dies and
//! RM-37 04.40's MCU; in none of 6200, 6610, 7210, 7250, 6820, 6020, 3100 03.10 or RH-30 03.08, where the Python
//! reference tool finds none either (`tests/pmdir_corpus.rs`).
//!
//! [`find`] locates a directory structurally, as the reference tool does (no address is assumed): at every word-aligned
//! offset `i ≥ 4` while `i + 12 × 60 < len`, when the halfword before `i` is `0x0000` and a valid descriptor starts at
//! `i` (category ≤ 2, zero padding), the run of consecutive valid descriptors is measured. A run of at least 60 is a
//! candidate table, and the id list is the `cnt` halfwords ending at the terminator `i − 2` for the largest `cnt ≤ run`
//! whose first id is 0 and whose other ids are distinct values in `1..=400`; the longest list over the image wins (the
//! first on a tie), and the scan resumes past the run. One backward walk from the terminator yields the only `cnt` that
//! can pass, so the reference's quadratic retry is not needed (`tests/pmdir.rs` holds the two readings equal).
//!
//! [`find_later`] reads the later images' directories, which the reference misses: an id list with no `0x0000`
//! terminator (`pm-directory-terminator` in the repository's `tests/golden/python-defects.md`: RH-30 03.08, the 3220's
//! 03.30 and 06.22) or descriptors that name a fourth category (3: the content image's pages; the 3220's 03.30 to 06.22
//! and the 6020's 03.52, records 157 and 158 among its ids \[C:run\]). [`locate`] takes the reference's reading, else
//! the later one, so an image the reference resolves is read as the reference reads it, and the six builds' stores and
//! the reference's goldens (`tests/golden/pmdir-ref.tsv`) do not move.
//!
//! [`find_behind_pages`] reads a list too short for either: the modem's of a phone with an application engine, which
//! keeps few records itself (33 and 34 types in the two such modems read \[C:fw\]). It is told by its place, right
//! behind the page-address table, and [`locate`] asks it last.
//!
//! [`PmmGeometry`] (what `ngfxe-fw-write`'s `pmm` and `die` read) is read out of the MCU image: the type directory
//! ([`locate`]), the page-address table read backwards from the id list (words that are 8 KiB-aligned flash addresses),
//! the flash-device records before it, the per-page classes after the descriptors and the class sizes after them (`2 ×
//! pages` bytes on, 4-aligned, each `2^(13+k) − 14`: five, 8 to 128 KiB sectors, or the first four where the image's
//! flash has no 128 KiB sector and no page is of class 4, the 3100's 03.10, whose 64 Mbit part's sectors are 8 and
//! 64 KiB \[C\]). An image the reference reads, with three categories, is read as the reference reads it, so every
//! recorded flat PMM comes out byte for byte. An image names a device record for each flash it may be fitted with;
//! [`PmmGeometry::fitted`] takes the fitted one's, by its sectors. `ngfxe-fmt-pm`'s `Geometry` is a
//! separate reading, anchored on the page table, which `tests/tests/pm_readings.rs` holds equal to this one.
//! [`PmmGeometry::from_image_in`] reads a little-endian image's tables too (the 6230's, whose flash is linked at 0): the
//! same layout with every number turned.
//! [`find_sw_type`] reads the SW type the image's own validity test expects, which the writer provisions as record
//! `4/15`.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::endian::{Order, be_u16, be_u32};

use crate::thumb;

/// A descriptor's length.
pub const DESC_LEN: usize = 12;
/// The shortest descriptor run a directory is taken from (the reference tool's `minrun`).
pub const MIN_RUN: usize = 60;
/// The largest record id a directory holds (the reference tool's `max_id`).
pub const MAX_ID: u16 = 400;
/// The shortest id list taken right behind a page-address table ([`find_behind_pages`]), its leading `0` included.
pub const MIN_BEHIND_PAGES: usize = 16;
/// The page addresses in a row that make a page-address table there.
const MIN_PAGES: usize = 8;

/// One record type: an id of the list and its descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PmRecordType {
    /// The PM record id.
    pub id: u16,
    /// The bytes reserved for the record id.
    pub quota: u32,
    /// Count A: sub-indices or instances.
    pub count_a: u16,
    /// Count B: the alternate second dimension.
    pub count_b: u16,
    /// The storage category (0, 1 or 2; 3 in the later images, [`find_later`]).
    pub category: u8,
}

impl PmRecordType {
    /// The instance capacity: count A, else count B (the reference tool's `count_a or count_b`).
    #[must_use]
    pub const fn capacity(&self) -> u16 {
        if self.count_a != 0 { self.count_a } else { self.count_b }
    }
}

/// The highest storage category the later images' descriptors name (3: the content image's pages; [`find_later`]).
pub const MAX_CATEGORY_LATER: u8 = 3;

/// A located directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmDirectory {
    /// The image offset of the id list (its first id, `0`).
    pub ids_at: usize,
    /// The image offset of the first descriptor.
    pub descriptors_at: usize,
    /// The record types in list order.
    pub entries: Vec<PmRecordType>,
}

impl PmDirectory {
    /// The record type of `id`.
    #[must_use]
    pub fn get(&self, id: u16) -> Option<&PmRecordType> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// The number of entries, the leading `0` included.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the directory is empty (never, once found).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Whether a valid descriptor starts at `j`: `j + 12 ≤ len`, category ≤ `max_cat`, zero padding (the reference tool's
/// `_desc_run` test with its bound 2; the later images' reading's 3).
fn desc_ok(data: &[u8], j: usize, max_cat: u8) -> bool {
    match j.checked_add(DESC_LEN).and_then(|e| data.get(j..e)) {
        Some([.., cat, 0, 0, 0]) => *cat <= max_cat,
        _ => false,
    }
}

/// The number of consecutive valid descriptors from `off`.
fn desc_run(data: &[u8], off: usize, max_cat: u8) -> usize {
    let mut run = 0usize;
    let mut j = off;
    while desc_ok(data, j, max_cat) {
        run = run.saturating_add(1);
        j = j.saturating_add(DESC_LEN);
    }
    run
}

/// The id list of a candidate table at `i` whose descriptor run is `run`: `(ids_at, count)`, or `None`.
///
/// The reference tool tries `cnt` from `run` down to `min_run` and takes the first list whose first id is 0 and whose
/// other ids are distinct values in `1..=max_id`. The other ids are the `cnt − 1` halfwords right before the
/// terminator, so they are all in range exactly when `cnt − 1 ≤ valid` (the in-range halfwords running back from the
/// terminator); a smaller `cnt` puts the first id inside that run, where it is not 0. So only `cnt = valid + 1` passes.
fn candidate(data: &[u8], i: usize, run: usize, min_run: usize, max_id: u16) -> Option<(usize, usize)> {
    list_before(Order::Big, data, i.checked_sub(2)?, min_run, max_id).filter(|&(_, count)| count <= run)
}

/// The id list that ends right before `end` (exclusive): the in-range halfwords running back from it, preceded by the
/// list's first id `0`. `(ids_at, count)` when the count is at least `min_run` and the ids are distinct.
fn list_before(order: Order, data: &[u8], end: usize, min_run: usize, max_id: u16) -> Option<(usize, usize)> {
    let in_range = |v: u16| v != 0 && v <= max_id;
    let mut first = end; // the offset of the first valid id of the run behind the end
    let mut valid = 0usize;
    while let Some(p) = first.checked_sub(2) {
        match order.u16(data, p) {
            Some(v) if in_range(v) => {
                first = p;
                valid = valid.saturating_add(1);
            }
            _ => break,
        }
    }
    let count = valid.checked_add(1)?;
    if count < min_run {
        return None;
    }
    let ids_at = first.checked_sub(2)?;
    if order.u16(data, ids_at)? != 0 {
        return None;
    }
    let mut seen = BTreeSet::new();
    for k in 0..valid {
        if !seen.insert(order.u16(data, first.checked_add(k.checked_mul(2)?)?)?) {
            return None;
        }
    }
    Some((ids_at, count))
}

/// The PM record-type directory of the image `data` (index 0 = the flash base), located structurally; `None` when there
/// is none (ciphertext, a window, a die without one).
#[must_use]
pub fn find(data: &[u8]) -> Option<PmDirectory> {
    find_with(data, MIN_RUN, MAX_ID)
}

/// [`find`] with the reference tool's two parameters: the shortest descriptor run and the largest id.
#[must_use]
pub fn find_with(data: &[u8], min_run: usize, max_id: u16) -> Option<PmDirectory> {
    let min_run = min_run.max(1);
    let reach = min_run.checked_mul(DESC_LEN)?;
    let mut best: Option<(usize, usize, usize)> = None; // (descriptors_at, ids_at, count)
    let mut i = 4usize;
    while i.checked_add(reach).is_some_and(|e| e < data.len()) {
        let term = i.checked_sub(2).and_then(|t| be_u16(data, t));
        if term == Some(0) && desc_ok(data, i, 2) {
            let run = desc_run(data, i, 2);
            if run >= min_run {
                if let Some((ids_at, count)) = candidate(data, i, run, min_run, max_id)
                    && best.is_none_or(|b| count > b.2)
                {
                    best = Some((i, ids_at, count));
                }
                i = i.saturating_add(run.saturating_mul(DESC_LEN));
                continue;
            }
        }
        i = i.saturating_add(4);
    }
    directory(Order::Big, data, best?)
}

/// The later images' directory: an id list with or without its terminator, descriptors of categories 0–3, at any
/// halfword; the longest list wins (the first on a tie). `None` when there is none.
///
/// The id list is read first, from the halfword before each offset (a `0` the terminator, an id in `1..=400` the list's
/// last), and the descriptors only where a list of at least 60 ids runs back to its `0`. So the scan needs no skip over
/// a run: an unterminated list's descriptors, read two or four bytes early, can pass the descriptors' own test, and a
/// skip past such a run would pass the true table by.
#[must_use]
pub fn find_later(data: &[u8]) -> Option<PmDirectory> {
    find_later_in(Order::Big, data)
}

/// [`find_later`] in an image whose numbers are in `order`.
fn find_later_in(order: Order, data: &[u8]) -> Option<PmDirectory> {
    let reach = MIN_RUN.checked_mul(DESC_LEN)?;
    let mut best: Option<(usize, usize, usize)> = None;
    let mut i = 4usize;
    while i.checked_add(reach).is_some_and(|e| e < data.len()) {
        let end = match i.checked_sub(2).and_then(|t| order.u16(data, t)) {
            // terminated: the list ends before its terminator
            Some(0) => i.checked_sub(2),
            // unterminated: the halfword before the descriptors is the list's last id
            Some(v) if v <= MAX_ID => Some(i),
            _ => None,
        };
        if let Some((ids_at, count)) = end.and_then(|e| list_before(order, data, e, MIN_RUN, MAX_ID))
            && desc_ok(data, i, MAX_CATEGORY_LATER)
            && count <= desc_run(data, i, MAX_CATEGORY_LATER)
            && best.is_none_or(|b| count > b.2)
        {
            best = Some((i, ids_at, count));
        }
        i = i.saturating_add(2);
    }
    directory(order, data, best?)
}

/// The directory right behind a page-address table, for a list too short to be told by its length: at least 8 page
/// addresses in a row (`page_window`, 8 KiB-aligned), then an id list of at least 16 (a leading `0`, distinct ids in
/// `1..=400`, with or without the `0x0000` terminator), then at the next multiple of 4 a descriptor per id, of
/// categories 0 to 2. The longest list wins (the first on a tie). `None` when there is none.
#[must_use]
pub fn find_behind_pages(data: &[u8]) -> Option<PmDirectory> {
    let window = page_window(Order::Big);
    let is_page = |at: usize| be_u32(data, at).is_some_and(|v| window.contains(&v) && v & 0x1FFF == 0);
    let mut best: Option<(usize, usize, usize)> = None;
    let mut run = 0usize;
    let mut i = 0usize;
    while i < data.len() {
        if is_page(i) {
            run = run.saturating_add(1);
        } else {
            if run >= MIN_PAGES
                && let Some((descriptors_at, count)) = list_at(data, i)
                && best.is_none_or(|b| count > b.2)
            {
                best = Some((descriptors_at, i, count));
            }
            run = 0;
        }
        i = i.saturating_add(4);
    }
    directory(Order::Big, data, best?)
}

/// The id list that starts at `ids_at`, with its descriptors at the next multiple of 4: `(descriptors_at, count)`. The
/// `0` its ids end at is the halfword that fills up to that multiple, or a terminator, or, where the list ends on a
/// multiple of 4, the first descriptor's quota: the 7710's modem keeps 34 types with nothing between the list and the
/// descriptors, the 9500's 33 with a halfword \[C:fw\].
fn list_at(data: &[u8], ids_at: usize) -> Option<(usize, usize)> {
    if be_u16(data, ids_at)? != 0 {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut at = ids_at.checked_add(2)?;
    loop {
        match be_u16(data, at)? {
            0 => break,
            v if v <= MAX_ID && seen.insert(v) => at = at.checked_add(2)?,
            _ => return None,
        }
    }
    let count = seen.len().checked_add(1)?;
    if count < MIN_BEHIND_PAGES {
        return None;
    }
    let descriptors_at = [at, at.checked_add(2)?]
        .into_iter()
        .filter_map(|end| end.checked_next_multiple_of(4))
        .find(|&d| desc_run(data, d, 2) >= count)?;
    Some((descriptors_at, count))
}

/// The directory of an image: the reference's reading ([`find`]), else the later images' ([`find_later`]), else a short
/// one behind its page table ([`find_behind_pages`]). The PMM writer reads it (`ngfxe-fw-write`'s `pmm`).
#[must_use]
pub fn locate(data: &[u8]) -> Option<PmDirectory> {
    find(data)
        .or_else(|| find_later(data))
        .or_else(|| find_behind_pages(data))
}

/// The directory of an image whose numbers are in `order`: [`locate`]'s for a big-endian one, the later images' reading
/// for a little-endian one (the 6230's), which the reference tool does not read.
#[must_use]
pub fn locate_in(order: Order, data: &[u8]) -> Option<PmDirectory> {
    match order {
        Order::Big => locate(data),
        Order::Little => find_later_in(order, data),
    }
}

/// The directory `(descriptors_at, ids_at, count)` names in `data`.
fn directory(order: Order, data: &[u8], (descriptors_at, ids_at, count): (usize, usize, usize)) -> Option<PmDirectory> {
    let entries = (0..count)
        .map(|k| {
            let d = descriptors_at.checked_add(k.checked_mul(DESC_LEN)?)?;
            Some(PmRecordType {
                id: order.u16(data, ids_at.checked_add(k.checked_mul(2)?)?)?,
                quota: order.u32(data, d)?,
                count_a: order.u16(data, d.checked_add(4)?)?,
                count_b: order.u16(data, d.checked_add(6)?)?,
                category: *data.get(d.checked_add(8)?)?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(PmDirectory {
        ids_at,
        descriptors_at,
        entries,
    })
}

/// Why an image gives no PMM geometry ([`PmmGeometry::from_image`]) or a page it does not describe (its accessors); the
/// PMM writer refuses each in its recorded words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum GeometryError {
    /// The image has no type directory.
    #[error("no PM type directory")]
    NoDirectory,
    /// No page-address table ends where the id list starts.
    #[error("no page-address table before the id list")]
    NoPageTable,
    /// No run of device records accounts for the table.
    #[error(
        "no run of device records within {window} bytes before the page table at 0x{table_off:X} accounts for its {n_pages} pages"
    )]
    NoDevices {
        /// The table's pages.
        n_pages: usize,
        /// The window searched.
        window: usize,
        /// The table's image offset.
        table_off: usize,
    },
    /// A class size that is not `sector − 14` (the fifth's only where a page is of class 4), or a class table the image
    /// does not hold.
    #[error("class size {class} is {size}, not a sector less 14")]
    SizeClass {
        /// The class.
        class: usize,
        /// Its size.
        size: u32,
    },
    /// A page whose class is not one of the table's, or a page outside the tables.
    #[error("the class table does not describe page {page}")]
    PageClass {
        /// The page.
        page: usize,
    },
    /// No device record lays its pages in the fitted flash's sectors ([`PmmGeometry::fitted`]).
    #[error("none of the {devices} device record(s) lays each of its pages in one sector of the fitted flash")]
    NotFitted {
        /// The image's device records.
        devices: usize,
    },
}

/// The flash address of the first byte of an image whose numbers are in `order`: the DCT-4 link base for a big-endian
/// one, 0 for a little-endian one (the 6230's \[C:fw\]).
#[must_use]
pub const fn link_base(order: Order) -> u32 {
    match order {
        Order::Big => crate::DCT4_LINK_BASE,
        Order::Little => 0,
    }
}

/// The flash addresses a page may have: the 16 MiB from [`link_base`], the boards' NOR. A little-endian image's first
/// block is its boot code's, never a page's, so a run of zero words is no table.
const fn page_window(order: Order) -> core::ops::Range<u32> {
    match order {
        Order::Big => link_base(order)..0x0200_0000,
        Order::Little => 0x0001_0000..0x0100_0000,
    }
}
/// The window before the page table searched for device records.
const DEVICE_WINDOW: usize = 64;
/// The string the SW-type self-test is named by.
const SW_TYPE_TEST: &[u8] = b"ST_SW_TYPE_VALIDITY_TEST\0";

/// One flash-device config record (the category bytes only).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeviceRecord {
    /// `(first, count)` of categories 0, 1, 2, and 3 in the later images' 12-byte records.
    pub categories: Vec<(u8, u8)>,
    /// Its page count.
    pub n_pages: usize,
}

/// The categories a 10-byte device record carries; the later images' 12-byte records carry one more.
const CATEGORIES_OF_RECORD: usize = 3;

/// The PMM geometry, as read out of the MCU image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmmGeometry {
    /// The byte order of the tables, and of the pages the phone keeps by them.
    pub order: Order,
    /// The type directory.
    pub directory: PmDirectory,
    /// The page table's image offset.
    pub page_table_off: usize,
    /// Every page base.
    pub pages: Vec<u32>,
    /// The device records, lowest first.
    pub devices: Vec<DeviceRecord>,
    /// The one whose pages the store lies in: the first, or the fitted flash's ([`PmmGeometry::fitted`]).
    pub device: usize,
    /// Each page's class.
    pub page_class: Vec<u8>,
    /// The class sizes, by class: five, or four where the image's flash has no 128 KiB sector.
    pub class_size: Vec<u32>,
    /// The class table's image offset.
    pub class_off: usize,
    /// The class sizes' image offset.
    pub class_size_off: usize,
    /// The highest id the directory declares.
    pub rec_id_max: u16,
}

/// A device record of `n_cats` categories at `at` (`3 + 2 × n_cats + 1` bytes): the categories' pairs chain from 0.
fn device_record(img: &[u8], at: usize, n_cats: usize) -> Option<DeviceRecord> {
    let rec = img.get(at..at.checked_add(record_len(n_cats)?)?)?;
    let mut categories = Vec::with_capacity(n_cats);
    let mut next = 0usize;
    for c in 0..n_cats {
        let first = *rec.get(3usize.checked_add(c.checked_mul(2)?)?)?;
        let count = *rec.get(4usize.checked_add(c.checked_mul(2)?)?)?;
        if usize::from(first) != next {
            return None;
        }
        next = next.checked_add(usize::from(count))?;
        categories.push((first, count));
    }
    (next != 0).then_some(DeviceRecord {
        categories,
        n_pages: next,
    })
}

/// A device record's length: its first page (2 bytes), its class, the pairs, a zero byte.
fn record_len(n_cats: usize) -> Option<usize> {
    n_cats.checked_mul(2)?.checked_add(4)
}

/// The flash-device records before the page table: a run of 10-byte records (three categories) whose category pairs
/// chain from 0, 0 or 2 bytes before the table, whose page counts sum to the table's length; where none does, the later
/// images' 12-byte records with four categories, the fourth the content image's pages (the 3220's and the 6020's
/// \[C:run\]).
fn find_devices(img: &[u8], table_off: usize, n_pages: usize) -> Result<Vec<DeviceRecord>, GeometryError> {
    [CATEGORIES_OF_RECORD, CATEGORIES_OF_RECORD.saturating_add(1)]
        .into_iter()
        .find_map(|n_cats| devices_of(img, table_off, n_pages, n_cats))
        .ok_or(GeometryError::NoDevices {
            n_pages,
            window: DEVICE_WINDOW,
            table_off,
        })
}

/// The run of `n_cats`-category device records 0 or 2 bytes before the table whose page counts sum to its length.
fn devices_of(img: &[u8], table_off: usize, n_pages: usize, n_cats: usize) -> Option<Vec<DeviceRecord>> {
    let len = record_len(n_cats)?;
    for span in len..=DEVICE_WINDOW {
        let Some(base) = table_off.checked_sub(span) else {
            break;
        };
        if !matches!(span.checked_rem(len), Some(0 | 2)) {
            continue;
        }
        let n = span.checked_div(len)?;
        let devs: Option<Vec<DeviceRecord>> = (0..n)
            .map(|i| device_record(img, base.checked_add(i.checked_mul(len)?)?, n_cats))
            .collect();
        if let Some(devs) = devs
            && !devs.is_empty()
            && devs.iter().map(|d| d.n_pages).sum::<usize>() == n_pages
        {
            return Some(devs);
        }
    }
    None
}

impl PmmGeometry {
    /// Reads the geometry out of `img`, a decrypted big-endian MCU image (index 0 = the flash base).
    ///
    /// # Errors
    /// [`GeometryError`]: no directory, no page table, no device records, a bad size class.
    pub fn from_image(img: &[u8]) -> Result<PmmGeometry, GeometryError> {
        PmmGeometry::from_image_in(Order::Big, img)
    }

    /// [`PmmGeometry::from_image`] of an image whose numbers are in `order`.
    ///
    /// # Errors
    /// As [`PmmGeometry::from_image`].
    pub fn from_image_in(order: Order, img: &[u8]) -> Result<PmmGeometry, GeometryError> {
        let directory = locate_in(order, img).ok_or(GeometryError::NoDirectory)?;
        let window = page_window(order);
        let mut off = directory.ids_at;
        let mut pages = Vec::new();
        while let Some(p) = off.checked_sub(4) {
            match order.u32(img, p) {
                Some(v) if window.contains(&v) && v & 0x1FFF == 0 => {
                    pages.push(v);
                    off = p;
                }
                _ => break,
            }
        }
        pages.reverse();
        if pages.is_empty() {
            return Err(GeometryError::NoPageTable);
        }
        let n_pages = pages.len();
        let rec_id_max = directory.entries.iter().map(|e| e.id).max().unwrap_or(0);
        let devices = find_devices(img, off, n_pages)?;
        let class_off = directory
            .descriptors_at
            .saturating_add(directory.len().saturating_mul(DESC_LEN));
        let page_class = img
            .get(class_off..class_off.saturating_add(n_pages).min(img.len()))
            .unwrap_or_default()
            .to_vec();
        let class_size_off = class_off.saturating_add(n_pages.saturating_mul(2)).saturating_add(3) & !3;
        let mut class_size = Vec::with_capacity(5);
        for k in 0..5usize {
            let at = class_size_off.saturating_add(k.saturating_mul(4));
            let size = order.u32(img, at);
            match size {
                Some(s) if u64::from(s).saturating_add(14) == 1u64 << (13usize.saturating_add(k)) => class_size.push(s),
                // no 128 KiB class: the first four alone, where no page needs a fifth
                _ if k == 4 && !page_class.contains(&4) => break,
                _ => {
                    return Err(GeometryError::SizeClass {
                        class: k,
                        size: size.unwrap_or(0),
                    });
                }
            }
        }
        Ok(PmmGeometry {
            order,
            directory,
            page_table_off: off,
            pages,
            devices,
            device: 0,
            page_class,
            class_size,
            class_off,
            class_size_off,
            rec_id_max,
        })
    }

    /// The geometry on the flash whose erase sectors are `sectors` (each one's address and length): the first device
    /// record each of whose pages is one of them, whole. Two records that lay the same pages are the same store.
    ///
    /// # Errors
    /// [`GeometryError::NotFitted`]: no record's pages are.
    pub fn fitted(mut self, sectors: &[(u32, u32)]) -> Result<PmmGeometry, GeometryError> {
        let is_sector = |page: usize| {
            let (Ok(at), Ok(size)) = (self.page_addr(page), self.page_size(page)) else {
                return false;
            };
            sectors.contains(&(at, size.saturating_add(14)))
        };
        let device = (0..self.devices.len()).find(|&d| {
            let first = self.first_page(d);
            let n = self.devices.get(d).map_or(0, |r| r.n_pages);
            (first..first.saturating_add(n)).all(is_sector)
        });
        self.device = device.ok_or(GeometryError::NotFitted {
            devices: self.devices.len(),
        })?;
        Ok(self)
    }

    /// The page-table index of device record `device`'s first page.
    fn first_page(&self, device: usize) -> usize {
        self.devices.iter().take(device).map(|d| d.n_pages).sum()
    }

    /// Where the flash of device record `device` ends: the highest end of its pages' sectors. `None` where the image has
    /// no such record or describes none of its pages.
    #[must_use]
    pub fn end_of(&self, device: usize) -> Option<u64> {
        let first = self.first_page(device);
        let n = self.devices.get(device)?.n_pages;
        (first..first.saturating_add(n))
            .filter_map(|p| {
                let (at, size) = (self.page_addr(p).ok()?, self.page_size(p).ok()?);
                Some(u64::from(at).saturating_add(u64::from(size)).saturating_add(14))
            })
            .max()
    }

    /// The device's categories: `(first, count)` × 3 (× 4 in the later images), counted from its first page.
    #[must_use]
    pub fn categories(&self) -> &[(u8, u8)] {
        self.devices.get(self.device).map_or(&[], |d| d.categories.as_slice())
    }

    /// The device's pages of category `cat`, as page-table indices.
    #[must_use]
    pub fn category_pages(&self, cat: u8) -> Vec<usize> {
        let (first, count) = self.categories().get(usize::from(cat)).copied().unwrap_or((0, 0));
        let first = self.first_page(self.device).saturating_add(usize::from(first));
        (first..first.saturating_add(usize::from(count))).collect()
    }

    /// Page `page`'s usable size, `sector − 14`.
    ///
    /// # Errors
    /// [`GeometryError::PageClass`] when the class table does not describe it.
    pub fn page_size(&self, page: usize) -> Result<u32, GeometryError> {
        self.page_class
            .get(page)
            .and_then(|c| self.class_size.get(usize::from(*c)))
            .copied()
            .ok_or(GeometryError::PageClass { page })
    }

    /// Page `page`'s base.
    ///
    /// # Errors
    /// [`GeometryError::PageClass`] for a page outside the table.
    pub fn page_addr(&self, page: usize) -> Result<u32, GeometryError> {
        self.pages.get(page).copied().ok_or(GeometryError::PageClass { page })
    }

    /// The ids of category `cat`, ascending, without the leading `0`.
    #[must_use]
    pub fn ids_in_category(&self, cat: u8) -> Vec<u16> {
        let mut v: Vec<u16> = self
            .directory
            .entries
            .iter()
            .filter(|e| e.category == cat && e.id != 0)
            .map(|e| e.id)
            .collect();
        v.sort_unstable();
        v
    }
}

/// The SW-type self-test's expected string and where it was found (RM-37 03.10: the test row, its function, the
/// literal load, `"7250i"` \[C\]; the boot ROM's cipher is modelled as the identity, so the PM holds the plaintext).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SwTypeFound {
    /// The expected text.
    pub text: String,
    /// The self-test row's address.
    pub test_row: u32,
    /// The test function (Thumb bit cleared).
    pub test_fn: u32,
    /// The literal's address.
    pub literal: u32,
    /// The string's address.
    pub string_va: u32,
}

/// Finds the SW type the image's own `ST_SW_TYPE_VALIDITY_TEST` expects: the test name's self-test row, its function's
/// first Thumb PC-relative literal load, the string it loads (printable, at most six bytes up to a NUL).
#[must_use]
pub fn find_sw_type(img: &[u8]) -> Option<SwTypeFound> {
    let s = img.windows(SW_TYPE_TEST.len()).position(|w| w == SW_TYPE_TEST)?;
    let name_va = crate::DCT4_LINK_BASE.checked_add(u32::try_from(s).ok()?)?;
    let last = img.len().checked_sub(15)?;
    let mut o = 0usize;
    while o < last {
        let at = o;
        o = o.saturating_add(4);
        if be_u32(img, at.saturating_add(4)) != Some(name_va) {
            continue;
        }
        let fn_ = be_u32(img, at)? & !1;
        let Some(f_off) = fn_
            .checked_sub(crate::DCT4_LINK_BASE)
            .and_then(|f| usize::try_from(f).ok())
        else {
            continue;
        };
        if f_off >= img.len().saturating_sub(32) {
            continue;
        }
        for k in (0..24usize).step_by(2) {
            let hw = be_u16(img, f_off.checked_add(k)?)?;
            if !thumb::is_ldr_literal(hw) {
                continue;
            }
            let lit = thumb::ldr_literal(hw, fn_.checked_add(u32::try_from(k).ok()?)?)?;
            let str_va = be_u32(img, usize::try_from(lit.checked_sub(crate::DCT4_LINK_BASE)?).ok()?)?;
            let so = usize::try_from(str_va.checked_sub(crate::DCT4_LINK_BASE)?).ok()?;
            if so >= img.len().saturating_sub(6) {
                return None;
            }
            let raw = img.get(so..so.checked_add(6)?)?;
            let text = raw.split(|b| *b == 0).next().unwrap_or_default();
            if text.is_empty() || !text.iter().all(|c| (0x21..0x7F).contains(c)) {
                return None;
            }
            return Some(SwTypeFound {
                text: text.iter().map(|b| char::from(*b)).collect(),
                test_row: crate::DCT4_LINK_BASE.checked_add(u32::try_from(at).ok()?)?,
                test_fn: fn_,
                literal: lit,
                string_va: str_va,
            });
        }
    }
    None
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use alloc::vec::Vec;

    use super::{MAX_ID, MIN_BEHIND_PAGES, find, find_behind_pages, find_later, locate};

    /// A synthetic directory of `ids` (after the leading 0) at `at`, with descriptors derived from the id.
    fn image(len: usize, at: usize, ids: &[u16]) -> Vec<u8> {
        let mut b = alloc::vec![0x5Au8; len];
        let mut p = at;
        for id in core::iter::once(0)
            .chain(ids.iter().copied())
            .chain(core::iter::once(0))
        {
            b[p..p + 2].copy_from_slice(&id.to_be_bytes());
            p += 2;
        }
        for id in core::iter::once(0).chain(ids.iter().copied()) {
            let mut d = [0u8; 12];
            d[..4].copy_from_slice(&(u32::from(id) * 10).to_be_bytes());
            d[4..6].copy_from_slice(&(id % 7).to_be_bytes());
            d[6..8].copy_from_slice(&(if id % 7 == 0 { 3u16 } else { 0 }).to_be_bytes());
            d[8] = (id % 3) as u8;
            b[p..p + 12].copy_from_slice(&d);
            p += 12;
        }
        b
    }

    #[test]
    fn a_directory_is_found_where_it_was_laid() {
        let ids: Vec<u16> = (1..=80).map(|k| (k * 37) % MAX_ID + 1).collect();
        let b = image(0x4000, 0x1000, &ids);
        let d = find(&b).expect("found");
        assert_eq!((d.ids_at, d.descriptors_at, d.len()), (0x1000, 0x1000 + 2 * 82, 81));
        assert_eq!(d.entries[0].id, 0);
        let e = d.get(ids[5]).expect("an id");
        assert_eq!((e.quota, e.category), (u32::from(ids[5]) * 10, (ids[5] % 3) as u8));
    }

    #[test]
    fn short_runs_duplicates_and_out_of_range_ids_are_no_directory() {
        let ids: Vec<u16> = (1..=40).collect();
        assert_eq!(find(&image(0x4000, 0x1000, &ids)), None, "59 < 60 entries");
        let mut dup: Vec<u16> = (1..=80).collect();
        dup[7] = 3;
        assert_eq!(find(&image(0x4000, 0x1000, &dup)), None);
        let mut big: Vec<u16> = (1..=80).collect();
        big[0] = MAX_ID + 1;
        assert_eq!(find(&image(0x4000, 0x1000, &big)), None);
        assert_eq!(find(&[0u8; 0x2000]), None, "zeros: every id 0");
        assert_eq!(find(&[]), None);
    }

    /// The list of a modem that keeps few records: too short for the two readings by length, and found behind its page
    /// table, with the halfword that keeps the descriptors on a multiple of 4 where the list needs one, and with a
    /// terminator.
    #[test]
    fn a_short_directory_is_found_behind_its_page_table() {
        // `ids` after the leading 0 behind `pages` page addresses at 0x1000, a terminator where `ended`, the
        // descriptors at the next multiple of 4
        let laid = |pages: u32, ids: &[u16], ended: bool| {
            let mut b = alloc::vec![0x5Au8; 0x4000];
            for k in 0..pages {
                let at = 0x1000 + 4 * k as usize;
                b[at..at + 4].copy_from_slice(&(0x013A_0000 + 0x1_0000 * k).to_be_bytes());
            }
            let ids_at = 0x1000 + 4 * pages as usize;
            let list = core::iter::once(0).chain(ids.iter().copied()).chain(ended.then_some(0));
            let mut p = ids_at;
            for id in list {
                b[p..p + 2].copy_from_slice(&id.to_be_bytes());
                p += 2;
            }
            if !p.is_multiple_of(4) {
                b[p..p + 2].fill(0);
                p += 2;
            }
            for id in core::iter::once(0).chain(ids.iter().copied()) {
                let mut d = [0u8; 12];
                d[..4].copy_from_slice(&(u32::from(id) * 10).to_be_bytes());
                d[5] = 1;
                d[8] = (id % 3) as u8;
                b[p..p + 12].copy_from_slice(&d);
                p += 12;
            }
            (b, ids_at)
        };
        for (n, ended) in [(32u16, false), (33, false), (32, true), (33, true)] {
            let ids: Vec<u16> = (1..=n).map(|k| k * 7).collect();
            let (b, ids_at) = laid(9, &ids, ended);
            assert_eq!((find(&b), find_later(&b)), (None, None), "{n}: too short by length");
            let d = find_behind_pages(&b).expect("behind the table");
            let list = 2 * (usize::from(n) + 1 + usize::from(ended));
            assert_eq!(
                (d.ids_at, d.descriptors_at, d.len()),
                (ids_at, ids_at + list.next_multiple_of(4), usize::from(n) + 1)
            );
            assert_eq!(d.get(14).map(|e| (e.quota, e.count_a, e.category)), Some((140, 1, 2)));
            assert_eq!(locate(&b), Some(d));
        }
        let ids: Vec<u16> = (1..=32).collect();
        assert_eq!(locate(&laid(7, &ids, false).0), None, "seven addresses are no table");
        let short = MIN_BEHIND_PAGES as u16 - 2;
        assert_eq!(
            locate(&laid(9, &ids[..usize::from(short)], false).0),
            None,
            "one id short"
        );
        let mut dup = ids.clone();
        dup[7] = 3;
        assert_eq!(locate(&laid(9, &dup, false).0), None, "an id twice");
        let (mut b, ids_at) = laid(9, &ids, false);
        b[ids_at + 2 * 34 + 12 * 20 + 8] = 3;
        assert_eq!(locate(&b), None, "a descriptor of no such category");
    }

    /// A later image's directory of `ids` (after the leading 0) at `at`: with or without the terminator, every fourth
    /// id's descriptor in category 3.
    fn later_image(len: usize, at: usize, ids: &[u16], terminated: bool) -> Vec<u8> {
        let mut b = alloc::vec![0x5Au8; len];
        let mut p = at;
        let list: Vec<u16> = core::iter::once(0)
            .chain(ids.iter().copied())
            .chain(terminated.then_some(0))
            .collect();
        for id in list {
            b[p..p + 2].copy_from_slice(&id.to_be_bytes());
            p += 2;
        }
        for id in core::iter::once(0).chain(ids.iter().copied()) {
            let mut d = [0u8; 12];
            d[..4].copy_from_slice(&(u32::from(id) * 10).to_be_bytes());
            d[4..6].copy_from_slice(&(id % 7).to_be_bytes());
            d[8] = if id % 4 == 3 { 3 } else { (id % 3) as u8 };
            b[p..p + 12].copy_from_slice(&d);
            p += 12;
        }
        b
    }

    /// The later images' directory: an unterminated list (at an odd halfword too) or a fourth category is no directory
    /// to the reference's reading and found by the later one, at its place; [`locate`] takes it.
    #[test]
    fn the_later_images_directory_is_found_by_the_second_reading() {
        let ids: Vec<u16> = (1..=80).map(|k| (k * 37) % MAX_ID + 1).collect();
        for (at, terminated, n) in [
            (0x1000, false, 79),
            (0x1000, false, 80),
            (0x1000, true, 80),
            (0x1002, true, 79),
        ] {
            let b = later_image(0x4000, at, &ids[..n], terminated);
            assert_eq!(find(&b), None, "the reference's reading: {at:#x} {terminated} {n}");
            let d = find_later(&b).expect("the later reading");
            let desc = at + 2 * (n + 1) + if terminated { 2 } else { 0 };
            assert_eq!(
                (d.ids_at, d.descriptors_at, d.len()),
                (at, desc, n + 1),
                "{at:#x} {terminated}"
            );
            assert_eq!(
                d.entries.iter().filter(|e| e.category == 3).count(),
                ids[..n].iter().filter(|i| *i % 4 == 3).count()
            );
            assert_eq!(locate(&b), Some(d));
        }
        // an image the reference reads is read as the reference reads it
        let b = image(0x4000, 0x1000, &(1..=80).collect::<Vec<u16>>());
        assert_eq!(locate(&b), find(&b));
        assert!(locate(&b).is_some());
        // noise, zeros, and a list too short: nothing
        assert_eq!(find_later(&later_image(0x4000, 0x1000, &ids[..40], false)), None);
        assert_eq!(find_later(&[0u8; 0x2000]), None);
        assert_eq!(find_later(&[]), None);
    }
}
