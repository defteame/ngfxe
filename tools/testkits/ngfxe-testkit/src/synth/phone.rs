// SPDX-License-Identifier: MPL-2.0

//! A whole DCT-4 flash image with a person's files on it, synthesised: [`super::die`]'s MCU with the FileManager's record
//! types in its directory, the language window at the address its header names, and the FileManager laid over 64 KiB
//! pages of the permanent memory, its folders made from the files' paths; and, as on the 3220, a FAT volume in a sector
//! store before them. What a reader of a kept phone's files is tested on.
//!
//! Validated by: the layouts are [`super::pmm`]'s, [`super::ppm`]'s, [`super::fat`]'s and [`super::cnt`]'s, which name
//! their measurements.

use std::collections::BTreeMap;

use super::mcu::{McuSpec, image};
use super::pmm::{BASE, PageSpec, RecSpec, TablesSpec, fragment_index, lay_tables, object, store};
use crate::reference::mcu_checksum;

/// Where the language window is laid.
pub const WINDOW_BASE: u32 = super::die::WINDOW_BASE;
/// Where the permanent memory's 64 KiB pages start.
pub const PAGES_BASE: u32 = 0x01A0_0000;
/// Where a sector store is laid: between the window and the pages.
pub const SECTORS_BASE: u32 = 0x0190_0000;
/// Such a page's bytes.
pub const PAGE: u32 = 0x1_0000;
/// The bytes of a page its records share.
const USABLE: usize = PAGE as usize - 14;
/// The image's length: 16 MiB.
pub const LEN: usize = 16 << 20;

/// A file to put on the phone.
#[derive(Clone, Debug)]
pub struct FileSpec {
    /// Its path (`Gallery/Images/Image001.jpg`): the folders on the way are made.
    pub path: String,
    /// Its type id in the store.
    pub typ: u32,
    /// Its bytes; `None` for an object whose data record is missing.
    pub data: Option<Vec<u8>>,
    /// The size its object records (0: none).
    pub size: u32,
    /// The record that holds its bytes: 158, or 19 for a message's and 18 for a Java app's.
    pub record: u16,
    /// Its attributes.
    pub attrs: [u8; 4],
    /// The bytes of a piece, for a file kept in pieces.
    pub piece: Option<usize>,
}

impl FileSpec {
    /// A file as the phone writes one: its size recorded, its bytes in one record of 158.
    #[must_use]
    pub fn new(path: &str, typ: u32, data: &[u8]) -> FileSpec {
        FileSpec {
            path: path.to_owned(),
            typ,
            data: Some(data.to_vec()),
            size: data.len() as u32,
            record: 158,
            attrs: [0; 4],
            piece: None,
        }
    }
}

/// A phone to make.
#[derive(Clone, Debug, Default)]
pub struct PhoneSpec {
    /// Its files.
    pub files: Vec<FileSpec>,
    /// Records laid after the files' as they are: dead ones, second copies, other stores'.
    pub records: Vec<RecSpec>,
    /// The window's bytes; none leaves it erased.
    pub window: Vec<u8>,
    /// The sector store's blocks ([`super::cnt::store`]); none leaves the flash there erased.
    pub sectors: Vec<u8>,
}

/// A phone made.
#[derive(Clone, Debug)]
pub struct Phone {
    /// Its flash image.
    pub die: Vec<u8>,
    /// Each file's object id, in the order given.
    pub ids: Vec<u16>,
    /// Each file's data sub-index.
    pub subs: Vec<u16>,
}

/// Where the permanent memory's tables are in the MCU.
pub const TABLES: usize = 0x8000;

/// The permanent memory's tables: the FileManager's record types in category 2.
#[must_use]
pub fn tables() -> TablesSpec {
    let mut tables = TablesSpec::one_device(0);
    tables.types = (1..=90u16)
        .map(|id| (id, 4096, 400, 0, if id == 18 || id == 19 { 2 } else { 1 }))
        .chain([(157, 1 << 20, 4000, 0, 2), (158, 4 << 20, 4000, 0, 2)])
        .collect();
    tables
}

/// The MCU: [`super::die::mcu`]'s, with [`tables`].
#[must_use]
pub fn mcu() -> Vec<u8> {
    let mut img = image(&McuSpec {
        len: 0x2_0000,
        banner: Some((0x3000, "V z9.99\n01-01-01\nZZ-0\n(c) Test".into())),
        ..McuSpec::typical(21)
    });
    let _ = lay_tables(&mut img, TABLES, &tables());
    let sum = mcu_checksum(&img);
    img[0x26..0x28].copy_from_slice(&sum.to_be_bytes());
    img
}

