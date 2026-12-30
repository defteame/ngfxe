// SPDX-License-Identifier: MPL-2.0

//! The volumes on a DiskOnChip, read from its cells alone, by what its maker's software writes there.
//!
//! \[C:run: read off chips the flash loaders of the 9500 and the 7710 laid from their packages: by these rules the
//! packages' images come back whole, and so does the drive the phones keep their files on\]
//!
//! **Units and sectors.** A unit is a block of each plane, so [`SECTORS`] sectors, the even ones on the first plane.
//! Beside a sector in use stand its number in the unit and [`IN_USE`]; beside a unit's first cell also the unit's
//! number in its volume and the unit it goes on from, counted from the volume's first, or `0xFFFF`. A volume's unit is
//! then a chain: a sector is in the newest unit of it that holds one of its number, in the last such cell, as cells are
//! written in their order. One that no cell holds was never written, and the phone reads it as zeros
//! \[C:run: a 9500 whose file table had such a sector took its 256 entries as free\].
//!
//! **The volumes.** One of a floor's first units starts with [`TABLE`] and names two volumes, each with its units and
//! with its first and its last one, counted over the chip. One that goes on on the next floor has no last unit in its
//! floor's row, and no first one in the next floor's.
//!
//! One volume holds the images the phone starts ([`crate::images`]), another is the [`drive`] it keeps its files on.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use ngfxe_bytes::endian::{le_u16, le_u32};

use crate::disk::{self, Disk, DiskError, ERASED, FLOOR};
use crate::images;

/// A sector's bytes: a page of the chip without its spare ones.
pub const SECTOR: usize = 512;
/// A unit's sectors.
pub const SECTORS: usize = 128;
/// A unit's bytes.
pub const UNIT: usize = SECTORS * SECTOR;
/// A floor's units.
pub const UNITS: u32 = FLOOR / 2;
/// What stands beside a sector in use, after its number.
pub const IN_USE: u8 = 0xB8;
/// The page that names a floor's volumes starts so.
pub const TABLE: &[u8] = b"CNAND\0";
/// Where in it a volume's row starts.
pub const ROWS: [usize; 2] = [0x3C, 0x74];

/// What the phone reads of a sector never written.
const NEVER_WRITTEN: u8 = 0;
/// A page with its spare bytes.
const CELL: usize = SECTOR + 16;
/// A sector's number in its unit, of the byte beside it.
const NUMBER: u8 = 0x7F;

/// Whether `bytes` begin with the boot sector of a drive: a jump, and the signature at the sector's end.
#[must_use]
pub fn is_boot_sector(bytes: &[u8]) -> bool {
    matches!(bytes.first(), Some(0xE9 | 0xEB)) && le_u16(bytes, SECTOR - 2) == Some(0xAA55)
}

/// The drive the phone keeps its files on, as the phone sees it: the volume of `disk` that begins with a boot sector,
/// up to its last unit in use. Where the phone has not made it yet, one erased unit.
#[must_use]
pub fn drive(disk: &Disk) -> Vec<u8> {
    let volumes = volumes(disk);
    let drive = volumes.iter().find(|v| is_boot_sector(&v.read(0, SECTOR)));
    drive.map_or_else(|| alloc::vec![ERASED; UNIT], Volume::bytes)
}

/// The memory a phone keeps its files in, by the two files it is kept as: the drive of a DiskOnChip where `beside` is
/// one's contents, else the NOR and what lies `beside` it, one after the other. A DiskOnChip's volume of the images the
/// phone starts from ([`images::volume`]), where it has one, is given to `images` before.
///
/// # Errors
/// [`DiskError`]: the DiskOnChip's contents do not read.
pub fn files_in(mut nor: Vec<u8>, mut beside: Vec<u8>, images: impl FnOnce(&Volume<'_>)) -> Result<Vec<u8>, DiskError> {
    if disk::is_chip(&beside, beside.len() as u64) {
        let disk = Disk::open(&beside)?;
        drop(beside);
        if let Some(v) = images::volume(&disk) {
            images(&v);
        }
        return Ok(drive(&disk));
    }
    nor.append(&mut beside);
    Ok(nor)
}

/// Cell `n` of unit `unit`: its sector and what stands beside it; `None` where its block is erased.
fn cell(disk: &Disk, unit: u32, n: usize) -> Option<(&[u8], &[u8])> {
    let plane = u32::from(n & 1 != 0);
    let block = disk.block(unit.checked_mul(2)?.checked_add(plane)?)?;
    let at = (n >> 1).checked_mul(CELL)?;
    block.get(at..at.checked_add(CELL)?)?.split_at_checked(SECTOR)
}

/// What stands beside a unit's first cell.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
struct Unit {
    /// The unit's number in its volume.
    number: u16,
    /// The unit it goes on from, counted from the volume's first.
    before: u16,
}

/// Where a sector is: the unit, from the volume's first, and the cell.
type Place = Option<(u32, usize)>;

/// A volume of the chip `disk`.
#[derive(Clone, Debug)]
pub struct Volume<'a> {
    disk: &'a Disk,
    /// Its first unit.
    first: u32,
    /// Its units; `None`: not in use.
    units: Vec<Option<Unit>>,
    /// Those of each number, in the chip's order.
    chains: BTreeMap<u16, Vec<u32>>,
}

