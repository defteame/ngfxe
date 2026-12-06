// SPDX-License-Identifier: MPL-2.0

//! The D unit's datapath: the mode bits one instruction sees, overflow detection and saturation, the carry, the
//! shifter, rounding and the multiplier. These are the rules every D-unit row shares, from SPRU374G §1.3 and SPRU371F
//! §2.10 \[C:doc\]; each row's page names which of them apply.
//!
//! An accumulator is a 40-bit pattern (`u64`). An operation computes its exact result as a signed integer (`i128`: a
//! 40-bit value shifted left by 31 needs 71 bits) from the operands' signed values ([`crate::regs::sext40`]) and hands
//! it to [`finish`].
//!
//! Overflow (SPRU374G §1.3.1, §1.3.6; SPRU371F §2.10.2.9): with M40 = 0 an overflow is a result outside the signed
//! 32-bit range (the 40-bit result's bits 39–31 not all equal), with M40 = 1 one outside the signed 40-bit range.
//! Where the exact result lies beyond 40 bits under M40 = 0 (only operands whose guard bits already overflowed can make
//! one), the overflow and the saturation's direction are the exact result's \[S\]; the bit rule and the exact rule
//! agree everywhere else. An overflow sets ACOVx and never clears it (SPRU371F §2.10.1.1). With SATD = 1 the result is
//! `00 7FFF FFFFh`/`FF 8000 0000h` (M40 = 0) or `7F FFFF FFFFh`/`80 0000 0000h` (M40 = 1), by the result's sign.
//!
//! Carry (SPRU371F §2.10.1.2): the carry out of bit 31 (M40 = 0) or 39 (M40 = 1) of the addition of the operands'
//! patterns; a subtraction reports the borrow's complement. Only the D-unit ALU's arithmetic and the rows that say so
//! change CARRY; an A-unit (16-bit) destination leaves it \[S: §2.10.1.2 lists the D-unit ALU only, and for `MIN`,
//! `MAX`, `ABS`, `NEG` "when the destination register is an accumulator"; SPRU374G's examples on pp. 5-19 and 5-221
//! show CARRY changed by an A-unit destination, erratum candidates in the worked examples' list\].
//!
//! Modes are read and written only through [`Exec::mode`] and [`Exec::set_mode`] ([`crate::status`]'s layout), so one
//! code serves both layouts. A mode with no known place in the Lead3's layout reads the frame's fixed value there, so
//! the arms that need it at 1 run only under [`crate::StatusLayout::Rev2`], or, for M40, where an instruction sets it
//! locally (the `40` keyword) \[U\]. The unit's tests list those modes.

use crate::bus::C55xBus;
use crate::exec::Exec;
use crate::fault::Fault;
use crate::regs::{AC_MASK, sext40};
use crate::status::Mode;

/// The low 32 bits.
pub const M32: u64 = 0xFFFF_FFFF;

/// The mode bits a D-unit instruction reads (SPRU374G §1.3), as [`Exec::mode`] sees them; a parallel pair's second
/// instruction sees the state before the pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dm {
    /// M40: 40-bit computation mode.
    pub m40: bool,
    /// SXMD: sign-extension mode.
    pub sxmd: bool,
    /// SATD: the D unit saturates.
    pub satd: bool,
    /// SATA: the A unit saturates.
    pub sata: bool,
    /// FRCT: fractional mode, products shifted left by 1.
    pub frct: bool,
    /// RDM: rounding to the nearest (1) or to the infinite (0).
    pub rdm: bool,
    /// SMUL: saturation on multiplication.
    pub smul: bool,
    /// C54CM: the C54x-compatible mode.
    pub c54cm: bool,
    /// C16: dual 16-bit arithmetic for the rows it affects, in the C54x-compatible mode.
    pub c16: bool,
    /// SST: saturation on store, in the C54x-compatible mode.
    pub sst: bool,
}

