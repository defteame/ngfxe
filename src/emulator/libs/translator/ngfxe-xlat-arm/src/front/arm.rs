// SPDX-License-Identifier: MPL-2.0

//! **The ARM instructions** (`exec_arm.rs`, mGBA's `isa-arm.c`): each as its handler does it — the shifter's
//! `shifterOperand` and `shifterCarryOut` in every data-processing instruction (S or not, mGBA's −1), an R15 operand
//! read 8 or 12 ahead, a load's writeback before it and a store's after it, `LDM`/`STM` word by word with the
//! base-in-list rules, the multiplier's wait from its operand, the condition of every instruction — and its cycles
//! (`ARM_PREFETCH_CYCLES`, a data access's `N32 − S32`, a register shift's 1, each refill's `2 + N + S` at the target's
//! window). A conditional instruction that writes R15 (a `BX`, a load or a data-processing instruction into R15) is a
//! conditional computed exit: its body in the arm the condition takes, leaving there. The forms left to the
//! interpreter are listed in the front end's head.

use alloc::vec::Vec;

use ngfxe_isa_arm::arm::{AluOp, ArmClass, BlockDir, HalfOp, MulOp, Operand2, WordOffset, WordOp};
use ngfxe_isa_arm::b_offset;
use ngfxe_xlat::field::W;
use ngfxe_xlat::frame::CYCLES;
use ngfxe_xlat::ir::{Inst, Val};

use super::shift::{arm_shifter, mode2_offset, mul_wait};
use super::thumb::bx_target;
use super::{Flow, Ins, Ix, M, Translated, no};
use crate::guest::{READS, SCO, SO, WRITES};

/// Whether the tripwire only counts this ARM instruction (`Tripwire::arm` with no C taint live, a dispatcher's entry
/// check), its condition aside: not the forms it can hit or the classes left to the interpreter.
fn counted(op: u32, class: ArmClass) -> bool {
    let rn = (op >> 16) & 0xF;
    let rd = (op >> 12) & 0xF;
    match class {
        // an S body into R15 restores the CPSR from the SPSR (and reloads the taint from its shadow)
        ArmClass::Alu { s, .. } => !(s && rd == 15),
        // MULS taints C
        ArmClass::Mul { s, .. } => !s,
        ArmClass::Word { op: wop, p, w, .. } => !(rn == 15 && (w || !p)) && !(!wop.is_load() && rd == 15),
        ArmClass::Half { op: hop, p, w, .. } => !(rn == 15 && (w || !p)) && !(hop == HalfOp::Strh && rd == 15),
        ArmClass::Block { .. } => rn != 15,
        ArmClass::Bx | ArmClass::B | ArmClass::Bl => true,
        _ => false,
    }
}

/// What an ARM instruction's body did beyond its prefetch: its extra cycles (a value), its reads and writes, and the
/// target R15 took (checked to lie in an executable window).
struct Did {
    extra: Val,
    reads: i64,
    writes: i64,
    jump: Option<(Val, Ins)>,
}

