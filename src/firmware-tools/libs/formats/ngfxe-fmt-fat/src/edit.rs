// SPDX-License-Identifier: MPL-2.0

//! A volume changed in place, as a card reader changes a card: a file added into a folder, the folders on its way made,
//! a folder made with nothing in it, a file deleted, and a folder with all there is in it.
//!
//! [`Volume::add`], [`Volume::add_folder`], [`Volume::delete`] and [`Volume::delete_folder`] read the volume and give
//! the [`Write`]s that make the change; the caller makes them. [`Volume::need`] counts what files would take before
//! their bytes are read, as adding them would take it. The volume's bytes may end before the volume does, as a card's
//! image ends with its last piece written: what is past them is empty. A new file's clusters are the first run of free
//! ones that holds it, else the first free ones; its entries the first run of free ones in its folder, a folder other
//! than the top grown by a cluster where it has none (§6). A name that is no plain short name, or whose short name
//! another entry has, gets a long one beside a made-up short one (§7), as [`make()`](crate::make) gives it. Every table
//! gets the same chains. A deleted file's entries are marked (§6.1) and its chain is freed in every table; its bytes
//! stay where they were, as a card reader leaves them. A deleted folder's files and folders go the same way, each
//! marked in its own.

use alloc::borrow::ToOwned;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use crate::directory::{self, DELETED, Dos, ENTRY, PARTS, checksum};
use crate::make::{self, entry, long_entries, plain_short, short_for};
use crate::{Volume, attr};

/// Bytes to write at a place of the volume.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Write {
    /// Where, from the volume's start.
    pub at: usize,
    /// What.
    pub bytes: Vec<u8>,
}

/// Why a volume was not changed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    /// A folder on the way is not there, or is damaged.
    #[error("there is no folder {0}")]
    NoFolder(String),
    /// A file or a folder of that name is there already, whatever its case.
    #[error("{0} is there already")]
    There(String),
    /// No file of that name is there.
    #[error("there is no file {0}")]
    NoFile(String),
    /// A folder has that name, where a file was named.
    #[error("{0} is a folder")]
    Folder(String),
    /// A name no entry holds.
    #[error("{0:?} can't be a name on the volume")]
    Name(String),
    /// The clusters it needs are not free.
    #[error("it needs {need} bytes and the volume has {free} free")]
    Full {
        /// The bytes of the clusters it takes.
        need: u64,
        /// The bytes of the free clusters.
        free: u64,
    },
    /// Every entry of the top folder is taken: it has a fixed number of them.
    #[error("the top folder has no room for another entry")]
    TopFull,
}

/// The end of a chain, as a table marks it; a FAT12 one keeps its low twelve bits.
const END: u16 = 0xFFFF;
/// The bytes of a piece of the changes.
const CHUNK: usize = 512;

/// The volume's bytes with the changes made so far over them, in pieces of [`CHUNK`] bytes.
struct Changes<'a> {
    base: &'a [u8],
    pieces: BTreeMap<usize, Vec<u8>>,
}

