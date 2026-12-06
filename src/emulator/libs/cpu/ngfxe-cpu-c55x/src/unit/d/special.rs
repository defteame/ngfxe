// SPDX-License-Identifier: MPL-2.0

//! The D unit's special rows: `ROUND`, `SAT`, the normalisation pair `EXP` and `MANT::NEXP`, `BCNT`, the bit fields
//! `BFXTR`/`BFXPA`, and the GSM extremum searches `MAXDIFF`, `DMAXDIFF`, `MINDIFF`, `DMINDIFF` (SPRU374G pp. 5-105 to
//! 5-107, 5-151, 5-193, 5-222 to 5-236, 5-387, 5-413) \[C:doc\].

use crate::bus::C55xBus;
use crate::exec::Exec;
use crate::predecode::Op;
use crate::regs::{AC_MASK, Reg};
use crate::stop::Stop;
use crate::unit::Table;

use super::acc_set;
use super::alu::{set16, tc};
use super::dp::{self, Carry, Dm, pat, val};
use super::shift::{acd, acs};

/// The D unit's special rows.
pub(super) fn register<B: C55xBus, const P: bool>(t: &mut Table<B, P>) {
    t.on("0101010E ddss101r", round);
    t.on("0101010E ddss110r", sat);
    t.on("0001000E xxss1000 xxTTxxxx", exp);
    t.on("0001000E ddss1001 xxTTxxxx", mant_nexp);
    t.on("0001000E xxss1010 aaTTxxxq", bcnt);
    t.on("01110110 kkkkkkkk kkkkkkkk DDDD00ss", |x, o| bitfield(x, o, false));
    t.on("01110110 kkkkkkkk kkkkkkkk DDDD01ss", |x, o| bitfield(x, o, true));
    t.on("0001000E ddss1100 aabbxxxx", |x, o| diff_dual(x, o, true)); // not-a-model-name: an opcode bit pattern
    t.on("0001000E ddss1101 aabbxxxj", |x, o| diff_long(x, o, true)); // not-a-model-name: an opcode bit pattern
    t.on("0001000E ddss1110 aabbxxxx", |x, o| diff_dual(x, o, false)); // not-a-model-name: an opcode bit pattern
    t.on("0001000E ddss1111 aabbxxxj", |x, o| diff_long(x, o, false));
}

// ---- ROUND and SAT --------------------------------------------------------------------------------------------------

/// `ROUND [ACx,] ACy` (p. 5-387): `ACy = rnd(ACx)` by RDM, the overflow by M40 into ACOVy, SATD; bits 15–0 cleared
/// unless C54CM = 1; CARRY untouched. With the opcode's `%` bit clear (Table 6-2, p. 6-15: "0 Rounding is disabled,
/// 1 Rounding is enabled") \[C:doc\] it neither rounds nor clears ("if a rounding has been performed, the 16 lowest
/// bits of the result are cleared") but checks the overflow; the assembler writes `%` = 1.
fn round<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let m = Dm::of(x);
    let v = val(x.r().ac(acs(o)));
    let rnd = o.f(b'r') == 1;
    dp::finish_r(x, acd(o), v, m.m40, m.satd, rnd.then_some(m.rdm), !m.c54cm);
    Ok(())
}

/// `SAT[R] [ACx,] ACy` (p. 5-413): rounded by RDM with `R`, then saturated to 32 bits whatever M40 and SATD
/// (`00 7FFF FFFFh`/`FF 8000 0000h`, ACOVy set), and with `R` bits 15–0 cleared unless C54CM = 1 (its example 2:
/// `00 7FFF 8000h` becomes `00 7FFF 0000h`).
fn sat<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let m = Dm::of(x);
    let rnd = o.f(b'r') == 1;
    let v = val(x.r().ac(acs(o)));
    let v = if rnd { dp::round_add(x, v, m.rdm) } else { v };
    let d = acd(o);
    let (p, _) = dp::checked(x, d, v, false, true);
    acc_set(x, d, if rnd && !m.c54cm { p & dp::CLEAR } else { p });
    Ok(())
}

// ---- EXP and MANT::NEXP ---------------------------------------------------------------------------------------------

/// The number of shifts to the left that align the 40-bit value `v` on a signed 40-bit representation: its sign bits
/// after bit 39 (p. 5-151). 39 for 0 and for −1.
fn leading(v: u64) -> u32 {
    let v = v & AC_MASK;
    let t = if v >> 39 & 1 == 1 { !v & AC_MASK } else { v };
    // t's bit 39 is 0: the zeros below it
    (t << 24).leading_zeros().min(40) - 1
}

/// `EXP ACx, Tx` (p. 5-151): `Tx = leading(ACx) - 8`, −8…31; 0 for ACx = 0.
fn exp<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let v = x.r().ac(acs(o));
    let e = if v == 0 { 0 } else { leading(v) as i16 - 8 };
    x.set_t(o.f(b'T') as u8, e as u16);
    Ok(())
}

