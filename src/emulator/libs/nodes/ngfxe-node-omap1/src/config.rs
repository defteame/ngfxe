// SPDX-License-Identifier: MPL-2.0

//! What an OMAP1 node is built from beside the board's facts. Nothing here names a product.

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_emu_instruments::knobs::RunKnobs;

/// What a loader leaves for the MPU: bytes in its memories and the registers it enters with.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Start {
    /// Bytes and the physical address each piece lies at, in the SDRAM or another memory of the chip.
    pub pieces: Vec<(u32, Box<[u8]>)>,
    /// Where the MPU enters, in ARM state, the MMU off.
    pub entry: u32,
    /// Registers at the entry, r0 to r14, by number; the others as a reset leaves them.
    pub regs: Vec<(u8, u32)>,
    /// It stands in the boot device's place: each reset of the chip makes it again. Otherwise something has run before
    /// it that is not at hand, and a reset stops the run in words.
    pub at_reset: bool,
}

/// The node's options.
#[derive(Clone, Debug, Default)]
pub struct Omap1Options {
    /// The run's knobs every node crate takes.
    pub run: RunKnobs,
    /// A start past the boot device; `None`: with the loader in the board's DiskOnChip ([`crate::boot`]), on a board
    /// without one out of reset at [`crate::ENTRY`].
    pub start: Option<Start>,
    /// The node by itself, its board's links to the other node left out: nothing holds it in reset, nothing hears it.
    /// So a medium is laid ([`crate::flash_host`]).
    pub alone: bool,
}
