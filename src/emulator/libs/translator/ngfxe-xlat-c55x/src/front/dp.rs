// SPDX-License-Identifier: MPL-2.0

//! The D unit's datapath, translated (`ngfxe-cpu-c55x::unit::d::dp`, rule for rule): overflow and saturation by M40
//! and SATD, the carry, the signed shifter, rounding, the multiplier. The interpreter computes exact results in
//! `i128`; here they are `i64` where they fit -- a 40-bit value shifted left by at most 23 bits, a 17 × 17-bit product
//! shifted by one, their sums -- and a shift that could leave 63 bits is refused at translation (or guarded).

use ngfxe_cpu_c55x::status::Mode;

use super::rows::{M40, acc_set};
use super::{Translated, Tx, no};
use ngfxe_xlat::ir::Val;

/// `two_results`: refuses one accumulator (`a` and `b` the same) for two results of one instruction, where the
/// interpreter stops.
pub(super) fn two_results(a: u8, b: u8) -> Translated<()> {
    if a & 3 == b & 3 {
        return Err(no("one accumulator for two results"));
    }
    Ok(())
}

pub(super) use ngfxe_cpu_c55x::xlat::{Carry, Dm};

/// The low 32 bits (the core's [`ngfxe_cpu_c55x::xlat::M32`]).
pub(super) const M32: i64 = ngfxe_cpu_c55x::xlat::M32 as i64;

/// The modes a D-unit instruction reads (`Dm::of`), known at translation.
pub(super) fn dm_of(t: &mut Tx) -> Translated<Dm> {
    Ok(Dm {
        m40: t.mode(Mode::M40)?,
        sxmd: t.mode(Mode::Sxmd)?,
        satd: t.mode(Mode::Satd)?,
        sata: t.mode(Mode::Sata)?,
        frct: t.mode(Mode::Frct)?,
        rdm: t.mode(Mode::Rdm)?,
        smul: t.mode(Mode::Smul)?,
        c54cm: t.mode(Mode::C54cm)?,
        c16: t.mode(Mode::C16)?,
        sst: t.mode(Mode::Sst)?,
    })
}

/// A 40-bit pattern's signed value.
pub(super) fn val(t: &mut Tx, p: Val) -> Val {
    t.b.sext(p, 40)
}

/// A signed value's 40-bit pattern.
pub(super) fn pat(t: &mut Tx, v: Val) -> Val {
    t.b.and(v, Val::C(M40))
}

/// A word extended by SXMD as a signed value (`sx16`).
pub(super) fn sx16(t: &mut Tx, v: Val, sxmd: bool) -> Val {
    if sxmd { t.b.sext(v, 16) } else { t.b.zext(v, 16) }
}

/// A word as a 40-bit pattern extended by SXMD (`mem::w40`, `extend16`).
pub(super) fn w40(t: &mut Tx, w: Val, sxmd: bool) -> Val {
    let s = sx16(t, w, sxmd);
    t.b.and(s, Val::C(M40))
}

/// A long word extended by SXMD (`sx32`).
pub(super) fn sx32(t: &mut Tx, v: Val, sxmd: bool) -> Val {
    if sxmd { t.b.sext(v, 32) } else { t.b.zext(v, 32) }
}

/// Whether `v` fits the accumulator's range (0/1).
pub(super) fn fits(t: &mut Tx, v: Val, m40: bool) -> Val {
    // `v` fits n signed bits exactly where its sign extension from them is itself (two operations, no wide constant)
    let s = t.b.sext(v, if m40 { 40 } else { 32 });
    t.b.eq(s, v)
}

/// Whether `v` overflows the accumulator's range (0/1): `fits`' negation.
fn overflows(t: &mut Tx, v: Val, m40: bool) -> Val {
    let s = t.b.sext(v, if m40 { 40 } else { 32 });
    t.b.ne(s, v)
}

/// The saturation value toward `neg` (0/1).
fn sat_bound(t: &mut Tx, neg: Val, m40: bool) -> Val {
    let (pos, negv) = if m40 {
        (0x7F_FFFF_FFFFi64, 0x80_0000_0000i64)
    } else {
        (0x00_7FFF_FFFFi64, 0xFF_8000_0000i64)
    };
    t.b.select(neg, Val::C(negv), Val::C(pos))
}

