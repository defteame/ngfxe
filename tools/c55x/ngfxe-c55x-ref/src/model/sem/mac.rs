// SPDX-License-Identifier: MPL-2.0

//! The multiply, multiply-and-accumulate and multiply-and-subtract families, square, square distance, absolute
//! distance, the dual MACs, `firs`/`firsn`, `lms`, `rnd` and `saturate` (SPRU375G pp. 5-2, 5-27, 5-168..5-174,
//! 5-216..5-224, 5-255..5-327, 5-380..5-383, 5-419..5-429).
//!
//! The product is the exact 17 x 17 product, doubled under FRCT, 7FFF FFFFh when SMUL, FRCT and SATD meet two 18000h
//! operands [S: "the 32-bit result of the multiplication is sign extended to 40 bits" read as the exact product; the
//! two differ only for products that need more than 32 bits, and p. 5-222's example adds an unsigned product above 2^31
//! as a positive value]. MAC operands are sign-extended to 17 bits regardless of SXMD (SPRU371F §2.10.2.11) or
//! zero-extended under `uns` \[C\]. The operands of the forms with `uns()` options -- the dual MACs (rows 180-193) and
//! `Xmem * Ymem` (rows 197-200) -- are the manuals' conflict: SPRU374G's and SPRU375G's pages of those forms extend a
//! signed operand "according to SXMD", SPRU371F whatever SXMD, and the firmware clears SXMD only around unsigned work
//! (the register's ST1_55 bit 0), so nothing decides \[U\]; where the two readings differ -- a signed operand with bit
//! 15 set under SXMD = 0 -- the packet stops ([`dual_op`]).

use crate::fault::Fault;
use crate::model::alu::{self, DRes};
use crate::model::ctx::{Ctx, R};
use crate::model::regs::Reg;
use crate::model::status::Flag;
use crate::shared::Sym;

/// One MAC result into ACn: `acc` (the accumulator term, or none for a plain product) plus or minus the product of
/// `a` and `b`, rounded under `rnd`, checked with M40 (or 1 under `m40`), saturated by SATD.
#[allow(clippy::too_many_arguments)] // the MAC's inputs, as the pages list them
fn mac(c: &mut Ctx<'_>, dst: u32, acc: Option<i128>, sub: bool, a: i128, b: i128, rnd: bool, m40: bool) {
    let m = c.modes();
    // The mutation tests' FrctProduct (the `faults` feature only): the product not doubled under FRCT
    let pm = if c.cfg.fault(Fault::FrctProduct) {
        alu::Modes { frct: false, ..m }
    } else {
        m
    };
    let p = alu::product(a, b, &pm);
    let exact = match acc {
        None => p,
        Some(v) if sub => v - p,
        Some(v) => v + p,
    };
    // The mutation tests' RoundConst (the `faults` feature only): rounding adds 7FFFh (under RDM = 0)
    let exact = if rnd && c.cfg.fault(Fault::RoundConst) {
        exact - 1
    } else {
        exact
    };
    let r = finish(exact, rnd, m.m40 || m40, m.satd, m.rdm, true);
    c.put_d(dst, r);
}

/// Rounding (8000h added per RDM), the overflow test and SATD saturation, then the LSBs cleared when rounding and
/// `clear` (SPRU375G p. 5-383's example: the saturated value is then cleared, 00 7FFF 0000).
fn finish(exact: i128, rnd: bool, m40: bool, satd: bool, rdm: bool, clear: bool) -> DRes {
    let v = if rnd { alu::round(exact, rdm, false) } else { exact };
    let mut r = alu::d_result(v, m40, satd);
    if rnd && clear {
        r.value &= !0xFFFF;
    }
    r
}

/// A 16-bit multiplier operand (sign-extended to 17 bits, or zero-extended under `uns`).
fn op16(v: u16, uns: bool) -> i128 {
    alu::mop16(v, uns)
}

/// A multiplier operand of a form with `uns()` options (the dual MACs, `Xmem * Ymem`): as [`op16`], except where
/// the manuals disagree -- a signed operand with bit 15 set under SXMD = 0 -- which stops (the module's note).
fn dual_op(c: &Ctx<'_>, v: u16, uns: bool) -> R<i128> {
    if !uns && v & 0x8000 != 0 && !c.flag(Flag::Sxmd) {
        return Err(c.undef(
            "a signed dual-MAC operand with bit 15 set under SXMD = 0: SPRU371F and SPRU375G extend it differently",
        ));
    }
    Ok(op16(v, uns))
}

