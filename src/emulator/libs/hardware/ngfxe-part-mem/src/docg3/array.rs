// SPDX-License-Identifier: MPL-2.0

//! The flash array: its blocks, each held only while something is programmed in it, and their erase counts. An erased
//! block takes no memory, so a chip of 128 MB costs what is written to it.
//!
//! The array also has the chip as the phone was made with it, and shares each block with it until the phone writes there
//! ([`ngfxe_card::disk::Disk`]). A snapshot holds the blocks that differ from that chip and its name, so it loads on a
//! phone made with the same chip alone, whatever that phone wrote since.

use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_bytes::{IoError, ReadAt};
use ngfxe_card::disk::{self, Disk, DiskError};
use ngfxe_emu_core::{ResultCode, Skip, Visit, Visitor};

/// A page's data bytes.
pub const PAGE: usize = 512;
/// A page's spare bytes: 7 of information, their Hamming byte, 7 of BCH parity and one unused.
pub const SPARE: usize = 16;
/// A page in the array.
pub const CELL: usize = PAGE + SPARE;
/// A block's pages.
pub const PAGES: usize = 64;
/// A floor's blocks: 1,024 on each of its two planes, the block number's lowest bit its plane.
pub const BLOCKS: usize = disk::FLOOR as usize;
/// An erased byte.
pub const ERASED: u8 = disk::ERASED;

/// A block's bytes.
const BLOCK: usize = PAGES * CELL;
const _: () = assert!(BLOCK == disk::BLOCK, "a block of the array is one of the file's");

/// The `docg3-array` section's version.
pub const STATE_VERSION: u32 = 1;
/// The section the node saves the array in.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("docg3-array", STATE_VERSION);

/// The array of one chip: its floors' blocks one after another. Two arrays are equal that were made the same, hold the
/// same and were erased as often. The default is no chip's: what stands where one is taken out.
#[derive(Clone, Debug, Default)]
pub struct Array {
    disk: Disk,
    /// How often each block was erased.
    erases: Vec<u32>,
    /// How many changes the blocks took, for the host ([`Array::changes`]).
    changes: u64,
}

impl PartialEq for Array {
    fn eq(&self, other: &Array) -> bool {
        self.disk == other.disk && self.erases == other.erases
    }
}

impl Eq for Array {}

impl Array {
    /// An erased array of `floors` floors, one or two.
    ///
    /// # Panics
    ///
    /// For another count of floors: a build fact.
    #[must_use]
    pub fn new(floors: u8) -> Array {
        let disk = Disk::erased(u32::from(floors) * disk::FLOOR).expect("a chip of one floor or two");
        Array {
            erases: vec![0; disk.blocks() as usize],
            disk,
            changes: 0,
        }
    }

    /// Its pages.
    #[must_use]
    pub fn pages(&self) -> usize {
        self.disk.blocks() as usize * PAGES
    }

    /// The blocks that hold something.
    #[must_use]
    pub fn held(&self) -> usize {
        (0..self.disk.blocks())
            .filter(|n| self.disk.block(*n).is_some())
            .count()
    }

    /// Page `page` into `out`, [`CELL`] bytes; one past the array reads as erased.
    pub fn read(&self, page: usize, out: &mut [u8]) {
        match self.disk.block((page / PAGES) as u32) {
            Some(b) => out.copy_from_slice(&b[page % PAGES * CELL..][..CELL]),
            None => out.fill(ERASED),
        }
    }

    /// Programs `cell` into page `page`: a bit falls, never rises. `false` past the array.
    pub fn program(&mut self, page: usize, cell: &[u8]) -> bool {
        if page >= self.pages() {
            return false;
        }
        if cell.iter().all(|b| *b == ERASED) {
            return true;
        }
        let Some(block) = self.disk.block_mut((page / PAGES) as u32) else {
            return false;
        };
        for (c, b) in block[page % PAGES * CELL..][..CELL].iter_mut().zip(cell) {
            *c &= *b;
        }
        self.changes += 1;
        true
    }

    /// Erases block `block` and counts it. `false` past the array.
    pub fn erase(&mut self, block: usize) -> bool {
        let Some(n) = self.erases.get_mut(block) else {
            return false;
        };
        *n = n.saturating_add(1);
        if self.disk.block(block as u32).is_some() {
            self.disk.lay(block as u32, None);
            self.changes += 1;
        }
        true
    }

