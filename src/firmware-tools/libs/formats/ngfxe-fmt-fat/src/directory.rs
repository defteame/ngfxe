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
const DELETED: u8 = 0xE5;
const LAST: u8 = 0x00;
/// The most entries of one long name: 255 characters, 13 to an entry.
const PARTS: u8 = 20;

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
        let mut units: Vec<u16> = [1..11, 14..26, 28..32]
            .into_iter()
            .filter_map(|r| e.get(r))
            .flat_map(|b| b.as_chunks::<2>().0)
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        if follows && !starts {
            units.append(&mut self.units);
        }
        *self = Long { units, part, sum };
    }

    /// The name, when every part came and they are the ones of the short name `short`; nothing is left of it.
    fn name_of(&mut self, short: &[u8]) -> Option<String> {
        let long = core::mem::take(self);
        // the checksum of a short name (§7.2): turned right by a bit, the next byte added
        let sum = short.iter().fold(0u8, |s, b| s.rotate_right(1).wrapping_add(*b));
        if long.part != 1 || long.sum != sum {
            return None;
        }
        let name: String = char::decode_utf16(long.units.into_iter().take_while(|u| *u != 0))
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
        (!name.is_empty()).then_some(name)
    }
}

/// A short name (§6.1): eight characters and an extension of three, each padded with spaces.
fn short_name(raw: &[u8]) -> String {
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

/// A folder to read: where it is in the list, and its first cluster. None is the volume's top.
type Pending = Option<(usize, u16)>;

/// The volume's live folders and files, a folder before what is in it.
pub(crate) fn walk(v: &Volume<'_>, limits: &Limits) -> Vec<File> {
    let mut out: Vec<File> = Vec::new();
    // the folders named, by their first clusters: one linked twice, or inside itself, is read once
    let mut named: BTreeSet<u16> = BTreeSet::new();
    // every cluster is one file's or one folder's
    let mut left = v.clusters();
    let mut folders: Vec<Pending> = Vec::from([None]);
    while let Some(folder) = folders.pop() {
        let mut path: Vec<String> = Vec::new();
        let top = v.root..v.data;
        let mut runs = Vec::from([top]);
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
        let mut long = Long::default();
        let entries = runs
            .iter()
            .flat_map(|r| (r.start..).step_by(ENTRY).zip(v.slice(r).chunks_exact(ENTRY)));
        for (at, e) in entries {
            let (Some(&first), Some(&attrs), Some(short)) = (e.first(), e.get(11), e.get(..11)) else {
                break;
            };
            if first == LAST || out.len() >= limits.entries {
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
            let cluster = le_u16(e, 26).unwrap_or(0);
            let size = le_u32(e, 28).unwrap_or(0);
            let is_folder = attrs & attr::FOLDER != 0;
            let (runs, short) = if is_folder {
                let reads = !deep && long_path.saturating_add(name.len()) <= PATH && named.insert(cluster);
                if reads {
                    folders.push(Some((out.len(), cluster)));
                }
                (Vec::new(), false)
            } else {
                v.runs(cluster, Some(usize::try_from(size).unwrap_or(usize::MAX)), &mut left)
            };
            out.push(File {
                folder: path.clone(),
                name,
                attrs,
                time: Dos::new(le_u16(e, 24).unwrap_or(0), le_u16(e, 22).unwrap_or(0)),
                size: if is_folder { 0 } else { size },
                at,
                runs,
                short,
            });
        }
    }
    out
}
