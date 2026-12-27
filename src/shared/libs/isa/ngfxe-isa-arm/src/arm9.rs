// SPDX-License-Identifier: MPL-2.0

//! The ARM9TDMI's cycle counts: what an executed instruction costs ([`arm_cycles`], [`thumb_cycles`]), a multiply's
//! early termination ([`multiplier`]) and the load interlocks ([`arm_load`], [`thumb_load`], [`interlock`]). Each is a
//! pure function of encodings, so an interpreter and a translator charge the same.
//!
//! The counts are the ARM9TDMI Technical Reference Manual's (ARM DDI 0180A, chapter 7, "Instruction Cycle Summary and
//! Interlocks", Table 7.2), for an instruction whose condition passed:
//!
//! | Instruction | Cycles |
//! |---|---|
//! | data processing | 1; 2 with a register-specified shift; 3 writing the PC, 4 with a register-specified shift |
//! | `MRS` | 1 |
//! | `MSR` | 1 when only the flags field is written, else 3 |
//! | `LDR` and the byte, halfword and signed loads | 1; 5 into the PC |
//! | `STR` and the byte and halfword stores | 1 |
//! | `LDM` | 2 for one register, `n` for `n` > 1; `n` + 4 with the PC |
//! | `STM` | 2 for one register, `n` for `n` > 1 |
//! | `SWP`, `SWPB` | 2 |
//! | `B`, `BL`, `BX` | 3 |
//! | `SWI`, an undefined instruction | 3 |
//! | `MUL`, `MLA` | 2 + `m` |
//! | `UMULL`, `UMLAL`, `SMULL`, `SMLAL` | 3 + `m` |
//! | `MCR`; `MRC` | `b` + 1; `MRC` to the PC `b` + 3 |
//! | `CDP`; `LDC`, `STC` | `b` + 1; `b` + `n` |
//!
//! A Thumb instruction costs what the ARM instruction it stands for does: `PUSH` and `POP` are `STM` and `LDM`, a
//! conditional branch taken is a branch, `BL`'s first half is a data operation and its second a branch. The table lists
//! executed instructions only; one whose condition fails takes one cycle, as on every ARM core.
//!
//! What the manual does not give, chosen here \[S\]: a coprocessor's busy-wait `b` is 0 (no CP15 timing is documented);
//! a transfer the coprocessor answers costs one cycle a word; an exception's entry outside an instruction (an
//! interrupt, a prefetch abort in an instruction's place, a data abort after one) costs [`ENTRY`] cycles, the refill of
//! a branch. `MULS` and `MLAS` cost what `MUL` and `MLA` do (the table's "all cases").
//!
//! **Interlocks** (§7.2): an instruction that needs a register an earlier one is still loading waits. A word load's
//! register used by the next instruction costs one cycle more; a byte's or a halfword's two, or one when only the
//! instruction after the next uses it and the next is a one-cycle data operation that does not write it; a load
//! multiple's last register (the highest: the lowest is transferred first) one; `SWPB`'s byte one; an `MRC`'s
//! register one. "Uses" is read as an operand: a store's data is not among them. The cost is the load's, decided by
//! the encodings of the instructions after it ([`interlock`]); which instruction actually runs next (an interrupt may
//! come between) is not read.

use crate::arm::{AluOp, ArmClass, HalfOp, MulOp, Operand2, WordOffset};
use crate::thumb::{ThumbAluOp, ThumbClass};

/// The units a cycle counts in where time is kept in eighths of a cycle (the TI925T's, whose memory costs a fraction
/// of a cycle an instruction): a core's count and a translated block's alike.
pub const UNITS: u32 = 8;

/// The block a load's interlock reads the instructions after it in: 1 KiB, aligned. An instruction past it is not
/// read (and costs the load nothing), so the reading never leaves the memory a core fetches the load from.
pub const BLOCK: u32 = 0x400;

/// Whether `a` lies in the [`BLOCK`] of `from`.
#[must_use]
pub const fn same_block(from: u32, a: u32) -> bool {
    (from ^ a) & !(BLOCK - 1) == 0
}

