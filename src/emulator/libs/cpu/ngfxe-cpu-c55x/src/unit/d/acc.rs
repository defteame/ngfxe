// SPDX-License-Identifier: MPL-2.0

//! The accumulator's loads, stores and moves: `MOV` into and out of an accumulator (`Smem`, `dbl(Lmem)`, `pair()`,
//! the bytes, `Xmem`/`Ymem`, the high part to and from a T or AR register), and the `ADD`/`SUB`/`MOV :: MOV` rows
//! that pair an ALU operation with a store (SPRU374G pp. 5-38, 5-239 to 5-253, 5-272, 5-275, 5-288 to 5-310, 5-321,
//! 5-483) \[C:doc\].
//!
//! A plain load or store "uses a dedicated path independent of the D-unit ALU, the D-unit shifter, and the D-unit
//! MACs": no mode applies but SXMD's extension. A shifted, rounded or saturated one goes through the shifter
//! ([`load_shifted`], [`store_word`]).
//!
//! SST, in the C54x-compatible mode, "affects some accumulator-store instructions" (SPRU371F §2.10.4.10) without
//! naming them: a store through the shifter with C54CM = 1 and SST = 1 stops \[U\]; the dedicated-path stores go on
//! \[S: the saturation SST adds is the shifter's\]. The Lead3 has no known SST (its revision-2 position is the idle
//! handshake).

use crate::bus::C55xBus;
use crate::exec::{Ea, Exec};
use crate::predecode::Op;
use crate::regs::{AC_MASK, Reg};
use crate::stop::Stop;
use crate::unit::{Table, ea};

use super::alu::{dst, set16, src};
use super::dp::{self, Dm, pat, sx16, val};
use super::dual;
use super::mac::{hi_shift_t2, load_hi};
use super::shift::{Count, acd, acs, count, shift_add};
use super::{acc_move, acc_set, extend32};

/// The D unit's load, store and move rows.
pub(super) fn register<B: C55xBus, const P: bool>(t: &mut Table<B, P>) {
    // loads (pp. 5-239 to 5-253)
    t.on("11101101 MMMMMMMM xxdd100g", mov_dbl_acc);
    t.on("101100dd MMMMMMMM", mov_smem_hi);
    t.on("11011111 MMMMMMMM xxdd010u", mov_smem_acc);
    t.on("11011101 MMMMMMMM xrddtt11", mov_smem_tx);
    t.on("11100001 MMMMMMMM ddhhhhhh", |x, o| mov_byte(x, o, false));
    t.on("11100010 MMMMMMMM ddhhhhhh", |x, o| mov_byte(x, o, true));
    t.on("11111001 MMMMMMMM uxhhhhhh xxdd10xx", mov_smem_shiftw);
    t.on("11101101 MMMMMMMM xxdd101x", |x, o| mov_pair_load(x, o, true));
    t.on("11101101 MMMMMMMM xxdd110x", |x, o| mov_pair_load(x, o, false));
    t.on("10000001 mmmmmmnn nnnn10dd", mov_xy_acc);
    // moves of the high part (pp. 5-272, 5-275)
    t.on("0100010E 00ssDDDD", mov_hi_ta);
    t.on("0101001E SSSS00dd", mov_ta_hi);
    // stores (pp. 5-288 to 5-310)
    t.on("101111ss MMMMMMMM", mov_hi_smem);
    t.on("11101000 MMMMMMMM ssxxx0xr", |x, o| store(x, o, Shift::None, Kind::Hi));
    t.on("11101000 MMMMMMMM ssxxx1ur", |x, o| {
        store(x, o, Shift::None, Kind::HiSat)
    });
    t.on("11100111 MMMMMMMM sstt00xx", |x, o| store(x, o, Shift::T, Kind::Lo));
    t.on("11100111 MMMMMMMM sstt10xr", |x, o| store(x, o, Shift::T, Kind::Hi));
    t.on("11100111 MMMMMMMM sstt11ur", |x, o| store(x, o, Shift::T, Kind::HiSat));
    t.on("11101001 MMMMMMMM sshhhhhh", |x, o| store(x, o, Shift::W, Kind::Lo));
    t.on("11101010 MMMMMMMM sshhhhhh", |x, o| store(x, o, Shift::W, Kind::Hi));
    t.on("11111010 MMMMMMMM xxhhhhhh ssxxx0xr", |x, o| {
        store(x, o, Shift::W, Kind::Hi)
    });
    t.on("11111010 MMMMMMMM uxhhhhhh ssxxx1xr", |x, o| {
        store(x, o, Shift::W, Kind::HiSat)
    });
    t.on("11101011 MMMMMMMM xxss10x0", mov_acc_dbl);
    t.on("11101011 MMMMMMMM xxss10u1", mov_sat_dbl);
    t.on("11101011 MMMMMMMM xxss1101", mov_half_dual); // not-a-model-name: an opcode bit pattern
    t.on("11101011 MMMMMMMM xxss1110", |x, o| mov_pair_store(x, o, true)); // not-a-model-name: an opcode bit pattern
    t.on("11101011 MMMMMMMM xxss1111", |x, o| mov_pair_store(x, o, false));
    t.on("10000000 mmmmmmnn nnnn10ss", mov_acc_xy);
    // an ALU operation with a store (pp. 5-38, 5-321, 5-483)
    t.on("10000111 mmmmmmnn nnnnssdd 100xxxxx", |x, o| op_store(x, o, Par::Add));
    t.on("10000111 mmmmmmnn nnnnssdd 101xxxxx", |x, o| op_store(x, o, Par::Sub));
    t.on("10000111 mmmmmmnn nnnnssdd 110xxxxx", |x, o| op_store(x, o, Par::Load));
}

