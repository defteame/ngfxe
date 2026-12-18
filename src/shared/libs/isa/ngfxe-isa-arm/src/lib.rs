// SPDX-License-Identifier: MPL-2.0

//! ARM and Thumb decode tables and disassembler, with no emulator dependency.
//!
//! - [`arm`] and [`thumb`]: the decode classes of mGBA's ARM7TDMI dispatch tables, index for index and named as mGBA
//!   names its handlers. The ARM core (`ngfxe-cpu-arm`) builds its dispatch tables from them;
//!   `tests/decode_classes.rs` holds them to mGBA's tables by SHA-256.
//! - [`arm9`]: the ARM9TDMI's cycle counts and load interlocks, as pure functions of encodings (the TI925T's time).
//! - [`cond`]: the condition table ARMStep uses.
//! - [`disasm`]: an ARMv4T disassembler that names later-architecture encodings and says so.
//! - [`b_offset`] and [`b_always_target`]: an ARM `B`'s byte offset and, for an always-condition `B`, its target.
//! - [`is_arm_ldr_literal`] and [`arm_ldr_literal`]: an ARM `LDR Rd, [PC, #±imm12]` and the address it loads from.
//!
//! The decode tables transcribe the layout of mGBA's `emitter-arm.h` (MPL-2.0, Copyright (c) 2013-2024 Jeffrey Pfau)
//! and `emitter-thumb.h` (MPL-2.0, Copyright (c) 2013-2014 Jeffrey Pfau) as Rust decode functions, and [`cond`] the
//! condition table of its `arm.c` (MPL-2.0, Copyright (c) 2013-2014 Jeffrey Pfau); the names they print are mGBA's
//! handler names.

#![no_std]

pub mod arm;
pub mod arm9;
pub mod cond;
pub mod disasm;
pub mod thumb;

pub use arm::{ArmClass, arm_index};
pub use thumb::{ThumbClass, thumb_index};

/// The byte offset of the ARM `B` or `BL` `w` from its PC: its 24-bit immediate sign-extended, times four, in 32-bit
/// arithmetic.
#[inline(always)]
#[must_use]
pub const fn b_offset(w: u32) -> u32 {
    // the immediate shifted to the top, arithmetic-shifted back two short of where it came from
    (((w << 8) as i32) >> 6) as u32
}

/// The target of the always-condition ARM `B` `w` executed with the PC at `pc` (the branch's address plus 8):
/// `pc + (sign_extend24(w) << 2)` in 32-bit arithmetic; `None` when `w`'s top byte is not `0xEA`.
#[must_use]
pub const fn b_always_target(w: u32, pc: u32) -> Option<u32> {
    if w >> 24 != 0xEA {
        return None;
    }
    Some(pc.wrapping_add(b_offset(w)))
}

/// Whether `w` is `LDR Rd, [PC, #±imm12]` under any condition: a word loaded from a literal pool (no writeback, not a
/// byte).
#[must_use]
pub const fn is_arm_ldr_literal(w: u32) -> bool {
    w & 0x0F7F_0000 == 0x051F_0000
}

/// The address the ARM `LDR Rd, [PC, #±imm12]` `w` loads from, executed with the PC at `pc` (its address plus 8):
/// `pc + imm12` with bit 23 set, else `pc - imm12`; `None` for another instruction or an address outside 4 GiB. The
/// condition is not read.
#[must_use]
pub const fn arm_ldr_literal(w: u32, pc: u32) -> Option<u32> {
    if !is_arm_ldr_literal(w) {
        return None;
    }
    let imm = w & 0xFFF;
    if w & (1 << 23) != 0 {
        pc.checked_add(imm)
    } else {
        pc.checked_sub(imm)
    }
}

#[cfg(test)]
mod tests {
    use super::{arm_ldr_literal, b_always_target, b_offset, is_arm_ldr_literal};