/// The cycles an exception's entry costs outside an instruction: an interrupt's, a prefetch abort's in an instruction's
/// place, a data abort's after the instruction \[S: a branch's refill\].
pub const ENTRY: u32 = 3;

/// The cycles an instruction whose condition fails costs.
pub const FAILED: u32 = 1;

/// The cycles an undefined instruction or a `SWI` costs, its exception's entry included.
pub const TRAP: u32 = 3;

/// Register `r` of a four-bit field at bit `at`.
const fn reg_at(op: u32, at: u32) -> u32 {
    (op >> at) & 0xF
}

/// A register set's bit for register `r`.
const fn bit(r: u32) -> u16 {
    1 << (r & 0xF)
}

/// A load multiple's or store multiple's cycles for `n` registers, the PC among them or not (`n` 0 counts as the one
/// register an empty list transfers).
const fn block(n: u32, load_pc: bool) -> u32 {
    let n = if n == 0 { 1 } else { n };
    if load_pc {
        n + 4
    } else if n == 1 {
        2
    } else {
        n
    }
}

/// A long multiply: `UMULL`, `UMLAL`, `SMULL`, `SMLAL`.
const fn long(m: MulOp) -> bool {
    !matches!(m, MulOp::Mul | MulOp::Mla)
}

/// The cycles of the executed ARM instruction `op` of class `class` (its condition passed): Table 7.2's row, without a
/// multiply's `m` ([`multiplier`]) or a load's interlock ([`interlock`]). A coprocessor instruction is the one the
/// coprocessor answers; one it refuses is undefined ([`TRAP`]).
#[must_use]
pub const fn arm_cycles(op: u32, class: ArmClass) -> u32 {
    let rd = reg_at(op, 12);
    match class {
        ArmClass::Alu { op: a, operand, .. } => {
            let by_reg = matches!(operand, Operand2::Reg(_)) && op & 0x10 != 0;
            // a test operation writes no register, the PC included
            let pc = rd == 15 && !a.is_test();
            1 + by_reg as u32 + if pc { 2 } else { 0 }
        }
        ArmClass::Mul { op: m, .. } => {
            if long(m) {
                3
            } else {
                2
            }
        }
        ArmClass::Word { op: w, .. } => {
            if w.is_load() && rd == 15 {
                5
            } else {
                1
            }
        }
        ArmClass::Half { op: h, .. } => {
            if h.is_load() && rd == 15 {
                5
            } else {
                1
            }
        }
        ArmClass::Block { load, .. } => {
            let list = op & 0xFFFF;
            // an empty list transfers the PC alone
            let pc = list == 0 || list & 0x8000 != 0;
            block(list.count_ones(), load && pc)
        }
        ArmClass::Swp { .. } => 2,
        ArmClass::Mrs { .. } => 1,
        ArmClass::Msr { .. } => {
            // the control, extension and status fields (bits 16-18): more than the flags
            if op & 0x0007_0000 != 0 { 3 } else { 1 }
        }
        ArmClass::Bx | ArmClass::B | ArmClass::Bl => 3,
        ArmClass::Swi | ArmClass::Bkpt | ArmClass::Ill => TRAP,
        ArmClass::Mcr | ArmClass::Cdp => 1,
        ArmClass::Mrc => {
            if rd == 15 {
                3
            } else {
                1
            }
        }
        ArmClass::Ldc | ArmClass::Stc => 1,
    }
}

/// The cycles of the Thumb instruction `op` of class `class`, `taken` for a conditional branch whose condition held:
/// the ARM instruction's it stands for, without a multiply's `m` or a load's interlock.
#[must_use]
pub const fn thumb_cycles(op: u16, class: ThumbClass, taken: bool) -> u32 {
    let op = op as u32;
    let list = op & 0xFF;
    match class {
        // the shifts by a register, and the multiply (2 + m)
        ThumbClass::Alu(ThumbAluOp::Lsl | ThumbAluOp::Lsr | ThumbAluOp::Asr | ThumbAluOp::Ror | ThumbAluOp::Mul) => 2,
        ThumbClass::Alu(_) => 1,
        ThumbClass::Add4 { h1, .. } | ThumbClass::Mov3 { h1, .. } => {
            if h1 && op & 7 == 7 {
                3
            } else {
                1
            }
        }
        ThumbClass::Bx | ThumbClass::B | ThumbClass::Bl2 => 3,
        ThumbClass::Bcond(_) => {
            if taken {
                3
            } else {
                FAILED
            }
        }
        ThumbClass::Push | ThumbClass::Stmia => block(list.count_ones(), false),
        ThumbClass::PushR => block(list.count_ones() + 1, false),
        ThumbClass::Pop => block(list.count_ones(), false),
        // an empty list loads the PC alone
        ThumbClass::Ldmia => block(list.count_ones(), list == 0),
        ThumbClass::PopR => block(list.count_ones() + 1, true),
        ThumbClass::Swi | ThumbClass::Bkpt | ThumbClass::Ill => TRAP,
        _ => 1,
    }
}