/// `records` over as many 64 KiB pages as they need, in order.
fn pages(records: &[RecSpec]) -> Vec<PageSpec> {
    let mut out: Vec<Vec<RecSpec>> = vec![Vec::new()];
    let mut used = 0usize;
    for r in records {
        let total = 16 + r.payload.len() + (r.payload.len() & 1);
        assert!(total <= USABLE, "a record longer than a page");
        if used + total > USABLE {
            out.push(Vec::new());
            used = 0;
        }
        used += total;
        out.last_mut().expect("a page").push(r.clone());
    }
    out.into_iter()
        .enumerate()
        .map(|(i, r)| PageSpec::active(PAGES_BASE + PAGE * i as u32, PAGE, r))
        .collect()
}

/// The phone of `spec`.
///
/// # Panics
/// When a file's piece, or what it holds in one record, does not fit a page.
#[must_use]
pub fn phone(spec: &PhoneSpec) -> Phone {
    // the folders, from the paths; object 1 is the store itself
    let mut folders: BTreeMap<String, u16> = BTreeMap::new();
    let mut objects: Vec<RecSpec> = vec![RecSpec::live(
        157,
        1,
        &object("Permanent_memory", 2, 0x0FFF_FFFF, 0, 0, &[]),
    )];
    let mut free = 2u16..;
    let mut take = move || free.next().expect("an object id");
    let mut ids = Vec::new();
    let mut subs = Vec::new();
    let mut data: Vec<RecSpec> = Vec::new();
    let mut indexes: Vec<(usize, Vec<usize>)> = Vec::new();
    for (i, f) in spec.files.iter().enumerate() {
        let mut parent = 1u16;
        let (dirs, name) = f.path.rsplit_once('/').unwrap_or(("", &f.path));
        let mut at = String::new();
        for d in dirs.split('/').filter(|d| !d.is_empty()) {
            at = format!("{at}/{d}");
            parent = *folders.entry(at.clone()).or_insert_with(|| {
                let id = take();
                objects.push(RecSpec::live(
                    157,
                    id,
                    &object(d, 2, 0x0001_0000 | u32::from(parent), 0, 0, &[]),
                ));
                id
            });
        }
        let (id, sub) = (take(), i as u16 + 1);
        ids.push(id);
        subs.push(sub);
        let mut o = object(name, f.typ, 0x0001_0000 | u32::from(parent), f.size, sub, &[]);
        o[0xD6..0xD8].copy_from_slice(&f.record.to_be_bytes());
        o[0xE0..0xE4].copy_from_slice(&f.attrs);
        objects.push(RecSpec::live(157, id, &o));
        match (&f.data, f.piece) {
            (None, _) => {}
            (Some(d), None) => data.push(RecSpec::live(f.record, sub, d)),
            (Some(d), Some(piece)) => {
                let first = data.len();
                for (k, p) in d.chunks(piece).enumerate() {
                    data.push(RecSpec {
                        fraglink: k as u8 + 1,
                        ..RecSpec::live(f.record, sub, p)
                    });
                }
                let pieces: Vec<usize> = (first..data.len()).collect();
                indexes.push((data.len(), pieces.clone()));
                data.push(RecSpec {
                    fraglink: 0,
                    ..RecSpec::live(f.record, sub, &fragment_index(&vec![0; pieces.len()]))
                });
            }
        }
    }
    let files = data.len();
    let mut records = data;
    records.extend(objects);
    records.extend(spec.records.iter().cloned());
    // laid once to learn the pieces' addresses, then with them in the indexes
    let (_, addrs) = store(PAGES_BASE, LEN - (PAGES_BASE - BASE) as usize, &pages(&records));
    let flat: Vec<u32> = addrs.concat();
    for (index, pieces) in indexes {
        assert!(index < files, "an index among the files' records");
        records[index].payload = fragment_index(&pieces.iter().map(|p| flat[*p]).collect::<Vec<_>>());
    }
    let (pmm, _) = store(PAGES_BASE, LEN - (PAGES_BASE - BASE) as usize, &pages(&records));
    let mut die = vec![0xFF; LEN];
    let mcu = mcu();
    die[..mcu.len()].copy_from_slice(&mcu);
    let window = (WINDOW_BASE - BASE) as usize;
    die[window..window + spec.window.len()].copy_from_slice(&spec.window);
    let sectors = (SECTORS_BASE - BASE) as usize;
    die[sectors..sectors + spec.sectors.len()].copy_from_slice(&spec.sectors);
    die[(PAGES_BASE - BASE) as usize..].copy_from_slice(&pmm);
    Phone { die, ids, subs }
}
