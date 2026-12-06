// SPDX-License-Identifier: MPL-2.0

//! Bitwise AND/OR/XOR/NOT, the logical shifts and rotates, the register comparisons, the bit tests and bit
//! manipulations of registers, memory and status registers, `exp`, `mant`, `count`, `sftc`, `field_extract` and
//! `field_expand` (SPRU375G pp. 5-38..5-65, 5-84..5-104, 5-126..5-135, 5-166..5-167, 5-376..5-396,
//! 5-504..5-513).

use crate::model::alu;
use crate::model::ctx::{Ctx, R};
use crate::model::regs::Reg;
use crate::model::status::{self, Flag};
use crate::shared::Sym;

/// The logical shift of the D-unit shifter (SPRU375G §1.3.6.2): on 32 bits with the guard bits cleared (M40 = 0)
/// or on 40 bits; 0 comes in; returns the value and the last bit shifted out (false for a zero count).
#[must_use]
pub fn lshift(ac: u64, n: i32, m40: bool) -> (u64, bool) {
    let width: u32 = if m40 { 40 } else { 32 };
    let mask = (1u64 << width) - 1;
    let v = ac & mask;
    if n == 0 {
        return (v, false);
    }
    if n > 0 {
        let n = n as u32;
        let out = n <= width && (v >> (width - n)) & 1 == 1;
        let r = if n >= width { 0 } else { (v << n) & mask };
        (r, out)
    } else {
        let k = (-n) as u32;
        let out = k <= width && (v >> (k - 1)) & 1 == 1;
        let r = if k >= width { 0 } else { v >> k };
        (r, out)
    }
}

#[derive(Clone, Copy)]
enum Op {
    And,
    Or,
    Xor,
}

impl Op {
    fn of(row: u16) -> Op {
        match row {
            8 | 50 | 59 | 143 | 164 | 171 | 255 | 381 => Op::And,
            9 | 51 | 60 | 144 | 165 | 172 | 256 | 382 => Op::Or,
            _ => Op::Xor,
        }
    }

    fn apply(self, a: u64, b: u64) -> u64 {
        match self {
            Op::And => a & b,
            Op::Or => a | b,
            Op::Xor => a ^ b,
        }
    }
}

/// `dst = x op y`: an accumulator destination on 40 bits with every operand zero-extended, an A-unit destination on
/// 16 bits (SPRU375G p. 5-39: "input operands are zero extended to 40 bits").
fn reg_logic(c: &mut Ctx<'_>, dst: Reg, x: u64, y: u64, op: Op) {
    match dst {
        Reg::Ac(n) => c.set_ac(u32::from(n), op.apply(x, y) & alu::MASK40),
        _ => c.set16(dst, op.apply(x, y) as u16),
    }
}

/// A register's value as a logical operand: an accumulator's 40 bits, an A-unit register zero-extended; under an
/// A-unit destination only the 16 LSBs matter.
fn lval(c: &Ctx<'_>, r: Reg) -> u64 {
    match r {
        Reg::Ac(n) => c.ac(u32::from(n)),
        _ => u64::from(c.r16(r)),
    }
}

/// Which TC a one-bit field selects (Table 6-2 `t`: 0 TC1, 1 TC2).
fn tc(bit: u32) -> Flag {
    if bit & 1 == 0 { Flag::Tc1 } else { Flag::Tc2 }
}

