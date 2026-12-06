// SPDX-License-Identifier: MPL-2.0

//! The arithmetic, written plainly: every D-unit operation is computed on exact integers (`i128`) and only then
//! wrapped, checked and saturated, so each rule reads as the manual states it.
//!
//! - **Overflow** (SPRU371F §2.10.1.1, §2.10.2.9; SPRU375G §1.3.1, §1.3.6): with M40 = 0 the exact result must lie in
//!   the 32-bit signed range, with M40 = 1 in the 40-bit one [S: "detected at bit position 31/39" read as "the exact
//!   result needs more than 32/40 bits"; for operands whose guard bits extend bit 31 the two readings agree].
//! - **Saturation** (SATD): 00 7FFF FFFF / FF 8000 0000 (M40 = 0), 7F FFFF FFFF / 80 0000 0000 (M40 = 1), by the
//!   sign of the exact result.
//! - **CARRY** (§2.10.1.2): the carry out of bit 31 (M40 = 0) or 39 (M40 = 1) of the binary sum of the operands as
//!   the ALU sees them; a subtraction reports NOT borrow.
//! - **The A unit** (§2.10.4.8, SPRU375G §1.3.6.1): 16-bit, overflow at bit 15, SATA saturates to 7FFF/8000; CARRY
//!   untouched (SPRU371F §2.10.1.2 names the D-unit ALU's additions and subtractions as the ones that set it; SPRU375G
//!   p. 5-13's `T1 = T0 + *AR3+`, which shows it set, is an erratum: `sem::arith`'s A-unit addition) \[C\].

/// 40 bits.
pub const MASK40: u64 = (1 << 40) - 1;

/// `v`'s low `bits` bits, sign-extended.
#[must_use]
pub fn sx(v: u64, bits: u32) -> i64 {
    let s = 64 - bits;
    ((v << s) as i64) >> s
}

/// An exact value wrapped to 40 bits.
#[must_use]
pub fn wrap40(v: i128) -> u64 {
    (v as u64) & MASK40
}

/// The mode bits the D unit and A unit consult, as one snapshot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs)] // the manuals' names
pub struct Modes {
    pub m40: bool,
    pub satd: bool,
    pub sxmd: bool,
    pub c54cm: bool,
    pub frct: bool,
    pub rdm: bool,
    pub smul: bool,
    pub sata: bool,
    pub c16: bool,
    pub carry: bool,
}

/// A D-unit result: the 40-bit value to store and whether an overflow was detected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DRes {
    /// The 40-bit value (saturated when SATD asked for it).
    pub value: u64,
    /// An overflow was detected (the destination's ACOV is set).
    pub ovf: bool,
}

/// The saturation value for an overflow of sign `neg` under `m40`.
#[must_use]
pub fn sat_value(neg: bool, m40: bool) -> u64 {
    match (m40, neg) {
        (false, false) => 0x00_7FFF_FFFF,
        (false, true) => 0xFF_8000_0000,
        (true, false) => 0x7F_FFFF_FFFF,
        (true, true) => 0x80_0000_0000,
    }
}

/// Does `exact` overflow the accumulator range of `m40`?
#[must_use]
pub fn overflows(exact: i128, m40: bool) -> bool {
    let bits = if m40 { 39 } else { 31 };
    exact < -(1i128 << bits) || exact >= (1i128 << bits)
}

/// Checks and saturates an exact D-unit result.
#[must_use]
pub fn d_result(exact: i128, m40: bool, satd: bool) -> DRes {
    let ovf = overflows(exact, m40);
    let value = if ovf && satd {
        sat_value(exact < 0, m40)
    } else {
        wrap40(exact)
    };
    DRes { value, ovf }
}

/// The carry out of bit 31 (`m40` false) or 39 of `a + b + cin`, the operands taken as the ALU's bit patterns.
#[must_use]
pub fn carry_add(a: i128, b: i128, cin: bool, m40: bool) -> bool {
    let w = if m40 { 40 } else { 32 };
    let m = (1u128 << w) - 1;
    (((a as u128) & m) + ((b as u128) & m) + u128::from(cin)) >> w != 0
}

