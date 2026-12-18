// SPDX-License-Identifier: MPL-2.0

//! A new FAT16 volume from a list of folders and files: what a formatted memory card with files on it holds.
//!
//! The volume is laid as the specification has it (§3 to §7): 512-byte sectors, one reserved, two tables, 512 entries at the
//! top, and the cluster sizes of its table of FAT16 sizes (§3.5). Every file and folder lies in one run. A name that is no
//! plain short name gets a long one beside a made-up short one. Sectors that stay empty are not written, so the medium's are
//! taken to be empty: the caller lays the volume on an erased one.

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::attr;
use crate::directory::{Dos, ENTRY, checksum};

/// A sector's bytes.
pub const SECTOR: usize = 512;
/// The entries at the volume's top.
const ROOT_ENTRIES: u32 = 512;
/// The top's sectors.
const ROOT_SECTORS: u32 = 32;
/// The tables.
const TABLES: u32 = 2;
/// The sectors before the first table.
const RESERVED: u32 = 1;
/// The longest name an entry holds, UTF-16 units.
pub(crate) const NAME_MAX: usize = 255;
/// The largest file's bytes.
const FILE_MAX: u64 = u32::MAX as u64;

/// A folder or a file to put in a new volume.
#[derive(Clone, Copy, Debug)]
pub struct New<'a> {
    /// The folders it is in, from the top; those not named themselves are made.
    pub folder: &'a [String],
    /// Its name.
    pub name: &'a str,
    /// Its bytes; `None` for a folder.
    pub data: Option<&'a [u8]>,
    /// When it was last written.
    pub time: Option<Dos>,
}

/// What a new volume is, beside its files.
#[derive(Clone, Copy, Debug)]
pub struct Format<'a> {
    /// Its sectors.
    pub sectors: u32,
    /// The sectors of the medium before it.
    pub before: u32,
    /// Its serial number.
    pub serial: u32,
    /// Its label, the first 11 characters, none for no label. It goes into the boot sector alone, in its own letters, as the 6230
    /// labels a card it formats \[C:run\].
    pub label: &'a str,
    /// When its folders that no one named were made.
    pub time: Dos,
}

/// Why no volume was made.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MakeError {
    /// The size is none a FAT16 volume has.
    #[error("no FAT16 volume has {0} sectors")]
    Size(u32),
    /// The files do not fit.
    #[error("the files need {need} bytes and the volume has room for {room}")]
    Full {
        /// The bytes of the clusters they take.
        need: u64,
        /// The bytes of the volume's clusters.
        room: u64,
    },
    /// The top holds fewer entries than it was given.
    #[error("too many files and folders outside a folder")]
    Top,
    /// Two things of one name in one folder, whatever their case.
    #[error("{0} is there twice")]
    Twice(String),
    /// A name no entry holds.
    #[error("{0:?} can't be a name on the volume")]
    Name(String),
}

/// Where things lie in a new volume, in sectors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Layout {
    per_cluster: u32,
    per_table: u32,
    root: u32,
    data: u32,
    clusters: u32,
}

impl Layout {
    /// The layout of a volume of `sectors`: the specification's cluster sizes, by the disk's size.
    fn of(sectors: u32) -> Option<Layout> {
        let per_cluster = match sectors {
            ..=8400 => return None,
            8401..=32_680 => 2,
            32_681..=262_144 => 4,
            262_145..=524_288 => 8,
            524_289..=1_048_576 => 16,
            1_048_577..=2_097_152 => 32,
            2_097_153..=4_194_304 => 64,
            _ => return None,
        };
        let fixed = RESERVED.saturating_add(ROOT_SECTORS);
        // each cluster costs its sectors and two bytes in each table: 256 entries to a table's sector
        let per_unit = 256u32.saturating_mul(per_cluster).saturating_add(TABLES);
        let per_table = sectors.checked_sub(fixed)?.div_ceil(per_unit);
        let root = RESERVED.saturating_add(TABLES.saturating_mul(per_table));
        let data = root.saturating_add(ROOT_SECTORS);
        let clusters = sectors.checked_sub(data)?.checked_div(per_cluster)?;
        (4085..65_525).contains(&clusters).then_some(Layout {
            per_cluster,
            per_table,
            root,
            data,
            clusters,
        })
    }

