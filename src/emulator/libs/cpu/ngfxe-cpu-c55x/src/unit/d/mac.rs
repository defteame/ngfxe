// SPDX-License-Identifier: MPL-2.0

//! The MAC rows: `MPY`, `MAC`, `MAS`, `SQR`, `SQA`, `SQS`, `ADDV`, their constant, memory, dual-memory and
//! coefficient forms, the dual MACs (`MAC::MAC` and the rest of `0x82`–`0x85`), the MAC forms with a parallel load or
//! store (`MACM::MOV`, `MASM::MOV`, `MPYM::MOV`), and the GSM rows whose one half is a MAC: `FIRSADD`, `FIRSSUB`,
//! `LMS`, `SQDST`, `ABDST` (SPRU374G pp. 5-7, 5-52, 5-58 to 5-66, 5-152 to 5-155, 5-159, 5-162 to 5-218, 5-323 to
//! 5-341, 5-437 to 5-447) \[C:doc\].
//!
//! The multiplier is [`dp::mpy`]: 17 × 17 bits, FRCT, SMUL. Its inputs:
//!
//! - an accumulator's bits 32–16 ([`dp::hi17`]);
//! - a T register, `K8`, `K16`, `Smem` and `Cmem`, sign-extended to 17 bits whatever SXMD (SPRU371F §2.10.2.11);
//! - `Xmem`, `Ymem` and the dual MACs' `Cmem`, zero-extended with `uns()`, otherwise "sign extended to 17 bits
//!   according to SXMD" (each such page, and its "Affected by SXMD"). SPRU371F says the MAC's operands are
//!   sign-extended "regardless of the value of SXMD". The firmware clears SXMD only around unsigned work, so where the
//!   two readings differ (a signed operand with bit 15 set under SXMD = 0) the core stops \[U\] ([`in17x`]).
//!
//! The accumulation adds the exact product to or subtracts it from the source accumulator (or that value shifted right
//! by 16) and writes the destination through [`dp::finish_r`]: rounding with `R`, the overflow by M40 (or `40`), SATD.
//! A pair of MACs (`::`) reads every operand before either writes.

use crate::bus::C55xBus;
use crate::exec::{Ea, Exec};
use crate::predecode::Op;
use crate::stop::Stop;
use crate::unit::Table;
use crate::unit::ea::{self, Size};

use super::dp::{self, Dm, hi17, in17, pat, sx16, val};
use super::dual;
use super::shift::{acd, acs, shift_add};

