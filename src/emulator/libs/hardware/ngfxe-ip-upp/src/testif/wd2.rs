// SPDX-License-Identifier: MPL-2.0

//! WD2's revision of TESTIF (the 7610's die): fifteen halfword latches, `+0x00` to `+0x1C`, its connection-test lines at
//! `+0x1A` (lines 0 to 11, its bits 0 to 11) and `+0x1C` (lines 12 to 14, its bits 0 to 2), where the UPP's are at
//! `TIFCTLPC` and `TIFCTHPC` \[C:fw: 4.0421.4's `hw_st` connection table, 15 rows of a register and a mask\]. The other
//! latches are the pin functions' selects, which the kernel's drivers, the cellular software and the DSP
//! read-modify-write with halfwords \[C:fw: the register census\]; they store, and route no pin \[S\]. Both masters share
//! the latches. They read zero from reset, the part's values unread \[S\].
//!
//! The block is a rule beside the UPP's, never inside it, so the UPP's TESTIF keeps its layout and code. The self-test
//! wiring ([`crate::stwire`]) reads its lines from the UPP's latches, into which [`TestIfWd2::mirror`] copies this
//! block's lines after each store, as TIKU's node copies `FIFCTLR`. Section [`SECTION`]: the latches.

use ngfxe_emu_bus::{Device, Fidelity, Rung};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};
use ngfxe_emu_state::Visit;

use super::{TIFCTHPC, TIFCTLPC, TestIf};

/// The window: to the last register the cellular software's table names, `+0x1C` \[C:fw\].
pub const SIZE: u32 = 0x1E;
/// Halfword latches.
pub const NREGS: usize = (SIZE / 2) as usize;
/// Connection-test lines 0 to 11, bit n line n \[C:fw\].
pub const LINES_LO: u32 = 0x1A;
/// Connection-test lines 12 to 14, bit n line 12 + n \[C:fw\].
pub const LINES_HI: u32 = 0x1C;
/// The bits of [`LINES_LO`] the table names.
pub const LINES_LO_MASK: u16 = 0x0FFF;
/// The bits of [`LINES_HI`] the table names.
pub const LINES_HI_MASK: u16 = 0x0007;
/// The reset values \[S\]: zero, the part's unread.
pub const RESET: [u16; NREGS] = [0; NREGS];

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf (`testif` on the WD2 node): the latches.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("testif", STATE_VERSION);

/// WD2's TESTIF register file.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Visit)]
#[schema(prefix = "t->")]
pub struct TestIfWd2 {
    /// The fifteen latches.
    #[state]
    pub tif: [u16; NREGS],
}

impl Default for TestIfWd2 {
    fn default() -> Self {
        TestIfWd2::new()
    }
}

impl TestIfWd2 {
    /// The block at its reset values.
    #[must_use]
    pub const fn new() -> TestIfWd2 {
        TestIfWd2 { tif: RESET }
    }

    /// The latch at `off`, 0 past the window (a read and a peek alike).
    #[must_use]
    pub const fn latch(&self, off: u32) -> u16 {
        if off < SIZE { self.tif[(off / 2) as usize] } else { 0 }
    }

    /// A 16-bit write inside the window lands; anything else is dropped, as the UPP's TESTIF takes it.
    pub fn store(&mut self, off: u32, size: u8, v: u32) {
        if off < SIZE && size == 2 {
            self.tif[(off / 2) as usize] = v as u16;
        }
    }

    /// The connection-test lines as the UPP's two registers hold them: `TIFCTLPC`'s lines 0 to 11 and `TIFCTHPC`'s 12
    /// to 14, the bits the table names.
    #[must_use]
    pub const fn lines(&self) -> (u16, u16) {
        (
            self.latch(LINES_LO) & LINES_LO_MASK,
            self.latch(LINES_HI) & LINES_HI_MASK,
        )
    }

    /// Copies the lines into the UPP's latches the self-test wiring reads (`lines`).
    pub fn mirror(&self, lines: &mut TestIf) {
        let (lo, hi) = self.lines();
        lines.tif[(TIFCTLPC / 2) as usize] = lo;
        lines.tif[(TIFCTHPC / 2) as usize] = hi;
    }
}

impl Device for TestIfWd2 {
    const FIDELITY: Fidelity = Fidelity {
        device: "TESTIF",
        rung: Rung::L1,
        target: Rung::L1,
    };

    fn read(&mut self, a: &Access, _: &mut Effects) -> u32 {
        u32::from(self.latch(a.off))
    }

    fn write(&mut self, a: &Access, v: u32, _: &mut Effects) {
        self.store(a.off, a.size(), v);
    }

    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(u32::from(self.latch(off)))
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.tif = RESET;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cellular software's connection table's two registers reach the UPP's latches, masked to the bits it names;
    /// the pin functions' selects stay this block's own.
    #[test]
    fn the_lines_reach_the_upp_s_latches() {
        let mut t = TestIfWd2::new();
        let mut upp = TestIf::new();
        t.store(LINES_LO, 2, 0xF003);
        t.store(LINES_HI, 2, 0x000F);
        t.store(TIFCTLPC, 2, 0x5555);
        t.mirror(&mut upp);
        assert_eq!(t.lines(), (0x0003, 0x0007));
        assert_eq!(
            (upp.tif[(TIFCTLPC / 2) as usize], upp.tif[(TIFCTHPC / 2) as usize]),
            (0x0003, 0x0007),
            "the lines, not this block's +0x0C"
        );
        t.store(LINES_LO, 1, 0);
        assert_eq!(t.latch(LINES_LO), 0xF003, "only a 16-bit write lands");
        assert_eq!(t.latch(SIZE), 0, "past the window: 0");
        assert_eq!(t.latch(0x0C), 0x5555);
    }
}
