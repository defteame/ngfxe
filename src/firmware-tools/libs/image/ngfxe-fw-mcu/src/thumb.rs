// SPDX-License-Identifier: MPL-2.0

//! The Thumb idioms the image readers find tables by: the PC-relative literal load, the compare with an immediate and
//! the branch if lower that bounds an index. Each is the instruction's encoding as ARM's Thumb instruction set has it;
//! what a reader makes of a run of them (which load, which bound) stays the reader's.

/// Whether the halfword `h` is `LDR Rt, [PC, #imm8 × 4]`.
#[must_use]
pub const fn is_ldr_literal(h: u16) -> bool {
    h & 0xF800 == 0x4800
}

/// The address the Thumb `LDR Rt, [PC, #imm8 × 4]` `h` at `va` loads from: `((va + 4) & !3) + imm8 × 4`; `None` for
/// another instruction or an address past 4 GiB.
#[must_use]
pub fn ldr_literal(h: u16, va: u32) -> Option<u32> {
    if !is_ldr_literal(h) {
        return None;
    }
    (va.checked_add(4)? & !3).checked_add(u32::from(h & 0xFF).checked_mul(4)?)
}

/// The register a Thumb `CMP Rn, #imm8` compares, and the immediate; `None` for another instruction.
#[must_use]
pub fn cmp_imm(h: u16) -> Option<(u16, u8)> {
    (h & 0xF800 == 0x2800).then(|| ((h >> 8) & 7, u8::try_from(h & 0xFF).unwrap_or(0)))
}

/// Whether the halfword `h` is a Thumb branch if lower (`BCC`, condition 3).
#[must_use]
pub const fn is_bcc(h: u16) -> bool {
    h & 0xFF00 == 0xD300
}

/// The target of the Thumb branch if lower `h` at `va` (its signed halfword count from the branch's PC, `va + 4`, in
/// 32-bit arithmetic); `None` for another instruction.
#[must_use]
pub fn bcc_target(h: u16, va: u32) -> Option<u32> {
    let off = i32::from((h & 0xFF) as u8 as i8).wrapping_mul(2);
    is_bcc(h).then(|| va.wrapping_add(4).wrapping_add_signed(off))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The literal's address is word-aligned from the PC, the immediate counted in words; the top of the address
    /// space is refused rather than wrapped.
    #[test]
    fn a_literal_load_names_its_word() {
        assert_eq!(ldr_literal(0x4801, 0x0100_0000), Some(0x0100_0008));
        assert_eq!(ldr_literal(0x4801, 0x0100_0002), Some(0x0100_0008));
        assert_eq!(ldr_literal(0x4FFF, 0x0100_0004), Some(0x0100_0404));
        assert_eq!(ldr_literal(0x4800, 0xFFFF_FFF0), Some(0xFFFF_FFF4));
        assert_eq!(ldr_literal(0x48FF, 0xFFFF_FFF0), None);
        assert_eq!(ldr_literal(0x4801, 0xFFFF_FFFC), None);
        for h in [0x5801u16, 0x4001, 0xF000, 0x2805] {
            assert!(!is_ldr_literal(h) && ldr_literal(h, 0).is_none(), "{h:#06X}");
        }
    }

    /// The compare names its register and immediate; the branch if lower counts halfwords both ways from its PC.
    #[test]
    fn a_bound_is_a_compare_and_a_branch_if_lower() {
        assert_eq!(cmp_imm(0x2D20), Some((5, 0x20)));
        assert_eq!(cmp_imm(0x2005), None);
        assert_eq!(bcc_target(0xD302, 0x100), Some(0x108));
        assert_eq!(bcc_target(0xD3FE, 0x100), Some(0x100));
        assert_eq!(bcc_target(0xD280, 0x100), None);
        assert!(is_bcc(0xD300) && !is_bcc(0xD200));
    }
}