/// The D unit's MAC rows.
pub(super) fn register<B: C55xBus, const P: bool>(t: &mut Table<B, P>) {
    // registers and constants (pp. 5-164 to 5-167, 5-196, 5-325 to 5-328, 5-438, 5-443, 5-446, 5-52)
    t.on("0101010E ddss000r", addv);
    t.on("0101010E ddss001r", |x, o| sq_rr(x, o, Acc::Add));
    t.on("0101010E ddss010r", |x, o| sq_rr(x, o, Acc::Sub));
    t.on("0101010E ddss011r", mpy_acc);
    t.on("0101010E ddss100r", |x, o| sq_rr(x, o, Acc::None));
    t.on("0101011E ddsstt0r", |x, o| mac_t(x, o, Acc::Add));
    t.on("0101011E ddsstt1r", |x, o| mac_t(x, o, Acc::Sub));
    t.on("0101100E ddsstt0r", |x, o| mac_t(x, o, Acc::None));
    t.on("0101100E ddsstt1r", mac_acy_t);
    t.on("0001111E KKKKKKKK ssddxx0r", mpyk);
    t.on("0001111E KKKKKKKK ssddtt1r", mack);
    t.on("01111001 KKKKKKKK KKKKKKKK ssddxx0r", mpyk);
    t.on("01111001 KKKKKKKK KKKKKKKK ssddtt1r", mack);
    // Smem (pp. 5-168 to 5-178, 5-197 to 5-203, 5-329 to 5-336, 5-439, 5-444, 5-447)
    t.on("11010000 MMMMMMMM Urddxxcc", |x, o| smem_cmem(x, o, Acc::Add, true));
    t.on("11010001 MMMMMMMM Urdd00cc", |x, o| smem_cmem(x, o, Acc::None, false));
    t.on("11010001 MMMMMMMM Urdd01cc", |x, o| smem_cmem(x, o, Acc::Add, false));
    t.on("11010001 MMMMMMMM Urdd10cc", |x, o| smem_cmem(x, o, Acc::Sub, false));
    t.on("11010010 MMMMMMMM Urdd00ss", |x, o| smem_acc(x, o, Acc::Add, false));
    t.on("11010010 MMMMMMMM Urdd01ss", |x, o| smem_acc(x, o, Acc::Sub, false));
    t.on("11010010 MMMMMMMM Urdd10ss", |x, o| smem_acc(x, o, Acc::Add, true));
    t.on("11010010 MMMMMMMM Urdd11ss", |x, o| smem_acc(x, o, Acc::Sub, true));
    t.on("11010011 MMMMMMMM Urdd00ss", |x, o| smem_acc(x, o, Acc::None, false));
    t.on("11010011 MMMMMMMM Urdd10xx", |x, o| smem_acc(x, o, Acc::None, true));
    t.on("11010011 MMMMMMMM Urddu1tt", mpym_t);
    t.on("11010100 MMMMMMMM Urddttss", |x, o| smem_t(x, o, Acc::Add));
    t.on("11010101 MMMMMMMM Urddttss", |x, o| smem_t(x, o, Acc::Sub));
    t.on("11111000 MMMMMMMM KKKKKKKK xxddx0Ur", |x, o| smem_k8(x, o, false));
    t.on("11111000 MMMMMMMM KKKKKKKK ssddx1Ur", |x, o| smem_k8(x, o, true));
    // Xmem, Ymem (pp. 5-173 to 5-176, 5-202, 5-333)
    t.on("10000110 mmmmmmnn nnnnxxdd 000guwUr", |x, o| xy(x, o, Acc::None));
    t.on("10000110 mmmmmmnn nnnnssdd 001guwUr", |x, o| xy(x, o, Acc::Add));
    t.on("10000110 mmmmmmnn nnnnssdd 010guwUr", |x, o| xy(x, o, Acc::AddShr));
    t.on("10000110 mmmmmmnn nnnnssdd 011guwUr", |x, o| xy(x, o, Acc::Sub));
    // with a parallel load or store (pp. 5-189 to 5-192, 5-215 to 5-218, 5-340)
    t.on("10000110 mmmmmmnn nnnnddbb 100xttUr", |x, o| mac_load(x, o, Acc::Sub));
    t.on("10000110 mmmmmmnn nnnnddbb 101xttUr", |x, o| mac_load(x, o, Acc::Add));
    t.on("10000111 mmmmmmnn nnnnssdd 000xttUr", |x, o| mac_store(x, o, Acc::None));
    t.on("10000111 mmmmmmnn nnnnssdd 001xttUr", |x, o| mac_store(x, o, Acc::Add));
    t.on("10000111 mmmmmmnn nnnnssdd 010xttUr", |x, o| mac_store(x, o, Acc::Sub));
    // the dual MACs (pp. 5-58 to 5-66, 5-179 to 5-188, 5-204 to 5-214, 5-336 to 5-339)
    t.on("10000010 mmmmmmnn nnnn00cc uwddbbgr", |x, o| {
        dual_mac(x, o, Some(Acc::None), Acc::None)
    });
    t.on("10000010 mmmmmmnn nnnn01cc uwddbbgr", |x, o| {
        dual_mac(x, o, Some(Acc::Add), Acc::None)
    });
    t.on("10000010 mmmmmmnn nnnn10cc uwddbbgr", |x, o| {
        dual_mac(x, o, Some(Acc::Sub), Acc::None)
    });
    t.on("10000010 mmmmmmnn nnnn11cc uwxxddgr", |x, o| {
        dual_mac(x, o, None, Acc::None)
    });
    t.on("10000011 mmmmmmnn nnnn00cc uwddbbgr", |x, o| {
        dual_mac(x, o, Some(Acc::Add), Acc::Add)
    });
    t.on("10000011 mmmmmmnn nnnn01cc uwddbbgr", |x, o| {
        dual_mac(x, o, Some(Acc::Sub), Acc::Add)
    });
    t.on("10000011 mmmmmmnn nnnn10cc uwddbbgr", |x, o| {
        dual_mac(x, o, Some(Acc::AddShr), Acc::Add)
    });
    t.on("10000011 mmmmmmnn nnnn11cc uwxxddgr", |x, o| {
        dual_mac(x, o, None, Acc::Add)
    });
    t.on("10000100 mmmmmmnn nnnn00cc uwddbbgr", |x, o| {
        dual_mac(x, o, Some(Acc::Sub), Acc::AddShr)
    });
    t.on("10000100 mmmmmmnn nnnn01cc uwxxddgr", |x, o| {
        dual_mac(x, o, None, Acc::AddShr)
    });
    t.on("10000100 mmmmmmnn nnnn10cc uwddbbgr", |x, o| {
        dual_mac(x, o, Some(Acc::None), Acc::AddShr)
    });
    t.on("10000100 mmmmmmnn nnnn11cc uwddbbgr", |x, o| {
        dual_mac(x, o, Some(Acc::AddShr), Acc::AddShr)
    });
    t.on("10000101 mmmmmmnn nnnn00cc uwxxddgr", |x, o| {
        dual_mac(x, o, None, Acc::Sub)
    });
    t.on("10000101 mmmmmmnn nnnn01cc uwddbbgr", |x, o| {
        dual_mac(x, o, Some(Acc::Sub), Acc::Sub)
    });
    // the GSM rows with a MAC half (pp. 5-7, 5-152, 5-154, 5-159, 5-440)
    t.on("10000101 mmmmmmnn nnnn11cc ddx0bbUr", |x, o| firs(x, o, false));
    t.on("10000101 mmmmmmnn nnnn11cc ddx1bbUr", |x, o| firs(x, o, true));
    t.on("10000110 mmmmmmnn nnnnddbb 110xxxxr", lms);
    t.on("10000110 mmmmmmnn nnnnddbb 1110xxxr", |x, o| dist(x, o, false)); // not-a-model-name: an opcode bit pattern
    t.on("10000110 mmmmmmnn nnnnddbb 1111xxxr", |x, o| dist(x, o, true));
}

