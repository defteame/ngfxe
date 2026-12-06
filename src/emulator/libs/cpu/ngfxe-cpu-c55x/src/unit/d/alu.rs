// SPDX-License-Identifier: MPL-2.0

//! The ALU rows: addition, subtraction, the bitwise operations, the compares, `MAX`/`MIN`/`ABS`/`NEG`/`NOT`, on the
//! generic registers and memory (SPRU374G pp. 5-9 to 5-32, 5-72 to 5-80, 5-135 to 5-148, 5-219, 5-228, 5-342, 5-345
//! to 5-354, 5-457 to 5-466, 5-514 to 5-522) \[C:doc\].
//!
//! A generic row runs in the unit its destination names (each page's "When the destination operand is…"). Into an
//! accumulator it runs in the D-unit ALU on 40 bits, with [`dp`]'s overflow, saturation and carry: an accumulator
//! source whole, a T or AR source and a word operand extended by SXMD (arithmetic) or zero-extended (the bitwise
//! operations). Into a T or AR register it runs in the A-unit ALU on 16 bits (an accumulator source's bits 15–0):
//! overflow at bit 15, SATA's saturation to `7FFFh`/`8000h`, CARRY left alone (see [`dp`]).

use crate::bus::C55xBus;
use crate::exec::Exec;
use crate::predecode::Op;
use crate::regs::Reg;
use crate::status::Mode;
use crate::stop::Stop;
use crate::unit::{Table, ea};

use super::acc_set;
use super::dp::{self, Carry, Dm, M32, pat, sx16, val};

