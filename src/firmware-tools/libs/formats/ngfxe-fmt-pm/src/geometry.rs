// SPDX-License-Identifier: MPL-2.0

//! The PMM geometry as the reader locates it in a decrypted MCU image, on its own anchor: the writer's locator
//! (`ngfxe-fw-mcu`'s `pmdir::PmmGeometry`) works from the type directory backwards. Two readings of the same tables
//! that must agree, sharing no code.
//!
//! The tables, contiguous in this order inside the image (RH-20 04.08: the page table at flash `0x016CE4BC`):
//!
//! ```text
//! device records   N x 10 B {u16be first_page, u8 class, u8x6 {first, count} x 3 categories, u8 0}   [+ 2 B pad]
//!                  (the later images: N x 12 B, {first, count} x 4 categories)
//! page table       u32be[total pages]         every device's page bases, one device after the other
//! record-id list   u16be[types]               ids[0] = 0, then distinct ids, [u16be 0x0000] (absent in some builds)
//! type descriptors types x 12 B {u32be quota, u16be count_a, u16be count_b, u8 category <= 2 (3), 00 00 00}
//! page classes     u8[2 x total pages]        the first half: each page's size class
//! class sizes      u32be[5] = 2^(13+k) - 14   (4-byte aligned)
//! ```
//!
//! The locator. (1) The page table: a run of at least 16 words that are 8 KiB-aligned flash addresses holding a 64
//! KiB arithmetic progression of eight (the category-2 pages), grown both ways over every 8 KiB-aligned flash address,
//! so a second device's table (where the reference PMM reader's progression-only growth stops) is part of the run. (2)
//! The device records, read backwards from the table: the fewest records (0 or 2 bytes of padding before the table)
//! whose `first_page` fields are the running sums of their page counts from 0 and whose counts sum to the table's
//! length. The `first_page` running sums hold on every multi-device image \[C\] (RH-30: 0, 30, 56, 82; neither
//! reference tool reads them). Where no run of 10-byte records fits, the later images' 12-byte records with four
//! categories, the fourth the content image's pages (the 3220's 03.30 to 06.22, the 6020's 03.52 and the 6820's 03.70:
//! three devices of 54, 50 and 27 pages \[C:run\]), whose descriptors then name categories up to 3. (3) The class-size
//! table: the five words `2^(13+k) − 14`, first found after the page table, or the first four where an image's flash
//! has no 128 KiB sector (the 3100's 03.10). (4) The directory between them, solved for
//! its type count `N`: the class sizes follow `ids + 2N (+ 2 when the list is terminated) + 12N + 2 × pages`, rounded
//! up to 4 bytes, so at most one `N` fits each layout. It is accepted when the ids are `0` then distinct values in
//! `1..=400`, the terminator (when there is one) is `0x0000` and every descriptor has a category ≤ 2 and zero padding,
//! for both id-list layouts, and when the page classes after it fit the table (a page followed in its category by the
//! next sector must have that sector's class): a list read in the wrong layout passes the directory's own test whenever
//! the quotas are small, and only the classes, read two bytes off, give it away.
//!
//! The emulator's NOR is device 0, the fitted part the reference tools use ("the FITTED device"); [`Geometry::device`]
//! gives any device's pages.

use alloc::vec::Vec;

use ngfxe_bytes::endian::Order;

/// The lowest flash address of a DCT-4 NOR.
pub const FLASH_LO: u32 = 0x0100_0000;
/// The end of the 16 MiB flash window.
pub const FLASH_HI: u32 = 0x0200_0000;

/// What differs between the images that carry the tables: their words' byte order, and where their flash is linked. The
/// layouts are the same, and so are the records the phone writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Form {
    /// The byte order of the tables and of the pages.
    pub order: Order,
    /// The addresses a page may have: the first, and the one past the last.
    pub flash: (u32, u32),
}

