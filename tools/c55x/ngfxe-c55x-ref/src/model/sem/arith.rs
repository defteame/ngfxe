// SPDX-License-Identifier: MPL-2.0

//! Addition, subtraction, conditional addition/subtraction, `subc`, absolute value, negation, maximum and minimum,
//! the signed shifts, and the dual 16-bit arithmetic (SPRU375G pp. 5-4..5-37, 5-105..5-110, 5-135..5-158,
//! 5-313, 5-397..5-410, 5-463..5-491).

use crate::fault::Fault;
use crate::model::alu::{self, DRes};
use crate::model::ctx::{Ctx, R};
use crate::model::regs::Reg;
use crate::model::status::Flag;
use crate::shared::Sym;

/// How an addition or subtraction reports CARRY.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CarryRule {
    /// CARRY takes the carry (NOT borrow).
    Always,
    /// `ACy = ACx + (Smem << #16)`: set on a carry, else unchanged (SPRU375G p. 5-20).
    SetOnly,
    /// `ACy = ACx - (Smem << #16)`: cleared on a borrow, else unchanged (p. 5-480).
    ClearOnly,
}

/// A D-unit addition (`sub` false) or subtraction of two exact 40-bit operands into ACn, with a carry-in
/// (`cin`: CARRY for `+ CARRY`, NOT BORROW for `- BORROW`) and an overflow already raised by the operand's shift.
#[allow(clippy::too_many_arguments)] // the operation's parts, as the pages list them
fn d_addsub(c: &mut Ctx<'_>, dst: u32, a: i128, b: i128, sub: bool, cin: Option<bool>, pre_ovf: bool, rule: CarryRule) {
    let m = c.modes();
    let exact = match (sub, cin) {
        (false, None) => a + b,
        (false, Some(k)) => a + b + i128::from(k),
        (true, None) => a - b,
        (true, Some(k)) => a - b - i128::from(!k),
    };
    let r = alu::d_result(exact, m.m40, m.satd);
    c.put_d(
        dst,
        DRes {
            value: r.value,
            ovf: r.ovf || pre_ovf,
        },
    );
    let carry = if sub {
        alu::carry_sub(a, b, cin.unwrap_or(true), m.m40)
    } else {
        alu::carry_add(a, b, cin.unwrap_or(false), m.m40)
    };
    // The mutation tests' CarryBit (the `faults` feature only): the 32-bit mode's carry out of bit 32
    let carry = if !m.m40 && c.cfg.fault(Fault::CarryBit) {
        let m33 = (1u128 << 33) - 1;
        let b = if sub { !(b as u128) } else { b as u128 };
        ((a as u128 & m33) + (b & m33) + u128::from(cin.unwrap_or(sub))) >> 33 != 0
    } else {
        carry
    };
    match rule {
        CarryRule::Always => c.carry(carry),
        CarryRule::SetOnly => {
            if carry {
                c.carry(true);
            }
        }
        CarryRule::ClearOnly => {
            if !carry {
                c.carry(false);
            }
        }
    }
}

/// An A-unit 16-bit addition or subtraction into `dst` (SPRU375G p. 5-9: "overflow detection is done at bit position
/// 15... saturated according to SATA"). CARRY is untouched: SPRU371F §2.10.1.2 names the additions and subtractions
/// "performed in the D-unit ALU" as the ones that set it, and the A-unit case of every such page names none; p. 5-13's
/// example, which shows CARRY 0 -> 1 after `T1 = T0 + *AR3+`, contradicts that text and is an erratum (the core's
/// E374-AUNIT-CARRY too) \[C\].
fn a_addsub(c: &mut Ctx<'_>, dst: Reg, a: u16, b: u16, sub: bool) {
    let (sa, sb) = (i32::from(a as i16), i32::from(b as i16));
    let v = alu::a_result(if sub { sa - sb } else { sa + sb }, c.flag(Flag::Sata));
    c.set16(dst, v);
}

/// `dst = x op y` for the register/constant/memory forms: an accumulator destination takes the D unit with `x`
/// and `y` as exact operands, an A-unit destination the A unit with their 16 LSBs.
fn reg_addsub(c: &mut Ctx<'_>, dst: Reg, x: Operand, y: Operand, sub: bool) {
    match dst {
        Reg::Ac(n) => {
            let (a, b) = (x.d(c), y.d(c));
            d_addsub(c, u32::from(n), a, b, sub, None, false, CarryRule::Always);
        }
        _ => {
            let (a, b) = (x.a(c), y.a(c));
            a_addsub(c, dst, a, b, sub);
        }
    }
}

