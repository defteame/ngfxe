// SPDX-License-Identifier: MPL-2.0

//! A FAT12 or FAT16 volume, synthesised from Microsoft's FAT specification: 512-byte sectors, two tables, 512 entries at
//! the top, long names beside made-up short ones, deleted entries left where they were, and files in scattered clusters.
//! Validated by: the same reader lists the 3220's own volume as the phone does.

use std::collections::BTreeMap;

/// A sector's bytes.
pub const SECTOR: usize = 512;
/// The entries at the volume's top.
const ROOT_ENTRIES: usize = 512;

/// A file or a folder to put in the volume.
#[derive(Clone, Debug)]
pub struct FatFile {
    /// Its path (`predefgallery/predefphotos/Image001.jpg`): the folders on the way are made.
    pub path: String,
    /// Its bytes; `None` for a folder.
    pub data: Option<Vec<u8>>,
    /// Its attributes besides a folder's.
    pub attrs: u8,
    /// Whether its entry is marked deleted and its clusters free, its bytes left there.
    pub deleted: bool,
}

impl FatFile {
    /// A file with the archive attribute, as the phone writes one.
    #[must_use]
    pub fn new(path: &str, data: &[u8]) -> FatFile {
        FatFile {
            path: path.to_owned(),
            data: Some(data.to_vec()),
            attrs: 0x20,
            deleted: false,
        }
    }
}

/// A volume to make.
#[derive(Clone, Debug)]
pub struct FatSpec {
    /// Its sectors: 12-bit tables below 4,085 clusters, 16-bit ones from there.
    pub sectors: usize,
    /// A cluster's sectors.
    pub per_cluster: usize,
    /// Its files.
    pub files: Vec<FatFile>,
    /// Whether each file's clusters are every other one, so none is in one run.
    pub scattered: bool,
}

impl FatSpec {
    /// The 3220's shape: 5,248 sectors, one to a cluster.
    #[must_use]
    pub fn phone(files: Vec<FatFile>) -> FatSpec {
        FatSpec {
            sectors: 5248,
            per_cluster: 1,
            files,
            scattered: false,
        }
    }
}

/// A folder being filled: its entries' bytes, and its first cluster (0: the top).
#[derive(Default)]
struct Folder {
    entries: Vec<u8>,
    cluster: u16,
}

/// The volume being made.
struct Made {
    bytes: Vec<u8>,
    fat12: bool,
    table_sectors: usize,
    data: usize,
    cluster: usize,
    next: u16,
    step: u16,
}

impl Made {
    fn set(&mut self, n: u16, value: u16) {
        for t in 0..2 {
            let table = SECTOR * (1 + t * self.table_sectors);
            let n = usize::from(n);
            if self.fat12 {
                let at = table + n + n / 2;
                let old = u16::from_le_bytes([self.bytes[at], self.bytes[at + 1]]);
                let v = value & 0xFFF;
                let new = if n % 2 == 0 {
                    old & 0xF000 | v
                } else {
                    old & 0x000F | v << 4
                };
                self.bytes[at..at + 2].copy_from_slice(&new.to_le_bytes());
            } else {
                let at = table + 2 * n;
                self.bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
            }
        }
    }

    /// Puts `data` in new clusters, linked unless `free`, and answers the first (0 for none).
    fn put(&mut self, data: &[u8], free: bool) -> u16 {
        let clusters: Vec<u16> = data
            .chunks(self.cluster)
            .map(|piece| {
                let c = self.next;
                self.next += self.step;
                let at = self.data + (usize::from(c) - 2) * self.cluster;
                self.bytes[at..at + piece.len()].copy_from_slice(piece);
                c
            })
            .collect();
        if !free {
            for (i, c) in clusters.iter().enumerate() {
                self.set(*c, clusters.get(i + 1).copied().unwrap_or(0xFFFF));
            }
        }
        clusters.first().copied().unwrap_or(0)
    }
}

