// SPDX-License-Identifier: MPL-2.0

//! The shifter rows: the signed and logical shifts (`SFTS`, `SFTSC`, `SFTL`, `SFTCC`), the rotates (`ROL`, `ROR`),
//! and the operations that shift one operand before the ALU: `ADD`/`SUB`/`AND`/`OR`/`XOR` with `ACx << #SHIFTW`,
//! `ACx << Tx`, `K16 << #f`, `K16 << #16`, and `MOV K16 << …, ACx` (SPRU374G pp. 5-19 to 5-23, 5-77 to 5-79,
//! 5-251 to 5-253, 5-383 to 5-386, 5-415 to 5-436, 5-467 to 5-473 and OR's, XOR's) \[C:doc\].
//!
//! A shift before an addition "is equivalent to the signed shift instruction" ([`dp::sfts`]): its overflow is
//! detected, reported in the destination's ACOVx and saturated by SATD before the ALU sees the operand (SPRU371F
//! §1.5.1). With C54CM = 1 the intermediate shift runs as if M40 were 1 and detects nothing. The bitwise operations
//! shift logically (`<<<`, [`dp::sftl`]) and leave CARRY.

use crate::bus::C55xBus;
use crate::exec::Exec;
use crate::predecode::Op;
use crate::regs::Reg;
use crate::status::Mode;
use crate::stop::Stop;
use crate::unit::Table;

use super::acc_set;
use super::alu::{Bit, au_sat, dst, set16, src};
use super::dp::{self, Carry, Dm, pat, sx16};

/// The D unit's shifter rows.
pub(super) fn register<B: C55xBus, const P: bool>(t: &mut Table<B, P>) {
    // op ACx << #SHIFTW, ACy
    t.on("0001000E ddss0000 xxhhhhhh", |x, o| logic_acc(x, o, Bit::And));
    t.on("0001000E ddss0001 xxhhhhhh", |x, o| logic_acc(x, o, Bit::Or));
    t.on("0001000E ddss0010 xxhhhhhh", |x, o| logic_acc(x, o, Bit::Xor));
    t.on("0001000E ddss0011 xxhhhhhh", |x, o| arith_acc(x, o, Count::Imm, false));
    t.on("0001000E ddss0100 xxhhhhhh", |x, o| arith_acc(x, o, Count::Imm, true));
    t.on("0001000E ddss0101 xxhhhhhh", |x, o| sfts_acc(x, o, Count::Imm, false));
    t.on("0001000E ddss0110 xxhhhhhh", |x, o| sfts_acc(x, o, Count::Imm, true));
    t.on("0001000E ddss0111 xxhhhhhh", |x, o| sftl_acc(x, o, Count::Imm));
    // op ACx << Tx, ACy
    t.on("0101101E ddsstt00", |x, o| arith_acc(x, o, Count::T, false));
    t.on("0101101E ddsstt01", |x, o| arith_acc(x, o, Count::T, true));
    t.on("0101101E ddxxxx1q", sftcc);
    t.on("0101110E ddsstt00", |x, o| sftl_acc(x, o, Count::T));
    t.on("0101110E ddsstt01", |x, o| sfts_acc(x, o, Count::T, false));
    t.on("0101110E ddsstt10", |x, o| sfts_acc(x, o, Count::T, true));
    // by one bit, any register
    t.on("0100010E 01x0DDDD", |x, o| sfts_one(x, o, -1));
    t.on("0100010E 01x1DDDD", |x, o| sfts_one(x, o, 1));
    t.on("0101000E DDDDx000", |x, o| sftl_one(x, o, 1));
    t.on("0101000E DDDDx001", |x, o| sftl_one(x, o, -1));
    // the rotates
    t.on("0001001E SSSSxx11 DDDD0xio", |x, o| rotate(x, o, true));
    t.on("0001001E SSSSxx11 DDDD1xio", |x, o| rotate(x, o, false));
    // a constant shifted
    t.on("01110000 KKKKKKKK KKKKKKKK ssddffff", |x, o| {
        arith_k(x, o, shift_f(o), false)
    });
    t.on("01110001 KKKKKKKK KKKKKKKK ssddffff", |x, o| {
        arith_k(x, o, shift_f(o), true)
    });
    t.on("01110010 kkkkkkkk kkkkkkkk ssddffff", |x, o| {
        logic_k(x, o, shift_f(o), Bit::And)
    });
    t.on("01110011 kkkkkkkk kkkkkkkk ssddffff", |x, o| {
        logic_k(x, o, shift_f(o), Bit::Or)
    });
    t.on("01110100 kkkkkkkk kkkkkkkk ssddffff", |x, o| {
        logic_k(x, o, shift_f(o), Bit::Xor)
    });
    t.on("01110101 KKKKKKKK KKKKKKKK xxddffff", |x, o| {
        mov_k(x, o, shift_f(o), false)
    });
    t.on("01111010 KKKKKKKK KKKKKKKK ssdd000x", |x, o| arith_k(x, o, 16, false));
    t.on("01111010 KKKKKKKK KKKKKKKK ssdd001x", |x, o| arith_k(x, o, 16, true));
    t.on("01111010 kkkkkkkk kkkkkkkk ssdd010x", |x, o| {
        logic_k(x, o, 16, Bit::And)
    });
    t.on("01111010 kkkkkkkk kkkkkkkk ssdd011x", |x, o| logic_k(x, o, 16, Bit::Or));
    t.on("01111010 kkkkkkkk kkkkkkkk ssdd100x", |x, o| {
        logic_k(x, o, 16, Bit::Xor)
    });
    t.on("01111010 KKKKKKKK KKKKKKKK xxdd101x", |x, o| mov_k(x, o, 16, true));
}