/// The D unit's ALU rows.
pub(super) fn register<B: C55xBus, const P: bool>(t: &mut Table<B, P>) {
    // addition and subtraction (pp. 5-14 to 5-18, 5-459 to 5-466)
    t.on("0010010E SSSSDDDD", |x, o| {
        arith(x, dst(o), Opd::Reg(dst(o)), Opd::Reg(src(o)), false)
    });
    t.on("0010011E SSSSDDDD", |x, o| {
        arith(x, dst(o), Opd::Reg(dst(o)), Opd::Reg(src(o)), true)
    });
    t.on("0100000E kkkkDDDD", |x, o| {
        arith(x, dst(o), Opd::Reg(dst(o)), Opd::Uns(k(o)), false)
    });
    t.on("0100001E kkkkDDDD", |x, o| {
        arith(x, dst(o), Opd::Reg(dst(o)), Opd::Uns(k(o)), true)
    });
    t.on("01111011 KKKKKKKK KKKKKKKK DDDDSSSS", |x, o| {
        arith(x, dst(o), Opd::Reg(src(o)), Opd::Word(kk(o)), false)
    });
    t.on("01111100 KKKKKKKK KKKKKKKK DDDDSSSS", |x, o| {
        arith(x, dst(o), Opd::Reg(src(o)), Opd::Word(kk(o)), true)
    });
    t.on("11010110 MMMMMMMM DDDDSSSS", |x, o| {
        let w = word(x, o)?;
        arith(x, dst(o), Opd::Reg(src(o)), Opd::Word(w), false)
    });
    t.on("11010111 MMMMMMMM DDDDSSSS", |x, o| {
        let w = word(x, o)?;
        arith(x, dst(o), Opd::Reg(src(o)), Opd::Word(w), true)
    });
    t.on("11011000 MMMMMMMM DDDDSSSS", |x, o| {
        let w = word(x, o)?;
        arith(x, dst(o), Opd::Word(w), Opd::Reg(src(o)), true)
    });
    // the bitwise operations (pp. 5-73 to 5-80, 5-346 to 5-354, 5-514 to 5-522)
    t.on("0010100E SSSSDDDD", |x, o| logic_rr(x, o, Bit::And));
    t.on("0010101E SSSSDDDD", |x, o| logic_rr(x, o, Bit::Or));
    t.on("0010110E SSSSDDDD", |x, o| logic_rr(x, o, Bit::Xor));
    t.on("0001100E kkkkkkkk DDDDSSSS", |x, o| logic_k(x, o, Bit::And));
    t.on("0001101E kkkkkkkk DDDDSSSS", |x, o| logic_k(x, o, Bit::Or));
    t.on("0001110E kkkkkkkk DDDDSSSS", |x, o| logic_k(x, o, Bit::Xor));
    t.on("01111101 kkkkkkkk kkkkkkkk DDDDSSSS", |x, o| logic_k(x, o, Bit::And));
    t.on("01111110 kkkkkkkk kkkkkkkk DDDDSSSS", |x, o| logic_k(x, o, Bit::Or));
    t.on("01111111 kkkkkkkk kkkkkkkk DDDDSSSS", |x, o| logic_k(x, o, Bit::Xor));
    t.on("11011001 MMMMMMMM DDDDSSSS", |x, o| logic_smem(x, o, Bit::And));
    t.on("11011010 MMMMMMMM DDDDSSSS", |x, o| logic_smem(x, o, Bit::Or));
    t.on("11011011 MMMMMMMM DDDDSSSS", |x, o| logic_smem(x, o, Bit::Xor));
    t.on("11110100 MMMMMMMM kkkkkkkk kkkkkkkk", |x, o| logic_mem(x, o, Bit::And));
    t.on("11110101 MMMMMMMM kkkkkkkk kkkkkkkk", |x, o| logic_mem(x, o, Bit::Or));
    t.on("11110110 MMMMMMMM kkkkkkkk kkkkkkkk", |x, o| logic_mem(x, o, Bit::Xor));
    t.on("0011011E SSSSDDDD", not);
    // ADD K16, Smem (p. 5-32)
    t.on("11110111 MMMMMMMM KKKKKKKK KKKKKKKK", add_k16_smem);
    // the compares (pp. 5-135 to 5-148)
    t.on("0001001E SSSSRR00 DDDDxuxq", |x, o| cmp(x, o, Combine::Set));
    t.on("0001001E SSSSRR01 DDDD0upq", |x, o| cmp(x, o, Combine::And(false)));
    t.on("0001001E SSSSRR01 DDDD1upq", |x, o| cmp(x, o, Combine::And(true)));
    t.on("0001001E SSSSRR10 DDDD0upq", |x, o| cmp(x, o, Combine::Or(false)));
    t.on("0001001E SSSSRR10 DDDD1upq", |x, o| cmp(x, o, Combine::Or(true)));
    t.on("11110000 MMMMMMMM KKKKKKKK KKKKKKKK", |x, o| {
        cmp_smem_k16(x, o, Mode::Tc1)
    });
    t.on("11110001 MMMMMMMM KKKKKKKK KKKKKKKK", |x, o| {
        cmp_smem_k16(x, o, Mode::Tc2)
    });
    // MAX, MIN, ABS, NEG (pp. 5-219, 5-228, 5-9, 5-342)
    t.on("0010111E SSSSDDDD", |x, o| max_min(x, o, true));
    t.on("0011000E SSSSDDDD", |x, o| max_min(x, o, false));
    t.on("0011001E SSSSDDDD", abs);
    t.on("0011010E SSSSDDDD", neg);
}

// ---- fields and operands --------------------------------------------------------------------------------------------

/// The `FSSS` source register.
pub(super) fn src<B: C55xBus>(o: &Op<B>) -> Reg {
    Reg::of(o.f(b'S'))
}

/// The `FDDD` destination register.
pub(super) fn dst<B: C55xBus>(o: &Op<B>) -> Reg {
    Reg::of(o.f(b'D'))
}

/// The unsigned constant `k`.
fn k<B: C55xBus>(o: &Op<B>) -> u16 {
    o.f(b'k') as u16
}

/// The signed constant `K`, as its 16-bit pattern.
fn kk<B: C55xBus>(o: &Op<B>) -> u16 {
    o.fs(b'K') as u16
}

/// The word at the row's `Smem` operand.
pub(super) fn word<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<u16, Stop> {
    let ea = ea::smem(x, o)?;
    x.read16(ea)
}

/// An operand of a generic row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Opd {
    /// A register (an accumulator's 40 bits, or a T or AR register).
    Reg(Reg),
    /// A signed word (memory or `K16`), extended by SXMD in the D unit.
    Word(u16),
    /// An unsigned word (`k4`, `k8`, `k16`, a memory word of a bitwise operation), zero-extended.
    Uns(u16),
}

