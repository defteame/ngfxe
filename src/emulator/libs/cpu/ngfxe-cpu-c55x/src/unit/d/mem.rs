// SPDX-License-Identifier: MPL-2.0

//! The accumulator arithmetic with a memory operand: `ADD`/`SUB` of `Smem << Tx`, `Smem << #16`, `[uns(]Smem[)]` with
//! and without CARRY/BORROW and `<< #SHIFTW`, `dbl(Lmem)`, `Xmem` and `Ymem`; the dual 16-bit rows (`ADD`/`SUB
//! dual(Lmem)`, `ADDSUB`, `SUBADD`); the conditional rows (`ADDSUBCC`, `ADDSUB2CC`, `SUBC`) (SPRU374G pp. 5-24 to
//! 5-31, 5-33 to 5-37, 5-40 to 5-51, 5-448 to 5-456, 5-471 to 5-482, 5-485 to 5-492) \[C:doc\].
//!
//! Dual 16-bit mode (p. 5-33): the ALU splits into a 24-bit high part (bits 39–16, the guard bits with it) and a
//! 16-bit low part. Each part detects its own overflow (the high part at bit 31, a result outside the signed 16-bit
//! range of bits 31–16; the low part at bit 15) into the destination's ACOVx and, with SATD, saturates to
//! `00 7FFFh`/`FF 8000h` or `7FFFh`/`8000h`. CARRY is the high part's carry, "always extracted at bit position 31". A
//! word in the high part is extended to 24 bits by SXMD. With C54CM = 1, SATD is taken as 0 and only the high part's
//! overflow is reported.
//!
//! C16 decides, with C54CM = 1, whether "an instruction that is affected by C16" runs as one 32-bit operation or two
//! 16-bit ones (SPRU371F §2.10.2.3); no page names such an instruction \[U\]. The `dbl(Lmem)` arithmetic (the
//! translations of the C54x's `DADD`/`DSUB`/`DRSUB`, which C16 governs there) stops when C54CM = 1 and C16 = 1, and is
//! one 32-bit operation otherwise (C54CM = 0 ignores C16 \[C:doc\]).

use crate::bus::C55xBus;
use crate::exec::Exec;
use crate::predecode::Op;
use crate::stop::Stop;
use crate::unit::{Table, ea};

use super::acc_set;
use super::alu::word;
use super::dp::{self, Carry, Dm, pat, sx16, sx32};
use super::dual;
use super::shift::{Count, acd, acs, count, shift_add};