/// SATD's rule (`satd`): where `ovf` (0/1), the saturation value toward the sign of the exact value `v`, else the
/// pattern `p`.
fn saturate(t: &mut Tx, p: Val, v: Val, ovf: Val, m40: bool, satd: bool) -> Val {
    if satd {
        let neg = t.b.lts(v, Val::C(0));
        let s = sat_bound(t, neg, m40);
        t.b.select(ovf, s, p)
    } else {
        p
    }
}

/// Sets ACOVn when `c` (0/1).
pub(super) fn flag_overflow(t: &mut Tx, n: u8, c: Val) -> Translated<()> {
    t.set_flag_if(Mode::acov(n), c)
}

/// `checked`: the pattern accumulator `n` would take for the exact value `v` (ACOVn set on an overflow), and the
/// overflow (0/1).
pub(super) fn checked(t: &mut Tx, n: u8, v: Val, m40: bool, satd: bool) -> Translated<(Val, Val)> {
    let ovf = overflows(t, v, m40);
    flag_overflow(t, n, ovf)?;
    let p = pat(t, v);
    Ok((saturate(t, p, v, ovf, m40, satd), ovf))
}

/// `finish`: accumulator `n` takes the exact value `v` by M40 and SATD.
pub(super) fn finish(t: &mut Tx, n: u8, v: Val, m40: bool, satd: bool) -> Translated<()> {
    let (p, _) = checked(t, n, v, m40, satd)?;
    acc_set(t, n, p);
    Ok(())
}

/// `stage`: an intermediate result through the same rule (`detect` false: wraps silently).
pub(super) fn stage(t: &mut Tx, n: u8, v: Val, m40: bool, satd: bool, detect: bool) -> Translated<Val> {
    if detect {
        Ok(checked(t, n, v, m40, satd)?.0)
    } else {
        Ok(pat(t, v))
    }
}

/// The carry out of bit 31 (M40 = 0) or 39 of `a + b + cin` (patterns).
pub(super) fn carry_add(t: &mut Tx, a: Val, b: Val, cin: Val, m40: bool) -> Val {
    let w = if m40 { M40 } else { M32 };
    let x = t.b.and(a, Val::C(w));
    let y = t.b.and(b, Val::C(w));
    let s = t.b.add(x, y);
    let s = t.b.add(s, cin);
    t.b.bin(ngfxe_xlat::ir::Bin::GtU, s, Val::C(w))
}

/// The CARRY a subtraction `a - b - borrow` reports.
pub(super) fn carry_sub(t: &mut Tx, a: Val, b: Val, borrow: Val, m40: bool) -> Val {
    let nb = t.b.xor(b, Val::C(-1));
    let nb = t.b.and(nb, Val::C(M40));
    let nbr = t.b.not1(borrow);
    carry_add(t, a, nb, nbr, m40)
}

pub(super) fn put_carry(t: &mut Tx, c: Val, rule: Carry) -> Translated<()> {
    match rule {
        Carry::Update => t.set_flag(Mode::Carry, c),
        Carry::SetOnly => t.set_flag_if(Mode::Carry, c),
        Carry::ClearOnly => {
            // cleared when !c: CARRY = CARRY & c
            let cur = t.flag(Mode::Carry);
            let v = t.b.and(cur, c);
            t.set_flag(Mode::Carry, v)
        }
    }
}

/// `add`: `ACn = a + b + cin` in the D-unit ALU (patterns).
pub(super) fn add(t: &mut Tx, n: u8, a: Val, b: Val, cin: Val, m: Dm, rule: Carry) -> Translated<()> {
    let c = carry_add(t, a, b, cin, m.m40);
    put_carry(t, c, rule)?;
    let (va, vb) = (val(t, a), val(t, b));
    let s = t.b.add(va, vb);
    let s = t.b.add(s, cin);
    finish(t, n, s, m.m40, m.satd)
}

/// `sub`: `ACn = a - b - borrow`.
pub(super) fn sub(t: &mut Tx, n: u8, a: Val, b: Val, borrow: Val, m: Dm, rule: Carry) -> Translated<()> {
    let c = carry_sub(t, a, b, borrow, m.m40);
    put_carry(t, c, rule)?;
    let (va, vb) = (val(t, a), val(t, b));
    let s = t.b.sub(va, vb);
    let s = t.b.sub(s, borrow);
    finish(t, n, s, m.m40, m.satd)
}