/// A crafted volume: at its top `entries` folders, or files of the volume's size, that all name one chain of `clusters` (no
/// fewer than a 16-bit table's 4,085), from its start or each one cluster further down it (`apart`), in the volume's order or
/// with no two neighbours (`scattered`). A reader that follows the chain for each entry holds `entries` times the chain.
///
/// # Panics
/// When the counts are past what a volume's fields hold.
#[must_use]
pub fn crowd(entries: usize, clusters: usize, folders: bool, apart: bool, scattered: bool) -> Vec<u8> {
    assert!(
        (4085..65_500).contains(&clusters) && entries <= 65_520,
        "a 16-bit volume"
    );
    let top = entries.next_multiple_of(SECTOR / 32).max(16);
    let table_sectors = ((clusters + 2) * 2).div_ceil(SECTOR);
    let table = SECTOR;
    let root = table + table_sectors * SECTOR;
    let data = root + top * 32;
    let mut v = vec![0u8; data + clusters * SECTOR];
    v[..3].copy_from_slice(&[0xEB, 0x3C, 0x90]);
    v[11..13].copy_from_slice(&(SECTOR as u16).to_le_bytes());
    v[13] = 1;
    v[14..16].copy_from_slice(&1u16.to_le_bytes());
    v[16] = 1;
    v[17..19].copy_from_slice(&(top as u16).to_le_bytes());
    v[22..24].copy_from_slice(&(table_sectors as u16).to_le_bytes());
    v[32..36].copy_from_slice(&((data / SECTOR + clusters) as u32).to_le_bytes());
    // the chain: every cluster in turn, or the even ones and then the odd
    let order: Vec<u16> = if scattered {
        (0..clusters)
            .step_by(2)
            .chain((1..clusters).step_by(2))
            .map(|c| c as u16 + 2)
            .collect()
    } else {
        (0..clusters).map(|c| c as u16 + 2).collect()
    };
    for (i, c) in order.iter().enumerate() {
        let next = order.get(i + 1).copied().unwrap_or(0xFFFF);
        let at = table + 2 * usize::from(*c);
        v[at..at + 2].copy_from_slice(&next.to_le_bytes());
    }
    for i in 0..entries {
        let first = order[if apart { i % order.len() } else { 0 }];
        let name = format!("{i:<8}   ");
        let mut e = [0u8; 32];
        e[..11].copy_from_slice(name.as_bytes());
        e[11] = if folders { 0x10 } else { 0x20 };
        e[26..28].copy_from_slice(&first.to_le_bytes());
        let size = if folders { 0 } else { clusters * SECTOR };
        e[28..32].copy_from_slice(&(size as u32).to_le_bytes());
        v[root + 32 * i..root + 32 * (i + 1)].copy_from_slice(&e);
    }
    v
}

/// The long name's entries for `name`, then the short one's: `short` with its attributes, cluster and size, stamped
/// 2004-12-07 10:42:30.
#[must_use]
pub fn entry(name: &str, short: [u8; 11], attrs: u8, cluster: u16, size: u32) -> Vec<u8> {
    let sum = short.iter().fold(0u8, |s, b| s.rotate_right(1).wrapping_add(*b));
    let mut units: Vec<u16> = name.encode_utf16().collect();
    if !units.len().is_multiple_of(13) {
        units.push(0);
    }
    units.resize(units.len().next_multiple_of(13), 0xFFFF);
    let parts = units.len() / 13;
    let mut out = Vec::new();
    for (i, part) in units.chunks(13).enumerate().rev() {
        let mut e = [0u8; 32];
        e[0] = (i + 1) as u8 | if i + 1 == parts { 0x40 } else { 0 };
        e[11] = 0x0F;
        e[13] = sum;
        let places = (1..11).step_by(2).chain((14..26).step_by(2)).chain((28..32).step_by(2));
        for (at, u) in places.zip(part) {
            e[at..at + 2].copy_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&e);
    }
    let mut e = [0u8; 32];
    e[..11].copy_from_slice(&short);
    e[11] = attrs;
    e[22..24].copy_from_slice(&(10u16 << 11 | 42 << 5 | 15).to_le_bytes());
    e[24..26].copy_from_slice(&(24u16 << 9 | 12 << 5 | 7).to_le_bytes());
    e[26..28].copy_from_slice(&cluster.to_le_bytes());
    e[28..32].copy_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&e);
    out
}

