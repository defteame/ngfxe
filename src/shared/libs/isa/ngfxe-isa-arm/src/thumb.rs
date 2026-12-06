// SPDX-License-Identifier: MPL-2.0

//! Thumb decode classes: mGBA's 1,024-entry dispatch table, one class per handler.
//!
//! mGBA dispatches a Thumb halfword through `_thumbTable[opcode >> 6]` (mGBA's `arm.c` `ThumbStep`), laid out
//! by `DECLARE_THUMB_EMITTER_BLOCK` (`include/mgba/internal/arm/emitter-thumb.h`). [`ThumbClass::of_index`] reproduces
//! the layout; [`ThumbClass::mgba_name`] names each class as the emitter names its handler (`LSL1`, `ADD401`, `POPR`,
//! …). ARMv5's `BLX(2)` (`0100 0111 1xxx xxxx`) and `BLX` suffix (`1110 1xxx xxxx xxxx`) are undefined here, as is the
//! ARMv4T undefined slot `1101 1110`; `BKPT` is its own handler (the core raises the undefined instruction exception).
//!
//! Transcribes mGBA's `emitter-thumb.h`: MPL-2.0, Copyright (c) 2013-2014 Jeffrey Pfau.

use core::fmt;

/// The dispatch index of a Thumb halfword.
#[must_use]
#[inline]
pub const fn thumb_index(op: u16) -> u16 {
    op >> 6
}

/// The sixteen format-4 ALU operations (`0100 00oo oo`), in opcode order.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum ThumbAluOp {
    And,
    Eor,
    Lsl,
    Lsr,
    Asr,
    Adc,
    Sbc,
    Ror,
    Tst,
    Neg,
    Cmp,
    Cmn,
    Orr,
    Mul,
    Bic,
    Mvn,
}

impl ThumbAluOp {
    /// The operation of opcode bits 9:6.
    #[must_use]
    pub const fn from_bits(bits: u16) -> Self {
        match bits & 0xF {
            0 => Self::And,
            1 => Self::Eor,
            2 => Self::Lsl,
            3 => Self::Lsr,
            4 => Self::Asr,
            5 => Self::Adc,
            6 => Self::Sbc,
            7 => Self::Ror,
            8 => Self::Tst,
            9 => Self::Neg,
            10 => Self::Cmp,
            11 => Self::Cmn,
            12 => Self::Orr,
            13 => Self::Mul,
            14 => Self::Bic,
            _ => Self::Mvn,
        }
    }

    /// mGBA's handler name.
    #[must_use]
    pub const fn mgba_name(self) -> &'static str {
        match self {
            Self::And => "AND",
            Self::Eor => "EOR",
            Self::Lsl => "LSL2",
            Self::Lsr => "LSR2",
            Self::Asr => "ASR2",
            Self::Adc => "ADC",
            Self::Sbc => "SBC",
            Self::Ror => "ROR",
            Self::Tst => "TST",
            Self::Neg => "NEG",
            Self::Cmp => "CMP2",
            Self::Cmn => "CMN",
            Self::Orr => "ORR",
            Self::Mul => "MUL",
            Self::Bic => "BIC",
            Self::Mvn => "MVN",
        }
    }
}