pub(super) fn run(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    match row {
        // ACy = ACy op (ACx <<< #SHIFTW) (pp. 5-43, 5-53, 5-62): the logical shift per M40 [S: the C54CM note
        // implies M40 otherwise], or on 40 bits under C54CM; CARRY unaffected
        8..=10 => {
            let (dy, sx) = (c.f(Sym::AccDst, 0), c.f(Sym::AccSrc, 0));
            let n = c.shiftw();
            let m = c.modes();
            let (s, _) = lshift(c.ac(sx), n, m.m40 || m.c54cm);
            let v = Op::of(row).apply(c.ac(dy), s);
            c.set_ac(dy, v);
        }
        // ACy = ACx <<< #SHIFTW (p. 5-393)
        15 => {
            let (dy, sx) = (c.f(Sym::AccDst, 0), c.f(Sym::AccSrc, 0));
            let n = c.shiftw();
            let (v, out) = lshift(c.ac(sx), n, c.flag(Flag::M40));
            c.set_ac(dy, v);
            c.carry(out);
        }
        // ACy = ACx <<< Tx (p. 5-392): the count saturated to -32..31 (C54CM: 6 LSBs, modulo 16), no overflow
        129 => {
            let (dy, sx, t) = (c.f(Sym::AccDst, 0), c.f(Sym::AccSrc, 0), c.f(Sym::TSrc, 0));
            let (n, _) = c.tx_shift(t);
            let (v, out) = lshift(c.ac(sx), n, c.flag(Flag::M40));
            c.set_ac(dy, v);
            c.carry(out);
        }
        // dst = dst <<< #1, dst = dst >>> #1 (pp. 5-395, 5-396)
        100 | 101 => {
            let dst = c.freg(Sym::Fddd, 0);
            let n = if row == 100 { 1 } else { -1 };
            match dst {
                Reg::Ac(d) => {
                    let (v, out) = lshift(c.ac(u32::from(d)), n, c.flag(Flag::M40));
                    c.set_ac(u32::from(d), v);
                    c.carry(out);
                }
                _ => {
                    let v = c.r16(dst);
                    let (r, out) = if n > 0 {
                        (v << 1, v >> 15 == 1)
                    } else {
                        (v >> 1, v & 1 == 1)
                    };
                    c.set16(dst, r);
                    c.carry(out);
                }
            }
        }
        // Tx = exp(ACx) (p. 5-131)
        16 => {
            let (sx, td) = (c.f(Sym::AccSrc, 0), c.f(Sym::TDst, 0));
            let v = c.ac(sx);
            let e = if v == 0 { 0 } else { redundant_sign_bits(v) - 8 };
            c.set16(Reg::T(td as u8), e as u16);
        }
        // ACy = mant(ACx), Tx = -exp(ACx) (p. 5-132)
        17 => {
            let (dy, sx, td) = (c.f(Sym::AccDst, 0), c.f(Sym::AccSrc, 0), c.f(Sym::TDst, 0));
            let v = c.ac(sx);
            if v == 0 {
                c.set_ac(dy, 0);
                c.set16(Reg::T(td as u8), 0x8000);
            } else {
                let r = redundant_sign_bits(v);
                let shift = r - 8;
                let s = i128::from(alu::sx(v, 40));
                let m = if shift >= 0 { s << shift } else { s >> (-shift) };
                c.set_ac(dy, alu::wrap40(m));
                c.set16(Reg::T(td as u8), (8 - r) as u16);
            }
        }
        // Tx = count(ACx, ACy, TCx) (p. 5-134)
        18 => {
            let (x, y) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccSrc, 1));
            let (td, t) = (c.f(Sym::TDst, 0), c.f(Sym::Tc, 0));
            let n = (c.ac(x) & c.ac(y) & alu::MASK40).count_ones();
            c.set16(Reg::T(td as u8), n as u16);
            c.set_flag(tc(t), n & 1 == 1);
        }
        // TCx = uns(src RELOP dst) and its AND/OR forms (pp. 5-93..5-104)
        23..=27 => compare(c),
        // rotates (pp. 5-376, 5-378)
        28 | 29 => rotate(c, row == 28),
        // dst = src op k8 (pp. 5-40, 5-50, 5-59)
        50..=52 => {
            let k = u64::from(c.f(Sym::KUns, 0));
            let (dst, src) = (c.freg(Sym::Fddd, 0), c.freg(Sym::Fsss, 0));
            let s = lval(c, src);
            reg_logic(c, dst, s, k, Op::of(row));
        }
        // dst = dst op src (pp. 5-39, 5-49, 5-58)
        59..=61 => {
            let (src, dst) = (c.freg(Sym::Fsss, 0), c.freg(Sym::Fddd, 0));
            let (s, d) = (lval(c, src), lval(c, dst));
            reg_logic(c, dst, d, s, Op::of(row));
        }
        // dst = ~src (p. 5-129)
        66 => {
            let (src, dst) = (c.freg(Sym::Fsss, 0), c.freg(Sym::Fddd, 0));
            match dst {
                Reg::Ac(d) => {
                    let s = lval(c, src);
                    c.set_ac(u32::from(d), !s & alu::MASK40);
                }
                _ => {
                    let s = c.r16(src);
                    c.set16(dst, !s);
                }
            }
        }
        // bit(STx, k4) = #0 / #1 (pp. 5-90, 5-386)
        82..=89 => {
            let k = c.f(Sym::KUns, 0) as u8;
            let reg = usize::from((row - 82) / 2) as u8;
            let set = (row - 82) % 2 == 1;
            status_bit(c, reg, k, set);
        }
        // ACx = sftc(ACx, TCx) (p. 5-389)
        128 => {
            let (d, t) = (c.f(Sym::AccDst, 0), c.f(Sym::Tc, 0));
            let v = c.ac(d);
            if v & alu::MASK40 == 0 {
                c.set_flag(tc(t), true);
            } else if (v >> 31) & 1 == (v >> 30) & 1 {
                c.set_ac(d, (v << 1) & alu::MASK40);
                c.set_flag(tc(t), false);
            } else {
                c.set_flag(tc(t), true);
            }
        }
        // ACy = ACx op (k16 <<< #SHFT) (pp. 5-45, 5-55, 5-64)
        143..=145 => {
            let k = u64::from(c.f(Sym::KUns, 0));
            let (sx, dy) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0));
            let n = c.f(Sym::Shift4, 0);
            let v = Op::of(row).apply(c.ac(sx), k << n);
            c.set_ac(dy, v & alu::MASK40);
        }
        // dst = field_extract(ACx, k16), dst = field_expand(ACx, k16) (pp. 5-167, 5-166)
        147 | 148 => {
            let k = c.f(Sym::KUns, 0) as u16;
            let (dst, sx) = (c.freg(Sym::Fddd, 0), c.f(Sym::AccSrc, 0));
            let src = c.ac(sx) as u16;
            let v = if row == 147 {
                field_extract(src, k)
            } else {
                field_expand(src, k)
            };
            c.set_dst(dst, u64::from(v));
        }
        // ACy = ACx op (k16 <<< #16) (pp. 5-44, 5-54, 5-63)
        164..=166 => {
            let k = u64::from(c.f(Sym::KUns, 0));
            let (sx, dy) = (c.f(Sym::AccSrc, 0), c.f(Sym::AccDst, 0));
            let v = Op::of(row).apply(c.ac(sx), k << 16);
            c.set_ac(dy, v & alu::MASK40);
        }
        // dst = src op k16 (pp. 5-41, 5-51, 5-60)
        171..=173 => {
            let k = u64::from(c.f(Sym::KUns, 0));
            let (dst, src) = (c.freg(Sym::Fddd, 0), c.freg(Sym::Fsss, 0));
            let s = lval(c, src);
            reg_logic(c, dst, s, k, Op::of(row));
        }
        // dst = src op Smem (pp. 5-42, 5-52, 5-61)
        255..=257 => {
            let (dst, src) = (c.freg(Sym::Fddd, 0), c.freg(Sym::Fsss, 0));
            let w = u64::from(c.rd_smem()?);
            let s = lval(c, src);
            reg_logic(c, dst, s, w, Op::of(row));
        }
        // TCx = bit(Smem, k4) (p. 5-510)
        258 | 259 => {
            let k = c.f(Sym::KUns, 0);
            let w = c.rd_smem()?;
            c.set_flag(if row == 258 { Flag::Tc1 } else { Flag::Tc2 }, (w >> k) & 1 == 1);
        }
        // TCx = bit(Smem, src) (p. 5-509): bit number = src(3-0)
        299 => {
            let (src, t) = (c.freg(Sym::Fsss, 0), c.f(Sym::Tc, 0));
            let w = c.rd_smem()?;
            let b = c.r16(src) & 0xF;
            c.set_flag(tc(t), (w >> b) & 1 == 1);
        }
        // TCx = bit(Smem, k4), bit(Smem, k4) = #1 / #0 / cbit (pp. 5-511..5-513)
        302..=307 => {
            let k = c.f(Sym::KUns, 0);
            let w = c.rd_smem()?;
            let bit = (w >> k) & 1 == 1;
            let flag = if (row - 302).is_multiple_of(2) {
                Flag::Tc1
            } else {
                Flag::Tc2
            };
            let nw = match row {
                302 | 303 => w | (1 << k),
                304 | 305 => w & !(1 << k),
                _ => w ^ (1 << k),
            };
            c.set_flag(flag, bit);
            c.wr_smem(nw)?;
        }
        // bit(Smem, src) = #1 / #0, cbit(Smem, src) (pp. 5-385, 5-89, 5-130)
        308..=310 => {
            let src = c.freg(Sym::Fsss, 0);
            let w = c.rd_smem()?;
            let b = c.r16(src) & 0xF;
            let nw = match row {
                308 => w | (1 << b),
                309 => w & !(1 << b),
                _ => w ^ (1 << b),
            };
            c.wr_smem(nw)?;
        }
        // register bits through Baddr (pp. 5-384, 5-88, 5-506, 5-128, 5-504)
        349..=353 => reg_bits(c)?,
        // TCx = (Smem == K16) (p. 5-126)
        377 | 378 => {
            let k = c.f(Sym::KSig, 0) as u16;
            let w = c.rd_smem()?;
            c.set_flag(if row == 377 { Flag::Tc1 } else { Flag::Tc2 }, w == k);
        }
        // TCx = Smem & k16 (p. 5-47)
        379 | 380 => {
            let k = c.f(Sym::KUns, 0) as u16;
            let w = c.rd_smem()?;
            c.set_flag(if row == 379 { Flag::Tc1 } else { Flag::Tc2 }, w & k != 0);
        }
        // Smem = Smem op k16 (pp. 5-46, 5-56, 5-65)
        381..=383 => {
            let k = u64::from(c.f(Sym::KUns, 0));
            let w = u64::from(c.rd_smem()?);
            c.wr_smem(Op::of(row).apply(w, k) as u16)?;
        }
        _ => return Err(c.undef("logic: row not handled")),
    }
    Ok(())
}