/// The ARM instruction `op`, translated into the block.
pub(super) fn insn(ix: &mut Ix<'_, '_>, op: u32) -> Translated<Flow> {
    let cond = op >> 28;
    if cond == 0xF {
        return Err(no("the NV space"));
    }
    let class = ArmClass::of_opcode(op);
    if !counted(op, class) {
        return Err(no("a tripwire form, or a class left to the interpreter"));
    }
    let w = ix.at.w;
    let p = ix.cond(cond);
    if p == Val::C(0) {
        ix.count(w.p32);
        return Ok(Flow::Next);
    }
    match class {
        ArmClass::B | ArmClass::Bl => {
            let off = b_offset(op);
            let to = ix.at.pcv.wrapping_add(off);
            let link = class == ArmClass::Bl;
            let lr = Val::C(i64::from(ix.at.pcv.wrapping_sub(4)));
            if p == Val::C(1) {
                if link {
                    ix.set(14, lr);
                }
                if let Some(f) = ix.follow(to, w.p32, link) {
                    return Ok(f);
                }
                ix.exit_static(to, false, w.p32, |_| {})?;
                return Ok(Flow::Ended);
            }
            // the taken way leaves (its link written there); the other goes on in the block
            ix.exit_static_if(p, to, w.p32, |b| {
                if link {
                    b.st(crate::guest::R[14], lr);
                }
            })?;
            ix.count(w.p32);
            return Ok(Flow::Next);
        }
        ArmClass::Bx => {
            let rm = (op & 0xF) as usize;
            if p == Val::C(1) {
                let t = ix.reg(rm);
                let (to, tb) = bx_target(ix, t);
                let ins = ix.guard_target(to)?;
                ix.leave(to, tb, w.p32, &ins);
                return Ok(Flow::Ended);
            }
            // a conditional BX: a conditional computed exit
            conditional(ix, p, |i| {
                let t = i.reg(rm);
                let (to, tb) = bx_target(i, t);
                let ins = i.guard_target(to)?;
                i.leave(to, tb, w.p32, &ins);
                Ok(())
            })?;
            ix.count(w.p32);
            return Ok(Flow::Next);
        }
        _ => {}
    }
    if p == Val::C(1) {
        let d = body(ix, op, class)?;
        ix.b.count(READS, d.reads);
        ix.b.count(WRITES, d.writes);
        ix.b.count_val(CYCLES, d.extra);
        if let Some((to, ins)) = d.jump {
            ix.leave(to, Val::C(0), w.p32, &ins);
            return Ok(Flow::Ended);
        }
        ix.count(w.p32);
        return Ok(Flow::Next);
    }
    // under a condition: the body in the arm it takes, its counts in variables it sets there (only the counts it
    // makes) — or, where it writes R15, a conditional computed exit leaving there
    let (ev, rv, wv) = (ix.zero_var(), ix.zero_var(), ix.zero_var());
    let mut used = (false, false, false);
    conditional(ix, p, |i| {
        let d = body(i, op, class)?;
        if let Some((to, ins)) = d.jump {
            i.b.count(READS, d.reads);
            i.b.count(WRITES, d.writes);
            i.b.count_val(CYCLES, d.extra);
            i.leave(to, Val::C(0), w.p32, &ins);
            return Ok(());
        }
        if d.extra != Val::C(0) {
            i.b.emit(Inst::Set(ev, d.extra));
            used.0 = true;
        }
        if d.reads != 0 {
            i.b.emit(Inst::Set(rv, Val::C(d.reads)));
            used.1 = true;
        }
        if d.writes != 0 {
            i.b.emit(Inst::Set(wv, Val::C(d.writes)));
            used.2 = true;
        }
        Ok(())
    })?;
    if used.1 {
        ix.b.count_val(READS, Val::V(rv));
    }
    if used.2 {
        ix.b.count_val(WRITES, Val::V(wv));
    }
    ix.count(w.p32);
    if used.0 {
        ix.b.count_val(CYCLES, Val::V(ev));
    }
    Ok(Flow::Next)
}

/// `f` in the arm condition `p` takes (an instruction's translation over the same builder, its additions kept).
fn conditional(ix: &mut Ix<'_, '_>, p: Val, f: impl FnOnce(&mut Ix<'_, '_>) -> Translated<()>) -> Translated<()> {
    let at = ix.at;
    let out = &mut *ix.out;
    let mut r: Translated<()> = Ok(());
    ix.b.if_(
        p,
        |b| {
            let mut i = Ix { b, at, out };
            r = f(&mut i);
        },
        |_| {},
    );
    r
}

