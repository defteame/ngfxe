// SPDX-License-Identifier: MPL-2.0

//! SDRAM: a die behind the SoC's memory controller, which a node maps as a plain store. The region is exactly the
//! die's size, so nothing aliases inside it and an access past it is unmapped (the bus's fault path, never a wrap onto
//! the die's start). TIKU's is a 64 Mbit (4M × 16) die on its own bus: 8 MiB at the controller's base, the MMU's
//! section table in its first 16 KiB (the 6230's board, `ngfxe-parts`' `SDRAM_4347039`).
//!
//! The die is storage-exact and nothing else: once the controller has set it up, no firmware can tell an SDRAM cell
//! from an SRAM cell. Refresh, timing, the chip select and the mode register belong to the controller's model. A
//! powered-up die holds zeros here \[S\]: no firmware read reaches a cell before its own write (the C runtime zeroes or
//! copies every byte it uses).

use ngfxe_emu_bus::{Backing, Region, Stores, kind};
use ngfxe_emu_core::StoreId;

/// An SDRAM die: its name in diagnostics and its size in bytes.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Sdram {
    /// The store's and the region's name.
    pub name: &'static str,
    /// The die's size in bytes.
    pub bytes: u32,
}

impl Sdram {
    /// A die of `bytes`.
    #[must_use]
    pub const fn new(name: &'static str, bytes: u32) -> Sdram {
        Sdram { name, bytes }
    }

    /// Adds the die's store to the node's: exactly its bytes, zeroed.
    pub fn add_store(&self, stores: &mut Stores) -> StoreId {
        stores.add_zeroed(self.name, self.bytes as usize)
    }

    /// The die's region at `base`: RAM, every width, writable, exactly the die's size, backed by `store` from its first
    /// byte, and executable where `exec_ok` (the view refuses an executable region that is not a power of two aligned
    /// to its size).
    #[must_use]
    pub const fn region(&self, base: u32, store: StoreId, exec_ok: bool) -> Region {
        Region {
            exec_ok,
            backing: Some(Backing { store, offset: 0 }),
            ..Region::new(self.name, base, self.bytes, kind::RAM)
        }
    }
}