/// NOT borrow of `a - b - (1 - cin)` at bit 31 or 39 (`cin` = CARRY for a subtraction with borrow, else true).
#[must_use]
pub fn carry_sub(a: i128, b: i128, cin: bool, m40: bool) -> bool {
    let w = if m40 { 40 } else { 32 };
    let m = (1u128 << w) - 1;
    (((a as u128) & m) + ((!(b as u128)) & m) + u128::from(cin)) >> w != 0
}

/// A 16-bit operand extended to 40 bits by SXMD (or zero-extended when `uns`).
#[must_use]
pub fn ext16(v: u16, sxmd: bool, uns: bool) -> i128 {
    if sxmd && !uns {
        i128::from(v as i16)
    } else {
        i128::from(v)
    }
}

/// An accumulator as the D unit reads it: the 40-bit value, signed.
#[must_use]
pub fn acv(ac: u64) -> i128 {
    i128::from(sx(ac, 40))
}

/// An exact A-unit result in 16 bits: saturated by SATA when it overflows bit 15, else wrapped.
#[must_use]
pub fn a_result(exact: i32, sata: bool) -> u16 {
    let ovf = !(-0x8000..=0x7FFF).contains(&exact);
    if ovf && sata {
        if exact < 0 { 0x8000 } else { 0x7FFF }
    } else {
        exact as u16
    }
}

/// A shift count from a temporary register (SPRU375G p. 5-398): C54CM = 0 saturates the 16-bit value to -32..31 and
/// reports the saturation (the second value); C54CM = 1 takes the 6 LSBs as -32..31 and maps -32..-17 into -16..-1
/// (modulo 16).
#[must_use]
pub fn tx_count(t: u16, c54cm: bool) -> (i32, bool) {
    if c54cm {
        let n = i32::from(sx(u64::from(t & 0x3F), 6) as i8);
        (if n < -16 { n + 16 } else { n }, false)
    } else {
        let n = i32::from(t as i16);
        (n.clamp(-32, 31), !(-32..=31).contains(&n))
    }
}

/// Rounding (SPRU371F §2.10.3.6; SPRU375G §1.3.7): RDM = 0 adds 8000h; RDM = 1 adds 8000h when bits 15-0 exceed
/// 8000h, or equal it with bit 16 set. `clear` then clears bits 15-0 (C54CM = 1 keeps them for `rnd`,
/// `saturate(rnd)` and `lms`, SPRU371F p. 2-56).
#[must_use]
pub fn round(v: i128, rdm: bool, clear: bool) -> i128 {
    let low = (v as u128 & 0xFFFF) as u32;
    let add = if rdm {
        low > 0x8000 || (low == 0x8000 && (v >> 16) & 1 == 1)
    } else {
        true
    };
    let r = if add { v + 0x8000 } else { v };
    if clear { r & !0xFFFF } else { r }
}

/// A 17-bit multiplier operand from a 16-bit value: sign-extended, or zero-extended under `uns` (SPRU371F
/// §2.10.2.11: "16-bit input operands are sign extended to 17 bits, regardless of SXMD").
#[must_use]
pub fn mop16(v: u16, uns: bool) -> i128 {
    if uns { i128::from(v) } else { i128::from(v as i16) }
}

/// ACx(32-16) as a 17-bit signed multiplier operand.
#[must_use]
pub fn mop_ac(ac: u64) -> i128 {
    i128::from(sx(ac >> 16, 17))
}

/// The MAC's product (SPRU375G p. 5-420 and the multiply pages): the exact 17 x 17 product, shifted left by 1 when
/// FRCT = 1; when SMUL, FRCT and SATD are all 1 and both operands are 18000h (-2^15 as 17 bits), the product
/// saturates to 7FFF FFFFh (SPRU371F §2.10.4.9).
#[must_use]
pub fn product(a: i128, b: i128, m: &Modes) -> i128 {
    if m.smul && m.frct && m.satd && a == -0x8000 && b == -0x8000 {
        return 0x7FFF_FFFF;
    }
    let p = a * b;
    if m.frct { p << 1 } else { p }
}

/// Bit-reversed (reverse-carry) addition of two 16-bit values (SPRU375G p. 3-10, `*(ARn + T0B)`).
#[must_use]
pub fn bitrev_add(a: u16, b: u16, sub: bool) -> u16 {
    let (ra, rb) = (a.reverse_bits(), b.reverse_bits());
    let r = if sub { ra.wrapping_sub(rb) } else { ra.wrapping_add(rb) };
    r.reverse_bits()
}