/// An operand of the register forms.
#[derive(Clone, Copy)]
enum Operand {
    /// A register (an accumulator's 40 bits, or an A-unit register extended by SXMD).
    Reg(Reg),
    /// A 16-bit value extended by SXMD for the D unit (K16, Smem).
    Word(u16),
    /// A value zero-extended (k4).
    Uns(u16),
}

impl Operand {
    fn d(self, c: &Ctx<'_>) -> i128 {
        match self {
            Operand::Reg(r) => c.d_operand(r),
            Operand::Word(w) => alu::ext16(w, c.flag(Flag::Sxmd), false),
            Operand::Uns(w) => i128::from(w),
        }
    }

    fn a(self, c: &Ctx<'_>) -> u16 {
        match self {
            Operand::Reg(r) => c.r16(r),
            Operand::Word(w) | Operand::Uns(w) => w,
        }
    }
}

pub(super) fn run(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    match row {
        // [1] dst = dst + src, dst = dst - src (pp. 5-9, 5-467)
        57 | 58 => {
            let (src, dst) = (c.freg(Sym::Fsss, 0), c.freg(Sym::Fddd, 0));
            reg_addsub(c, dst, Operand::Reg(dst), Operand::Reg(src), row == 58);
        }
        // dst = dst +/- k4 (pp. 5-10, 5-468)
        71 | 72 => {
            let dst = c.freg(Sym::Fddd, 0);
            let k = c.f(Sym::KUns, 0) as u16;
            reg_addsub(c, dst, Operand::Reg(dst), Operand::Uns(k), row == 72);
        }
        // dst = src +/- K16 (pp. 5-11, 5-469)
        169 | 170 => {
            let k = c.f(Sym::KSig, 0) as u16;
            let (dst, src) = (c.freg(Sym::Fddd, 0), c.freg(Sym::Fsss, 0));
            reg_addsub(c, dst, Operand::Reg(src), Operand::Word(k), row == 170);
        }
        // dst = src + Smem, dst = src - Smem, dst = Smem - src (pp. 5-12, 5-471, 5-473)
        252..=254 => {
            let (dst, src) = (c.freg(Sym::Fddd, 0), c.freg(Sym::Fsss, 0));
            let w = c.rd_smem()?;
            match row {
                252 => reg_addsub(c, dst, Operand::Reg(src), Operand::Word(w), false),
                253 => reg_addsub(c, dst, Operand::Reg(src), Operand::Word(w), true),
                _ => reg_addsub(c, dst, Operand::Word(w), Operand::Reg(src), true),
            }
        }
        // ACy = ACy +/- (ACx << #SHIFTW) (pp. 5-15, 5-476)
        11 | 12 => {
            let (dy, sx) = (c.f(Sym::AccDst, 0), c.f(Sym::AccSrc, 0));
            let n = c.shiftw();
            let (b, ovf) = c.pre_shift(alu::acv(c.ac(sx)), n, false);
            let a = alu::acv(c.ac(dy));
            d_addsub(c, dy, a, b, row == 12, None, ovf, CarryRule::Always);
        }
        // ACy = ACy +/- (ACx << Tx) (pp. 5-14, 5-475)
        126 | 127 => {
            let (dy, sx, t) = (c.f(Sym::AccDst, 0), c.f(Sym::AccSrc, 0), c.f(Sym::TSrc, 0));
            let (n, clamp) = c.tx_shift(t);
            let (b, ovf) = c.pre_shift(alu::acv(c.ac(sx)), n, clamp);
            let a = alu::acv(c.ac(dy));
            d_addsub(c, dy, a, b, row == 127, None, ovf, CarryRule::Always);
        }
        // ACy = ACx +/- (K16 << #SHFT) (pp. 5-17, 5-478)
        141 | 142 => {
            let k = c.f(Sym::KSig, 0) as u16;
            let (sx, dy) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0));
            let n = c.f(Sym::Shift4, 0) as i32;
            let (b, ovf) = c.pre_shift(alu::ext16(k, c.flag(Flag::Sxmd), false), n, false);
            let a = alu::acv(c.ac(sx));
            d_addsub(c, dy, a, b, row == 142, None, ovf, CarryRule::Always);
        }
        // ACy = ACx +/- (K16 << #16) (pp. 5-16, 5-477)
        162 | 163 => {
            let k = c.f(Sym::KSig, 0) as u16;
            let (sx, dy) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0));
            let (b, ovf) = c.pre_shift(alu::ext16(k, c.flag(Flag::Sxmd), false), 16, false);
            let a = alu::acv(c.ac(sx));
            d_addsub(c, dy, a, b, row == 163, None, ovf, CarryRule::Always);
        }
        // ACy = ACx +/- (Smem << Tx) (pp. 5-18, 5-479)
        279 | 280 => {
            let (sx, dy, t) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0), c.f(Sym::TSrc, 0));
            let w = c.rd_smem()?;
            let (n, clamp) = c.tx_shift(t);
            let (b, ovf) = c.pre_shift(alu::ext16(w, c.flag(Flag::Sxmd), false), n, clamp);
            let a = alu::acv(c.ac(sx));
            d_addsub(c, dy, a, b, row == 280, None, ovf, CarryRule::Always);
        }
        // ACy = ads2c(Smem, ACx, Tx, TC1, TC2) (p. 5-33): TC1 selects + / -, TC2 selects << #16 / << Tx
        281 => {
            let (sx, dy, t) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0), c.f(Sym::TSrc, 0));
            let w = c.rd_smem()?;
            let (tc1, tc2) = (c.flag(Flag::Tc1), c.flag(Flag::Tc2));
            let (n, clamp) = if tc2 { (16, false) } else { c.tx_shift(t) };
            let (b, ovf) = c.pre_shift(alu::ext16(w, c.flag(Flag::Sxmd), false), n, clamp);
            let a = alu::acv(c.ac(sx));
            d_addsub(c, dy, a, b, !tc1, None, ovf, CarryRule::Always);
        }
        // ACy = adsc(Smem, ACx, TCx) (p. 5-31): TCx = 1 adds, 0 subtracts, Smem << #16
        283 | 284 => {
            let (sx, dy) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0));
            let w = c.rd_smem()?;
            let tc = c.flag(if row == 283 { Flag::Tc1 } else { Flag::Tc2 });
            let (b, ovf) = c.pre_shift(alu::ext16(w, c.flag(Flag::Sxmd), false), 16, false);
            let a = alu::acv(c.ac(sx));
            d_addsub(c, dy, a, b, !tc, None, ovf, CarryRule::Always);
        }
        // ACy = adsc(Smem, ACx, TC1, TC2) (p. 5-36): TC2 = 1 moves ACx (a 40-bit move with overflow detection)
        285 => {
            let (sx, dy) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0));
            let w = c.rd_smem()?;
            if c.flag(Flag::Tc2) {
                let v = alu::acv(c.ac(sx));
                c.d_store(dy, v);
            } else {
                let tc1 = c.flag(Flag::Tc1);
                let (b, ovf) = c.pre_shift(alu::ext16(w, c.flag(Flag::Sxmd), false), 16, false);
                let a = alu::acv(c.ac(sx));
                d_addsub(c, dy, a, b, !tc1, None, ovf, CarryRule::Always);
            }
        }
        // subc(Smem, ACx, ACy) (p. 5-463)
        286 => subc(c)?,
        // ACy = ACx + (Smem << #16), ACy = ACx - (Smem << #16), ACy = (Smem << #16) - ACx (pp. 5-20, 5-480, 5-481)
        287..=289 => {
            let (sx, dy) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0));
            let w = c.rd_smem()?;
            let (m, ovf) = c.pre_shift(alu::ext16(w, c.flag(Flag::Sxmd), false), 16, false);
            let acx = alu::acv(c.ac(sx));
            match row {
                287 => d_addsub(c, dy, acx, m, false, None, ovf, CarryRule::SetOnly),
                288 => d_addsub(c, dy, acx, m, true, None, ovf, CarryRule::ClearOnly),
                _ => d_addsub(c, dy, m, acx, true, None, ovf, CarryRule::Always),
            }
        }
        // HI(ACx) = Smem +/- Tx, LO(ACx) = Smem -/+ Tx (pp. 5-141, 5-155)
        290 | 291 => {
            let (t, dx) = (c.f(Sym::TSrc, 0), c.f(Sym::AccDst, 0));
            let w = c.rd_smem()?;
            let tv = c.t(t);
            let hi_sub = row == 291;
            dual16(c, dx, w, tv, hi_sub, w, tv, !hi_sub);
        }
        // ACy = ACx + uns(Smem) + CARRY, ACy = ACx - uns(Smem) - BORROW, +/- uns(Smem) (pp. 5-21, 5-22, 5-482, 5-484)
        295..=298 => {
            let (sx, dy) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0));
            let uns = c.f(Sym::Uns, 0) == 1;
            let w = c.rd_smem()?;
            let b = alu::ext16(w, c.flag(Flag::Sxmd), uns);
            let a = alu::acv(c.ac(sx));
            let carry_in = c.flag(Flag::Carry);
            match row {
                295 => d_addsub(c, dy, a, b, false, Some(carry_in), false, CarryRule::Always),
                296 => d_addsub(c, dy, a, b, true, Some(carry_in), false, CarryRule::Always),
                297 => d_addsub(c, dy, a, b, false, None, false, CarryRule::Always),
                _ => d_addsub(c, dy, a, b, true, None, false, CarryRule::Always),
            }
        }
        // ACy = ACx +/- (uns(Smem) << #SHIFTW) (pp. 5-23, 5-485)
        387 | 388 => {
            let uns = c.f(Sym::Uns, 0) == 1;
            let n = c.shiftw();
            let (sx, dy) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0));
            let w = c.rd_smem()?;
            let (b, ovf) = c.pre_shift(alu::ext16(w, c.flag(Flag::Sxmd), uns), n, false);
            let a = alu::acv(c.ac(sx));
            d_addsub(c, dy, a, b, row == 388, None, ovf, CarryRule::Always);
        }
        // ACy = ACx + dbl(Lmem), ACx - dbl(Lmem), dbl(Lmem) - ACx (pp. 5-24, 5-487, 5-488)
        355..=357 => {
            let (sx, dy) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0));
            let l = c.rd_lmem()?;
            let lv = if c.flag(Flag::Sxmd) {
                i128::from(l as i32)
            } else {
                i128::from(l)
            };
            let a = alu::acv(c.ac(sx));
            match row {
                355 => d_addsub(c, dy, a, lv, false, None, false, CarryRule::Always),
                356 => d_addsub(c, dy, a, lv, true, None, false, CarryRule::Always),
                _ => d_addsub(c, dy, lv, a, true, None, false, CarryRule::Always),
            }
        }
        // the dual 16-bit forms with Lmem (pp. 5-136..5-157)
        365..=372 => dual_lmem(c)?,
        // ACx = (Xmem << #16) +/- (Ymem << #16) (pp. 5-25, 5-489)
        177 | 178 => {
            let dx = c.f(Sym::AccDst, 0);
            let (xv, yv) = (c.rd_op(b'x')?, c.rd_op(b'y')?);
            let sxmd = c.flag(Flag::Sxmd);
            let (a, oa) = c.pre_shift(alu::ext16(xv, sxmd, false), 16, false);
            let (b, ob) = c.pre_shift(alu::ext16(yv, sxmd, false), 16, false);
            d_addsub(c, dx, a, b, row == 178, None, oa || ob, CarryRule::Always);
        }
        // ACy = ACx + (Xmem << #16), Ymem = HI(ACy << T2); ACy = (Xmem << #16) - ACx, Ymem = HI(ACy << T2)
        // (pp. 5-29, 5-490): the store reads ACy before the arithmetic writes it (the two operations are parallel)
        209 | 210 => {
            let (sx, dy) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0));
            let xv = c.rd_op(b'x')?;
            let stored = super::mov::hi_shifted_t2(c, dy);
            let (m, ovf) = c.pre_shift(alu::ext16(xv, c.flag(Flag::Sxmd), false), 16, false);
            let acx = alu::acv(c.ac(sx));
            if row == 209 {
                d_addsub(c, dy, acx, m, false, None, ovf, CarryRule::Always);
            } else {
                d_addsub(c, dy, m, acx, true, None, ovf, CarryRule::Always);
            }
            c.wr_op(b'y', stored)?;
        }
        // Smem = Smem + K16 (p. 5-26): on 32 bits, overflow into ACOV0, saturation to 7FFFh/8000h under SATD
        384 => {
            let w = c.rd_smem()?;
            let k = c.f(Sym::KSig, 0) as u16;
            let sxmd = c.flag(Flag::Sxmd);
            let a = alu::ext16(w, sxmd, false) << 16;
            let b = alu::ext16(k, sxmd, false) << 16;
            let exact = a + b;
            let ovf = alu::overflows(exact, false);
            let carry = alu::carry_add(a, b, false, false);
            let v = if ovf && c.flag(Flag::Satd) {
                if exact < 0 { 0x8000 } else { 0x7FFF }
            } else {
                (exact >> 16) as u16
            };
            c.wr_smem(v)?;
            c.acov(0, ovf);
            c.carry(carry);
        }
        // max_diff, max_diff_dbl, min_diff, min_diff_dbl (pp. 5-115, 5-118, 5-121, 5-124)
        19..=22 => diff_select(c)?,
        // dst = max(src, dst), dst = min(src, dst) (pp. 5-105, 5-108)
        62 | 63 => extremum(c, row == 62),
        // dst = |src| (p. 5-4)
        64 => abs(c),
        // dst = -src (p. 5-313)
        65 => neg(c),
        // ACy = ACx << #SHIFTW, ACy = ACx <<C #SHIFTW (pp. 5-402, 5-404)
        13 | 14 => {
            let (dy, sx) = (c.f(Sym::AccDst, 0), c.f(Sym::AccSrc, 0));
            let n = c.shiftw();
            signed_shift(c, dy, sx, n, false, row == 14);
        }
        // ACy = ACx << Tx, ACy = ACx <<C Tx (pp. 5-398, 5-400)
        130 | 131 => {
            let (dy, sx, t) = (c.f(Sym::AccDst, 0), c.f(Sym::AccSrc, 0), c.f(Sym::TSrc, 0));
            let (n, clamp) = c.tx_shift(t);
            signed_shift(c, dy, sx, n, clamp, row == 131);
        }
        // dst = dst >> #1, dst = dst << #1 (pp. 5-407, 5-409)
        74 | 75 => {
            let dst = c.freg(Sym::Fddd, 0);
            let n = if row == 74 { -1 } else { 1 };
            match dst {
                Reg::Ac(d) => {
                    let d = u32::from(d);
                    let m = c.modes();
                    let (exact, _) = super::shift_exact(c.ac(d), n, &m);
                    let r = if m.c54cm {
                        DRes {
                            value: alu::wrap40(exact),
                            ovf: false,
                        }
                    } else {
                        alu::d_result(exact, m.m40, m.satd)
                    };
                    c.put_d(d, r);
                }
                _ => {
                    let v = c.r16(dst);
                    let exact = if n < 0 {
                        i32::from(v as i16) >> 1
                    } else {
                        i32::from(v as i16) << 1
                    };
                    let r = alu::a_result(exact, c.flag(Flag::Sata));
                    c.set16(dst, r);
                }
            }
        }
        _ => return Err(c.undef("arith: row not handled")),
    }
    Ok(())
}