impl Form {
    /// The big-endian images, their flash linked at 16 MiB.
    pub const BIG: Form = Form {
        order: Order::Big,
        flash: (FLASH_LO, FLASH_HI),
    };
    /// The little-endian images, their flash linked at 0 \[C:fw: the 6230's 05.50\]. The first block is the boot code's,
    /// never a page's, so a run of zero words is no table.
    pub const LITTLE: Form = Form {
        order: Order::Little,
        flash: (0x0001_0000, 0x0100_0000),
    };

    fn is_page_addr(&self, v: u32) -> bool {
        (self.flash.0..self.flash.1).contains(&v) && v & 0x1FFF == 0
    }
}
/// The largest record id a directory holds.
pub const MAX_ID: u16 = 400;
/// At most this many device records are looked for.
pub const MAX_DEVICES: usize = 8;
/// The shortest page table taken (the reference PMM reader's).
pub const MIN_PAGES: usize = 16;
/// A page spends 14 bytes on itself: the 12-byte header and the 2-byte end marker.
pub const PAGE_OVERHEAD: u32 = 14;
/// The class-size table: usable bytes of the five size classes, `2^(13+k) − 14` (8 to 128 KiB sectors).
pub const CLASS_SIZES: [u32; 5] = [0x1FF2, 0x3FF2, 0x7FF2, 0xFFF2, 0x1_FFF2];

/// The categories a 10-byte device record carries; the later images' 12-byte records carry one more.
pub const CATEGORIES_OF_RECORD: usize = 3;

/// A flash-device record: one alternative flash part's slice of the page table.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Device {
    /// Its first entry in the page table.
    pub first_page: u16,
    /// The sector-architecture class byte (its mapping to parts is \[H\]).
    pub class: u8,
    /// `(first, count)` of categories 0, 1 and 2 (and 3, in the later images' records), relative to
    /// [`Device::first_page`].
    pub categories: Vec<(u8, u8)>,
}

impl Device {
    /// Its page count.
    #[must_use]
    pub fn pages(&self) -> usize {
        self.categories.iter().map(|(_, c)| usize::from(*c)).sum()
    }

    /// The category of its page `local` (relative to [`Device::first_page`]).
    #[must_use]
    pub fn category_of(&self, local: usize) -> Option<u8> {
        self.categories
            .iter()
            .position(|&(f, n)| {
                let (f, n) = (usize::from(f), usize::from(n));
                local >= f && local < f.saturating_add(n)
            })
            .and_then(|c| u8::try_from(c).ok())
    }
}

/// One record type of the directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RecordType {
    /// The PM record id (`0` for the list's first entry).
    pub id: u16,
    /// The bytes reserved for the id.
    pub quota: u32,
    /// Count A: sub-indices or instances.
    pub count_a: u16,
    /// Count B: the alternate second dimension.
    pub count_b: u16,
    /// The storage category (0, 1 or 2; 3 in the later images).
    pub category: u8,
}

impl RecordType {
    /// The declared sub-index count: count A, else count B, else 1.
    #[must_use]
    pub const fn sub_count(&self) -> u16 {
        if self.count_a != 0 {
            self.count_a
        } else if self.count_b != 0 {
            self.count_b
        } else {
            1
        }
    }
}

/// One page of a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PageSlot {
    /// Its index in the whole page table.
    pub index: usize,
    /// Its base address (a sector base).
    pub addr: u32,
    /// Its erase-sector size.
    pub sector: u32,
    /// Its usable record area, `sector − 14`.
    pub usable: u32,
    /// Its category, when the device's categories cover it.
    pub category: Option<u8>,
}