// ---- loads ----------------------------------------------------------------------------------------------------------

/// `MOV[40] dbl(Lmem), ACx` (p. 5-246): the long word, extended by SXMD, into ACx through [`acc_move`]'s overflow rule
/// (the page lists ACOVx and SATD among what it affects; a long word zero-extended by SXMD = 0 can exceed 32 signed
/// bits) \[D\]; `40` sets M40 locally.
fn mov_dbl_acc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, op: &Op<B>) -> Result<(), Stop> {
    let e = ea::lmem(x, op)?;
    let v = x.read32(e)?;
    let n = acd(op);
    let m40 = x.mode(crate::status::Mode::M40) || op.f(b'g') == 1;
    let v = extend32(x, v);
    acc_move(x, n, v, m40);
    Ok(())
}

/// `MOV Smem << #16, ACx` (p. 5-243): extended by SXMD, shifted by M40, the overflow detected (C54CM = 1 too).
fn mov_smem_hi<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let w = super::alu::word(x, o)?;
    let m = Dm::of(x);
    load_hi(x, acd(o), w, m);
    Ok(())
}

/// `MOV [uns(]Smem[)], ACx` (p. 5-244): the dedicated path, zero-extended with `uns`, else by SXMD.
fn mov_smem_acc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let w = super::alu::word(x, o)?;
    let sxmd = x.mode(crate::status::Mode::Sxmd);
    let v = if o.f(b'u') == 1 {
        u64::from(w)
    } else {
        pat(i128::from(sx16(x, w, sxmd)))
    };
    acc_set(x, acd(o), v);
    Ok(())
}

/// A load through the signed shifter: `ACn = v << count` (`v` extended by SXMD, or zero-extended with `uns`), rounded
/// with `rnd`, the overflow detected into ACOVn and saturated by SATD unless C54CM = 1 (a temporary register's count
/// outside −32…+31 saturates and is reported as an overflow \[S: the signed shift's rule, p. 5-424\]).
fn load_shifted<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    n: u8,
    v: u64,
    count: (i32, bool),
    rnd: bool,
    m: Dm,
) {
    let sh = dp::sfts(v, count.0, m.m40_c54(), m.sxmd);
    if count.1 {
        dp::flag_overflow(x, n);
    }
    if m.c54cm {
        let v = if rnd { dp::round_add(x, sh.v, m.rdm) } else { sh.v };
        acc_set(x, n, if rnd { pat(v) & dp::CLEAR } else { pat(v) });
    } else {
        dp::finish_r(x, n, sh.v, m.m40, m.satd, rnd.then_some(m.rdm), true);
    }
}