/// The signed shift instruction into ACy (SPRU375G pp. 5-398..5-405): the shift, its overflow (none under C54CM),
/// SATD saturation, the count saturation reported as an overflow [S: reported, the result not saturated for it],
/// and, for `<<C`, the shifted-out bit into CARRY (0 for a zero count).
fn signed_shift(c: &mut Ctx<'_>, dy: u32, sx: u32, n: i32, clamp: bool, to_carry: bool) {
    let m = c.modes();
    let (exact, out) = super::shift_exact(c.ac(sx), n, &m);
    let r = if m.c54cm {
        DRes {
            value: alu::wrap40(exact),
            ovf: false,
        }
    } else {
        let r = alu::d_result(exact, m.m40, m.satd);
        DRes {
            value: r.value,
            ovf: r.ovf || clamp,
        }
    };
    c.put_d(dy, r);
    if to_carry {
        c.carry(n != 0 && out);
    }
}

/// `subc(Smem, ACx, ACy)` (SPRU375G p. 5-463): `ACx - (Smem << #15)`; overflow and carry always at bit 31, no
/// saturation; a non-negative difference (bit 39 = 0) becomes `(diff << 1) + 1`, a negative one leaves `ACx << 1`.
fn subc(c: &mut Ctx<'_>) -> R {
    let (sx, dy) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0));
    let w = c.rd_smem()?;
    let b = alu::ext16(w, c.flag(Flag::Sxmd), false) << 15;
    let a = alu::acv(c.ac(sx));
    let diff = a - b;
    let ovf = alu::overflows(diff, false);
    let carry = alu::carry_sub(a, b, true, false);
    let diff40 = alu::wrap40(diff);
    let v = if diff40 >> 39 & 1 == 0 {
        alu::wrap40((i128::from(alu::sx(diff40, 40)) << 1) + 1)
    } else {
        alu::wrap40(a << 1)
    };
    c.set_ac(dy, v);
    c.acov(dy, ovf);
    c.carry(carry);
    Ok(())
}

