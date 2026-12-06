// SPDX-License-Identifier: MPL-2.0

//! ARM (32-bit) decode classes: mGBA's 4,096-entry dispatch table, one class per handler.
//!
//! mGBA dispatches an ARM opcode through `_armTable[((op >> 16) & 0xFF0) | ((op >> 4) & 0x00F)]` (bits 27:20 and 7:4)
//! after the condition check (mGBA's `arm.c` `ARMStep`); the table is laid out by `DECLARE_ARM_EMITTER_BLOCK`
//! (`include/mgba/internal/arm/emitter-arm.h`). [`ArmClass::of_index`] reproduces that layout entry for entry, and
//! [`ArmClass::mgba_name`] names each class exactly as the emitter names its handler (`AND_LSL`, `LDRHIPUW`, `STMSDAW`,
//! …), so the table can be compared with mGBA's own (`tests/decode_classes.rs`, against a hash of the table generated
//! from mGBA's sources).
//!
//! The classes are mGBA's, not the architecture's: the S-clear test opcodes hold MRS/MSR/BX/BKPT/SWP and the
//! halfword stores the way the emitter placed them, `TST`/`CMP` with S clear and an immediate operand run as
//! `TSTI`/`CMPI`, a post-indexed halfword transfer with W set is the plain one, and every coprocessor instruction is
//! one of `CDP`/`MCR`/`MRC`/`LDC`/`STC` whatever its coprocessor number.
//!
//! Transcribes mGBA's `emitter-arm.h`: MPL-2.0, Copyright (c) 2013-2024 Jeffrey Pfau.

use core::fmt;

/// mGBA's dispatch index of an ARM opcode: bits 27:20 in 11:4, bits 7:4 in 3:0.
#[must_use]
#[inline]
pub const fn arm_index(op: u32) -> u16 {
    (((op >> 16) & 0xFF0) | ((op >> 4) & 0x00F)) as u16
}

/// The sixteen data-processing operations, in opcode order (bits 24:21).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum AluOp {
    And,
    Eor,
    Sub,
    Rsb,
    Add,
    Adc,
    Sbc,
    Rsc,
    Tst,
    Teq,
    Cmp,
    Cmn,
    Orr,
    Mov,
    Bic,
    Mvn,
}

impl AluOp {
    /// The operation of opcode bits 24:21.
    #[must_use]
    pub const fn from_bits(bits: u32) -> Self {
        match bits & 0xF {
            0 => Self::And,
            1 => Self::Eor,
            2 => Self::Sub,
            3 => Self::Rsb,
            4 => Self::Add,
            5 => Self::Adc,
            6 => Self::Sbc,
            7 => Self::Rsc,
            8 => Self::Tst,
            9 => Self::Teq,
            10 => Self::Cmp,
            11 => Self::Cmn,
            12 => Self::Orr,
            13 => Self::Mov,
            14 => Self::Bic,
            _ => Self::Mvn,
        }
    }

    /// TST, TEQ, CMP, CMN: the operations that write no register (mGBA's `S_ONLY` handlers).
    #[must_use]
    pub const fn is_test(self) -> bool {
        matches!(self, Self::Tst | Self::Teq | Self::Cmp | Self::Cmn)
    }

    /// The mnemonic, upper case, as mGBA's handler names spell it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::And => "AND",
            Self::Eor => "EOR",
            Self::Sub => "SUB",
            Self::Rsb => "RSB",
            Self::Add => "ADD",
            Self::Adc => "ADC",
            Self::Sbc => "SBC",
            Self::Rsc => "RSC",
            Self::Tst => "TST",
            Self::Teq => "TEQ",
            Self::Cmp => "CMP",
            Self::Cmn => "CMN",
            Self::Orr => "ORR",
            Self::Mov => "MOV",
            Self::Bic => "BIC",
            Self::Mvn => "MVN",
        }
    }
}

/// A shift type (opcode bits 6:5).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Shift {
    Lsl,
    Lsr,
    Asr,
    Ror,
}

impl Shift {
    /// The shift of opcode bits 6:5.
    #[must_use]
    pub const fn from_bits(bits: u32) -> Self {
        match bits & 3 {
            0 => Self::Lsl,
            1 => Self::Lsr,
            2 => Self::Asr,
            _ => Self::Ror,
        }
    }