/// A multiply's early termination `m` by its multiplier operand `rs` (ARM's `Rs`; Thumb's `MUL Rd, Rs` multiplies by
/// `Rd`): 1 when bits 31-8 are all zero or all one, 2 for bits 31-16, 3 for bits 31-24, else 4; for an unsigned long
/// multiply (`UMULL`, `UMLAL`, `signed` false) all zero only.
#[must_use]
pub const fn multiplier(rs: u32, signed: bool) -> u32 {
    let mut m = 1;
    let mut k = 8;
    while k < 32 {
        let top = rs >> k;
        if !(top == 0 || (signed && top == u32::MAX >> k)) {
            m += 1;
        }
        k += 8;
    }
    m
}

/// Whether the ARM multiply `m` terminates early on a signed operand: all but `UMULL` and `UMLAL`.
#[must_use]
pub const fn signed(m: MulOp) -> bool {
    !matches!(m, MulOp::Umull | MulOp::Umlal)
}

/// What an instruction asks of the registers before it ([`interlock`]): the registers it reads as operands, a store's
/// data not among them; and, for a one-cycle data operation that cannot branch, the register it writes.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Uses {
    /// The registers read, bit `i` register `i`.
    pub reads: u16,
    /// A one-cycle data operation: the register it writes, or 16 for none; `None` for any other instruction.
    pub plain: Option<u8>,
}

impl Uses {
    /// Nothing read; not a one-cycle data operation.
    pub const NONE: Uses = Uses { reads: 0, plain: None };

    /// Reads `reads`; not a one-cycle data operation.
    const fn reads(reads: u16) -> Uses {
        Uses { reads, plain: None }
    }

    /// A one-cycle data operation reading `reads` and writing `rd` (16: none).
    const fn plain(reads: u16, rd: u32) -> Uses {
        Uses {
            reads,
            plain: Some(rd as u8),
        }
    }
}

/// What the ARM instruction `op` of class `class` asks of the registers before it.
#[must_use]
pub const fn arm_uses(op: u32, class: ArmClass) -> Uses {
    let (rm, rs, rd, rn) = (reg_at(op, 0), reg_at(op, 8), reg_at(op, 12), reg_at(op, 16));
    match class {
        ArmClass::Alu { op: a, operand, .. } => {
            let mut r = 0;
            if !matches!(a, AluOp::Mov | AluOp::Mvn) {
                r |= bit(rn);
            }
            let mut by_reg = false;
            if let Operand2::Reg(_) = operand {
                r |= bit(rm);
                if op & 0x10 != 0 {
                    r |= bit(rs);
                    by_reg = true;
                }
            }
            if by_reg || (rd == 15 && !a.is_test()) {
                Uses::reads(r)
            } else {
                Uses::plain(r, if a.is_test() { 16 } else { rd })
            }
        }
        // `rd`'s field is MLA's accumulator and a long multiply's low word; `rn`'s the result's (high) word
        ArmClass::Mul { op: m, .. } => {
            let acc = match m {
                MulOp::Mla => bit(rd),
                MulOp::Umlal | MulOp::Smlal => bit(rd) | bit(rn),
                _ => 0,
            };
            Uses::reads(bit(rm) | bit(rs) | acc)
        }
        ArmClass::Word { offset, .. } => match offset {
            WordOffset::Imm => Uses::reads(bit(rn)),
            WordOffset::Reg(_) => Uses::reads(bit(rn) | bit(rm)),
        },
        ArmClass::Half { imm, .. } => {
            if imm {
                Uses::reads(bit(rn))
            } else {
                Uses::reads(bit(rn) | bit(rm))
            }
        }
        ArmClass::Block { .. } | ArmClass::Swp { .. } | ArmClass::Ldc | ArmClass::Stc => Uses::reads(bit(rn)),
        ArmClass::Msr { imm, .. } => {
            if imm {
                Uses::NONE
            } else {
                Uses::reads(bit(rm))
            }
        }
        ArmClass::Bx => Uses::reads(bit(rm)),
        _ => Uses::NONE,
    }
}