/// `MOV [rnd(]Smem << Tx[)], ACx` (p. 5-240).
fn mov_smem_tx<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let w = super::alu::word(x, o)?;
    let m = Dm::of(x);
    let v = pat(i128::from(sx16(x, w, m.sxmd)));
    let c = count(x, o, Count::T, m.c54cm);
    load_shifted(x, acd(o), v, c, o.f(b'r') == 1, m);
    Ok(())
}

/// `MOV low_byte(Smem) << #SHIFTW, ACx` and `MOV high_byte(Smem) << #SHIFTW, ACx` (pp. 5-241, 5-242): the byte extended
/// by SXMD. A byte of an MMR stops \[S\] (the silicon raises BERRINT, §1.4.2.6). A byte in I/O space stops: `port()`
/// qualifies word accesses (p. 5-363), as in `ea::read_byte`.
fn mov_byte<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, high: bool) -> Result<(), Stop> {
    let e = ea::smem(x, o)?;
    match e {
        Ea::Mmr(_) => return Err(Stop::Invalid("a byte of an MMR")),
        Ea::Io(_) => return Err(Stop::Invalid("a byte access in I/O space")),
        Ea::Data(_) => {}
    }
    let w = x.read16(e)?;
    let b = if high { w >> 8 } else { w & 0xFF };
    let m = Dm::of(x);
    let v = if m.sxmd {
        pat(i128::from(b as u8 as i8))
    } else {
        u64::from(b)
    };
    load_shifted(x, acd(o), v, (o.fs(b'h'), false), false, m);
    Ok(())
}

/// `MOV [uns(]Smem[)] << #SHIFTW, ACx` (p. 5-245).
fn mov_smem_shiftw<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let w = super::alu::word(x, o)?;
    let m = Dm::of(x);
    let v = if o.f(b'u') == 1 {
        u64::from(w)
    } else {
        pat(i128::from(sx16(x, w, m.sxmd)))
    };
    load_shifted(x, acd(o), v, (o.fs(b'h'), false), false, m);
    Ok(())
}

/// The pair `ACx`, `AC(x + 1)` of a `pair()` operand: AC0 or AC2 (pp. 5-248, 5-308: "valid accumulators are AC0 and
/// AC2"); AC1 or AC3 stops \[U\].
fn pair<B: C55xBus>(o: &Op<B>, letter: u8) -> Result<u8, Stop> {
    match o.f(letter) {
        0 => Ok(0),
        2 => Ok(2),
        _ => Err(Stop::Invalid("pair() of AC1 or AC3")),
    }
}

/// `MOV dbl(Lmem), pair(HI(ACx))` and `MOV dbl(Lmem), pair(LO(ACx))` (pp. 5-248, 5-249): the long word's halves into
/// ACx and AC(x + 1). `HI` loads bits 31–16, extended by SXMD, bits 15–0 cleared (the page's example), by the
/// dedicated path, so no overflow is detected unless C54CM = 1: "When C54CM = 1, overflow detection, report, and
/// saturation is done after the operation" (p. 5-248) \[C:doc\]. `LO` extends by SXMD as `MOV Smem, ACx` does \[S: the
/// page gives no example\].
fn mov_pair_load<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, hi: bool) -> Result<(), Stop> {
    let n = pair(o, b'd')?;
    let e = ea::lmem(x, o)?;
    let v = x.read32(e)?;
    let m = Dm::of(x);
    for (k, w) in [(n, (v >> 16) as u16), (n + 1, v as u16)] {
        if hi && m.c54cm {
            load_hi(x, k, w, m);
        } else if hi {
            acc_set(x, k, pat(i128::from(sx16(x, w, m.sxmd)) << 16));
        } else {
            let p = pat(i128::from(sx16(x, w, m.sxmd)));
            acc_set(x, k, p);
        }
    }
    Ok(())
}