/// One of mGBA's Thumb handlers. Two table indices hold the same handler exactly when their classes are equal.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ThumbClass {
    /// `LSL Rd, Rm, #imm5`.
    Lsl1,
    /// `LSR Rd, Rm, #imm5`.
    Lsr1,
    /// `ASR Rd, Rm, #imm5`.
    Asr1,
    /// `ADD Rd, Rn, Rm`.
    Add3,
    /// `SUB Rd, Rn, Rm`.
    Sub3,
    /// `ADD Rd, Rn, #imm3`.
    Add1,
    /// `SUB Rd, Rn, #imm3`.
    Sub1,
    /// `MOV Rd, #imm8`.
    Mov1,
    /// `CMP Rn, #imm8`.
    Cmp1,
    /// `ADD Rd, #imm8`.
    Add2,
    /// `SUB Rd, #imm8`.
    Sub2,
    /// Format 4: the register ALU operations.
    Alu(ThumbAluOp),
    /// `ADD Rd, Rm` with high registers; `h1`/`h2` are bits 7 and 6.
    Add4 {
        /// Rd is a high register.
        h1: bool,
        /// Rm is a high register.
        h2: bool,
    },
    /// `CMP Rn, Rm` with high registers.
    Cmp3 {
        /// Rn is a high register.
        h1: bool,
        /// Rm is a high register.
        h2: bool,
    },
    /// `MOV Rd, Rm` with high registers.
    Mov3 {
        /// Rd is a high register.
        h1: bool,
        /// Rm is a high register.
        h2: bool,
    },
    /// `BX Rm`.
    Bx,
    /// `LDR Rd, [PC, #imm8*4]`.
    Ldr3,
    /// `STR Rd, [Rn, Rm]`.
    Str2,
    /// `STRH Rd, [Rn, Rm]`.
    Strh2,
    /// `STRB Rd, [Rn, Rm]`.
    Strb2,
    /// `LDRSB Rd, [Rn, Rm]`.
    Ldrsb,
    /// `LDR Rd, [Rn, Rm]`.
    Ldr2,
    /// `LDRH Rd, [Rn, Rm]`.
    Ldrh2,
    /// `LDRB Rd, [Rn, Rm]`.
    Ldrb2,
    /// `LDRSH Rd, [Rn, Rm]`.
    Ldrsh,
    /// `STR Rd, [Rn, #imm5*4]`.
    Str1,
    /// `LDR Rd, [Rn, #imm5*4]`.
    Ldr1,
    /// `STRB Rd, [Rn, #imm5]`.
    Strb1,
    /// `LDRB Rd, [Rn, #imm5]`.
    Ldrb1,
    /// `STRH Rd, [Rn, #imm5*2]`.
    Strh1,
    /// `LDRH Rd, [Rn, #imm5*2]`.
    Ldrh1,
    /// `STR Rd, [SP, #imm8*4]`.
    Str3,
    /// `LDR Rd, [SP, #imm8*4]`.
    Ldr4,
    /// `ADD Rd, PC, #imm8*4`.
    Add5,
    /// `ADD Rd, SP, #imm8*4`.
    Add6,
    /// `ADD SP, #imm7*4`.
    Add7,
    /// `SUB SP, #imm7*4`.
    Sub4,
    /// `PUSH {rlist}`.
    Push,
    /// `PUSH {rlist, LR}`.
    PushR,
    /// `POP {rlist}`.
    Pop,
    /// `POP {rlist, PC}`.
    PopR,
    /// `BKPT #imm8` (ARMv5; the core raises the undefined instruction exception).
    Bkpt,
    /// `STMIA Rn!, {rlist}`.
    Stmia,
    /// `LDMIA Rn!, {rlist}`.
    Ldmia,
    /// `B<cond>` for conditions 0-13.
    Bcond(u8),
    /// `SWI #imm8`.
    Swi,
    /// `B` (unconditional).
    B,
    /// The first half of `BL`: `LR = PC + (offset << 12)`.
    Bl1,
    /// The second half of `BL`.
    Bl2,
    /// An undefined slot.
    Ill,
}

