// SPDX-License-Identifier: MPL-2.0

//! A disassembler for ARMv4T, ARM and Thumb.
//!
//! The syntax is conventional ARM assembly in lower case: `mnemonic{s}{cond}` for ARM (`addseq`), the pre-UAL
//! Thumb forms (`lsl r0, r1, #2`), registers `r0`–`r12`, `sp`, `lr`, `pc`, immediates in hex, branch targets as
//! absolute addresses computed from the instruction's own address. Encodings that belong to a later architecture
//! (ARMv5T's `BLX`, `CLZ`, `BKPT`; ARMv5TE's DSP forms, `LDRD`/`STRD`, `PLD`, the `2` coprocessor forms, marked
//! `(v5)`; ARMv6) decode to their mnemonic; a word that is undefined everywhere prints as `.word`. A Thumb `BL` or
//! `BLX` prints as its two halves.

use core::fmt::{self, Write as _};

use crate::arm::{AluOp, BlockDir, Shift};
use crate::b_offset;
use crate::cond;

/// A register name.
struct R(u32);

impl fmt::Display for R {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 & 0xF {
            13 => f.write_str("sp"),
            14 => f.write_str("lr"),
            15 => f.write_str("pc"),
            n => write!(f, "r{n}"),
        }
    }
}

/// A register list `{r0, r4-r7, lr}`.
struct RList(u32);

impl fmt::Display for RList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("{")?;
        let mut first = true;
        let mut i = 0;
        while i < 16 {
            if self.0 & (1 << i) == 0 {
                i += 1;
                continue;
            }
            let mut j = i;
            while j + 1 < 16 && self.0 & (1 << (j + 1)) != 0 && j + 1 < 13 {
                j += 1;
            }
            if !first {
                f.write_str(", ")?;
            }
            first = false;
            if j >= i + 2 {
                write!(f, "{}-{}", R(i), R(j))?;
                i = j + 1;
            } else {
                write!(f, "{}", R(i))?;
                i += 1;
            }
        }
        f.write_str("}")
    }
}

/// A signed hex immediate `#0x10` / `#-0x10`.
struct SImm(bool, u32);

impl fmt::Display for SImm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 {
            write!(f, "#{:#x}", self.1)
        } else {
            write!(f, "#-{:#x}", self.1)
        }
    }
}

/// A name of `crate::arm`'s enums (upper case, as mGBA's handlers spell it) in the disassembly's lower case.
struct Lower(&'static str);

impl fmt::Display for Lower {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.chars().try_for_each(|c| f.write_char(c.to_ascii_lowercase()))
    }
}

/// `Rm{, <shift> #n}` for an immediate shift amount (the data-processing and single-transfer register operand).
fn fmt_shifted_imm(f: &mut fmt::Formatter<'_>, op: u32) -> fmt::Result {
    let rm = op & 0xF;
    let shift = Shift::from_bits(op >> 5);
    let amount = (op >> 7) & 0x1F;
    write!(f, "{}", R(rm))?;
    match (shift, amount) {
        (Shift::Lsl, 0) => Ok(()),
        (Shift::Ror, 0) => f.write_str(", rrx"),
        (Shift::Lsr | Shift::Asr, 0) => write!(f, ", {} #32", Lower(shift.name())),
        _ => write!(f, ", {} #{amount}", Lower(shift.name())),
    }
}

/// One ARM instruction at `addr`: `Display` prints it.
#[derive(Copy, Clone, Debug)]
pub struct ArmInsn {
    /// The opcode.
    pub op: u32,
    /// Its address.
    pub addr: u32,
}

/// Disassembles an ARM opcode at `addr`.
#[must_use]
pub const fn arm(op: u32, addr: u32) -> ArmInsn {
    ArmInsn { op, addr }
}