impl Dm {
    /// The modes as `x` reads them.
    pub(crate) fn of<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>) -> Dm {
        Dm {
            m40: x.mode(Mode::M40),
            sxmd: x.mode(Mode::Sxmd),
            satd: x.mode(Mode::Satd),
            sata: x.mode(Mode::Sata),
            frct: x.mode(Mode::Frct),
            rdm: x.mode(Mode::Rdm),
            smul: x.mode(Mode::Smul),
            c54cm: x.mode(Mode::C54cm),
            c16: x.mode(Mode::C16),
            sst: x.mode(Mode::Sst),
        }
    }

    /// With M40 set locally (the `40` keyword, SPRU374G Table 1-1) when `g`.
    #[must_use]
    pub const fn m40_if(self, g: bool) -> Dm {
        Dm {
            m40: self.m40 || g,
            ..self
        }
    }

    /// M40 as the rows that run "as if M40 were locally set to 1" under C54CM = 1 see it.
    #[must_use]
    pub const fn m40_c54(self) -> bool {
        self.m40 || self.c54cm
    }
}

// ---- extension ------------------------------------------------------------------------------------------------------

/// A word extended by SXMD (SPRU371F §2.10.2.11). The mutation tests' [`Fault::SignExtend`] drops the sign extension.
pub(crate) fn sx16<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, v: u16, sxmd: bool) -> i64 {
    if sxmd && !x.fault(Fault::SignExtend) {
        i64::from(v as i16)
    } else {
        i64::from(v)
    }
}

/// A long word as a signed value extended by SXMD.
pub(crate) fn sx32<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, v: u32, sxmd: bool) -> i64 {
    if sxmd && !x.fault(Fault::SignExtend) {
        i64::from(v as i32)
    } else {
        i64::from(v)
    }
}

/// A signed value as its 40-bit pattern.
pub(crate) const fn pat(v: i128) -> u64 {
    (v as u64) & AC_MASK
}

/// The signed value of a 40-bit pattern.
pub(crate) const fn val(p: u64) -> i128 {
    sext40(p) as i128
}

// ---- overflow, saturation, the result ---------------------------------------------------------------------------------

/// Whether `v` fits the signed 32-bit (M40 = 0) or 40-bit range.
pub(crate) const fn fits(v: i128, m40: bool) -> bool {
    if m40 {
        v >= -(1 << 39) && v < (1 << 39)
    } else {
        v >= -(1 << 31) && v < (1 << 31)
    }
}

/// The saturation value for an overflow in the direction of `neg` (SPRU374G §1.3.6). The mutation tests'
/// [`Fault::SatBound`] makes the 32-bit positive bound one less.
pub(crate) fn sat_bound<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, neg: bool, m40: bool) -> u64 {
    match (m40, neg) {
        (false, false) if x.fault(Fault::SatBound) => 0x00_7FFF_FFFE,
        (false, false) => 0x00_7FFF_FFFF,
        (false, true) => 0xFF_8000_0000,
        (true, false) => 0x7F_FFFF_FFFF,
        (true, true) => 0x80_0000_0000,
    }
}

/// Sets ACOVx of accumulator `n` (never clears it). The mutation tests' [`Fault::AcovIndex`] sets the neighbour's flag.
pub(crate) fn flag_overflow<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, n: u8) {
    let n = if x.fault(Fault::AcovIndex) { n ^ 1 } else { n };
    x.set_mode(Mode::acov(n), true);
}

/// Writes the exact result `v` to accumulator `n`: an overflow by M40 sets ACOVn and, with SATD, saturates; otherwise
/// the low 40 bits. Returns whether it overflowed.
pub(crate) fn finish<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, n: u8, v: i128, m40: bool, satd: bool) -> bool {
    let (p, ovf) = checked(x, n, v, m40, satd);
    super::acc_set(x, n, p);
    ovf
}

/// As [`finish`] without the write: the pattern accumulator `n` would take (ACOVn set on an overflow).
pub(crate) fn checked<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    n: u8,
    v: i128,
    m40: bool,
    satd: bool,
) -> (u64, bool) {
    if fits(v, m40) {
        return (pat(v), false);
    }
    flag_overflow(x, n);
    if satd {
        (sat_bound(x, v < 0, m40), true)
    } else {
        (pat(v), true)
    }
}

