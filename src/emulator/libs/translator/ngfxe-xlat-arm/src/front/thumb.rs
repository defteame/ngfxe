// SPDX-License-Identifier: MPL-2.0

//! The Thumb instructions (`exec_thumb.rs`, mGBA's `isa-thumb.c`), each as its handler does it: the flags' corners
//! (the additions and subtractions clear bits 31–24, `ADC`/`SBC` keep 27–24: both 0 here), the register shifts'
//! amounts of 0 and of 32 or more, `LDRSH` at an odd address (a miss: the interpreter's), `BL` as two instructions,
//! and the cycles (`THUMB_PREFETCH_CYCLES`, a data access's `N16 − S16`, a register shift's 1, each refill's `2 + N + S`
//! at the target's window). `MUL` (the tripwire's C taint), `SWI`, `BKPT` and the undefined slots are the interpreter's.

use ngfxe_isa_arm::arm::{BlockDir, Shift};
use ngfxe_isa_arm::thumb::{ThumbAluOp, ThumbClass};
use ngfxe_xlat::field::W;
use ngfxe_xlat::ir::Val;

use super::arm::{block_load, block_store};
use super::shift::reg_shift;
use super::{Flow, Ix, M, Translated, no};
use crate::guest::{FC, READS, WRITES};

/// Thumb instruction `op`.
pub(super) fn insn(ix: &mut Ix<'_, '_>, op: u16) -> Translated<Flow> {
    let o = u32::from(op);
    let w = ix.at.w;
    let rd = (o & 7) as usize;
    let rs3 = ((o >> 3) & 7) as usize;
    let rn6 = ((o >> 6) & 7) as usize;
    let imm5 = i64::from((o >> 6) & 0x1F);
    let class = ThumbClass::of_opcode(op);
    match class {
        ThumbClass::Lsl1 => {
            let v = ix.reg(rs3);
            if imm5 == 0 {
                ix.set(rd, v);
                ix.nz(v);
            } else {
                let c = ix.b.shru(v, 32 - imm5);
                let c = ix.b.and(c, Val::C(1));
                ix.b.st(FC, c);
                let d = ix.b.shl(v, imm5);
                let d = ix.m32(d);
                ix.set(rd, d);
                ix.nz(d);
            }
            ix.count(w.p16);
        }
        ThumbClass::Lsr1 => {
            let v = ix.reg(rs3);
            if imm5 == 0 {
                let c = ix.bit31(v);
                ix.b.st(FC, c);
                ix.set(rd, Val::C(0));
                ix.nz(Val::C(0));
            } else {
                let c = ix.b.shru(v, imm5 - 1);
                let c = ix.b.and(c, Val::C(1));
                ix.b.st(FC, c);
                let d = ix.b.shru(v, imm5);
                ix.set(rd, d);
                ix.nz(d);
            }
            ix.count(w.p16);
        }
        ThumbClass::Asr1 => {
            let v = ix.reg(rs3);
            let sv = ix.b.sext(v, 32);
            let c = if imm5 == 0 {
                ix.bit31(v)
            } else {
                let c = ix.b.shru(v, imm5 - 1);
                ix.b.and(c, Val::C(1))
            };
            ix.b.st(FC, c);
            let d = ix.b.shrs(sv, if imm5 == 0 { 31 } else { imm5 });
            let d = ix.m32(d);
            ix.set(rd, d);
            ix.nz(d);
            ix.count(w.p16);
        }
        ThumbClass::Add3 | ThumbClass::Sub3 | ThumbClass::Add1 | ThumbClass::Sub1 => {
            let m = ix.reg(rs3);
            let n = match class {
                ThumbClass::Add3 | ThumbClass::Sub3 => ix.reg(rn6),
                _ => Val::C(i64::from((o >> 6) & 7)),
            };
            let add = matches!(class, ThumbClass::Add3 | ThumbClass::Add1);
            let d = if add { ix.b.add(m, n) } else { ix.b.sub(m, n) };
            let d = ix.m32(d);
            ix.set(rd, d);
            if add {
                ix.add_flags(m, n, d);
            } else {
                ix.sub_flags(m, n, d);
            }
            ix.count(w.p16);
        }
        ThumbClass::Mov1 => {
            let r8 = ((o >> 8) & 7) as usize;
            let imm = Val::C(i64::from(o & 0xFF));
            ix.set(r8, imm);
            ix.nz(imm);
            ix.count(w.p16);
        }
        ThumbClass::Cmp1 | ThumbClass::Add2 | ThumbClass::Sub2 => {
            let r8 = ((o >> 8) & 7) as usize;
            let imm = Val::C(i64::from(o & 0xFF));
            let m = ix.reg(r8);
            let add = class == ThumbClass::Add2;
            let d = if add { ix.b.add(m, imm) } else { ix.b.sub(m, imm) };
            let d = ix.m32(d);
            if class != ThumbClass::Cmp1 {
                ix.set(r8, d);
            }
            if add {
                ix.add_flags(m, imm, d);
            } else {
                ix.sub_flags(m, imm, d);
            }
            ix.count(w.p16);
        }
        ThumbClass::Alu(aop) => alu(ix, aop, rd, rs3)?,
        ThumbClass::Add4 { h1, h2 } | ThumbClass::Mov3 { h1, h2 } => {
            let d = rd | if h1 { 8 } else { 0 };
            let m = rs3 | if h2 { 8 } else { 0 };
            let vm = ix.reg(m);
            let v = if matches!(class, ThumbClass::Add4 { .. }) {
                let vd = ix.reg(d);
                let s = ix.b.add(vd, vm);
                ix.m32(s)
            } else {
                vm
            };
            if d == 15 {
                // `ThumbWritePC`: the target's bit 0 dropped, the state kept
                let to = ix.b.and(v, Val::C(0xFFFF_FFFE));
                let ins = ix.guard_target(to)?;
                ix.leave(to, Val::C(1), w.p16, &ins);
                return Ok(Flow::Ended);
            }
            ix.set(d, v);
            ix.count(w.p16);
        }
        ThumbClass::Cmp3 { h1, h2 } => {
            let d = rd | if h1 { 8 } else { 0 };
            let m = rs3 | if h2 { 8 } else { 0 };
            let (vd, vm) = (ix.reg(d), ix.reg(m));
            let r = ix.b.sub(vd, vm);
            let r = ix.m32(r);
            ix.sub_flags(vd, vm, r);
            ix.count(w.p16);
        }
        ThumbClass::Bx => {
            let m = ((o >> 3) & 0xF) as usize;
            let t = ix.reg(m);
            let (to, tb) = bx_target(ix, t);
            let ins = ix.guard_target(to)?;
            ix.leave(to, tb, w.p16, &ins);
            return Ok(Flow::Ended);
        }
        ThumbClass::Ldr3 => {
            // the literal pool: read at translation where it lies in the code's own window
            let r8 = ((o >> 8) & 7) as usize;
            let a = (ix.at.pcv & !3).wrapping_add((o & 0xFF) << 2);
            let lit = if ix.at.win.holds(a, 4) {
                ix.at.src.literal(a)
            } else {
                None
            };
            let v = match lit {
                Some(v) => {
                    ix.out.literals.push(a);
                    Val::C(i64::from(v))
                }
                None => ix.read(Val::C(i64::from(a)), W::B32),
            };
            ix.set(r8, v);
            ix.b.count(READS, 1);
            ix.count(w.p16 + w.d16);
        }
        ThumbClass::Ldr4 | ThumbClass::Str3 => {
            let r8 = ((o >> 8) & 7) as usize;
            let sp = ix.reg(13);
            let a = ix.b.add(sp, Val::C(i64::from((o & 0xFF) << 2)));
            let a = ix.m32(a);
            if class == ThumbClass::Ldr4 {
                let v = ix.read(a, W::B32);
                ix.set(r8, v);
                ix.b.count(READS, 1);
            } else {
                ix.journal_room(1)?;
                let v = ix.reg(r8);
                ix.write(a, v, W::B32);
                ix.b.count(WRITES, 1);
            }
            ix.count(w.p16 + w.d16);
        }
        ThumbClass::Add5 => {
            let r8 = ((o >> 8) & 7) as usize;
            let v = (ix.at.pcv & !3).wrapping_add((o & 0xFF) << 2);
            ix.set(r8, Val::C(i64::from(v)));
            ix.count(w.p16);
        }
        ThumbClass::Add6 => {
            let r8 = ((o >> 8) & 7) as usize;
            let sp = ix.reg(13);
            let v = ix.b.add(sp, Val::C(i64::from((o & 0xFF) << 2)));
            ix.set(r8, v);
            ix.count(w.p16);
        }
        ThumbClass::Add7 | ThumbClass::Sub4 => {
            let sp = ix.reg(13);
            let k = Val::C(i64::from((o & 0x7F) << 2));
            let v = if class == ThumbClass::Add7 {
                ix.b.add(sp, k)
            } else {
                ix.b.sub(sp, k)
            };
            ix.set(13, v);
            ix.count(w.p16);
        }
        ThumbClass::Str2
        | ThumbClass::Strh2
        | ThumbClass::Strb2
        | ThumbClass::Ldrsb
        | ThumbClass::Ldr2
        | ThumbClass::Ldrh2
        | ThumbClass::Ldrb2
        | ThumbClass::Ldrsh => {
            let (vn, vm) = (ix.reg(rs3), ix.reg(rn6));
            let a = ix.b.add(vn, vm);
            let a = ix.m32(a);
            transfer(ix, class, rd, a)?;
            ix.count(w.p16 + w.d16);
        }
        ThumbClass::Str1
        | ThumbClass::Ldr1
        | ThumbClass::Strb1
        | ThumbClass::Ldrb1
        | ThumbClass::Strh1
        | ThumbClass::Ldrh1 => {
            let base = ix.reg(rs3);
            let scale = match class {
                ThumbClass::Str1 | ThumbClass::Ldr1 => 4,
                ThumbClass::Strh1 | ThumbClass::Ldrh1 => 2,
                _ => 1,
            };
            let a = ix.b.add(base, Val::C(imm5 * scale));
            let a = ix.m32(a);
            transfer(ix, class, rd, a)?;
            ix.count(w.p16 + w.d16);
        }
        ThumbClass::Push | ThumbClass::PushR => {
            let mut list = o & 0xFF;
            if class == ThumbClass::PushR {
                list |= 1 << 14;
            }
            if list == 0 {
                return Err(no("an empty register list"));
            }
            let sp = ix.reg(13);
            let n = block_store(ix, sp, list, BlockDir::Db, Some(13), true)?;
            ix.b.count(WRITES, n);
            ix.count(w.p16 + w.d16);
        }
        ThumbClass::Pop | ThumbClass::PopR => {
            let mut list = o & 0xFF;
            if class == ThumbClass::PopR {
                list |= 1 << 15;
            }
            if list == 0 {
                return Err(no("an empty register list"));
            }
            let sp = ix.reg(13);
            // `ThumbWritePC` for R15: its bit 0 dropped, the state kept (ARMv4T's POP does not interwork)
            let (n, pc) = block_load(ix, sp, list, BlockDir::Ia, Some(13), 0xFFFF_FFFE)?;
            ix.b.count(READS, n);
            if let Some((to, ins)) = pc {
                ix.leave(to, Val::C(1), w.p16 + w.d16, &ins);
                return Ok(Flow::Ended);
            }
            ix.count(w.p16 + w.d16);
        }
        ThumbClass::Stmia | ThumbClass::Ldmia => {
            let r8 = ((o >> 8) & 7) as usize;
            let list = o & 0xFF;
            if list == 0 {
                return Err(no("an empty register list"));
            }
            let base = ix.reg(r8);
            if class == ThumbClass::Stmia {
                let n = block_store(ix, base, list, BlockDir::Ia, Some(r8), true)?;
                ix.b.count(WRITES, n);
            } else {
                let (n, _) = block_load(ix, base, list, BlockDir::Ia, Some(r8), 0)?;
                ix.b.count(READS, n);
            }
            ix.count(w.p16 + w.d16);
        }
        ThumbClass::Bcond(c) => {
            let p = ix.cond(u32::from(c));
            let to = ix.at.pcv.wrapping_add((i32::from(op as u8 as i8) << 1) as u32);
            match p {
                Val::C(0) => ix.count(w.p16),
                Val::C(_) => {
                    ix.exit_static(to, true, w.p16, |_| {})?;
                    return Ok(Flow::Ended);
                }
                Val::V(_) => {
                    // the taken way leaves; the other goes on in the block
                    ix.exit_static_if(p, to, w.p16, |_| {})?;
                    ix.count(w.p16);
                }
            }
        }
        ThumbClass::B => {
            let imm = ((((o & 0x7FF) << 5) as u16 as i16 as i32) >> 4) as u32;
            let to = ix.at.pcv.wrapping_add(imm);
            if let Some(f) = ix.follow(to, w.p16, false) {
                return Ok(f);
            }
            ix.exit_static(to, true, w.p16, |_| {})?;
            return Ok(Flow::Ended);
        }
        ThumbClass::Bl1 => {
            let imm = ((((o & 0x7FF) << 5) as u16 as i16 as i32) << 7) as u32;
            ix.set(14, Val::C(i64::from(ix.at.pcv.wrapping_add(imm))));
            ix.count(w.p16);
        }
        ThumbClass::Bl2 => {
            let imm = i64::from((o & 0x7FF) << 1);
            let lr = ix.reg(14);
            let t = ix.b.add(lr, Val::C(imm));
            let t = ix.m32(t);
            let lr2 = Val::C(i64::from(ix.at.pcv.wrapping_sub(1)));
            match t {
                Val::C(to) => {
                    // the pair's first half in the block: a static call
                    let to = (to as u32) & !1;
                    ix.set(14, lr2);
                    if let Some(f) = ix.follow(to, w.p16, true) {
                        return Ok(f);
                    }
                    ix.exit_static(to, true, w.p16, |_| {})?;
                }
                Val::V(_) => {
                    let to = ix.b.and(t, Val::C(0xFFFF_FFFE));
                    let ins = ix.guard_target(to)?;
                    ix.set(14, lr2);
                    ix.leave(to, Val::C(1), w.p16, &ins);
                }
            }
            return Ok(Flow::Ended);
        }
        _ => return Err(no("an exception or an undefined slot (Thumb)")),
    }
    Ok(Flow::Next)
}