impl fmt::Display for ArmInsn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let op = self.op;
        let c = cond::suffix(op >> 28);
        let rn = (op >> 16) & 0xF;
        let rd = (op >> 12) & 0xF;
        let rs = (op >> 8) & 0xF;
        let rm = op & 0xF;
        let hi = (op >> 20) & 0xFF;
        let lo = (op >> 4) & 0xF;
        if op >> 28 == 0xF {
            return fmt_unconditional(f, op, self.addr);
        }
        match hi >> 5 {
            0 | 1 => {
                let imm = hi >> 5 == 1;
                if !imm && lo == 0x9 {
                    if hi < 0x10 {
                        let s = if hi & 1 != 0 { "s" } else { "" };
                        return match hi >> 1 {
                            0 => write!(f, "mul{s}{c} {}, {}, {}", R(rn), R(rm), R(rs)),
                            1 => write!(f, "mla{s}{c} {}, {}, {}, {}", R(rn), R(rm), R(rs), R(rd)),
                            4..=7 => {
                                let name = ["umull", "umlal", "smull", "smlal"][((hi >> 1) - 4) as usize];
                                write!(f, "{name}{s}{c} {}, {}, {}, {}", R(rd), R(rn), R(rm), R(rs))
                            }
                            _ => word(f, op),
                        };
                    }
                    if hi == 0x10 || hi == 0x14 {
                        let b = if hi == 0x14 { "b" } else { "" };
                        return write!(f, "swp{b}{c} {}, {}, [{}]", R(rd), R(rm), R(rn));
                    }
                    return word(f, op);
                }
                if !imm && lo & 0x9 == 0x9 {
                    return fmt_half(f, op, c);
                }
                let aop = (op >> 21) & 0xF;
                let s = op & (1 << 20) != 0;
                if (8..=11).contains(&aop) && !s {
                    return fmt_misc(f, op, c);
                }
                let name = Lower(AluOp::from_bits(aop).name());
                let sfx = if s && !(8..=11).contains(&aop) { "s" } else { "" };
                write!(f, "{name}{sfx}{c} ")?;
                match aop {
                    8..=11 => write!(f, "{}, ", R(rn))?,
                    13 | 15 => write!(f, "{}, ", R(rd))?,
                    _ => write!(f, "{}, {}, ", R(rd), R(rn))?,
                }
                if imm {
                    let rot = ((op >> 8) & 0xF) * 2;
                    write!(f, "#{:#x}", (op & 0xFF).rotate_right(rot))
                } else if op & 0x10 != 0 {
                    write!(f, "{}, {} {}", R(rm), Lower(Shift::from_bits(op >> 5).name()), R(rs))
                } else {
                    fmt_shifted_imm(f, op)
                }
            }
            2 | 3 => {
                if hi >> 5 == 3 && op & 0x10 != 0 {
                    return word(f, op);
                }
                let p = op & (1 << 24) != 0;
                let u = op & (1 << 23) != 0;
                let b = if op & (1 << 22) != 0 { "b" } else { "" };
                let w = op & (1 << 21) != 0;
                let l = op & (1 << 20) != 0;
                let t = if !p && w { "t" } else { "" };
                write!(f, "{}{b}{t}{c} {}, [{}", if l { "ldr" } else { "str" }, R(rd), R(rn))?;
                let reg = hi >> 5 == 3;
                let sign = if u { "" } else { "-" };
                if p {
                    if reg {
                        write!(f, ", {sign}")?;
                        fmt_shifted_imm(f, op)?;
                        write!(f, "]{}", if w { "!" } else { "" })?;
                    } else if op & 0xFFF != 0 || !u {
                        write!(f, ", {}]{}", SImm(u, op & 0xFFF), if w { "!" } else { "" })?;
                    } else {
                        write!(f, "]{}", if w { "!" } else { "" })?;
                    }
                    if rn == 15 && !reg && !w {
                        let target = if u {
                            self.addr.wrapping_add(8).wrapping_add(op & 0xFFF)
                        } else {
                            self.addr.wrapping_add(8).wrapping_sub(op & 0xFFF)
                        };
                        write!(f, " ; {target:#010x}")?;
                    }
                    Ok(())
                } else if reg {
                    write!(f, "], {sign}")?;
                    fmt_shifted_imm(f, op)
                } else {
                    write!(f, "], {}", SImm(u, op & 0xFFF))
                }
            }
            4 => {
                let p = op & (1 << 24) != 0;
                let u = op & (1 << 23) != 0;
                let s = if op & (1 << 22) != 0 { "^" } else { "" };
                let w = if op & (1 << 21) != 0 { "!" } else { "" };
                let l = op & (1 << 20) != 0;
                let dir = Lower(BlockDir::from_pu(p, u).name());
                write!(
                    f,
                    "{}{dir}{c} {}{w}, {}{s}",
                    if l { "ldm" } else { "stm" },
                    R(rn),
                    RList(op & 0xFFFF)
                )
            }
            5 => {
                let target = self.addr.wrapping_add(8).wrapping_add(b_offset(op));
                write!(f, "b{}{c} {target:#010x}", if op & (1 << 24) != 0 { "l" } else { "" })
            }
            6 => {
                // LDC/STC (MCRR/MRRC on v5TE share C4/C5)
                if hi == 0xC4 || hi == 0xC5 {
                    let name = if hi == 0xC5 { "mrrc" } else { "mcrr" };
                    return write!(
                        f,
                        "{name}{c} p{}, {}, {}, {}, c{}",
                        rs,
                        (op >> 4) & 0xF,
                        R(rd),
                        R(rn),
                        rm
                    );
                }
                fmt_coproc_ldst(f, op, c)
            }
            _ => {
                if op & (1 << 24) != 0 {
                    return write!(f, "swi{c} #{:#x}", op & 0x00FF_FFFF);
                }
                fmt_coproc(f, op, c)
            }
        }
    }
}

