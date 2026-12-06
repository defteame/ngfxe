// SPDX-License-Identifier: MPL-2.0

//! The binding's SWI records, and the instruction classes its data-abort model keys on. The records' fields and widths
//! are fixed: the `cpu` section saves them and the parsed report lines print them.

/// One SWI as the binding saw it enter.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct SwiEvent {
    /// 1-based: which SWI of the run.
    pub seq: u64,
    /// The SWI instruction's address.
    pub pc: u32,
    /// 8 bits (Thumb) or 24 (ARM).
    pub imm: u32,
    /// r0 at entry.
    pub r0: u32,
    /// r1 at entry.
    pub r1: u32,
    /// Where the caller resumes.
    pub ret: u32,
    /// The caller's CPSR mode.
    pub mode: u8,
    /// The caller's state.
    pub thumb: bool,
}

/// The number of distinct SWI immediates counted apart.
pub const SWI_IMMS: usize = 8;

/// The instruction classes the data-abort model tells apart.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub(crate) enum CpuInsn {
    /// Anything else.
    #[default]
    Other = 0,
    /// LDR/LDRB/LDRH/LDRSB/LDRSH, ARM or Thumb.
    Load1 = 1,
    /// SWP/SWPB.
    Swp = 2,
    /// LDM, POP, Thumb LDMIA.
    Ldm = 3,
    /// STR*, STM, PUSH, Thumb STMIA.
    Store = 4,
}

/// The class of `op` (a Thumb halfword in the low 16 bits when `thumb`).
#[must_use]
pub(crate) const fn insn_class(op: u32, thumb: bool) -> CpuInsn {
    if thumb {
        let h = op & 0xFFFF;
        if (h >> 11) == 0x09 {
            return CpuInsn::Load1; // LDR PC-relative
        }
        if (h >> 12) == 0x5 {
            if h & 0x0200 == 0 {
                return if h & 0x0800 != 0 {
                    CpuInsn::Load1
                } else {
                    CpuInsn::Store
                };
            }
            return if h & 0x0C00 != 0 {
                CpuInsn::Load1
            } else {
                CpuInsn::Store
            };
        }
        if (h >> 13) == 0x3 || (h >> 12) == 0x8 || (h >> 12) == 0x9 {
            return if h & 0x0800 != 0 {
                CpuInsn::Load1
            } else {
                CpuInsn::Store
            };
        }
        if (h >> 12) == 0xB && (h & 0x0600) == 0x0400 {
            return if h & 0x0800 != 0 { CpuInsn::Ldm } else { CpuInsn::Store };
        }
        if (h >> 12) == 0xC {
            return if h & 0x0800 != 0 { CpuInsn::Ldm } else { CpuInsn::Store };
        }
        return CpuInsn::Other;
    }
    if (op & 0x0C00_0000) == 0x0400_0000 {
        return if op & 0x0010_0000 != 0 {
            CpuInsn::Load1
        } else {
            CpuInsn::Store
        };
    }
    if (op & 0x0E00_0000) == 0x0800_0000 {
        return if op & 0x0010_0000 != 0 {
            CpuInsn::Ldm
        } else {
            CpuInsn::Store
        };
    }
    if (op & 0x0FB0_00F0) == 0x0100_0090 {
        return CpuInsn::Swp;
    }
    if (op & 0x0E00_0090) == 0x0000_0090 && (op & 0x60) != 0 {
        return if op & 0x0010_0000 != 0 {
            CpuInsn::Load1
        } else {
            CpuInsn::Store
        };
    }
    CpuInsn::Other
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The instruction classes, entry for entry.
    #[test]
    fn classes() {
        let k: &[(u32, bool, CpuInsn)] = &[
            (0xE5B1_0004, false, CpuInsn::Load1),
            (0xE5D1_0000, false, CpuInsn::Load1),
            (0xE1D1_00B0, false, CpuInsn::Load1),
            (0xE1D1_00D0, false, CpuInsn::Load1),
            (0xE521_0004, false, CpuInsn::Store),
            (0xE1C1_00B0, false, CpuInsn::Store),
            (0xE8B1_000F, false, CpuInsn::Ldm),
            (0xE8A1_0005, false, CpuInsn::Store),
            (0xE101_0092, false, CpuInsn::Swp),
            (0xE141_0092, false, CpuInsn::Swp),
            (0xE001_0392, false, CpuInsn::Other),
            (0xE3A0_0011, false, CpuInsn::Other),
            (0x6808, true, CpuInsn::Load1),
            (0x4801, true, CpuInsn::Load1),
            (0x5C08, true, CpuInsn::Load1),
            (0x5E08, true, CpuInsn::Load1),
            (0x5208, true, CpuInsn::Store),
            (0x9801, true, CpuInsn::Load1),
            (0x8008, true, CpuInsn::Store),
            (0xBC0F, true, CpuInsn::Ldm),
            (0xB50F, true, CpuInsn::Store),
            (0xC90F, true, CpuInsn::Ldm),
            (0x2011, true, CpuInsn::Other),
        ];
        for &(op, thumb, want) in k {
            assert_eq!(insn_class(op, thumb), want, "{op:#010x}");
        }
    }
}