    /// A cluster's bytes.
    fn cluster(self) -> usize {
        SECTOR.saturating_mul(self.per_cluster as usize)
    }

    /// The clusters `bytes` take.
    fn taken(self, bytes: usize) -> u32 {
        u32::try_from(bytes.div_ceil(self.cluster().max(1))).unwrap_or(u32::MAX)
    }
}

/// The room a new volume of `sectors` has for files and folders, bytes; `None` where no FAT16 volume has that size.
#[must_use]
pub fn room(sectors: u32) -> Option<u64> {
    let l = Layout::of(sectors)?;
    Some(u64::from(l.clusters).saturating_mul(l.cluster() as u64))
}

/// A folder or a file in the tree being laid.
struct Node<'a> {
    /// Where its folder is in the list; 0, the top, is in itself.
    up: usize,
    name: &'a str,
    data: Option<&'a [u8]>,
    time: Dos,
    short: [u8; 11],
    /// The entries it takes: its long name's and its own.
    entries: usize,
    /// A folder's own bytes of entries.
    size: usize,
    /// Its first cluster, 0 for none.
    cluster: u32,
}

impl Node<'_> {
    fn bytes(&self) -> usize {
        self.data.map_or(self.size, <[u8]>::len)
    }
}

/// Lays a new volume with `files` on it, giving `put` each sector that is not empty, by its number in the volume.
///
/// # Errors
/// [`MakeError`]; `put` was not called.
pub fn make(f: &Format<'_>, files: &[New<'_>], put: &mut dyn FnMut(u32, &[u8; SECTOR])) -> Result<(), MakeError> {
    let l = Layout::of(f.sectors).ok_or(MakeError::Size(f.sectors))?;
    let label = label(f.label);
    let mut nodes = tree(f, files)?;
    // a folder's entries: its own two links, which the top has not, then what is in it
    let mut entries: Vec<usize> = nodes.iter().map(|_| 2).collect();
    if let Some(top) = entries.first_mut() {
        *top = 0;
    }
    for n in nodes.iter().skip(1) {
        if let Some(e) = entries.get_mut(n.up) {
            *e = e.saturating_add(n.entries);
        }
    }
    if entries.first().is_some_and(|n| *n > ROOT_ENTRIES as usize) {
        return Err(MakeError::Top);
    }
    let mut next = 2u32;
    let mut need = 0u32;
    for (n, count) in nodes.iter_mut().zip(&entries).skip(1) {
        n.size = if n.data.is_none() {
            count.saturating_mul(ENTRY)
        } else {
            0
        };
        let clusters = l.taken(n.bytes());
        n.cluster = if clusters == 0 { 0 } else { next };
        next = next.saturating_add(clusters);
        need = need.saturating_add(clusters);
    }
    if need > l.clusters {
        let bytes = |n: u32| u64::from(n).saturating_mul(l.cluster() as u64);
        return Err(MakeError::Full {
            need: bytes(need),
            room: bytes(l.clusters),
        });
    }
    put(0, &boot(f, l, label.as_ref()));
    tables(l, &nodes, put);
    let mut inside: Vec<Vec<usize>> = nodes.iter().map(|_| Vec::new()).collect();
    for (i, n) in nodes.iter().enumerate().skip(1) {
        if let Some(v) = inside.get_mut(n.up) {
            v.push(i);
        }
    }
    for ((i, n), inside) in nodes.iter().enumerate().zip(&inside) {
        let at = match n.cluster.checked_sub(2) {
            Some(c) => l.data.saturating_add(c.saturating_mul(l.per_cluster)),
            None if i == 0 => l.root,
            None => continue,
        };
        match n.data {
            Some(d) => lay(at, d, put),
            None => lay(at, &folder(&nodes, i, inside), put),
        }
    }
    Ok(())
}