/// An intermediate result (a shift before an addition) through [`checked`] for accumulator `n`, or wrapped silently
/// with `detect` false (C54CM = 1): the pattern the next operation receives (SPRU371F §1.5.1).
pub(crate) fn stage<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    n: u8,
    v: i128,
    m40: bool,
    satd: bool,
    detect: bool,
) -> u64 {
    if detect { checked(x, n, v, m40, satd).0 } else { pat(v) }
}

// ---- the carry ------------------------------------------------------------------------------------------------------

/// The carry out of bit 31 (M40 = 0) or 39 (M40 = 1) of `a + b + cin` (SPRU371F §2.10.1.2). The mutation tests'
/// [`Fault::CarryBit`] takes it one bit up in the 32-bit mode.
pub(crate) fn carry_add<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, a: u64, b: u64, cin: bool, m40: bool) -> bool {
    let w = if m40 { AC_MASK } else { M32 };
    let s = (a & w) + (b & w) + u64::from(cin);
    if !m40 && x.fault(Fault::CarryBit) {
        return s >> 33 & 1 != 0;
    }
    s > w
}

/// The CARRY of `a - b - borrow`: the carry of `a + !b + !borrow`.
pub(crate) fn carry_sub<B: C55xBus, const P: bool>(
    x: &Exec<'_, B, P>,
    a: u64,
    b: u64,
    borrow: bool,
    m40: bool,
) -> bool {
    carry_add(x, a, !b & AC_MASK, !borrow, m40)
}

/// How an arithmetic row treats CARRY.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carry {
    /// Set on a carry, cleared otherwise.
    Update,
    /// Set on a carry, unchanged otherwise (`ADD Smem << #16`, SPRU371F §2.10.1.2).
    SetOnly,
    /// Cleared on a borrow, unchanged otherwise (`SUB Smem << #16`).
    ClearOnly,
}

/// Applies `rule` to the carry `c`.
pub(crate) fn put_carry<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, c: bool, rule: Carry) {
    match rule {
        Carry::Update => x.set_mode(Mode::Carry, c),
        Carry::SetOnly if c => x.set_mode(Mode::Carry, true),
        Carry::ClearOnly if !c => x.set_mode(Mode::Carry, false),
        _ => {}
    }
}

/// `ACn = a + b + cin` in the D-unit ALU: CARRY by `rule`, overflow and saturation by M40 and SATD.
pub(crate) fn add<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    n: u8,
    a: u64,
    b: u64,
    cin: bool,
    m: Dm,
    rule: Carry,
) {
    let c = carry_add(x, a, b, cin, m.m40);
    put_carry(x, c, rule);
    finish(x, n, val(a) + val(b) + i128::from(cin), m.m40, m.satd);
}

/// `ACn = a - b - borrow` in the D-unit ALU.
pub(crate) fn sub<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    n: u8,
    a: u64,
    b: u64,
    borrow: bool,
    m: Dm,
    rule: Carry,
) {
    let c = carry_sub(x, a, b, borrow, m.m40);
    put_carry(x, c, rule);
    finish(x, n, val(a) - val(b) - i128::from(borrow), m.m40, m.satd);
}

// ---- the shifter ----------------------------------------------------------------------------------------------------

/// A shifter output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shifted {
    /// The exact result.
    pub(crate) v: i128,
    /// The last bit shifted out (0 for a shift by 0).
    pub(crate) out: bool,
}

/// The signed shift of the 40-bit pattern `v` by `n` (positive: left), SPRU374G p. 5-423 and §1.3.6.1 \[C:doc\]:
///
/// - with M40 = 0 the guard bits of the input are replaced by 0 (SXMD = 0) or by bit 31 (SXMD = 1);
/// - to the left, 0 enters at bit 0 and the last bit out is taken at bit 31 (M40 = 0) or 39 (M40 = 1);
/// - to the right, bit 39 is extended by SXMD (a logical shift when SXMD = 0) and the last bit out is taken at bit 0;
/// - a shift by 0 reports 0 as the bit out ("the CARRY status bit is cleared", §1.3.3).
///
/// Under C54CM = 1 the caller passes `m40` true.
pub(crate) fn sfts(v: u64, n: i32, m40: bool, sxmd: bool) -> Shifted {
    let input = if m40 {
        v & AC_MASK
    } else if sxmd && v & (1 << 31) != 0 {
        (v & M32) | 0xFF_0000_0000
    } else {
        v & M32
    };
    let width: u32 = if m40 { 40 } else { 32 };
    if n == 0 {
        return Shifted {
            v: val(input),
            out: false,
        };
    }
    if n > 0 {
        let n = n.unsigned_abs().min(64);
        return Shifted {
            v: val(input) << n,
            out: n <= width && input >> (width - n) & 1 != 0,
        };
    }
    let k = n.unsigned_abs().min(40);
    Shifted {
        v: if sxmd { val(input) >> k } else { i128::from(input >> k) },
        out: input >> (k - 1) & 1 != 0,
    }
}