/// What the Thumb instruction `op` of class `class` asks of the registers before it.
#[must_use]
pub const fn thumb_uses(op: u16, class: ThumbClass) -> Uses {
    let op = op as u32;
    let (rd, rs, rn, r8) = (op & 7, (op >> 3) & 7, (op >> 6) & 7, (op >> 8) & 7);
    const SP: u32 = 13;
    const LR: u32 = 14;
    match class {
        ThumbClass::Lsl1 | ThumbClass::Lsr1 | ThumbClass::Asr1 | ThumbClass::Add1 | ThumbClass::Sub1 => {
            Uses::plain(bit(rs), rd)
        }
        ThumbClass::Add3 | ThumbClass::Sub3 => Uses::plain(bit(rs) | bit(rn), rd),
        ThumbClass::Mov1 => Uses::plain(0, r8),
        ThumbClass::Cmp1 => Uses::plain(bit(r8), 16),
        ThumbClass::Add2 | ThumbClass::Sub2 => Uses::plain(bit(r8), r8),
        ThumbClass::Alu(a) => match a {
            ThumbAluOp::Lsl | ThumbAluOp::Lsr | ThumbAluOp::Asr | ThumbAluOp::Ror | ThumbAluOp::Mul => {
                Uses::reads(bit(rd) | bit(rs))
            }
            ThumbAluOp::Neg | ThumbAluOp::Mvn => Uses::plain(bit(rs), rd),
            ThumbAluOp::Tst | ThumbAluOp::Cmp | ThumbAluOp::Cmn => Uses::plain(bit(rd) | bit(rs), 16),
            _ => Uses::plain(bit(rd) | bit(rs), rd),
        },
        ThumbClass::Add4 { h1, h2 } | ThumbClass::Mov3 { h1, h2 } | ThumbClass::Cmp3 { h1, h2 } => {
            let d = rd + if h1 { 8 } else { 0 };
            let m = rs + if h2 { 8 } else { 0 };
            match class {
                ThumbClass::Cmp3 { .. } => Uses::plain(bit(d) | bit(m), 16),
                ThumbClass::Add4 { .. } if d != 15 => Uses::plain(bit(d) | bit(m), d),
                ThumbClass::Mov3 { .. } if d != 15 => Uses::plain(bit(m), d),
                ThumbClass::Add4 { .. } => Uses::reads(bit(d) | bit(m)),
                _ => Uses::reads(bit(m)),
            }
        }
        ThumbClass::Bx => Uses::reads(bit((op >> 3) & 0xF)),
        ThumbClass::Str2
        | ThumbClass::Strh2
        | ThumbClass::Strb2
        | ThumbClass::Ldrsb
        | ThumbClass::Ldr2
        | ThumbClass::Ldrh2
        | ThumbClass::Ldrb2
        | ThumbClass::Ldrsh => Uses::reads(bit(rs) | bit(rn)),
        ThumbClass::Str1
        | ThumbClass::Ldr1
        | ThumbClass::Strb1
        | ThumbClass::Ldrb1
        | ThumbClass::Strh1
        | ThumbClass::Ldrh1 => Uses::reads(bit(rs)),
        ThumbClass::Str3 | ThumbClass::Ldr4 => Uses::reads(bit(SP)),
        ThumbClass::Add5 => Uses::plain(0, r8),
        ThumbClass::Add6 => Uses::plain(bit(SP), r8),
        ThumbClass::Add7 | ThumbClass::Sub4 => Uses::plain(bit(SP), SP),
        ThumbClass::Push | ThumbClass::PushR | ThumbClass::Pop | ThumbClass::PopR => Uses::reads(bit(SP)),
        ThumbClass::Stmia | ThumbClass::Ldmia => Uses::reads(bit(r8)),
        ThumbClass::Bl1 => Uses::plain(0, LR),
        ThumbClass::Bl2 => Uses::reads(bit(LR)),
        _ => Uses::NONE,
    }
}