/// The folders and files as a tree, the top first and a folder before what is in it.
fn tree<'a>(f: &Format<'_>, files: &[New<'a>]) -> Result<Vec<Node<'a>>, MakeError> {
    let node = |up, name, data, time: Option<Dos>| Node {
        up,
        name,
        data,
        time: time.unwrap_or(f.time),
        short: [b' '; 11],
        entries: 0,
        size: 0,
        cluster: 0,
    };
    let mut nodes = Vec::from([node(0, "", None, None)]);
    // each by its folder and its name in one case, as a name is looked for
    let mut by_name: BTreeMap<(usize, String), usize> = BTreeMap::new();
    for new in files {
        let mut up = 0usize;
        for name in new.folder {
            let key = (up, name.to_uppercase());
            up = match by_name.get(&key) {
                Some(at) if nodes.get(*at).is_some_and(|n| n.data.is_none()) => *at,
                Some(_) => return Err(MakeError::Twice(name.clone())),
                None => {
                    named(name)?;
                    nodes.push(node(up, name, None, None));
                    let at = nodes.len().saturating_sub(1);
                    by_name.insert(key, at);
                    at
                }
            };
        }
        named(new.name)?;
        if new.data.is_some_and(|d| d.len() as u64 > FILE_MAX) {
            return Err(MakeError::Name(new.name.to_owned()));
        }
        let key = (up, new.name.to_uppercase());
        match by_name.get(&key).and_then(|at| nodes.get_mut(*at)) {
            // a folder made on the way to a file, now named itself
            Some(n) if n.data.is_none() && new.data.is_none() => n.time = new.time.unwrap_or(f.time),
            Some(_) => return Err(MakeError::Twice(new.name.to_owned())),
            None => {
                nodes.push(node(up, new.name, new.data, new.time));
                by_name.insert(key, nodes.len().saturating_sub(1));
            }
        }
    }
    let mut shorts: BTreeMap<(usize, [u8; 11]), ()> = BTreeMap::new();
    // the names that are short as they are first, so that none made up takes one of them
    for made_up in [false, true] {
        for n in nodes.iter_mut().skip(1) {
            let plain = plain_short(n.name);
            if plain.is_some() == made_up {
                continue;
            }
            n.short = match plain {
                Some(s) => s,
                None => short_for(n.name, |s| !shorts.contains_key(&(n.up, *s)))
                    .ok_or_else(|| MakeError::Name(n.name.to_owned()))?,
            };
            shorts.insert((n.up, n.short), ());
            let long = if made_up {
                n.name.encode_utf16().count().div_ceil(UNITS)
            } else {
                0
            };
            n.entries = long.saturating_add(1);
        }
    }
    Ok(nodes)
}

/// Whether `name` can be one: not empty, not too long, none of the characters a name cannot have, no space or dot at its end.
pub(crate) fn named(name: &str) -> Result<(), MakeError> {
    let wrong = |c: char| c.is_control() || matches!(c, '"' | '*' | '/' | ':' | '<' | '>' | '?' | '\\' | '|');
    let ok = !name.is_empty()
        && name.encode_utf16().count() <= NAME_MAX
        && !name.contains(wrong)
        && !name.ends_with([' ', '.']);
    ok.then_some(()).ok_or_else(|| MakeError::Name(name.to_owned()))
}

/// Whether a short name may have `b` as it is: capitals, digits and the marks the specification lists (§6.1).
fn short_byte(b: u8) -> bool {
    b.is_ascii_uppercase() || b.is_ascii_digit() || b"!#$%&'()-@^_`{}~".contains(&b)
}

/// A stem and an extension in their places.
fn placed(stem: &[u8], ext: &[u8]) -> [u8; 11] {
    let mut out = [b' '; 11];
    for (to, b) in out.iter_mut().zip(stem.iter().take(8)) {
        *to = *b;
    }
    for (to, b) in out.iter_mut().skip(8).zip(ext.iter().take(3)) {
        *to = *b;
    }
    out
}

/// `name` as a short name, where it is one as it stands.
pub(crate) fn plain_short(name: &str) -> Option<[u8; 11]> {
    let (stem, ext) = name.split_once('.').unwrap_or((name, ""));
    let dotless = name.contains('.') == !ext.is_empty();
    let fits = (1..=8).contains(&stem.len()) && ext.len() <= 3;
    let good = stem.bytes().chain(ext.bytes()).all(short_byte);
    (dotless && fits && good).then(|| placed(stem.as_bytes(), ext.as_bytes()))
}

/// A short name for `name` that is `free`: its first characters, `~` and a number (§7.2).
pub(crate) fn short_for(name: &str, free: impl Fn(&[u8; 11]) -> bool) -> Option<[u8; 11]> {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, e),
        _ => (name, ""),
    };
    let kept = |t: &str| -> Vec<u8> {
        t.chars()
            .filter(|c| !matches!(c, ' ' | '.'))
            .map(|c| match u8::try_from(c.to_ascii_uppercase()) {
                Ok(b) if short_byte(b) => b,
                _ => b'_',
            })
            .collect()
    };
    let (stem, ext) = (kept(stem), kept(ext));
    (1u32..1_000_000).find_map(|n| {
        let tail = alloc::format!("~{n}");
        let room = 8usize.saturating_sub(tail.len());
        let mut s: Vec<u8> = stem.iter().copied().take(room).collect();
        s.extend_from_slice(tail.as_bytes());
        let short = placed(&s, &ext);
        free(&short).then_some(short)
    })
}