pub(super) fn run(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    let rnd = c.fo(Sym::Rnd, 0) == Some(1);
    match row {
        // ACy = rnd(ACx * K8) (p. 5-259): no overflow detection ("Affects none")
        53 => {
            let (k, sx, dy) = (c.f(Sym::KSig, 0), c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0));
            let m = c.modes();
            let p = alu::product(alu::mop_ac(c.ac(sx)), i128::from(alu::sx(u64::from(k), 8)), &m);
            let v = if rnd { alu::round(p, m.rdm, true) } else { p };
            c.set_ac(dy, alu::wrap40(v));
        }
        // ACy = rnd(ACx + (Tx * K8)) (p. 5-275)
        54 => {
            let (k, sx, dy, t) = (
                c.f(Sym::KSig, 0),
                c.f(Sym::AccSrc, 0),
                c.f(Sym::AccDst, 0),
                c.f(Sym::TSrc, 0),
            );
            let acc = alu::acv(c.ac(sx));
            let (a, b) = (op16(c.t(t), false), i128::from(alu::sx(u64::from(k), 8)));
            mac(c, dy, Some(acc), false, a, b, rnd, false);
        }
        // ACy = rnd(ACy + |ACx|) (p. 5-27): ACx(32-16) times 1 or -1 by bit 32, into ACy's lower part
        115 => {
            let (dy, sx) = (c.f(Sym::AccDst, 0), c.f(Sym::AccSrc, 0));
            let x = alu::mop_ac(c.ac(sx));
            let sign = if (c.ac(sx) >> 32) & 1 == 1 { -1 } else { 1 };
            let acc = alu::acv(c.ac(dy));
            mac(c, dy, Some(acc), false, x, sign, rnd, false);
        }
        // ACy = rnd(ACy +/- (ACx * ACx)), rnd(ACy * ACx), rnd(ACx * ACx) (pp. 5-423, 5-426, 5-257, 5-420)
        116..=119 => {
            let (dy, sx) = (c.f(Sym::AccDst, 0), c.f(Sym::AccSrc, 0));
            let x = alu::mop_ac(c.ac(sx));
            let acc = alu::acv(c.ac(dy));
            match row {
                116 => mac(c, dy, Some(acc), false, x, x, rnd, false),
                117 => mac(c, dy, Some(acc), true, x, x, rnd, false),
                118 => {
                    let y = alu::mop_ac(c.ac(dy));
                    mac(c, dy, None, false, y, x, rnd, false);
                }
                _ => mac(c, dy, None, false, x, x, rnd, false),
            }
        }
        // ACy = rnd(ACx) (p. 5-380): no CARRY; C54CM keeps the LSBs
        120 => {
            let (dy, sx) = (c.f(Sym::AccDst, 0), c.f(Sym::AccSrc, 0));
            let m = c.modes();
            let v = alu::acv(c.ac(sx));
            let r = finish(v, rnd, m.m40, m.satd, m.rdm, !m.c54cm);
            c.put_d(dy, r);
        }
        // ACy = saturate(rnd(ACx)) (p. 5-382): overflow at bit 31, always saturated
        121 => {
            let (dy, sx) = (c.f(Sym::AccDst, 0), c.f(Sym::AccSrc, 0));
            let m = c.modes();
            let v = alu::acv(c.ac(sx));
            let r = finish(v, rnd, false, true, m.rdm, !m.c54cm);
            c.put_d(dy, r);
        }
        // ACy = rnd(ACy +/- (ACx * Tx)), rnd(ACx * Tx), rnd((ACy * Tx) + ACx) (pp. 5-273, 5-295, 5-258, 5-274)
        122..=125 => {
            let (dy, sx, t) = (c.f(Sym::AccDst, 0), c.f(Sym::AccSrc, 0), c.f(Sym::TSrc, 0));
            let tv = op16(c.t(t), false);
            match row {
                122 | 123 => {
                    let acc = alu::acv(c.ac(dy));
                    let x = alu::mop_ac(c.ac(sx));
                    mac(c, dy, Some(acc), row == 123, x, tv, rnd, false);
                }
                124 => {
                    let x = alu::mop_ac(c.ac(sx));
                    mac(c, dy, None, false, x, tv, rnd, false);
                }
                _ => {
                    let y = alu::mop_ac(c.ac(dy));
                    let acc = alu::acv(c.ac(sx));
                    mac(c, dy, Some(acc), false, y, tv, rnd, false);
                }
            }
        }
        // ACy = rnd(ACx * K16), rnd(ACx + (Tx * K16)) (pp. 5-260, 5-276)
        160 | 161 => {
            let k = op16(c.f(Sym::KSig, 0) as u16, false);
            let (sx, dy) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0));
            if row == 160 {
                let x = alu::mop_ac(c.ac(sx));
                mac(c, dy, None, false, x, k, rnd, false);
            } else {
                let t = c.f(Sym::TSrc, 0);
                let acc = alu::acv(c.ac(sx));
                let tv = op16(c.t(t), false);
                mac(c, dy, Some(acc), false, tv, k, rnd, false);
            }
        }
        180..=193 => dual_mac(c, rnd)?,
        // mar(Xmem), mar(Ymem), mar(coef(Cmem)) (p. 5-316): the modifications are the address stage's
        194 => {}
        195 | 196 => firs(c)?,
        197..=200 => {
            let (dx, g) = (c.f(Sym::AccDst, 0), c.f(Sym::M40, 0) == 1);
            let uu = c.f(Sym::Uns, 0);
            let (xv, yv) = (c.rd_op(b'x')?, c.rd_op(b'y')?);
            let (a, b) = (dual_op(c, xv, uu & 2 != 0)?, dual_op(c, yv, uu & 1 != 0)?);
            match row {
                // ACx = M40(rnd(uns(Xmem) * uns(Ymem))) (p. 5-264)
                197 => mac(c, dx, None, false, a, b, rnd, g),
                _ => {
                    let sx = c.f(Sym::AccSrc, 0);
                    let acc = match row {
                        // (ACx >> #16) with ACx(39) extended (p. 5-284)
                        199 => alu::acv(c.ac(sx)) >> 16,
                        _ => alu::acv(c.ac(sx)),
                    };
                    mac(c, dx, Some(acc), row == 200, a, b, rnd, g);
                }
            }
            t3_update(c, xv);
        }
        // ACx = rnd(ACx -/+ (Tx * Xmem)), ACy = Ymem << #16 [, T3 = Xmem] (pp. 5-302, 5-288)
        201 | 202 => {
            let (dx, dy, t) = (c.f(Sym::AccDst, 0), c.f(Sym::AccDst, 1), c.f(Sym::TSrc, 0));
            let (xv, yv) = (c.rd_op(b'x')?, c.rd_op(b'y')?);
            let acc = alu::acv(c.ac(dx));
            let tv = op16(c.t(t), false);
            mac(c, dx, Some(acc), row == 201, tv, op16(xv, false), rnd, false);
            let (v, ovf) = c.pre_shift(alu::ext16(yv, c.flag(Flag::Sxmd), false), 16, false);
            let m = c.modes();
            let r = alu::d_result(v, m.m40, m.satd);
            c.put_d(
                dy,
                DRes {
                    value: r.value,
                    ovf: r.ovf || ovf,
                },
            );
            t3_update(c, xv);
        }
        // lms(Xmem, Ymem, ACx, ACy) (p. 5-173)
        203 => {
            let (dx, dy) = (c.f(Sym::AccDst, 0), c.f(Sym::AccDst, 1));
            let (xv, yv) = (c.rd_op(b'x')?, c.rd_op(b'y')?);
            let accy = alu::acv(c.ac(dy));
            mac(c, dy, Some(accy), false, op16(xv, false), op16(yv, false), false, false);
            let m = c.modes();
            let (s, ovf) = c.pre_shift(alu::ext16(xv, m.sxmd, false), 16, false);
            let a = alu::acv(c.ac(dx));
            // "ACx = rnd(ACx + (Xmem << #16))": the opcode's % bit carries Table 6-2's meaning [S]
            let r = finish(a + s, rnd, m.m40, m.satd, m.rdm, !m.c54cm);
            c.put_d(
                dx,
                DRes {
                    value: r.value,
                    ovf: r.ovf || ovf,
                },
            );
            c.carry(alu::carry_add(a, s, false, m.m40));
        }
        // sqdst(Xmem, Ymem, ACx, ACy) (p. 5-428): ACy = ACy + ACx(32-16)^2, ACx = (Xmem << #16) - (Ymem << #16)
        204 => {
            let (dx, dy) = (c.f(Sym::AccDst, 0), c.f(Sym::AccDst, 1));
            let x = alu::mop_ac(c.ac(dx));
            let accy = alu::acv(c.ac(dy));
            mac(c, dy, Some(accy), false, x, x, rnd, false);
            alu_sub_xy(c, dx)?;
        }
        // abdst(Xmem, Ymem, ACx, ACy) (p. 5-2): ACy = ACy + |HI(ACx)| through the MAC, as p. 5-27 computes |ACx|
        // (ACx(32-16) times 1 or -1 by bit 32, FRCT applied) [S by that page]; ACx = (Xmem << #16) - (Ymem << #16)
        205 => {
            let (dx, dy) = (c.f(Sym::AccDst, 0), c.f(Sym::AccDst, 1));
            let acx = c.ac(dx);
            let x = alu::mop_ac(acx);
            let sign = if (acx >> 32) & 1 == 1 { -1 } else { 1 };
            let accy = alu::acv(c.ac(dy));
            mac(c, dy, Some(accy), false, x, sign, rnd, false);
            alu_sub_xy(c, dx)?;
        }
        // ACy = rnd(Tx * Xmem) / rnd(ACy +/- (Tx * Xmem)), Ymem = HI(ACx << T2) [, T3 = Xmem] (pp. 5-269, 5-292,
        // 5-311)
        206..=208 => {
            let (sx, dy, t) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0), c.f(Sym::TSrc, 0));
            let xv = c.rd_op(b'x')?;
            let stored = super::mov::hi_shifted_t2(c, sx);
            let tv = op16(c.t(t), false);
            let acc = alu::acv(c.ac(dy));
            match row {
                206 => mac(c, dy, None, false, tv, op16(xv, false), rnd, false),
                207 => mac(c, dy, Some(acc), false, tv, op16(xv, false), rnd, false),
                _ => mac(c, dy, Some(acc), true, tv, op16(xv, false), rnd, false),
            }
            c.wr_op(b'y', stored)?;
            t3_update(c, xv);
        }
        // ACx = rnd(ACx + (Smem * coef(Cmem))) [, T3 = Smem], delay(Smem) (p. 5-286)
        239 => {
            let dx = c.f(Sym::AccDst, 0);
            let w = c.rd_smem()?;
            let cv = c.rd_op(b'c')?;
            let acc = alu::acv(c.ac(dx));
            mac(c, dx, Some(acc), false, op16(w, false), op16(cv, false), rnd, false);
            t3_update(c, w);
            super::mov::delay(c, w)?;
        }
        // ACx = rnd(Smem * coef(Cmem)), rnd(ACx +/- (Smem * coef(Cmem))) [, T3 = Smem] (pp. 5-261, 5-277, 5-296)
        240..=242 => {
            let dx = c.f(Sym::AccDst, 0);
            let w = c.rd_smem()?;
            let cv = c.rd_op(b'c')?;
            let acc = alu::acv(c.ac(dx));
            let acc = (row != 240).then_some(acc);
            mac(c, dx, acc, row == 242, op16(w, false), op16(cv, false), rnd, false);
            t3_update(c, w);
        }
        // ACy = rnd(ACy +/- (Smem * ACx)), rnd(ACx +/- (Smem * Smem)), rnd(Smem * ACx), rnd(Smem * Smem)
        // [, T3 = Smem] (pp. 5-279, 5-298, 5-424, 5-427, 5-262, 5-421)
        243..=248 => {
            let dy = c.f(Sym::AccDst, 0);
            let w = c.rd_smem()?;
            let s = op16(w, false);
            match row {
                243 | 244 => {
                    let sx = c.f(Sym::AccSrc, 0);
                    let x = alu::mop_ac(c.ac(sx));
                    let acc = alu::acv(c.ac(dy));
                    mac(c, dy, Some(acc), row == 244, s, x, rnd, false);
                }
                245 | 246 => {
                    let sx = c.f(Sym::AccSrc, 0);
                    let acc = alu::acv(c.ac(sx));
                    mac(c, dy, Some(acc), row == 246, s, s, rnd, false);
                }
                247 => {
                    let sx = c.f(Sym::AccSrc, 0);
                    let x = alu::mop_ac(c.ac(sx));
                    mac(c, dy, None, false, s, x, rnd, false);
                }
                _ => mac(c, dy, None, false, s, s, rnd, false),
            }
            t3_update(c, w);
        }
        // ACx = rnd(uns(Tx * Smem)) [, T3 = Smem] (p. 5-266): with uns the whole multiplication is unsigned (`L3-MPYMU`
        // [D]): Tx and Smem zero-extended to 17 bits, the product (doubled under FRCT) taken to 32 bits and
        // zero-extended to 40, then rounding per RDM, the overflow per M40 and SATD's saturation as the page gives
        // them. The page extends both inputs by sign and lets uns reach only the result; uns applied to an instruction
        // rather than to an operand affects the whole operation, multiplies among them (§1.4.2.4, p. 1-18) [C], and the
        // firmware's compiled 32-bit multiply needs its low words multiplied unsigned (the register's evidence) [C].
        // SMUL's -8000h x -8000h case cannot arise with uns. Without uns both inputs are sign-extended and the product
        // exact; both page models.
        249 => {
            let (dx, t) = (c.f(Sym::AccDst, 0), c.f(Sym::TSrc, 0));
            let uns = c.f(Sym::Uns, 0) == 1;
            let w = c.rd_smem()?;
            let m = c.modes();
            let p = alu::product(op16(c.t(t), uns), op16(w, uns), &m);
            let p = if uns { p & 0xFFFF_FFFF } else { p };
            let r = finish(p, rnd, m.m40, m.satd, m.rdm, true);
            c.put_d(dx, r);
            t3_update(c, w);
        }
        // ACy = rnd(ACx +/- (Tx * Smem)) [, T3 = Smem] (pp. 5-280, 5-299)
        250 | 251 => {
            let (dy, t, sx) = (c.f(Sym::AccDst, 0), c.f(Sym::TSrc, 0), c.f(Sym::AccSrc, 0));
            let w = c.rd_smem()?;
            let acc = alu::acv(c.ac(sx));
            mac(
                c,
                dy,
                Some(acc),
                row == 251,
                op16(c.t(t), false),
                op16(w, false),
                rnd,
                false,
            );
            t3_update(c, w);
        }
        // ACx = rnd(Smem * K8) [, T3 = Smem] (p. 5-263): no overflow detection
        385 => {
            let (k, dx) = (c.f(Sym::KSig, 0), c.f(Sym::AccDst, 0));
            let w = c.rd_smem()?;
            let m = c.modes();
            let p = alu::product(op16(w, false), i128::from(alu::sx(u64::from(k), 8)), &m);
            let v = if rnd { alu::round(p, m.rdm, true) } else { p };
            c.set_ac(dx, alu::wrap40(v));
            t3_update(c, w);
        }
        // ACy = rnd(ACx + (Smem * K8)) [, T3 = Smem] (p. 5-281)
        386 => {
            let (k, sx, dy) = (c.f(Sym::KSig, 0), c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0));
            let w = c.rd_smem()?;
            let acc = alu::acv(c.ac(sx));
            mac(
                c,
                dy,
                Some(acc),
                false,
                op16(w, false),
                i128::from(alu::sx(u64::from(k), 8)),
                rnd,
                false,
            );
            t3_update(c, w);
        }
        _ => return Err(c.undef("mac: row not handled")),
    }
    Ok(())
}

