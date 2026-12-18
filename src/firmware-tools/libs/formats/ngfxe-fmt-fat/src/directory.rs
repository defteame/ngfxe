// SPDX-License-Identifier: MPL-2.0

//! Folders: their 32-byte entries (the specification's §6), and the long names kept in entries before the short one's
//! (§7).

use alloc::borrow::ToOwned;
use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::{le_u16, le_u32};

use crate::{Limits, PATH, Volume, attr};

/// An entry's bytes.
pub(crate) const ENTRY: usize = 32;
/// The first byte of an entry no longer used, and of the first one never used.
pub(crate) const DELETED: u8 = 0xE5;
const LAST: u8 = 0x00;
/// The most entries of one long name: 255 characters, 13 to an entry.
pub(crate) const PARTS: u8 = 20;

/// A date and a time as a FAT entry holds them: the phone's own clock's, to two seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dos {
    /// The year, 1980 to 2107.
    pub year: u16,
    /// The month, day, hour, minute and second as stored, in or out of a calendar's bounds.
    pub mdhms: [u8; 5],
}

impl Dos {
    /// The date and time of their two words; `None` for a date of 0, which stands for none.
    fn new(date: u16, time: u16) -> Option<Dos> {
        // each field is masked to at most six bits
        let field = |v: u16, mask: u16| u8::try_from(v & mask).unwrap_or(0);
        (date != 0).then(|| Dos {
            year: (date >> 9).saturating_add(1980),
            mdhms: [
                field(date >> 5, 15),
                field(date, 31),
                field(time >> 11, 31),
                field(time >> 5, 63),
                field(time, 31).saturating_mul(2),
            ],
        })
    }

    /// Its two words, the date's and the time's; a field past its width is the most it holds.
    pub(crate) fn words(self) -> (u16, u16) {
        let [month, day, hour, minute, second] = self.mdhms.map(u16::from);
        let field = |v: u16, most: u16, shift: u32| v.min(most).checked_shl(shift).unwrap_or(0);
        let year = self.year.clamp(1980, 2107).saturating_sub(1980);
        (
            field(year, 127, 9) | field(month, 15, 5) | field(day, 31, 0),
            field(hour, 31, 11) | field(minute, 63, 5) | field(second / 2, 31, 0),
        )
    }
}

/// The checksum of a short name (§7.2), which its long name's parts carry: turned right by a bit, the next byte added.
pub(crate) fn checksum(short: &[u8]) -> u8 {
    short.iter().fold(0u8, |s, b| s.rotate_right(1).wrapping_add(*b))
}

/// A live file or folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// The names of the folders it is in, from the volume's top.
    pub folder: Vec<String>,
    /// Its name: the long one where it has one.
    pub name: String,
    /// Its attributes ([`attr`]), with those the specification leaves free.
    pub attrs: u8,
    /// When it was last written.
    pub time: Option<Dos>,
    /// The size its entry records; 0 for a folder.
    pub size: u32,
    /// Where its entry is in the volume.
    pub at: usize,
    /// Where its bytes are in the volume, in order, the last run ending at its size; a folder's are its clusters, and none
    /// for one that was not read (named before, or past the limits).
    pub runs: Vec<Range<usize>>,
    /// Whether its clusters end before its size does.
    pub short: bool,
}

impl File {
    /// Whether it is a folder.
    #[must_use]
    pub const fn is_folder(&self) -> bool {
        self.attrs & attr::FOLDER != 0
    }
}

/// The characters of a part of a long name, its entry's.
fn part_units(e: &[u8]) -> Vec<u16> {
    [1..11, 14..26, 28..32]
        .into_iter()
        .filter_map(|r| e.get(r))
        .flat_map(|b| b.as_chunks::<2>().0)
        .map(|c| u16::from_le_bytes(*c))
        .collect()
}

/// The name that `units` are, up to the first 0; `None` for an empty one.
fn long_name(units: impl IntoIterator<Item = u16>) -> Option<String> {
    let name: String = char::decode_utf16(units.into_iter().take_while(|u| *u != 0))
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    (!name.is_empty()).then_some(name)
}

/// The parts of a long name met so far: they come from the last to the first.
#[derive(Default)]
struct Long {
    /// The characters from the part met last on.
    units: Vec<u16>,
    /// The number of the part met last; 1 is the name's start.
    part: u8,
    /// The checksum every part carries.
    sum: u8,
}