/// A label's 11 characters: the printable ASCII ones of `text`, spaces after them; `None` with none.
fn label(text: &str) -> Option<[u8; 11]> {
    let mut out = [b' '; 11];
    for (to, b) in out.iter_mut().zip(text.bytes().filter(|b| matches!(b, b' '..=b'~'))) {
        *to = b;
    }
    (out != [b' '; 11]).then_some(out)
}

/// Writes `bytes` into `to` from `at` on, as far as they fit.
pub(crate) fn set(to: &mut [u8], at: usize, bytes: &[u8]) {
    for (t, b) in to.iter_mut().skip(at).zip(bytes) {
        *t = *b;
    }
}

/// The boot sector (§3.1 and §3.2).
fn boot(f: &Format<'_>, l: Layout, label: Option<&[u8; 11]>) -> [u8; SECTOR] {
    let mut s = [0; SECTOR];
    let word = |n: u32| u16::try_from(n).unwrap_or(0).to_le_bytes();
    set(&mut s, 0, &[0xEB, 0x3C, 0x90]);
    set(&mut s, 3, b"MSDOS5.0");
    set(&mut s, 11, &(SECTOR as u16).to_le_bytes());
    set(&mut s, 13, &[u8::try_from(l.per_cluster).unwrap_or(0)]);
    set(&mut s, 14, &word(RESERVED));
    set(&mut s, 16, &[TABLES as u8]);
    set(&mut s, 17, &word(ROOT_ENTRIES));
    // a count that fits 16 bits is there alone
    if let Ok(n) = u16::try_from(f.sectors) {
        set(&mut s, 19, &n.to_le_bytes());
    } else {
        set(&mut s, 32, &f.sectors.to_le_bytes());
    }
    set(&mut s, 21, &[0xF8]);
    set(&mut s, 22, &word(l.per_table));
    set(&mut s, 24, &32u16.to_le_bytes());
    set(&mut s, 26, &16u16.to_le_bytes());
    set(&mut s, 28, &f.before.to_le_bytes());
    set(&mut s, 36, &[0x80, 0, 0x29]);
    set(&mut s, 39, &f.serial.to_le_bytes());
    set(&mut s, 43, label.unwrap_or(b"NO NAME    "));
    set(&mut s, 54, b"FAT16   ");
    set(&mut s, 510, &[0x55, 0xAA]);
    s
}