/// `BX`'s target and state from the register's value `t`: Thumb with bit 0 (its bit 0 dropped), else ARM (its low two
/// bits dropped, as `ARMWritePC` drops them).
pub(super) fn bx_target(ix: &mut Ix<'_, '_>, t: Val) -> (Val, Val) {
    let tb = ix.b.and(t, Val::C(1));
    let a16 = ix.b.and(t, Val::C(0xFFFF_FFFE));
    let a32 = ix.b.and(t, Val::C(0xFFFF_FFFC));
    (ix.b.select(tb, a16, a32), tb)
}

/// A single transfer at `a` (formats 7–10): the access, its count.
fn transfer(ix: &mut Ix<'_, '_>, c: ThumbClass, rd: usize, a: Val) -> Translated<()> {
    let store = |w: W| -> (bool, W) { (true, w) };
    let load = |w: W| -> (bool, W) { (false, w) };
    let (is_store, w) = match c {
        ThumbClass::Str2 | ThumbClass::Str1 => store(W::B32),
        ThumbClass::Strh2 | ThumbClass::Strh1 => store(W::B16),
        ThumbClass::Strb2 | ThumbClass::Strb1 => store(W::B8),
        ThumbClass::Ldr2 | ThumbClass::Ldr1 => load(W::B32),
        ThumbClass::Ldrh2 | ThumbClass::Ldrh1 | ThumbClass::Ldrsh => load(W::B16),
        ThumbClass::Ldrb2 | ThumbClass::Ldrb1 | ThumbClass::Ldrsb => load(W::B8),
        _ => return Err(no("not a transfer")),
    };
    if is_store {
        ix.journal_room(1)?;
        let v = ix.reg(rd);
        ix.write(a, v, w);
        ix.b.count(WRITES, 1);
    } else {
        // an odd `LDRSH` misses (the TLB's alignment): the interpreter's byte rule
        let v = ix.read(a, w);
        let v = match c {
            ThumbClass::Ldrsb => ix.b.sext(v, 8),
            ThumbClass::Ldrsh => ix.b.sext(v, 16),
            _ => v,
        };
        ix.set(rd, v);
        ix.b.count(READS, 1);
    }
    Ok(())
}