/// The signed shifter's input (`sfts`'): the 40-bit pattern `v` by M40, else its bits 31–0 with the guard bits bit
/// 31's by SXMD, or zero; and its width (40 or 32).
fn shifter_input(t: &mut Tx, v: Val, m40: bool, sxmd: bool) -> (Val, i64) {
    let input = if m40 {
        t.b.and(v, Val::C(M40))
    } else if sxmd {
        let low = t.b.and(v, Val::C(M32));
        let s = t.b.sext(low, 32);
        t.b.and(s, Val::C(M40))
    } else {
        t.b.and(v, Val::C(M32))
    };
    (input, if m40 { 40 } else { 32 })
}

/// The signed shift of the 40-bit pattern `v` by the constant `n` (`sfts`): the exact value (it must fit 63 bits:
/// a left shift by at most 23) and the last bit out (0/1).
pub(super) fn sfts(t: &mut Tx, v: Val, n: i32, m40: bool, sxmd: bool) -> Translated<(Val, Val)> {
    let (input, width) = shifter_input(t, v, m40, sxmd);
    if n == 0 {
        return Ok((val(t, input), Val::C(0)));
    }
    if n > 0 {
        if n > 23 {
            return Err(no("a signed shift left by more than 23"));
        }
        let vv = val(t, input);
        let r = t.b.shl(vv, i64::from(n));
        let out = if i64::from(n) <= width {
            let s = t.b.shru(input, width - i64::from(n));
            t.b.and(s, Val::C(1))
        } else {
            Val::C(0)
        };
        return Ok((r, out));
    }
    let k = i64::from(n.unsigned_abs().min(40));
    let r = if sxmd {
        let vv = val(t, input);
        t.b.shrs(vv, k)
    } else {
        t.b.shru(input, k)
    };
    let o = t.b.shru(input, k - 1);
    let out = t.b.and(o, Val::C(1));
    Ok((r, out))
}

/// The signed left shift of the 40-bit pattern `v` by a constant `n` of 24…31 (`SFTS`/`SFTSC ACx, #SHIFTW`), whose
/// exact value (up to 70 bits) `i64` cannot hold: returns the input's signed value `x`, the low 64 bits of `x << n` and
/// the last bit out (0/1), for [`finish_wide`].
pub(super) fn sfts_wide(t: &mut Tx, v: Val, n: i32, m40: bool, sxmd: bool) -> (Val, Val, Val) {
    debug_assert!((24..=31).contains(&n));
    let (input, width) = shifter_input(t, v, m40, sxmd);
    let x = val(t, input);
    let low = t.b.shl(x, i64::from(n));
    let s = t.b.shru(input, width - i64::from(n));
    let out = t.b.and(s, Val::C(1));
    (x, low, out)
}

/// `finish` of the exact value `x · 2^n` ([`sfts_wide`]: `x` a 40-bit signed value, `low` the exact value's low 64
/// bits, `n` 24…31): it fits the accumulator's range (2^39 by M40, else 2^31) exactly when `x >> (39|31 − n)` is 0 or
/// −1; its sign is `x`'s; its pattern `low`'s 40 bits.
pub(super) fn finish_wide(t: &mut Tx, acd: u8, x: Val, low: Val, n: i32, m40: bool, satd: bool) -> Translated<()> {
    let top: i64 = if m40 { 39 } else { 31 };
    let h = t.b.shrs(x, top - i64::from(n));
    let z = t.b.eqz(h);
    let m = t.b.eq(h, Val::C(-1));
    let f = t.b.or(z, m);
    let ovf = t.b.not1(f);
    flag_overflow(t, acd, ovf)?;
    let p = pat(t, low);
    let p = saturate(t, p, x, ovf, m40, satd);
    acc_set(t, acd, p);
    Ok(())
}