// ---- the accumulation -----------------------------------------------------------------------------------------------

/// What the product is accumulated with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Acc {
    /// Nothing: the product is the result (`MPY`, `SQR`).
    None,
    /// `acc + p` (`MAC`, `SQA`).
    Add,
    /// `acc - p` (`MAS`, `SQS`).
    Sub,
    /// `(acc >> #16) + p`, the shift sign-extending bit 39 (`MAC … >> #16`).
    AddShr,
}

/// `ACn = acc ∘ p`, rounded with `R`, by M40 and SATD.
fn out<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, n: u8, how: Acc, acc: u64, p: i128, m: Dm, rnd: bool) {
    let v = match how {
        Acc::None => p,
        Acc::Add => val(acc) + p,
        Acc::Sub => val(acc) - p,
        Acc::AddShr => (val(acc) >> 16) + p,
    };
    dp::finish_r(x, n, v, m.m40, m.satd, rnd.then_some(m.rdm), true);
}

/// The `R` keyword.
fn r<B: C55xBus>(o: &Op<B>) -> bool {
    o.f(b'r') == 1
}

/// Accumulator `n`'s bits 32–16 as a multiplier input.
fn hi<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, n: u8) -> i64 {
    hi17(x.r().ac(n & 3))
}

/// Temporary register `n` as a multiplier input.
fn tr<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, n: u32) -> i64 {
    in17(x.r().t(n as u8), false)
}