/// The PMM geometry of an image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Geometry {
    /// The image's form: the byte order its pages are read in too.
    pub form: Form,
    /// The image offset of the first device record.
    pub devices_at: usize,
    /// Padding bytes between the last device record and the page table.
    pub devices_pad: usize,
    /// The device records, in table order.
    pub devices: Vec<Device>,
    /// The image offset of the page table.
    pub table_at: usize,
    /// Every page base, every device's.
    pub pages: Vec<u32>,
    /// The image offset of the record-id list.
    pub ids_at: usize,
    /// Whether the list ends in a `0x0000` terminator.
    pub id_list_terminated: bool,
    /// The image offset of the descriptors.
    pub desc_at: usize,
    /// The record types in list order (the leading `0` included).
    pub types: Vec<RecordType>,
    /// The image offset of the page classes.
    pub class_at: usize,
    /// Each page's size class (0..5).
    pub page_class: Vec<u8>,
    /// The image offset of the class-size table.
    pub sizes_at: usize,
}

/// Why no geometry was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum GeometryError {
    /// No run of page addresses carries a 64 KiB progression (the reference PMM reader's words; PMM1 builds have
    /// none).
    #[error("no PMM page address table found")]
    NoPageTable,
    /// A page table whose device records, class sizes or directory do not resolve (the RH-50 03.03 shape).
    #[error(
        "a page table at image offset {table_at:#x} whose device records, class sizes or type directory do not resolve"
    )]
    Unresolved {
        /// The page table's offset (the last candidate's).
        table_at: usize,
    },
}

/// Whether eight words from `o` are a 64 KiB progression of 64 KiB-aligned flash addresses.
fn progression_at(form: Form, img: &[u8], o: usize) -> bool {
    let Some(v) = form.order.u32(img, o) else { return false };
    if !form.is_page_addr(v) || v & 0xFFFF != 0 {
        return false;
    }
    (0u32..8).all(|k| {
        let at = o.checked_add(4usize.saturating_mul(k as usize));
        let want = v.checked_add(0x1_0000u32.saturating_mul(k));
        matches!((at.and_then(|a| form.order.u32(img, a)), want), (Some(w), Some(x)) if w == x)
    })
}

/// A record's length with `n_cats` categories: the first page, the class, the pairs, the zero byte.
const fn record_len(n_cats: usize) -> usize {
    n_cats.saturating_mul(2).saturating_add(4)
}

/// A device record of `n_cats` categories at `at`, when it is one: chained categories and a zero last byte.
fn device_at(order: Order, img: &[u8], at: usize, n_cats: usize) -> Option<Device> {
    let len = record_len(n_cats);
    let rec = img.get(at..at.checked_add(len)?)?;
    let first_page = order.u16(rec, 0)?;
    let class = *rec.get(2)?;
    let mut categories = Vec::with_capacity(n_cats);
    let mut next = 0u32;
    for c in 0..n_cats {
        let f = *rec.get(3usize.checked_add(c.checked_mul(2)?)?)?;
        let n = *rec.get(4usize.checked_add(c.checked_mul(2)?)?)?;
        if u32::from(f) != next {
            return None;
        }
        next = next.checked_add(u32::from(n))?;
        categories.push((f, n));
    }
    (next != 0 && *rec.get(len.checked_sub(1)?)? == 0).then_some(Device {
        first_page,
        class,
        categories,
    })
}

/// The device records before a table of `n_pages` pages at `table_at`: `(devices_at, pad, devices)`, the 10-byte
/// records (three categories), else the later images' (four).
fn devices_before(order: Order, img: &[u8], table_at: usize, n_pages: usize) -> Option<(usize, usize, Vec<Device>)> {
    [CATEGORIES_OF_RECORD, CATEGORIES_OF_RECORD.saturating_add(1)]
        .into_iter()
        .find_map(|n_cats| devices_of(order, img, table_at, n_pages, n_cats))
}

/// [`devices_before`] for records of `n_cats` categories.
fn devices_of(
    order: Order,
    img: &[u8],
    table_at: usize,
    n_pages: usize,
    n_cats: usize,
) -> Option<(usize, usize, Vec<Device>)> {
    let len = record_len(n_cats);
    for k in 1..=MAX_DEVICES {
        for pad in [0usize, 2] {
            let Some(at) = table_at
                .checked_sub(pad)
                .and_then(|t| t.checked_sub(k.checked_mul(len)?))
            else {
                continue;
            };
            let mut devs = Vec::with_capacity(k);
            let mut sum = 0usize;
            for i in 0..k {
                let Some(d) = at
                    .checked_add(i.saturating_mul(len))
                    .and_then(|a| device_at(order, img, a, n_cats))
                else {
                    break;
                };
                if usize::from(d.first_page) != sum {
                    break;
                }
                sum = sum.saturating_add(d.pages());
                devs.push(d);
            }
            if devs.len() == k && sum == n_pages {
                return Some((at, pad, devs));
            }
        }
    }
    None
}

