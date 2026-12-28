// SPDX-License-Identifier: MPL-2.0

//! What the SDRAM takes for an access of the MPU's, and which rows it has open.
//!
//! The chip keeps a row open in each of the memory's banks and lets an access to it start at once; one to another row
//! of the bank closes that and opens its own first \[C:doc: SPRU673 §3.3 and its figures 12 to 18\]. A retail RA-2, its
//! MPU at 150 MHz and its memory at 75, takes in the MPU's cycles \[C:hw\]:
//!
//! - 52.6 more for a load that misses the data cache than for one that hits it, in a ring of one word a page;
//! - 8.5 fewer for each line where they follow one another in memory;
//! - 9.2 for each word of a long fill, 65.3 MB/s;
//! - 14.0 more for a load in a ring over 64 pages of 4 KiB, 7.0 for one in a random order over the same 256 KiB.
//!
//! The last two are averages, and a walk's 112 cycles are calculated from them \[D\]: the data TLB has 64 entries, their
//! places taken in turn \[C:doc: SPRU671 §6.2.4\], so once five other pages or more come in between it misses one load in
//! 8 of the first loop and one in 16 of the second; 14.0 × 8 and 7.0 × 16 are both 112, for a walk's two words.
//!
//! So another row costs 4 of the memory's cycles, a line in an open one 22¼, a word written 4⅝, a table's word 24. A
//! word read is the line less the six halfwords more its burst has on the 16-bit SDRAM \[D\]. The banks take turns by rows
//! of 2 KiB, those of a 512 Mbit part of 16 bits \[D\]. The LCD controller, the DMA and the DSP open none here.

use ngfxe_cpu_arm::{Cost, Outside};
use ngfxe_emu_core::Visitor;

/// What the SDRAM takes by its own clock.
pub(crate) const SDRAM: Sdram = Sdram {
    line: 178,
    read: 130,
    write: 37,
    table: 192,
    row: 32,
};

/// What the SDRAM takes, in eighths of a cycle.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Sdram {
    /// A cache line's load.
    pub line: u32,
    /// A read.
    pub read: u32,
    /// A write.
    pub write: u32,
    /// A translation table's word, for a walk.
    pub table: u32,
    /// To close a bank's row and open another.
    pub row: u32,
}

impl Sdram {
    /// What `access` takes, in another row than its bank's open one if `opens`.
    #[must_use]
    #[inline(always)]
    pub const fn takes(&self, access: Outside, opens: bool) -> Cost {
        Cost {
            opens: if opens { self.row } else { 0 },
            takes: match access {
                Outside::Line => self.line,
                Outside::Read => self.read,
                Outside::Write => self.write,
                Outside::Table => self.table,
            },
        }
    }
}

/// The section's version.
pub(crate) const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub(crate) const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("sdram", STATE_VERSION);

/// The row each of the four banks has open.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Rows([u32; 4]);

impl Rows {
    /// None open.
    pub(crate) const NONE: Self = Self([u32::MAX; 4]);

    /// An access at `pa`: whether its row is another than its bank's open one, and is open now.
    #[inline(always)]
    pub(crate) fn opens(&mut self, pa: u32) -> bool {
        let (bank, row) = ((pa >> 11) as usize % 4, pa >> 13);
        core::mem::replace(&mut self.0[bank], row) != row
    }

    pub(crate) fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("sdram.rows");
        v.u32s(&mut self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_stays_open_in_its_bank() {
        let mut r = Rows::NONE;
        assert!(r.opens(0x1000_0000));
        assert!(!r.opens(0x1000_07F0), "the row's 2 KiB");
        // the three next rows lie in the other banks
        assert_eq!([0x1000_0800, 0x1000_1000, 0x1000_1800].map(|pa| r.opens(pa)), [true; 3]);
        assert!(!r.opens(0x1000_0010) && !r.opens(0x1000_1810));
        assert!(r.opens(0x1000_2000), "the fourth in the first again");
        assert!(r.opens(0x1000_0000) && !r.opens(0x1000_0800));
    }

    #[test]
    fn a_phone_s_figures_in_the_memory_s_cycles() {
        let of = |a, opens| f64::from(SDRAM.takes(a, opens).whole()) / 8.0;
        assert_eq!((of(Outside::Line, true), of(Outside::Line, false)), (26.25, 22.25));
        assert_eq!(2.0 * of(Outside::Table, true), 56.0, "a walk");
        assert_eq!(of(Outside::Write, false), 4.625);
    }
}
