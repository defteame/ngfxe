// SPDX-License-Identifier: MPL-2.0

//! **The ARM instructions** (`arch/exec_arm.rs`). An instruction under a condition has its body in the arm the
//! condition takes, and one that writes r15 leaves there. ARMv4T's loads do not change the state: a value loaded or
//! computed into r15 loses its low two bits, and `BX` alone goes to Thumb. A store writes r15 as the instruction's
//! address + 12.

use alloc::vec::Vec;

use ngfxe_isa_arm::arm::{AluOp, ArmClass, BlockDir, HalfOp, MulOp, Operand2, WordOffset, WordOp};
use ngfxe_isa_arm::{arm9, b_offset};
use ngfxe_xlat::build::ExitKind;
use ngfxe_xlat::field::W;
use ngfxe_xlat::frame::CYCLES;
use ngfxe_xlat::ir::Val;

use super::{CACHES, FC, FNZX, FOLDS, FV, Flow, HELD, Ix, M, PSR, READS, Translated, Use, WRITES, c32, no, wait_in};
use crate::cached::{Transfer, order};

/// What an instruction's body did: its data reads and writes, the target r15 took (checked, [`Ix::jump`]), and its
/// eighths of a cycle when it runs (a multiply's early termination apart: [`multiply`]).
#[derive(Default)]
struct Did {
    reads: u32,
    writes: u32,
    jump: Option<Val>,
    units: i64,
}

/// The register in `op`'s four bits from `at` on.
fn reg_at(op: u32, at: u32) -> usize {
    ((op >> at) & 0xF) as usize
}

/// Why the interpreter keeps `op` of class `class`, its condition aside; `None` for the forms translated here.
fn left(op: u32, class: ArmClass) -> Option<&'static str> {
    let [rm, rs, rd, rn] = [0, 8, 12, 16].map(|at| reg_at(op, at));
    match class {
        ArmClass::Alu { op: a, s, operand } => {
            let by_reg = operand != Operand2::Imm && op & 0x10 != 0;
            let reads_rn = !matches!(a, AluOp::Mov | AluOp::Mvn);
            if a.is_test() && op & (1 << 20) == 0 {
                Some("a test operation without S")
            } else if s && rd == 15 {
                Some("a data processing with S into r15")
            } else if by_reg && (rm == 15 || rs == 15 || rd == 15 || (reads_rn && rn == 15)) {
                Some("a register-specified shift naming r15")
            } else {
                None
            }
        }
        ArmClass::Mul { op: m, .. } => {
            // `rn`'s bits are the result's (a long one's high word's), `rd`'s the accumulator's (the low word's)
            let long = !matches!(m, MulOp::Mul | MulOp::Mla);
            if rm == 15 || rs == 15 || rn == 15 || (m != MulOp::Mul && rd == 15) {
                Some("a multiply naming r15")
            } else if rn == rm || (long && (rd == rm || rd == rn)) {
                Some("a multiply whose registers may not be one")
            } else {
                None
            }
        }
        ArmClass::Word {
            op: wop, offset, p, w, ..
        } => {
            if !matches!(wop, WordOp::Str | WordOp::Ldr | WordOp::Strb | WordOp::Ldrb) {
                Some("a translated transfer")
            } else if rd == 15 && matches!(wop, WordOp::Strb | WordOp::Ldrb) {
                Some("a byte or halfword transfer of r15")
            } else {
                left_address(rn, offset != WordOffset::Imm && rm == 15, !p || w)
            }
        }
        ArmClass::Half { imm, p, w, .. } => {
            if rd == 15 {
                Some("a byte or halfword transfer of r15")
            } else if !p && op & (1 << 21) != 0 {
                Some("a post-indexed halfword transfer with W")
            } else {
                left_address(rn, !imm && rm == 15, !p || w)
            }
        }
        ArmClass::Block { s, .. } => {
            if s {
                Some("LDM^ or STM^")
            } else if rn == 15 {
                Some("a block transfer off r15")
            } else if op & 0xFFFF == 0 {
                Some("an empty register list")
            } else {
                None
            }
        }
        ArmClass::B | ArmClass::Bl | ArmClass::Bx => None,
        ArmClass::Swp { .. } => Some("SWP"),
        ArmClass::Mrs { .. } | ArmClass::Msr { .. } => Some("MRS or MSR"),
        ArmClass::Swi => Some("SWI"),
        ArmClass::Mcr | ArmClass::Mrc | ArmClass::Cdp | ArmClass::Ldc | ArmClass::Stc => Some("a coprocessor's"),
        ArmClass::Bkpt | ArmClass::Ill => Some("an undefined slot"),
    }
}