fn word(f: &mut fmt::Formatter<'_>, op: u32) -> fmt::Result {
    write!(f, ".word {op:#010x}")
}

/// The halfword and signed transfers (and v5TE's LDRD/STRD in their slots).
fn fmt_half(f: &mut fmt::Formatter<'_>, op: u32, c: &str) -> fmt::Result {
    let p = op & (1 << 24) != 0;
    let u = op & (1 << 23) != 0;
    let i = op & (1 << 22) != 0;
    let w = op & (1 << 21) != 0;
    let l = op & (1 << 20) != 0;
    let rn = (op >> 16) & 0xF;
    let rd = (op >> 12) & 0xF;
    let name = match ((op >> 5) & 3, l) {
        (1, false) => "strh",
        (1, true) => "ldrh",
        (2, true) => "ldrsb",
        (3, true) => "ldrsh",
        (2, false) => "ldrd",
        (3, false) => "strd",
        _ => return word(f, op),
    };
    write!(f, "{name}{c} {}, [{}", R(rd), R(rn))?;
    let sign = if u { "" } else { "-" };
    let imm8 = ((op >> 4) & 0xF0) | (op & 0xF);
    if p {
        if i {
            if imm8 != 0 || !u {
                write!(f, ", {}", SImm(u, imm8))?;
            }
        } else {
            write!(f, ", {sign}{}", R(op & 0xF))?;
        }
        write!(f, "]{}", if w { "!" } else { "" })
    } else if i {
        write!(f, "], {}", SImm(u, imm8))
    } else {
        write!(f, "], {sign}{}", R(op & 0xF))
    }
}

/// The S-clear TST/TEQ/CMP/CMN rows: MRS, MSR, BX and the later forms that live there.
fn fmt_misc(f: &mut fmt::Formatter<'_>, op: u32, c: &str) -> fmt::Result {
    let hi = (op >> 20) & 0xFF;
    let lo = (op >> 4) & 0xF;
    let rd = (op >> 12) & 0xF;
    let rm = op & 0xF;
    let rn = (op >> 16) & 0xF;
    let rs = (op >> 8) & 0xF;
    let psr = if op & (1 << 22) != 0 { "spsr" } else { "cpsr" };
    let fields = |f: &mut fmt::Formatter<'_>| -> fmt::Result {
        write!(f, "{psr}_")?;
        for (bit, ch) in [(19, 'f'), (18, 's'), (17, 'x'), (16, 'c')] {
            if op & (1 << bit) != 0 {
                write!(f, "{ch}")?;
            }
        }
        Ok(())
    };
    if (hi >> 5) == 1 {
        // immediate rows: MSR (TEQ/CMN) or v6 MOVW/MOVT (TST/CMP)
        if hi == 0x32 || hi == 0x36 {
            write!(f, "msr{c} ")?;
            fields(f)?;
            let rot = ((op >> 8) & 0xF) * 2;
            return write!(f, ", #{:#x}", (op & 0xFF).rotate_right(rot));
        }
        let name = if hi == 0x30 { "movw" } else { "movt" };
        return write!(f, "{name}{c} {}, #{:#x}", R(rd), ((op >> 4) & 0xF000) | (op & 0xFFF));
    }
    match (hi, lo) {
        (0x10 | 0x14, 0x0) => write!(f, "mrs{c} {}, {psr}", R(rd)),
        (0x12 | 0x16, 0x0) => {
            write!(f, "msr{c} ")?;
            fields(f)?;
            write!(f, ", {}", R(rm))
        }
        (0x12, 0x1) => write!(f, "bx{c} {}", R(rm)),
        (0x12, 0x2) => write!(f, "bxj{c} {}", R(rm)),
        (0x12, 0x3) => write!(f, "blx{c} {}", R(rm)),
        (0x16, 0x1) => write!(f, "clz{c} {}, {}", R(rd), R(rm)),
        (0x12, 0x7) => write!(f, "bkpt #{:#x}", ((op >> 4) & 0xFFF0) | (op & 0xF)),
        (_, 0x5) => {
            let name = ["qadd", "qsub", "qdadd", "qdsub"][((hi >> 1) & 3) as usize];
            write!(f, "{name}{c} {}, {}, {}", R(rd), R(rm), R(rn))
        }
        (_, 0x8 | 0xA | 0xC | 0xE) => {
            let x = if op & (1 << 5) != 0 { "t" } else { "b" };
            let y = if op & (1 << 6) != 0 { "t" } else { "b" };
            match hi {
                0x10 => write!(f, "smla{x}{y}{c} {}, {}, {}, {}", R(rn), R(rm), R(rs), R(rd)),
                0x12 if op & (1 << 5) == 0 => write!(f, "smlaw{y}{c} {}, {}, {}, {}", R(rn), R(rm), R(rs), R(rd)),
                0x12 => write!(f, "smulw{y}{c} {}, {}, {}", R(rn), R(rm), R(rs)),
                0x14 => write!(f, "smlal{x}{y}{c} {}, {}, {}, {}", R(rd), R(rn), R(rm), R(rs)),
                _ => write!(f, "smul{x}{y}{c} {}, {}, {}", R(rn), R(rm), R(rs)),
            }
        }
        _ => word(f, op),
    }
}

