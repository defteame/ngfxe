// SPDX-License-Identifier: MPL-2.0

//! What tells of files that are no more: the older copies of a folder's entries and of the table, where what keeps the
//! volume still has them. A deleted file's entry loses its first cluster and the table its chain, so nothing in the volume
//! itself tells where the file was.

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use crate::{File, Volume, directory};

/// The piece of the table whose older copies [`Volume::table_with`] is given, bytes.
pub const PIECE: usize = 512;

impl Volume<'_> {
    /// Where the first table is.
    #[must_use]
    pub const fn table(&self) -> Range<usize> {
        self.table..self.table.saturating_add(self.table_len)
    }

    /// Where the top folder is.
    #[must_use]
    pub const fn top(&self) -> Range<usize> {
        self.root..self.data
    }

    /// Whether the table has the cluster that byte `at` of the volume is in as in use: not for a byte before the first
    /// cluster.
    #[must_use]
    pub fn in_use(&self, at: usize) -> bool {
        at.checked_sub(self.data)
            .and_then(|n| n.checked_div(self.cluster))
            .and_then(|n| u16::try_from(n).ok()?.checked_add(2))
            .filter(|c| *c < self.end)
            .is_some_and(|c| !matches!(self.entry(c), None | Some(0)))
    }

    /// The files in `bytes`, entries of the folder `folder` as they are or were, which have their place at `at` of the
    /// volume; the chains are this volume's. A part of a folder starts and ends with whole entries; a long name cut by it
    /// gives way to the short one.
    #[must_use]
    pub fn listed(&self, folder: &[String], bytes: &[u8], at: usize) -> Vec<File> {
        directory::listed(self, folder, bytes, at)
    }

    /// The files whose entries in `bytes`, those of the folder `folder` at `at` of the volume, are marked as deleted: their names,
    /// sizes and times. Where one was is gone with its first cluster, so it has no runs. A file with nothing in it is left out.
    #[must_use]
    pub fn deleted(&self, folder: &[String], bytes: &[u8], at: usize) -> Vec<File> {
        directory::deleted(folder, bytes, at)
    }

    /// The first table with the chains given up put back: each cluster that is free has the successor the newest older copy
    /// names. `older` gives the copies there are of the table's `n`-th [`PIECE`], the newest first.
    #[must_use]
    pub fn table_with<'b>(&self, older: impl Fn(usize) -> Vec<&'b [u8]>) -> Vec<u8> {
        let whole = self.slice(&self.table());
        let mut out = whole.to_vec();
        let pieces: Vec<Vec<&[u8]>> = whole
            .chunks(PIECE)
            .zip(0..)
            .map(|(now, n)| core::iter::once(now).chain(older(n)).collect())
            .collect();
        for cluster in (2..self.end).filter(|c| self.entry(*c) == Some(0)) {
            let n = usize::from(cluster);
            let at = if self.fat12 {
                n.saturating_add(n >> 1)
            } else {
                n.saturating_mul(2)
            };
            let next = at.saturating_add(1);
            let copies = |at: usize| at.checked_div(PIECE).and_then(|p| pieces.get(p)).map(Vec::as_slice);
            let byte = |of: &[u8], at: usize| at.checked_rem(PIECE).and_then(|i| of.get(i)).copied();
            let (Some(low), Some(high)) = (copies(at), copies(next)) else {
                continue;
            };
            let same = at.checked_div(PIECE) == next.checked_div(PIECE);
            // an entry in two pieces may be of any copy of the one and any of the other
            let pairs = low.iter().enumerate().flat_map(|(i, l)| {
                high.iter()
                    .enumerate()
                    .filter(move |(k, _)| !same || i == *k)
                    .map(move |(_, h)| (*l, *h))
            });
            let found: Vec<u16> = pairs
                .filter_map(|(l, h)| {
                    let pair = u16::from_le_bytes([byte(l, at)?, byte(h, next)?]);
                    let v = match (self.fat12, n & 1) {
                        (false, _) => pair,
                        (true, 0) => pair & 0xFFF,
                        (true, _) => pair >> 4,
                    };
                    let last = if self.fat12 { 0xFF8 } else { 0xFFF8 };
                    (v >= last || (2..self.end).contains(&v)).then_some(v)
                })
                .collect();
            // of two pieces' copies that do not belong together, the neighbour or the end is the likelier
            let after = found.iter().find(|v| !same && cluster.checked_add(1) == Some(**v));
            let Some(v) = after.or(found.first()).copied() else {
                continue;
            };
            let mut put = |at: usize, keep: u8, v: u8| {
                if let Some(b) = out.get_mut(at) {
                    *b = *b & keep | v;
                }
            };
            let [l, h] = match (self.fat12, n & 1) {
                (true, 1) => (v << 4).to_le_bytes(),
                _ => v.to_le_bytes(),
            };
            match (self.fat12, n & 1) {
                (false, _) => {
                    put(at, 0, l);
                    put(next, 0, h);
                }
                (true, 0) => {
                    put(at, 0, l);
                    put(next, 0xF0, h);
                }
                (true, _) => {
                    put(at, 0x0F, l);
                    put(next, 0, h);
                }
            }
        }
        out
    }
}