/// Whether the TI915T's blocks take `op` of a class [`left`] leaves: `MRS` of the CPSR, `MSR` of its flags and control
/// fields, a cache operation (`MCR p15, 0, Rd, c7`, but TI's wait for an interrupt) with the two instructions after it
/// (the second at `pcv`), which the core fetches as it runs, in its 1 KiB block.
fn status_form(op: u32, class: ArmClass, pcv: u32) -> bool {
    match class {
        ArmClass::Mrs { spsr } => !spsr && reg_at(op, 12) != 15,
        // the extension and status fields hold nothing on the die
        ArmClass::Msr { spsr, imm } => !spsr && op & 0x0009_0000 != 0 && (imm || reg_at(op, 0) != 15),
        ArmClass::Mcr => {
            op & 0x0FFF_0F10 == 0x0E07_0F10 && op & 0xFF != 0x90 && arm9::same_block(pcv.wrapping_sub(8), pcv)
        }
        _ => false,
    }
}

/// Whether an instruction of `class` may leave at its side exit: what it waits for is asked at its body's end then.
fn guarded(class: ArmClass) -> bool {
    matches!(
        class,
        ArmClass::Word { .. } | ArmClass::Half { .. } | ArmClass::Block { .. } | ArmClass::Msr { .. } | ArmClass::Mcr
    )
}

/// [`left`] of a single transfer's address: off `rn`, r15 its offset register, the base written back.
fn left_address(rn: usize, rm_is_15: bool, writeback: bool) -> Option<&'static str> {
    if rn == 15 && writeback {
        Some("r15 as a base written back")
    } else if rm_is_15 {
        Some("r15 as a register offset")
    } else {
        None
    }
}

/// The ARM instruction `op`, translated into the block.
pub(super) fn insn(ix: &mut Ix<'_, '_>, op: u32) -> Translated<Flow> {
    let cond = op >> 28;
    if cond == 0xF {
        return Err(no("the NV space"));
    }
    let class = ArmClass::of_opcode(op);
    if let Some(why) = left(op, class)
        && !(ix.at.core.status && status_form(op, class, ix.at.pcv))
    {
        return Err(no(why));
    }
    if !guarded(class) {
        ix.waits();
    }
    let p = ix.cond(cond);
    match p {
        // the condition fails with the flags as the block left them: its line alone is waited for
        Val::C(0) => {
            ix.waits();
            let units = ix.units(arm9::FAILED);
            ix.count(0, 0, units);
            Ok(Flow::Next)
        }
        Val::C(_) => always(ix, op, class),
        Val::V(_) => under(ix, p, op, class),
    }
}

/// The instruction, its condition known to pass.
fn always(ix: &mut Ix<'_, '_>, op: u32, class: ArmClass) -> Translated<Flow> {
    match class {
        ArmClass::B | ArmClass::Bl => {
            let link = class == ArmClass::Bl;
            let (to, lr) = branch(ix, op);
            if link {
                ix.set(14, c32(lr));
            }
            if let Some(f) = ix.follow(to, link) {
                return Ok(f);
            }
            ix.exit_static(to, false, 0, 3);
            Ok(Flow::Ended)
        }
        ArmClass::Bx => {
            let t = ix.reg(reg_at(op, 0));
            ix.bx(t);
            Ok(Flow::Ended)
        }
        _ => {
            if let Some((write, w)) = reaches(ix, op, class) {
                return reach(ix, op, class, write, w);
            }
            if let Some(m) = multiply(ix, op, class) {
                ix.b.count_val(CYCLES, m);
            }
            let d = body(ix, op, class)?;
            if let Some(to) = d.jump {
                ix.leave(to, Val::C(0), d.reads, cycles(ix, d.units));
                return Ok(Flow::Ended);
            }
            ix.count(d.reads, d.writes, d.units);
            Ok(Flow::Next)
        }
    }
}