/// One dual 16-bit operation pair into ACx (SPRU375G pp. 5-136..5-158): the high path on 24 bits (`hi_a` and
/// `hi_b` 16-bit operands extended by SXMD), overflow outside 16 bits and saturation to 00 7FFFh / FF 8000h; the low
/// path on 16 bits, saturation 7FFFh / 8000h; CARRY from the high path at bit 31; with C54CM = 1, no saturation and
/// only the high path's overflow.
#[allow(clippy::too_many_arguments)] // the two paths' operands and operators
fn dual16(c: &mut Ctx<'_>, dst: u32, hi_a: u16, hi_b: u16, hi_sub: bool, lo_a: u16, lo_b: u16, lo_sub: bool) {
    let sxmd = c.flag(Flag::Sxmd);
    let a24 = alu::ext16(hi_a, sxmd, false);
    let b24 = alu::ext16(hi_b, sxmd, false);
    dual_parts(c, dst, a24, b24, hi_sub, lo_a, lo_b, lo_sub);
}

/// The dual 16-bit operation on already-extended 24-bit high operands.
#[allow(clippy::too_many_arguments)] // the two paths' operands and operators
fn dual_parts(c: &mut Ctx<'_>, dst: u32, a24: i128, b24: i128, hi_sub: bool, lo_a: u16, lo_b: u16, lo_sub: bool) {
    let m = c.modes();
    let satd = m.satd && !m.c54cm;
    let hi = if hi_sub { a24 - b24 } else { a24 + b24 };
    let hi_ovf = !(-0x8000..=0x7FFF).contains(&hi);
    let hi_v: u64 = if hi_ovf && satd {
        if hi < 0 { 0xFF_8000 } else { 0x00_7FFF }
    } else {
        (hi as u64) & 0xFF_FFFF
    };
    let (sa, sb) = (i32::from(lo_a as i16), i32::from(lo_b as i16));
    let lo = if lo_sub { sa - sb } else { sa + sb };
    let lo_ovf = !(-0x8000..=0x7FFF).contains(&lo);
    let lo_v: u64 = if lo_ovf && satd {
        if lo < 0 { 0x8000 } else { 0x7FFF }
    } else {
        u64::from(lo as u16)
    };
    // CARRY: the high path's carry (NOT borrow) out of bit 31, i.e. of its 16-bit part
    let (ha, hb) = ((a24 as u64) & 0xFFFF, (b24 as u64) & 0xFFFF);
    let carry = if hi_sub {
        ha + (!hb & 0xFFFF) + 1 > 0xFFFF
    } else {
        ha + hb > 0xFFFF
    };
    c.set_ac(dst, hi_v << 16 | lo_v);
    c.acov(dst, hi_ovf || (lo_ovf && !m.c54cm));
    c.carry(carry);
}