/// The logical shift of the 40-bit pattern `v` by `n` (SPRU374G §1.3.6.2): with M40 = 0 on bits 31–0, the guard bits
/// cleared; with M40 = 1 on all 40 bits; 0 enters on either side. Returns the pattern and the last bit out (0 for a
/// shift by 0).
pub(crate) fn sftl(v: u64, n: i32, m40: bool) -> (u64, bool) {
    let (w, mask): (u32, u64) = if m40 { (40, AC_MASK) } else { (32, M32) };
    let v = v & mask;
    if n == 0 {
        return (v, false);
    }
    let k = n.unsigned_abs().min(w);
    if n > 0 {
        ((v << k) & mask, v >> (w - k) & 1 != 0)
    } else {
        (v >> k, v >> (k - 1) & 1 != 0)
    }
}

/// A shift count held in a temporary register (SPRU374G p. 5-424): outside −32…+31 it saturates to the bound, flagged
/// `true`; with C54CM = 1 its six low bits are the count, −32…−17 taken modulo 16 to −16…−1, never flagged. The
/// mutation tests' [`Fault::ShiftCount`] takes the six low bits in the native mode too.
pub(crate) fn tx_count<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, t: u16, c54cm: bool) -> (i32, bool) {
    if c54cm || x.fault(Fault::ShiftCount) {
        let n = i32::from((t as i16) << 10 >> 10);
        let n = if c54cm && n <= -17 { n + 16 } else { n };
        return (n, false);
    }
    match t as i16 {
        c @ -32..=31 => (i32::from(c), false),
        c if c > 31 => (31, true),
        _ => (-32, true),
    }
}

// ---- rounding -------------------------------------------------------------------------------------------------------

/// The addition of rounding (the `R`/`rnd` keyword; SPRU374G §1.3.7, SPRU371F §2.10.3.6) \[C:doc\]: RDM = 0 adds
/// `8000h` (to the infinite); RDM = 1 rounds to the nearest, a tie (`bits 15–0 == 8000h`) to the even value of bits
/// 31–16. The mutation tests' [`Fault::RoundConst`] adds `7FFFh`.
pub(crate) fn round_add<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, v: i128, rdm: bool) -> i128 {
    let half: i128 = if x.fault(Fault::RoundConst) { 0x7FFF } else { 0x8000 };
    let low = v & 0xFFFF;
    let add = if !rdm {
        true
    } else if low == 0x8000 {
        v & 0x1_0000 != 0
    } else {
        low > 0x8000
    };
    if add { v + half } else { v }
}

/// Bits 15–0, which a rounding clears.
pub(crate) const CLEAR: u64 = !0xFFFF;

/// [`finish`] for a result `v` the `R` keyword may round (`rnd`): the rounding's addition, the overflow and SATD's
/// saturation, then, with `clear`, bits 15–0 cleared (SPRU374G p. 5-414, `SATR`'s example: the saturated
/// `00 7FFF FFFFh` stored as `00 7FFF 0000h`). Every rounding clears them but `ROUND`, `SAT R` and `LMS` under
/// C54CM = 1 (SPRU371F §2.10.3.6).
pub(crate) fn finish_r<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    n: u8,
    v: i128,
    m40: bool,
    satd: bool,
    rnd: Option<bool>,
    clear: bool,
) {
    let v = match rnd {
        Some(rdm) => round_add(x, v, rdm),
        None => v,
    };
    let (p, _) = checked(x, n, v, m40, satd);
    let p = if rnd.is_some() && clear { p & CLEAR } else { p };
    super::acc_set(x, n, p);
}