impl Long {
    /// Takes the entry `e` of a part; one out of order gives the name up.
    fn take(&mut self, e: &[u8]) {
        let (Some(&order), Some(&sum)) = (e.first(), e.get(13)) else {
            return;
        };
        let part = order & 0x3F;
        // the last part comes first, and says so
        let starts = order & 0x40 != 0 && (1..=PARTS).contains(&part);
        let follows = part != 0 && part.checked_add(1) == Some(self.part) && sum == self.sum;
        if !starts && !follows {
            *self = Long::default();
            return;
        }
        let mut units = part_units(e);
        if follows && !starts {
            units.append(&mut self.units);
        }
        *self = Long { units, part, sum };
    }

    /// The name, when every part came and they are the ones of the short name `short`; nothing is left of it.
    fn name_of(&mut self, short: &[u8]) -> Option<String> {
        let long = core::mem::take(self);
        if long.part != 1 || long.sum != checksum(short) {
            return None;
        }
        long_name(long.units)
    }
}

/// A short name (§6.1): eight characters and an extension of three, each padded with spaces.
pub(crate) fn short_name(raw: &[u8]) -> String {
    let text = |r: Range<usize>| -> String { raw.get(r).unwrap_or_default().iter().map(|b| char::from(*b)).collect() };
    let mut out = text(0..8).trim_end_matches(' ').to_owned();
    let ext = text(8..11);
    let ext = ext.trim_end_matches(' ');
    if !ext.is_empty() {
        out.push('.');
        out.push_str(ext);
    }
    out
}

/// A file's or a folder's entry, its name whole.
pub(crate) struct Named {
    /// Where it is in the volume.
    pub(crate) at: usize,
    pub(crate) name: String,
    /// Its short name, as its entry holds it.
    pub(crate) short: [u8; 11],
    pub(crate) attrs: u8,
    pub(crate) cluster: u16,
    pub(crate) size: u32,
    time: Option<Dos>,
}

impl Named {
    pub(crate) fn is_folder(&self) -> bool {
        self.attrs & attr::FOLDER != 0
    }

    /// The file or folder it is, in `folder`, its bytes at `runs`.
    fn file(self, folder: &[String], runs: Vec<Range<usize>>, short: bool) -> File {
        let size = if self.is_folder() { 0 } else { self.size };
        File {
            folder: folder.to_vec(),
            name: self.name,
            attrs: self.attrs,
            time: self.time,
            size,
            at: self.at,
            runs,
            short,
        }
    }
}

/// The live ones of `entries`, each with its place in the volume, up to `most`: up to the first entry never used.
pub(crate) fn named<'e>(entries: impl Iterator<Item = (usize, &'e [u8])>, most: usize) -> Vec<Named> {
    let mut out = Vec::new();
    let mut long = Long::default();
    for (at, e) in entries {
        let (Some(&first), Some(&attrs), Some(short)) = (e.first(), e.get(11), e.get(..11)) else {
            break;
        };
        if first == LAST || out.len() >= most {
            break;
        }
        if first == DELETED {
            long = Long::default();
            continue;
        }
        if attrs & 0x3F == attr::LONG_NAME {
            long.take(e);
            continue;
        }
        let name = long.name_of(short).unwrap_or_else(|| short_name(short));
        // the label, and a folder's links to itself and to the one above
        if attrs & attr::VOLUME != 0 || first == b'.' {
            continue;
        }
        out.push(Named {
            at,
            name,
            short: short.try_into().unwrap_or([b' '; 11]),
            attrs,
            cluster: le_u16(e, 26).unwrap_or(0),
            size: le_u32(e, 28).unwrap_or(0),
            time: Dos::new(le_u16(e, 24).unwrap_or(0), le_u16(e, 22).unwrap_or(0)),
        });
    }
    out
}