/// An ARM instruction's body (its condition passed).
fn body(ix: &mut Ix<'_, '_>, op: u32, class: ArmClass) -> Translated<Did> {
    let mut d = Did {
        extra: Val::C(0),
        reads: 0,
        writes: 0,
        jump: None,
    };
    match class {
        ArmClass::Alu { op: a, s, operand } => alu(ix, op, a, s, operand, &mut d)?,
        ArmClass::Mul { op: m, .. } => mul(ix, op, m, &mut d)?,
        ArmClass::Word {
            op: wop,
            offset,
            p,
            u,
            w,
        } => word(ix, op, wop, offset, (p, u, w), &mut d)?,
        ArmClass::Half { op: hop, imm, p, u, w } => half(ix, op, hop, imm, (p, u, w), &mut d)?,
        ArmClass::Block { load, s, dir, w } => {
            if s {
                return Err(no("LDM^/STM^"));
            }
            let rn = ((op >> 16) & 0xF) as usize;
            let list = op & 0xFFFF;
            if list == 0 {
                return Err(no("an empty register list"));
            }
            let base = ix.reg(rn);
            d.extra = Val::C(ix.at.w.d32);
            let wb = if w { Some(rn) } else { None };
            if load {
                // `ARMWritePC` for R15: its low two bits dropped (ARMv4T's LDM does not interwork)
                let (n, pc) = block_load(ix, base, list, dir, wb, 0xFFFF_FFFC)?;
                d.reads = n;
                d.jump = pc;
            } else {
                d.writes = block_store(ix, base, list, dir, wb, w)?;
            }
        }
        _ => return Err(no("a class left to the interpreter (ARM)")),
    }
    Ok(d)
}

/// Data processing (`DEFINE_ALU_INSTRUCTION_EX_ARM`): the shifter, Rn (+ 4 more for R15 with a register-specified
/// shift), the result, the flags of the S forms from the inputs as they stood, R15's target checked before anything is
/// written.
fn alu(ix: &mut Ix<'_, '_>, op: u32, a: AluOp, s: bool, operand: Operand2, d: &mut Did) -> Translated<()> {
    let rd = ((op >> 12) & 0xF) as usize;
    let rn = ((op >> 16) & 0xF) as usize;
    let (so, sco, by_reg) = arm_shifter(ix, op, operand);
    if by_reg {
        d.extra = ix.b.add(d.extra, Val::C(1));
    }
    let mut n = ix.reg(rn);
    if rn == 15 && (op & 0x0200_0010) == 0x0000_0010 {
        n = Val::C(i64::from(ix.at.pcv.wrapping_add(4)));
    }
    let r = match a {
        AluOp::And => Some(ix.b.and(n, so)),
        AluOp::Eor => Some(ix.b.xor(n, so)),
        AluOp::Orr => Some(ix.b.or(n, so)),
        AluOp::Bic => {
            let ns = ix.b.xor(so, Val::C(M));
            Some(ix.b.and(n, ns))
        }
        AluOp::Mov => Some(so),
        AluOp::Mvn => Some(ix.b.xor(so, Val::C(M))),
        AluOp::Add | AluOp::Adc => {
            let mut sum = ix.b.add(n, so);
            if a == AluOp::Adc {
                let c = ix.cflag();
                sum = ix.b.add(sum, c);
            }
            Some(ix.m32(sum))
        }
        AluOp::Sub | AluOp::Rsb | AluOp::Sbc | AluOp::Rsc => {
            let (m, nn) = if matches!(a, AluOp::Sub | AluOp::Sbc) {
                (n, so)
            } else {
                (so, n)
            };
            let mut dd = ix.b.sub(m, nn);
            if matches!(a, AluOp::Sbc | AluOp::Rsc) {
                let c = ix.cflag();
                let borrow = ix.b.sub(Val::C(1), c);
                dd = ix.b.sub(dd, borrow);
            }
            Some(ix.m32(dd))
        }
        AluOp::Tst | AluOp::Teq | AluOp::Cmp | AluOp::Cmn => None,
    };
    // R15 written (no S: the counted forms): `ARMWritePC`'s target checked before anything is written
    if let Some(v) = r
        && rd == 15
    {
        let to = ix.b.and(v, Val::C(0xFFFF_FFFC));
        let ins = ix.guard_target(to)?;
        d.jump = Some((to, ins));
    }
    let c_in = ix.cflag();
    ix.b.st(SO, so);
    ix.b.st(SCO, sco);
    match a {
        AluOp::And | AluOp::Eor | AluOp::Orr | AluOp::Bic | AluOp::Mov | AluOp::Mvn => {
            if s && let Some(v) = r {
                ix.neutral_s(v, sco);
            }
        }
        AluOp::Add => {
            if s && let Some(v) = r {
                ix.add_flags(n, so, v);
            }
        }
        AluOp::Adc => {
            if s && let Some(v) = r {
                ix.adc_flags(n, so, v);
            }
        }
        AluOp::Sub | AluOp::Rsb => {
            if s && let Some(v) = r {
                let (m, nn) = if a == AluOp::Sub { (n, so) } else { (so, n) };
                ix.sub_flags(m, nn, v);
            }
        }
        AluOp::Sbc | AluOp::Rsc => {
            if s && let Some(v) = r {
                let (m, nn) = if a == AluOp::Sbc { (n, so) } else { (so, n) };
                let borrow = ix.b.sub(Val::C(1), c_in);
                ix.sbc_flags(m, nn, v, borrow);
            }
        }
        AluOp::Tst => {
            let o = ix.b.and(n, so);
            ix.neutral_s(o, sco);
        }
        AluOp::Teq => {
            let o = ix.b.xor(n, so);
            ix.neutral_s(o, sco);
        }
        AluOp::Cmp => {
            let o = ix.b.sub(n, so);
            let o = ix.m32(o);
            ix.sub_flags(n, so, o);
        }
        AluOp::Cmn => {
            let o = ix.b.add(n, so);
            let o = ix.m32(o);
            ix.add_flags(n, so, o);
        }
    }
    if let Some(v) = r
        && rd != 15
    {
        ix.set(rd, v);
    }
    Ok(())
}