/// The dual 16-bit forms with a long-word operand (SPRU375G pp. 5-136..5-157, rows 365-372).
fn dual_lmem(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    let l = c.rd_lmem()?;
    let (lhi, llo) = ((l >> 16) as u16, l as u16);
    let sxmd = c.flag(Flag::Sxmd);
    let lhi24 = alu::ext16(lhi, sxmd, false);
    match row {
        // HI(ACy) = HI(Lmem) + HI(ACx), LO(ACy) = LO(Lmem) + LO(ACx) (p. 5-136)
        365..=367 => {
            let (sx, dy) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0));
            let acx = c.ac(sx);
            let x24 = i128::from(alu::sx(acx >> 16, 24));
            let xlo = acx as u16;
            match row {
                365 => dual_parts(c, dy, lhi24, x24, false, llo, xlo, false),
                // HI(ACy) = HI(ACx) - HI(Lmem), LO(ACy) = LO(ACx) - LO(Lmem) (p. 5-146)
                366 => dual_parts(c, dy, x24, lhi24, true, xlo, llo, true),
                // HI(ACy) = HI(Lmem) - HI(ACx), LO(ACy) = LO(Lmem) - LO(ACx) (p. 5-148)
                _ => dual_parts(c, dy, lhi24, x24, true, llo, xlo, true),
            }
        }
        _ => {
            let (t, dx) = (c.f(Sym::TSrc, 0), c.f(Sym::AccDst, 0));
            let tv = c.t(t);
            let t24 = alu::ext16(tv, sxmd, false);
            match row {
                // HI(ACx) = Tx - HI(Lmem), LO(ACx) = Tx - LO(Lmem) (p. 5-150)
                368 => dual_parts(c, dx, t24, lhi24, true, tv, llo, true),
                // HI(ACx) = HI(Lmem) + Tx, LO(ACx) = LO(Lmem) + Tx (p. 5-138)
                369 => dual_parts(c, dx, lhi24, t24, false, llo, tv, false),
                // HI(ACx) = HI(Lmem) - Tx, LO(ACx) = LO(Lmem) - Tx (p. 5-152)
                370 => dual_parts(c, dx, lhi24, t24, true, llo, tv, true),
                // HI(ACx) = HI(Lmem) + Tx, LO(ACx) = LO(Lmem) - Tx (p. 5-143)
                371 => dual_parts(c, dx, lhi24, t24, false, llo, tv, true),
                // HI(ACx) = HI(Lmem) - Tx, LO(ACx) = LO(Lmem) + Tx (p. 5-157)
                _ => dual_parts(c, dx, lhi24, t24, true, llo, tv, false),
            }
        }
    }
    Ok(())
}