/// Whether `op` stores, and its width, where a core with caches asks the run's devices for it ([`crate::front::Src::far`]):
/// a single transfer whose value is as wide as the register or its low part, none of r15.
fn reaches(ix: &Ix<'_, '_>, op: u32, class: ArmClass) -> Option<(bool, W)> {
    let pc = ix.at.pcv.wrapping_sub(8);
    if !ix.at.core.cached || reg_at(op, 12) == 15 || reg_at(op, 16) == 15 || !ix.at.src.far(pc) {
        return None;
    }
    match class {
        ArmClass::Word { op: WordOp::Str, .. } => Some((true, W::B32)),
        ArmClass::Word { op: WordOp::Strb, .. } => Some((true, W::B8)),
        ArmClass::Word { op: WordOp::Ldr, .. } => Some((false, W::B32)),
        ArmClass::Word { op: WordOp::Ldrb, .. } => Some((false, W::B8)),
        ArmClass::Half { op: HalfOp::Strh, .. } => Some((true, W::B16)),
        ArmClass::Half { op: HalfOp::Ldrh, .. } => Some((false, W::B16)),
        _ => None,
    }
}

/// The transfer `op` asked of the run's devices ([`crate::cached::Ports::reach`]): refused, the side exit; else the
/// block goes on, or ends behind it where they say so.
fn reach(ix: &mut Ix<'_, '_>, op: u32, class: ArmClass, write: bool, w: W) -> Translated<Flow> {
    let il = ix.interlock(arm9::arm_load(op, class))?;
    let units = ix.units(arm9::arm_cycles(op, class) + il);
    let a = transfer(ix, op, class)?;
    ix.touch(a.at, w)?;
    let (rd, pc) = (reg_at(op, 12), ix.at.pcv.wrapping_sub(8));
    let v = if write { ix.reg(rd) } else { Val::C(0) };
    let now = ix.b.cycles_now();
    let now = ix.b.shl(now, 32);
    let at = ix.b.or(now, a.at);
    let with = ix.b.or(v, Val::C((u64::from(pc) << 32) as i64));
    let t = Transfer {
        write,
        bytes: w.bytes() as u8,
        line: ix.due.line.take().is_some(),
    };
    let r = ix.b.ask(t.ask(), at, with);
    let how = ix.b.shru(r, 60);
    let refused = ix.b.eqz(how);
    ix.guard_bad(refused)?;
    let wait = ix.b.shru(r, 32);
    let wait = ix.b.and(wait, Val::C(0x0FFF_FFFF));
    ix.b.count_val(CYCLES, wait);
    ix.b.count_val(FOLDS, wait);
    if let Some(moved) = a.moved {
        ix.set(reg_at(op, 16), moved);
    }
    if !write {
        ix.set(rd, r);
    }
    ix.count(u32::from(!write), u32::from(write), units);
    let ends = ix.b.shru(how, 1);
    ix.b.if_(
        ends,
        |b| {
            b.exit_with(ExitKind::Recheck, c32(pc.wrapping_add(4)), |_| {});
        },
        |_| {},
    );
    Ok(Flow::Next)
}

/// A multiply's early termination (its eighths, from its operand as the instruction finds it); `None` for another
/// class.
fn multiply(ix: &mut Ix<'_, '_>, op: u32, class: ArmClass) -> Option<Val> {
    let ArmClass::Mul { op: m, .. } = class else {
        return None;
    };
    let rs = ix.reg(reg_at(op, 8));
    Some(ix.multiplier(rs, arm9::signed(m)))
}

/// The cycles of `units` eighths, the window's fold taken off (an exit counts them again with it).
fn cycles(ix: &Ix<'_, '_>, units: i64) -> u32 {
    ((units - ix.at.fold) / i64::from(arm9::UNITS)) as u32
}