/// The multiplies, but the flag-setting ones (the tripwire's C taint) and those naming R15 (which do nothing at all, or
/// hit the tripwire): the product, the multiplier's wait from Rs before the write, `N32 − S32`.
fn mul(ix: &mut Ix<'_, '_>, op: u32, m: MulOp, d: &mut Did) -> Translated<()> {
    let rs = ((op >> 8) & 0xF) as usize;
    let rm = (op & 0xF) as usize;
    let r12 = ((op >> 12) & 0xF) as usize;
    let r16 = ((op >> 16) & 0xF) as usize;
    let acc_or_long = m != MulOp::Mul;
    if rs == 15 || rm == 15 || r16 == 15 || (acc_or_long && r12 == 15) {
        return Err(no("a multiply naming R15"));
    }
    let (vm, vs) = (ix.reg(rm), ix.reg(rs));
    let d32 = ix.at.w.d32;
    let wait = match m {
        MulOp::Mul | MulOp::Mla => {
            let acc = m == MulOp::Mla;
            let wt = mul_wait(ix.b, vs, i64::from(acc), true);
            let p = ix.b.mul(vm, vs);
            let p = if acc {
                let vn = ix.reg(r12);
                ix.b.add(p, vn)
            } else {
                p
            };
            ix.set(r16, p);
            wt
        }
        _ => {
            let signed = matches!(m, MulOp::Smull | MulOp::Smlal);
            let acc = matches!(m, MulOp::Umlal | MulOp::Smlal);
            let wt = mul_wait(ix.b, vs, if acc { 2 } else { 1 }, signed);
            let (a, c) = if signed {
                (ix.b.sext(vm, 32), ix.b.sext(vs, 32))
            } else {
                (vm, vs)
            };
            // the 64-bit product: exact in the IR's 64-bit arithmetic (signed operands of 32 bits; unsigned ones mod 2^64)
            let p = ix.b.mul(a, c);
            let (lo, hi) = if acc {
                let rlo = ix.reg(r12);
                let rhi = ix.reg(r16);
                let dd = ix.b.add(p, rlo);
                let sh = if signed { ix.b.shrs(dd, 32) } else { ix.b.shru(dd, 32) };
                let h = ix.b.add(rhi, sh);
                (ix.m32(dd), ix.m32(h))
            } else {
                let sh = if signed { ix.b.shrs(p, 32) } else { ix.b.shru(p, 32) };
                (ix.m32(p), ix.m32(sh))
            };
            ix.set(r12, lo);
            ix.set(r16, hi);
            wt
        }
    };
    let e = ix.b.add(d.extra, wait);
    d.extra = ix.b.add(e, Val::C(d32));
    Ok(())
}