/// The D unit's memory-arithmetic rows.
pub(super) fn register<B: C55xBus, const P: bool>(t: &mut Table<B, P>) {
    // Smem shifted (pp. 5-24, 5-26, 5-29, 5-472 to 5-474, 5-478)
    t.on("11011101 MMMMMMMM ssddtt00", |x, o| {
        smem_shift(x, o, Count::T, false, Carry::Update)
    });
    t.on("11011101 MMMMMMMM ssddtt01", |x, o| {
        smem_shift(x, o, Count::T, true, Carry::Update)
    });
    t.on("11011110 MMMMMMMM ssdd0100", |x, o| {
        smem_16(x, o, false, Carry::SetOnly)
    });
    t.on("11011110 MMMMMMMM ssdd0101", |x, o| {
        smem_16(x, o, true, Carry::ClearOnly)
    });
    t.on("11011110 MMMMMMMM ssdd0110", sub_acc_smem_16);
    t.on("11111001 MMMMMMMM uxhhhhhh ssdd00xx", |x, o| smem_shiftw(x, o, false));
    t.on("11111001 MMMMMMMM uxhhhhhh ssdd01xx", |x, o| smem_shiftw(x, o, true));
    // [uns(]Smem[)] with and without CARRY/BORROW (pp. 5-27, 5-28, 5-476, 5-477)
    t.on("11011111 MMMMMMMM ssdd100u", |x, o| smem_uns(x, o, false, true));
    t.on("11011111 MMMMMMMM ssdd101u", |x, o| smem_uns(x, o, true, true));
    t.on("11011111 MMMMMMMM ssdd110u", |x, o| smem_uns(x, o, false, false));
    t.on("11011111 MMMMMMMM ssdd111u", |x, o| smem_uns(x, o, true, false));
    // dbl(Lmem) (pp. 5-30, 5-480, 5-481)
    t.on("11101101 MMMMMMMM ssdd000x", |x, o| dbl(x, o, Dbl::Add));
    t.on("11101101 MMMMMMMM ssdd001x", |x, o| dbl(x, o, Dbl::Sub));
    t.on("11101101 MMMMMMMM ssdd010x", |x, o| dbl(x, o, Dbl::RevSub));
    // Xmem, Ymem (pp. 5-31, 5-482)
    t.on("10000001 mmmmmmnn nnnn00dd", |x, o| xy(x, o, false));
    t.on("10000001 mmmmmmnn nnnn01dd", |x, o| xy(x, o, true));
    // dual 16-bit (pp. 5-34 to 5-37, 5-41 to 5-44, 5-449 to 5-456, 5-486 to 5-489)
    t.on("11101110 MMMMMMMM ssdd000x", |x, o| {
        dual_lmem(x, o, Pair::AccLmem, [Op2::Add, Op2::Add])
    });
    t.on("11101110 MMMMMMMM ssdd001x", |x, o| {
        dual_lmem(x, o, Pair::AccLmem, [Op2::Sub, Op2::Sub])
    });
    t.on("11101110 MMMMMMMM ssdd010x", |x, o| {
        dual_lmem(x, o, Pair::LmemAcc, [Op2::Sub, Op2::Sub])
    });
    t.on("11101110 MMMMMMMM ttdd011x", |x, o| {
        dual_lmem(x, o, Pair::TLmem, [Op2::Sub, Op2::Sub])
    });
    t.on("11101110 MMMMMMMM ttdd100x", |x, o| {
        dual_lmem(x, o, Pair::LmemT, [Op2::Add, Op2::Add])
    });
    t.on("11101110 MMMMMMMM ttdd101x", |x, o| {
        dual_lmem(x, o, Pair::LmemT, [Op2::Sub, Op2::Sub])
    });
    t.on("11101110 MMMMMMMM ttdd110x", |x, o| {
        dual_lmem(x, o, Pair::LmemT, [Op2::Add, Op2::Sub])
    });
    t.on("11101110 MMMMMMMM ttdd111x", |x, o| {
        dual_lmem(x, o, Pair::LmemT, [Op2::Sub, Op2::Add])
    });
    t.on("11011110 MMMMMMMM ttdd1000", |x, o| {
        dual_smem(x, o, [Op2::Add, Op2::Sub])
    });
    t.on("11011110 MMMMMMMM ttdd1001", |x, o| {
        dual_smem(x, o, [Op2::Sub, Op2::Add])
    });
    // the conditional rows (pp. 5-45 to 5-51, 5-490)
    t.on("11011110 MMMMMMMM ssdd0000", |x, o| addsubcc(x, o, Cc::Tc1));
    t.on("11011110 MMMMMMMM ssdd0001", |x, o| addsubcc(x, o, Cc::Tc2));
    t.on("11011110 MMMMMMMM ssdd0010", |x, o| addsubcc(x, o, Cc::Both));
    t.on("11011101 MMMMMMMM ssddtt10", addsub2cc);
    t.on("11011110 MMMMMMMM ssdd0011", subc);
}

/// A word as a 40-bit input extended by SXMD.
fn w40<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, w: u16, sxmd: bool) -> u64 {
    pat(i128::from(sx16(x, w, sxmd)))
}

// ---- Smem shifted ---------------------------------------------------------------------------------------------------

/// `ADD/SUB Smem << Tx, [ACx,] ACy` (pp. 5-24, 5-472): `ACy = ACx ± (Smem << Tx)`; a count outside −32…+31 saturates
/// and sets ACOVy \[S: the signed shift's rule\].
fn smem_shift<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    o: &Op<B>,
    c: Count,
    sub: bool,
    rule: Carry,
) -> Result<(), Stop> {
    let w = word(x, o)?;
    let m = Dm::of(x);
    let (n, sat) = count(x, o, c, m.c54cm);
    let d = acd(o);
    if sat {
        dp::flag_overflow(x, d);
    }
    let a = x.r().ac(acs(o));
    shift_add(x, d, a, w40(x, w, m.sxmd), n, sub, rule, m);
    Ok(())
}

/// `ADD Smem << #16, [ACx,] ACy` (p. 5-26: CARRY set on a carry, else left) and `SUB Smem << #16, [ACx,] ACy` (p.
/// 5-473: CARRY cleared on a borrow, else left).
fn smem_16<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, sub: bool, rule: Carry) -> Result<(), Stop> {
    let w = word(x, o)?;
    let m = Dm::of(x);
    let a = x.r().ac(acs(o));
    shift_add(x, acd(o), a, w40(x, w, m.sxmd), 16, sub, rule, m);
    Ok(())
}

