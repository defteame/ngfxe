// SPDX-License-Identifier: MPL-2.0

//! TIKU's STI, a block with its own section. On TIKU, STI lies at `0x0C305400` and the latch
//! ([`crate::reset_latch::ResetLatch`]) sits behind the CTSI's port \[C:fw\]; on the UPP, STI's window saves with the
//! reset latch's ([`crate::resetpath`]). The UPP's [`Sti`](super::Sti) has no field or branch for TIKU, so its layout
//! and code are the 6220's.
//!
//! [`TikuSti`] has 13 halfwords where the UPP's has 11, with the register tool's names (its device "TikuEdge v1.1")
//! \[C\]. It is store-and-return, counted, with bit 8 of `+0x0000` driven by the model as on the UPP; `STITestport` and
//! `STIRxDLLR`, the two past the UPP's window, are stores \[S\]. It has no DSP side.

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};
use ngfxe_emu_state::Visit;

use super::{STI_STATUS, status_of};

/// TIKU's window: 13 halfwords.
pub const STI_SIZE: u32 = 0x1A;
/// Its halfword slots.
pub const SLOTS: usize = (STI_SIZE / 2) as usize;

/// TIKU's STI. Its fields are its section, in order.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
#[schema(prefix = "s->")]
pub struct TikuSti {
    /// Store-and-return backing for the window.
    #[state]
    pub store: [u16; SLOTS],
    /// What bit 8 of `+0x0000` reads (a board fact; set by default).
    #[fact("what bit 8 of TIKU's STI reads")]
    pub bit8: bool,
    /// Reads of `+0x0000` (the poll).
    #[state]
    pub n_sti_reads: u64,
    /// Reads of every other offset.
    #[state]
    pub n_sti_reads_other: u64,
    /// Writes.
    #[state]
    pub n_sti_writes: u64,
}

/// STI's section's version.
pub const STATE_VERSION: u32 = 1;
/// The section leaf (`tiku.sti` on TIKU's node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("sti", STATE_VERSION);

regs! {
    /// TIKU's STI: the register tool's 13 names; one table for every master.
    pub const STI_REGS: RegTable<TikuSti> = "sti" {
        0x0000 STICR0      L1 off rw(TikuSti::status_rd, TikuSti::status_wr);
        0x0002 STITER0     L0 off rw(TikuSti::rd_other, TikuSti::wr_other);
        0x0004 STITER1     L0 off rw(TikuSti::rd_other, TikuSti::wr_other);
        0x0006 STIDBWR     L0 off rw(TikuSti::rd_other, TikuSti::wr_other);
        0x0008 STIRBSR     L0 off rw(TikuSti::rd_other, TikuSti::wr_other);
        0x000A STIDOAR     L0 off rw(TikuSti::rd_other, TikuSti::wr_other);
        0x000C STIDODR     L0 off rw(TikuSti::rd_other, TikuSti::wr_other);
        0x000E STIURXDRR   L0 off r(TikuSti::rd_other);
        0x0010 STIUSRR     L0 off r(TikuSti::rd_other);
        0x0012 STITxSpace  L0 off r(TikuSti::rd_other);
        0x0014 STIIOTSR    L0 off rw(TikuSti::rd_other, TikuSti::wr_other);
        0x0016 STITestport L0 off rw(TikuSti::rd_other, TikuSti::wr_other);
        0x0018 STIRxDLLR   L0 off r(TikuSti::rd_other);
    }
}

impl Default for TikuSti {
    fn default() -> Self {
        TikuSti::new()
    }
}

impl TikuSti {
    /// The window at its reset: empty, bit 8 set.
    #[must_use]
    pub const fn new() -> TikuSti {
        TikuSti {
            store: [0; SLOTS],
            bit8: true,
            n_sti_reads: 0,
            n_sti_reads_other: 0,
            n_sti_writes: 0,
        }
    }

    /// `+0x0000` as a read returns it: the stored word with bit 8 the model's.
    #[must_use]
    pub const fn status(&self) -> u16 {
        status_of(self.store[0], self.bit8)
    }

    /// Sets what bit 8 reads (a board fact).
    pub fn set_bit8(&mut self, set: bool) {
        self.bit8 = set;
    }

    /// The window and its counts to zero; bit 8 kept.
    pub fn reset_state(&mut self) {
        self.store = [0; SLOTS];
        self.n_sti_reads = 0;
        self.n_sti_reads_other = 0;
        self.n_sti_writes = 0;
    }

    fn status_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.n_sti_reads = self.n_sti_reads.wrapping_add(1);
        u32::from(self.status())
    }

    fn status_wr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.n_sti_writes = self.n_sti_writes.wrapping_add(1);
        self.store[0] = v as u16;
    }

    fn rd_other(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.n_sti_reads_other = self.n_sti_reads_other.wrapping_add(1);
        u32::from(self.store[(a.off >> 1) as usize])
    }

    fn wr_other(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.n_sti_writes = self.n_sti_writes.wrapping_add(1);
        self.store[(a.off >> 1) as usize] = v as u16;
    }
}

impl Device for TikuSti {
    // As on the UPP, nothing here needs timing.
    const FIDELITY: Fidelity = Fidelity {
        device: "sti",
        rung: Rung::L1,
        target: Rung::L1,
    };

    // Inlined, so the register table's names stay out of this crate's object and a build without TIKU keeps the UPP's
    // constants in the UPP's order.
    #[inline]
    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        STI_REGS.read(self, a, fx)
    }

    #[inline]
    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        STI_REGS.write(self, a, v, fx);
    }

    /// Side-effect free (the poll count does not move), 0 outside the window or at an odd offset.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        if off >= STI_SIZE || off & 1 != 0 {
            return Some(0);
        }
        Some(u32::from(if off == STI_STATUS {
            self.status()
        } else {
            self.store[(off >> 1) as usize]
        }))
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reset_state();
    }
}
