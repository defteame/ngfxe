// SPDX-License-Identifier: MPL-2.0

//! The sector store in a NAND: the remapper between a FAT volume and a chip whose blocks are erased whole (`SSR200`, as its
//! units say). The 6230's Gallery is in one.
//!
//! The NAND as the emulator keeps it, each page's 16 spare bytes after its 512, little-endian:
//!
//! ```text
//! block  := page × 16, the first a unit's header: "SSR200\0\0" ‖ a block's number ‖ its erase count ‖ 0 ‖ this block's
//!           erase count ‖ the unit's number (u32 each) ‖ FF…
//! spare  := u24 the sector's number (the unit's age, in a header) ‖ u8 STATE ‖ FF…
//! STATE  : FF erased, or being written; FE live; 00 given up
//! ```
//!
//! Read in the 6230's firmware \[C:fw: 05.50's mount, unit scan, read, write and reclaim\] and in the NAND its first start
//! leaves \[C:run\]:
//!
//! - There is one block more than there are units, always free. Sector `n` is kept in the unit `n` modulo their count. A unit's pages are
//!   written in order, a sector's new copy in the next free one: the last is the sector, and one given up takes it away. A
//!   sector that has none reads as `FF`.
//! - A page is written with the state `FF`, then made live, so until then the sector's copy before it stands.
//! - A full unit is written anew: its sectors are copied to the free block, the header last, its age one more; then the
//!   old unit's header is given up. Of two live units of one number the older is not the one.
//!
//! A block that went bad has its place taken by a spare one at the chip's end, with the unit's number in it as in any other:
//! the units are found wherever they lie.
//!
//! What is given up keeps its bytes until its unit is written anew \[C:run: a picture deleted on a 6230\]: [`Block::copies`] and
//! [`Store::older`] have it.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::le_u32;

use crate::SECTOR;

/// A page's spare bytes.
const SPARE: usize = 16;
/// A page's bytes, its spare ones too.
pub const PAGE: usize = SECTOR + SPARE;
/// A block's pages.
pub const PAGES: usize = 16;
/// A block's bytes.
pub const BLOCK: usize = PAGES * PAGE;
/// What a unit's header starts with.
const MAGIC: &[u8] = b"SSR200";
/// Where a header has its unit's number.
const NUMBER: usize = 0x18;

/// What a page's spare bytes say of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Erased, or being written.
    Open,
    Live,
    GivenUp,
}

/// A page's state, and its number: the sector's, or in a header the unit's age.
fn spare(page: &[u8]) -> Option<(State, u32)> {
    let word = le_u32(page, SECTOR)?;
    let state = match word >> 24 {
        0xFF => State::Open,
        0x00 => State::GivenUp,
        _ => State::Live,
    };
    Some((state, word & 0x00FF_FFFF))
}

fn erased(bytes: &[u8]) -> bool {
    bytes.iter().all(|b| *b == 0xFF)
}

/// A unit found: its block's number, and its age as the phone reads it (the low byte).
#[derive(Clone, Copy)]
struct Unit {
    block: usize,
    age: u8,
}

/// What a page that was written is to its sector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// The sector.
    Live,
    /// A copy before it.
    Older,
    /// A copy the sector was given up with.
    GivenUp,
    /// One being written.
    Writing,
}

/// A page with a copy of a sector in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Copy {
    /// Its offset in the NAND.
    pub at: usize,
    /// The sector.
    pub sector: u32,
    /// What it is to the sector.
    pub kept: Kept,
}

impl Copy {
    /// The sector's bytes in the NAND.
    #[must_use]
    pub const fn data(&self) -> Range<usize> {
        self.at..self.at.saturating_add(SECTOR)
    }
}

/// A block that holds a unit, or held one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// Its offset in the NAND.
    pub at: usize,
    /// The unit's number.
    pub unit: usize,
    /// Whether the unit was written anew elsewhere.
    pub given_up: bool,
    /// The unit's age.
    pub age: u8,
    /// Its pages that were written, the header's left out, in order.
    pub copies: Vec<Copy>,
}

/// The store in a NAND, its live sectors found.
#[derive(Clone, Debug)]
pub struct Store<'a> {
    nand: &'a [u8],
    /// How many units there are.
    units: usize,
    /// Where each sector's page is.
    live: BTreeMap<u32, usize>,
    twice: BTreeSet<u32>,
    changing: usize,
}

/// The sectors in `block`, at offset `at`, a unit of the number `unit` among `units`: each with the page it is in, and how many
/// pages of it are being written.
fn sectors(at: usize, block: &[u8], unit: usize, units: usize) -> (BTreeMap<u32, usize>, usize) {
    let mut found = BTreeMap::new();
    let mut writing = 0usize;
    for (at, page) in (at..).step_by(PAGE).zip(block.chunks_exact(PAGE)).skip(1) {
        let Some((state, sector)) = spare(page) else { break };
        let of = |n: u32| {
            let n = usize::try_from(n).unwrap_or(usize::MAX);
            n.checked_rem(units) == Some(unit) && n.checked_div(units).is_some_and(|k| k < PAGES)
        };
        match state {
            State::Open if erased(page) => break,
            State::Open => writing = writing.saturating_add(1),
            State::Live if of(sector) => {
                found.insert(sector, at);
            }
            State::GivenUp if of(sector) => {
                found.remove(&sector);
            }
            State::Live | State::GivenUp => {}
        }
    }
    (found, writing)
}