/// [`thumb_uses`] for the 64 instructions of one Thumb index (`thumb_index`): which of the two register fields below the
/// index are read or written, and what is read or written whatever they hold.
#[derive(Copy, Clone)]
struct ThumbForm {
    /// The registers read whatever the fields hold.
    reads: u16,
    /// 1 where bits 5..3 name a register read, 0x100 where they name one of the upper eight, else 0.
    rs: u16,
    /// The same of bits 2..0.
    rd: u16,
    /// [`Uses::plain`]'s register: itself up to 16, [`FORM_RD`] with 0 or 8 to add to bits 2..0, or [`FORM_NOT_PLAIN`].
    plain: u8,
}

/// In [`ThumbForm::plain`]: the register is bits 2..0's, and 8 more with bit 3 set.
const FORM_RD: u8 = 0x20;
/// In [`ThumbForm::plain`]: not a one-cycle data operation.
const FORM_NOT_PLAIN: u8 = 0xFF;

impl ThumbForm {
    /// Index `i`'s form, from [`thumb_uses`] with the fields at `v` and `7 - v` for each `v`: a field is read where its
    /// register is, whichever it is.
    const fn of(i: u16) -> ThumbForm {
        let class = ThumbClass::of_index(i);
        let (mut fixed, mut rs, mut rd) = (0xFFFFu16, [true; 2], [true; 2]);
        let mut v = 0;
        while v < 8 {
            let r = thumb_uses(i << 6 | v << 3 | (7 - v), class).reads;
            fixed &= r;
            let (s, d) = (r >> v, r >> (7 - v));
            rs = [rs[0] && s & 1 != 0, rs[1] && s & 0x100 != 0];
            rd = [rd[0] && d & 1 != 0, rd[1] && d & 0x100 != 0];
            v += 1;
        }
        let (w0, w1) = (thumb_uses(i << 6, class).plain, thumb_uses(i << 6 | 1, class).plain);
        ThumbForm {
            reads: fixed,
            rs: rs[0] as u16 | (rs[1] as u16) << 8,
            rd: rd[0] as u16 | (rd[1] as u16) << 8,
            plain: match (w0, w1) {
                (Some(a), Some(b)) if a == b => a,
                (Some(a), _) => FORM_RD | a,
                (None, _) => FORM_NOT_PLAIN,
            },
        }
    }
}

/// The forms, by index.
static THUMB_FORMS: [ThumbForm; 0x400] = {
    let mut t = [ThumbForm::of(0); 0x400];
    let mut i = 1;
    while i < 0x400 {
        t[i] = ThumbForm::of(i as u16);
        i += 1;
    }
    t
};

/// [`thumb_uses`] of `op`, from a table: for a core that asks at every load it runs.
#[inline]
#[must_use]
pub fn thumb_uses_of(op: u16) -> Uses {
    let f = &THUMB_FORMS[usize::from(op >> 6)];
    let (rd, rs) = (op & 7, op >> 3 & 7);
    let w = if f.plain & 0xE0 == FORM_RD {
        (f.plain & 8) + rd as u8
    } else {
        f.plain
    };
    Uses {
        reads: f.reads | f.rs << rs | f.rd << rd,
        // a write of the PC is a branch
        plain: if w == 15 || w == FORM_NOT_PLAIN { None } else { Some(w) },
    }
}

/// A load's interlock ([`interlock`]): its register, and the cycles a use costs by the next instruction and by the
/// one after it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Load {
    /// The register the next instructions wait for.
    pub reg: u8,
    /// Its use by the next instruction.
    pub next: u8,
    /// Its use by the instruction after the next, the next a one-cycle data operation that does not write it.
    pub then: u8,
}