/// A dual-memory multiplier input: zero-extended with `uns`, else sign-extended where the two manuals agree (SXMD = 1,
/// or bit 15 clear).
///
/// # Errors
/// [`Stop::Invalid`] for a signed operand with bit 15 set under SXMD = 0, where SPRU371F and SPRU374G disagree.
fn in17x<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, v: u16, uns: bool, sxmd: bool) -> Result<i64, Stop> {
    if uns {
        return Ok(i64::from(v));
    }
    if !sxmd && v & 0x8000 != 0 {
        return Err(Stop::Invalid(
            "a signed dual-MAC operand with bit 15 set under SXMD = 0: SPRU371F and SPRU374G extend it differently [U]",
        ));
    }
    Ok(sx16(x, v, true))
}

/// Loads T3 with a memory operand (the `T3 =` option, the `U` bit).
fn t3<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, v: u16) {
    if o.f(b'U') == 1 {
        x.set_t(3, v);
    }
}

// ---- registers and constants ----------------------------------------------------------------------------------------

/// `ADD[R]V [ACx,] ACy` (p. 5-52): `ACy = ACy + |ACx(32–16)|` through the MAC (`ACx(32–16)` times `1` or `1FFFFh` by
/// bit 32), FRCT, `R`, M40, SATD.
fn addv<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let m = Dm::of(x);
    let (s, d) = (acs(o), acd(o));
    let h = hi(x, s);
    let p = dp::mpy(h, if h < 0 { -1 } else { 1 }, m);
    let acc = x.r().ac(d);
    out(x, d, Acc::Add, acc, p, m, r(o));
    Ok(())
}

/// `SQA[R]`, `SQS[R]`, `SQR[R] [ACx,] ACy` (pp. 5-438, 5-446, 5-443): `ACy = ACy ∘ ACx(32–16)²`.
fn sq_rr<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, how: Acc) -> Result<(), Stop> {
    let m = Dm::of(x);
    let (s, d) = (acs(o), acd(o));
    let h = hi(x, s);
    let acc = x.r().ac(d);
    out(x, d, how, acc, dp::mpy(h, h, m), m, r(o));
    Ok(())
}

/// `MPY[R] [ACx,] ACy` (p. 5-325): `ACy = ACy(32–16) × ACx(32–16)`.
fn mpy_acc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let m = Dm::of(x);
    let (s, d) = (acs(o), acd(o));
    let p = dp::mpy(hi(x, d), hi(x, s), m);
    out(x, d, Acc::None, 0, p, m, r(o));
    Ok(())
}

/// `MAC[R] ACx, Tx, ACy`, `MAS[R] Tx, [ACx,] ACy`, `MPY[R] Tx, [ACx,] ACy` (pp. 5-164, 5-196, 5-326): `ACy = ACy ∘
/// ACx(32–16) × Tx`.
fn mac_t<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, how: Acc) -> Result<(), Stop> {
    let m = Dm::of(x);
    let (s, d) = (acs(o), acd(o));
    let p = dp::mpy(hi(x, s), tr(x, o.f(b't')), m);
    let acc = x.r().ac(d);
    out(x, d, how, acc, p, m, r(o));
    Ok(())
}

/// `MAC[R] ACy, Tx, ACx, ACy` (p. 5-165): `ACy = ACy(32–16) × Tx + ACx`.
fn mac_acy_t<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let m = Dm::of(x);
    let (s, d) = (acs(o), acd(o));
    let p = dp::mpy(hi(x, d), tr(x, o.f(b't')), m);
    let acc = x.r().ac(s);
    out(x, d, Acc::Add, acc, p, m, r(o));
    Ok(())
}

/// `MPYK[R] K8|K16, [ACx,] ACy` (pp. 5-327, 5-328): `ACy = ACx(32–16) × K`.
fn mpyk<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let m = Dm::of(x);
    let p = dp::mpy(hi(x, acs(o)), i64::from(o.fs(b'K')), m);
    out(x, acd(o), Acc::None, 0, p, m, r(o));
    Ok(())
}

/// `MACK[R] Tx, K8|K16, [ACx,] ACy` (pp. 5-166, 5-167): `ACy = ACx + Tx × K`.
fn mack<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let m = Dm::of(x);
    let p = dp::mpy(tr(x, o.f(b't')), i64::from(o.fs(b'K')), m);
    let acc = x.r().ac(acs(o));
    out(x, acd(o), Acc::Add, acc, p, m, r(o));
    Ok(())
}