/// Addressing mode 2 (`DEFINE_LOAD_STORE_INSTRUCTION_EX_ARM`): the address, a load's writeback before it and a store's
/// after it, `N32 − S32`; a PC-relative literal of the code's window read at translation; `LDR` into R15 a computed exit
/// (`ARMWritePC`). An unaligned word load misses (the TLB's alignment: the rotation is the interpreter's).
fn word(
    ix: &mut Ix<'_, '_>,
    op: u32,
    wop: WordOp,
    offset: WordOffset,
    puw: (bool, bool, bool),
    d: &mut Did,
) -> Translated<()> {
    let (p, u, w) = puw;
    let load = match wop {
        WordOp::Str | WordOp::Strb => false,
        WordOp::Ldr | WordOp::Ldrb => true,
        _ => return Err(no("a translated transfer (LDRT …)")),
    };
    let byte = matches!(wop, WordOp::Strb | WordOp::Ldrb);
    let rn = ((op >> 16) & 0xF) as usize;
    let rd = ((op >> 12) & 0xF) as usize;
    let wb = !p || w;
    if load && byte && rd == 15 {
        return Err(no("LDRB into R15"));
    }
    let base = ix.reg(rn);
    let off = mode2_offset(ix, op, offset);
    let moved = if u { ix.b.add(base, off) } else { ix.b.sub(base, off) };
    let moved = ix.m32(moved);
    let address = if p { moved } else { base };
    d.extra = Val::C(ix.at.w.d32);
    if load {
        let v = match (address, byte) {
            (Val::C(a), false) if rn == 15 && ix.at.win.holds(a as u32, 4) => match ix.at.src.literal(a as u32) {
                Some(v) => {
                    ix.out.literals.push(a as u32);
                    Val::C(i64::from(v))
                }
                None => ix.read(address, W::B32),
            },
            _ => ix.read(address, if byte { W::B8 } else { W::B32 }),
        };
        let v = ix.b.copy(v);
        d.reads = 1;
        if rd == 15 {
            let to = ix.b.and(v, Val::C(0xFFFF_FFFC));
            let ins = ix.guard_target(to)?;
            d.jump = Some((to, ins));
        }
        if wb {
            ix.set(rn, moved);
        }
        if rd != 15 {
            ix.set(rd, v);
        }
    } else {
        ix.journal_room(1)?;
        let v = ix.reg(rd);
        ix.write(address, v, if byte { W::B8 } else { W::B32 });
        d.writes = 1;
        if wb {
            ix.set(rn, moved);
        }
    }
    Ok(())
}

/// Addressing mode 3 (`DEFINE_LOAD_STORE_MODE_3_INSTRUCTION_ARM`), its cycles as [`word`]'s; a halfword load into R15
/// is the interpreter's, an odd halfword access a miss.
fn half(ix: &mut Ix<'_, '_>, op: u32, hop: HalfOp, imm: bool, puw: (bool, bool, bool), d: &mut Did) -> Translated<()> {
    let (p, u, w) = puw;
    let rn = ((op >> 16) & 0xF) as usize;
    let rd = ((op >> 12) & 0xF) as usize;
    let wb = !p || w;
    if hop.is_load() && rd == 15 {
        return Err(no("a halfword load into R15"));
    }
    let base = ix.reg(rn);
    let off = if imm {
        Val::C(i64::from(((op & 0xF00) >> 4) | (op & 0xF)))
    } else {
        ix.reg((op & 0xF) as usize)
    };
    let moved = if u { ix.b.add(base, off) } else { ix.b.sub(base, off) };
    let moved = ix.m32(moved);
    let address = if p { moved } else { base };
    d.extra = Val::C(ix.at.w.d32);
    if hop == HalfOp::Strh {
        ix.journal_room(1)?;
        let v = ix.reg(rd);
        ix.write(address, v, W::B16);
        d.writes = 1;
        if wb {
            ix.set(rn, moved);
        }
    } else {
        let v = match hop {
            HalfOp::Ldrh => ix.read(address, W::B16),
            HalfOp::Ldrsb => {
                let v = ix.read(address, W::B8);
                ix.b.sext(v, 8)
            }
            _ => {
                let v = ix.read(address, W::B16);
                ix.b.sext(v, 16)
            }
        };
        let v = ix.b.copy(v);
        d.reads = 1;
        if wb {
            ix.set(rn, moved);
        }
        ix.set(rd, v);
    }
    Ok(())
}