/// `MOV Xmem, Ymem, ACx` (p. 5-247): `LO(ACx) = Xmem`, `HI(ACx) = Ymem` extended to 24 bits by SXMD; an overflow at
/// bit 31 sets ACOVx, and SATD saturates to `00 7FFFh` (not under C54CM = 1).
fn mov_xy_acc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let d2 = dual::operands(x, o, false)?;
    let (xv, yv) = (x.read16(d2.x)?, x.read16(d2.y)?);
    let m = Dm::of(x);
    let n = acd(o);
    let hi = sx16(x, yv, m.sxmd);
    let hi = if (-0x8000..0x8000).contains(&hi) {
        hi
    } else {
        dp::flag_overflow(x, n);
        if m.satd && !m.c54cm { 0x7FFF } else { hi }
    };
    acc_set(x, n, ((hi as u64) << 16 & AC_MASK) | u64::from(xv));
    Ok(())
}

/// A `TAx` operand (`MOV HI(ACx), TAx`, `MOV TAx, HI(ACx)`): an accumulator code stops, as in the A unit's `TAx` rows.
fn ta_only(r: Reg) -> Result<Reg, Stop> {
    match r {
        Reg::Ac(_) => Err(Stop::Invalid(
            "an accumulator where the row takes an auxiliary or temporary register",
        )),
        r => Ok(r),
    }
}

/// `MOV HI(ACx), TAx` (p. 5-272): `TAx = ACx(31–16)`.
fn mov_hi_ta<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let d = ta_only(dst(o))?;
    let v = (x.r().ac(acs(o)) >> 16) as u16;
    set16(x, d, v);
    Ok(())
}

/// `MOV TAx, HI(ACx)` (p. 5-275): `HI(ACx) = TAx` in the D-unit ALU, the register extended by SXMD into bits 39–16 and
/// bits 15–0 cleared (the whole accumulator loaded with `TAx << 16`), the overflow by M40 into ACOVx, SATD.
///
/// The clearing is the delta register's `L3-MOV-HI-TA` \[D\]: the page names no value for bits 15–0, and its sibling
/// `MOV dbl(Lmem), pair(HI(ACx))` (p. 5-248) clears them in its example. The compiler's idioms in the six builds need
/// them cleared (`MOV TAx, HI(AC0)` then `ADD uns(Smem), AC0, AC0` or `OR src, AC0`; `MOV TAx, HI(AC0)`, `RPT #14`,
/// `SUBC`); kept, the MIDI synthesiser's song load reads its descriptor at the wrong address.
fn mov_ta_hi<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    ta_only(src(o))?;
    let m = Dm::of(x);
    let n = acd(o);
    let w = x.r().reg16(src(o));
    let v = i128::from(sx16(x, w, m.sxmd)) << 16;
    dp::finish(x, n, v, m.m40, m.satd);
    Ok(())
}

// ---- stores ---------------------------------------------------------------------------------------------------------

/// `MOV HI(ACx), Smem` (p. 5-290): bits 31–16, the dedicated path.
fn mov_hi_smem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let v = (x.r().ac(acs(o)) >> 16) as u16;
    let e = ea::smem(x, o)?;
    x.write16(e, v)
}

/// The shift of a store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shift {
    /// None.
    None,
    /// By a temporary register (the `t` field).
    T,
    /// By `SHIFTW` (the `h` field).
    W,
}

/// The word a store takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Bits 15–0.
    Lo,
    /// Bits 31–16, rounded with `rnd` (the `r` bit).
    Hi,
    /// Bits 31–16, rounded with `rnd`, saturated to 32 bits, unsigned with `uns` (the `u` bit).
    HiSat,
}