// ---- Smem -----------------------------------------------------------------------------------------------------------

/// The `Smem` operand's address and word.
fn smem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(Ea, u16), Stop> {
    let e = ea::smem(x, o)?;
    Ok((e, x.read16(e)?))
}

/// `MPYM`, `MACM`, `MASM [T3 = ]Smem, Cmem, ACx` and `MACM[R]Z` (pp. 5-168, 5-177, 5-198, 5-329): `ACx = ACx ∘ Smem ×
/// Cmem`; `delay` copies `Smem` to the next word (`MACMZ`, whose operand may not be in I/O space).
fn smem_cmem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, how: Acc, delay: bool) -> Result<(), Stop> {
    let (se, ce, next) = if delay {
        ea::smem_cmem_next(x, o, Size::Word, Size::Word, true)?
    } else {
        let (se, ce) = ea::smem_cmem(x, o, Size::Word, Size::Word, true)?;
        (se, ce, se)
    };
    let sv = x.read16(se)?;
    let cv = x.read16(ce)?;
    let m = Dm::of(x);
    let d = acd(o);
    let acc = x.r().ac(d);
    out(x, d, how, acc, dp::mpy(in17(sv, false), in17(cv, false), m), m, r(o));
    t3(x, o, sv);
    if delay {
        // the word after Smem in its page, as `DELAY`'s
        if matches!(se, Ea::Io(_)) {
            return Err(Stop::Invalid("MACMZ's delay in I/O space"));
        }
        x.write16(next, sv)?;
    }
    Ok(())
}

/// `MACM`, `MASM`, `MPYM [T3 = ]Smem, [ACx,] ACy` (`ACy = ACy ∘ Smem × ACx(32–16)`) and, with `square`, `SQAM`,
/// `SQSM [T3 = ]Smem, [ACx,] ACy` (`ACy = ACx ∘ Smem²`) and `SQRM [T3 = ]Smem, ACx` (pp. 5-170, 5-199, 5-331, 5-439,
/// 5-447, 5-444).
fn smem_acc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, how: Acc, square: bool) -> Result<(), Stop> {
    let (_, sv) = smem(x, o)?;
    let m = Dm::of(x);
    let (s, d) = (acs(o), acd(o));
    let w = in17(sv, false);
    let (p, acc) = if square {
        (dp::mpy(w, w, m), x.r().ac(s))
    } else {
        (dp::mpy(w, hi(x, s), m), x.r().ac(d))
    };
    out(x, d, how, acc, p, m, r(o));
    t3(x, o, sv);
    Ok(())
}

/// `MPYM[R][U] [T3 = ]Smem, Tx, ACx` (p. 5-335): `ACx = Tx × Smem`, both inputs sign-extended to 17 bits. With `U` the
/// whole multiplication is unsigned: inputs zero-extended, the product's low 32 bits zero-extended (the delta
/// register's `L3-MPYMU` \[D\]; SPRU374G §1.4.2.7 has the suffix affect "the whole operation", as `CMPU`'s does). The C
/// runtime's 32-bit multiply forms its low words' product with it; signed, 04.08's start-up tune would read a voice's
/// sample at a word nothing maps.
fn mpym_t<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let (_, sv) = smem(x, o)?;
    let m = Dm::of(x);
    let u = o.f(b'u') == 1;
    let p = dp::mpy(in17(x.r().t(o.f(b't') as u8), u), in17(sv, u), m);
    let p = if u { p & 0xFFFF_FFFF } else { p };
    out(x, acd(o), Acc::None, 0, p, m, r(o));
    t3(x, o, sv);
    Ok(())
}

/// `MACM`, `MASM [T3 = ]Smem, Tx, [ACx,] ACy` (pp. 5-171, 5-200): `ACy = ACx ∘ Tx × Smem`.
fn smem_t<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, how: Acc) -> Result<(), Stop> {
    let (_, sv) = smem(x, o)?;
    let m = Dm::of(x);
    let p = dp::mpy(tr(x, o.f(b't')), in17(sv, false), m);
    let acc = x.r().ac(acs(o));
    out(x, acd(o), how, acc, p, m, r(o));
    t3(x, o, sv);
    Ok(())
}