    /// The mnemonic, upper case.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Lsl => "LSL",
            Self::Lsr => "LSR",
            Self::Asr => "ASR",
            Self::Ror => "ROR",
        }
    }
}

/// The second operand of a data-processing instruction: mGBA's five shifter functions. A register operand's
/// handler serves both the immediate-amount and the register-amount forms (it tests bit 4 itself).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Operand2 {
    /// `Rm, <shift> #imm` or `Rm, <shift> Rs`.
    Reg(Shift),
    /// A rotated 8-bit immediate.
    Imm,
}

/// The multiplies (`MUL`, `MLA` and the long forms).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum MulOp {
    Mul,
    Mla,
    Umull,
    Umlal,
    Smull,
    Smlal,
}

impl MulOp {
    /// The mnemonic, upper case.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Mul => "MUL",
            Self::Mla => "MLA",
            Self::Umull => "UMULL",
            Self::Umlal => "UMLAL",
            Self::Smull => "SMULL",
            Self::Smlal => "SMLAL",
        }
    }
}

/// The halfword and signed transfers (addressing mode 3).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum HalfOp {
    Strh,
    Ldrh,
    Ldrsb,
    Ldrsh,
}

impl HalfOp {
    /// The mnemonic, upper case.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Strh => "STRH",
            Self::Ldrh => "LDRH",
            Self::Ldrsb => "LDRSB",
            Self::Ldrsh => "LDRSH",
        }
    }

    /// A load.
    #[must_use]
    pub const fn is_load(self) -> bool {
        !matches!(self, Self::Strh)
    }
}

/// The word and byte transfers (addressing mode 2), with the translated (`T`) forms.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum WordOp {
    Str,
    Ldr,
    Strb,
    Ldrb,
    Strt,
    Ldrt,
    Strbt,
    Ldrbt,
}

impl WordOp {
    /// The mnemonic, upper case.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Str => "STR",
            Self::Ldr => "LDR",
            Self::Strb => "STRB",
            Self::Ldrb => "LDRB",
            Self::Strt => "STRT",
            Self::Ldrt => "LDRT",
            Self::Strbt => "STRBT",
            Self::Ldrbt => "LDRBT",
        }
    }

    /// A load.
    #[must_use]
    pub const fn is_load(self) -> bool {
        matches!(self, Self::Ldr | Self::Ldrb | Self::Ldrt | Self::Ldrbt)
    }
}

/// The offset of a word or byte transfer.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum WordOffset {
    /// A 12-bit immediate.
    Imm,
    /// `Rm, <shift> #imm`.
    Reg(Shift),
}

/// The four block-transfer directions (bits 24:23, P and U).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum BlockDir {
    Da,
    Ia,
    Db,
    Ib,
}

impl BlockDir {
    /// The direction of P (bit 24) and U (bit 23).
    #[must_use]
    pub const fn from_pu(p: bool, u: bool) -> Self {
        match (p, u) {
            (false, false) => Self::Da,
            (false, true) => Self::Ia,
            (true, false) => Self::Db,
            (true, true) => Self::Ib,
        }
    }

    /// The direction of its index, `dir as u8` (DA, IA, DB, IB: the order of P and U); a value past 3 is IB.
    #[must_use]
    pub const fn from_index(i: u8) -> Self {
        match i {
            0 => Self::Da,
            1 => Self::Ia,
            2 => Self::Db,
            _ => Self::Ib,
        }
    }

    /// DA or DB: the transfer runs below the base.
    #[must_use]
    pub const fn down(self) -> bool {
        matches!(self, Self::Da | Self::Db)
    }

    /// The suffix, upper case.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Da => "DA",
            Self::Ia => "IA",
            Self::Db => "DB",
            Self::Ib => "IB",
        }
    }
}