/// `dst = max(src, dst)` / `dst = min(src, dst)` (SPRU375G pp. 5-105..5-110): an accumulator destination compares
/// bits 31-0 (M40 = 0) or 39-0 as signed values and takes the whole 40-bit source; CARRY = 0 when the source is the
/// extremum, 1 otherwise; C54CM = 1 compares with AC1 on 40 bits; no overflow. An A-unit destination compares 16
/// bits and leaves CARRY: SPRU371F §2.10.1.2 has MIN and MAX modify it "when the destination register (dst) is an
/// accumulator"; pp. 5-107 and 5-110's examples, which show it changing for an A-unit destination, are errata \[C\].
fn extremum(c: &mut Ctx<'_>, max: bool) {
    let (src, dst) = (c.freg(Sym::Fsss, 0), c.freg(Sym::Fddd, 0));
    let better = |a: i128, b: i128| if max { a > b } else { a < b };
    match dst {
        Reg::Ac(d) => {
            let d = u32::from(d);
            let m = c.modes();
            let s = c.d_operand(src);
            if m.c54cm {
                let ac1 = alu::acv(c.ac(1));
                if better(s, ac1) {
                    c.set_ac(d, alu::wrap40(s));
                    c.carry(false);
                } else {
                    c.set_ac(d, alu::wrap40(ac1));
                    c.carry(true);
                }
                return;
            }
            let dv = alu::acv(c.ac(d));
            let key = |v: i128| if m.m40 { v } else { i128::from(v as i32) };
            if better(key(s), key(dv)) {
                c.set_ac(d, alu::wrap40(s));
                c.carry(false);
            } else {
                c.carry(true);
            }
        }
        _ => {
            let (s, dv) = (c.r16(src), c.r16(dst));
            if better(i128::from(s as i16), i128::from(dv as i16)) {
                c.set16(dst, s);
            }
        }
    }
}