/// An operand as a 40-bit D-unit input for arithmetic.
pub(super) fn d40<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, a: Opd, sxmd: bool) -> u64 {
    match a {
        Opd::Reg(Reg::Ac(n)) => x.r().ac(n),
        Opd::Reg(r) => pat(i128::from(sx16(x, x.r().reg16(r), sxmd))),
        Opd::Word(w) => pat(i128::from(sx16(x, w, sxmd))),
        Opd::Uns(w) => u64::from(w),
    }
}

/// An operand as a 40-bit D-unit input for a bitwise operation.
fn z40<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, a: Opd) -> u64 {
    match a {
        Opd::Reg(Reg::Ac(n)) => x.r().ac(n),
        Opd::Reg(r) => u64::from(x.r().reg16(r)),
        Opd::Word(w) | Opd::Uns(w) => u64::from(w),
    }
}

/// An operand as a 16-bit A-unit input.
pub(super) fn a16<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, a: Opd) -> u16 {
    match a {
        Opd::Reg(r) => x.r().reg16(r),
        Opd::Word(w) | Opd::Uns(w) => w,
    }
}

/// Writes a T or AR register (an A-unit result); an accumulator takes the word zero-extended.
pub(super) fn set16<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, r: Reg, v: u16) {
    match r {
        Reg::Ac(n) => acc_set(x, n, u64::from(v)),
        Reg::T(n) => x.set_t(n, v),
        Reg::Ar(n) => crate::unit::a::set_ar(x, n, v),
    }
}

/// The A unit's 16-bit saturation by SATA (SPRU374G §1.3.8).
pub(super) fn au_sat(v: i32, sata: bool) -> u16 {
    if sata && v > 0x7FFF {
        0x7FFF
    } else if sata && v < -0x8000 {
        0x8000
    } else {
        v as u16
    }
}

// ---- arithmetic -----------------------------------------------------------------------------------------------------

/// `dst = a + b` or `a - b`, in the unit the destination names.
fn arith<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, d: Reg, a: Opd, b: Opd, sub: bool) -> Result<(), Stop> {
    let m = Dm::of(x);
    match d {
        Reg::Ac(n) => {
            let (pa, pb) = (d40(x, a, m.sxmd), d40(x, b, m.sxmd));
            if sub {
                dp::sub(x, n, pa, pb, false, m, Carry::Update);
            } else {
                dp::add(x, n, pa, pb, false, m, Carry::Update);
            }
        }
        _ => {
            let (va, vb) = (i32::from(a16(x, a) as i16), i32::from(a16(x, b) as i16));
            let v = if sub { va - vb } else { va + vb };
            set16(x, d, au_sat(v, m.sata));
        }
    }
    Ok(())
}

/// `ADD K16, Smem` (p. 5-32): both operands extended by SXMD and shifted to bits 31–16, added in the D-unit ALU; an
/// overflow at bit 31 sets ACOV0, CARRY is the carry at bit 31, SATD saturates the stored word; M40 plays no part.
fn add_k16_smem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let ea = ea::smem(x, o)?;
    let w = x.read16(ea)?;
    let m = Dm::of(x);
    let (a, b) = (sx16(x, w, m.sxmd) << 16, sx16(x, kk(o), m.sxmd) << 16);
    let c = dp::carry_add(x, pat(i128::from(a)), pat(i128::from(b)), false, false);
    x.set_mode(Mode::Carry, c);
    let v = i128::from(a) + i128::from(b);
    let out = if dp::fits(v, false) {
        (v >> 16) as u16
    } else {
        dp::flag_overflow(x, 0);
        match (m.satd, v < 0) {
            (true, false) => 0x7FFF,
            (true, true) => 0x8000,
            _ => (v >> 16) as u16,
        }
    };
    x.write16(ea, out)
}

// ---- the bitwise operations -----------------------------------------------------------------------------------------

/// A bitwise operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Bit {
    /// `&`.
    And,
    /// `|`.
    Or,
    /// `^`.
    Xor,
}

impl Bit {
    pub(super) const fn apply(self, a: u64, b: u64) -> u64 {
        match self {
            Bit::And => a & b,
            Bit::Or => a | b,
            Bit::Xor => a ^ b,
        }
    }
}

