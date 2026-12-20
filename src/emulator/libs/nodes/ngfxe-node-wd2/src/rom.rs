// SPDX-License-Identifier: MPL-2.0

//! The on-chip mask ROM at `0x0C000000` (the SoC table's `ROM` row), as the node answers it.
//!
//! No dump of it exists. Read as data on a retail unit, every byte of its 16 KiB is `0xFF` \[C:hw: run E0011, through
//! the kernel's debugger interface\], so the node's reads answer `0xFF` ([`FILL`]). The cellular software calls into it
//! through Thumb entries at its base plus a 16-bit offset, taken from a table of 15 service rows by three die versions
//! (`0x52ABBB80` on 4.0421.4), the version chosen by the die's id: above `0x107F` version 2, whose calls also pass the
//! external bus controller's page \[C:fw\]. The node's die id (`0x1081`, a choice of two \[S\]) picks version 2, as a
//! unit's id does \[C:hw: its cellular software holds the version it chose, 2\].
//!
//! What the entries do is unread. The ones a run has reached are declared stand-ins ([`ENTRIES`]), each with a
//! known-limitations row (`ngfxe-node-wd2::rom.*`), as TIKU's node declares its boot ROM's
//! (`ngfxe-node-tiku`'s `bootrom`): Thumb code laid in a store of its own, which only instruction fetches of a declared
//! entry reach, so the ROM still reads `0xFF` as data. A fetch from any other address of the ROM stops the run in words
//! ([`fetch_stop`]), naming the address and the caller.
//!
//! What the cellular software asks of them \[C:fw: 4.0421.4\]:
//!
//! - Its reader of the 0x28-byte block at the image's `+0x13A` (`0x528AEDAC`, the start's first ROM work): it copies
//!   the block to on-chip RAM, deciphers it in place through row 6 ([`DECRYPT`]: the buffer, its length, a context
//!   in on-chip RAM, a flags byte and the bus controller's page) after version 2's row `0x54` ([`PREPARE`]: the page
//!   and the context; its result unused), checks a 16-bit byte sum over the first `0x26` bytes against the last two,
//!   and on a mismatch fills its output with `0xFF`; the deciphering's result is not used. The stand-ins return at
//!   once and leave the block unchanged: the block is blank (`0xFF`) on every die laid here, and fails the sum either
//!   way, deciphered or not, so the output is `0xFF` as the part's would be. A filled block from a real phone would
//!   fail the sum here. What row `0x54` prepares (the context, the bus controller) is unread.
//! - Row `0x30` ([`STATUS`]), a status word its callers test through one three-way switch (`0x528AEB38`): bits 4, 1
//!   and 0; bit 7, which takes the check of a saved block; bit 8, whose absence makes the security data read `0xFF`.
//!   It answers [`STATUS_VALUE`], the constant Nokia's x86 builds of 2003.06 to 2005.05 store in this call's place on
//!   the UPP's and TIKU's products (`ngfxe-node-upp`'s and `ngfxe-node-tiku`'s ROMs), the same service tested by the
//!   same switch \[D\]; the part's value is unread.

use alloc::format;
use alloc::string::String;

use ngfxe_emu_bus::{Fidelity, Rung};

use crate::map::Span;

/// The ROM's known-limitations rows: the ROM as a whole, and each declared entry.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the on-chip ROM reads as the unit reads it; only its declared entries run
    Fidelity {
        device: "rom",
        rung: Rung::L0,
        target: Rung::L1,
    },
    Fidelity {
        device: "rom.prepare",
        rung: Rung::L0,
        target: Rung::L1,
    },
    Fidelity {
        device: "rom.decrypt",
        rung: Rung::L0,
        target: Rung::L1,
    },
    Fidelity {
        device: "rom.status",
        rung: Rung::L0,
        target: Rung::L1,
    },
];

/// What every byte of it reads as data \[C:hw\].
pub const FILL: u8 = 0xFF;

/// Thumb `BX LR`.
const BX_LR: u16 = 0x4770;

/// Thumb `MOVS r0, #<imm8>`.
const fn movs_r0(imm: u8) -> u16 {
    0x2000 | imm as u16
}

/// Thumb `B` from the halfword at `from` to `to`, both even, at most 2 KiB apart.
const fn b(from: u16, to: u16) -> u16 {
    let off = (to as i32 - (from as i32 + 4)) >> 1;
    0xE000 | (off as u16 & 0x07FF)
}

/// One declared entry: where the cellular software calls it, its row in the table, and its code: halfword runs, the
/// first at the entry, a longer body elsewhere in the ROM reached by a branch, since version 2's entries lie a halfword
/// apart.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Entry {
    /// Its offset in the ROM, even: version 2's column of the table.
    pub off: u16,
    /// Its row in the cellular software's table (the byte offset of its three versions' offsets).
    pub row: u8,
    /// Its name (ours; the firmware carries none).
    pub name: &'static str,
    /// Its code: (offset, Thumb halfwords) runs, the first at [`Entry::off`].
    pub code: &'static [(u16, &'static [u16])],
}

/// What the status entry returns \[D: Nokia's x86 builds' constant on the UPP's and TIKU's products\].
pub const STATUS_VALUE: u8 = 0x90;

