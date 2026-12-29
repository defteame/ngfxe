// SPDX-License-Identifier: MPL-2.0

//! The flash array: its blocks, each held only while something is programmed in it, and their erase counts. An erased
//! block takes no memory and one flag in a snapshot, so a chip of 128 MB costs what is written to it.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_bytes::{IoError, ReadAt};
use ngfxe_emu_core::{Visit, Visitor};

/// A page's data bytes.
pub const PAGE: usize = 512;
/// A page's spare bytes: 7 of information, their Hamming byte, 7 of BCH parity and one unused.
pub const SPARE: usize = 16;
/// A page in the array.
pub const CELL: usize = PAGE + SPARE;
/// A block's pages.
pub const PAGES: usize = 64;
/// A floor's blocks: 1,024 on each of its two planes, the block number's lowest bit its plane.
pub const BLOCKS: usize = 2048;
/// An erased byte.
pub const ERASED: u8 = 0xFF;

/// A block's bytes.
const BLOCK: usize = PAGES * CELL;

/// The `docg3-array` section's version.
pub const STATE_VERSION: u32 = 1;
/// The section the node saves the array in.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("docg3-array", STATE_VERSION);

/// The array of one chip: its floors' blocks one after another. The default is no chip's: what stands where one is
/// taken out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Array {
    blocks: Vec<Option<Box<[u8]>>>,
    /// How often each block was erased.
    erases: Vec<u32>,
}

impl Array {
    /// An erased array of `floors` floors.
    #[must_use]
    pub fn new(floors: u8) -> Array {
        let n = usize::from(floors) * BLOCKS;
        Array {
            blocks: vec![None; n],
            erases: vec![0; n],
        }
    }

    /// Its pages.
    #[must_use]
    pub fn pages(&self) -> usize {
        self.blocks.len() * PAGES
    }

    /// The blocks that hold something.
    #[must_use]
    pub fn held(&self) -> usize {
        self.blocks.iter().filter(|b| b.is_some()).count()
    }

    /// Page `page` into `out`, [`CELL`] bytes; one past the array reads as erased.
    pub fn read(&self, page: usize, out: &mut [u8]) {
        match self.blocks.get(page / PAGES).and_then(Option::as_deref) {
            Some(b) => out.copy_from_slice(&b[page % PAGES * CELL..][..CELL]),
            None => out.fill(ERASED),
        }
    }

    /// Programs `cell` into page `page`: a bit falls, never rises. `false` past the array.
    pub fn program(&mut self, page: usize, cell: &[u8]) -> bool {
        let Some(slot) = self.blocks.get_mut(page / PAGES) else {
            return false;
        };
        if cell.iter().all(|b| *b == ERASED) {
            return true;
        }
        let block = slot.get_or_insert_with(|| vec![ERASED; BLOCK].into_boxed_slice());
        for (c, b) in block[page % PAGES * CELL..][..CELL].iter_mut().zip(cell) {
            *c &= *b;
        }
        true
    }

    /// Erases block `block` and counts it. `false` past the array.
    pub fn erase(&mut self, block: usize) -> bool {
        let (Some(slot), Some(n)) = (self.blocks.get_mut(block), self.erases.get_mut(block)) else {
            return false;
        };
        *slot = None;
        *n = n.saturating_add(1);
        true
    }

    /// Lays a medium, the array's cells one after another, its blocks counted as never erased. `false`, and nothing
    /// laid, for one of another size.
    #[must_use]
    pub fn lay(&mut self, medium: &[u8]) -> bool {
        if medium.len() != self.blocks.len() * BLOCK {
            return false;
        }
        for (slot, bytes) in self.blocks.iter_mut().zip(medium.chunks_exact(BLOCK)) {
            *slot = bytes.iter().any(|b| *b != ERASED).then(|| bytes.into());
        }
        self.erases.fill(0);
        true
    }

    /// How often block `block` was erased.
    #[must_use]
    pub fn erases(&self, block: usize) -> u32 {
        self.erases.get(block).copied().unwrap_or(0)
    }
}

/// The array as a medium: its cells one after another.
impl ReadAt for Array {
    fn len(&self) -> u64 {
        (self.blocks.len() * BLOCK) as u64
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        let Some(slot) = usize::try_from(off).ok().and_then(|o| self.blocks.get(o / BLOCK)) else {
            return Ok(0);
        };
        let at = off as usize % BLOCK;
        let n = buf.len().min(BLOCK - at);
        match slot {
            Some(b) => buf[..n].copy_from_slice(&b[at..at + n]),
            None => buf[..n].fill(ERASED),
        }
        Ok(n)
    }
}

/// The array as a snapshot section: its blocks' count, each block's erase count and whether it holds something, and the
/// bytes of those that do.
impl Visit for Array {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("array.blocks");
        v.fact(self.blocks.len() as u64, "a flash array's blocks");
        v.field("array.erases");
        v.u32s(&mut self.erases);
        for slot in &mut self.blocks {
            if !v.ok() {
                return;
            }
            let mut held = slot.is_some();
            v.field("array.held");
            v.bool(&mut held);
            if !held {
                *slot = None;
                continue;
            }
            v.field("array.block");
            v.bytes(slot.get_or_insert_with(|| vec![ERASED; BLOCK].into_boxed_slice()));
        }
    }
}