/// The deleted files in `bytes`, a part of the folder `folder`'s own at `at` of the volume, as [`Volume::deleted`] gives them.
pub(crate) fn deleted(folder: &[String], bytes: &[u8], at: usize) -> Vec<File> {
    let mut out = Vec::new();
    // the parts of a long name, all marked: their numbers are gone with their first bytes, and the last came first
    let mut parts: Vec<(u8, Vec<u16>)> = Vec::new();
    for (at, e) in (at..).step_by(ENTRY).zip(bytes.chunks_exact(ENTRY)) {
        let (Some(&first), Some(&attrs), Some(&sum)) = (e.first(), e.get(11), e.get(13)) else {
            break;
        };
        if first == LAST {
            break;
        }
        if first != DELETED {
            parts.clear();
            continue;
        }
        if attrs & 0x3F == attr::LONG_NAME {
            if parts.first().is_some_and(|(s, _)| *s != sum) || parts.len() >= usize::from(PARTS) {
                parts.clear();
            }
            parts.push((sum, part_units(e)));
            continue;
        }
        let long = long_name(parts.drain(..).rev().flat_map(|(_, units)| units));
        let file = attrs & (attr::VOLUME | attr::FOLDER) == 0;
        let size = le_u32(e, 28).unwrap_or(0);
        if !file || size == 0 {
            continue;
        }
        let short = || {
            // its first character is the mark's
            let rest = short_name(e.get(..11).unwrap_or_default());
            let mut name = String::from("_");
            name.extend(rest.chars().skip(1));
            name
        };
        let entry = Named {
            at,
            name: long.unwrap_or_else(short),
            short: e.get(..11).and_then(|s| s.try_into().ok()).unwrap_or([b' '; 11]),
            attrs,
            cluster: 0,
            size,
            time: Dos::new(le_u16(e, 24).unwrap_or(0), le_u16(e, 22).unwrap_or(0)),
        };
        out.push(entry.file(folder, Vec::new(), true));
    }
    out
}

/// The files in `bytes`, a part of the folder `folder`'s own at `at` of the volume, as [`Volume::listed`] gives them.
pub(crate) fn listed(v: &Volume<'_>, folder: &[String], bytes: &[u8], at: usize) -> Vec<File> {
    let mut left = v.clusters();
    named((at..).step_by(ENTRY).zip(bytes.chunks_exact(ENTRY)), usize::MAX)
        .into_iter()
        .filter(|e| !e.is_folder())
        .map(|e| {
            let size = usize::try_from(e.size).unwrap_or(usize::MAX);
            let (runs, short) = v.runs(e.cluster, Some(size), &mut left);
            e.file(folder, runs, short)
        })
        .collect()
}

/// A folder to read: where it is in the list, and its first cluster. None is the volume's top.
type Pending = Option<(usize, u16)>;

/// The volume's live folders and files, a folder before what is in it.
pub(crate) fn walk(v: &Volume<'_>, limits: &Limits) -> Vec<File> {
    let mut out: Vec<File> = Vec::new();
    // the folders named, by their first clusters: one linked twice, or inside itself, is read once
    let mut seen: BTreeSet<u16> = BTreeSet::new();
    // every cluster is one file's or one folder's
    let mut left = v.clusters();
    let mut folders: Vec<Pending> = Vec::from([None]);
    while let Some(folder) = folders.pop() {
        let mut path: Vec<String> = Vec::new();
        let mut runs = Vec::from([v.top()]);
        if let Some((at, cluster)) = folder
            && let Some(f) = out.get_mut(at)
        {
            (f.runs, f.short) = v.runs(cluster, None, &mut left);
            runs.clone_from(&f.runs);
            path.clone_from(&f.folder);
            path.push(f.name.clone());
        }
        let deep = path.len() >= limits.depth;
        let long_path: usize = path.iter().map(String::len).sum();
        let entries = runs
            .iter()
            .flat_map(|r| (r.start..).step_by(ENTRY).zip(v.slice(r).chunks_exact(ENTRY)));
        for e in named(entries, limits.entries.saturating_sub(out.len())) {
            let (runs, short) = if e.is_folder() {
                let reads = !deep && long_path.saturating_add(e.name.len()) <= PATH && seen.insert(e.cluster);
                if reads {
                    folders.push(Some((out.len(), e.cluster)));
                }
                (Vec::new(), false)
            } else {
                let size = usize::try_from(e.size).unwrap_or(usize::MAX);
                v.runs(e.cluster, Some(size), &mut left)
            };
            out.push(e.file(&path, runs, short));
        }
    }
    out
}