/// The first class-size table at or after `from`: the five sizes, else, in an image whose flash has no 128 KiB sector,
/// the first four alone (the 3100's 03.10, whose 64 Mbit part's sectors are 8 and 64 KiB \[C\]).
fn class_sizes_from(order: Order, img: &[u8], from: usize) -> Option<usize> {
    let mut want = [0u8; 20];
    for (k, v) in CLASS_SIZES.iter().enumerate() {
        want.get_mut(k.checked_mul(4)?..k.checked_mul(4)?.checked_add(4)?)?
            .copy_from_slice(&match order {
                Order::Big => v.to_be_bytes(),
                Order::Little => v.to_le_bytes(),
            });
    }
    let tail = img.get(from..)?;
    [20, 16]
        .iter()
        .find_map(|&n| {
            let want = want.get(..n)?;
            tail.windows(n).position(|w| w == want)
        })
        .and_then(|p| from.checked_add(p))
}

/// The directory between the id list at `ids_at` and the class sizes at `sizes_at`, for the page table `pages` of
/// `devices`: `(terminated, types)`, the layout whose page classes fit the table.
fn directory(
    order: Order,
    img: &[u8],
    ids_at: usize,
    sizes_at: usize,
    pages: &[u32],
    devices: &[Device],
) -> Option<(bool, Vec<RecordType>)> {
    let n_pages = pages.len();
    for terminated in [true, false] {
        let t = if terminated { 2usize } else { 0 };
        // sizes_at == align4(ids_at + t + 14N + 2 * n_pages)  <=>  14N in [sizes_at - 3 - c, sizes_at - c]
        let Some(c) = ids_at
            .checked_add(t)
            .and_then(|x| x.checked_add(n_pages.checked_mul(2)?))
        else {
            continue;
        };
        let Some(hi) = sizes_at.checked_sub(c) else { continue };
        let lo = hi.saturating_sub(3);
        let n = lo.div_ceil(14);
        if n == 0 || n.saturating_mul(14) > hi {
            continue;
        }
        if let Some(types) = types_at(order, img, (ids_at, n), terminated, max_category(devices)) {
            let class_at = ids_at
                .checked_add(n.checked_mul(14)?)?
                .checked_add(if terminated { 2 } else { 0 })?;
            if classes_fit(img, class_at, pages, devices) {
                return Some((terminated, types));
            }
        }
    }
    None
}

/// Whether the page classes read at `class_at` fit the page table: within a device's category, a page followed by
/// the next page one sector higher must have that sector's class. This check tells the two id-list layouts apart when
/// both pass the directory's own test (a wrong layout reads the classes two bytes off).
fn classes_fit(img: &[u8], class_at: usize, pages: &[u32], devices: &[Device]) -> bool {
    let Some(classes) = class_at.checked_add(pages.len()).and_then(|e| img.get(class_at..e)) else {
        return false;
    };
    if classes.iter().any(|c| usize::from(*c) >= CLASS_SIZES.len()) {
        return false;
    }
    let mut seen = 0usize;
    for d in devices {
        let first = usize::from(d.first_page);
        for local in 0..d.pages().saturating_sub(1) {
            let (i, j) = (
                first.saturating_add(local),
                first.saturating_add(local).saturating_add(1),
            );
            if d.category_of(local) != d.category_of(local.saturating_add(1)) {
                continue;
            }
            let (Some(a), Some(b), Some(c)) = (pages.get(i), pages.get(j), classes.get(i)) else {
                continue;
            };
            let Some(size) = CLASS_SIZES
                .get(usize::from(*c))
                .and_then(|u| u.checked_add(PAGE_OVERHEAD))
            else {
                return false;
            };
            if b > a {
                if b.wrapping_sub(*a) != size {
                    return false;
                }
                seen = seen.saturating_add(1);
            }
        }
    }
    seen > 0
}