// ---- counts and fields ----------------------------------------------------------------------------------------------

/// Where a shift count comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Count {
    /// The six-bit `SHIFTW` field, −32 to +31.
    Imm,
    /// The temporary register the `t` field names ([`dp::tx_count`]).
    T,
}

/// The count of a row: `(count, saturated)`.
pub(super) fn count<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, o: &Op<B>, c: Count, c54cm: bool) -> (i32, bool) {
    match c {
        Count::Imm => (o.fs(b'h'), false),
        Count::T => dp::tx_count(x, x.r().t(o.f(b't') as u8), c54cm),
    }
}

/// The four-bit shift field `f`, 0 to 15 (SPRU374G p. 5-22).
fn shift_f<B: C55xBus>(o: &Op<B>) -> i32 {
    o.f(b'f') as i32
}

/// The `ss` source accumulator.
pub(super) fn acs<B: C55xBus>(o: &Op<B>) -> u8 {
    o.f(b's') as u8
}

/// The `dd` destination accumulator.
pub(super) fn acd<B: C55xBus>(o: &Op<B>) -> u8 {
    o.f(b'd') as u8
}

// ---- a shift before the ALU -----------------------------------------------------------------------------------------

/// `ACn = a ± (v << count)`: the signed shift of `v` through [`dp::stage`], then the addition or subtraction with
/// `rule`'s CARRY.
#[allow(clippy::too_many_arguments)] // the shift's operand and count, the ALU's operand, operation and CARRY rule
pub(super) fn shift_add<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    n: u8,
    a: u64,
    v: u64,
    count: i32,
    sub: bool,
    rule: Carry,
    m: Dm,
) {
    let sh = dp::sfts(v, count, m.m40_c54(), m.sxmd);
    let b = dp::stage(x, n, sh.v, m.m40, m.satd, !m.c54cm);
    if sub {
        dp::sub(x, n, a, b, false, m, rule);
    } else {
        dp::add(x, n, a, b, false, m, rule);
    }
}

/// `ADD/SUB ACx << #SHIFTW, ACy` and `ADD/SUB ACx << Tx, ACy` (pp. 5-20, 5-21, 5-468, 5-469): `ACy = ACy ± (ACx <<
/// count)`; a temporary register's count outside −32…+31 saturates and sets ACOVy.
fn arith_acc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, c: Count, sub: bool) -> Result<(), Stop> {
    let m = Dm::of(x);
    let (s, d) = (acs(o), acd(o));
    let (n, sat) = count(x, o, c, m.c54cm);
    let (a, v) = (x.r().ac(d), x.r().ac(s));
    if sat {
        dp::flag_overflow(x, d);
    }
    shift_add(x, d, a, v, n, sub, Carry::Update, m);
    Ok(())
}