/// The instruction under condition `p`: where it passes and the instruction branches the block is left, otherwise it
/// goes on.
fn under(ix: &mut Ix<'_, '_>, p: Val, op: u32, class: ArmClass) -> Translated<Flow> {
    let result = ix.out.result;
    match class {
        ArmClass::B | ArmClass::Bl => {
            let (to, lr) = branch(ix, op);
            ix.exit_static_if(p, to, (class == ArmClass::Bl).then_some(lr));
        }
        ArmClass::Bx => conditional(ix, p, |ix| {
            let t = ix.reg(reg_at(op, 0));
            ix.bx(t);
            Ok(())
        })?,
        _ => {
            // a multiply's early termination, from its operand as the instruction finds it, where it runs
            if let Some(m) = multiply(ix, op, class) {
                let m = ix.b.mul(p, m);
                ix.b.count_val(CYCLES, m);
            }
            let mut d = Did::default();
            conditional(ix, p, |ix| {
                d = body(ix, op, class)?;
                if let Some(to) = d.jump {
                    ix.leave(to, Val::C(0), d.reads, cycles(ix, d.units));
                }
                Ok(())
            })?;
            if d.jump.is_none() {
                // the condition is 0 or 1: the accesses made and the instruction's time, or none and a cycle
                let reads = ix.b.mul(p, c32(d.reads));
                ix.b.count_val(READS, reads);
                let writes = ix.b.mul(p, c32(d.writes));
                ix.b.count_val(WRITES, writes);
                let more = d.units - ix.units(arm9::FAILED);
                let more = ix.b.mul(p, Val::C(more));
                ix.b.count_val(CYCLES, more);
            }
        }
    }
    ix.out.result &= result;
    let units = ix.units(arm9::FAILED);
    ix.count(0, 0, units);
    Ok(Flow::Next)
}

/// `f` in the arm condition `p` takes (an instruction's translation over the same builder, its additions kept).
fn conditional(ix: &mut Ix<'_, '_>, p: Val, f: impl FnOnce(&mut Ix<'_, '_>) -> Translated<()>) -> Translated<()> {
    let at = ix.at;
    let (out, due) = (&mut *ix.out, &mut *ix.due);
    // the line is waited for whether the condition passes or not
    let line = due.line;
    let mut r: Translated<()> = Ok(());
    ix.b.if_(
        p,
        |b| r = f(&mut Ix { b, at, out, due }),
        |b| {
            if let Some(pc) = line {
                wait_in(b, Use::Fetch, c32(pc), 1);
            }
        },
    );
    r
}

/// `B`'s or `BL`'s target, and `BL`'s link: the next instruction.
fn branch(ix: &Ix<'_, '_>, op: u32) -> (u32, u32) {
    (ix.at.pcv.wrapping_add(b_offset(op)), ix.at.pcv.wrapping_sub(4))
}

/// An instruction's body: a form [`left`] lets through, but the branches; its time ([`Did::units`]) by the table, with
/// its load's interlock.
fn body(ix: &mut Ix<'_, '_>, op: u32, class: ArmClass) -> Translated<Did> {
    let il = ix.interlock(arm9::arm_load(op, class))?;
    let units = ix.units(arm9::arm_cycles(op, class) + il);
    let d = body_of(ix, op, class)?;
    ix.waits();
    Ok(Did { units, ..d })
}

/// [`body`]'s code.
fn body_of(ix: &mut Ix<'_, '_>, op: u32, class: ArmClass) -> Translated<Did> {
    match class {
        ArmClass::Alu { op: a, s, operand } => alu(ix, op, a, s, operand),
        ArmClass::Mul { op: m, s } => {
            mul(ix, op, m, s);
            Ok(Did::default())
        }
        ArmClass::Word { op: wop, .. } => {
            let width = if matches!(wop, WordOp::Strb | WordOp::Ldrb) {
                W::B8
            } else {
                W::B32
            };
            let a = transfer(ix, op, class)?;
            if wop.is_load() {
                word_load(ix, op, a, width)
            } else {
                single_store(ix, op, a, width)
            }
        }
        ArmClass::Half { op: hop, .. } => {
            let a = transfer(ix, op, class)?;
            if hop == HalfOp::Strh {
                single_store(ix, op, a, W::B16)
            } else {
                half_load(ix, op, hop, a)
            }
        }
        ArmClass::Block { load, dir, w, .. } => {
            let (rn, list) = (reg_at(op, 16), op & 0xFFFF);
            let words = list.count_ones();
            if load {
                let jump = ix.block_load(rn, list, dir, w, 0xFFFF_FFFC)?;
                Ok(Did {
                    reads: words,
                    jump,
                    ..Did::default()
                })
            } else {
                ix.block_store(rn, list, dir, w)?;
                Ok(Did {
                    writes: words,
                    ..Did::default()
                })
            }
        }
        ArmClass::Mrs { .. } => {
            let [n, z, c, v] = ix.flags_x();
            let mut p = ix.b.ld(PSR);
            for (bit, at) in [(n, 31), (z, 30), (c, 29), (v, 28)] {
                let bit = ix.b.shl(bit, at);
                p = ix.b.or(p, bit);
            }
            ix.set(reg_at(op, 12), p);
            Ok(Did::default())
        }
        ArmClass::Msr { imm, .. } => {
            let v = if imm {
                c32((op & 0xFF).rotate_right((op >> 7) & 0x1E))
            } else {
                ix.reg(reg_at(op, 0))
            };
            status_write(ix, op, v)?;
            Ok(Did::default())
        }
        ArmClass::Mcr => {
            // User's is undefined
            let p = ix.b.ld(PSR);
            let m = ix.b.and(p, Val::C(0x1F));
            let user = ix.b.eq(m, Val::C(0x10));
            ix.guard_bad(user)?;
            if ix.at.core.cached {
                ix.order(op);
            }
            let n = ix.b.ld(CACHES);
            let n = ix.b.add(n, Val::C(1));
            ix.b.st(CACHES, n);
            Ok(Did::default())
        }
        _ => Err(no("a class left to the interpreter")),
    }
}