/// The volume of `spec`, whole.
///
/// # Panics
/// When its files do not fit.
#[must_use]
pub fn volume(spec: &FatSpec) -> Vec<u8> {
    let root_sectors = ROOT_ENTRIES * 32 / SECTOR;
    // the tables' size and the clusters' count settle each other
    let mut table_sectors = 1;
    let (clusters, fat12) = loop {
        let clusters = (spec.sectors - 1 - 2 * table_sectors - root_sectors) / spec.per_cluster;
        let fat12 = clusters < 4085;
        let bits = (clusters + 2) * if fat12 { 12 } else { 16 };
        let need = bits.div_ceil(8 * SECTOR);
        if need <= table_sectors {
            break (clusters, fat12);
        }
        table_sectors = need;
    };
    let mut bytes = vec![0u8; spec.sectors * SECTOR];
    bytes[..3].copy_from_slice(&[0xEB, 0x3C, 0x90]);
    bytes[11..13].copy_from_slice(&(SECTOR as u16).to_le_bytes());
    bytes[13] = spec.per_cluster as u8;
    bytes[14] = 1;
    bytes[16] = 2;
    bytes[17..19].copy_from_slice(&(ROOT_ENTRIES as u16).to_le_bytes());
    bytes[19..21].copy_from_slice(&(spec.sectors as u16).to_le_bytes());
    bytes[21] = 0xF8;
    bytes[22..24].copy_from_slice(&(table_sectors as u16).to_le_bytes());
    bytes[43..54].copy_from_slice(b"VOLUMELABEL");
    bytes[510..512].copy_from_slice(&[0x55, 0xAA]);
    let root = SECTOR * (1 + 2 * table_sectors);
    let mut v = Made {
        bytes,
        fat12,
        table_sectors,
        data: root + root_sectors * SECTOR,
        cluster: spec.per_cluster * SECTOR,
        next: 2,
        step: if spec.scattered { 2 } else { 1 },
    };
    v.set(0, 0xFFF8);
    v.set(1, 0xFFFF);

    // the folders, each before its own files; a label at the top
    let mut folders: BTreeMap<String, Folder> = BTreeMap::new();
    let mut label = [0u8; 32];
    label[..11].copy_from_slice(b"VOLUMELABEL");
    label[11] = 0x08;
    folders.entry(String::new()).or_default().entries.extend(label);
    let mut short = 0u32;
    for f in &spec.files {
        let (dirs, name) = f.path.rsplit_once('/').unwrap_or(("", &f.path));
        let mut at = String::new();
        for d in dirs.split('/').filter(|d| !d.is_empty()) {
            at = if at.is_empty() {
                d.to_owned()
            } else {
                format!("{at}/{d}")
            };
            folders.entry(at.clone()).or_default();
        }
        short += 1;
        let mut raw = *b"FILE0000BIN";
        raw[4..8].copy_from_slice(format!("{short:04}").as_bytes());
        let mut e = match &f.data {
            None => {
                folders.entry(f.path.clone()).or_default();
                continue;
            }
            Some(d) => {
                let first = v.put(d, f.deleted);
                entry(name, raw, f.attrs, first, d.len() as u32)
            }
        };
        if f.deleted {
            e.chunks_mut(32).for_each(|p| p[0] = 0xE5);
        }
        folders.entry(at).or_default().entries.extend(e);
    }
    // each folder's own cluster, from the deepest: its parent's entry names it
    let mut names: Vec<String> = folders.keys().filter(|k| !k.is_empty()).cloned().collect();
    names.sort_by_key(|n| std::cmp::Reverse(n.matches('/').count()));
    for n in names {
        short += 1;
        let mut raw = *b"DIR00000   ";
        raw[3..8].copy_from_slice(format!("{short:05}").as_bytes());
        let mut own = entry("", *b".          ", 0x10, 0, 0);
        own.drain(..own.len() - 32);
        own.extend(&entry("", *b"..         ", 0x10, 0, 0)[..]);
        let folder = folders.get_mut(&n).expect("a folder named");
        own.append(&mut folder.entries);
        folder.cluster = v.put(&own, false);
        let cluster = folder.cluster;
        let (parent, name) = n.rsplit_once('/').unwrap_or(("", &n));
        folders
            .get_mut(parent)
            .expect("a folder's parent")
            .entries
            .extend(entry(name, raw, 0x10, cluster, 0));
    }
    let top = &folders[""].entries;
    assert!(top.len() <= ROOT_ENTRIES * 32, "too many files at the volume's top");
    v.bytes[root..root + top.len()].copy_from_slice(top);
    assert!(usize::from(v.next) <= clusters + 2, "the files do not fit the volume");
    v.bytes
}