/// The first address and the written-back base of a block transfer of `total` words from `base`.
fn block_addrs(ix: &mut Ix<'_, '_>, base: Val, total: u32, dir: BlockDir) -> (Val, Val) {
    let bytes = i64::from(total * 4);
    let first = match dir {
        BlockDir::Ia => base,
        BlockDir::Ib => ix.b.add(base, Val::C(4)),
        BlockDir::Da => {
            let a = ix.b.sub(base, Val::C(bytes));
            ix.b.add(a, Val::C(4))
        }
        BlockDir::Db => ix.b.sub(base, Val::C(bytes)),
    };
    let first = ix.m32(first);
    let wbv = if matches!(dir, BlockDir::Da | BlockDir::Db) {
        ix.b.sub(base, Val::C(bytes))
    } else {
        ix.b.add(base, Val::C(bytes))
    };
    (first, ix.m32(wbv))
}

/// A block store (`bind_storeMultiple`, a non-empty list): every word in one page (else the instruction's side
/// exit), each register as it stood, the written-back base stored in the base's own slot when it is in the list but not
/// the lowest (with writeback), R15 + 12; the base `wb` written back when given and `writeback`. The words written.
pub(super) fn block_store(
    ix: &mut Ix<'_, '_>,
    base: Val,
    list: u32,
    dir: BlockDir,
    wb: Option<usize>,
    writeback: bool,
) -> Translated<i64> {
    let total = list.count_ones();
    let (first, wbv) = block_addrs(ix, base, total, dir);
    ix.one_page(first, total * 4)?;
    ix.journal_room(total)?;
    let base_lowest = wb.is_some_and(|rn| list & ((1u32 << rn) - 1) == 0);
    let mut vals = Vec::new();
    for i in 0..16usize {
        if list & (1 << i) == 0 {
            continue;
        }
        let mut v = ix.reg(i);
        if wb == Some(i) && !base_lowest {
            v = wbv;
        }
        if i == 15 {
            v = Val::C(i64::from(ix.at.pcv.wrapping_add(4)));
        }
        vals.push(v);
    }
    for (k, v) in vals.into_iter().enumerate() {
        let a = ix.b.add(first, Val::C(4 * k as i64));
        let a = ix.m32(a);
        ix.write(a, v, W::B32);
    }
    if writeback && let Some(rn) = wb {
        ix.set(rn, wbv);
    }
    Ok(i64::from(total))
}

/// A block load (`bind_loadMultiple`, a non-empty list): the words read first (every word in one page), R15's
/// target masked with `pc_mask` and checked to lie in an executable window, then the registers in order; the base
/// written back unless it is in the list. The words read, and the target R15 takes if it is in the list (the caller's
/// exit).
pub(super) fn block_load(
    ix: &mut Ix<'_, '_>,
    base: Val,
    list: u32,
    dir: BlockDir,
    wb: Option<usize>,
    pc_mask: u32,
) -> Translated<(i64, Option<(Val, Ins)>)> {
    let total = list.count_ones();
    let (first, wbv) = block_addrs(ix, base, total, dir);
    ix.one_page(first, total * 4)?;
    let mut got = Vec::new();
    for k in 0..total {
        let a = ix.b.add(first, Val::C(i64::from(4 * k)));
        let a = ix.m32(a);
        let v = ix.read(a, W::B32);
        let v = ix.b.copy(v);
        got.push(v);
    }
    let mut pc = None;
    if list & 0x8000 != 0 {
        let v = got[total as usize - 1];
        let to = ix.b.and(v, Val::C(i64::from(pc_mask)));
        let ins = ix.guard_target(to)?;
        pc = Some((to, ins));
    }
    let mut k = 0;
    for i in 0..15usize {
        if list & (1 << i) == 0 {
            continue;
        }
        ix.set(i, got[k]);
        k += 1;
    }
    if let Some(rn) = wb
        && list & (1 << rn) == 0
    {
        ix.set(rn, wbv);
    }
    Ok((i64::from(total), pc))
}