/// Where the status entry's body lies: past every offset the table gives, within a branch's reach of the entry.
const STATUS_BODY: u16 = 0x1000;

/// Version 2's preparation (row `0x54`), called before each cipher operation: returns at once.
pub const PREPARE: Entry = Entry {
    off: 0x0908,
    row: 0x54,
    name: "rom_prepare",
    code: &[(0x0908, &[BX_LR])],
};

/// The cipher's block operation the block reader uses (row 6): returns at once, the buffer unchanged.
pub const DECRYPT: Entry = Entry {
    off: 0x0F28,
    row: 0x06,
    name: "rom_decrypt",
    code: &[(0x0F28, &[BX_LR])],
};

/// The status word (row `0x30`): [`STATUS_VALUE`].
pub const STATUS: Entry = Entry {
    off: 0x0F32,
    row: 0x30,
    name: "rom_status",
    code: &[
        (0x0F32, &[b(0x0F32, STATUS_BODY)]),
        (STATUS_BODY, &[movs_r0(STATUS_VALUE), BX_LR]),
    ],
};

/// The entries a run has reached.
pub const ENTRIES: [Entry; 3] = [PREPARE, DECRYPT, STATUS];

/// The entry whose code holds the halfword at `off`, and whether `off` is the entry itself (a call); `None` for an
/// address no declared entry's code holds, where the node stops.
#[must_use]
pub fn code_at(off: u32) -> Option<(usize, bool)> {
    ENTRIES.iter().enumerate().find_map(|(k, e)| {
        e.code
            .iter()
            .any(|&(at, halves)| off >= u32::from(at) && off < u32::from(at) + 2 * halves.len() as u32)
            .then_some((k, off == u32::from(e.off)))
    })
}

/// Lays the entries' code in `code`, the store only instruction fetches of a declared entry reach.
pub fn lay(code: &mut [u8]) {
    for e in ENTRIES {
        for &(at, halves) in e.code {
            for (k, h) in halves.iter().enumerate() {
                let o = usize::from(at) + 2 * k;
                if let Some(b) = code.get_mut(o..o + 2) {
                    b.copy_from_slice(&h.to_le_bytes());
                }
            }
        }
    }
}

/// The ROM's span: the SoC table's row.
#[must_use]
pub fn span() -> Option<Span> {
    crate::map::BLOCKS
        .iter()
        .find(|b| b.name == "ROM")
        .and_then(|b| b.span())
}

/// The stop of a fetch at `pa` from the ROM, called from `lr`, in words.
#[must_use]
pub fn fetch_stop(pa: u32, lr: u32) -> String {
    format!(
        "the on-chip ROM at 0x{pa:08X}, called from lr 0x{lr:08X}: no stand-in is declared there, and what it does is \
         unread (a unit reads the ROM as 0xFF; no dump exists)"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ROM is the table's 16 KiB at `0x0C000000`, below the on-chip RAM.
    #[test]
    fn the_rom_is_the_table_s_row() {
        let s = span().expect("a ROM row");
        assert_eq!((s.base, s.size), (0x0C00_0000, 0x4000));
        let sram = crate::map::BLOCKS
            .iter()
            .find(|b| b.name == "SRAM")
            .and_then(|b| b.span())
            .expect("the on-chip RAM");
        assert_eq!(s.end(), u64::from(sram.base));
        assert!(fetch_stop(0x0C00_0100, 0x1234_5678).contains("0x0C000100, called from lr 0x12345678"));
    }

    /// Only a declared entry's code is fetchable: the entry's own halfword (a call) and its body; its neighbours in
    /// version 2's run (rows `0x2A` at `0xF30` and `0x36` at `0xF34`) are not.
    #[test]
    fn only_a_declared_entry_runs() {
        assert_eq!(code_at(0x908), Some((0, true)));
        assert_eq!(code_at(0xF28), Some((1, true)));
        assert_eq!(code_at(0xF32), Some((2, true)));
        assert_eq!(code_at(0x1000), Some((2, false)), "the status's body");
        assert_eq!(code_at(0x1002), Some((2, false)));
        assert_eq!(code_at(0x1004), None);
        assert_eq!((code_at(0xF30), code_at(0xF34), code_at(0xF2A)), (None, None, None));
        assert_eq!(code_at(0x90A), None);
    }

    /// The code is laid little-endian, the status's branch reaching its body.
    #[test]
    fn the_code_is_laid() {
        let mut code = [0u8; 0x4000];
        lay(&mut code);
        assert_eq!(code[0x908..0x90A], [0x70, 0x47]);
        assert_eq!(code[0xF28..0xF2A], [0x70, 0x47]);
        assert_eq!(code[0x1000..0x1004], [0x90, 0x20, 0x70, 0x47]);
        // B at 0xF32: target 0xF32 + 4 + 2 * offset
        let h = u16::from_le_bytes([code[0xF32], code[0xF33]]);
        assert_eq!(h >> 11, 0x1C, "an unconditional B");
        assert_eq!(0xF32 + 4 + 2 * u32::from(h & 0x7FF), 0x1000);
        assert_eq!(code[0xF30..0xF32], [0, 0], "row 0x2A's entry stays empty");
    }
}