/// LDC/STC.
fn fmt_coproc_ldst(f: &mut fmt::Formatter<'_>, op: u32, c: &str) -> fmt::Result {
    let p = op & (1 << 24) != 0;
    let u = op & (1 << 23) != 0;
    let n = if op & (1 << 22) != 0 { "l" } else { "" };
    let w = op & (1 << 21) != 0;
    let l = op & (1 << 20) != 0;
    let rn = (op >> 16) & 0xF;
    let crd = (op >> 12) & 0xF;
    let cp = (op >> 8) & 0xF;
    let off = (op & 0xFF) * 4;
    write!(f, "{}{n}{c} p{cp}, c{crd}, [{}", if l { "ldc" } else { "stc" }, R(rn))?;
    if p {
        write!(f, ", {}]{}", SImm(u, off), if w { "!" } else { "" })
    } else if w {
        write!(f, "], {}", SImm(u, off))
    } else {
        write!(f, "], {{{:#x}}}", op & 0xFF)
    }
}

/// CDP/MCR/MRC.
fn fmt_coproc(f: &mut fmt::Formatter<'_>, op: u32, c: &str) -> fmt::Result {
    let crn = (op >> 16) & 0xF;
    let rd = (op >> 12) & 0xF;
    let cp = (op >> 8) & 0xF;
    let op2 = (op >> 5) & 7;
    let crm = op & 0xF;
    if op & 0x10 == 0 {
        write!(f, "cdp{c} p{cp}, {}, c{rd}, c{crn}, c{crm}, {op2}", (op >> 20) & 0xF)
    } else {
        let name = if op & (1 << 20) != 0 { "mrc" } else { "mcr" };
        write!(
            f,
            "{name}{c} p{cp}, {}, {}, c{crn}, c{crm}, {op2}",
            (op >> 21) & 7,
            R(rd)
        )
    }
}

/// The condition-NV space: ARMv5's unconditional instructions (never executed on ARMv4T).
fn fmt_unconditional(f: &mut fmt::Formatter<'_>, op: u32, addr: u32) -> fmt::Result {
    match (op >> 25) & 7 {
        0b101 => {
            let off = b_offset(op) | ((op >> 23) & 2);
            write!(f, "blx {:#010x}", addr.wrapping_add(8).wrapping_add(off))
        }
        0b110 => {
            f.write_str("(v5) ")?;
            fmt_coproc_ldst(f, op, "2")
        }
        0b111 if op & (1 << 24) == 0 => {
            f.write_str("(v5) ")?;
            fmt_coproc(f, op, "2")
        }
        0b010 | 0b011 if op & 0x0D70_F000 == 0x0550_F000 => write!(f, "pld [{}]", R((op >> 16) & 0xF)),
        _ => word(f, op),
    }
}

/// One Thumb halfword at `addr` (a `BL` or `BLX` prefix alone prints as its half).
#[derive(Copy, Clone, Debug)]
pub struct ThumbInsn {
    /// The halfword.
    pub op: u16,
    /// Its address.
    pub addr: u32,
}