/// The volumes the tables of `disk` name, in the tables' order; none on a chip that is not formatted.
#[must_use]
pub fn volumes(disk: &Disk) -> Vec<Volume<'_>> {
    let units = disk.blocks() >> 1;
    let mut found = Vec::new();
    // the first unit of one that goes on on the next floor
    let mut open = None;
    for floor in (0..units).step_by(UNITS as usize) {
        let table = (floor..floor.saturating_add(UNITS))
            .filter_map(|u| Some(cell(disk, u, 0)?.0))
            .find(|t| t.starts_with(TABLE));
        let before = open.take();
        for row in table
            .iter()
            .flat_map(|t| ROWS.map(|at| t.get(at..).unwrap_or_default()))
        {
            let word = |at| le_u32(row, at).unwrap_or(0);
            let (count, first, last) = (word(0), word(0x14), word(0x18));
            // a row not used is blank
            if count == 0 {
                continue;
            }
            match (first, last) {
                (1.., 0) => open = Some(first),
                (0, 1..) if floor > 0 => found.extend(before.map(|b| (b, last))),
                _ => found.push((first, last)),
            }
        }
    }
    found.retain(|(first, last)| first <= last && *last < units);
    found
        .into_iter()
        .map(|(first, last)| Volume::of(disk, first, last))
        .collect()
}

impl<'a> Volume<'a> {
    fn of(disk: &'a Disk, first: u32, last: u32) -> Volume<'a> {
        let unit = |u| {
            let (_, beside) = cell(disk, u, 0)?;
            (beside.get(1) == Some(&IN_USE)).then_some(Unit {
                number: le_u16(beside, 2)?,
                before: le_u16(beside, 4)?,
            })
        };
        let units: Vec<Option<Unit>> = (first..=last).map(unit).collect();
        let mut chains: BTreeMap<u16, Vec<u32>> = BTreeMap::new();
        for (u, unit) in (0u32..).zip(&units) {
            // a number past the volume's end is none of it
            if let Some(unit) = unit.filter(|unit| usize::from(unit.number) < units.len()) {
                chains.entry(unit.number).or_default().push(u);
            }
        }
        Volume {
            disk,
            first,
            units,
            chains,
        }
    }

    /// How many units it has up to the last one in use: nothing was written in the rest of it.
    #[must_use]
    pub fn units(&self) -> u32 {
        let last = self.chains.last_key_value();
        last.map_or(0, |(n, _)| u32::from(*n).saturating_add(1))
    }

    /// The unit that unit `u` goes on from, where that is one of the same number.
    fn before(&self, u: u32) -> Option<u32> {
        let unit = |u: u32| self.units.get(u as usize).copied().flatten();
        let its = unit(u)?;
        let before = u32::from(its.before);
        (unit(before)?.number == its.number).then_some(before)
    }

    /// Where each sector of the volume's unit `number` lies.
    fn sectors(&self, number: u16) -> Vec<Place> {
        let mut at = alloc::vec![None; SECTORS];
        let chain = self.chains.get(&number).map(Vec::as_slice).unwrap_or_default();
        // the newest is the one no other goes on from
        let newest = chain
            .iter()
            .find(|u| chain.iter().all(|other| self.before(*other) != Some(**u)));
        let mut next = newest.copied();
        for _ in chain {
            let Some(u) = next else { break };
            // of a sector written twice in one unit the later cell counts, and a newer unit's before an older one's
            for n in (0..SECTORS).rev() {
                let Some((_, [sector, IN_USE, ..])) = cell(self.disk, self.first.saturating_add(u), n) else {
                    continue;
                };
                if let Some(slot) = at.get_mut(usize::from(sector & NUMBER)) {
                    slot.get_or_insert((u, n));
                }
            }
            next = self.before(u);
        }
        at
    }

    /// The volume's unit `number`, [`UNIT`] bytes; a sector never written reads as zeros.
    #[must_use]
    pub fn unit(&self, number: u16) -> Vec<u8> {
        let mut out = Vec::with_capacity(UNIT);
        for place in self.sectors(number) {
            match place.and_then(|(u, n)| cell(self.disk, self.first.saturating_add(u), n)) {
                Some((sector, _)) => out.extend_from_slice(sector),
                None => out.resize(out.len().saturating_add(SECTOR), NEVER_WRITTEN),
            }
        }
        out
    }

    /// Its bytes, up to the end of its last unit in use.
    #[must_use]
    pub fn bytes(&self) -> Vec<u8> {
        self.read(0, (self.units() as usize).saturating_mul(UNIT))
    }

    /// The `len` bytes from the byte `at` on, no more than the volume has units for; a sector never written reads as
    /// zeros, and so does what is past the volume's end.
    #[must_use]
    pub fn read(&self, at: usize, len: usize) -> Vec<u8> {
        let len = len.min(self.units.len().saturating_mul(UNIT));
        let mut out = Vec::with_capacity(len);
        let mut at = at;
        while let left @ 1.. = len.saturating_sub(out.len()) {
            let (number, from) = (at / UNIT, at % UNIT);
            let unit = u16::try_from(number).map(|n| self.unit(n)).unwrap_or_default();
            let there = unit.get(from..).unwrap_or_default();
            if there.is_empty() {
                out.resize(len, NEVER_WRITTEN);
                break;
            }
            out.extend_from_slice(there.get(..left).unwrap_or(there));
            at = at.saturating_add(there.len());
        }
        out
    }
}