/// `ADD/SUB K16 << #f, [ACx,] ACy` and `… << #16` (pp. 5-22, 5-23, 5-471, 5-472): `ACy = ACx ± (K16 << n)`, the
/// constant extended by SXMD.
fn arith_k<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, n: i32, sub: bool) -> Result<(), Stop> {
    let m = Dm::of(x);
    let a = x.r().ac(acs(o));
    let v = pat(i128::from(sx16(x, o.fs(b'K') as u16, m.sxmd)));
    shift_add(x, acd(o), a, v, n, sub, Carry::Update, m);
    Ok(())
}

/// `MOV K16 << #f, ACx` and `MOV K16 << #16, ACx` (pp. 5-252, 5-253): the constant extended by SXMD through the
/// signed shifter by M40; the `<< #16` form detects, reports and saturates its overflow (under C54CM = 1 too, its
/// page's wording), the `<< #f` form cannot overflow (a 16-bit value by at most 15).
fn mov_k<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, n: i32, detect: bool) -> Result<(), Stop> {
    let m = Dm::of(x);
    let v = pat(i128::from(sx16(x, o.fs(b'K') as u16, m.sxmd)));
    let sh = dp::sfts(v, n, m.m40, m.sxmd);
    let d = acd(o);
    if detect {
        dp::finish(x, d, sh.v, m.m40, m.satd);
    } else {
        acc_set(x, d, pat(sh.v));
    }
    Ok(())
}

// ---- the signed and logical shifts ----------------------------------------------------------------------------------

/// `SFTS/SFTSC ACx, #SHIFTW|Tx[, ACy]` (pp. 5-424 to 5-431): [`dp::sfts`] by M40 and SXMD, the overflow into ACOVy and
/// SATD; `SFTSC` puts the bit out in CARRY; with C54CM = 1 as if M40 = 1, nothing detected.
fn sfts_acc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, c: Count, carry: bool) -> Result<(), Stop> {
    let m = Dm::of(x);
    let (s, d) = (acs(o), acd(o));
    let (n, sat) = count(x, o, c, m.c54cm);
    let sh = dp::sfts(x.r().ac(s), n, m.m40_c54(), m.sxmd);
    if carry {
        x.set_mode(Mode::Carry, sh.out);
    }
    if sat {
        dp::flag_overflow(x, d);
    }
    if m.c54cm {
        acc_set(x, d, pat(sh.v));
    } else {
        dp::finish(x, d, sh.v, m.m40, m.satd);
    }
    Ok(())
}

/// `SFTL ACx, #SHIFTW|Tx[, ACy]` (pp. 5-418, 5-419): [`dp::sftl`] by M40, the bit out in CARRY; a temporary register's
/// count saturates silently.
fn sftl_acc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, c: Count) -> Result<(), Stop> {
    let m = Dm::of(x);
    let (n, _) = count(x, o, c, m.c54cm);
    let (v, out) = dp::sftl(x.r().ac(acs(o)), n, m.m40);
    x.set_mode(Mode::Carry, out);
    acc_set(x, acd(o), v);
    Ok(())
}

/// `SFTS dst, #-1` and `SFTS dst, #1` (pp. 5-433, 5-435): an accumulator through [`dp::sfts`]; a T or AR register in
/// the A unit, to the right with bit 15 extended, to the left with 0 in, overflow at bit 15, SATA.
fn sfts_one<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, n: i32) -> Result<(), Stop> {
    let m = Dm::of(x);
    match dst(o) {
        Reg::Ac(d) => {
            let sh = dp::sfts(x.r().ac(d), n, m.m40_c54(), m.sxmd);
            if m.c54cm {
                acc_set(x, d, pat(sh.v));
            } else {
                dp::finish(x, d, sh.v, m.m40, m.satd);
            }
        }
        r => {
            let v = i32::from(x.r().reg16(r) as i16);
            let out = if n < 0 { (v >> 1) as u16 } else { au_sat(v << 1, m.sata) };
            set16(x, r, out);
        }
    }
    Ok(())
}