/// `dst = |src|` (SPRU375G p. 5-4): the sign at bit 31 (M40 = 0) or 39 (M40 = 1, or C54CM = 1) of the extended source;
/// the 40-bit negation or move with overflow and SATD saturation by M40 itself -- with C54CM = 1 the instruction runs
/// "as if M40 status bit was locally set to 1", yet "to ensure compatibility versus overflow detection and saturation
/// of destination accumulator, this instruction must be executed with M40 = 0" (p. 5-5), which only an overflow
/// detected by M40 gives meaning to, as pp. 5-119 and 5-125's "However" says of `max_diff_dbl` \[C\] (not as if M40 = 1
/// too; the core reads so); CARRY = the stored result is 0. An A-unit destination: sign at bit 15, overflow at bit 15,
/// SATA; CARRY untouched (SPRU371F §2.10.1.2 lists ABS among the CARRY writers only "when the destination register
/// (dst) is an accumulator").
fn abs(c: &mut Ctx<'_>) {
    let (src, dst) = (c.freg(Sym::Fsss, 0), c.freg(Sym::Fddd, 0));
    match dst {
        Reg::Ac(d) => {
            let d = u32::from(d);
            let m = c.modes();
            let s = c.d_operand(src);
            let pattern = alu::wrap40(s);
            let neg = (pattern >> if m.m40 || m.c54cm { 39 } else { 31 }) & 1 == 1;
            let exact = if neg { -s } else { s };
            let r = alu::d_result(exact, m.m40, m.satd);
            c.put_d(d, r);
            c.carry(r.value == 0);
        }
        _ => {
            let s = c.r16(src);
            let exact = i32::from(s as i16).abs();
            let v = alu::a_result(exact, c.flag(Flag::Sata));
            c.set16(dst, v);
        }
    }
}