/// One of mGBA's ARM handlers. Two table indices hold the same handler exactly when their classes are equal.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ArmClass {
    /// Data processing. `s` is the S bit for the writing operations; the test operations always set flags and
    /// carry `s = true`.
    Alu {
        /// The operation.
        op: AluOp,
        /// Flags are set (always for TST/TEQ/CMP/CMN).
        s: bool,
        /// The second operand's form.
        operand: Operand2,
    },
    /// A multiply.
    Mul {
        /// The multiply.
        op: MulOp,
        /// The S bit.
        s: bool,
    },
    /// A halfword or signed transfer. `w` is meaningful only when `p` is set (mGBA runs a post-indexed transfer
    /// with W set as the plain one).
    Half {
        /// The transfer.
        op: HalfOp,
        /// The offset is an immediate (bit 22).
        imm: bool,
        /// Pre-indexed (bit 24).
        p: bool,
        /// Up (bit 23).
        u: bool,
        /// Writeback (bit 21), pre-indexed only.
        w: bool,
    },
    /// A word or byte transfer. For the translated forms `p` and `w` are clear.
    Word {
        /// The transfer.
        op: WordOp,
        /// The offset's form.
        offset: WordOffset,
        /// Pre-indexed (bit 24).
        p: bool,
        /// Up (bit 23).
        u: bool,
        /// Writeback (bit 21), pre-indexed only.
        w: bool,
    },
    /// LDM/STM.
    Block {
        /// LDM.
        load: bool,
        /// The S bit (`^`).
        s: bool,
        /// The direction.
        dir: BlockDir,
        /// Writeback.
        w: bool,
    },
    /// SWP (`byte` = SWPB).
    Swp {
        /// SWPB.
        byte: bool,
    },
    /// MRS (`spsr` = the SPSR).
    Mrs {
        /// Reads the SPSR.
        spsr: bool,
    },
    /// MSR.
    Msr {
        /// Writes the SPSR.
        spsr: bool,
        /// The operand is a rotated immediate.
        imm: bool,
    },
    /// BX.
    Bx,
    /// BKPT (ARMv5; the core raises the undefined instruction exception).
    Bkpt,
    /// B.
    B,
    /// BL.
    Bl,
    /// SWI.
    Swi,
    /// STC.
    Stc,
    /// LDC.
    Ldc,
    /// CDP.
    Cdp,
    /// MCR.
    Mcr,
    /// MRC.
    Mrc,
    /// An undefined slot.
    Ill,
}

/// The halfword class of a transfer row (`hi` = bits 27:20) for low nibble B, D or F.
const fn half(hi: u32, op: HalfOp) -> ArmClass {
    let p = hi & 0x10 != 0;
    ArmClass::Half {
        op,
        imm: hi & 0x04 != 0,
        p,
        u: hi & 0x08 != 0,
        w: p && hi & 0x02 != 0,
    }
}

/// The multiply of a row 0x00-0x0F at low nibble 9.
const fn mul_row(hi: u32) -> ArmClass {
    let s = hi & 1 != 0;
    match hi >> 1 {
        0 => ArmClass::Mul { op: MulOp::Mul, s },
        1 => ArmClass::Mul { op: MulOp::Mla, s },
        4 => ArmClass::Mul { op: MulOp::Umull, s },
        5 => ArmClass::Mul { op: MulOp::Umlal, s },
        6 => ArmClass::Mul { op: MulOp::Smull, s },
        7 => ArmClass::Mul { op: MulOp::Smlal, s },
        _ => ArmClass::Ill,
    }
}