/// `MPYMK[R] [T3 = ]Smem, K8, ACx` and `MACMK[R] [T3 = ]Smem, K8, [ACx,] ACy` (pp. 5-332, 5-172).
fn smem_k8<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, mac: bool) -> Result<(), Stop> {
    let (_, sv) = smem(x, o)?;
    let m = Dm::of(x);
    let p = dp::mpy(in17(sv, false), i64::from(o.fs(b'K')), m);
    let (how, acc) = if mac {
        (Acc::Add, x.r().ac(acs(o)))
    } else {
        (Acc::None, 0)
    };
    out(x, acd(o), how, acc, p, m, r(o));
    t3(x, o, sv);
    Ok(())
}

// ---- Xmem, Ymem -----------------------------------------------------------------------------------------------------

/// `MPYM`, `MACM`, `MACM … >> #16`, `MASM[R][40] [T3 = ][uns(]Xmem[)], [uns(]Ymem[)], [ACx,] ACy` (pp. 5-173,
/// 5-175, 5-202, 5-333): `ACy = ACx ∘ Xmem × Ymem`, `uns` per operand (`u`, `w`), `40` (`g`).
fn xy<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, how: Acc) -> Result<(), Stop> {
    let d2 = dual::operands(x, o, false)?;
    let (xv, yv) = (x.read16(d2.x)?, x.read16(d2.y)?);
    let m = Dm::of(x).m40_if(o.f(b'g') == 1);
    let a = in17x(x, xv, o.f(b'u') == 1, m.sxmd)?;
    let b = in17x(x, yv, o.f(b'w') == 1, m.sxmd)?;
    let acc = x.r().ac(acs(o));
    out(x, acd(o), how, acc, dp::mpy(a, b, m), m, r(o));
    t3(x, o, xv);
    Ok(())
}

/// `MACM`, `MASM[R] [T3 = ]Xmem, Tx, ACx :: MOV Ymem << #16, ACy` (pp. 5-189, 5-215): `ACx = ACx ∘ Tx × Xmem` and
/// `ACy = Ymem << #16` (extended by SXMD, the signed shift by M40, its overflow into ACOVy).
fn mac_load<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, how: Acc) -> Result<(), Stop> {
    let d2 = dual::operands(x, o, false)?;
    let (xv, yv) = (x.read16(d2.x)?, x.read16(d2.y)?);
    dp::two_results(acd(o), o.f(b'b') as u8)?;
    let m = Dm::of(x);
    let (ax, ay) = (acd(o), o.f(b'b') as u8);
    let p = dp::mpy(tr(x, o.f(b't')), in17(xv, false), m);
    let acc = x.r().ac(ax);
    out(x, ax, how, acc, p, m, r(o));
    load_hi(x, ay, yv, m);
    t3(x, o, xv);
    Ok(())
}

/// `ACn = w << #16`: the word extended by SXMD through the signed shifter by M40, the overflow detected (SPRU374G p.
/// 5-243, the parallel loads' second half).
pub(super) fn load_hi<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, n: u8, w: u16, m: Dm) {
    let v = pat(i128::from(sx16(x, w, m.sxmd)));
    let sh = dp::sfts(v, 16, m.m40, m.sxmd);
    dp::finish(x, n, sh.v, m.m40, m.satd);
}

/// `HI(ACx << T2)`, the parallel stores' word (SPRU374G p. 5-321): the 40-bit accumulator through the shifter by T2
/// (its count saturated silently), bit 39 extended by SXMD, bits 31–16 taken.
pub(super) fn hi_shift_t2<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, acc: u64, m: Dm) -> u16 {
    let (n, _) = dp::tx_count(x, x.r().t(2), m.c54cm);
    (dp::sfts(acc, n, true, m.sxmd).v >> 16) as u16
}

