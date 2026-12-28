// SPDX-License-Identifier: MPL-2.0

//! The words of the DSP's boot ROM the phones' programs read \[C:doc: SPRS197 §3.3.3: 32 KiB, the word addresses
//! `0x7FC000` to `0x7FFFFF`\].
//!
//! The ROM's content is not at hand. Two programs of the phones read it, the coder and the decoder of narrowband AMR
//! speech, and only as tables, from `0x7FC400` to `0x7FFD1B` \[C:fw\]. Their code gives each table's place, its length
//! and its use, and so its name in the standard; the values are those of an open implementation of the standard, in
//! `tables`. The two agree where they can be compared: the tables lie side by side without a word left over, but for
//! the gaps below.
//!
//! **What stays unknown**, and is never answered with a value: the ROM's code and everything outside the range; three
//! tables of the older coder of 12.2 kbit/s alone (EFR), which the open implementation does not have (`0x7FEFDE`,
//! `0x7FF05B`, `0x7FF365`); the second halves of two tables of the gains, which no program points at (`0x7FF01E`,
//! `0x7FF054`); two words that only fill (`0x7FEFCB`, `0x7FF2B9`).

use alloc::boxed::Box;
use alloc::vec;

mod tables;

/// The ROM's first word address.
pub const FIRST: u32 = 0x7F_C000;
/// The words it has.
pub const WORDS: u32 = 0x4000;

/// The ROM, as far as it is known.
#[derive(Clone, Debug)]
pub struct Rom {
    words: Box<[Option<u16>]>,
}

impl Default for Rom {
    fn default() -> Rom {
        Rom::new()
    }
}

impl Rom {
    /// The ROM with its known words.
    #[must_use]
    pub fn new() -> Rom {
        let mut words = vec![None; WORDS as usize].into_boxed_slice();
        for &(at, table) in tables::TABLES {
            for (to, &v) in words.iter_mut().skip((at - FIRST) as usize).zip(table) {
                *to = Some(v.cast_unsigned());
            }
        }
        Rom { words }
    }

    /// The word at the word address `at`; `None` where it is not known, or outside the ROM.
    #[must_use]
    pub fn word(&self, at: u32) -> Option<u16> {
        *self.words.get(at.checked_sub(FIRST)? as usize)?
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::{FIRST, Rom, WORDS, tables};

    /// The stretches of `rom` without a known word: the first address and the length.
    fn unknown(rom: &Rom) -> Vec<(u32, u32)> {
        let mut gaps: Vec<(u32, u32)> = Vec::new();
        for at in FIRST..FIRST + WORDS {
            if rom.word(at).is_none() {
                match gaps.last_mut() {
                    Some((from, n)) if *from + *n == at => *n += 1,
                    _ => gaps.push((at, 1)),
                }
            }
        }
        gaps
    }

    #[test]
    fn the_tables_lie_side_by_side() {
        for w in tables::TABLES.windows(2) {
            let ((at, table), (next, _)) = (w[0], w[1]);
            assert!(at + table.len() as u32 <= next, "0x{at:X} reaches into 0x{next:X}");
        }
        assert_eq!(
            unknown(&Rom::new()),
            [
                (0x7F_C000, 0x400),
                (0x7F_EFCB, 1),
                (0x7F_EFDE, 57),
                (0x7F_F01E, 7),
                (0x7F_F054, 31),
                (0x7F_F2B9, 1),
                (0x7F_F365, 57),
                (0x7F_FD1C, 0x2E4),
            ]
        );
    }

    /// Words the phones' coders point at inside a table, or by a table laid out otherwise than the standard's source has
    /// it \[C:fw\], with the values the standard gives them.
    #[test]
    fn a_pointer_into_a_table_finds_its_word() {
        let rom = Rom::new();
        for (at, v) in [
            // the last weight of the open search's lags
            (0x7F_EFCA, 20336),
            // the homing frames, that of 12.2 kbit/s first
            (0x7F_F081, 4),
            (0x7F_F0BA, 248),
            // the lag window: the low half of its first value after the high one
            (0x7F_F2BA, 32728),
            (0x7F_F2BB, 11904),
            // the second of the cosine's
            (0x7F_F3F1, 32729),
            // the second code gain alone
            (0x7F_F51E, 206),
        ] {
            assert_eq!(rom.word(at), Some(v), "0x{at:X}");
        }
        assert_eq!(rom.word(0x7F_F25A), Some((-5671_i16).cast_unsigned()));
        assert_eq!((rom.word(FIRST - 1), rom.word(FIRST + WORDS)), (None, None));
    }
}