impl<'a> Changes<'a> {
    fn new(base: &'a [u8]) -> Changes<'a> {
        Changes {
            base,
            pieces: BTreeMap::new(),
        }
    }

    /// The byte at `at`: 0 past the bytes there are.
    fn byte(&self, at: usize) -> u8 {
        match self.pieces.get(&(at / CHUNK)) {
            Some(p) => p.get(at % CHUNK).copied().unwrap_or(0),
            None => self.base.get(at).copied().unwrap_or(0),
        }
    }

    /// The entry at `at`.
    fn entry(&self, at: usize) -> [u8; ENTRY] {
        let mut e = [0; ENTRY];
        for (k, b) in e.iter_mut().enumerate() {
            *b = self.byte(at.saturating_add(k));
        }
        e
    }

    /// The little-endian word at `at`.
    fn word(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.byte(at), self.byte(at.saturating_add(1))])
    }

    /// Writes `bytes` from `at` on.
    fn put(&mut self, at: usize, bytes: &[u8]) {
        let base = self.base;
        for (at, b) in (at..).zip(bytes) {
            let n = at / CHUNK;
            let piece = self.pieces.entry(n).or_insert_with(|| {
                let start = n.saturating_mul(CHUNK);
                (start..start.saturating_add(CHUNK))
                    .map(|i| base.get(i).copied().unwrap_or(0))
                    .collect()
            });
            if let Some(to) = piece.get_mut(at % CHUNK) {
                *to = *b;
            }
        }
    }

    /// The writes the changes are, with `more` beside them, those that meet joined.
    fn writes(self, more: Vec<Write>) -> Vec<Write> {
        let mut all: Vec<Write> = self
            .pieces
            .into_iter()
            .map(|(n, bytes)| Write {
                at: n.saturating_mul(CHUNK),
                bytes,
            })
            .chain(more)
            .collect();
        all.sort_by_key(|w| w.at);
        let mut out: Vec<Write> = Vec::new();
        for w in all {
            match out.last_mut() {
                Some(last) if last.at.saturating_add(last.bytes.len()) == w.at => last.bytes.extend(w.bytes),
                _ => out.push(w),
            }
        }
        out
    }
}

/// A folder: the top, or the one whose chain starts at a cluster.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Folder {
    Top,
    Chain(u16),
}