/// `dst = a op b`.
fn logic<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, d: Reg, a: Opd, b: Opd, f: Bit) -> Result<(), Stop> {
    match d {
        Reg::Ac(n) => {
            let v = f.apply(z40(x, a), z40(x, b));
            acc_set(x, n, v);
        }
        _ => {
            let v = f.apply(u64::from(a16(x, a)), u64::from(a16(x, b)));
            set16(x, d, v as u16);
        }
    }
    Ok(())
}

/// `op src, dst`: `dst = dst op src`.
fn logic_rr<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, f: Bit) -> Result<(), Stop> {
    logic(x, dst(o), Opd::Reg(dst(o)), Opd::Reg(src(o)), f)
}

/// `op k8, src, dst` and `op k16, src, dst`: `dst = src op k`.
fn logic_k<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, f: Bit) -> Result<(), Stop> {
    logic(x, dst(o), Opd::Reg(src(o)), Opd::Uns(k(o)), f)
}

/// `op Smem, src, dst`: `dst = src op Smem`.
fn logic_smem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, f: Bit) -> Result<(), Stop> {
    let w = word(x, o)?;
    logic(x, dst(o), Opd::Reg(src(o)), Opd::Uns(w), f)
}

/// `AND/OR/XOR k16, Smem` (p. 5-80 and OR's, XOR's): 16 bits in the A-unit ALU, the result stored back.
fn logic_mem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, f: Bit) -> Result<(), Stop> {
    let ea = ea::smem(x, o)?;
    let w = x.read16(ea)?;
    x.write16(ea, f.apply(u64::from(w), u64::from(k(o))) as u16)
}

/// `NOT [src,] dst` (p. 5-345): the 1s complement.
fn not<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    match dst(o) {
        Reg::Ac(n) => {
            let v = !z40(x, Opd::Reg(src(o)));
            acc_set(x, n, v);
        }
        d => {
            let v = !x.r().reg16(src(o));
            set16(x, d, v);
        }
    }
    Ok(())
}

// ---- the compares ---------------------------------------------------------------------------------------------------

/// How a compare's result reaches TCx.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Combine {
    /// `TCx = result` (`CMP`).
    Set,
    /// `TCx = result & TCy`, `TCy` complemented when `true` (`CMPAND`).
    And(bool),
    /// `TCx = result | TCy` (`CMPOR`).
    Or(bool),
}

/// The test-control flag a one-bit field names: 0 is TC1, 1 is TC2.
pub(super) const fn tc(bit: u32) -> Mode {
    if bit & 1 == 0 { Mode::Tc1 } else { Mode::Tc2 }
}

/// `src RELOP dst` (p. 5-137): two accumulators on 32 bits (M40 = 0) or 40 (M40 = 1 or C54CM = 1), any other pair
/// on 16 bits (an accumulator's bits 15–0) in the A unit; signed, or unsigned with `U`; RELOP `==`, `<`, `>=`, `!=`.
fn compare<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, s: Reg, d: Reg, relop: u32, uns: bool, m: Dm) -> bool {
    let (a, b): (i128, i128) = match (s, d) {
        (Reg::Ac(i), Reg::Ac(j)) => {
            let (p, q) = (x.r().ac(i), x.r().ac(j));
            match (m.m40_c54(), uns) {
                (true, false) => (val(p), val(q)),
                (true, true) => (i128::from(p), i128::from(q)),
                (false, false) => (i128::from(p as u32 as i32), i128::from(q as u32 as i32)),
                (false, true) => (i128::from(p & M32), i128::from(q & M32)),
            }
        }
        _ => {
            let (p, q) = (x.r().reg16(s), x.r().reg16(d));
            if uns {
                (i128::from(p), i128::from(q))
            } else {
                (i128::from(p as i16), i128::from(q as i16))
            }
        }
    };
    match relop & 3 {
        0 => a == b,
        1 => a < b,
        2 => a >= b,
        _ => a != b,
    }
}