/// Stops a store through the shifter under C54CM = 1 with SST = 1 \[U\].
pub(super) fn sst_guard(m: Dm) -> Result<(), Stop> {
    if m.c54cm && m.sst {
        return Err(Stop::Invalid(
            "SST = 1 under C54CM = 1: which stores saturate is unknown",
        ));
    }
    Ok(())
}

/// The word the shifter gives a store of the 40-bit `acc` (pp. 5-289 to 5-302): shifted by `n` whatever M40 (bit 39
/// extended by SXMD, the input unsigned with `uns`), rounded by RDM with `rnd`, then bits 31–16 (`hi`) or 15–0. With
/// `sat` it first saturates to 32 bits: signed to `00 7FFF FFFFh`/`FF 8000 0000h` by the input's sign (bit 39 and
/// SXMD), unsigned to `00 FFFF FFFFh`. The overflow is checked on the exact value; with C54CM = 1, on bits 39–32 of the
/// 40-bit result against 0 (unsigned) or bits 39–31 against the input's sign (signed).
#[allow(clippy::too_many_arguments)] // one argument per operand qualifier of the syntax
fn store_word<B: C55xBus, const P: bool>(
    x: &Exec<'_, B, P>,
    acc: u64,
    n: i32,
    rnd: bool,
    sat: bool,
    uns: bool,
    hi: bool,
    m: Dm,
) -> u16 {
    let signed = !uns && m.sxmd;
    let v: i128 = if signed { val(acc) } else { i128::from(acc & AC_MASK) };
    let v = match n {
        0 => v,
        1.. => v << n.unsigned_abs().min(64),
        _ => v >> n.unsigned_abs().min(64),
    };
    let v = if rnd { dp::round_add(x, v, m.rdm) } else { v };
    let v = if sat {
        let p = pat(v);
        let ovf = if m.c54cm {
            if uns {
                p >> 32 != 0
            } else {
                let s = u64::from(signed && acc >> 39 & 1 == 1);
                let top = p >> 31;
                top != if s == 1 { 0x1FF } else { 0 }
            }
        } else if uns {
            !(0..(1i128 << 32)).contains(&v)
        } else {
            !dp::fits(v, false)
        };
        let neg = if m.c54cm { signed && acc >> 39 & 1 == 1 } else { v < 0 };
        match (ovf, uns, neg) {
            (false, _, _) => v,
            (true, true, _) => 0xFFFF_FFFF,
            (true, false, false) => 0x7FFF_FFFF,
            (true, false, true) => -0x8000_0000,
        }
    } else {
        v
    };
    if hi { (v >> 16) as u16 } else { v as u16 }
}

/// The stores through the shifter: `MOV [rnd(]HI(ACx)[)]`, `MOV ACx << Tx|#SHIFTW`, `MOV [rnd(]HI(ACx << Tx|#SHIFTW)[)]`
/// and their `[uns(]…saturate(…)` forms, to `Smem` (pp. 5-291 to 5-302). A temporary register's count saturates
/// silently.
fn store<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, sh: Shift, kind: Kind) -> Result<(), Stop> {
    let m = Dm::of(x);
    sst_guard(m)?;
    let n = match sh {
        Shift::None => 0,
        Shift::T => count(x, o, Count::T, m.c54cm).0,
        Shift::W => o.fs(b'h'),
    };
    let acc = x.r().ac(acs(o));
    let rnd = kind != Kind::Lo && o.f(b'r') == 1;
    let w = store_word(
        x,
        acc,
        n,
        rnd,
        kind == Kind::HiSat,
        kind == Kind::HiSat && o.f(b'u') == 1,
        kind != Kind::Lo,
        m,
    );
    let e = ea::smem(x, o)?;
    x.write16(e, w)
}

/// `MOV ACx, dbl(Lmem)` (p. 5-303): bits 31–0, the dedicated path.
fn mov_acc_dbl<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let v = x.r().ac(acs(o)) as u32;
    let e = ea::lmem(x, o)?;
    x.write32(e, v)
}