/// `x << n` for a dynamic left count `n` of at most 31 (`x` a 40-bit value): exact where it fits (`x` within ±2^32 or
/// `n` at most 23), else a stand-in out of every accumulator's and store's range (magnitude at least 2^56) with the
/// exact value's sign and low 40 bits, all that an overflow test, a saturation, a rounding or a store reads of it.
pub(super) fn shl_wide(t: &mut Tx, x: Val, n: Val) -> Val {
    let l = t.b.bin(ngfxe_xlat::ir::Bin::Shl, x, n);
    let hi = t.b.shrs(x, 32);
    let z = t.b.eqz(hi);
    let m1 = t.b.eq(hi, Val::C(-1));
    let small = t.b.or(z, m1);
    let short = t.b.les(n, Val::C(23));
    let exact = t.b.or(small, short);
    let low = t.b.and(l, Val::C(M40));
    let neg = t.b.lts(x, Val::C(0));
    let far =
        t.b.select(neg, Val::C(-0x4000_0000_0000_0000), Val::C(0x2000_0000_0000_0000));
    let stand_in = t.b.or(low, far);
    t.b.select(exact, l, stand_in)
}

/// The signed shift by a dynamic count `n` (a T register's, −32…31 after `tx_count`): left counts above 23 taken by
/// [`shl_wide`]; both directions computed and selected.
pub(super) fn sfts_dyn(t: &mut Tx, v: Val, n: Val, m40: bool, sxmd: bool) -> Translated<(Val, Val)> {
    if let Val::C(c) = n {
        return sfts(t, v, c as i32, m40, sxmd);
    }
    let (input, width) = shifter_input(t, v, m40, sxmd);
    let vv = val(t, input);
    // left (n >= 0): vv << n; out = (input >> (width - n)) & 1 for n > 0, 0 for n == 0
    let left = shl_wide(t, vv, n);
    let sh = t.b.sub(Val::C(width), n);
    let lo = t.b.bin(ngfxe_xlat::ir::Bin::ShrU, input, sh);
    let lo = t.b.and(lo, Val::C(1));
    let nz = t.b.ne(n, Val::C(0));
    let out_l = t.b.and(lo, nz);
    // right (n < 0): k = min(-n, 40)
    let neg = t.b.sub(Val::C(0), n);
    let big = t.b.gts(neg, Val::C(40));
    let k = t.b.select(big, Val::C(40), neg);
    let right = if sxmd {
        t.b.bin(ngfxe_xlat::ir::Bin::ShrS, vv, k)
    } else {
        t.b.bin(ngfxe_xlat::ir::Bin::ShrU, input, k)
    };
    let k1 = t.b.sub(k, Val::C(1));
    let k1 = t.b.select(big, Val::C(39), k1);
    let ro = t.b.bin(ngfxe_xlat::ir::Bin::ShrU, input, k1);
    let out_r = t.b.and(ro, Val::C(1));
    let isneg = t.b.lts(n, Val::C(0));
    Ok((t.b.select(isneg, right, left), t.b.select(isneg, out_r, out_l)))
}

/// `sftl`: the logical shift of the 40-bit pattern `v` (its 40 bits by M40, else 32) by the constant `n`, and its last
/// bit out (0/1; 0 for `n` = 0), made only where `out` asks (else 0).
pub(super) fn sftl(t: &mut Tx, v: Val, n: i32, m40: bool, out: bool) -> (Val, Val) {
    let (w, mask): (i64, i64) = if m40 { (40, M40) } else { (32, M32) };
    let v = t.b.and(v, Val::C(mask));
    if n == 0 {
        return (v, Val::C(0));
    }
    let k = i64::from(n.unsigned_abs()).min(w);
    let (r, from) = if n > 0 {
        let s = t.b.shl(v, k);
        (t.b.and(s, Val::C(mask)), w - k)
    } else {
        (t.b.shru(v, k), k - 1)
    };
    if !out {
        return (r, Val::C(0));
    }
    let b = t.b.shru(v, from);
    (r, t.b.and(b, Val::C(1)))
}

/// A shift count in a temporary register (`tx_count`): −32…31, saturated outside (the flag), the C54x mode's six bits.
pub(super) fn tx_count(t: &mut Tx, tv: Val, c54cm: bool) -> Translated<(Val, Val)> {
    if c54cm {
        return Err(no("C54CM's shift counts"));
    }
    let s = t.b.sext(tv, 16);
    let over = t.b.gts(s, Val::C(31));
    let under = t.b.lts(s, Val::C(-32));
    let c = t.b.select(over, Val::C(31), s);
    let c = t.b.select(under, Val::C(-32), c);
    let sat = t.b.or(over, under);
    Ok((c, sat))
}

