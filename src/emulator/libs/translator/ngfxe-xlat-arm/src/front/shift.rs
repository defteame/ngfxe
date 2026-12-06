// SPDX-License-Identifier: MPL-2.0

//! **The shifter and the multiplier's wait** (`exec_arm.rs`'s `_shiftLSL` … `_immediate`, `ADDR_MODE_2_*`,
//! `ARM_WAIT_SMUL` / `ARM_WAIT_UMUL`; `exec_thumb.rs`'s register shifts): the operand and mGBA's carry out — 0, 1, or
//! −1 where mGBA stores `ARM_SIGN` of a signed value (`shifterCarryOut` keeps its bits) — as values of the IR.

use ngfxe_isa_arm::arm::{Operand2, Shift, WordOffset};
use ngfxe_xlat::ir::{Bin, Val};

use super::{B, Ix, M};

/// **A shift by a register's amount** `s` (0–255) of `v`: the result and the carry out, `c0` the carry for an amount of
/// 0; `reg` the register for ARM's `ASR` ≥ 32 rule (mGBA tests the register, not an R15 + 4 value); `thumb`: Thumb's
/// rules (`ASR` ≥ 32 and a rotation by a multiple of 32 take bit 31 as C; ARM's `ARM_SIGN` of it, −1 or 0).
pub(super) fn reg_shift(ix: &mut Ix<'_, '_>, sh: Shift, v: Val, s: Val, c0: Val, reg: Val, thumb: bool) -> (Val, Val) {
    let b = &mut *ix.b;
    let z = b.eqz(s);
    let lt = b.ltu(s, Val::C(32));
    let e32 = b.eq(s, Val::C(32));
    let s1 = b.sub(s, Val::C(1));
    match sh {
        Shift::Lsl => {
            let r = b.bin(Bin::Shl, v, s);
            let r = b.and(r, Val::C(M));
            let r = b.select(lt, r, Val::C(0));
            let k = b.sub(Val::C(32), s);
            let cl = b.bin(Bin::ShrU, v, k);
            let cl = b.and(cl, Val::C(1));
            let v1 = b.and(v, Val::C(1));
            let cg = b.select(e32, v1, Val::C(0));
            let c = b.select(lt, cl, cg);
            (b.select(z, v, r), b.select(z, c0, c))
        }
        Shift::Lsr => {
            let r = b.bin(Bin::ShrU, v, s);
            let r = b.select(lt, r, Val::C(0));
            let cl = b.bin(Bin::ShrU, v, s1);
            let cl = b.and(cl, Val::C(1));
            let v31 = b.shru(v, 31);
            let cg = b.select(e32, v31, Val::C(0));
            let c = b.select(lt, cl, cg);
            (b.select(z, v, r), b.select(z, c0, c))
        }
        Shift::Asr => {
            let sv = b.sext(v, 32);
            let r = b.bin(Bin::ShrS, sv, s);
            let r = b.and(r, Val::C(M));
            let cl = b.bin(Bin::ShrS, sv, s1);
            let cl = b.and(cl, Val::C(1));
            let neg = b.shru(reg, 31);
            let neg = b.and(neg, Val::C(1));
            let rg = b.select(neg, Val::C(M), Val::C(0));
            let r = b.select(lt, r, rg);
            // ≥ 32: Thumb's C is bit 31 of the value, ARM's the register's sign as 1 or 0
            let cg = if thumb { b.shru(v, 31) } else { neg };
            let c = b.select(lt, cl, cg);
            (b.select(z, v, r), b.select(z, c0, c))
        }
        Shift::Ror => {
            let rot = b.and(s, Val::C(31));
            let rz = b.eqz(rot);
            let r1 = b.sub(rot, Val::C(1));
            let k = b.sub(Val::C(32), rot);
            let hi = b.bin(Bin::Shl, v, k);
            let lo = b.bin(Bin::ShrU, v, rot);
            let r = b.or(hi, lo);
            let r = b.and(r, Val::C(M));
            let cl = b.bin(Bin::ShrU, v, r1);
            let cl = b.and(cl, Val::C(1));
            // a rotation by a multiple of 32: the value kept; C its bit 31 (Thumb) or `ARM_SIGN` of it (ARM: −1 or 0)
            let csig = if thumb {
                b.shru(v, 31)
            } else {
                let sv = b.sext(v, 32);
                b.shrs(sv, 31)
            };
            let r = b.select(rz, v, r);
            let c = b.select(rz, csig, cl);
            (b.select(z, v, r), b.select(z, c0, c))
        }
    }
}

/// **ARM's shifter** (`_shiftLSL` … `_immediate`): the operand and the carry out, and whether the amount came from a
/// register (one more cycle). An R15 operand reads + 8, or + 12 with a register-specified amount.
pub(super) fn arm_shifter(ix: &mut Ix<'_, '_>, op: u32, operand: Operand2) -> (Val, Val, bool) {
    let c0 = ix.cflag();
    match operand {
        Operand2::Imm => {
            let rot = (op & 0xF00) >> 7;
            let imm = op & 0xFF;
            if rot == 0 {
                (Val::C(i64::from(imm)), c0, false)
            } else {
                let v = imm.rotate_right(rot);
                let sco = if v >> 31 != 0 { -1i64 } else { 0 };
                (Val::C(i64::from(v)), Val::C(sco), false)
            }
        }
        Operand2::Reg(sh) => {
            let rm = (op & 0xF) as usize;
            if op & 0x10 != 0 {
                let rs = ((op >> 8) & 0xF) as usize;
                let reg = ix.reg(rm);
                let v = if rm == 15 {
                    Val::C(i64::from(ix.at.pcv.wrapping_add(4)))
                } else {
                    reg
                };
                let s = ix.reg(rs);
                let s = ix.b.and(s, Val::C(0xFF));
                let (r, c) = reg_shift(ix, sh, v, s, c0, reg, false);
                (r, c, true)
            } else {
                let imm = i64::from((op >> 7) & 0x1F);
                let v = ix.reg(rm);
                let (r, c) = imm_shift(ix.b, sh, v, imm, c0);
                (r, c, false)
            }
        }
    }
}