/// `MSR` of `v` to the CPSR's fields `op` names: the flags; the control field where the mode and the state stay and no
/// interrupt whose line is up is let through (the interpreter's, as in User, which writes the flags alone).
fn status_write(ix: &mut Ix<'_, '_>, op: u32, v: Val) -> Translated<()> {
    if op & (1 << 16) != 0 {
        let p = ix.b.ld(PSR);
        let p = ix.b.copy(p);
        let moves = ix.b.xor(p, v);
        let moves = ix.b.copy(moves);
        let moved = ix.b.and(moves, Val::C(0x3F));
        let m = ix.b.and(p, Val::C(0x1F));
        let user = ix.b.eq(m, Val::C(0x10));
        let held = ix.b.ld(HELD);
        let clear = ix.b.xor(v, Val::C(M));
        let let_in = ix.b.and(held, clear);
        let bad = ix.b.or(moved, let_in);
        let bad = ix.b.or(bad, user);
        ix.guard_bad(bad)?;
        let masks = ix.b.and(moves, Val::C(0xC0));
        let new = ix.b.xor(p, masks);
        ix.b.st(PSR, new);
    }
    if op & (1 << 19) != 0 {
        let n = ix.b.and(v, Val::C(0x8000_0000));
        let z = ix.b.shru(v, 30);
        let z = ix.b.and(z, Val::C(1));
        let nz = ix.b.xor(z, Val::C(1));
        let nz = ix.b.or(n, nz);
        // both: bit 32
        let hi = ix.b.shl(z, 32);
        let n = ix.b.shl(n, 1);
        let both = ix.b.and(hi, n);
        let nz = ix.b.or(nz, both);
        ix.b.st(FNZX, nz);
        ix.out.result = false;
        for (f, at) in [(FC, 29), (FV, 28)] {
            let x = ix.b.shru(v, at);
            let x = ix.b.and(x, Val::C(1));
            ix.b.st(f, x);
        }
    }
    Ok(())
}

/// The flags an S form takes beside N and Z: the shifter's carry out, or a sum's or a difference's carry and overflow.
enum Flags {
    Logic,
    /// `m + n` (+ C): the operands and the sum, unmasked.
    Add(Val, Val, Val),
    /// `m − n − borrow`.
    Sub(Val, Val, Val),
}