/// The optional `T3 = Smem` / `T3 = Xmem` (the `U` field).
fn t3_update(c: &mut Ctx<'_>, v: u16) {
    if c.fo(Sym::T3, 0) == Some(1) {
        c.set16(Reg::T(3), v);
    }
}

/// `ACx = (Xmem << #16) - (Ymem << #16)` as `sqdst` and `abdst` perform it (pp. 5-428, 5-2), with CARRY.
fn alu_sub_xy(c: &mut Ctx<'_>, dx: u32) -> R {
    let (xv, yv) = (c.rd_op(b'x')?, c.rd_op(b'y')?);
    let sxmd = c.flag(Flag::Sxmd);
    let (a, oa) = c.pre_shift(alu::ext16(xv, sxmd, false), 16, false);
    let (b, ob) = c.pre_shift(alu::ext16(yv, sxmd, false), 16, false);
    let m = c.modes();
    let r = alu::d_result(a - b, m.m40, m.satd);
    c.put_d(
        dx,
        DRes {
            value: r.value,
            ovf: r.ovf || oa || ob,
        },
    );
    c.carry(alu::carry_sub(a, b, true, m.m40));
    Ok(())
}

/// The dual MACs with `Xmem`, `Ymem` and a shared `coef(Cmem)` (rows 180-193; SPRU375G pp. 5-216..5-224,
/// 5-267, 5-290, 5-304..5-326). `uu`: the first `u` qualifies the data operands (Xmem and Ymem, which must agree,
/// p. 1-19), the second the coefficient [S: by the syntax's order].
fn dual_mac(c: &mut Ctx<'_>, rnd: bool) -> R {
    let row = c.row();
    let g = c.f(Sym::M40, 0) == 1;
    let uu = c.f(Sym::Uns, 0);
    let (ud, uc) = (uu & 2 != 0, uu & 1 != 0);
    let dx = c.f(Sym::AccDst, 0);
    let cv = dual_op(c, c.rd_op(b'c')?, uc)?;
    let single = matches!(row, 183 | 187 | 189 | 192);
    let yv = dual_op(c, c.rd_op(b'y')?, ud)?;
    if single {
        // mar(Xmem), ACx = ... Ymem * coef(Cmem)
        let acc = alu::acv(c.ac(dx));
        match row {
            183 => mac(c, dx, None, false, yv, cv, rnd, g),
            187 => mac(c, dx, Some(acc), false, yv, cv, rnd, g),
            189 => mac(c, dx, Some(acc >> 16), false, yv, cv, rnd, g),
            _ => mac(c, dx, Some(acc), true, yv, cv, rnd, g),
        }
        return Ok(());
    }
    let dy = c.f(Sym::AccDst, 1);
    if dx == dy {
        return Err(c.undef("a dual MAC with one destination for both results"));
    }
    let xv = dual_op(c, c.rd_op(b'x')?, ud)?;
    let (ax, ay) = (alu::acv(c.ac(dx)), alu::acv(c.ac(dy)));
    // (x part, y part): None = product only; Some((acc, sub))
    type Part = Option<(i128, bool)>;
    let (px, py): (Part, Part) = match row {
        180 => (None, None),
        181 => (Some((ax, false)), None),
        182 => (Some((ax, true)), None),
        184 => (Some((ax, false)), Some((ay, false))),
        185 => (Some((ax, true)), Some((ay, false))),
        186 => (Some((ax >> 16, false)), Some((ay, false))),
        188 => (Some((ax, true)), Some((ay >> 16, false))),
        190 => (None, Some((ay >> 16, false))),
        191 => (Some((ax >> 16, false)), Some((ay >> 16, false))),
        _ => (Some((ax, true)), Some((ay, true))),
    };
    let (accx, subx) = px.map_or((None, false), |(a, s)| (Some(a), s));
    let (accy, suby) = py.map_or((None, false), |(a, s)| (Some(a), s));
    mac(c, dx, accx, subx, xv, cv, rnd, g);
    mac(c, dy, accy, suby, yv, cv, rnd, g);
    Ok(())
}