/// A word load's interlock.
const fn word(reg: u32) -> Option<Load> {
    Some(Load {
        reg: reg as u8,
        next: 1,
        then: 0,
    })
}

/// A byte's or a halfword's.
const fn narrow(reg: u32) -> Option<Load> {
    Some(Load {
        reg: reg as u8,
        next: 2,
        then: 1,
    })
}

/// The highest register of a non-empty list, the one a load multiple transfers last.
const fn last(list: u32) -> u32 {
    31 - list.leading_zeros()
}

/// The interlock of the executed ARM instruction `op` of class `class`, where it loads a register (not the PC: a load
/// into the PC is a branch).
#[must_use]
pub const fn arm_load(op: u32, class: ArmClass) -> Option<Load> {
    let rd = reg_at(op, 12);
    match class {
        ArmClass::Word { op: w, .. } if w.is_load() && rd != 15 => {
            if matches!(w, crate::arm::WordOp::Ldrb | crate::arm::WordOp::Ldrbt) {
                narrow(rd)
            } else {
                word(rd)
            }
        }
        ArmClass::Half { op: h, .. } if !matches!(h, HalfOp::Strh) && rd != 15 => narrow(rd),
        ArmClass::Block { load: true, .. } if op & 0xFFFF != 0 && op & 0x8000 == 0 => word(last(op & 0xFFFF)),
        ArmClass::Swp { byte: true } => word(rd),
        ArmClass::Mrc if rd != 15 => word(rd),
        _ => None,
    }
}

/// The interlock of the executed Thumb instruction `op` of class `class`, where it loads a register.
#[must_use]
pub const fn thumb_load(op: u16, class: ThumbClass) -> Option<Load> {
    let op = op as u32;
    let list = op & 0xFF;
    match class {
        ThumbClass::Ldr1 | ThumbClass::Ldr2 => word(op & 7),
        ThumbClass::Ldr3 | ThumbClass::Ldr4 => word((op >> 8) & 7),
        ThumbClass::Ldrb1
        | ThumbClass::Ldrh1
        | ThumbClass::Ldrb2
        | ThumbClass::Ldrh2
        | ThumbClass::Ldrsb
        | ThumbClass::Ldrsh => narrow(op & 7),
        ThumbClass::Pop | ThumbClass::Ldmia if list != 0 => word(last(list)),
        _ => None,
    }
}

/// The interlock cycles load `l` costs before `next` and `then`, the two instructions after it in memory (`then`
/// `None` where it is not read).
#[must_use]
pub const fn interlock(l: Load, next: Uses, then: Option<Uses>) -> u32 {
    let r = l.reg as u16;
    if next.reads >> r & 1 != 0 {
        return l.next as u32;
    }
    match (next.plain, then) {
        (Some(w), Some(t)) if l.then != 0 && w as u16 != r && t.reads >> r & 1 != 0 => l.then as u32,
        _ => 0,
    }
}

