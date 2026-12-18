// SPDX-License-Identifier: MPL-2.0

//! The sector stores a phone lays a FAT volume in: 512-byte sectors numbered and rewritten by appending, in NOR blocks or a
//! NAND.
//!
//! This is the NOR's, in 64 KiB blocks; [`nand`] has the other.
//!
//! ```text
//! block := u16 F0F0 ‖ u16 0001 ‖ u16 STATUS ‖ u16 times erased ‖ slot × 126 ‖ FFFF FFFF FFFF ‖ u16 F0F0
//! slot  := u16 STATUS ‖ u16 FFFF ‖ u32 sector number ‖ 512 bytes
//! ```
//!
//! Big-endian, erased `0xFF`, each status cleared bit pair by bit pair \[C:run: the 3220's images, 43 blocks, one live
//! copy of each sector\]:
//!
//! - a slot: `FFFF` free, `FFFC` being written, `FFF0` live, `FFC0` being replaced, `FF00` dead, `FF30` given up by the
//!   volume (its file deleted);
//! - a block: `FFFC` formatted, `FFF0` set aside for the next clean-up, `FFCC` or `FFC0` while it fills, `FF0C` or `FF00`
//!   once it is full, and `FC` in place of `FF` while it is cleaned.
//!
//! A sector is replaced in this order \[C:run: the 3220's flash at every change of its first 11 s\]: the old copy becomes
//! `FFC0`; the new one is written in a free slot, `FFFC`, for some 4 ms; it becomes `FFF0`; the old one becomes `FF00`. So
//! in between no copy is live, and the one being replaced is the sector: the volume's first table is written so several
//! times in the phone's first seconds, and without its old copy most files are gone for that long.
//!
//! A full block is cleaned in this order \[C:run: the same, as it keeps a photo\]: each sector still live in it is copied to
//! the block set aside, the copy's status `FFF0` first, then its number and its bytes, the old one live all the while; the
//! old block is erased; the other becomes `FFC0`. So of two live copies the one in the block set aside may not be whole, and
//! the other is the sector. [`Store::twice`] names those sectors. Two live copies elsewhere were never seen: the one written
//! last is taken, the later slot of one block, else the one in the block still being filled, else the one at the higher
//! address \[S\].
//!
//! `no_std` + `alloc`; nothing here panics.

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

pub mod nand;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::{be_u16, be_u32};

/// A block's bytes.
pub const BLOCK: usize = 0x1_0000;
/// A sector's bytes.
pub const SECTOR: usize = 512;
/// A block's slots.
pub const SLOTS: u16 = 126;
/// A block's header.
const HEADER: usize = 8;
/// A slot's status, its unused half-word and its sector's number.
const SLOT_HEADER: usize = 8;
/// A slot's bytes.
const SLOT: usize = SLOT_HEADER + SECTOR;
/// What a block starts with.
const MAGIC: [u8; 4] = [0xF0, 0xF0, 0x00, 0x01];

/// A slot's status: free, being written, live, and live until the copy that replaces it is.
const FREE: u16 = 0xFFFF;
const WRITING: u16 = 0xFFFC;
const LIVE: u16 = 0xFFF0;
const REPLACED: u16 = 0xFFC0;
/// The number of a slot whose number is not written yet.
const NO_SECTOR: u32 = u32::MAX;
/// The status of the block sectors are moved to when another is cleaned.
const SET_ASIDE: u16 = 0xFFF0;

/// A block as found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    /// Its offset in the area.
    pub at: usize,
    /// Its status.
    pub status: u16,
    /// How often it was erased.
    pub erased: u16,
    /// Its slots that hold a sector's copy in use.
    pub live: u16,
    /// Its slots that hold another copy.
    pub dead: u16,
    /// Its free slots.
    pub free: u16,
}

/// A slot that holds a sector's copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    /// Its offset in the area.
    pub at: usize,
    /// Its status.
    pub status: u16,
    /// The sector it holds a copy of.
    pub sector: u32,
}

impl Slot {
    /// Its place in the area, its header included.
    #[must_use]
    pub const fn range(&self) -> Range<usize> {
        self.at..self.at.saturating_add(SLOT)
    }

    /// Its sector's bytes in the area.
    #[must_use]
    pub const fn data(&self) -> Range<usize> {
        self.at.saturating_add(SLOT_HEADER)..self.at.saturating_add(SLOT)
    }

    /// Its block's offset in the area.
    const fn block(&self) -> usize {
        self.at & !(BLOCK - 1)
    }
}

/// Whether `bytes` start as a block of the store.
#[must_use]
pub fn is_block(bytes: &[u8]) -> bool {
    bytes.starts_with(&MAGIC)
}

/// The blocks of `area`, each with its offset.
fn blocks(area: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    (0..)
        .step_by(BLOCK)
        .zip(area.chunks_exact(BLOCK))
        .filter(|(_, b)| is_block(b))
}

/// The slots of `block`, at offset `at`, that hold something.
fn slots(at: usize, block: &[u8]) -> impl Iterator<Item = Slot> {
    let first = at.saturating_add(HEADER);
    (first..)
        .step_by(SLOT)
        .zip(block.get(HEADER..).unwrap_or_default().chunks_exact(SLOT))
        .take(usize::from(SLOTS))
        .filter_map(|(at, s)| {
            Some(Slot {
                at,
                status: be_u16(s, 0).filter(|s| *s != FREE)?,
                sector: be_u32(s, 4)?,
            })
        })
}

