// SPDX-License-Identifier: MPL-2.0

//! What a volume's sector store still holds of files that are no more (feature `analysis`).
//!
//! The phone marks a deleted file's directory entry and takes its first cluster out of it, frees its chain in the table and
//! gives up its sectors \[C:run: a picture deleted on a 6230 and on a 3220\]. The store writes each sector's new copy elsewhere
//! and leaves the old one until it cleans up, so a deleted file is:
//!
//! - an older copy of its directory entry, which names its first cluster;
//! - its chain, from older copies of the table's sectors;
//! - the copies its sectors were given up with.
//!
//! A cluster the volume uses again ends the file there: what its sectors held before is another's as likely as this one's. Once
//! the store has cleaned up, the marked entry alone is left, and says the file's name, size and time.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_fmt_cnt::SECTOR;
use ngfxe_fmt_fat::{File, Volume};

use crate::entry::DIRECTORY_ENTRY;
use crate::volume::InSectors;
use crate::{MAX_ENTRIES, Piece};

/// A file that is no more.
#[derive(Clone, Debug)]
pub(crate) struct Gone {
    /// The image offset of the entry that tells of it.
    pub at: usize,
    /// Its entry, its runs those there are bytes of.
    pub file: File,
    /// A live file of its folder has its name: this is an older copy of it.
    pub replaced: bool,
    /// Its bytes, as far as they are there without a gap.
    pub bytes: Vec<u8>,
    /// Where they are in the image.
    pub pieces: Vec<Piece>,
}

/// The older copies of a volume's sectors: each one's places in the store's area, the newest first.
type Older = BTreeMap<u32, Vec<Range<usize>>>;

/// The sector that byte `at` of a volume is in.
fn sector_of(at: usize) -> Option<u32> {
    at.checked_div(SECTOR).and_then(|s| u32::try_from(s).ok())
}

/// The volume `now` with what was given up put back: its free chains, and each sector that is not live as its newest older copy
/// has it.
fn put_back(v: &InSectors<'_>, now: &Volume<'_>, older: &Older) -> Vec<u8> {
    let copies = |sector: u32| older.get(&sector).map(Vec::as_slice).unwrap_or_default();
    let first = sector_of(now.table().start).unwrap_or(0);
    let table = now.table_with(|n| {
        let sector = u32::try_from(n).map_or(u32::MAX, |n| first.saturating_add(n));
        copies(sector).iter().filter_map(|r| v.in_area(r)).collect()
    });
    let last = older.keys().next_back().map_or(0, |s| s.saturating_add(1));
    let len = usize::try_from(last).map_or(0, |n| n.saturating_mul(SECTOR));
    let mut bytes = v.bytes().to_vec();
    bytes.resize(bytes.len().max(len.min(MOST)), 0xFF);
    for (sector, places) in older {
        let at = usize::try_from(*sector).map_or(usize::MAX, |n| n.saturating_mul(SECTOR));
        if !v.is_live(*sector)
            && let Some(from) = places.first().and_then(|r| v.in_area(r))
            && let Some(to) = bytes.get_mut(at..at.saturating_add(SECTOR))
        {
            to.copy_from_slice(from);
        }
    }
    if let Some(to) = bytes.get_mut(now.table()) {
        to.copy_from_slice(&table);
    }
    bytes
}

/// The most bytes a volume is made of: past what any of these phones has.
const MOST: usize = 64 << 20;