/// `SFTL dst, #1` and `SFTL dst, #-1` (pp. 5-421, 5-422): an accumulator through [`dp::sftl`]; a T or AR register on 16
/// bits; the bit out in CARRY either way.
fn sftl_one<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, n: i32) -> Result<(), Stop> {
    let m = Dm::of(x);
    match dst(o) {
        Reg::Ac(d) => {
            let (v, out) = dp::sftl(x.r().ac(d), n, m.m40);
            x.set_mode(Mode::Carry, out);
            acc_set(x, d, v);
        }
        r => {
            let v = x.r().reg16(r);
            let (res, out) = if n > 0 {
                (v << 1, v >> 15 != 0)
            } else {
                (v >> 1, v & 1 != 0)
            };
            x.set_mode(Mode::Carry, out);
            set16(x, r, res);
        }
    }
    Ok(())
}

/// `SFTCC ACx, TCx` (p. 5-415): TCx = 1 when ACx is 0 or bits 31 and 30 differ; otherwise ACx shifts left by one bit
/// \[S: on all 40 bits; the page says "the 32-bit accumulator"\] and TCx = 0.
fn sftcc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let d = acd(o);
    let v = x.r().ac(d);
    let tcx = super::alu::tc(o.f(b'q'));
    if v == 0 || (v >> 31 & 1) != (v >> 30 & 1) {
        x.set_mode(tcx, true);
    } else {
        acc_set(x, d, v << 1);
        x.set_mode(tcx, false);
    }
    Ok(())
}

// ---- the rotates ----------------------------------------------------------------------------------------------------

/// The flag a rotate's one-bit selector names: 0 is CARRY, 1 is TC2 (SPRU374G Table 6-2, `vv`).
const fn bitsel(v: u32) -> Mode {
    if v & 1 == 0 { Mode::Carry } else { Mode::Tc2 }
}

/// `ROL BitOut, src, BitIn, dst` and `ROR BitIn, src, BitOut, dst` (pp. 5-383, 5-385): one bit; into an accumulator on
/// 40 bits (a T or AR source zero-extended), the bit in and out at bit 0 and at bit 31 (M40 = 0, the guard bits
/// cleared) or 39; into a T or AR register at bits 0 and 15.
fn rotate<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, left: bool) -> Result<(), Stop> {
    let m40 = x.mode(Mode::M40);
    let bin = u64::from(x.mode(bitsel(o.f(b'i'))));
    let s = src(o);
    let (v, top) = match dst(o) {
        Reg::Ac(_) => {
            let v = match s {
                Reg::Ac(n) => x.r().ac(n),
                r => u64::from(x.r().reg16(r)),
            };
            if m40 { (v, 39) } else { (v & dp::M32, 31) }
        }
        _ => (u64::from(x.r().reg16(s)), 15),
    };
    let (r, bout) = if left {
        let mask = (1u64 << (top + 1)) - 1;
        (((v << 1) | bin) & mask, v >> top & 1)
    } else {
        ((v >> 1) | bin << top, v & 1)
    };
    x.set_mode(bitsel(o.f(b'o')), bout != 0);
    match dst(o) {
        Reg::Ac(n) => acc_set(x, n, r),
        d => set16(x, d, r as u16),
    }
    Ok(())
}

// ---- the bitwise operations with a shift ----------------------------------------------------------------------------

/// `AND/OR/XOR ACx << #SHIFTW[, ACy]` (p. 5-77): `ACy = ACy op (ACx <<< #SHIFTW)`, the logical shift by M40 (as if
/// M40 = 1 under C54CM = 1, the guard bits then kept), CARRY untouched.
fn logic_acc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, f: Bit) -> Result<(), Stop> {
    let m = Dm::of(x);
    let (v, _) = dp::sftl(x.r().ac(acs(o)), o.fs(b'h'), m.m40_c54());
    let d = acd(o);
    let r = f.apply(x.r().ac(d), v);
    acc_set(x, d, r);
    Ok(())
}

/// `AND/OR/XOR k16 << #f, [ACx,] ACy` and `… << #16` (pp. 5-78, 5-79): `ACy = ACx op (k16 <<< n)`, zero-extended.
fn logic_k<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, n: i32, f: Bit) -> Result<(), Stop> {
    let v = (o.f(b'k') as u64) << n;
    let r = f.apply(x.r().ac(acs(o)), v);
    acc_set(x, acd(o), r);
    Ok(())
}