/// The redundant sign bits of a 40-bit value (the shifts that align it on a signed 40-bit representation).
fn redundant_sign_bits(v: u64) -> i32 {
    let s = alu::sx(v, 40);
    let x = if s < 0 { !s } else { s } as u64 & alu::MASK40;
    // leading zeros of x within 40 bits, minus the sign bit itself
    (x.leading_zeros() as i32 - 24) - 1
}

/// `field_extract` (p. 5-167): the bits under the mask, packed toward the LSBs.
fn field_extract(src: u16, mask: u16) -> u16 {
    let mut out = 0u16;
    let mut j = 0;
    for i in 0..16 {
        if mask >> i & 1 == 1 {
            out |= ((src >> i) & 1) << j;
            j += 1;
        }
    }
    out
}

/// `field_expand` (p. 5-166): the LSBs of the source spread to the mask's set bits.
fn field_expand(src: u16, mask: u16) -> u16 {
    let mut out = 0u16;
    let mut j = 0;
    for i in 0..16 {
        if mask >> i & 1 == 1 {
            out |= ((src >> j) & 1) << i;
            j += 1;
        }
    }
    out
}

/// A register comparison (SPRU375G pp. 5-93..5-104): two accumulators on 32 bits (M40 = 0) or 40 bits (M40 = 1 or
/// C54CM = 1); any other pair on 16 bits, an accumulator giving its 16 LSBs; signed, or unsigned under `uns`.
fn compare(c: &mut Ctx<'_>) {
    let row = c.row();
    let (src, dst) = (c.freg(Sym::Fsss, 0), c.freg(Sym::Fddd, 0));
    let relop = c.f(Sym::Relop, 0);
    let uns = c.f(Sym::Uns, 0) == 1;
    let (a, b): (i128, i128) = match (src, dst) {
        (Reg::Ac(x), Reg::Ac(y)) => {
            let m = c.modes();
            let width = if m.m40 || m.c54cm { 40 } else { 32 };
            let (va, vb) = (c.ac(u32::from(x)), c.ac(u32::from(y)));
            if uns {
                let mask = (1u64 << width) - 1;
                (i128::from(va & mask), i128::from(vb & mask))
            } else {
                (i128::from(alu::sx(va, width)), i128::from(alu::sx(vb, width)))
            }
        }
        _ => {
            let (va, vb) = (c.r16(src), c.r16(dst));
            if uns {
                (i128::from(va), i128::from(vb))
            } else {
                (i128::from(va as i16), i128::from(vb as i16))
            }
        }
    };
    let r = match relop {
        0 => a == b,
        1 => a < b,
        2 => a >= b,
        _ => a != b,
    };
    let t = c.f(Sym::Tc, 0);
    if row == 23 {
        c.set_flag(tc(t), r);
    } else {
        // tt: bit 0 the destination TC, bit 1 the source TC (Table 6-2 p. 6-23)
        let d = tc(t & 1);
        let s = c.flag(tc(t >> 1));
        let v = match row {
            24 => s && r,
            25 => !s && r,
            26 => s || r,
            _ => !s || r,
        };
        c.set_flag(d, v);
    }
}