/// `MPYM`, `MACM`, `MASM[R] [T3 = ]Xmem, Tx, ACy :: MOV HI(ACx << T2), Ymem` (pp. 5-191, 5-217, 5-340): `ACy = ACy ∘ Tx
/// × Xmem` and `Ymem = HI(ACx << T2)`, ACx before the instruction.
fn mac_store<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, how: Acc) -> Result<(), Stop> {
    // a shifter store: SST under C54CM = 1 is unknown
    super::acc::sst_guard(Dm::of(x))?;
    let d2 = dual::operands(x, o, false)?;
    let xv = x.read16(d2.x)?;
    let m = Dm::of(x);
    let (s, d) = (acs(o), acd(o));
    let st = hi_shift_t2(x, x.r().ac(s), m);
    let p = dp::mpy(tr(x, o.f(b't')), in17(xv, false), m);
    let acc = x.r().ac(d);
    out(x, d, how, acc, p, m, r(o));
    t3(x, o, xv);
    x.write16(d2.y, st)
}

// ---- the dual MACs --------------------------------------------------------------------------------------------------

/// A dual-MAC row: the first operation (`Xmem × Cmem` into the `d` accumulator) or `None` for `AMAR Xmem` (the pointer
/// modified, nothing read), the second (`Ymem × Cmem` into `b`, or into `d` after an `AMAR`); `uns` on `Xmem`/`Ymem`
/// (`u`) and on `Cmem` (`w`) \[S: which of the two bits is which is the decoder's reading\], `R`, `40`.
fn dual_mac<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    o: &Op<B>,
    first: Option<Acc>,
    second: Acc,
) -> Result<(), Stop> {
    let d2 = dual::operands(x, o, true)?;
    let xv = match first {
        Some(_) => x.read16(d2.x)?,
        None => 0,
    };
    let yv = x.read16(d2.y)?;
    let cv = match d2.c {
        Some(c) => x.read16(c)?,
        None => return Err(Stop::Invalid("a dual MAC without Cmem")),
    };
    let m = Dm::of(x).m40_if(o.f(b'g') == 1);
    let (ux, uc) = (o.f(b'u') == 1, o.f(b'w') == 1);
    let c = in17x(x, cv, uc, m.sxmd)?;
    let rnd = r(o);
    match first {
        Some(h1) => {
            let (d, b) = (acd(o), o.f(b'b') as u8);
            let (a1, a2) = (x.r().ac(d), x.r().ac(b));
            let p1 = dp::mpy(in17x(x, xv, ux, m.sxmd)?, c, m);
            let p2 = dp::mpy(in17x(x, yv, ux, m.sxmd)?, c, m);
            // after the operands' stops, as the read phase comes first
            dp::two_results(d, b)?;
            out(x, d, h1, a1, p1, m, rnd);
            out(x, b, second, a2, p2, m, rnd);
        }
        None => {
            let d = acd(o);
            let a = x.r().ac(d);
            let p = dp::mpy(in17x(x, yv, ux, m.sxmd)?, c, m);
            out(x, d, second, a, p, m, rnd);
        }
    }
    Ok(())
}

// ---- the GSM rows with a MAC half -----------------------------------------------------------------------------------

/// `ACn = (Xmem << #16) ± (Ymem << #16)` (the second half of `FIRSADD`, `FIRSSUB`, `SQDST`, `ABDST`): both extended by
/// SXMD, the first through the signed shifter (its overflow detected unless C54CM = 1), the second shifted and
/// added or subtracted through [`shift_add`], CARRY by M40.
fn xy_hi<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, n: u8, xv: u16, yv: u16, sub: bool, m: Dm) {
    let px = pat(i128::from(sx16(x, xv, m.sxmd)));
    let a = dp::stage(x, n, dp::sfts(px, 16, m.m40_c54(), m.sxmd).v, m.m40, m.satd, !m.c54cm);
    let py = pat(i128::from(sx16(x, yv, m.sxmd)));
    shift_add(x, n, a, py, 16, sub, dp::Carry::Update, m);
}