/// The highest category the directory's descriptors may name: the devices' last (2, or 3 in the later images).
fn max_category(devices: &[Device]) -> u8 {
    let n = devices
        .iter()
        .map(|d| d.categories.len())
        .max()
        .unwrap_or(CATEGORIES_OF_RECORD);
    u8::try_from(n.saturating_sub(1)).unwrap_or(u8::MAX)
}

/// The `n` record types of a list at `ids_at`, when they pass the acceptance test (categories up to `max_cat`).
fn types_at(
    order: Order,
    img: &[u8],
    (ids_at, n): (usize, usize),
    terminated: bool,
    max_cat: u8,
) -> Option<Vec<RecordType>> {
    let desc_at = ids_at
        .checked_add(n.checked_mul(2)?)?
        .checked_add(if terminated { 2 } else { 0 })?;
    if terminated && order.u16(img, ids_at.checked_add(n.checked_mul(2)?)?)? != 0 {
        return None;
    }
    let mut seen = alloc::collections::BTreeSet::new();
    let mut out = Vec::with_capacity(n);
    for j in 0..n {
        let id = order.u16(img, ids_at.checked_add(j.checked_mul(2)?)?)?;
        let valid_id = if j == 0 {
            id == 0
        } else {
            id != 0 && id <= MAX_ID && seen.insert(id)
        };
        if !valid_id {
            return None;
        }
        let d = desc_at.checked_add(j.checked_mul(12)?)?;
        let desc = img.get(d..d.checked_add(12)?)?;
        if desc.get(9..12)? != [0, 0, 0] || *desc.get(8)? > max_cat {
            return None;
        }
        out.push(RecordType {
            id,
            quota: order.u32(desc, 0)?,
            count_a: order.u16(desc, 4)?,
            count_b: order.u16(desc, 6)?,
            category: *desc.get(8)?,
        });
    }
    Some(out)
}

impl Geometry {
    /// The geometry of a memory with no permanent memory in it, read in `form`: no pages and no record types.
    #[must_use]
    pub const fn none(form: Form) -> Geometry {
        Geometry {
            form,
            devices_at: 0,
            devices_pad: 0,
            devices: Vec::new(),
            table_at: 0,
            pages: Vec::new(),
            ids_at: 0,
            id_list_terminated: false,
            desc_at: 0,
            types: Vec::new(),
            class_at: 0,
            page_class: Vec::new(),
            sizes_at: 0,
        }
    }

    /// Locates the geometry in `img`, a decrypted big-endian MCU image whose index 0 is the flash base (a whole die works
    /// too: the tables lie inside its MCU span).
    ///
    /// # Errors
    /// [`GeometryError::NoPageTable`] when no candidate table exists; [`GeometryError::Unresolved`] when candidates
    /// exist but none resolves.
    pub fn locate(img: &[u8]) -> Result<Geometry, GeometryError> {
        Geometry::locate_as(Form::BIG, img)
    }