impl ThumbClass {
    /// The class of dispatch index `index` (the halfword's bits 15:6): `DECLARE_THUMB_EMITTER_BLOCK`.
    #[must_use]
    pub const fn of_index(index: u16) -> Self {
        let i = index & 0x3FF;
        match i >> 5 {
            0x00 => Self::Lsl1,
            0x01 => Self::Lsr1,
            0x02 => Self::Asr1,
            0x03 => match (i >> 3) & 3 {
                0 => Self::Add3,
                1 => Self::Sub3,
                2 => Self::Add1,
                _ => Self::Sub1,
            },
            0x04 => Self::Mov1,
            0x05 => Self::Cmp1,
            0x06 => Self::Add2,
            0x07 => Self::Sub2,
            0x08 => {
                if i < 0x110 {
                    Self::Alu(ThumbAluOp::from_bits(i))
                } else {
                    let h1 = i & 2 != 0;
                    let h2 = i & 1 != 0;
                    match (i >> 2) & 3 {
                        0 => Self::Add4 { h1, h2 },
                        1 => Self::Cmp3 { h1, h2 },
                        2 => Self::Mov3 { h1, h2 },
                        _ => {
                            if i & 2 == 0 {
                                Self::Bx
                            } else {
                                Self::Ill
                            }
                        }
                    }
                }
            }
            0x09 => Self::Ldr3,
            0x0A => match (i >> 3) & 3 {
                0 => Self::Str2,
                1 => Self::Strh2,
                2 => Self::Strb2,
                _ => Self::Ldrsb,
            },
            0x0B => match (i >> 3) & 3 {
                0 => Self::Ldr2,
                1 => Self::Ldrh2,
                2 => Self::Ldrb2,
                _ => Self::Ldrsh,
            },
            0x0C => Self::Str1,
            0x0D => Self::Ldr1,
            0x0E => Self::Strb1,
            0x0F => Self::Ldrb1,
            0x10 => Self::Strh1,
            0x11 => Self::Ldrh1,
            0x12 => Self::Str3,
            0x13 => Self::Ldr4,
            0x14 => Self::Add5,
            0x15 => Self::Add6,
            0x16 => match (i >> 2) & 7 {
                0 => {
                    if i & 2 == 0 {
                        Self::Add7
                    } else {
                        Self::Sub4
                    }
                }
                4 => Self::Push,
                5 => Self::PushR,
                _ => Self::Ill,
            },
            0x17 => match (i >> 2) & 7 {
                4 => Self::Pop,
                5 => Self::PopR,
                6 => Self::Bkpt,
                _ => Self::Ill,
            },
            0x18 => Self::Stmia,
            0x19 => Self::Ldmia,
            0x1A | 0x1B => {
                let cond = ((i >> 2) & 0xF) as u8;
                match cond {
                    0xE => Self::Ill,
                    0xF => Self::Swi,
                    c => Self::Bcond(c),
                }
            }
            0x1C => Self::B,
            0x1D => Self::Ill,
            0x1E => Self::Bl1,
            _ => Self::Bl2,
        }
    }

    /// The class of a halfword.
    #[must_use]
    pub const fn of_opcode(op: u16) -> Self {
        Self::of_index(thumb_index(op))
    }

    /// The handler's name as mGBA's emitter spells it (without the `_ThumbInstruction` prefix).
    #[must_use]
    pub const fn mgba_name(self) -> ThumbMgbaName {
        ThumbMgbaName(self)
    }
}

/// [`ThumbClass::mgba_name`]: `Display`s the emitter's handler name.
#[derive(Copy, Clone, Debug)]
pub struct ThumbMgbaName(ThumbClass);

