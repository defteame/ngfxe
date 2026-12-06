// SPDX-License-Identifier: MPL-2.0

//! The block at `0x0C349000` on TIKU's die, `0xC20` bytes beside the 2G body, which no group of Nokia's register
//! database names \[C:fw\]; the module is named by its address.
//!
//! Its place is the UPP's `CDMA` block's offset in the 2G body (the DSP's Viterbi decoder there,
//! `ngfxe_ip_upp::cdma`), and the register tool's CDMA groups sit one page higher. The documents put an EDGE modem
//! block on the die, and this is its likeliest place \[S\]. The 6230's 05.50 names it only in its tables of blocks (the
//! register-block table and a second list of block bases), never in a literal its code loads \[C:fw\].
//!
//! The model is a store of 1,552 16-bit cells, each keeping what is written, with reads and writes counted. An access
//! reaches the cell at `off / 2` whatever its width, its value the low 16 bits, as the register tables index
//! (`ngfxe_emu_bus::RegTable`), so no byte order is assumed. The reset values are 0 \[U\].

use ngfxe_emu_bus::{Device, Fidelity, Rung};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};
use ngfxe_emu_state::Visit;

/// The block's base on TIKU's die \[C:fw\].
pub const BASE: u32 = 0x0C34_9000;
/// Its window \[C:fw\].
pub const SIZE: u32 = 0xC20;
/// Its 16-bit cells.
pub const CELLS: usize = (SIZE / 2) as usize;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf (`tiku.c349` on TIKU's node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("c349", STATE_VERSION);

/// The block. Its fields are its section's, in order.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct C349 {
    /// The cells, by offset / 2.
    #[state]
    pub cell: [u16; CELLS],
    /// Reads.
    #[state]
    pub n_rd: u64,
    /// Writes.
    #[state]
    pub n_wr: u64,
    /// Accesses past the window (answered 0, dropped).
    #[state]
    pub n_past: u64,
}

impl Default for C349 {
    fn default() -> Self {
        C349::new()
    }
}

impl C349 {
    /// The block at its reset.
    #[must_use]
    pub const fn new() -> C349 {
        C349 {
            cell: [0; CELLS],
            n_rd: 0,
            n_wr: 0,
            n_past: 0,
        }
    }

    /// The cell at `off`; 0 past the window.
    #[must_use]
    pub const fn cell(&self, off: u32) -> u16 {
        if off < SIZE { self.cell[(off / 2) as usize] } else { 0 }
    }

    /// The reset: every cell 0, the counts kept.
    pub fn reset_state(&mut self) {
        self.cell = [0; CELLS];
    }
}

impl Device for C349 {
    const FIDELITY: Fidelity = Fidelity {
        device: "c349",
        rung: Rung::L0,
        target: Rung::L1,
    };

    fn read(&mut self, a: &Access, _: &mut Effects) -> u32 {
        if a.off >= SIZE {
            self.n_past = self.n_past.wrapping_add(1);
            return 0;
        }
        self.n_rd = self.n_rd.wrapping_add(1);
        u32::from(self.cell(a.off))
    }

    fn write(&mut self, a: &Access, v: u32, _: &mut Effects) {
        let Some(c) = self.cell.get_mut((a.off / 2) as usize) else {
            self.n_past = self.n_past.wrapping_add(1);
            return;
        };
        self.n_wr = self.n_wr.wrapping_add(1);
        *c = v as u16;
    }

    /// Side-effect free: a cell; 0 past the window.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(u32::from(self.cell(off)))
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reset_state();
    }
}
