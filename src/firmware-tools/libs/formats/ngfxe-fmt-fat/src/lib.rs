// SPDX-License-Identifier: MPL-2.0

//! FAT12 and FAT16 volumes as the phones keep them: the files with their long names, times and places, a new one made,
//! and files added and deleted in place.
//!
//! [`Volume::open`] reads the boot sector (Microsoft's FAT specification of August 2005, §3.1) and tells the two formats
//! apart by the count of clusters alone, as the specification does (§3.5); [`Volume::files`] walks the folders under a
//! caller's [`Limits`]; [`Volume::read`] gives a file's bytes and [`File::runs`] their places in the volume. A volume read is
//! never written; [`make()`] lays a new FAT16 one from a list of folders and files, and [`Volume::add`] and
//! [`Volume::delete`] give the [`Write`]s that add a file to a volume or delete one, as a card reader does.
//!
//! A volume comes from strangers too. A cluster is bounded by the volume; a chain that loops, leaves the volume or meets
//! a free or bad cluster ends there ([`File::short`]); a long name's parts must follow each other down to the first and
//! carry the checksum of the short name after them (§7), else the short name stands; folders are read once each, to a
//! depth, a path's length and a count. A whole volume's files and folders share its clusters, so a walk follows no more of
//! them than it has: chains that many entries name are followed until that many are, and the entries after are
//! [`File::short`]. `no_std` + `alloc`; nothing here panics.

#![no_std]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]
#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects
)]

extern crate alloc;

mod directory;
mod edit;
mod given_up;
mod make;

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::{le_u16, le_u32};

pub use directory::{Dos, File};
pub use edit::{EditError, Write};
pub use given_up::PIECE;
pub use make::{Format, MakeError, New, SECTOR, make, room};

/// A directory entry's attributes (§6.1).
pub mod attr {
    /// The volume's label, not a file.
    pub const VOLUME: u8 = 0x08;
    /// A folder.
    pub const FOLDER: u8 = 0x10;
    /// Changed since it was last archived: what a written file has.
    pub const ARCHIVE: u8 = 0x20;
    /// A part of a long name: read-only, hidden, system and volume at once.
    pub const LONG_NAME: u8 = 0x0F;
}

/// Why a volume was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FatError {
    /// The boot sector is cut short.
    #[error("no boot sector")]
    Short,
    /// A field of the boot sector is out of its range.
    #[error("a boot sector whose {0} is out of range")]
    Field(&'static str),
    /// The volume is laid out as a FAT32 one, or has as many clusters.
    #[error("a FAT32 volume")]
    Fat32,
}

/// The longest path of a folder that is read, bytes: a phone's are a few dozen, and every file in it has its own copy.
pub const PATH: usize = 1024;

/// How far a walk goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most files and folders listed.
    pub entries: usize,
    /// The deepest folder read: 1 reads the volume's top and the folders in it. A folder whose path is longer than
    /// [`PATH`] is not read either.
    pub depth: usize,
}

/// A volume, its boot sector read.
#[derive(Clone, Copy, Debug)]
pub struct Volume<'a> {
    bytes: &'a [u8],
    /// Whether the table's entries are 12 bits wide, not 16.
    fat12: bool,
    /// A cluster's bytes.
    cluster: usize,
    /// Where the first table, the top folder and the first cluster are, and how long a table is.
    table: usize,
    table_len: usize,
    root: usize,
    data: usize,
    /// The clusters are numbered from 2 up to, not including, this.
    end: u16,
}

/// A partition table's signature, and where its first entry is: its type and its first sector.
const TABLE_SIGNATURE: u16 = 0xAA55;
const FIRST_PARTITION: usize = 446;

/// Where the volume on a whole disk's or card's `bytes` starts: at its first partition of a FAT12 or FAT16 type where it has a
/// partition table and no boot sector, else at 0.
#[must_use]
pub fn find(bytes: &[u8]) -> usize {
    if Volume::open(bytes).is_ok() || le_u16(bytes, 510) != Some(TABLE_SIGNATURE) {
        return 0;
    }
    let entry = |n: usize| {
        let at = n.saturating_mul(16).saturating_add(FIRST_PARTITION);
        let kind = bytes.get(at.saturating_add(4)).copied()?;
        let first = le_u32(bytes, at.saturating_add(8)).and_then(|s| usize::try_from(s).ok())?;
        matches!(kind, 0x01 | 0x04 | 0x06 | 0x0E).then(|| first.saturating_mul(512))
    };
    (0..4).find_map(entry).filter(|at| *at < bytes.len()).unwrap_or(0)
}