/// `SUB ACx, Smem << #16, ACy` (p. 5-474): `ACy = (Smem << #16) - ACx`.
fn sub_acc_smem_16<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let w = word(x, o)?;
    let m = Dm::of(x);
    let d = acd(o);
    let a = x.r().ac(acs(o));
    let sh = dp::sfts(w40(x, w, m.sxmd), 16, m.m40_c54(), m.sxmd);
    let b = dp::stage(x, d, sh.v, m.m40, m.satd, !m.c54cm);
    dp::sub(x, d, b, a, false, m, Carry::Update);
    Ok(())
}

/// `ADD/SUB [uns(]Smem[)] << #SHIFTW, [ACx,] ACy` (pp. 5-29, 5-478).
fn smem_shiftw<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, sub: bool) -> Result<(), Stop> {
    let w = word(x, o)?;
    let m = Dm::of(x);
    let v = if o.f(b'u') == 1 {
        u64::from(w)
    } else {
        w40(x, w, m.sxmd)
    };
    let a = x.r().ac(acs(o));
    shift_add(x, acd(o), a, v, o.fs(b'h'), sub, Carry::Update, m);
    Ok(())
}

/// `ADD [uns(]Smem[)], [CARRY,] [ACx,] ACy` and `SUB [uns(]Smem[)], [BORROW,] [ACx,] ACy` (pp. 5-27, 5-28, 5-476,
/// 5-477): `ACy = ACx + Smem (+ CARRY)` or `ACx - Smem (- BORROW)`, the word zero-extended with `uns`, else by SXMD.
fn smem_uns<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    o: &Op<B>,
    sub: bool,
    with_carry: bool,
) -> Result<(), Stop> {
    let w = word(x, o)?;
    let m = Dm::of(x);
    let b = if o.f(b'u') == 1 {
        u64::from(w)
    } else {
        w40(x, w, m.sxmd)
    };
    let carry = with_carry && x.mode(crate::status::Mode::Carry);
    let a = x.r().ac(acs(o));
    let d = acd(o);
    if sub {
        let borrow = with_carry && !x.mode(crate::status::Mode::Carry);
        dp::sub(x, d, a, b, borrow, m, Carry::Update);
    } else {
        dp::add(x, d, a, b, carry, m, Carry::Update);
    }
    Ok(())
}

// ---- dbl(Lmem), Xmem and Ymem ---------------------------------------------------------------------------------------

/// A `dbl(Lmem)` row's operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dbl {
    /// `ACy = ACx + dbl(Lmem)`.
    Add,
    /// `ACy = ACx - dbl(Lmem)`.
    Sub,
    /// `ACy = dbl(Lmem) - ACx`.
    RevSub,
}

/// `ADD dbl(Lmem), [ACx,] ACy`, `SUB dbl(Lmem), [ACx,] ACy`, `SUB ACx, dbl(Lmem), ACy` (pp. 5-30, 5-480, 5-481): the
/// long word extended by SXMD, one 40-bit operation.
fn dbl<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, how: Dbl) -> Result<(), Stop> {
    let m = Dm::of(x);
    if m.c54cm && m.c16 {
        return Err(Stop::Invalid(
            "C16 = 1 under C54CM = 1: dual 16-bit dbl(Lmem) arithmetic is unknown",
        ));
    }
    let e = ea::lmem(x, o)?;
    let v = x.read32(e)?;
    let b = pat(i128::from(sx32(x, v, m.sxmd)));
    let a = x.r().ac(acs(o));
    let d = acd(o);
    match how {
        Dbl::Add => dp::add(x, d, a, b, false, m, Carry::Update),
        Dbl::Sub => dp::sub(x, d, a, b, false, m, Carry::Update),
        Dbl::RevSub => dp::sub(x, d, b, a, false, m, Carry::Update),
    }
    Ok(())
}

/// `ADD Xmem, Ymem, ACx` and `SUB Xmem, Ymem, ACx` (pp. 5-31, 5-482): `ACx = (Xmem << #16) ± (Ymem << #16)`, both
/// extended by SXMD through the signed shifter (overflow detected unless C54CM = 1), CARRY and the overflow by M40.
fn xy<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, sub: bool) -> Result<(), Stop> {
    let d2 = dual::operands(x, o, false)?;
    let (xv, yv) = (x.read16(d2.x)?, x.read16(d2.y)?);
    let m = Dm::of(x);
    let n = acd(o);
    let a = dp::stage(
        x,
        n,
        dp::sfts(w40(x, xv, m.sxmd), 16, m.m40_c54(), m.sxmd).v,
        m.m40,
        m.satd,
        !m.c54cm,
    );
    shift_add(x, n, a, w40(x, yv, m.sxmd), 16, sub, Carry::Update, m);
    Ok(())
}