/// A shift by an immediate amount `imm` (0–31) of `v`, its carry out (mGBA's): `LSR #0` and `ASR #0` are by 32 (the
/// carry `ARM_SIGN` of the value), `ROR #0` is `RRX`.
fn imm_shift(b: &mut B, sh: Shift, v: Val, imm: i64, c0: Val) -> (Val, Val) {
    match sh {
        Shift::Lsl => {
            if imm == 0 {
                (v, c0)
            } else {
                let c = b.shru(v, 32 - imm);
                let c = b.and(c, Val::C(1));
                let r = b.shl(v, imm);
                (b.and(r, Val::C(M)), c)
            }
        }
        Shift::Lsr => {
            if imm == 0 {
                let sv = b.sext(v, 32);
                (Val::C(0), b.shrs(sv, 31))
            } else {
                let c = b.shru(v, imm - 1);
                (b.shru(v, imm), b.and(c, Val::C(1)))
            }
        }
        Shift::Asr => {
            let sv = b.sext(v, 32);
            if imm == 0 {
                let s = b.shrs(sv, 31);
                (b.and(s, Val::C(M)), s)
            } else {
                let c = b.shrs(sv, imm - 1);
                let c = b.and(c, Val::C(1));
                let r = b.shrs(sv, imm);
                (b.and(r, Val::C(M)), c)
            }
        }
        Shift::Ror => {
            if imm == 0 {
                // RRX
                let c = b.and(v, Val::C(1));
                let hi = b.shl(c0, 31);
                let lo = b.shru(v, 1);
                (b.or(hi, lo), c)
            } else {
                let c = b.shru(v, imm - 1);
                let c = b.and(c, Val::C(1));
                let hi = b.shl(v, 32 - imm);
                let lo = b.shru(v, imm);
                let r = b.or(hi, lo);
                (b.and(r, Val::C(M)), c)
            }
        }
    }
}

/// **Addressing mode 2's register offset** (`ADDR_MODE_2_LSL` …): `Rm, <shift> #imm` as mGBA evaluates it (no carry
/// out: `LSR #0` is 0, `ASR #0` the sign, `ROR #0` `RRX`), or the immediate.
pub(super) fn mode2_offset(ix: &mut Ix<'_, '_>, op: u32, offset: WordOffset) -> Val {
    match offset {
        WordOffset::Imm => Val::C(i64::from(op & 0xFFF)),
        WordOffset::Reg(sh) => {
            let rm = ix.reg((op & 0xF) as usize);
            let i = i64::from((op & 0xF80) >> 7);
            let c0 = ix.cflag();
            let b = &mut *ix.b;
            match sh {
                Shift::Lsl => {
                    let r = b.shl(rm, i);
                    b.and(r, Val::C(M))
                }
                Shift::Lsr => {
                    if i != 0 {
                        b.shru(rm, i)
                    } else {
                        Val::C(0)
                    }
                }
                Shift::Asr => {
                    let sv = b.sext(rm, 32);
                    let r = b.shrs(sv, if i != 0 { i } else { 31 });
                    b.and(r, Val::C(M))
                }
                Shift::Ror => {
                    if i != 0 {
                        let hi = b.shl(rm, 32 - i);
                        let lo = b.shru(rm, i);
                        let r = b.or(hi, lo);
                        b.and(r, Val::C(M))
                    } else {
                        let hi = b.shl(c0, 31);
                        let lo = b.shru(rm, 1);
                        b.or(hi, lo)
                    }
                }
            }
        }
    }
}

/// **The multiplier's wait** `ARM_WAIT_SMUL(r, wait)` (`signed`) or `ARM_WAIT_UMUL(r, wait)`: `wait` + 1–4 by how many
/// of `r`'s top bytes are all zeros (or, signed, all ones).
pub(super) fn mul_wait(b: &mut B, r: Val, wait: i64, signed: bool) -> Val {
    let t1 = b.and(r, Val::C(0xFFFF_FF00));
    let t2 = b.and(r, Val::C(0xFFFF_0000));
    let t3 = b.and(r, Val::C(0xFF00_0000));
    let z1 = b.eqz(t1);
    let z2 = b.eqz(t2);
    let z3 = b.eqz(t3);
    let (k1, k2, k3) = if signed {
        let o1 = b.eq(t1, Val::C(0xFFFF_FF00));
        let o2 = b.eq(t2, Val::C(0xFFFF_0000));
        let o3 = b.eq(t3, Val::C(0xFF00_0000));
        (b.or(z1, o1), b.or(z2, o2), b.or(z3, o3))
    } else {
        (z1, z2, z3)
    };
    let w3 = b.select(k3, Val::C(wait + 3), Val::C(wait + 4));
    let w2 = b.select(k2, Val::C(wait + 2), w3);
    b.select(k1, Val::C(wait + 1), w2)
}