/// `CMP`, `CMPAND`, `CMPOR` (pp. 5-137 to 5-148).
fn cmp<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, how: Combine) -> Result<(), Stop> {
    let m = Dm::of(x);
    let r = compare(x, src(o), dst(o), o.f(b'R'), o.f(b'u') == 1, m);
    let y = x.mode(tc(o.f(b'p')));
    let v = match how {
        Combine::Set => r,
        Combine::And(n) => r && (y != n),
        Combine::Or(n) => r || (y != n),
    };
    x.set_mode(tc(o.f(b'q')), v);
    Ok(())
}

/// `CMP Smem == K16, TCx` (p. 5-135), in the A-unit ALU.
fn cmp_smem_k16<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, t: Mode) -> Result<(), Stop> {
    let w = word(x, o)?;
    x.set_mode(t, w == kk(o));
    Ok(())
}

// ---- MAX, MIN, ABS, NEG ---------------------------------------------------------------------------------------------

/// A 40-bit pattern's value as the M40 = 0 comparisons see it: bits 31–0, signed.
const fn v32(p: u64) -> i128 {
    p as u32 as i32 as i128
}

/// `MAX [src,] dst` and `MIN [src,] dst` (pp. 5-219, 5-228): into an accumulator, the source (extended by SXMD)
/// against the destination on 32 bits (M40 = 0, signed \[S: the page says bits 31–0 without the sign; its example 1
/// reads as a 40-bit comparison, an erratum candidate\]) or 40; CARRY = 0 when the source is taken, 1 otherwise; with
/// C54CM = 1 the source against AC1 on 40 bits, the destination taking the extremum of the two. Into a T or AR
/// register, 16-bit signed, CARRY untouched. No overflow in either.
fn max_min<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, max: bool) -> Result<(), Stop> {
    let m = Dm::of(x);
    let (s, d) = (src(o), dst(o));
    match d {
        Reg::Ac(n) => {
            let sv = d40(x, Opd::Reg(s), m.sxmd);
            let other = if m.c54cm { x.r().ac(1) } else { x.r().ac(n) };
            let (a, b) = if m.m40_c54() {
                (val(sv), val(other))
            } else {
                (v32(sv), v32(other))
            };
            let take = if max { a > b } else { a < b };
            x.set_mode(Mode::Carry, !take);
            if take {
                acc_set(x, n, sv);
            } else if m.c54cm {
                acc_set(x, n, other);
            }
        }
        _ => {
            let (a, b) = (x.r().reg16(s) as i16, x.r().reg16(d) as i16);
            if (max && a > b) || (!max && a < b) {
                set16(x, d, a as u16);
            }
        }
    }
    Ok(())
}

/// `ABS [src,] dst` (p. 5-9): into an accumulator, the source negated when its sign bit (31 with M40 = 0, 39 with
/// M40 = 1 or C54CM = 1) is set, moved otherwise, through the 40-bit move's overflow and SATD saturation; CARRY = 1
/// when the stored result is 0. Into a T or AR register, 16 bits, SATA.
fn abs<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let m = Dm::of(x);
    match dst(o) {
        Reg::Ac(n) => {
            let sv = d40(x, Opd::Reg(src(o)), m.sxmd);
            let sign = if m.m40_c54() { sv >> 39 & 1 } else { sv >> 31 & 1 };
            let v = if sign == 1 { -val(sv) } else { val(sv) };
            let (p, _) = dp::checked(x, n, v, m.m40, m.satd);
            acc_set(x, n, p);
            x.set_mode(Mode::Carry, p == 0);
        }
        d => {
            let v = i32::from(x.r().reg16(src(o)) as i16);
            set16(x, d, au_sat(v.abs(), m.sata));
        }
    }
    Ok(())
}

/// `NEG [src,] dst` (p. 5-342): the 2s complement. Into an accumulator on 40 bits (the source extended by SXMD):
/// overflow and CARRY by M40 (CARRY = 1 only for a zero source), SATD. Into a T or AR register on 16 bits, SATA.
fn neg<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let m = Dm::of(x);
    match dst(o) {
        Reg::Ac(n) => {
            let sv = d40(x, Opd::Reg(src(o)), m.sxmd);
            dp::sub(x, n, 0, sv, false, m, Carry::Update);
        }
        d => {
            let v = i32::from(x.r().reg16(src(o)) as i16);
            set16(x, d, au_sat(-v, m.sata));
        }
    }
    Ok(())
}
