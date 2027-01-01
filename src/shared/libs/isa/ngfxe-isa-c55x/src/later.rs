// SPDX-License-Identifier: MPL-2.0

//! The rows whose reserved bits a later manual gives a meaning.
//!
//! An `x` in a row's pattern is a bit SPRU374G, the manual of the C55x's revision 2, reserves, and the decoder ignores
//! it. For eleven rows that may be wrong on a later core: SWPU067E, the manual of revision 3, prints other instructions
//! under the same fixed bits, told apart by what stands in the reserved ones ([`LATER`]) \[C\]. Which of the two a core
//! of revision 2 or the Lead3 runs there no document says, and no phone's core is known to have the later instructions
//! \[U\]. So the decoder keeps SPRU374G's row, for a reader of code, and [`Insn::later_bits`] says that the bits are set:
//! the core asks before it runs such an instruction (the delta register's `R2-LATER-FORMS`).
//!
//! All of a row's reserved bits count ([`reserved`]), also in a combination the later manual does not print: once an
//! instruction lies in them, none of their other values is known to be ignored either.
//!
//! With the bits 0, the row is SPRU374G's. Under the heads `0x92`, `0x94` and `0x95` the later instructions' patterns
//! take that value too (an Xmem of `*AR0`), but the later manual prints `CALL ACx`, `RESET`, `INTR` and `TRAP` there as
//! the older one does \[C\], and the firmware's calls through an accumulator are written so.

use crate::decode::{Form, Insn, RowId};

/// An instruction SWPU067E's Table 6-1 prints in the reserved bits of a row of SPRU374G's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Later {
    /// The older row, its index in [`crate::ROWS`]; the row cites its page of SPRU374G.
    pub row: RowId,
    /// The later instruction's bits, in this crate's notation.
    pub bits: &'static str,
    /// Its name.
    pub name: &'static str,
    /// Its page in SWPU067E, `6-<page>`.
    pub page: u8,
}

const fn later(row: RowId, bits: &'static str, name: &'static str, page: u8) -> Later {
    Later { row, bits, name, page }
}

/// The later manual's instructions, by the older row they lie in.
pub const LATER: &[Later] = &[
    // in AADD, AMOV and ASUB TAx, TAy: the same between two extended registers, all 23 bits
    later(29, "0001010E XXXX0001 YYYY0000", "AADD", 3),
    later(30, "0001010E XXXX0001 YYYY0001", "AMOV", 3),
    later(31, "0001010E XXXX0001 YYYY0010", "ASUB", 3),
    later(35, "0001010E XXXX0001 YYYY1000", "AADD", 3),
    later(36, "0001010E XXXX0001 YYYY1001", "AMOV", 3),
    later(37, "0001010E XXXX0001 YYYY1010", "ASUB", 3),
    // in CALL ACx: a double multiply, two bytes longer
    later(213, "10010010 mmmmmmnn nnnn00cc uwddbbgr", "MPY::MPY", 9),
    later(213, "10010010 mmmmmmnn nnnn01cc uwddbbgr", "MPY::MAC", 9),
    later(213, "10010010 mmmmmmnn nnnn10cc uwddbbgr", "MPY::MAS", 9),
    // in RESET
    later(214, "10010100 mmmmmmnn nnnn00cc uwddbbgr", "MAC::MAS", 10),
    later(214, "10010100 mmmmmmnn nnnn10cc uwddbbgr", "MAC::MPY", 10),
    // in INTR and TRAP
    later(215, "10010101 mmmmmmnn nnnn01cc uwddbbgr", "MAS::MAS", 10),
    later(216, "10010101 mmmmmmnn nnnn01cc uwddbbgr", "MAS::MAS", 10),
    // in MACM[R]Z: a multiply by an unsigned coefficient
    later(238, "11010000 MMMMMMMM 0rdd01cc", "MPY", 11),
    later(238, "11010000 MMMMMMMM 0rdd10cc", "MAC", 11),
    later(238, "11010000 MMMMMMMM 0rdd11cc", "MAS", 11),
];

/// The reserved bits of row `row`, placed as in [`Insn::word`], where the later manual prints an instruction in them;
/// 0 for every other row.
#[must_use]
pub const fn reserved(row: RowId) -> u64 {
    match row {
        // byte 1's low half
        29..=31 | 35..=37 => 0x000F << 48,
        // byte 1 but the accumulator; all of byte 1; byte 1 but the vector's number and INTR's or TRAP's own bit
        213 => 0x00FC << 48,
        214 => 0x00FF << 48,
        215 | 216 => 0x0060 << 48,
        // byte 2's bits 3 and 2
        238 => 0x0C << 40,
        _ => 0,
    }
}

impl Insn {
    /// The reserved bits that are set here and that a later manual gives a meaning ([`reserved`]), placed as in
    /// [`Insn::word`]: 0 for an instruction both manuals read alike, and for an unknown one.
    #[must_use]
    pub const fn later_bits(&self) -> u64 {
        match self.form {
            Form::Known(k) => self.word & reserved(k.row),
            Form::Unknown(_) => 0,
        }
    }
}