/// The register ALU operations (format 4).
fn alu(ix: &mut Ix<'_, '_>, aop: ThumbAluOp, rd: usize, rn: usize) -> Translated<()> {
    let w = ix.at.w;
    let d = ix.reg(rd);
    let n = ix.reg(rn);
    let mut cyc = w.p16;
    match aop {
        ThumbAluOp::And | ThumbAluOp::Eor | ThumbAluOp::Orr | ThumbAluOp::Bic | ThumbAluOp::Mvn => {
            let r = match aop {
                ThumbAluOp::And => ix.b.and(d, n),
                ThumbAluOp::Eor => ix.b.xor(d, n),
                ThumbAluOp::Orr => ix.b.or(d, n),
                ThumbAluOp::Bic => {
                    let nn = ix.b.xor(n, Val::C(M));
                    ix.b.and(d, nn)
                }
                _ => ix.b.xor(n, Val::C(M)),
            };
            ix.set(rd, r);
            ix.nz(r);
        }
        ThumbAluOp::Lsl | ThumbAluOp::Lsr | ThumbAluOp::Asr | ThumbAluOp::Ror => {
            cyc += 1;
            let s = ix.b.and(n, Val::C(0xFF));
            let c0 = ix.cflag();
            let sh = match aop {
                ThumbAluOp::Lsl => Shift::Lsl,
                ThumbAluOp::Lsr => Shift::Lsr,
                ThumbAluOp::Asr => Shift::Asr,
                _ => Shift::Ror,
            };
            let (r, c) = reg_shift(ix, sh, d, s, c0, d, true);
            ix.b.st(FC, c);
            ix.set(rd, r);
            ix.nz(r);
        }
        ThumbAluOp::Adc => {
            let c = ix.cflag();
            let s = ix.b.add(d, n);
            let s = ix.b.add(s, c);
            let r = ix.m32(s);
            ix.set(rd, r);
            ix.adc_flags(d, n, r);
        }
        ThumbAluOp::Sbc => {
            let c = ix.cflag();
            let borrow = ix.b.sub(Val::C(1), c);
            let s = ix.b.sub(d, n);
            let s = ix.b.sub(s, borrow);
            let r = ix.m32(s);
            ix.set(rd, r);
            ix.sbc_flags(d, n, r, borrow);
        }
        ThumbAluOp::Tst => {
            let r = ix.b.and(d, n);
            ix.nz(r);
        }
        ThumbAluOp::Neg => {
            let s = ix.b.sub(Val::C(0), n);
            let r = ix.m32(s);
            ix.set(rd, r);
            ix.sub_flags(Val::C(0), n, r);
        }
        ThumbAluOp::Cmp | ThumbAluOp::Cmn => {
            let add = aop == ThumbAluOp::Cmn;
            let s = if add { ix.b.add(d, n) } else { ix.b.sub(d, n) };
            let r = ix.m32(s);
            if add {
                ix.add_flags(d, n, r);
            } else {
                ix.sub_flags(d, n, r);
            }
        }
        ThumbAluOp::Mul => return Err(no("Thumb MUL (the tripwire's C taint)")),
    }
    ix.count(cyc);
    Ok(())
}