impl<'a> Store<'a> {
    /// The store in `nand`, a whole one with its spare bytes: `None` when no unit in it is live.
    #[must_use]
    pub fn read(nand: &'a [u8]) -> Option<Store<'a>> {
        let blocks: Vec<&[u8]> = nand.chunks_exact(BLOCK).collect();
        let mut units: BTreeMap<usize, Unit> = BTreeMap::new();
        let mut older: Vec<(usize, Unit)> = Vec::new();
        let mut changing = 0usize;
        for (block, bytes) in blocks.iter().enumerate() {
            let Some((state, age)) = spare(bytes) else { continue };
            // a unit's copies before its header
            let begun = |b: &[u8]| erased(b.get(..PAGE).unwrap_or(b)) && !erased(b.get(PAGE..).unwrap_or_default());
            if state == State::Open && begun(bytes) {
                changing = changing.saturating_add(1);
            }
            let number = le_u32(bytes, NUMBER).and_then(|n| usize::try_from(n).ok());
            let Some(number) = number.filter(|n| state == State::Live && bytes.starts_with(MAGIC) && *n < blocks.len())
            else {
                continue;
            };
            let found = Unit {
                block,
                age: (age & 0xFF) as u8,
            };
            match units.get_mut(&number) {
                Some(there) if found.age > there.age => older.push((number, core::mem::replace(there, found))),
                Some(_) => older.push((number, found)),
                None => {
                    units.insert(number, found);
                }
            }
        }
        let count = units.keys().next_back()?.saturating_add(1);
        let of = |number: usize, u: &Unit| {
            let bytes = blocks.get(u.block).copied().unwrap_or_default();
            sectors(u.block.saturating_mul(BLOCK), bytes, number, count)
        };
        let mut live = BTreeMap::new();
        for (number, u) in &units {
            let (mut found, writing) = of(*number, u);
            live.append(&mut found);
            changing = changing.saturating_add(writing);
        }
        let twice = older.iter().flat_map(|(number, u)| of(*number, u).0.into_keys());
        Some(Store {
            nand,
            units: count,
            twice: twice.filter(|s| live.contains_key(s)).collect(),
            live,
            changing,
        })
    }

    /// The page of `sector` in the NAND, its spare bytes too.
    #[must_use]
    pub fn page(&self, sector: u32) -> Option<Range<usize>> {
        let at = *self.live.get(&sector)?;
        Some(at..at.checked_add(PAGE)?)
    }

    /// The blocks with a unit in them, in the NAND's order, with every copy they hold.
    #[must_use]
    pub fn blocks(&self) -> Vec<Block> {
        let mut out = Vec::new();
        for (at, block) in (0..).step_by(BLOCK).zip(self.nand.chunks_exact(BLOCK)) {
            let number = le_u32(block, NUMBER).and_then(|n| usize::try_from(n).ok());
            let (Some((state, age)), Some(unit)) = (spare(block), number) else {
                continue;
            };
            if state == State::Open || !block.starts_with(MAGIC) || unit >= self.units {
                continue;
            }
            let written = (at..).step_by(PAGE).zip(block.chunks_exact(PAGE)).skip(1);
            let copies = written
                .take_while(|(_, page)| !erased(page))
                .filter_map(|(at, page)| {
                    let (state, sector) = spare(page)?;
                    let kept = match state {
                        State::Live if self.live.get(&sector) == Some(&at) => Kept::Live,
                        State::Live => Kept::Older,
                        State::GivenUp => Kept::GivenUp,
                        State::Open => Kept::Writing,
                    };
                    Some(Copy { at, sector, kept })
                })
                .collect();
            out.push(Block {
                at,
                unit,
                given_up: state == State::GivenUp,
                age: (age & 0xFF) as u8,
                copies,
            });
        }
        out
    }

    /// The copies of each sector that are not the sector, the newest first: where their bytes are in the NAND.
    #[must_use]
    pub fn older(&self) -> BTreeMap<u32, Vec<Range<usize>>> {
        let mut blocks = self.blocks();
        // a unit written anew has the newer copies, and of one unit the later pages
        blocks.sort_by_key(|b| (!b.given_up, b.age));
        let mut out: BTreeMap<u32, Vec<Range<usize>>> = BTreeMap::new();
        for c in blocks.iter().rev().flat_map(|b| b.copies.iter().rev()) {
            if matches!(c.kept, Kept::Older | Kept::GivenUp) {
                out.entry(c.sector).or_default().push(c.data());
            }
        }
        out
    }

    /// The sectors of the units there are two live copies of.
    #[must_use]
    pub const fn twice(&self) -> &BTreeSet<u32> {
        &self.twice
    }

    /// How many pages and units are being written. None in a store at rest.
    #[must_use]
    pub const fn changing(&self) -> usize {
        self.changing
    }

    /// The volume the sectors make, in order, up to the last there is; one that has no page is `FF`.
    #[must_use]
    pub fn volume(&self) -> Vec<u8> {
        // a sector's number is bounded by the blocks' count, its place in the unit by a block's pages
        let last = self.live.keys().next_back().and_then(|n| usize::try_from(*n).ok());
        let sectors = last.map_or(0, |n| n.saturating_add(1));
        let mut out = alloc::vec![0xFF; sectors.saturating_mul(SECTOR)];
        for (to, sector) in out.chunks_exact_mut(SECTOR).zip(0u32..) {
            let page = self.page(sector).and_then(|p| self.nand.get(p));
            if let Some(from) = page.and_then(|p| p.get(..SECTOR)) {
                to.copy_from_slice(from);
            }
        }
        out
    }
}