/// `dst = -src` (SPRU375G p. 5-313): the two's complement; CARRY = 1 exactly when the source is 0 for an accumulator
/// destination -- an A-unit destination leaves CARRY (SPRU371F §2.10.1.2: NEG modifies it "when the destination
/// register (dst) is an accumulator") \[C\] -- 0 on the width M40 names, as "overflow detection and CARRY
/// status bit depends on M40" (p. 5-313): bits 31-0 under M40 = 0 (the subtraction's borrow at bit 31, SPRU371F
/// §2.10.1.2) \[C\].
fn neg(c: &mut Ctx<'_>) {
    let (src, dst) = (c.freg(Sym::Fsss, 0), c.freg(Sym::Fddd, 0));
    match dst {
        Reg::Ac(d) => {
            let d = u32::from(d);
            let s = c.d_operand(src);
            c.d_store(d, -s);
            let zero = if c.flag(Flag::M40) {
                alu::wrap40(s) == 0
            } else {
                alu::wrap40(s) & 0xFFFF_FFFF == 0
            };
            c.carry(zero);
        }
        _ => {
            let s = c.r16(src);
            let v = alu::a_result(-i32::from(s as i16), c.flag(Flag::Sata));
            c.set16(dst, v);
        }
    }
}

/// `max_diff` / `min_diff` (dual 16-bit) and their `_dbl` forms (SPRU375G pp. 5-114..5-125). Fields: DD = ACz (the
/// extremum), SS = ACx, SS = ACy, DD = ACw (the difference) [S: each role's k-th field is its k-th operand in the
/// syntax]. The decision bits shift into TRN0 (high path or `_dbl` with TRN0) and TRN1 from bit 15.
fn diff_select(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    let max = row <= 20;
    let (z, x, y, w) = (
        c.f(Sym::AccDst, 0),
        c.f(Sym::AccSrc, 0),
        c.f(Sym::AccSrc, 1),
        c.f(Sym::AccDst, 1),
    );
    if z == w {
        return Err(c.undef("max_diff/min_diff with one accumulator for the extremum and the difference"));
    }
    let (ax, ay) = (c.ac(x), c.ac(y));
    let better = |a: i128, b: i128| if max { a > b } else { a < b };
    if matches!(row, 19 | 21) {
        // the differences: ACw = ACy - ACx on both paths, as the dual 16-bit subtraction
        let x24 = i128::from(alu::sx(ax >> 16, 24));
        let y24 = i128::from(alu::sx(ay >> 16, 24));
        dual_parts(c, w, y24, x24, true, ay as u16, ax as u16, true);
        // the extremum per path
        let (xh, yh) = (
            i128::from((ax >> 16) as u16 as i16),
            i128::from((ay >> 16) as u16 as i16),
        );
        let (xl, yl) = (i128::from(ax as u16 as i16), i128::from(ay as u16 as i16));
        let hi_x = better(xh, yh);
        let lo_x = better(xl, yl);
        let hi = if hi_x { ax >> 16 } else { ay >> 16 } & 0xFF_FFFF;
        let lo = if lo_x { ax } else { ay } & 0xFFFF;
        c.set_ac(z, hi << 16 | lo);
        let t0 = (c.st.trn[0] >> 1) | if hi_x { 0 } else { 0x8000 };
        let t1 = (c.st.trn[1] >> 1) | if lo_x { 0 } else { 0x8000 };
        c.set16(Reg::Trn(0), t0);
        c.set16(Reg::Trn(1), t1);
    } else {
        let trn = c.f(Sym::Trn, 0) as u8;
        let m = c.modes();
        let (sx_, sy_) = (alu::acv(ax), alu::acv(ay));
        let exact = sy_ - sx_;
        let r = alu::d_result(exact, m.m40, m.satd);
        c.put_d(w, r);
        c.carry(alu::carry_sub(sy_, sx_, true, m.m40));
        let key = |v: i128| if m.m40 || m.c54cm { v } else { i128::from(v as i32) };
        let pick_x = better(key(sx_), key(sy_));
        c.set_ac(z, if pick_x { ax } else { ay });
        let t = (c.st.trn[usize::from(trn)] >> 1) | if pick_x { 0 } else { 0x8000 };
        c.set16(Reg::Trn(trn), t);
    }
    Ok(())
}