/// Disassembles a Thumb halfword at `addr`.
#[must_use]
pub const fn thumb(op: u16, addr: u32) -> ThumbInsn {
    ThumbInsn { op, addr }
}

impl fmt::Display for ThumbInsn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let op = u32::from(self.op);
        let rd = op & 7;
        let rs = (op >> 3) & 7;
        let rn6 = (op >> 6) & 7;
        let imm5 = (op >> 6) & 0x1F;
        let r8 = (op >> 8) & 7;
        let imm8 = op & 0xFF;
        match op >> 11 {
            0..=2 => {
                let name = ["lsl", "lsr", "asr"][(op >> 11) as usize];
                let n = if imm5 == 0 && op >> 11 != 0 { 32 } else { imm5 };
                write!(f, "{name} {}, {}, #{n}", R(rd), R(rs))
            }
            3 => {
                let name = if op & (1 << 9) != 0 { "sub" } else { "add" };
                if op & (1 << 10) != 0 {
                    write!(f, "{name} {}, {}, #{rn6}", R(rd), R(rs))
                } else {
                    write!(f, "{name} {}, {}, {}", R(rd), R(rs), R(rn6))
                }
            }
            4..=7 => {
                let name = ["mov", "cmp", "add", "sub"][((op >> 11) & 3) as usize];
                write!(f, "{name} {}, #{imm8:#x}", R(r8))
            }
            8 => {
                if op & 0x400 == 0 {
                    let names = [
                        "and", "eor", "lsl", "lsr", "asr", "adc", "sbc", "ror", "tst", "neg", "cmp", "cmn", "orr",
                        "mul", "bic", "mvn",
                    ];
                    return write!(f, "{} {}, {}", names[((op >> 6) & 0xF) as usize], R(rd), R(rs));
                }
                let hd = rd | ((op >> 4) & 8);
                let hm = (op >> 3) & 0xF;
                match (op >> 8) & 3 {
                    0 => write!(f, "add {}, {}", R(hd), R(hm)),
                    1 => write!(f, "cmp {}, {}", R(hd), R(hm)),
                    2 => write!(f, "mov {}, {}", R(hd), R(hm)),
                    _ => {
                        let name = if op & 0x80 != 0 { "blx" } else { "bx" };
                        write!(f, "{name} {}", R(hm))
                    }
                }
            }
            9 => {
                let target = (self.addr.wrapping_add(4) & !3).wrapping_add(imm8 * 4);
                write!(f, "ldr {}, [pc, #{:#x}] ; {target:#010x}", R(r8), imm8 * 4)
            }
            10 | 11 => {
                let names = ["str", "strh", "strb", "ldrsb", "ldr", "ldrh", "ldrb", "ldrsh"];
                write!(
                    f,
                    "{} {}, [{}, {}]",
                    names[((op >> 9) & 7) as usize],
                    R(rd),
                    R(rs),
                    R(rn6)
                )
            }
            12..=17 => {
                let (name, scale) = match op >> 11 {
                    12 => ("str", 4),
                    13 => ("ldr", 4),
                    14 => ("strb", 1),
                    15 => ("ldrb", 1),
                    16 => ("strh", 2),
                    _ => ("ldrh", 2),
                };
                write!(f, "{name} {}, [{}, #{:#x}]", R(rd), R(rs), imm5 * scale)
            }
            18 | 19 => {
                let name = if op & 0x800 != 0 { "ldr" } else { "str" };
                write!(f, "{name} {}, [sp, #{:#x}]", R(r8), imm8 * 4)
            }
            20 => write!(f, "add {}, pc, #{:#x}", R(r8), imm8 * 4),
            21 => write!(f, "add {}, sp, #{:#x}", R(r8), imm8 * 4),
            22 | 23 => match (op >> 8) & 0xF {
                0 => {
                    let name = if op & 0x80 != 0 { "sub" } else { "add" };
                    write!(f, "{name} sp, #{:#x}", (op & 0x7F) * 4)
                }
                4 | 5 => write!(f, "push {}", RList(imm8 | if op & 0x100 != 0 { 1 << 14 } else { 0 })),
                0xC | 0xD => write!(f, "pop {}", RList(imm8 | if op & 0x100 != 0 { 1 << 15 } else { 0 })),
                0xE => write!(f, "bkpt #{imm8:#x}"),
                _ => write!(f, ".hword {:#06x}", self.op),
            },
            24 | 25 => {
                let name = if op & 0x800 != 0 { "ldmia" } else { "stmia" };
                write!(f, "{name} {}!, {}", R(r8), RList(imm8))
            }
            26 | 27 => {
                let c = (op >> 8) & 0xF;
                match c {
                    0xE => write!(f, ".hword {:#06x} ; undefined", self.op),
                    0xF => write!(f, "swi #{imm8:#x}"),
                    _ => {
                        let off = ((imm8 as u8 as i8 as i32) << 1) as u32;
                        write!(
                            f,
                            "b{} {:#010x}",
                            cond::suffix(c),
                            self.addr.wrapping_add(4).wrapping_add(off)
                        )
                    }
                }
            }
            28 => {
                let off = ((((op & 0x7FF) << 21) as i32) >> 20) as u32;
                write!(f, "b {:#010x}", self.addr.wrapping_add(4).wrapping_add(off))
            }
            29 => write!(f, "blx (suffix) #{:#x}", (op & 0x7FF) << 1),
            30 => {
                let off = ((((op & 0x7FF) << 21) as i32) >> 9) as u32;
                write!(f, "bl (prefix) lr = pc + {:#x}", off)
            }
            _ => write!(f, "bl (suffix) #{:#x}", (op & 0x7FF) << 1),
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::format;
    use std::string::String;

    use super::*;

    fn a(op: u32) -> String {
        format!("{}", arm(op, 0x1000))
    }

    fn t(op: u16) -> String {
        format!("{}", thumb(op, 0x1000))
    }

    #[test]
    fn arm_forms() {
        assert_eq!(a(0xE3A0_002A), "mov r0, #0x2a");
        assert_eq!(a(0xE080_2001), "add r2, r0, r1");
        assert_eq!(a(0xE25E_F004), "subs pc, lr, #0x4");
        assert_eq!(a(0xE032_3041), "eors r3, r2, r1, asr #32");
        assert_eq!(a(0xE5B1_0004), "ldr r0, [r1, #0x4]!");
        assert_eq!(a(0xE491_1004), "ldr r1, [r1], #0x4");
        assert_eq!(a(0xE521_0004), "str r0, [r1, #-0x4]!");
        assert_eq!(a(0xE881_8001), "stmia r1, {r0, pc}");
        assert_eq!(a(0xE8D0_6000), "ldmia r0, {sp, lr}^");
        assert_eq!(a(0xE8BD_40F0), "ldmia sp!, {r4-r7, lr}");
        assert_eq!(a(0xE12F_FF1E), "bx lr");
        assert_eq!(a(0xEAFF_FFFE), "b 0x00001000");
        assert_eq!(a(0xE10F_0000), "mrs r0, cpsr");
        assert_eq!(a(0xE321_F01F), "msr cpsr_c, #0x1f");
        assert_eq!(a(0xE16F_F000), "msr spsr_fsxc, r0");
        assert_eq!(a(0xE010_0291), "muls r0, r1, r2");
        assert_eq!(a(0xE090_0291), "umulls r0, r0, r1, r2");
        assert_eq!(a(0xE140_2091), "swpb r2, r1, [r0]");
        assert_eq!(a(0xE1D1_00BE), "ldrh r0, [r1, #0xe]");
        assert_eq!(a(0xEE07_0F1A), "mcr p15, 0, r0, c7, c10, 0");
        assert_eq!(a(0xEF12_3456), "swi #0x123456");
        assert_eq!(a(0x1AFF_FFFB), "bne 0x00000ff4");
        assert_eq!(a(0xE12F_FF33), "blx r3");
    }

    #[test]
    fn thumb_forms() {
        assert_eq!(t(0x0088), "lsl r0, r1, #2");
        assert_eq!(t(0x4348), "mul r0, r1");
        assert_eq!(t(0x4730), "bx r6");
        assert_eq!(t(0x47B0), "blx r6");
        assert_eq!(t(0xBC0F), "pop {r0-r3}");
        assert_eq!(t(0xB50F), "push {r0-r3, lr}");
        assert_eq!(t(0xD203), "bcs 0x0000100a");
        assert_eq!(t(0xDF12), "swi #0x12");
        assert_eq!(t(0x78D8), "ldrb r0, [r3, #0x3]");
        assert_eq!(t(0x4801), "ldr r0, [pc, #0x4] ; 0x00001008");
        assert_eq!(t(0xC90F), "ldmia r1!, {r0-r3}");
        assert_eq!(t(0xF000), "bl (prefix) lr = pc + 0x0");
        assert_eq!(t(0xF87A), "bl (suffix) #0xf4");
    }
}
