// SPDX-License-Identifier: MPL-2.0

//! The log-structured drive a Series 60 phone keeps its C: on: its blocks checked, its files read, nothing guessed.
//!
//! The drive is an area of [`BLOCK`]-byte blocks (128 on the 7610, 96 on the 6600), one of them always spare. All numbers are
//! little-endian. Every fact is measured on the phones' own drives \[C:run\]; no description of the format was found.
//!
//! | A block at | Holds |
//! |---|---|
//! | `0x00` | the header: its place in the drive, `0` until its first erase, its *running number*, a number, the block size, how many blocks, four constants, and at `0x2C` the checksum of the bytes before |
//! | `0x30` | the entries, 28 bytes each, in slots from 1 up |
//! | its end | the entries' data, from the end down |
//!
//! | An entry at | Holds |
//! |---|---|
//! | `0x00` | its state, its type, a count (16 bits) |
//! | `0x04` | the slot before it, with the top bit set, where the phone wrote the entry here; where a clean-up moved it here, the slot of the one it moved before it |
//! | `0x08` | the file's number |
//! | `0x0C` | which block of the file it is; a set-size entry's size |
//! | `0x10` | where its data is in the block, in halves (16 bits), and the data's length (16 bits) |
//! | `0x14` | the checksum of its data, then of the entry's bytes before, its state taken as the lowest bit alone |
//!
//! - **A checksum** is CRC-32 without its last inversion.
//! - **The state** loses bits as the entry goes on: bits 4 and 5 are set while it is written, bits 2 and 3 are cleared once
//!   another entry replaced it. One whose write was cut off keeps bits 4 and 5 for good: the phone's next start clears the
//!   other two, and what it held is written again. One with no bit left was wiped, not replaced ([`Drive::damaged`]).
//! - **The first entry** gives the block's *logical number*, by which references name it (`logical * 512 + slot`). A clean-up
//!   writes a block's live entries into the spare under the same logical number and in the same slots, so blank slots lie
//!   between them, and erases the block. Once every block was filled, the phone goes on in the cleaned ones: its new entries
//!   take the blank slots, their data lies below what was moved.
//! - **The order** of the entries the phone wrote is their blocks' running numbers, then their slots; those a clean-up moved
//!   are older than their places say. The last entry of a thing is the one that counts.
//! - **A file** has a record (number, links, kind, size, block size, attributes, time, references) and data entries. File 1
//!   lists every file's record, file 2 is the top folder, file 3 the drive's own facts. The list is written now and then: the
//!   entries after it are newer, so the files are read from the entries alone.
//! - **A folder's** data are lengths, file numbers and UTF-16 names, a deleted file's number 0. The list ends with a length below
//!   zero (how far back its last item is) and the number 0; a new folder's has no bytes.
//!
//! [`Drive::open`] gives a whole drive or a [`Fault`]: a file system's reader that guesses shows a person files that are not
//! theirs any more, or half of one. `no_std` + `alloc`, bounded, and nothing here panics.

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

mod log;
mod tree;

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::ops::Range;

use log::Place;
use tree::Held;

/// A block's bytes.
pub const BLOCK: usize = 0x1_0000;
/// The most blocks of a drive: a reference has 7 bits for the block.
pub const MAX_BLOCKS: usize = 128;
/// What a phone gives out of its blocks, their headers left out: all but 2 in 100, and one and a half blocks \[C:run: the free
/// memory the 7610's and the 6600's File managers show, nine fillings of each: the 6600's to the kilobyte, the 7610's within
/// one\].
const GIVEN: u64 = 98;
const KEPT: u64 = 150;
/// The most files and folders of a drive.
pub const MAX_FILES: usize = 8192;
/// The deepest folder read.
pub const MAX_DEPTH: usize = 16;
/// The highest file number: the list of the records has 16 bits a reference, and no drive more entries.
pub const MAX_NUMBER: u32 = 0xFFFF;
/// The most characters of a path: the phones' own limit.
pub const MAX_PATH: usize = 256;

/// Why a drive was not read: the phone was changing it when the image was taken, or it is damaged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The area is not a drive's: no whole blocks, or too many.
    Size,
    /// The block at this place has no whole header, or bytes where it should be blank: it was being erased or started.
    Block(u16),
    /// This many blocks are spare, not one.
    Spare(u16),
    /// Two blocks have this logical number: one was being copied into the other.
    Twice(u16),
    /// No block has this logical number.
    Missing(u16),
    /// The entry in this slot of the block of this logical number does not have its checksums, or its state is none an entry
    /// can have.
    Entry(u16, u16),
    /// This file, which a folder names, has no record that is not replaced, or a record that is none.
    Record(u32),
    /// Bytes of this file are not there.
    Hole(u32),
    /// This folder's list does not read, names a file twice, or lies too deep.
    Folder(u32),
    /// More files than a phone holds.
    TooMany,
}