/// The rotates (SPRU375G pp. 5-376..5-379): BitIn and BitOut are CARRY (0) or TC2 (1) (`vv`: bit 0 BitOut, bit 1
/// BitIn, Table 6-2 p. 6-23); an accumulator rotates 32 bits with its guard bits cleared (M40 = 0) or 40 bits, an
/// A-unit register 16 bits.
fn rotate(c: &mut Ctx<'_>, left: bool) {
    let (src, dst) = (c.freg(Sym::Fsss, 0), c.freg(Sym::Fddd, 0));
    let vv = c.f(Sym::Vv, 0);
    let out_flag = if vv & 1 == 0 { Flag::Carry } else { Flag::Tc2 };
    let in_flag = if vv & 2 == 0 { Flag::Carry } else { Flag::Tc2 };
    let bin = u64::from(c.flag(in_flag));
    let (v, width) = match dst {
        Reg::Ac(_) => {
            let w: u32 = if c.flag(Flag::M40) { 40 } else { 32 };
            (lval(c, src) & ((1u64 << w) - 1), w)
        }
        _ => (u64::from(c.r16(src)), 16),
    };
    let mask = (1u64 << width) - 1;
    let (r, out) = if left {
        (((v << 1) | bin) & mask, (v >> (width - 1)) & 1 == 1)
    } else {
        ((v >> 1) | (bin << (width - 1)), v & 1 == 1)
    };
    c.set_dst(dst, r);
    c.set_flag(out_flag, out);
}