/// The files that are no more in `v`, as far as its store still holds them, by the place of what tells of them.
pub(crate) fn gone(v: &InSectors<'_>) -> Vec<Gone> {
    let older = v.older();
    let Ok(now) = Volume::open(v.bytes()) else {
        return Vec::new();
    };
    let bytes = put_back(v, &now, &older);
    let Ok(before) = Volume::open(&bytes) else {
        return Vec::new();
    };
    // where each live file starts: an entry that names the same place is that file's, renamed, moved or grown since
    let starts: BTreeSet<usize> = v
        .files()
        .filter(|f| !f.is_folder())
        .filter_map(|f| f.runs.first().map(|r| r.start))
        .collect();
    let names: BTreeSet<(&[String], &str)> = v.files().map(|f| (f.folder.as_slice(), f.name.as_str())).collect();
    let mut folders: Vec<(Vec<String>, Vec<Range<usize>>)> = Vec::from([(Vec::new(), Vec::from([now.top()]))]);
    folders.extend(v.files().filter(|f| f.is_folder()).map(|f| {
        let mut path = f.folder.clone();
        path.push(f.name.clone());
        (path, f.runs.clone())
    }));
    let mut out: Vec<Gone> = Vec::new();
    // each file once, by its folder and where it starts: of an entry written again as its file grew, the newest
    let mut seen: BTreeMap<(Vec<String>, usize), usize> = BTreeMap::new();
    for (path, runs) in &folders {
        let sectors = runs
            .iter()
            .flat_map(|r| r.clone().step_by(SECTOR))
            .filter_map(sector_of);
        for sector in sectors {
            for place in older.get(&sector).into_iter().flatten() {
                let Some(entries) = v.in_area(place) else { continue };
                let from = usize::try_from(sector).map_or(usize::MAX, |n| n.saturating_mul(SECTOR));
                for f in before.listed(path, entries, from) {
                    let Some(start) = f.runs.first().map(|r| r.start) else {
                        continue;
                    };
                    if starts.contains(&start) {
                        continue;
                    }
                    let one = (path.clone(), start);
                    let replaced = names.contains(&(path.as_slice(), f.name.as_str()));
                    if let Some(there) = seen.get(&one).and_then(|i| out.get_mut(*i)) {
                        // a delete marks the long name's entries first, and a copy from then has the short one alone
                        if there.file.name.contains('~') && !f.name.contains('~') {
                            there.file.name = f.name;
                            there.replaced = replaced;
                        }
                        continue;
                    }
                    if out.len() >= MAX_ENTRIES {
                        return out;
                    }
                    seen.insert(one, out.len());
                    let at = f.at.saturating_sub(from).min(SECTOR.saturating_sub(DIRECTORY_ENTRY));
                    let (bytes, pieces) = held(v, &now, &before, &older, &f);
                    out.push(Gone {
                        at: v.in_image(place.start.saturating_add(at)),
                        replaced,
                        bytes,
                        pieces,
                        file: f,
                    });
                }
            }
        }
    }
    // those the marked entries alone tell of
    let known: BTreeSet<(Vec<String>, String, u32)> = out
        .iter()
        .map(|g| (g.file.folder.clone(), g.file.name.clone(), g.file.size))
        .collect();
    for (path, runs) in &folders {
        for r in runs {
            let entries = v.bytes().get(r.clone()).unwrap_or_default();
            for f in now.deleted(path, entries, r.start) {
                let one = (path.clone(), f.name.clone(), f.size);
                let place = v.place_of(f.at).filter(|_| !known.contains(&one));
                let Some(at) = place.filter(|_| out.len() < MAX_ENTRIES) else {
                    continue;
                };
                out.push(Gone {
                    at,
                    replaced: names.contains(&(path.as_slice(), f.name.as_str())),
                    bytes: Vec::new(),
                    pieces: Vec::new(),
                    file: f,
                });
            }
        }
    }
    out.sort_by_key(|g| g.at);
    out
}

/// The bytes of `f` that are there, up to the first that is not or is another's by now, and where they are in the image.
fn held(v: &InSectors<'_>, now: &Volume<'_>, before: &Volume<'_>, older: &Older, f: &File) -> (Vec<u8>, Vec<Piece>) {
    let whole = before.read(f);
    let mut pieces = Vec::new();
    let mut at = 0usize;
    for run in &f.runs {
        let mut from = run.start;
        while from < run.end {
            let to = (from | (SECTOR - 1)).saturating_add(1).min(run.end);
            let len = to.saturating_sub(from);
            let place = sector_of(from)
                .filter(|s| !v.is_live(*s))
                .and_then(|s| older.get(&s)?.first());
            let Some(place) = place.filter(|_| !now.in_use(from)) else {
                return (whole.get(..at).unwrap_or_default().to_vec(), pieces);
            };
            let start = v.in_image(place.start.saturating_add(from & (SECTOR - 1)));
            pieces.push(Piece {
                range: start..start.saturating_add(len),
                at: at as u64,
            });
            at = at.saturating_add(len);
            from = to;
        }
    }
    (whole, pieces)
}