/// Data processing: the shifter's operand and the first one, the result, a target in r15 checked before anything is
/// written, the S forms' flags.
fn alu(ix: &mut Ix<'_, '_>, op: u32, a: AluOp, s: bool, operand: Operand2) -> Translated<Did> {
    let (so, carry) = match operand {
        Operand2::Imm => {
            let rot = (op >> 7) & 0x1E;
            let v = (op & 0xFF).rotate_right(rot);
            (c32(v), (rot != 0).then_some(c32(v >> 31)))
        }
        Operand2::Reg(sh) => {
            let v = ix.reg(reg_at(op, 0));
            if op & 0x10 == 0 {
                ix.shift_imm(sh, v, (op >> 7) & 0x1F)
            } else {
                let amount = ix.reg(reg_at(op, 8));
                let amount = ix.b.and(amount, Val::C(0xFF));
                let (v, c) = ix.shift_reg(sh, v, amount);
                (v, Some(c))
            }
        }
    };
    let n = match a {
        AluOp::Mov | AluOp::Mvn => Val::C(0),
        _ => ix.reg(reg_at(op, 16)),
    };
    let (r, flags) = match a {
        AluOp::And | AluOp::Tst => (ix.b.and(n, so), Flags::Logic),
        AluOp::Eor | AluOp::Teq => (ix.b.xor(n, so), Flags::Logic),
        AluOp::Orr => (ix.b.or(n, so), Flags::Logic),
        AluOp::Bic => {
            let not = ix.b.xor(so, Val::C(M));
            (ix.b.and(n, not), Flags::Logic)
        }
        AluOp::Mov => (so, Flags::Logic),
        AluOp::Mvn => (ix.b.xor(so, Val::C(M)), Flags::Logic),
        AluOp::Add | AluOp::Cmn | AluOp::Adc => {
            let mut sum = ix.b.add(n, so);
            if a == AluOp::Adc {
                let c = ix.cflag();
                sum = ix.b.add(sum, c);
            }
            (ix.m32(sum), Flags::Add(n, so, sum))
        }
        AluOp::Sub | AluOp::Cmp | AluOp::Sbc | AluOp::Rsb | AluOp::Rsc => {
            let (x, y) = if matches!(a, AluOp::Rsb | AluOp::Rsc) {
                (so, n)
            } else {
                (n, so)
            };
            let borrow = if matches!(a, AluOp::Sbc | AluOp::Rsc) {
                ix.borrow()
            } else {
                Val::C(0)
            };
            (ix.sub32(x, y, borrow), Flags::Sub(x, y, borrow))
        }
    };
    let rd = reg_at(op, 12);
    if rd == 15 {
        // no S form writes r15 here, and no test operation has the bits (they are its S forms')
        let jump = Some(ix.jump(r, 0xFFFF_FFFC));
        return Ok(Did { jump, ..Did::default() });
    }
    if s {
        match flags {
            Flags::Logic => ix.logic_flags(r, carry),
            Flags::Add(m, n, sum) => ix.add_flags(m, n, sum, r),
            Flags::Sub(m, n, borrow) => ix.sub_flags(m, n, borrow, r),
        }
    }
    if !a.is_test() {
        ix.set(rd, r);
    }
    Ok(Did::default())
}

/// The multiplies: the 32-bit product (and sum), or the 64-bit one over two registers; with S, N and Z of the whole
/// result, C and V as they were.
fn mul(ix: &mut Ix<'_, '_>, op: u32, m: MulOp, s: bool) {
    let [rm, rs, lo, hi] = [0, 8, 12, 16].map(|at| reg_at(op, at));
    let (vm, vs) = (ix.reg(rm), ix.reg(rs));
    match m {
        MulOp::Mul => {
            let p = ix.b.mul(vm, vs);
            product(ix, hi, p, s);
        }
        MulOp::Mla => {
            let p = ix.b.mul(vm, vs);
            let acc = ix.reg(lo);
            let p = ix.b.add(p, acc);
            product(ix, hi, p, s);
        }
        MulOp::Umull | MulOp::Umlal | MulOp::Smull | MulOp::Smlal => {
            let (vm, vs) = if matches!(m, MulOp::Smull | MulOp::Smlal) {
                (ix.b.sext(vm, 32), ix.b.sext(vs, 32))
            } else {
                (vm, vs)
            };
            let mut p = ix.b.mul(vm, vs);
            if matches!(m, MulOp::Umlal | MulOp::Smlal) {
                let (l, h) = (ix.reg(lo), ix.reg(hi));
                let h = ix.b.shl(h, 32);
                let acc = ix.b.or(h, l);
                p = ix.b.add(p, acc);
            }
            let l = ix.m32(p);
            ix.set(lo, l);
            let h = ix.b.shru(p, 32);
            ix.set(hi, h);
            if s {
                // one word with the result's sign, 0 only where all 64 bits are
                let low = ix.b.ne(l, Val::C(0));
                let nz = ix.b.or(h, low);
                ix.nz(nz);
            }
        }
    }
}