// ---- dual 16-bit ----------------------------------------------------------------------------------------------------

/// One part's operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op2 {
    /// `a + b`.
    Add,
    /// `a - b`.
    Sub,
}

/// Accumulator `n` takes the dual 16-bit results `hi(a) ∘ hi(b)` (24 bits, signed) and `lo(a) ∘ lo(b)` (16 bits,
/// signed). The operands are exact values: `ah`, `bh` of the high part, `al`, `bl` of the low.
fn dual16<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, n: u8, hi: (i64, i64, Op2), lo: (i64, i64, Op2), m: Dm) {
    let (ah, bh, oh) = hi;
    let (al, bl, ol) = lo;
    let (sat, lo_detect) = (m.satd && !m.c54cm, !m.c54cm);
    // the high part
    let (vh, ch) = match oh {
        Op2::Add => (ah + bh, (ah & 0xFFFF) + (bh & 0xFFFF) > 0xFFFF),
        Op2::Sub => (ah - bh, (ah & 0xFFFF) >= (bh & 0xFFFF)),
    };
    x.set_mode(crate::status::Mode::Carry, ch);
    let vh = if (-0x8000..0x8000).contains(&vh) {
        vh
    } else {
        dp::flag_overflow(x, n);
        match (sat, vh < 0) {
            (true, false) => 0x7FFF,
            (true, true) => -0x8000,
            _ => vh,
        }
    };
    // the low part
    let vl = match ol {
        Op2::Add => al + bl,
        Op2::Sub => al - bl,
    };
    let vl = if (-0x8000..0x8000).contains(&vl) {
        vl
    } else {
        if lo_detect {
            dp::flag_overflow(x, n);
        }
        match (sat, vl < 0) {
            (true, false) => 0x7FFF,
            (true, true) => -0x8000,
            _ => vl,
        }
    };
    acc_set(x, n, ((vh as u64) << 16 & 0xFF_FFFF_0000) | (vl as u64 & 0xFFFF));
}

/// `ACn = a - b` in dual 16-bit mode: `(high a, high b)`, `(low a, low b)` (the `MAXDIFF` family's difference, SPRU374G
/// p. 5-223: "equivalent to the dual 16-bit subtractions instruction").
pub(super) fn dual_sub<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    n: u8,
    hi: (i64, i64),
    lo: (i64, i64),
    m: Dm,
) {
    dual16(x, n, (hi.0, hi.1, Op2::Sub), (lo.0, lo.1, Op2::Sub), m);
}

/// The operands of a `dual(Lmem)` row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pair {
    /// `ACx ∘ Lmem` (the `s` accumulator's parts, then the long word's).
    AccLmem,
    /// `Lmem ∘ ACx`.
    LmemAcc,
    /// `Tx ∘ Lmem` (the `t` register in both parts).
    TLmem,
    /// `Lmem ∘ Tx`.
    LmemT,
}

/// The signed 24-bit high part (bits 39–16) of an accumulator.
fn acc_hi(acc: u64) -> i64 {
    ((acc << 24) as i64) >> 40
}

/// `ADD/SUB dual(Lmem), …`, `SUB ACx, dual(Lmem), ACy`, `SUB dual(Lmem), Tx, ACx`, `SUB Tx, dual(Lmem), ACx`, `ADD
/// dual(Lmem), Tx, ACx`, `ADDSUB`/`SUBADD Tx, dual(Lmem), ACx`: `ops` for the high and the low part.
fn dual_lmem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, p: Pair, ops: [Op2; 2]) -> Result<(), Stop> {
    let e = ea::lmem(x, o)?;
    let v = x.read32(e)?;
    let m = Dm::of(x);
    let (mh, ml) = (sx16(x, (v >> 16) as u16, m.sxmd), i64::from(v as u16 as i16));
    let (a, b) = match p {
        Pair::AccLmem | Pair::LmemAcc => {
            let acc = x.r().ac(acs(o));
            let (h, l) = (acc_hi(acc), i64::from(acc as u16 as i16));
            if p == Pair::AccLmem {
                ((h, l), (mh, ml))
            } else {
                ((mh, ml), (h, l))
            }
        }
        Pair::TLmem | Pair::LmemT => {
            let t = x.r().t(o.f(b't') as u8);
            let (h, l) = (sx16(x, t, m.sxmd), i64::from(t as i16));
            if p == Pair::TLmem {
                ((h, l), (mh, ml))
            } else {
                ((mh, ml), (h, l))
            }
        }
    };
    dual16(x, acd(o), (a.0, b.0, ops[0]), (a.1, b.1, ops[1]), m);
    Ok(())
}