// ---- the multiplier -------------------------------------------------------------------------------------------------

/// Bits 32–16 of an accumulator as a signed 17-bit multiplier input (SPRU374G p. 5-162: `ACx(32–16)`).
pub(crate) const fn hi17(acc: u64) -> i64 {
    (((acc >> 16) as i64) << 47) >> 47
}

/// A 16-bit multiplier input extended to 17 bits: sign-extended whatever SXMD (SPRU371F §2.10.2.11), zero-extended
/// with `uns` (SPRU374G p. 5-172).
pub(crate) const fn in17(v: u16, uns: bool) -> i64 {
    if uns { v as i64 } else { v as i16 as i64 }
}

/// Two results of one instruction into one accumulator (a dual MAC's `ACx` and `ACy`, `FIRSADD`/`FIRSSUB`, `LMS`,
/// `SQDST`, `ABDST`, the `:: MOV Ymem << #16` MACs, `MAXDIFF`'s extremum and difference) stop the core. The pages give
/// no result for it \[U\]: SPRU374G §2.2 makes one register written twice in a phase illegal for a parallel pair and
/// says nothing of one instruction. The rows check after reading their operands, so an operand's stop comes first, as
/// the read phase comes before the write.
///
/// # Errors
/// [`crate::stop::Stop::Invalid`] when `a` and `b` name one accumulator.
pub(crate) fn two_results(a: u8, b: u8) -> Result<(), crate::stop::Stop> {
    if a & 3 == b & 3 {
        return Err(crate::stop::Stop::Invalid(
            "one accumulator for two results of one instruction [U]",
        ));
    }
    Ok(())
}

/// The multiplier (SPRU374G pp. 5-162 ff.): the exact 17 × 17-bit product, shifted left by 1 with FRCT = 1. With
/// SMUL = 1, FRCT = 1 and SATD = 1 the product of `18000h × 18000h` saturates to `7FFF FFFFh` (§1.3.10: before the
/// accumulation), reported by no flag \[S: the manuals name no flag for it\]. The product is not cut to 32 bits: the
/// signed 17-bit inputs make up to 34 bits, which the 40-bit adder takes whole \[S: "the 32-bit result" of the pages is
/// the signed 16-bit case\]. Operands within 32 bits (the 17-bit inputs always are) multiply in 64 bits: the same
/// product, without the 128-bit library multiply a wasm build calls for `i128`.
pub(crate) const fn mpy(a: i64, b: i64, m: Dm) -> i128 {
    if m.smul && m.frct && m.satd && a == -0x8000 && b == -0x8000 {
        return 0x7FFF_FFFF;
    }
    let p = if a as i32 as i64 == a && b as i32 as i64 == b {
        (a * b) as i128
    } else {
        (a as i128) * (b as i128)
    };
    if m.frct { p << 1 } else { p }
}

#[cfg(test)]
mod tests {
    use super::{Dm, mpy};

    /// The multiplier's 64-bit path gives the 128-bit product at the edges of 32 bits and past them, with FRCT clear
    /// and set.
    #[test]
    fn the_product_is_the_wide_one() {
        let edges = [
            0i64,
            1,
            -1,
            0x8000,
            -0x8000,
            0x1_0000,
            -0x1_0000,
            i64::from(i32::MAX),
            i64::from(i32::MIN),
            i64::from(i32::MAX) + 1,
            i64::from(i32::MIN) - 1,
            i64::MAX,
            i64::MIN,
        ];
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x as i64) >> (x % 64)
        };
        let mut pairs: alloc::vec::Vec<(i64, i64)> = edges.iter().flat_map(|&a| edges.map(|b| (a, b))).collect();
        for _ in 0..50_000 {
            pairs.push((next(), next()));
        }
        for frct in [false, true] {
            let m = Dm {
                m40: false,
                sxmd: true,
                satd: false,
                sata: false,
                frct,
                rdm: false,
                smul: false,
                c54cm: false,
                c16: false,
                sst: false,
            };
            for &(a, b) in &pairs {
                let p = (a as i128) * (b as i128);
                assert_eq!(mpy(a, b, m), if frct { p << 1 } else { p }, "{a} x {b}");
            }
        }
    }
}