/// Register `rd` takes the product `p`'s low 32 bits; with `s`, N and Z from them.
pub(super) fn product(ix: &mut Ix<'_, '_>, rd: usize, p: Val, s: bool) {
    let r = ix.m32(p);
    ix.set(rd, r);
    if s {
        ix.nz(r);
    }
}

/// A single transfer's address and its base's new value where it is written back (`p` pre-indexed, `u` up, `w`
/// written back; a post-indexed one always is).
struct Address {
    at: Val,
    moved: Option<Val>,
}

/// The address of the single transfer `op`.
fn transfer(ix: &mut Ix<'_, '_>, op: u32, class: ArmClass) -> Translated<Address> {
    let (off, by) = match class {
        ArmClass::Word { offset, p, u, w, .. } => {
            let off = match offset {
                WordOffset::Imm => c32(op & 0xFFF),
                WordOffset::Reg(sh) => {
                    let v = ix.reg(reg_at(op, 0));
                    ix.shift_imm(sh, v, (op >> 7) & 0x1F).0
                }
            };
            (off, (p, u, w))
        }
        ArmClass::Half { imm, p, u, w, .. } => {
            let off = if imm {
                c32(((op >> 4) & 0xF0) | (op & 0xF))
            } else {
                ix.reg(reg_at(op, 0))
            };
            (off, (p, u, w))
        }
        _ => return Err(no("no single transfer")),
    };
    Ok(address(ix, op, off, by))
}

/// The address of a transfer by `off`, 32 bits.
fn address(ix: &mut Ix<'_, '_>, op: u32, off: Val, (p, u, w): (bool, bool, bool)) -> Address {
    let base = ix.reg(reg_at(op, 16));
    let moved = if u {
        ix.add32(base, off)
    } else {
        ix.sub32(base, off, Val::C(0))
    };
    Address {
        at: if p { moved } else { base },
        moved: (!p || w).then_some(moved),
    }
}

/// `LDR` and `LDRB`. A word literal of the code's window is read at translation. `LDR` into r15 is a branch in ARM
/// state.
fn word_load(ix: &mut Ix<'_, '_>, op: u32, a: Address, w: W) -> Translated<Did> {
    let v = match a.at {
        Val::C(at) if w == W::B32 && reg_at(op, 16) == 15 => ix.literal(at as u32)?,
        at => ix.load1(at, w)?,
    };
    loaded(ix, op, a, v)
}

/// `LDRH`, `LDRSB`, `LDRSH`.
fn half_load(ix: &mut Ix<'_, '_>, op: u32, hop: HalfOp, a: Address) -> Translated<Did> {
    let v = match hop {
        HalfOp::Ldrsb => {
            let v = ix.load1(a.at, W::B8)?;
            ix.b.sext(v, 8)
        }
        HalfOp::Ldrsh => {
            let v = ix.load1(a.at, W::B16)?;
            ix.b.sext(v, 16)
        }
        HalfOp::Ldrh | HalfOp::Strh => ix.load1(a.at, W::B16)?,
    };
    loaded(ix, op, a, v)
}

/// A single load's end: the base written back, then the register, so a load into the base wins.
fn loaded(ix: &mut Ix<'_, '_>, op: u32, a: Address, v: Val) -> Translated<Did> {
    let rd = reg_at(op, 12);
    let jump = if rd == 15 { Some(ix.jump(v, 0xFFFF_FFFC)) } else { None };
    if let Some(moved) = a.moved {
        ix.set(reg_at(op, 16), moved);
    }
    if rd != 15 {
        ix.set(rd, v);
    }
    Ok(Did {
        reads: 1,
        jump,
        ..Did::default()
    })
}

/// `STR`, `STRB`, `STRH`: the register as it stood (r15 is the instruction's address + 12), then the base written back.
fn single_store(ix: &mut Ix<'_, '_>, op: u32, a: Address, w: W) -> Translated<Did> {
    let v = ix.stored(reg_at(op, 12));
    ix.store(a.at, &[v], w)?;
    if let Some(moved) = a.moved {
        ix.set(reg_at(op, 16), moved);
    }
    Ok(Did {
        writes: 1,
        ..Did::default()
    })
}