/// Whether `l`'s cost can depend on the instruction after the next (the next a one-cycle data operation that does
/// not write its register): read the second one only then.
#[must_use]
pub const fn reads_then(l: Load, next: Uses) -> bool {
    match next.plain {
        Some(w) => l.then != 0 && w != l.reg && next.reads >> l.reg & 1 == 0,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arm::{ArmClass, BlockDir, WordOp};

    fn arm(op: u32) -> u32 {
        arm_cycles(op, ArmClass::of_opcode(op))
    }

    fn thumb(op: u16, taken: bool) -> u32 {
        thumb_cycles(op, ThumbClass::of_opcode(op), taken)
    }

    /// Table 7.2's rows, one encoding each.
    #[test]
    fn the_arm_rows() {
        for (op, want, what) in [
            (0xE081_0002u32, 1, "ADD r0, r1, r2"),
            (0xE081_0312, 2, "ADD r0, r1, r2, LSL r3"),
            (0xE1A0_F00E, 3, "MOV pc, lr"),
            (0xE1B0_F00E, 3, "MOVS pc, lr"),
            (0xE081_F312, 4, "ADD pc, r1, r2, LSL r3"),
            (0xE15F_F00E, 1, "CMP pc, lr with the PC's field: a test writes no PC"),
            (0xE591_0004, 1, "LDR r0, [r1, #4]"),
            (0xE5D1_0004, 1, "LDRB"),
            (0xE1D1_00B4, 1, "LDRH"),
            (0xE591_F004, 5, "LDR pc"),
            (0xE581_0004, 1, "STR"),
            (0xE1C1_00B4, 1, "STRH"),
            (0xE891_0001, 2, "LDMIA r1, {r0}"),
            (0xE891_0003, 2, "LDMIA r1, {r0, r1}"),
            (0xE891_00FF, 8, "LDMIA r1, {r0-r7}"),
            (0xE8BD_8010, 6, "LDMIA sp!, {r4, pc}"),
            (0xE891_8000, 5, "LDMIA r1, {pc}"),
            (0xE92D_4000, 2, "STMDB sp!, {lr}"),
            (0xE92D_4FF0, 9, "STMDB sp!, {r4-r11, lr}"),
            (0xE101_0092, 2, "SWP"),
            (0xE10F_0000, 1, "MRS"),
            (0xE128_F001, 1, "MSR CPSR_f"),
            (0xE121_F001, 3, "MSR CPSR_c"),
            (0xEA00_0000, 3, "B"),
            (0xEB00_0000, 3, "BL"),
            (0xE12F_FF1E, 3, "BX lr"),
            (0xEF00_0000, 3, "SWI"),
            (0xE000_0291, 2, "MUL (m apart)"),
            (0xE080_0291, 3, "UMULL (m apart)"),
            (0xEE01_0F10, 1, "MCR p15"),
            (0xEE11_0F10, 1, "MRC p15"),
            (0xEE11_FF10, 3, "MRC p15 to the PC"),
        ] {
            assert_eq!(arm(op), want, "{what} ({op:#010X})");
        }
    }

    /// The Thumb instructions cost what their ARM ones do.
    #[test]
    fn the_thumb_rows() {
        for (op, taken, want, what) in [
            (0x1888u16, false, 1, "ADDS r0, r1, r2"),
            (0x4088, false, 2, "LSLS r0, r1 (a shift by a register)"),
            (0x4348, false, 2, "MULS r0, r1 (m apart)"),
            (0x4687, false, 3, "MOV pc, r0"),
            (0x4487, false, 3, "ADD pc, r0"),
            (0x4680, false, 1, "MOV r8, r0"),
            (0x4770, false, 3, "BX lr"),
            (0x6808, false, 1, "LDR r0, [r1]"),
            (0x7808, false, 1, "LDRB r0, [r1]"),
            (0x6008, false, 1, "STR r0, [r1]"),
            (0xB510, false, 2, "PUSH {r4, lr}"),
            (0xB500, false, 2, "PUSH {lr}"),
            (0xB5F0, false, 5, "PUSH {r4-r7, lr}"),
            (0xBC10, false, 2, "POP {r4}"),
            (0xBD10, false, 6, "POP {r4, pc}"),
            (0xBD00, false, 5, "POP {pc}"),
            (0xC903, false, 2, "LDMIA r1!, {r0, r1}"),
            (0xD0FE, true, 3, "BEQ taken"),
            (0xD0FE, false, 1, "BEQ not taken"),
            (0xE7FE, false, 3, "B"),
            (0xF000, false, 1, "BL's first half"),
            (0xF800, false, 3, "BL's second half"),
            (0xDF00, false, 3, "SWI"),
        ] {
            assert_eq!(thumb(op, taken), want, "{what} ({op:#06X})");
        }
    }

    /// `m` at each boundary of the multiplier operand, signed and unsigned.
    #[test]
    fn the_multiplier_terminates_early() {
        for (rs, s, u) in [
            (0u32, 1, 1),
            (0xFF, 1, 1),
            (0x100, 2, 2),
            (0xFFFF, 2, 2),
            (0x1_0000, 3, 3),
            (0xFF_FFFF, 3, 3),
            (0x100_0000, 4, 4),
            (0xFFFF_FFFF, 1, 4),
            (0xFFFF_FF80, 1, 4),
            (0xFFFF_8000, 2, 4),
            (0xFF80_0000, 3, 4),
            (0x8000_0000, 4, 4),
        ] {
            assert_eq!((multiplier(rs, true), multiplier(rs, false)), (s, u), "{rs:#X}");
        }
        assert!(signed(MulOp::Smull) && signed(MulOp::Mla) && !signed(MulOp::Umlal));
    }

    /// The table's answer is the function's, for every Thumb instruction.
    #[test]
    fn the_table_of_thumb_uses_says_what_the_function_does() {
        for op in 0..=u16::MAX {
            assert_eq!(
                thumb_uses_of(op),
                thumb_uses(op, ThumbClass::of_opcode(op)),
                "{op:#06X}"
            );
        }
    }

    /// The interlocks: a word load used next, a byte load used next and second next, a load multiple's last register,
    /// a store's data not a use, an intervening write of the register.
    #[test]
    fn the_interlocks() {
        let tu = |op: u16| thumb_uses(op, ThumbClass::of_opcode(op));
        let tl = |op: u16| thumb_load(op, ThumbClass::of_opcode(op)).expect("a load");
        // LDR r0, [r1]; CMP r0, #0
        assert_eq!(interlock(tl(0x6808), tu(0x2800), None), 1);
        // LDRB r0, [r1]; CMP r0, #0
        assert_eq!(interlock(tl(0x7808), tu(0x2800), None), 2);
        // LDRB r0, [r1]; MOVS r2, #1; CMP r0, #0
        let (l, n) = (tl(0x7808), tu(0x2201));
        assert!(reads_then(l, n));
        assert_eq!(interlock(l, n, Some(tu(0x2800))), 1);
        // ... with the next writing r0: no wait
        assert_eq!(interlock(l, tu(0x2001), Some(tu(0x2800))), 0);
        assert!(!reads_then(l, tu(0x2001)));
        // ... with the next not a one-cycle data operation (a load)
        assert!(!reads_then(l, tu(0x680A)));
        // LDR r0, [r1]; STR r0, [r2]: a store's data
        assert_eq!(interlock(tl(0x6808), tu(0x6010), None), 0);
        // LDR r0, [r1]; STR r2, [r0]: the base
        assert_eq!(interlock(tl(0x6808), tu(0x6002), None), 1);
        // POP {r3, r4}; BX r3: not the last; POP {r3}; BX r3: the last
        assert_eq!(interlock(tl(0xBC18), tu(0x4718), None), 0);
        assert_eq!(interlock(tl(0xBC08), tu(0x4718), None), 1);
        // POP {r4, pc} loads the PC: a branch, no interlock
        assert_eq!(thumb_load(0xBD10, ThumbClass::of_opcode(0xBD10)), None);
        // ARM: LDR r0, [r1]; ADD r2, r0, #1 / LDRH r0, [r1]; ADD r2, r3, r0, LSL #1
        let al = |op: u32| arm_load(op, ArmClass::of_opcode(op)).expect("a load");
        let au = |op: u32| arm_uses(op, ArmClass::of_opcode(op));
        assert_eq!(interlock(al(0xE591_0000), au(0xE280_2001), None), 1);
        assert_eq!(interlock(al(0xE1D1_00B0), au(0xE083_2080), None), 2);
        // LDMIA r1, {r2-r4}; ADD r5, r4, #1: the last register
        assert_eq!(al(0xE891_001C).reg, 4);
        assert_eq!(interlock(al(0xE891_001C), au(0xE284_5001), None), 1);
        // SWP has none, SWPB one; MRC one; LDR pc none
        assert_eq!(arm_load(0xE101_0092, ArmClass::of_opcode(0xE101_0092)), None);
        assert_eq!(al(0xE141_0092).next, 1);
        assert_eq!(al(0xEE11_0F10).reg, 0);
        assert_eq!(arm_load(0xE591_F004, ArmClass::of_opcode(0xE591_F004)), None);
        assert!(matches!(
            ArmClass::of_opcode(0xE891_001C),
            ArmClass::Block {
                load: true,
                dir: BlockDir::Ia,
                ..
            }
        ));
        assert!(matches!(
            ArmClass::of_opcode(0xE5D1_0004),
            ArmClass::Word { op: WordOp::Ldrb, .. }
        ));
    }
}