    /// [`Geometry::locate`] in an image of `form`.
    ///
    /// # Errors
    /// As [`Geometry::locate`].
    pub fn locate_as(form: Form, img: &[u8]) -> Result<Geometry, GeometryError> {
        let mut last_candidate = None;
        let mut o = 0usize;
        while o.checked_add(32).is_some_and(|e| e <= img.len()) {
            if !progression_at(form, img, o) {
                o = o.saturating_add(4);
                continue;
            }
            let mut start = o;
            while let Some(p) = start.checked_sub(4) {
                if form.order.u32(img, p).is_some_and(|v| form.is_page_addr(v)) {
                    start = p;
                } else {
                    break;
                }
            }
            let mut end = o;
            while form.order.u32(img, end).is_some_and(|v| form.is_page_addr(v)) {
                end = end.saturating_add(4);
            }
            let n_pages = end.saturating_sub(start) / 4;
            if n_pages >= MIN_PAGES {
                last_candidate = Some(start);
                // little-endian, the list's 0 and the id after it read as one page more where that id is below 256
                let more = usize::from(form.order == Order::Little);
                let found = (0..=more).find_map(|k| {
                    let end = end.checked_sub(k.checked_mul(4)?)?;
                    Geometry::resolve(form, img, (start, end), n_pages.checked_sub(k)?)
                });
                if let Some(g) = found {
                    return Ok(g);
                }
            }
            o = end.max(o.saturating_add(4));
        }
        Err(
            last_candidate.map_or(GeometryError::NoPageTable, |table_at| GeometryError::Unresolved {
                table_at,
            }),
        )
    }

    fn resolve(form: Form, img: &[u8], (table_at, table_end): (usize, usize), n_pages: usize) -> Option<Geometry> {
        let order = form.order;
        let (devices_at, devices_pad, devices) = devices_before(order, img, table_at, n_pages)?;
        let pages = (0..n_pages)
            .map(|i| order.u32(img, table_at.checked_add(i.checked_mul(4)?)?))
            .collect::<Option<Vec<u32>>>()?;
        let ids_at = table_end;
        let sizes_at = class_sizes_from(order, img, ids_at)?;
        let (terminated, types) = directory(order, img, ids_at, sizes_at, &pages, &devices)?;
        let n = types.len();
        let desc_at = ids_at
            .checked_add(n.checked_mul(2)?)?
            .checked_add(if terminated { 2 } else { 0 })?;
        let class_at = desc_at.checked_add(n.checked_mul(12)?)?;
        let page_class = img.get(class_at..class_at.checked_add(n_pages)?)?.to_vec();
        if page_class.iter().any(|c| usize::from(*c) >= CLASS_SIZES.len()) {
            return None;
        }
        Some(Geometry {
            form,
            devices_at,
            devices_pad,
            devices,
            table_at,
            pages,
            ids_at,
            id_list_terminated: terminated,
            desc_at,
            types,
            class_at,
            page_class,
            sizes_at,
        })
    }

    /// The number of record types (the leading `0` included).
    #[must_use]
    pub fn n_types(&self) -> usize {
        self.types.len()
    }

    /// The highest record id the directory declares.
    #[must_use]
    pub fn max_id(&self) -> u16 {
        self.types.iter().map(|t| t.id).max().unwrap_or(0)
    }

    /// The record type of `id` (never the list's leading `0`).
    #[must_use]
    pub fn record_type(&self, id: u16) -> Option<&RecordType> {
        self.types.iter().skip(1).find(|t| t.id == id)
    }

    /// The directory's entry for `id`, the list's leading `0` included: the lookup the reference PMM reader's scan
    /// makes (its type table is keyed by every id of the list).
    #[must_use]
    pub fn type_of(&self, id: u16) -> Option<&RecordType> {
        self.types.iter().find(|t| t.id == id)
    }

    /// The ids of category `cat`, ascending.
    #[must_use]
    pub fn ids_in_category(&self, cat: u8) -> Vec<u16> {
        let mut v: Vec<u16> = self
            .types
            .iter()
            .skip(1)
            .filter(|t| t.category == cat)
            .map(|t| t.id)
            .collect();
        v.sort_unstable();
        v
    }

    /// The never-erased ids: categories 0 and 1, ascending (9, 10 or 11 per build).
    #[must_use]
    pub fn never_erased(&self) -> Vec<u16> {
        let mut v = self.ids_in_category(0);
        v.extend(self.ids_in_category(1));
        v.sort_unstable();
        v
    }