/// What both instruction sets' transfers share.
impl Ix<'_, '_> {
    /// The cache operation `op`, past its guard: its line's wait, then its own.
    fn order(&mut self, op: u32) {
        self.waits();
        let (crm, opc2) = (op & 0xF, (op >> 5) & 7);
        let v = self.stored(reg_at(op, 12));
        let now = self.b.cycles_now();
        let stall = self.b.ask(order(crm, opc2), v, now);
        self.b.count_val(CYCLES, stall);
        self.b.count_val(FOLDS, stall);
        self.out.refetch = matches!(crm, 5 | 7);
    }

    /// `m` − `n` − `borrow`, 32 bits.
    pub(super) fn sub32(&mut self, m: Val, n: Val, borrow: Val) -> Val {
        let d = self.b.sub(m, n);
        let d = self.b.sub(d, borrow);
        self.m32(d)
    }

    /// The target `v` gives r15: its bits outside `mask` dropped.
    pub(super) fn jump(&mut self, v: Val, mask: u32) -> Val {
        self.b.and(v, c32(mask))
    }

    /// The PC-relative word at `a`: read at translation where it lies in the code's window and the source has it.
    pub(super) fn literal(&mut self, a: u32) -> Translated<Val> {
        if a & 3 == 0
            && self.at.win.holds(a, 4)
            && let Some(v) = self.at.src.literal(a)
        {
            self.out.literals.push(a);
            self.due_data(Use::Load, c32(a), 1);
            return Ok(c32(v));
        }
        self.load1(c32(a), W::B32)
    }

    /// The value a store writes of register `i`: r15 as the instruction's address + 12 (no Thumb store has it).
    fn stored(&mut self, i: usize) -> Val {
        if i == 15 {
            c32(self.at.pcv.wrapping_add(4))
        } else {
            self.reg(i)
        }
    }

    /// The first address and the moved base of a block transfer of `words` words off `rn`; the words must lie in one
    /// page, else the side exit.
    fn block(&mut self, rn: usize, words: u32, dir: BlockDir) -> Translated<(Val, Val)> {
        let base = self.reg(rn);
        let bytes = c32(4 * words);
        let moved = if dir.down() {
            self.sub32(base, bytes, Val::C(0))
        } else {
            self.add32(base, bytes)
        };
        let first = match dir {
            BlockDir::Ia => base,
            BlockDir::Ib => self.add32(base, Val::C(4)),
            BlockDir::Da => self.add32(moved, Val::C(4)),
            BlockDir::Db => moved,
        };
        self.one_page(first, words)?;
        Ok((first, moved))
    }

    /// A block store of `list` (not empty) off `rn`, the base written back where `w`: the registers in ascending order
    /// as they stood, but a base written back that is not the list's lowest, which is stored as moved unless the core
    /// stores the old one.
    pub(super) fn block_store(&mut self, rn: usize, list: u32, dir: BlockDir, w: bool) -> Translated<()> {
        let (first, moved) = self.block(rn, list.count_ones(), dir)?;
        let lowest = list.trailing_zeros() as usize;
        let vals: Vec<Val> = (0..16)
            .filter(|&i| list & (1 << i) != 0)
            .map(|i| {
                if w && i == rn && i != lowest && !self.at.core.old_base {
                    moved
                } else {
                    self.stored(i)
                }
            })
            .collect();
        self.store(first, &vals, W::B32)?;
        if w {
            self.set(rn, moved);
        }
        Ok(())
    }

    /// A block load of `list` (not empty) off `rn`, the base written back where `w`: every word read, the
    /// base, then the registers, so a load into the base wins. The target (its bits outside `pc_mask` dropped), where the
    /// list has r15.
    pub(super) fn block_load(
        &mut self,
        rn: usize,
        list: u32,
        dir: BlockDir,
        w: bool,
        pc_mask: u32,
    ) -> Translated<Option<Val>> {
        let words = list.count_ones();
        let (first, moved) = self.block(rn, words, dir)?;
        let got = self.load(first, W::B32, words)?;
        let jump = match got.last() {
            Some(&v) if list & 0x8000 != 0 => Some(self.jump(v, pc_mask)),
            _ => None,
        };
        if w {
            self.set(rn, moved);
        }
        for (i, &v) in (0..15).filter(|&i| list & (1 << i) != 0).zip(&got) {
            self.set(i, v);
        }
        Ok(jump)
    }
}