impl ArmClass {
    /// The class of dispatch index `index` (bits 27:20 in 11:4, bits 7:4 in 3:0): `DECLARE_ARM_EMITTER_BLOCK`.
    #[must_use]
    pub const fn of_index(index: u16) -> Self {
        let hi = ((index as u32) >> 4) & 0xFF;
        let lo = (index as u32) & 0xF;
        match hi >> 5 {
            0 => Self::row_000(hi, lo),
            1 => {
                // immediate data processing; the S-clear test rows are TSTI, MSRI, CMPI, MSRRI
                let op = AluOp::from_bits(hi >> 1);
                let s = hi & 1 != 0;
                match (op, s) {
                    (AluOp::Teq, false) => Self::Msr { spsr: false, imm: true },
                    (AluOp::Cmn, false) => Self::Msr { spsr: true, imm: true },
                    (AluOp::Tst | AluOp::Cmp, _) => Self::Alu {
                        op,
                        s: true,
                        operand: Operand2::Imm,
                    },
                    (AluOp::Teq | AluOp::Cmn, true) => Self::Alu {
                        op,
                        s: true,
                        operand: Operand2::Imm,
                    },
                    _ => Self::Alu {
                        op,
                        s,
                        operand: Operand2::Imm,
                    },
                }
            }
            2 | 3 => {
                let reg = hi >> 5 == 3;
                if reg && lo & 1 != 0 {
                    return Self::Ill;
                }
                let p = hi & 0x10 != 0;
                let u = hi & 0x08 != 0;
                let byte = hi & 0x04 != 0;
                let w = hi & 0x02 != 0;
                let load = hi & 0x01 != 0;
                let translated = !p && w;
                let op = match (translated, byte, load) {
                    (false, false, false) => WordOp::Str,
                    (false, false, true) => WordOp::Ldr,
                    (false, true, false) => WordOp::Strb,
                    (false, true, true) => WordOp::Ldrb,
                    (true, false, false) => WordOp::Strt,
                    (true, false, true) => WordOp::Ldrt,
                    (true, true, false) => WordOp::Strbt,
                    (true, true, true) => WordOp::Ldrbt,
                };
                let offset = if reg {
                    WordOffset::Reg(Shift::from_bits(lo >> 1))
                } else {
                    WordOffset::Imm
                };
                Self::Word {
                    op,
                    offset,
                    p,
                    u,
                    w: p && w,
                }
            }
            4 => Self::Block {
                load: hi & 0x01 != 0,
                s: hi & 0x04 != 0,
                dir: BlockDir::from_pu(hi & 0x10 != 0, hi & 0x08 != 0),
                w: hi & 0x02 != 0,
            },
            5 => {
                if hi & 0x10 == 0 {
                    Self::B
                } else {
                    Self::Bl
                }
            }
            6 => {
                if hi & 1 != 0 {
                    Self::Ldc
                } else {
                    Self::Stc
                }
            }
            _ => {
                if hi & 0x10 != 0 {
                    Self::Swi
                } else if lo & 1 == 0 {
                    Self::Cdp
                } else if hi & 1 != 0 {
                    Self::Mrc
                } else {
                    Self::Mcr
                }
            }
        }
    }

    /// Rows 0x00-0x1F: the register data-processing blocks with the multiply, halfword and misc slots.
    const fn row_000(hi: u32, lo: u32) -> Self {
        let op = AluOp::from_bits(hi >> 1);
        let s = hi & 1 != 0;
        if op.is_test() && !s {
            // the S-clear test rows: -10-, -12-, -14-, -16-
            return match (hi, lo) {
                (0x10, 0x0) => Self::Mrs { spsr: false },
                (0x10, 0x9) => Self::Swp { byte: false },
                (0x12, 0x0) => Self::Msr {
                    spsr: false,
                    imm: false,
                },
                (0x12, 0x1) => Self::Bx,
                (0x12, 0x7) => Self::Bkpt,
                (0x14, 0x0) => Self::Mrs { spsr: true },
                (0x14, 0x9) => Self::Swp { byte: true },
                (0x16, 0x0) => Self::Msr { spsr: true, imm: false },
                (_, 0xB) => half(hi, HalfOp::Strh),
                _ => Self::Ill,
            };
        }
        let alu_s = s || op.is_test();
        match lo {
            0x9 => {
                if hi < 0x10 {
                    mul_row(hi)
                } else {
                    Self::Ill
                }
            }
            0xB => {
                if s {
                    half(hi, HalfOp::Ldrh)
                } else {
                    half(hi, HalfOp::Strh)
                }
            }
            0xD => {
                if s {
                    half(hi, HalfOp::Ldrsb)
                } else {
                    Self::Ill
                }
            }
            0xF => {
                if s {
                    half(hi, HalfOp::Ldrsh)
                } else {
                    Self::Ill
                }
            }
            _ => Self::Alu {
                op,
                s: alu_s,
                operand: Operand2::Reg(Shift::from_bits(lo >> 1)),
            },
        }
    }

    /// The class of an opcode, ignoring its condition.
    #[must_use]
    pub const fn of_opcode(op: u32) -> Self {
        Self::of_index(arm_index(op))
    }

    /// The handler's name as mGBA's emitter spells it (without the `_ARMInstruction` prefix).
    #[must_use]
    pub const fn mgba_name(self) -> MgbaName {
        MgbaName(self)
    }
}

/// [`ArmClass::mgba_name`]: `Display`s the emitter's handler name.
#[derive(Copy, Clone, Debug)]
pub struct MgbaName(ArmClass);