/// The two tables: every chain a run, its last cluster the end.
fn tables(l: Layout, nodes: &[Node<'_>], put: &mut dyn FnMut(u32, &[u8; SECTOR])) {
    let mut table: Vec<u16> = Vec::from([0xFFF8, 0xFFFF]);
    for n in nodes.iter().skip(1) {
        let count = l.taken(n.bytes());
        for k in 1..=count {
            let next = if k == count {
                u32::from(u16::MAX)
            } else {
                n.cluster.saturating_add(k)
            };
            table.push(u16::try_from(next).unwrap_or(u16::MAX));
        }
    }
    let bytes: Vec<u8> = table.iter().flat_map(|n| n.to_le_bytes()).collect();
    for t in 0..TABLES {
        lay(RESERVED.saturating_add(t.saturating_mul(l.per_table)), &bytes, put);
    }
}

/// The long name's units in one entry.
pub(crate) const UNITS: usize = 13;

/// A short entry: `name`, `attrs`, made and written at `time`, its first cluster and its bytes (§6.1).
pub(crate) fn entry(name: &[u8; 11], attrs: u8, time: Dos, cluster: u32, size: usize) -> [u8; ENTRY] {
    let mut e = [0u8; ENTRY];
    let (date, clock) = time.words();
    set(&mut e, 0, name);
    set(&mut e, 11, &[attrs]);
    set(&mut e, 14, &clock.to_le_bytes());
    set(&mut e, 16, &date.to_le_bytes());
    set(&mut e, 18, &date.to_le_bytes());
    set(&mut e, 22, &clock.to_le_bytes());
    set(&mut e, 24, &date.to_le_bytes());
    set(&mut e, 26, &u16::try_from(cluster).unwrap_or(0).to_le_bytes());
    set(&mut e, 28, &u32::try_from(size).unwrap_or(0).to_le_bytes());
    e
}

/// The entries of folder `at`, whose folders and files are `inside`.
fn folder(nodes: &[Node<'_>], at: usize, inside: &[usize]) -> Vec<u8> {
    let mut out = Vec::new();
    let first = |i: usize| nodes.get(i).map_or(0, |n| n.cluster);
    if let Some(n) = nodes.get(at).filter(|_| at != 0) {
        out.extend_from_slice(&entry(b".          ", attr::FOLDER, n.time, n.cluster, 0));
        // the top has no cluster: a link to it names 0
        out.extend_from_slice(&entry(b"..         ", attr::FOLDER, n.time, first(n.up), 0));
    }
    for n in inside.iter().filter_map(|i| nodes.get(*i)) {
        if n.entries > 1 {
            long_name(n, &mut out);
        }
        let attrs = if n.data.is_some() { attr::ARCHIVE } else { attr::FOLDER };
        let size = n.data.map_or(0, <[u8]>::len);
        out.extend_from_slice(&entry(&n.short, attrs, n.time, n.cluster, size));
    }
    out
}

/// The entries of a long name (§7), its last part first.
fn long_name(n: &Node<'_>, out: &mut Vec<u8>) {
    long_entries(n.name, &n.short, out);
}

/// The entries of the long name `name` beside the short name `short` (§7), its last part first.
pub(crate) fn long_entries(name: &str, short: &[u8; 11], out: &mut Vec<u8>) {
    let units: Vec<u16> = name.encode_utf16().collect();
    let sum = checksum(short);
    let parts = units.chunks(UNITS).count();
    for (k, part) in units.chunks(UNITS).enumerate().rev() {
        let order = u8::try_from(k.saturating_add(1)).unwrap_or(0);
        let last = if k.saturating_add(1) == parts { 0x40 } else { 0 };
        let mut e = [0u8; ENTRY];
        set(&mut e, 0, &[order | last]);
        set(&mut e, 11, &[attr::LONG_NAME, 0, sum]);
        // the name, its end and what fills the rest
        let mut filled = part.iter().copied().chain([0]).chain(core::iter::repeat(0xFFFF));
        for at in [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30] {
            set(&mut e, at, &filled.next().unwrap_or(0xFFFF).to_le_bytes());
        }
        out.extend_from_slice(&e);
    }
}

/// Puts `bytes` from sector `at` on, the last filled up with zeros; an empty sector is left out.
fn lay(at: u32, bytes: &[u8], put: &mut dyn FnMut(u32, &[u8; SECTOR])) {
    for (n, piece) in (at..).zip(bytes.chunks(SECTOR)) {
        if piece.iter().any(|b| *b != 0) {
            let mut s = [0; SECTOR];
            set(&mut s, 0, piece);
            put(n, &s);
        }
    }
}