/// A sector store, its live sectors found.
#[derive(Clone, Debug)]
pub struct Store<'a> {
    area: &'a [u8],
    blocks: Vec<Block>,
    live: BTreeMap<u32, Slot>,
    twice: BTreeSet<u32>,
    changing: usize,
}

impl<'a> Store<'a> {
    /// The store in `area`, a range of flash starting at a block's boundary: `None` when no sector in it is live.
    #[must_use]
    pub fn read(area: &'a [u8]) -> Option<Store<'a>> {
        // the blocks still being filled, and those set aside for a clean-up
        let mut filling: BTreeSet<usize> = BTreeSet::new();
        let mut aside: BTreeSet<usize> = BTreeSet::new();
        let mut copies: Vec<Slot> = Vec::new();
        let mut changing = 0usize;
        for (at, block) in blocks(area) {
            if be_u16(block, 4)? == SET_ASIDE {
                aside.insert(at);
            }
            let mut held = 0u16;
            for s in slots(at, block) {
                held = held.saturating_add(1);
                changing = changing.saturating_add(usize::from(matches!(s.status, WRITING | REPLACED)));
                if matches!(s.status, LIVE | REPLACED) && s.sector != NO_SECTOR {
                    copies.push(s);
                }
            }
            if held < SLOTS {
                filling.insert(at);
            }
        }
        let mut live: BTreeMap<u32, Slot> = BTreeMap::new();
        let mut twice = BTreeSet::new();
        for s in copies {
            let Some(other) = live.get(&s.sector) else {
                live.insert(s.sector, s);
                continue;
            };
            if s.status == LIVE && other.status == LIVE {
                twice.insert(s.sector);
            }
            let age = |s: &Slot| {
                let b = s.block();
                (s.status == LIVE, !aside.contains(&b), filling.contains(&b), s.at)
            };
            if age(&s) > age(other) {
                live.insert(s.sector, s);
            }
        }
        let used: BTreeSet<usize> = live.values().map(|s| s.at).collect();
        let found = blocks(area)
            .map(|(at, block)| {
                let held: Vec<Slot> = slots(at, block).collect();
                let count = |n: usize| u16::try_from(n).unwrap_or(SLOTS);
                let live = count(held.iter().filter(|s| s.status == LIVE || used.contains(&s.at)).count());
                let held = count(held.len());
                Some(Block {
                    at,
                    status: be_u16(block, 4)?,
                    erased: be_u16(block, 6)?,
                    live,
                    dead: held.saturating_sub(live),
                    free: SLOTS.saturating_sub(held),
                })
            })
            .collect::<Option<Vec<Block>>>()?;
        (!live.is_empty()).then_some(Store {
            area,
            blocks: found,
            live,
            twice,
            changing,
        })
    }

    /// The blocks, in the area's order.
    #[must_use]
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// The copies in use, by their sectors.
    pub fn live(&self) -> impl Iterator<Item = &Slot> {
        self.live.values()
    }

    /// The sectors there are two live copies of.
    #[must_use]
    pub const fn twice(&self) -> &BTreeSet<u32> {
        &self.twice
    }

    /// How many slots a replacement is under way in: copies being written, and those they replace. None in a store at rest.
    #[must_use]
    pub const fn changing(&self) -> usize {
        self.changing
    }

    /// The copy of `sector` in use.
    #[must_use]
    pub fn slot(&self, sector: u32) -> Option<&Slot> {
        self.live.get(&sector)
    }

    /// The volume the sectors make, in order, up to the last in use; a sector with no copy in use is zeros. A store holds
    /// no more sectors than it has slots, so one numbered past that is left out.
    #[must_use]
    pub fn volume(&self) -> Vec<u8> {
        let most = self.blocks.len().saturating_mul(usize::from(SLOTS));
        let within = |s: &u32| usize::try_from(*s).is_ok_and(|s| s < most);
        let sectors = self
            .live
            .keys()
            .rfind(|s| within(s))
            .and_then(|s| usize::try_from(s.saturating_add(1)).ok())
            .unwrap_or(0);
        let mut out = alloc::vec![0; sectors.saturating_mul(SECTOR)];
        for (to, sector) in out.chunks_exact_mut(SECTOR).zip(0u32..) {
            if let Some(from) = self.slot(sector).and_then(|s| self.bytes(s)) {
                to.copy_from_slice(from);
            }
        }
        out
    }

    /// The copies no longer in use, in the area's order.
    pub fn dead(&self) -> impl Iterator<Item = Slot> {
        blocks(self.area)
            .flat_map(|(at, block)| slots(at, block))
            .filter(|s| !matches!(s.status, LIVE | WRITING) && self.slot(s.sector) != Some(s))
    }

    /// The copies of each sector that are not in use, the newest first as far as the blocks tell: where their bytes are in the
    /// area. The blocks still being filled have the newest, and of one block the later slots.
    #[must_use]
    pub fn older(&self) -> BTreeMap<u32, Vec<Range<usize>>> {
        let filling: BTreeSet<usize> = self.blocks.iter().filter(|b| b.free > 0).map(|b| b.at).collect();
        let mut dead: Vec<Slot> = self.dead().filter(|s| s.sector != NO_SECTOR).collect();
        dead.sort_by_key(|s| (filling.contains(&s.block()), s.at));
        let mut out: BTreeMap<u32, Vec<Range<usize>>> = BTreeMap::new();
        for s in dead.iter().rev() {
            out.entry(s.sector).or_default().push(s.data());
        }
        out
    }

    /// The sector's bytes in `slot`, whatever its status.
    #[must_use]
    pub fn bytes(&self, slot: &Slot) -> Option<&'a [u8]> {
        self.area.get(slot.data())
    }
}