/// `firs` / `firsn` (pp. 5-170, 5-168): ACy = ACy + ACx(32-16) * Cmem, ACx = (Xmem << #16) +/- (Ymem << #16). The
/// opcode carries `U` and `%`, which the syntax omits; they keep Table 6-2's meanings (`T3 = Xmem`, rounding of the
/// MAC) \[S\].
fn firs(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    let rnd = c.fo(Sym::Rnd, 0) == Some(1);
    let (dx, dy) = (c.f(Sym::AccDst, 0), c.f(Sym::AccDst, 1));
    let cv = op16(c.rd_op(b'c')?, false);
    let x = alu::mop_ac(c.ac(dx));
    let accy = alu::acv(c.ac(dy));
    mac(c, dy, Some(accy), false, x, cv, rnd, false);
    let (xv, yv) = (c.rd_op(b'x')?, c.rd_op(b'y')?);
    t3_update(c, xv);
    let sxmd = c.flag(Flag::Sxmd);
    let (a, oa) = c.pre_shift(alu::ext16(xv, sxmd, false), 16, false);
    let (b, ob) = c.pre_shift(alu::ext16(yv, sxmd, false), 16, false);
    let m = c.modes();
    let sub = row == 196;
    let exact = if sub { a - b } else { a + b };
    let r = alu::d_result(exact, m.m40, m.satd);
    c.put_d(
        dx,
        DRes {
            value: r.value,
            ovf: r.ovf || oa || ob,
        },
    );
    let carry = if sub {
        alu::carry_sub(a, b, true, m.m40)
    } else {
        alu::carry_add(a, b, false, m.m40)
    };
    c.carry(carry);
    Ok(())
}