/// `bit(STx, k4) = #0/#1` (SPRU375G pp. 5-90, 5-386): read-only and reserved bits keep their value; INTM and DBGM
/// are set and cleared only this way; CBERR can only be cleared; CACLR's flush completes at once \[S\]; `Rev2`'s ASM
/// field is not reached when C54CM = 1 ("clear/set status register bit instructions do not affect this bit field",
/// SPRU371F §2.10.2.1, a sentence of its "If C54CM = 1" paragraph; with C54CM = 0 the instruction page's "affects
/// selected status bits" holds); a bit of ST0 8-0 is a bit of DP 15-7 (the commit keeps them one).
fn status_bit(c: &mut Ctx<'_>, reg: u8, k: u8, set: bool) {
    let model = c.model();
    let n = usize::from(reg);
    let mut allowed = status::writable(model, n);
    for f in [Flag::Intm, Flag::Dbgm] {
        if let Some((r, b)) = status::place(model, f)
            && r == n
        {
            allowed |= 1 << b;
        }
    }
    if model == crate::shared::PageModel::Rev2 && n == 1 && c.flag(Flag::C54cm) {
        allowed &= !status::ASM_MASK;
    }
    if let Some((r, b)) = status::place(model, Flag::Cberr)
        && r == n
        && b == k
        && set
    {
        return;
    }
    if let Some((r, b)) = status::place(model, Flag::Caclr)
        && r == n
        && b == k
    {
        return;
    }
    if allowed >> k & 1 == 0 {
        return;
    }
    c.set_mask(Reg::St(reg), 1 << k, u64::from(set) << k);
}

/// The register-bit instructions through `Baddr` (SPRU375G pp. 5-88, 5-128, 5-384, 5-504, 5-506): an accumulator
/// bit 0-39 (the address's 6 LSBs; outside 0-39 nothing changes and a test gives 0), an A-unit register bit 0-15
/// (4 LSBs).
fn reg_bits(c: &mut Ctx<'_>) -> R {
    let row = c.row();
    let src = c.freg(Sym::Fsss, 0);
    let addr = match c.smem()?.target {
        crate::model::addr::Target::Bit(b) => u32::from(b),
        _ => return Err(c.undef("a register-bit instruction without a bit address")),
    };
    let (width, pos) = match src {
        Reg::Ac(_) => (40u32, addr & 0x3F),
        _ => (16u32, addr & 0xF),
    };
    let v = c.reg(src);
    let bit = |p: u32| p < width && (v >> p) & 1 == 1;
    match row {
        // bit(src, Baddr) = #1 / #0, cbit(src, Baddr)
        349 | 350 | 352 => {
            if pos < width {
                let nv = match row {
                    349 => v | (1 << pos),
                    350 => v & !(1 << pos),
                    _ => v ^ (1 << pos),
                };
                match src {
                    Reg::Ac(n) => c.set_mask(Reg::Ac(n), 1 << pos, nv),
                    _ => c.set16(src, nv as u16),
                }
            }
        }
        // bit(src, pair(Baddr)): TC1 the bit, TC2 the next
        351 => {
            let (t1, t2) = if pos + 1 < width {
                (bit(pos), bit(pos + 1))
            } else if pos + 1 == width {
                (bit(pos), false)
            } else {
                (false, false)
            };
            c.set_flag(Flag::Tc1, t1);
            c.set_flag(Flag::Tc2, t2);
        }
        // TCx = bit(src, Baddr)
        _ => {
            let t = c.f(Sym::Tc, 0);
            c.set_flag(tc(t), bit(pos));
        }
    }
    Ok(())
}