impl fmt::Display for ThumbMgbaName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let high = |f: &mut fmt::Formatter<'_>, name: &str, h1: bool, h2: bool| {
            write!(f, "{name}{}{}", u8::from(h1), u8::from(h2))
        };
        const CONDS: [&str; 14] = [
            "BEQ", "BNE", "BCS", "BCC", "BMI", "BPL", "BVS", "BVC", "BHI", "BLS", "BGE", "BLT", "BGT", "BLE",
        ];
        let s = match self.0 {
            ThumbClass::Lsl1 => "LSL1",
            ThumbClass::Lsr1 => "LSR1",
            ThumbClass::Asr1 => "ASR1",
            ThumbClass::Add3 => "ADD3",
            ThumbClass::Sub3 => "SUB3",
            ThumbClass::Add1 => "ADD1",
            ThumbClass::Sub1 => "SUB1",
            ThumbClass::Mov1 => "MOV1",
            ThumbClass::Cmp1 => "CMP1",
            ThumbClass::Add2 => "ADD2",
            ThumbClass::Sub2 => "SUB2",
            ThumbClass::Alu(op) => op.mgba_name(),
            ThumbClass::Add4 { h1, h2 } => return high(f, "ADD4", h1, h2),
            ThumbClass::Cmp3 { h1, h2 } => return high(f, "CMP3", h1, h2),
            ThumbClass::Mov3 { h1, h2 } => return high(f, "MOV3", h1, h2),
            ThumbClass::Bx => "BX",
            ThumbClass::Ldr3 => "LDR3",
            ThumbClass::Str2 => "STR2",
            ThumbClass::Strh2 => "STRH2",
            ThumbClass::Strb2 => "STRB2",
            ThumbClass::Ldrsb => "LDRSB",
            ThumbClass::Ldr2 => "LDR2",
            ThumbClass::Ldrh2 => "LDRH2",
            ThumbClass::Ldrb2 => "LDRB2",
            ThumbClass::Ldrsh => "LDRSH",
            ThumbClass::Str1 => "STR1",
            ThumbClass::Ldr1 => "LDR1",
            ThumbClass::Strb1 => "STRB1",
            ThumbClass::Ldrb1 => "LDRB1",
            ThumbClass::Strh1 => "STRH1",
            ThumbClass::Ldrh1 => "LDRH1",
            ThumbClass::Str3 => "STR3",
            ThumbClass::Ldr4 => "LDR4",
            ThumbClass::Add5 => "ADD5",
            ThumbClass::Add6 => "ADD6",
            ThumbClass::Add7 => "ADD7",
            ThumbClass::Sub4 => "SUB4",
            ThumbClass::Push => "PUSH",
            ThumbClass::PushR => "PUSHR",
            ThumbClass::Pop => "POP",
            ThumbClass::PopR => "POPR",
            ThumbClass::Bkpt => "BKPT",
            ThumbClass::Stmia => "STMIA",
            ThumbClass::Ldmia => "LDMIA",
            ThumbClass::Bcond(c) => CONDS[(c & 0xF) as usize % CONDS.len()],
            ThumbClass::Swi => "SWI",
            ThumbClass::B => "B",
            ThumbClass::Bl1 => "BL1",
            ThumbClass::Bl2 => "BL2",
            ThumbClass::Ill => "ILL",
        };
        f.write_str(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spot_classes() {
        assert_eq!(ThumbClass::of_opcode(0x4348), ThumbClass::Alu(ThumbAluOp::Mul));
        assert_eq!(ThumbClass::of_opcode(0x4730), ThumbClass::Bx);
        assert_eq!(ThumbClass::of_opcode(0x47B0), ThumbClass::Ill);
        assert_eq!(ThumbClass::of_opcode(0xDEFF), ThumbClass::Ill);
        assert_eq!(ThumbClass::of_opcode(0xDF00), ThumbClass::Swi);
        assert_eq!(ThumbClass::of_opcode(0xD203), ThumbClass::Bcond(2));
        assert_eq!(ThumbClass::of_opcode(0xBE00), ThumbClass::Bkpt);
        assert_eq!(ThumbClass::of_opcode(0xBC0F), ThumbClass::Pop);
        assert_eq!(ThumbClass::of_opcode(0xBD00), ThumbClass::PopR);
        assert_eq!(ThumbClass::of_opcode(0xB500), ThumbClass::PushR);
        assert_eq!(ThumbClass::of_opcode(0xF000), ThumbClass::Bl1);
        assert_eq!(ThumbClass::of_opcode(0xF87A), ThumbClass::Bl2);
        assert_eq!(ThumbClass::of_opcode(0xE800), ThumbClass::Ill);
        assert_eq!(ThumbClass::of_opcode(0x4478), ThumbClass::Add4 { h1: false, h2: true });
    }
}