/// `MOV [uns(]saturate(ACx)[)], dbl(Lmem)` (p. 5-304): saturated to 32 bits through the shifter.
fn mov_sat_dbl<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let m = Dm::of(x);
    sst_guard(m)?;
    let acc = x.r().ac(acs(o));
    let uns = o.f(b'u') == 1;
    let hi = store_word(x, acc, 0, false, true, uns, true, m);
    let lo = store_word(x, acc, 0, false, true, uns, false, m);
    let e = ea::lmem(x, o)?;
    x.write32(e, u32::from(hi) << 16 | u32::from(lo))
}

/// `MOV ACx >> #1, dual(Lmem)` (p. 5-306): each half shifted right by one, its bit 15 extended by SXMD.
fn mov_half_dual<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let m = Dm::of(x);
    sst_guard(m)?;
    let acc = x.r().ac(acs(o));
    let half = |w: u16| -> u16 { if m.sxmd { ((w as i16) >> 1) as u16 } else { w >> 1 } };
    let v = u32::from(half((acc >> 16) as u16)) << 16 | u32::from(half(acc as u16));
    let e = ea::lmem(x, o)?;
    x.write32(e, v)
}

/// `MOV pair(HI(ACx)), dbl(Lmem)` and `MOV pair(LO(ACx)), dbl(Lmem)` (pp. 5-308, 5-309): the high (or low) halves of ACx
/// and AC(x + 1), the dedicated path.
fn mov_pair_store<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, hi: bool) -> Result<(), Stop> {
    let n = pair(o, b's')?;
    let r = x.r();
    let (a, b) = (r.ac(n), r.ac(n + 1));
    let half = |v: u64| -> u32 { if hi { (v >> 16) as u16 } else { v as u16 }.into() };
    let e = ea::lmem(x, o)?;
    x.write32(e, half(a) << 16 | half(b))
}

/// `MOV ACx, Xmem, Ymem` (p. 5-307): `Xmem = LO(ACx)`, `Ymem = HI(ACx)`.
fn mov_acc_xy<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let acc = x.r().ac(acs(o));
    let d2 = dual::operands(x, o, false)?;
    x.write16(d2.x, acc as u16)?;
    x.write16(d2.y, (acc >> 16) as u16)
}

// ---- an ALU operation with a store ----------------------------------------------------------------------------------

/// The ALU half of a `… :: MOV HI(… << T2), Ymem` row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Par {
    /// `ADD Xmem << #16, ACx, ACy`: `ACy = ACx + (Xmem << #16)`, storing ACy.
    Add,
    /// `SUB Xmem << #16, ACx, ACy`: `ACy = (Xmem << #16) - ACx`, storing ACy.
    Sub,
    /// `MOV Xmem << #16, ACy`: storing ACx.
    Load,
}

/// `ADD::MOV`, `SUB::MOV`, `MOV::MOV` (pp. 5-38, 5-483, 5-321): the load or the addition with the signed shift of
/// `Xmem << #16` (its overflow detected unless C54CM = 1), CARRY and the overflow by M40, SATD; and `Ymem =
/// HI(ACy << T2)` (`ACx` for the load) of the accumulator before the instruction.
fn op_store<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, how: Par) -> Result<(), Stop> {
    let d2 = dual::operands(x, o, false)?;
    let xv = x.read16(d2.x)?;
    let m = Dm::of(x);
    sst_guard(m)?;
    let (s, d) = (acs(o), acd(o));
    let stored = if how == Par::Load { s } else { d };
    let word = hi_shift_t2(x, x.r().ac(stored), m);
    let a = x.r().ac(s);
    let v = pat(i128::from(sx16(x, xv, m.sxmd)));
    match how {
        Par::Add => shift_add(x, d, a, v, 16, false, dp::Carry::Update, m),
        Par::Sub => {
            let b = dp::stage(x, d, dp::sfts(v, 16, m.m40_c54(), m.sxmd).v, m.m40, m.satd, !m.c54cm);
            dp::sub(x, d, b, a, false, m, dp::Carry::Update);
        }
        Par::Load => load_hi(x, d, xv, m),
    }
    x.write16(d2.y, word)
}