/// The rounding addition where only bits 16 and up are kept (an accumulator's `rnd`, a high word's store; every bound
/// the result is checked against is a multiple of 2^16): bits 16 and up equal `round_add`'s. Under RDM,
/// `v + 0x7FFF + bit16(v)` (unbiased rounding in four operations, where `round_add` takes nine).
pub(super) fn round_hi(t: &mut Tx, v: Val, rdm: bool) -> Val {
    if !rdm {
        return round_add(t, v, rdm);
    }
    let h = t.b.shru(v, 16);
    let odd = t.b.and(h, Val::C(1));
    let w = t.b.add(v, Val::C(0x7FFF));
    t.b.add(w, odd)
}

/// The addition of rounding (`round_add`).
pub(super) fn round_add(t: &mut Tx, v: Val, rdm: bool) -> Val {
    if !rdm {
        return t.b.add(v, Val::C(0x8000));
    }
    let low = t.b.and(v, Val::C(0xFFFF));
    let tie = t.b.eq(low, Val::C(0x8000));
    let odd = t.b.and(v, Val::C(0x1_0000));
    let odd = t.b.ne(odd, Val::C(0));
    let above = t.b.gts(low, Val::C(0x8000));
    let addit = t.b.select(tie, odd, above);
    let inc = t.b.shl(addit, 15);
    t.b.add(v, inc)
}

/// `finish_r`: the rounding's addition (when `rnd` is `Some(rdm)`), the overflow and SATD, bits 15–0 cleared.
pub(super) fn finish_r(
    t: &mut Tx,
    n: u8,
    v: Val,
    m40: bool,
    satd: bool,
    rnd: Option<bool>,
    clear: bool,
) -> Translated<()> {
    let v = match rnd {
        Some(rdm) if clear => round_hi(t, v, rdm),
        Some(rdm) => round_add(t, v, rdm),
        None => v,
    };
    let (p, _) = checked(t, n, v, m40, satd)?;
    let p = if rnd.is_some() && clear {
        t.b.and(p, Val::C(!0xFFFF & M40))
    } else {
        p
    };
    acc_set(t, n, p);
    Ok(())
}

/// Bits 32–16 of an accumulator as a signed 17-bit multiplier input.
pub(super) fn hi17(t: &mut Tx, acc: Val) -> Val {
    let s = t.b.shru(acc, 16);
    t.b.sext(s, 17)
}

/// A 16-bit multiplier input extended to 17 bits.
pub(super) fn in17(t: &mut Tx, v: Val, uns: bool) -> Val {
    if uns { t.b.zext(v, 16) } else { t.b.sext(v, 16) }
}

/// The multiplier (`mpy`): the exact product, `<< 1` with FRCT; SMUL's `18000h × 18000h` saturation.
pub(super) fn mpy(t: &mut Tx, a: Val, b: Val, m: Dm) -> Val {
    let p = t.b.mul(a, b);
    let p = if m.frct { t.b.shl(p, 1) } else { p };
    if m.smul && m.frct && m.satd {
        let ea = t.b.eq(a, Val::C(-0x8000));
        let eb = t.b.eq(b, Val::C(-0x8000));
        let both = t.b.and(ea, eb);
        t.b.select(both, Val::C(0x7FFF_FFFF), p)
    } else {
        p
    }
}

/// `acc_move`: the 40-bit `v` into accumulator `n` through the D-unit ALU (overflow by `m40`, SATD).
pub(super) fn acc_move(t: &mut Tx, n: u8, v: Val, m40: bool) -> Translated<()> {
    let satd = t.mode(Mode::Satd)?;
    let p = t.b.and(v, Val::C(M40));
    let vv = val(t, p);
    finish(t, n, vv, m40, satd)
}

/// The A unit's 16-bit saturation (`au_sat`): `v` an exact signed value.
pub(super) fn au_sat(t: &mut Tx, v: Val, sata: bool) -> Val {
    if !sata {
        return t.b.zext(v, 16);
    }
    let over = t.b.gts(v, Val::C(0x7FFF));
    let under = t.b.lts(v, Val::C(-0x8000));
    let w = t.b.zext(v, 16);
    let w = t.b.select(over, Val::C(0x7FFF), w);
    t.b.select(under, Val::C(0x8000), w)
}