impl Volume<'_> {
    /// The writes that add a file of `data` named `name` into `folder` (its names from the top; a folder that is not there
    /// is made), written at `time`.
    ///
    /// # Errors
    /// [`EditError`]; nothing is to be written.
    pub fn add(&self, folder: &[String], name: &str, data: &[u8], time: Dos) -> Result<Vec<Write>, EditError> {
        make::named(name).map_err(|_| EditError::Name(name.to_owned()))?;
        if u32::try_from(data.len()).is_err() {
            return Err(EditError::Name(name.to_owned()));
        }
        let mut ch = Changes::new(self.bytes);
        let at = self.way(&mut ch, folder, time)?;
        if self.find(&ch, at, name).is_some() {
            return Err(EditError::There(name.to_owned()));
        }
        let clusters = self.take(&mut ch, data.len().div_ceil(self.cluster))?;
        let data_writes = clusters
            .iter()
            .zip(data.chunks(self.cluster))
            .map(|(c, piece)| {
                let mut bytes = piece.to_vec();
                bytes.resize(self.cluster, 0);
                Write {
                    at: self.place(*c).start,
                    bytes,
                }
            })
            .collect();
        let first = clusters.first().copied().unwrap_or(0);
        self.put_entries(&mut ch, at, name, attr::ARCHIVE, time, first, data.len())?;
        Ok(ch.writes(data_writes))
    }

    /// The writes that make a folder `name` in `folder` (its names from the top; one that is not there is made), with nothing
    /// in it, at `time`.
    ///
    /// # Errors
    /// [`EditError`]; nothing is to be written.
    pub fn add_folder(&self, folder: &[String], name: &str, time: Dos) -> Result<Vec<Write>, EditError> {
        make::named(name).map_err(|_| EditError::Name(name.to_owned()))?;
        let mut ch = Changes::new(self.bytes);
        let at = self.way(&mut ch, folder, time)?;
        if self.find(&ch, at, name).is_some() {
            return Err(EditError::There(name.to_owned()));
        }
        self.make_folder(&mut ch, at, name, time)?;
        Ok(ch.writes(Vec::new()))
    }

    /// The folder of `folder`'s names from the top, each that is not there made at `time`.
    fn way(&self, ch: &mut Changes<'_>, folder: &[String], time: Dos) -> Result<Folder, EditError> {
        let mut at = Folder::Top;
        for f in folder {
            at = match self.find(ch, at, f) {
                Some(e) if e.is_folder() => self.folder_of(&e).ok_or_else(|| EditError::NoFolder(f.clone()))?,
                Some(_) => return Err(EditError::There(f.clone())),
                None => {
                    make::named(f).map_err(|_| EditError::Name(f.clone()))?;
                    self.make_folder(ch, at, f, time)?
                }
            };
        }
        Ok(at)
    }

    /// The bytes of the clusters `files` take added in order as [`Volume::add`] adds them, each its folder from the top, its
    /// name and its bytes' length, counted before their bytes are read: their bytes in whole clusters, the folders made on
    /// their way, and their folders' entries where those grow (put as their adds put them, without the files' bytes).
    ///
    /// # Errors
    /// [`EditError::Full`] where they take more than is free, with what they take in all and what is free; else what
    /// [`Volume::add`] gives: a name, a folder that is a file, a file there already, the top folder's entries all taken.
    pub fn need(&self, files: &[(&[String], &str, u64)], time: Dos) -> Result<u64, EditError> {
        let named = |n: &str| make::named(n).map_err(|_| EditError::Name(n.to_owned()));
        let cluster = self.cluster as u64;
        let mut ch = Changes::new(self.bytes);
        let free = self.free_bytes(&ch);
        // their bytes, in whole clusters
        let data = files.iter().fold(0u64, |n, (_, _, len)| {
            n.saturating_add(len.div_ceil(cluster).saturating_mul(cluster))
        });
        // where the folders and entries alone are more than is free: what was counted till then, with their bytes
        let full = |e: EditError| match e {
            EditError::Full { need, free: left } => EditError::Full {
                need: free.saturating_sub(left).saturating_add(need).saturating_add(data),
                free,
            },
            e => e,
        };
        for (folder, name, len) in files {
            named(name)?;
            // a file larger than a volume's file can be is refused as the add refuses it
            let size = usize::try_from(*len).ok().filter(|_| u32::try_from(*len).is_ok());
            let Some(size) = size else {
                return Err(EditError::Name((*name).to_owned()));
            };
            let at = self.way(&mut ch, folder, time).map_err(full)?;
            if self.find(&ch, at, name).is_some() {
                return Err(EditError::There((*name).to_owned()));
            }
            self.put_entries(&mut ch, at, name, attr::ARCHIVE, time, 0, size)
                .map_err(full)?;
        }
        let need = free.saturating_sub(self.free_bytes(&ch)).saturating_add(data);
        if need > free {
            return Err(EditError::Full { need, free });
        }
        Ok(need)
    }

    /// The bytes of the free clusters, with the changes made.
    fn free_bytes(&self, ch: &Changes<'_>) -> u64 {
        let free = (2..self.end).filter(|c| self.get(ch, *c) == 0).count();
        (free as u64).saturating_mul(self.cluster as u64)
    }

    /// The writes that delete the file `name` of `folder` (its names from the top).
    ///
    /// # Errors
    /// [`EditError`]; nothing is to be written.
    pub fn delete(&self, folder: &[String], name: &str) -> Result<Vec<Write>, EditError> {
        let mut ch = Changes::new(self.bytes);
        let at = self.there(&ch, folder)?;
        let file = self
            .find(&ch, at, name)
            .ok_or_else(|| EditError::NoFile(name.to_owned()))?;
        if file.is_folder() {
            return Err(EditError::Folder(name.to_owned()));
        }
        self.drop_entry(&mut ch, at, &file);
        Ok(ch.writes(Vec::new()))
    }

    /// The writes that delete the folder `folder` (its names from the top) and all there is in it, at any depth.
    ///
    /// # Errors
    /// [`EditError::NoFolder`]: it is not there, or `folder` names the top; nothing is to be written.
    pub fn delete_folder(&self, folder: &[String]) -> Result<Vec<Write>, EditError> {
        let mut ch = Changes::new(self.bytes);
        let (name, up) = folder.split_last().ok_or_else(|| EditError::NoFolder(String::new()))?;
        // the folders met, those over it among them: a damaged volume's folder may lead back to one, which then stays
        let mut met = BTreeSet::new();
        let mut at = Folder::Top;
        for n in 1..=up.len() {
            at = self.there(&ch, up.get(..n).unwrap_or_default())?;
            met.extend(match at {
                Folder::Chain(c) => Some(c),
                Folder::Top => None,
            });
        }
        let gone = self
            .find(&ch, at, name)
            .filter(directory::Named::is_folder)
            .ok_or_else(|| EditError::NoFolder(name.clone()))?;
        // all there is in it, each with the folder it is in
        let mut found = Vec::from([(at, gone)]);
        let mut next = 0usize;
        while let Some((_, e)) = found.get_mut(next) {
            next = next.saturating_add(1);
            if !e.is_folder() {
                continue;
            }
            match self.folder_of(e) {
                Some(f @ Folder::Chain(c)) if met.insert(c) => {
                    let inside = self.entries(&ch, f);
                    found.extend(inside.into_iter().map(|e| (f, e)));
                }
                // its chain is another's
                _ => e.cluster = 0,
            }
        }
        // the deepest first: a folder's entries are found by its chain
        for (up, e) in found.iter().rev() {
            self.drop_entry(&mut ch, *up, e);
        }
        Ok(ch.writes(Vec::new()))
    }

    /// The folder of `folder`'s names from the top, where it is there.
    fn there(&self, ch: &Changes<'_>, folder: &[String]) -> Result<Folder, EditError> {
        let mut at = Folder::Top;
        for f in folder {
            let e = self.find(ch, at, f).filter(directory::Named::is_folder);
            at = e
                .and_then(|e| self.folder_of(&e))
                .ok_or_else(|| EditError::NoFolder(f.clone()))?;
        }
        Ok(at)
    }

    /// Marks the entries of `file`, which is in folder `at`, and frees its chain.
    fn drop_entry(&self, ch: &mut Changes<'_>, at: Folder, file: &directory::Named) {
        // its own entry, and its long name's before it
        let slots = self.slots(ch, at);
        let own = slots.iter().position(|s| *s == file.at).unwrap_or(0);
        ch.put(file.at, &[DELETED]);
        let sum = checksum(&file.short);
        for s in slots.iter().take(own).rev().take(usize::from(PARTS)) {
            let e = ch.entry(*s);
            let long = e.get(11).is_some_and(|a| a & 0x3F == attr::LONG_NAME);
            if !long || e.get(13) != Some(&sum) || e.first() == Some(&DELETED) {
                break;
            }
            ch.put(*s, &[DELETED]);
        }
        // its chain, a file's as long as its bytes need
        let size = usize::try_from(file.size).unwrap_or(usize::MAX);
        let most = if file.is_folder() {
            usize::MAX
        } else {
            size.div_ceil(self.cluster).max(1)
        };
        for c in self.chain(ch, file.cluster).into_iter().take(most) {
            self.set(ch, c, 0);
        }
    }

    /// The folder a folder's entry is: its chain's start, where that is a cluster of the volume. A link to the top names 0.
    fn folder_of(&self, e: &directory::Named) -> Option<Folder> {
        (2..self.end).contains(&e.cluster).then_some(Folder::Chain(e.cluster))
    }

    /// How many tables there are.
    fn tables(&self) -> usize {
        self.root
            .saturating_sub(self.table)
            .checked_div(self.table_len)
            .unwrap_or(1)
    }

    /// The table's entry for `cluster`, with the changes made: from `0xFFF0` the marks in both widths.
    fn get(&self, ch: &Changes<'_>, cluster: u16) -> u16 {
        let n = usize::from(cluster);
        if self.fat12 {
            let pair = ch.word(self.table.saturating_add(n.saturating_add(n >> 1)));
            let v = if n & 1 == 0 { pair & 0xFFF } else { pair >> 4 };
            if v >= 0xFF0 { v | 0xF000 } else { v }
        } else {
            ch.word(self.table.saturating_add(n.saturating_mul(2)))
        }
    }

    /// Sets the entry for `cluster` to `v` in every table.
    fn set(&self, ch: &mut Changes<'_>, cluster: u16, v: u16) {
        let n = usize::from(cluster);
        for t in 0..self.tables() {
            let table = self.table.saturating_add(t.saturating_mul(self.table_len));
            if self.fat12 {
                let at = table.saturating_add(n.saturating_add(n >> 1));
                let pair = ch.word(at);
                let v = v & 0xFFF;
                let pair = if n & 1 == 0 {
                    pair & 0xF000 | v
                } else {
                    pair & 0x000F | v << 4
                };
                ch.put(at, &pair.to_le_bytes());
            } else {
                ch.put(table.saturating_add(n.saturating_mul(2)), &v.to_le_bytes());
            }
        }
    }

    /// The clusters of the chain from `first` on, each once, with the changes made.
    fn chain(&self, ch: &Changes<'_>, first: u16) -> Vec<u16> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        let mut at = Some(first).filter(|c| (2..self.end).contains(c));
        while let Some(c) = at
            && seen.insert(c)
        {
            out.push(c);
            at = Some(self.get(ch, c)).filter(|n| (2..self.end).contains(n));
        }
        out
    }

    /// `count` free clusters, made a chain in their order: the first run of them there is, else the first free ones.
    fn take(&self, ch: &mut Changes<'_>, count: usize) -> Result<Vec<u16>, EditError> {
        if count == 0 {
            return Ok(Vec::new());
        }
        let free: Vec<u16> = (2..self.end).filter(|c| self.get(ch, *c) == 0).collect();
        let bytes = |n: usize| (n as u64).saturating_mul(self.cluster as u64);
        let Some(first_free) = free.get(..count) else {
            return Err(EditError::Full {
                need: bytes(count),
                free: bytes(free.len()),
            });
        };
        let run = free.windows(count).find(|w| match (w.first(), w.last()) {
            (Some(a), Some(b)) => usize::from(b.saturating_sub(*a)).saturating_add(1) == count,
            _ => false,
        });
        let chosen = run.unwrap_or(first_free).to_vec();
        for (k, c) in chosen.iter().enumerate() {
            let next = chosen.get(k.saturating_add(1)).copied().unwrap_or(END);
            self.set(ch, *c, next);
        }
        Ok(chosen)
    }

    /// The places of folder `f`'s entries, in order.
    fn slots(&self, ch: &Changes<'_>, f: Folder) -> Vec<usize> {
        let regions = match f {
            Folder::Top => Vec::from([self.top()]),
            Folder::Chain(first) => self.chain(ch, first).into_iter().map(|c| self.place(c)).collect(),
        };
        regions.into_iter().flat_map(|r| r.step_by(ENTRY)).collect()
    }

    /// The live entry of folder `f` named `name`, by its long name or its short one, whatever their case.
    fn find(&self, ch: &Changes<'_>, f: Folder, name: &str) -> Option<directory::Named> {
        let want = name.to_uppercase();
        self.entries(ch, f)
            .into_iter()
            .find(|e| e.name.to_uppercase() == want || directory::short_name(&e.short) == want)
    }

    /// The live entries of folder `f`.
    fn entries(&self, ch: &Changes<'_>, f: Folder) -> Vec<directory::Named> {
        let entries: Vec<(usize, [u8; ENTRY])> = self.slots(ch, f).into_iter().map(|at| (at, ch.entry(at))).collect();
        directory::named(entries.iter().map(|(at, e)| (*at, e.as_slice())), usize::MAX)
    }

    /// A new folder `name` in folder `up`, made at `time`: a cluster with its links to itself and to `up`.
    fn make_folder(&self, ch: &mut Changes<'_>, up: Folder, name: &str, time: Dos) -> Result<Folder, EditError> {
        let c = self.take(ch, 1)?.first().copied().unwrap_or(0);
        let at = self.place(c).start;
        ch.put(at, &alloc::vec![0; self.cluster]);
        let link = match up {
            Folder::Top => 0,
            Folder::Chain(u) => u,
        };
        ch.put(at, &entry(b".          ", attr::FOLDER, time, u32::from(c), 0));
        ch.put(
            at.saturating_add(ENTRY),
            &entry(b"..         ", attr::FOLDER, time, u32::from(link), 0),
        );
        self.put_entries(ch, up, name, attr::FOLDER, time, c, 0)?;
        Ok(Folder::Chain(c))
    }

    /// Puts the entries of `name` into folder `f`: its long name's where it needs one, then its own, with `attrs`, `time`,
    /// its first cluster and its size.
    #[expect(clippy::too_many_arguments, reason = "an entry's fields, each its own")]
    fn put_entries(
        &self,
        ch: &mut Changes<'_>,
        f: Folder,
        name: &str,
        attrs: u8,
        time: Dos,
        cluster: u16,
        size: usize,
    ) -> Result<(), EditError> {
        let slots = self.slots(ch, f);
        let mut shorts: BTreeSet<[u8; 11]> = BTreeSet::new();
        for at in &slots {
            let e = ch.entry(*at);
            match (e.first(), e.get(11)) {
                (Some(0), _) => break,
                (Some(&DELETED), _) => {}
                (_, Some(a)) if a & 0x3F == attr::LONG_NAME => {}
                _ => {
                    if let Ok(s) = <[u8; 11]>::try_from(e.get(..11).unwrap_or_default()) {
                        shorts.insert(s);
                    }
                }
            }
        }
        let plain = plain_short(name).filter(|s| !shorts.contains(s));
        let short = match plain {
            Some(s) => s,
            None => short_for(name, |s| !shorts.contains(s)).ok_or_else(|| EditError::Name(name.to_owned()))?,
        };
        let mut bytes = Vec::new();
        if plain.is_none() {
            long_entries(name, &short, &mut bytes);
        }
        bytes.extend_from_slice(&entry(&short, attrs, time, u32::from(cluster), size));
        let count = bytes.len() / ENTRY;
        let (start, ended) = self.room(ch, f, count)?;
        let slots = self.slots(ch, f);
        let mut last = start;
        for (k, e) in bytes.chunks(ENTRY).enumerate() {
            last = start.saturating_add(k);
            if let Some(at) = slots.get(last) {
                ch.put(*at, e);
            }
        }
        // past the first entry never used every entry is taken for free: the next one says so again
        if ended
            && let Some(next) = slots.get(last.saturating_add(1))
            && ch.byte(*next) != 0
        {
            ch.put(*next, &[0]);
        }
        Ok(())
    }

    /// Where `count` free entries in a row are in folder `f`, by their first's number, and whether they are past its first
    /// entry never used; a folder other than the top grown where it has none.
    fn room(&self, ch: &mut Changes<'_>, f: Folder, count: usize) -> Result<(usize, bool), EditError> {
        let slots = self.slots(ch, f);
        let mut run = 0usize;
        let mut ended = false;
        for (i, at) in slots.iter().enumerate() {
            let first = ch.byte(*at);
            ended |= first == 0;
            if ended || first == DELETED {
                run = run.saturating_add(1);
                if run >= count {
                    return Ok((i.saturating_add(1).saturating_sub(count), ended));
                }
            } else {
                run = 0;
            }
        }
        let Folder::Chain(first) = f else {
            return Err(EditError::TopFull);
        };
        // the free entries at its end go on into the new clusters, as many as hold the rest
        let more = count.saturating_sub(run).saturating_mul(ENTRY).div_ceil(self.cluster);
        let added = self.take(ch, more)?;
        for c in &added {
            ch.put(self.place(*c).start, &alloc::vec![0; self.cluster]);
        }
        if let (Some(last), Some(new)) = (self.chain(ch, first).last().copied(), added.first().copied()) {
            self.set(ch, last, new);
        }
        Ok((slots.len().saturating_sub(run), true))
    }
}