    /// Lays the chip in `medium`, its file or its raw contents, its blocks counted as never erased.
    ///
    /// # Errors
    /// [`DiskError`], also for a chip of another size, and nothing is laid.
    pub fn lay(&mut self, medium: &[u8]) -> Result<(), DiskError> {
        let own = self.disk.len();
        let disk = match Disk::open(medium) {
            Ok(d) if d.len() != own => return Err(DiskError::Other(d.len(), own)),
            Err(DiskError::Size(n)) => return Err(DiskError::Other(n, own)),
            read => read?,
        };
        self.disk = disk;
        self.erases.fill(0);
        self.changes += 1;
        Ok(())
    }

    /// The chip as it is now, beside the one the phone was made with. It shares its blocks with the array until that
    /// writes them.
    #[must_use]
    pub fn disk(&self) -> &Disk {
        &self.disk
    }

    /// A number that is another after each change of the blocks. It counts nothing a chip does, and no snapshot holds it.
    #[must_use]
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// How often block `block` was erased.
    #[must_use]
    pub fn erases(&self, block: usize) -> u32 {
        self.erases.get(block).copied().unwrap_or(0)
    }
}

/// The name of the chip that a `docg3-array` section was saved on a phone made with ([`Disk::made`]), read without a
/// machine: it lies behind the blocks' count. The section is a file's: any bytes are taken.
#[must_use]
pub fn made_in(section: &[u8]) -> Option<u64> {
    Some(u64::from_le_bytes(*section.get(8..)?.first_chunk()?))
}

/// The chip a `docg3-array` section holds, read without a machine: `made`, the file of a chip made the same, with the
/// section's blocks in place of what that one holds now. The section is a file's: any bytes are taken.
///
/// # Errors
/// In words: `made` is no chip's file, or another chip's; the section is cut short or holds what no save writes.
pub fn disk_of(section: &[u8], made: &[u8]) -> Result<Disk, String> {
    let disk = Disk::open(made).map_err(|e| e.to_string())?;
    if made_in(section) != Some(disk.made()) {
        return Err(String::from("it was not taken on a phone made with this DiskOnChip"));
    }
    let mut array = Array {
        erases: vec![0; disk.blocks() as usize],
        disk,
        changes: 0,
    };
    ngfxe_emu_state::load(SECTION.name, &mut array, section).map_err(|e| e.why)?;
    Ok(array.disk)
}

/// The array as a medium: its cells one after another.
impl ReadAt for Array {
    fn len(&self) -> u64 {
        self.disk.len()
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        self.disk.read_at(off, buf)
    }
}

/// The array as a snapshot section: its blocks' count, the name of the chip the phone was made with, each block's erase
/// count, and the blocks that differ from that chip, in their order: each one's number, whether it holds something, and
/// its bytes where it does. A load on another chip is refused and changes nothing.
impl Visit for Array {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("array.blocks");
        v.fact(u64::from(self.disk.blocks()), "a flash array's blocks");
        v.field("array.made");
        v.same_u64(self.disk.made(), "the DiskOnChip the phone was made with");
        v.skip(Skip::Derived); // changes
        if !v.ok() {
            return;
        }
        v.field("array.erases");
        v.u32s(&mut self.erases);
        if v.loading() {
            self.load(v);
        } else {
            self.save(v);
        }
    }
}

impl Array {
    /// The blocks that differ, saved.
    fn save(&self, v: &mut dyn Visitor) {
        let differ: Vec<u32> = self.disk.written().collect();
        v.field("array.differ");
        v.u32(&mut (differ.len() as u32));
        for mut n in differ {
            v.field("array.block");
            v.u32(&mut n);
            // a copy: a host may share the block
            let mut block = self.disk.block(n).map(<[u8]>::to_vec);
            v.field("array.held");
            v.bool(&mut block.is_some());
            if let Some(b) = &mut block {
                v.field("array.cells");
                v.bytes(b);
            }
        }
    }

    /// The chip as made, with the blocks a snapshot holds over it.
    fn load(&mut self, v: &mut dyn Visitor) {
        let mut differ = 0;
        v.field("array.differ");
        v.u32(&mut differ);
        if !v.ok() {
            return;
        }
        self.disk.undo();
        self.changes += 1;
        let mut next = 0;
        let mut cells = vec![0; BLOCK];
        for _ in 0..differ {
            let (mut n, mut held) = (0, false);
            v.field("array.block");
            v.u32(&mut n);
            v.field("array.held");
            v.bool(&mut held);
            if held {
                v.field("array.cells");
                v.bytes(&mut cells);
            }
            if !v.ok() {
                return;
            }
            if n < next || !self.disk.lay(n, held.then_some(&cells[..])) {
                v.fail(
                    ResultCode::ErrFormat,
                    format!("a flash array's block {n} out of its place"),
                );
                return;
            }
            next = n + 1;
        }
    }
}