/// `FIRSADD`, `FIRSSUB Xmem, Ymem, Cmem, ACx, ACy` (pp. 5-152, 5-154): `ACy = ACy + ACx(32–16) × Cmem` and `ACx = (Xmem
/// << #16) ± (Ymem << #16)`, ACx the old value in the product; the opcode's `%` rounds the MAC and `U` loads T3 with
/// `Xmem` \[S: SPRU374G Table 6-2's bits, which the syntax does not offer\].
fn firs<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, sub: bool) -> Result<(), Stop> {
    let d2 = dual::operands(x, o, true)?;
    let (xv, yv) = (x.read16(d2.x)?, x.read16(d2.y)?);
    let cv = match d2.c {
        Some(c) => x.read16(c)?,
        None => return Err(Stop::Invalid("FIRS without Cmem")),
    };
    dp::two_results(acd(o), o.f(b'b') as u8)?;
    let m = Dm::of(x);
    let (ax, ay) = (acd(o), o.f(b'b') as u8);
    let p = dp::mpy(hi(x, ax), in17(cv, false), m);
    let acc = x.r().ac(ay);
    out(x, ay, Acc::Add, acc, p, m, r(o));
    xy_hi(x, ax, xv, yv, sub, m);
    t3(x, o, xv);
    Ok(())
}

/// `LMS Xmem, Ymem, ACx, ACy` (p. 5-159): `ACy = ACy + Xmem × Ymem` and `ACx = round(ACx + (Xmem << #16))`: the signed
/// shift by M40 (C54CM = 1: as if M40 = 1, not detected), the addition's CARRY, overflow and SATD, the rounding by RDM
/// with bits 15–0 cleared unless C54CM = 1. The rounding is the opcode's `%` bit (SPRU374G Table 6-2: "0 Rounding is
/// disabled, 1 Rounding is enabled"); the page's `round` is the form the assembler writes \[S\].
fn lms<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let d2 = dual::operands(x, o, false)?;
    let (xv, yv) = (x.read16(d2.x)?, x.read16(d2.y)?);
    dp::two_results(acd(o), o.f(b'b') as u8)?;
    let m = Dm::of(x);
    let (ax, ay) = (acd(o), o.f(b'b') as u8);
    let (a0, acc) = (x.r().ac(ax), x.r().ac(ay));
    let p = dp::mpy(in17(xv, false), in17(yv, false), m);
    out(x, ay, Acc::Add, acc, p, m, false);
    // the addition, then its rounding
    let px = pat(i128::from(sx16(x, xv, m.sxmd)));
    let b = dp::stage(x, ax, dp::sfts(px, 16, m.m40_c54(), m.sxmd).v, m.m40, m.satd, !m.c54cm);
    let c = dp::carry_add(x, a0, b, false, m.m40);
    x.set_mode(crate::status::Mode::Carry, c);
    dp::finish_r(x, ax, val(a0) + val(b), m.m40, m.satd, r(o).then_some(m.rdm), !m.c54cm);
    Ok(())
}

/// `SQDST` and `ABDST Xmem, Ymem, ACx, ACy` (pp. 5-440, 5-7): `ACy = ACy + ACx(32–16)²` or `ACy + |ACx(32–16)|` (the
/// `ADDV` product), and `ACx = (Xmem << #16) - (Ymem << #16)`, ACx the old value in the MAC; the opcode's `%` rounds the
/// MAC \[S: as `FIRSADD`'s\].
fn dist<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, abs: bool) -> Result<(), Stop> {
    let d2 = dual::operands(x, o, false)?;
    let (xv, yv) = (x.read16(d2.x)?, x.read16(d2.y)?);
    dp::two_results(acd(o), o.f(b'b') as u8)?;
    let m = Dm::of(x);
    let (ax, ay) = (acd(o), o.f(b'b') as u8);
    let h = hi(x, ax);
    let p = if abs {
        dp::mpy(h, if h < 0 { -1 } else { 1 }, m)
    } else {
        dp::mpy(h, h, m)
    };
    let acc = x.r().ac(ay);
    out(x, ay, Acc::Add, acc, p, m, r(o));
    xy_hi(x, ax, xv, yv, true, m);
    Ok(())
}