    /// The erase-sector size of page `index` of the table.
    #[must_use]
    pub fn sector(&self, index: usize) -> Option<u32> {
        let cls = *self.page_class.get(index)?;
        CLASS_SIZES.get(usize::from(cls))?.checked_add(PAGE_OVERHEAD)
    }

    /// Device `d`'s pages, in table order, with their categories.
    #[must_use]
    pub fn device(&self, d: usize) -> Vec<PageSlot> {
        let Some(dev) = self.devices.get(d) else {
            return Vec::new();
        };
        let first = usize::from(dev.first_page);
        (0..dev.pages())
            .filter_map(|local| {
                let index = first.checked_add(local)?;
                let sector = self.sector(index)?;
                Some(PageSlot {
                    index,
                    addr: *self.pages.get(index)?,
                    sector,
                    usable: sector.checked_sub(PAGE_OVERHEAD)?,
                    category: dev.category_of(local),
                })
            })
            .collect()
    }

    /// Device `d`'s category ranges: `(category, lowest page base, highest page end)`.
    #[must_use]
    pub fn category_ranges(&self, d: usize) -> Vec<(u8, u32, u32)> {
        let slots = self.device(d);
        let n = self
            .devices
            .get(d)
            .map_or(CATEGORIES_OF_RECORD, |dev| dev.categories.len());
        (0u8..u8::try_from(n).unwrap_or(u8::MAX))
            .filter_map(|c| {
                let of: Vec<&PageSlot> = slots.iter().filter(|s| s.category == Some(c)).collect();
                let lo = of.iter().map(|s| s.addr).min()?;
                let hi = of.iter().filter_map(|s| s.addr.checked_add(s.sector)).max()?;
                Some((c, lo, hi))
            })
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use alloc::vec::Vec;

    use super::{CLASS_SIZES, Device, Geometry, GeometryError};

    /// A synthetic image with `devices` (each `(cat0, cat1, cat2)` page counts, 8 KiB parameter sectors and 64 KiB
    /// category-2 sectors) and a directory of `ids`, laid at `at`, with `pad` bytes after the device records.
    fn image(devices: &[(u8, u8, u8)], ids: &[u16], terminated: bool, pad: usize) -> Vec<u8> {
        image_of(devices, ids, terminated, pad, CLASS_SIZES.len())
    }

    /// [`image`] with the first `sizes` class sizes alone.
    fn image_of(devices: &[(u8, u8, u8)], ids: &[u16], terminated: bool, pad: usize, sizes: usize) -> Vec<u8> {
        let mut b = alloc::vec![0x5Au8; 0x1_0000];
        let mut p = 0x1000;
        let mut first = 0u16;
        let mut pages: Vec<(u32, u8)> = Vec::new();
        for &(c0, c1, c2) in devices {
            b[p..p + 2].copy_from_slice(&first.to_be_bytes());
            b[p + 2] = 5;
            b[p + 3..p + 9].copy_from_slice(&[0, c0, c0, c1, c0 + c1, c2]);
            b[p + 9] = 0;
            p += 10;
            first += u16::from(c0 + c1 + c2);
            for i in 0..c0 {
                pages.push((0x01FF_C000 + 0x2000 * u32::from(i), 0));
            }
            for i in 0..c1 {
                pages.push((0x01FF_0000 + 0x2000 * u32::from(i), 0));
            }
            for i in 0..c2 {
                pages.push((0x01A0_0000 + 0x1_0000 * u32::from(i), 3));
            }
        }
        p += pad;
        for (a, _) in &pages {
            b[p..p + 4].copy_from_slice(&a.to_be_bytes());
            p += 4;
        }
        for id in core::iter::once(0).chain(ids.iter().copied()) {
            b[p..p + 2].copy_from_slice(&id.to_be_bytes());
            p += 2;
        }
        if terminated {
            b[p..p + 2].copy_from_slice(&[0, 0]);
            p += 2;
        }
        for id in core::iter::once(0).chain(ids.iter().copied()) {
            let mut d = [0u8; 12];
            d[..4].copy_from_slice(&(u32::from(id) * 3).to_be_bytes());
            d[4..6].copy_from_slice(&(id % 5).to_be_bytes());
            d[8] = (id % 3) as u8;
            b[p..p + 12].copy_from_slice(&d);
            p += 12;
        }
        for (_, c) in &pages {
            b[p] = *c;
            p += 1;
        }
        p += pages.len();
        p = (p + 3) & !3;
        for s in &CLASS_SIZES[..sizes] {
            b[p..p + 4].copy_from_slice(&s.to_be_bytes());
            p += 4;
        }
        b
    }

    #[test]
    fn two_devices_and_four_class_sizes() {
        // the 3100's 03.10 shape: two devices of the same pages, no 128 KiB class, an unterminated list
        let ids: Vec<u16> = (1..=117).map(|k| k * 3).collect();
        let g = Geometry::locate(&image_of(&[(2, 6, 23), (2, 6, 23)], &ids, false, 0, 4)).unwrap();
        assert_eq!((g.devices.len(), g.pages.len(), g.n_types()), (2, 62, 118));
        assert_eq!(g.devices.iter().map(|d| d.first_page).collect::<Vec<_>>(), [0, 31]);
        assert!(!g.id_list_terminated);
        assert_eq!(g.device(1)[8].category, Some(2));
    }

    #[test]
    fn one_device_padded_and_terminated() {
        let ids: Vec<u16> = (1..=70).collect();
        let g = Geometry::locate(&image(&[(2, 6, 20)], &ids, true, 2)).unwrap();
        assert_eq!(
            (g.devices.len(), g.devices_pad, g.pages.len(), g.n_types()),
            (1, 2, 28, 71)
        );
        assert!(g.id_list_terminated);
        assert_eq!(g.max_id(), 70);
        let d0 = g.device(0);
        assert_eq!(d0.len(), 28);
        assert_eq!(
            (d0[0].addr, d0[0].sector, d0[0].category),
            (0x01FF_C000, 0x2000, Some(0))
        );
        assert_eq!(
            (d0[8].addr, d0[8].sector, d0[8].category),
            (0x01A0_0000, 0x1_0000, Some(2))
        );
        assert_eq!(g.record_type(9).unwrap().category, 0);
        assert_eq!(g.never_erased().len(), 47);
    }

    #[test]
    fn several_devices_and_an_unterminated_list() {
        let ids: Vec<u16> = (1..=66).map(|k| k * 5).collect();
        let g = Geometry::locate(&image(&[(2, 6, 18), (2, 2, 18), (2, 6, 9)], &ids, false, 2)).unwrap();
        assert_eq!(g.devices.len(), 3);
        assert_eq!(g.devices.iter().map(|d| d.first_page).collect::<Vec<_>>(), [0, 26, 48]);
        assert!(!g.id_list_terminated);
        assert_eq!(g.n_types(), 67);
        assert_eq!(g.device(1).len(), 22);
        assert_eq!(g.device(1)[4].category, Some(2));
        assert_eq!(g.category_ranges(0)[2], (2, 0x01A0_0000, 0x01A0_0000 + 18 * 0x1_0000));
    }

    #[test]
    fn no_table_and_unresolved_tables() {
        assert_eq!(Geometry::locate(&[0u8; 4096]), Err(GeometryError::NoPageTable));
        assert_eq!(Geometry::locate(&[]), Err(GeometryError::NoPageTable));
        // a table whose device record does not chain
        let mut b = image(&[(2, 6, 20)], &(1..=70).collect::<Vec<_>>(), true, 2);
        b[0x1000 + 3] = 1;
        assert!(matches!(Geometry::locate(&b), Err(GeometryError::Unresolved { .. })));
        let d = Device {
            first_page: 0,
            class: 0,
            categories: alloc::vec![(0, 2), (2, 6), (8, 95)],
        };
        assert_eq!(
            (d.pages(), d.category_of(1), d.category_of(8), d.category_of(103)),
            (103, Some(0), Some(2), None)
        );
    }
}