/// `ADDSUB Tx, Smem, ACx` and `SUBADD Tx, Smem, ACx` (pp. 5-41, 5-486): `HI(ACx) = Smem ± Tx`, `LO(ACx) = Smem ∓ Tx`,
/// the word and the register duplicated into both parts.
fn dual_smem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, ops: [Op2; 2]) -> Result<(), Stop> {
    let w = word(x, o)?;
    let m = Dm::of(x);
    let t = x.r().t(o.f(b't') as u8);
    let (wh, wl) = (sx16(x, w, m.sxmd), i64::from(w as i16));
    let (th, tl) = (sx16(x, t, m.sxmd), i64::from(t as i16));
    dual16(x, acd(o), (wh, th, ops[0]), (wl, tl, ops[1]), m);
    Ok(())
}

// ---- the conditional rows -------------------------------------------------------------------------------------------

/// The test of an `ADDSUBCC` row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cc {
    /// TC1: add when set, subtract when clear.
    Tc1,
    /// TC2.
    Tc2,
    /// TC2 set: move; else TC1 as above.
    Both,
}

/// `ADDSUBCC Smem, ACx, TCx, ACy` and `ADDSUBCC Smem, ACx, TC1, TC2, ACy` (pp. 5-45, 5-47): `ACy = ACx ± (Smem <<
/// #16)` by the test flag (CARRY updated either way), or with TC2 set `ACy = ACx` through the 40-bit move's overflow
/// and SATD.
fn addsubcc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, cc: Cc) -> Result<(), Stop> {
    use crate::status::Mode;
    let w = word(x, o)?;
    let m = Dm::of(x);
    let (tc1, tc2) = (x.mode(Mode::Tc1), x.mode(Mode::Tc2));
    let a = x.r().ac(acs(o));
    let d = acd(o);
    let add = match cc {
        Cc::Tc1 => tc1,
        Cc::Tc2 => tc2,
        Cc::Both if tc2 => {
            dp::finish(x, d, dp::val(a), m.m40, m.satd);
            return Ok(());
        }
        Cc::Both => tc1,
    };
    shift_add(x, d, a, w40(x, w, m.sxmd), 16, !add, Carry::Update, m);
    Ok(())
}

/// `ADDSUB2CC Smem, ACx, Tx, TC1, TC2, ACy` (p. 5-49): `ACy = ACx ± (Smem << (TC2 ? #16 : Tx))`, adding when TC1 is
/// set; a count outside −32…+31 saturates and sets ACOVy \[S\].
fn addsub2cc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    use crate::status::Mode;
    let w = word(x, o)?;
    let m = Dm::of(x);
    let (tc1, tc2) = (x.mode(Mode::Tc1), x.mode(Mode::Tc2));
    let d = acd(o);
    let n = if tc2 {
        16
    } else {
        let (n, sat) = count(x, o, Count::T, m.c54cm);
        if sat {
            dp::flag_overflow(x, d);
        }
        n
    };
    let a = x.r().ac(acs(o));
    shift_add(x, d, a, w40(x, w, m.sxmd), n, !tc1, Carry::Update, m);
    Ok(())
}

/// `SUBC Smem, [ACx,] ACy` (p. 5-490): `d = ACx - (Smem << #15)` (the word extended by SXMD), its overflow and borrow
/// taken at bit 31 whatever M40 (ACOVy set, no saturation, CARRY the borrow's complement); `ACy = (d << 1) + 1` when
/// `d`'s bit 39 is 0, `ACx << 1` otherwise, on 40 bits.
fn subc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let w = word(x, o)?;
    let m = Dm::of(x);
    let a = x.r().ac(acs(o));
    let b = pat(i128::from(sx16(x, w, m.sxmd)) << 15);
    let c = dp::carry_sub(x, a, b, false, false);
    x.set_mode(crate::status::Mode::Carry, c);
    let d = dp::val(a) - dp::val(b);
    let n = acd(o);
    if !dp::fits(d, false) {
        dp::flag_overflow(x, n);
    }
    let dp_ = pat(d);
    let r = if dp_ >> 39 & 1 == 0 { (dp_ << 1) + 1 } else { a << 1 };
    acc_set(x, n, r);
    Ok(())
}
