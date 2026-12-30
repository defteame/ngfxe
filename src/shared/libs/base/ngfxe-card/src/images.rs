// SPDX-License-Identifier: MPL-2.0

//! The images a phone with a DiskOnChip starts from, and the directory its maker's flash loader writes before them.
//!
//! \[C:run: read off a chip that the 9500's own loader laid from a package of 05.22: by these rules the package's twelve
//! images come back whole, the directory's sum and every image's right\]
//!
//! One of the chip's volumes ([`crate::volumes`]) holds them. Its first KiB is the directory, with a second copy 16 KiB on:
//! a row for each image with its id, its place in the volume, its sectors, its bytes, their sum and a name. Its sums are
//! Adler-32s that begin at 0, not at 1. The phone never writes there.

use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::le_u32;
use ngfxe_digest::sum::adler32;

use crate::disk::Disk;
use crate::volumes::{Volume, volumes};

/// The directory's first word.
pub const DIRECTORY: u32 = 0x1234_5678;
/// Where a directory's rows start, and the bytes of one.
pub const ROWS: (usize, usize) = (0x34, 0x28);

/// Where a volume's directory lies, and its copy.
const DIRECTORIES: [usize; 2] = [0, 0x4000];
/// A directory's bytes, no more than its copy leaves.
const DIRECTORY_BYTES: core::ops::RangeInclusive<usize> = ROWS.0..=DIRECTORIES[1];

/// An image, as the directory has it.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Row {
    /// Its id.
    pub id: u32,
    /// Its first byte's place in the volume.
    pub at: usize,
    /// Its bytes.
    pub len: usize,
    /// Their [`sum`].
    pub sum: u32,
}

impl Row {
    /// Where it lies in the volume.
    #[must_use]
    pub const fn range(&self) -> Range<usize> {
        self.at..self.at.saturating_add(self.len)
    }
}

/// The directory of the volume that `read` gives the bytes of, by their place and how many, or its copy where the first
/// fails its sum; `None`: it has neither.
#[must_use]
pub fn directory(read: impl Fn(usize, usize) -> Vec<u8>) -> Option<Vec<Row>> {
    DIRECTORIES.into_iter().find_map(|at| {
        let head = read(at, ROWS.0);
        let len = word(&head, 12);
        if le_u32(&head, 0) != Some(DIRECTORY) || !DIRECTORY_BYTES.contains(&len) {
            return None;
        }
        let whole = read(at, len);
        if le_u32(&whole, 4) != whole.get(8..).map(sum) {
            return None;
        }
        let rows = whole.get(ROWS.0..).unwrap_or_default().chunks_exact(ROWS.1);
        let row = |r: &[u8]| Row {
            id: le_u32(r, 0).unwrap_or(0),
            at: word(r, 4),
            len: word(r, 12),
            sum: le_u32(r, 16).unwrap_or(0),
        };
        Some(rows.take(word(&whole, 0x28)).map(row).collect())
    })
}

/// The volume of `disk` that holds the images; `None`: no volume begins with a directory.
#[must_use]
pub fn volume(disk: &Disk) -> Option<Volume<'_>> {
    let mut all = volumes(disk).into_iter();
    all.find(|v| directory(|at, len| v.read(at, len)).is_some())
}

/// The directory's sum of `bytes`: an Adler-32 begun at 0.
#[must_use]
pub fn sum(bytes: &[u8]) -> u32 {
    const MODULUS: u32 = 65_521;
    const ROUND: usize = MODULUS as usize;
    let (low, high) = (adler32(bytes) & 0xFFFF, adler32(bytes) >> 16);
    // the 1 it begins at is once in the low half and once for each byte in the high one
    let ones = (bytes.len() % ROUND) as u32;
    let less = |half: u32, by: u32| half.saturating_add(MODULUS).saturating_sub(by) % MODULUS;
    less(high, ones) << 16 | less(low, 1)
}

/// The word at `at` as a length or a place; one past the bytes is 0.
fn word(bytes: &[u8], at: usize) -> usize {
    le_u32(bytes, at).unwrap_or(0) as usize
}