    /// The offset is the immediate's sign extension times four, at the immediate's extremes and between them.
    #[test]
    fn the_offset_is_the_sign_extended_immediate_times_four() {
        for (imm, want) in [
            (0x00_0000u32, 0u32),
            (0x00_0001, 4),
            (0x7F_FFFF, 0x01FF_FFFC),
            (0x80_0000, 0xFE00_0000),
            (0xFF_FFFF, 0xFFFF_FFFC),
            (0xFF_FFFE, 0xFFFF_FFF8),
        ] {
            for top in [0xEA00_0000u32, 0xEB00_0000, 0x0A00_0000] {
                assert_eq!(b_offset(top | imm), want, "{imm:#08X}");
            }
        }
    }

    /// Only an always-condition `B` has a target; a `BL`, a conditional `B` and ciphertext have none.
    #[test]
    fn only_an_always_b_has_a_target() {
        assert_eq!(b_always_target(0xEA00_03BE, 0x0100_0108), Some(0x0100_1000));
        assert_eq!(b_always_target(0xEAFF_FFFE, 0x0100_0108), Some(0x0100_0100));
        assert_eq!(b_always_target(0xEA80_0000, 0x0100_0108), Some(0xFF00_0108));
        for w in [0xEB00_0010, 0x0A00_0010, 0xFFFF_FFFF, 0x1234_5678] {
            assert_eq!(b_always_target(w, 0x0100_0108), None, "{w:#010X}");
        }
    }

    /// A PC-relative load in either direction, under any condition; nothing for another form of LDR or STR, and nothing
    /// past either end of 4 GiB.
    #[test]
    fn a_literal_load_reads_pc_plus_or_minus_its_offset() {
        // LDR r1, [pc, #0x10] / [pc, #-0x10] at 0x1000 (pc 0x1008)
        assert_eq!(arm_ldr_literal(0xE59F_1010, 0x1008), Some(0x1018));
        assert_eq!(arm_ldr_literal(0xE51F_1010, 0x1008), Some(0x0FF8));
        assert_eq!(
            arm_ldr_literal(0x059F_1FFF, 0x1008),
            Some(0x2007),
            "a condition is not read"
        );
        assert_eq!(arm_ldr_literal(0xE51F_1010, 0x8), None, "below 0");
        assert_eq!(arm_ldr_literal(0xE59F_1010, 0xFFFF_FFF8), None, "past 4 GiB");
        for (w, what) in [
            (0xE59E_1010u32, "Rn is not the PC"),
            (0xE79F_1002, "a register offset"),
            (0xE5DF_1010, "LDRB"),
            (0xE5BF_1010, "writeback"),
            (0xE58F_1010, "STR"),
            (0xE49F_1010, "post-indexed"),
        ] {
            assert!(!is_arm_ldr_literal(w), "{what}");
            assert_eq!(arm_ldr_literal(w, 0x1008), None, "{what}");
        }
    }

    /// The predicate and the address over every top half-word (condition, class, P/U/B/W/L, Rn), against their
    /// definition in 64-bit arithmetic.
    #[test]
    fn a_literal_load_is_its_encoding_over_every_top_half() {
        for top in 0..=0xFFFFu32 {
            let class = (top >> 9) & 7;
            let (p, u, b, wb, l) = (
                (top >> 8) & 1,
                (top >> 7) & 1,
                (top >> 6) & 1,
                (top >> 5) & 1,
                (top >> 4) & 1,
            );
            let rn = top & 0xF;
            let is = class == 0b010 && p == 1 && b == 0 && wb == 0 && l == 1 && rn == 15;
            for low in [0x0000u32, 0x0001, 0x0FFC, 0x0FFF, 0xF123, 0xA7FF] {
                let w = (top << 16) | low;
                assert_eq!(is_arm_ldr_literal(w), is, "{w:#010X}");
                for pc in [0u32, 8, 0xFFF, 0x1000, 0x0123_4568, 0xFFFF_F000, 0xFFFF_FFFF] {
                    let imm = i64::from(low & 0xFFF);
                    let at = if u == 1 {
                        i64::from(pc) + imm
                    } else {
                        i64::from(pc) - imm
                    };
                    let want = if is { u32::try_from(at).ok() } else { None };
                    assert_eq!(arm_ldr_literal(w, pc), want, "{w:#010X} at {pc:#X}");
                }
            }
        }
    }
}