/// `MANT ACx, ACy :: NEXP ACx, Tx` (p. 5-193): `Tx = 8 - leading(ACx)` (`8000h` for ACx = 0), and ACy the content
/// aligned on a signed 32-bit representation: shifted by `leading - 8`, to the left with 0 in, to the right with bit
/// 39 extended.
fn mant_nexp<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let v = x.r().ac(acs(o));
    let (mant, e) = if v == 0 {
        (0, 0x8000)
    } else {
        let l = leading(v) as i32;
        let s = val(v);
        let mant = if l >= 8 { s << (l - 8) } else { s >> (8 - l) };
        (pat(mant), (8 - l) as i16 as u16)
    };
    acc_set(x, acd(o), mant);
    x.set_t(o.f(b'T') as u8, e);
    Ok(())
}

// ---- BCNT, BFXTR, BFXPA ---------------------------------------------------------------------------------------------

/// `BCNT ACx, ACy, TCx, Tx` (p. 5-105): `Tx` = the ones of `ACx & ACy`, TCx set when their number is odd.
fn bcnt<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let r = x.r();
    let n = (r.ac(acs(o)) & r.ac(o.f(b'a') as u8) & AC_MASK).count_ones();
    x.set_t(o.f(b'T') as u8, n as u16);
    x.set_mode(tc(o.f(b'q')), n & 1 == 1);
    Ok(())
}

/// `BFXTR k16, ACx, dst` (p. 5-107): the bits of `ACx(15–0)` the mask selects, packed toward bit 0; `BFXPA k16, ACx,
/// dst` (p. 5-106): `ACx(15–0)`'s low bits placed at the mask's ones, from bit 0 up. An accumulator destination takes
/// the word zero-extended \[S\].
fn bitfield<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, expand: bool) -> Result<(), Stop> {
    let mask = o.f(b'k') as u16;
    let src = x.r().ac(acs(o)) as u16;
    let mut out = 0u16;
    let mut j = 0;
    for i in 0..16 {
        if mask >> i & 1 == 0 {
            continue;
        }
        if expand {
            out |= (src >> j & 1) << i;
        } else {
            out |= (src >> i & 1) << j;
        }
        j += 1;
    }
    match Reg::of(o.f(b'D')) {
        Reg::Ac(n) => acc_set(x, n, u64::from(out)),
        r => set16(x, r, out),
    }
    Ok(())
}

// ---- the extremum searches ------------------------------------------------------------------------------------------

/// Shifts a decision bit into `TRNn` from bit 15 (the others move right).
fn decide<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, n: usize, bit: bool) {
    x.wrote(crate::exec::field::trn(n as u8));
    let t = x.live().trn(n as u8);
    x.put_trn(n as u8, (t >> 1) | if bit { 0x8000 } else { 0 });
}

/// `MAXDIFF`/`MINDIFF ACx, ACy, ACz, ACw` (pp. 5-223, 5-232): in dual 16-bit mode `ACw = ACy - ACx` part by part (the
/// dual subtraction's overflow, saturation and CARRY); per part the extremum of ACx and ACy (bits 31–16 and 15–0
/// compared signed) into ACz, the decision (0 for ACx) shifted into TRN0 (high) and TRN1 (low). The operand order is
/// the decoder's (`s`, `a`, `d`, `b`) \[S\].
fn diff_dual<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, max: bool) -> Result<(), Stop> {
    dp::two_results(acd(o), o.f(b'b') as u8)?;
    let m = Dm::of(x);
    let r = x.r();
    let (ax, ay) = (r.ac(acs(o)), r.ac(o.f(b'a') as u8));
    let (z, w) = (acd(o), o.f(b'b') as u8);
    let hi = |v: u64| ((v << 24) as i64) >> 40;
    let lo = |v: u64| i64::from(v as u16 as i16);
    super::mem::dual_sub(x, w, (hi(ay), hi(ax)), (lo(ay), lo(ax)), m);
    let pick = |a: i64, b: i64| if max { a > b } else { a < b };
    let take_hi = pick(i64::from((ax >> 16) as u16 as i16), i64::from((ay >> 16) as u16 as i16));
    let take_lo = pick(lo(ax), lo(ay));
    decide(x, 0, !take_hi);
    decide(x, 1, !take_lo);
    let zh = if take_hi { ax } else { ay } & 0xFF_FFFF_0000;
    let zl = if take_lo { ax } else { ay } & 0xFFFF;
    acc_set(x, z, zh | zl);
    Ok(())
}

/// `DMAXDIFF`/`DMINDIFF ACx, ACy, ACz, ACw, TRNx` (pp. 5-226, 5-234): `ACw = ACy - ACx` (the subtraction's CARRY,
/// overflow by M40, SATD); the extremum of ACx and ACy (on 32 bits with M40 = 0, on 40 with M40 = 1 or C54CM = 1) into
/// ACz, the decision (0 for ACx) shifted into TRNx.
fn diff_long<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, max: bool) -> Result<(), Stop> {
    dp::two_results(acd(o), o.f(b'b') as u8)?;
    let m = Dm::of(x);
    let r = x.r();
    let (ax, ay) = (r.ac(acs(o)), r.ac(o.f(b'a') as u8));
    let (z, w) = (acd(o), o.f(b'b') as u8);
    dp::sub(x, w, ay, ax, false, m, Carry::Update);
    let (a, b) = if m.m40_c54() {
        (val(ax), val(ay))
    } else {
        (i128::from(ax as u32 as i32), i128::from(ay as u32 as i32))
    };
    let take = if max { a > b } else { a < b };
    decide(x, o.f(b'j') as usize, !take);
    acc_set(x, z, if take { ax } else { ay });
    Ok(())
}