impl Fault {
    /// Whether the phone has it for good. A start ends a clean-up that was cut off, and leaves this one as it is: the phone
    /// runs, and its File manager shows no files \[C:run: a 7610 with each, started again\].
    #[must_use]
    pub const fn lasts(&self) -> bool {
        matches!(self, Fault::Record(n) if *n != tree::TOP)
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fault::Size => f.write_str("this is not a phone's C: drive"),
            Fault::Block(n) => write!(f, "block {n} of the drive was being erased or written"),
            Fault::Spare(n) => write!(f, "{n} blocks of the drive are spare, not one"),
            Fault::Twice(n) => write!(f, "block {n} of the drive is there twice: it was being moved"),
            Fault::Missing(n) => write!(f, "block {n} of the drive is missing"),
            Fault::Entry(b, s) => write!(f, "entry {s} of block {b} is damaged"),
            Fault::Record(n) => write!(f, "file {n} has no record"),
            Fault::Hole(n) => write!(f, "bytes of file {n} are missing"),
            Fault::Folder(n) => write!(f, "the folder {n} is damaged"),
            Fault::TooMany => f.write_str("the drive claims more files than a phone holds"),
        }
    }
}

impl core::error::Error for Fault {}

/// A file or a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// Its number: the drive's own, given again to another file once this one is deleted.
    pub number: u32,
    /// The names of the folders it is in, from the top.
    pub folder: Vec<String>,
    /// Its name.
    pub name: String,
    /// It is a folder.
    pub is_folder: bool,
    /// Its bytes.
    pub size: u32,
    /// Its attributes, as FAT has them: 1 read-only, 2 hidden, 4 system, 0x10 a folder, 0x20 changed.
    pub attrs: u32,
    /// When it was changed, by the phone's clock: microseconds since the year 0.
    pub time: u64,
    /// An entry of it was being written: the file goes on, or changes.
    pub writing: bool,
}

/// A drive read whole.
#[derive(Clone, Debug)]
pub struct Drive<'a> {
    area: &'a [u8],
    nodes: Vec<Node>,
    held: BTreeMap<u32, Held>,
    used: u64,
    unfinished: bool,
    damaged: bool,
}

/// Where the drive lies in a flash image: the first block that is one says where the others are.
#[must_use]
pub fn find(image: &[u8]) -> Option<Range<usize>> {
    image
        .chunks_exact(BLOCK)
        .zip((0..).step_by(BLOCK))
        .find_map(|(b, at): (_, usize)| {
            let head = log::Head::read(b)?;
            let start = at.checked_sub(usize::from(head.place).checked_mul(BLOCK)?)?;
            let end = start.checked_add(usize::from(head.count).checked_mul(BLOCK)?)?;
            (end <= image.len()).then_some(start..end)
        })
}

impl<'a> Drive<'a> {
    /// The drive in `area`, all of its blocks.
    ///
    /// # Errors
    /// The first [`Fault`]: nothing of a drive that has one is given.
    pub fn open(area: &'a [u8]) -> Result<Drive<'a>, Fault> {
        let log = log::read(area)?;
        let held = tree::held(area, &log)?;
        let nodes = tree::walk(area, &held, log.writing.flatten())?;
        Ok(Drive {
            area,
            nodes,
            held,
            used: log.used,
            unfinished: log.writing.is_some(),
            damaged: log.lost(),
        })
    }

    /// How many blocks it has.
    #[must_use]
    pub fn blocks(&self) -> usize {
        self.area.len().checked_div(BLOCK).unwrap_or(0)
    }

    /// Its files and folders, a folder before what is in it.
    #[must_use]
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// The bytes of the file `number`; `None` for a folder's number, or none's.
    #[must_use]
    pub fn read(&self, number: u32) -> Option<Vec<u8>> {
        let node = self.nodes.iter().find(|n| n.number == number && !n.is_folder)?;
        tree::bytes(self.area, self.held.get(&node.number)?).ok()
    }

    /// Where in the area the bytes of the file `number` are, in the file's order, each with its offset in the file.
    #[must_use]
    pub fn pieces(&self, number: u32) -> Vec<(u64, Range<usize>)> {
        self.held
            .get(&number)
            .and_then(|h| tree::pieces(h).ok())
            .unwrap_or_default()
    }

    /// Where in the area the file `number` lies: its record and its data, with their entries.
    #[must_use]
    pub fn extents(&self, number: u32) -> Vec<Range<usize>> {
        let places = |h: &Held| -> Vec<Range<usize>> {
            let of = |p: &Place| [p.entry.clone(), p.data.clone()];
            h.record
                .iter()
                .map(|(p, _)| p)
                .chain(h.blocks.values())
                .flat_map(of)
                .collect()
        };
        self.held.get(&number).map(places).unwrap_or_default()
    }

    /// The bytes the drive's live entries take, and those a phone gives out: how full the drive is, as the phone reckons it.
    #[must_use]
    pub fn space(&self) -> (u64, u64) {
        let hundredths = (self.blocks() as u64).saturating_mul(GIVEN).saturating_sub(KEPT);
        (self.used, hundredths.saturating_mul(log::ROOM) / 100)
    }

    /// Whether a write was under way when the image was taken.
    #[must_use]
    pub const fn unfinished(&self) -> bool {
        self.unfinished
    }

    /// Whether the phone lost an entry of the drive that no file here needs, such as one of its list of all records. Each file
    /// is given whole, but the phone does not start with such a drive \[C:run: a 7610 with each of two\], and no start mends
    /// it.
    #[must_use]
    pub const fn damaged(&self) -> bool {
        self.damaged
    }
}