impl fmt::Display for MgbaName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let flag = |f: &mut fmt::Formatter<'_>, on: bool, s: &str| if on { f.write_str(s) } else { Ok(()) };
        match self.0 {
            ArmClass::Alu { op, s, operand } => {
                f.write_str(op.name())?;
                flag(f, s && !op.is_test(), "S")?;
                match operand {
                    Operand2::Reg(sh) => write!(f, "_{}", sh.name()),
                    Operand2::Imm => f.write_str("I"),
                }
            }
            ArmClass::Mul { op, s } => {
                f.write_str(op.name())?;
                flag(f, s, "S")
            }
            ArmClass::Half { op, imm, p, u, w } => {
                f.write_str(op.name())?;
                flag(f, imm, "I")?;
                flag(f, p, "P")?;
                flag(f, u, "U")?;
                flag(f, w, "W")
            }
            ArmClass::Word { op, offset, p, u, w } => {
                f.write_str(op.name())?;
                match offset {
                    WordOffset::Imm => f.write_str("I")?,
                    WordOffset::Reg(sh) => write!(f, "_{}_", sh.name())?,
                }
                flag(f, p, "P")?;
                flag(f, u, "U")?;
                flag(f, w, "W")
            }
            ArmClass::Block { load, s, dir, w } => {
                f.write_str(if load { "LDM" } else { "STM" })?;
                flag(f, s, "S")?;
                f.write_str(dir.name())?;
                flag(f, w, "W")
            }
            ArmClass::Swp { byte } => f.write_str(if byte { "SWPB" } else { "SWP" }),
            ArmClass::Mrs { spsr } => f.write_str(if spsr { "MRSR" } else { "MRS" }),
            ArmClass::Msr { spsr, imm } => {
                f.write_str("MSR")?;
                flag(f, spsr, "R")?;
                flag(f, imm, "I")
            }
            ArmClass::Bx => f.write_str("BX"),
            ArmClass::Bkpt => f.write_str("BKPT"),
            ArmClass::B => f.write_str("B"),
            ArmClass::Bl => f.write_str("BL"),
            ArmClass::Swi => f.write_str("SWI"),
            ArmClass::Stc => f.write_str("STC"),
            ArmClass::Ldc => f.write_str("LDC"),
            ArmClass::Cdp => f.write_str("CDP"),
            ArmClass::Mcr => f.write_str("MCR"),
            ArmClass::Mrc => f.write_str("MRC"),
            ArmClass::Ill => f.write_str("ILL"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An opcode whose dispatch index is `index` and whose other fields are zero (condition AL).
    const fn opcode_of_index(index: u16) -> u32 {
        0xE000_0000 | (((index as u32) & 0xFF0) << 16) | (((index as u32) & 0xF) << 4)
    }

    #[test]
    fn index_round_trip() {
        for i in 0..0x1000u16 {
            assert_eq!(arm_index(opcode_of_index(i)), i);
        }
    }

    #[test]
    fn spot_classes() {
        // mov r0, #0x2A; add r2, r0, r1; ldr r0, [r1, #4]!; ldmia sp!, {r4, pc}; bx lr; swi; mrs; msr
        assert_eq!(
            ArmClass::of_opcode(0xE3A0_002A),
            ArmClass::Alu {
                op: AluOp::Mov,
                s: false,
                operand: Operand2::Imm
            }
        );
        assert_eq!(
            ArmClass::of_opcode(0xE080_2001),
            ArmClass::Alu {
                op: AluOp::Add,
                s: false,
                operand: Operand2::Reg(Shift::Lsl)
            }
        );
        assert_eq!(ArmClass::of_opcode(0xE12F_FF1E), ArmClass::Bx);
        assert_eq!(ArmClass::of_opcode(0xEF00_0000), ArmClass::Swi);
        assert_eq!(ArmClass::of_opcode(0xE10F_0000), ArmClass::Mrs { spsr: false });
        assert_eq!(ArmClass::of_opcode(0xE14F_0000), ArmClass::Mrs { spsr: true });
        assert_eq!(
            ArmClass::of_opcode(0xE129_F000),
            ArmClass::Msr {
                spsr: false,
                imm: false
            }
        );
        assert_eq!(
            ArmClass::of_opcode(0xE321_F01F),
            ArmClass::Msr { spsr: false, imm: true }
        );
        assert_eq!(
            ArmClass::of_opcode(0xE1A0_0000),
            ArmClass::Alu {
                op: AluOp::Mov,
                s: false,
                operand: Operand2::Reg(Shift::Lsl)
            }
        );
    }
}