/// What a table says of a cluster's successor.
enum Next {
    /// Another cluster.
    Cluster(u16),
    /// None: the chain ends.
    End,
    /// Nothing a chain may hold: free, bad, or outside the volume.
    Broken,
}

impl<'a> Volume<'a> {
    /// The volume in `bytes`, which start at its boot sector and may end before the volume does.
    ///
    /// # Errors
    /// [`FatError`] naming what is out of range.
    pub fn open(bytes: &'a [u8]) -> Result<Volume<'a>, FatError> {
        let byte = |at: usize| bytes.get(at).copied().map(usize::from).ok_or(FatError::Short);
        let word = |at: usize| le_u16(bytes, at).map(usize::from).ok_or(FatError::Short);
        let sector = word(11)?;
        if !matches!(sector, 512 | 1024 | 2048 | 4096) {
            return Err(FatError::Field("sector size"));
        }
        let per_cluster = byte(13)?;
        if !per_cluster.is_power_of_two() {
            return Err(FatError::Field("count of sectors to a cluster"));
        }
        let reserved = word(14)?;
        if reserved == 0 {
            return Err(FatError::Field("count of reserved sectors"));
        }
        let tables = byte(16)?;
        if !matches!(tables, 1 | 2) {
            return Err(FatError::Field("count of tables"));
        }
        let root_entries = word(17)?;
        let total = match word(19)? {
            0 => le_u32(bytes, 32)
                .and_then(|n| usize::try_from(n).ok())
                .ok_or(FatError::Short)?,
            n => n,
        };
        let per_table = word(22)?;
        if per_table == 0 {
            return Err(FatError::Fat32);
        }
        // the fields are 16 bits and a sector 4 KiB at most, so no product here saturates where it matters
        let bytes_of = |sectors: usize| sectors.saturating_mul(sector);
        let root = tables.saturating_mul(per_table).saturating_add(reserved);
        let root_sectors = root_entries.saturating_mul(directory::ENTRY).div_ceil(sector);
        let data = root.saturating_add(root_sectors);
        let clusters = total
            .checked_sub(data)
            .and_then(|n| n.checked_div(per_cluster))
            .filter(|n| *n > 0)
            .ok_or(FatError::Field("count of sectors"))?;
        // the specification's one test of which format a volume is (§3.5)
        let end = clusters.saturating_add(2);
        let (fat12, bits) = if clusters < 4085 { (true, 12) } else { (false, 16) };
        let end = u16::try_from(end)
            .ok()
            .filter(|_| clusters < 65_525)
            .ok_or(FatError::Fat32)?;
        if bytes_of(per_table).saturating_mul(8) < usize::from(end).saturating_mul(bits) {
            return Err(FatError::Field("table size"));
        }
        Ok(Volume {
            bytes,
            fat12,
            cluster: bytes_of(per_cluster),
            table: bytes_of(reserved),
            table_len: bytes_of(per_table),
            root: bytes_of(root),
            data: bytes_of(data),
            end,
        })
    }

    /// The table's entry for `cluster`: 0 a free one, from `0xFFF0` the marks for bad and last in both widths.
    fn entry(&self, cluster: u16) -> Option<u16> {
        let n = usize::from(cluster);
        let word = |at: usize| le_u16(self.bytes, at.saturating_add(self.table));
        if self.fat12 {
            // a byte and a half each: the pair's low or high twelve bits
            word(n.saturating_add(n >> 1)).map(|pair| {
                let v = if n & 1 == 0 { pair & 0xFFF } else { pair >> 4 };
                // the marks for bad and last are the same from the top in both widths
                if v >= 0xFF0 { v | 0xF000 } else { v }
            })
        } else {
            word(n.saturating_mul(2))
        }
    }

    /// What the table says of `cluster`.
    fn next(&self, cluster: u16) -> Next {
        match self.entry(cluster) {
            Some(0xFFF8..) => Next::End,
            Some(v) if (2..self.end).contains(&v) => Next::Cluster(v),
            _ => Next::Broken,
        }
    }

    /// How many clusters the volume has bytes of.
    fn clusters(&self) -> usize {
        let there = self.bytes.len().saturating_sub(self.data).div_ceil(self.cluster);
        usize::from(self.end.saturating_sub(2)).min(there)
    }

    /// The bytes of the clusters in use, and of all.
    #[must_use]
    pub fn space(&self) -> (u64, u64) {
        let used = (2..self.end)
            .filter(|c| !matches!(self.entry(*c), None | Some(0)))
            .count();
        let bytes = |n: usize| (n as u64).saturating_mul(self.cluster as u64);
        (bytes(used), bytes(usize::from(self.end.saturating_sub(2))))
    }

    /// Whether its tables say the same, as far as its bytes go: a phone writes one after the other.
    #[must_use]
    pub fn tables_agree(&self) -> bool {
        let table = |at: usize| self.slice(&(at..at.saturating_add(self.table_len)));
        let mut rest = (self.table..self.root).step_by(self.table_len.max(1)).map(table);
        let first = rest.next().unwrap_or_default();
        rest.all(|t| t == first)
    }

    /// The places of the first `size` bytes (every one, where none is given) of the chain from `first` on, neighbours
    /// joined, each cluster once, and whether the chain ends before them. The clusters followed are taken off `left`, and
    /// with none left the chain ends.
    fn runs(&self, first: u16, size: Option<usize>, left: &mut usize) -> (Vec<Range<usize>>, bool) {
        let mut out: Vec<Range<usize>> = Vec::new();
        let mut seen = BTreeSet::new();
        let mut want = size.unwrap_or(usize::MAX);
        let mut at = Some(first).filter(|c| (2..self.end).contains(c));
        while let Some(cluster) = at
            && want > 0
            && let place = self.place(cluster)
            && !self.slice(&place).is_empty()
            && let Some(less) = left.checked_sub(1)
            && seen.insert(cluster)
        {
            *left = less;
            let len = self.slice(&place).len().min(want);
            want = want.saturating_sub(len);
            let piece = place.start..place.start.saturating_add(len);
            match out.last_mut() {
                Some(last) if last.end == piece.start => last.end = piece.end,
                _ => out.push(piece),
            }
            at = match self.next(cluster) {
                Next::Cluster(next) => Some(next),
                Next::End if size.is_none() => return (out, false),
                Next::End | Next::Broken => None,
            };
            // a volume cut short ends inside this cluster: what follows would not join it
            if len < self.cluster {
                break;
            }
        }
        (out, want > 0)
    }

    /// The place of `cluster` in the volume.
    fn place(&self, cluster: u16) -> Range<usize> {
        let start = usize::from(cluster)
            .saturating_sub(2)
            .saturating_mul(self.cluster)
            .saturating_add(self.data);
        start..start.saturating_add(self.cluster)
    }

    /// The bytes of `range`, as many as there are.
    fn slice(&self, range: &Range<usize>) -> &'a [u8] {
        self.bytes
            .get(range.start..range.end.min(self.bytes.len()))
            .unwrap_or_default()
    }

    /// The live folders and files under `limits`, a folder before what is in it.
    #[must_use]
    pub fn files(&self, limits: &Limits) -> Vec<File> {
        directory::walk(self, limits)
    }

    /// The bytes of `file`, as many as its runs hold.
    #[must_use]
    pub fn read(&self, file: &File) -> Vec<u8> {
        let pieces: Vec<&[u8]> = file.runs.iter().map(|r| self.slice(r)).collect();
        pieces.concat()
    }

    /// The volume's label, as its boot sector has it.
    #[must_use]
    pub fn label(&self) -> String {
        let label: String = self.slice(&(43..54)).iter().map(|b| char::from(*b)).collect();
        String::from(label.trim_end())
    }
}
