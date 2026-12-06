// SPDX-License-Identifier: MPL-2.0

//! The C runtime's number syntax: `strtoul`, `strtoull`, `strtol`, `strtod` and `sscanf`'s `%x` and `%u`, as MSVC
//! 19.51's runtime (the UCRT) accepts and refuses them. Numbers that must read as the reference implementation read
//! them (`docs/architecture/overview.md#the-reference-implementation`) go through here: the runner's options
//! (`ngfxe-emu-spec` re-exports this module), the script languages and the RTC file (`ngfxe-host`).
//!
//! Measured 2026-09-24 against the reference implementation's runtime; the tests hold the values \[C\]:
//!
//! - leading white space (the C library's `isspace`: space, `\t`, `\n`, `\v`, `\f`, `\r`) and one sign are skipped;
//! - base 0 reads `0x`/`0X` then hex, a leading `0` as octal, else decimal. A `0x` with no hex digit after it is no
//!   number: the end stays at the start of the string (`--adc 5=0x` is "a missing value", not 0), where an ISO C
//!   `strtoul` reads the `0` and stops at the `x`;
//! - `unsigned long` and `long` are 32 bits (LLP64);
//! - on overflow `strtoul` and `strtoull` return their maximum and do not apply a `-` (`--adc -4294967296=5` is
//!   channel `0xFFFFFFFF`); without overflow a `-` negates in the unsigned type (`-4294967295` is 1);
//! - `strtol` clamps an overflow to the limit of its sign;
//! - `sscanf("%x")` into an `unsigned int` saturates the magnitude at 32 bits, then applies a `-` (`-fffffffff` →
//!   `0x00000001`), needs a hex digit after a `0x` prefix (`0x` alone fails) and needs a digit (a lone sign fails);
//!   `%u` the same in decimal;
//! - `strtod` reads C99's forms (decimal with an exponent, hexadecimal with a binary exponent such as `0x1p5` or
//!   `0x.8`, `inf`/`infinity`, `nan` and `nan(chars)`, case-insensitive); a `1e` or `1e+` stops before the `e`.
//!
//! Every function returns what the runtime's function returns and how many bytes its end pointer moved (0: no
//! conversion); [`strtoull_checked`] adds the overflow `strtoull` reports in `errno` (`ERANGE`).
//!
//! A hexadecimal float with a subnormal result is rounded once, as the UCRT rounds it: a reader that rounds twice
//! differs on 1,533 of 12,000,105 generated spellings (measured 2026-10-10, ucrtbase 10.0.26100.9444). The RTC file's
//! reader keeps the ISO C reading of a bare `0x` (`ngfxe_host::rtc`).

// The scanners index a slice within its length plus the two bytes a prefix looks ahead (read through `at`), and build
// a double's bits from bounded counts, as the runtime's own code does.
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

/// The C library's `isspace` in the "C" locale.
#[must_use]
pub const fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

const fn digit(c: u8, base: u32) -> Option<u32> {
    let d = match c {
        b'0'..=b'9' => (c - b'0') as u32,
        b'a'..=b'z' => (c - b'a') as u32 + 10,
        b'A'..=b'Z' => (c - b'A') as u32 + 10,
        _ => return None,
    };
    if d < base { Some(d) } else { None }
}

/// The byte at `i`, or NUL past the end (the runtime reads the string's terminator).
fn at(s: &[u8], i: usize) -> u8 {
    s.get(i).copied().unwrap_or(0)
}

/// What the integer scanners share: white space, the sign, the base's prefix, the digits.
struct Digits {
    neg: bool,
    /// The magnitude, saturated at `u64::MAX`.
    mag: u64,
    /// The magnitude passed `u64::MAX` (or the caller's limit, checked by the caller).
    overflow_u64: bool,
    /// Where the digits end.
    end: usize,
    /// Whether any digit was read.
    any: bool,
}

/// The UCRT's `strtox` front half: white space, sign, prefix (base 0 or 16), digits.
fn scan(s: &[u8], base: u32) -> Digits {
    let mut i = 0usize;
    while is_space(at(s, i)) {
        i += 1;
    }
    let mut neg = false;
    if matches!(at(s, i), b'+' | b'-') {
        neg = at(s, i) == b'-';
        i += 1;
    }
    let mut base = base;
    if (base == 0 || base == 16) && at(s, i) == b'0' && (at(s, i + 1) | 0x20) == b'x' {
        // The prefix is consumed whole: with no hex digit after it there is no number (measured).
        base = 16;
        i += 2;
    } else if base == 0 {
        base = if at(s, i) == b'0' { 8 } else { 10 };
    }
    let start = i;
    let mut mag = 0u64;
    let mut overflow_u64 = false;
    while let Some(d) = digit(at(s, i), base) {
        match mag
            .checked_mul(u64::from(base))
            .and_then(|m| m.checked_add(u64::from(d)))
        {
            Some(m) => mag = m,
            None => {
                overflow_u64 = true;
                mag = u64::MAX;
            }
        }
        i += 1;
    }
    Digits {
        neg,
        mag,
        overflow_u64,
        end: i,
        any: i > start,
    }
}

/// `strtoul(s, &end, base)` with a 32-bit `unsigned long`.
#[must_use]
pub fn strtoul(s: &[u8], base: u32) -> (u32, usize) {
    let d = scan(s, base);
    if !d.any {
        return (0, 0);
    }
    if d.overflow_u64 || d.mag > u64::from(u32::MAX) {
        return (u32::MAX, d.end);
    }
    let v = d.mag as u32;
    (if d.neg { v.wrapping_neg() } else { v }, d.end)
}

/// `strtoull(s, &end, base)`.
#[must_use]
pub fn strtoull(s: &[u8], base: u32) -> (u64, usize) {
    let (v, n, _) = strtoull_checked(s, base);
    (v, n)
}

/// `strtoull(s, &end, base)` and whether it set `errno` to `ERANGE`: the value, the bytes read and the overflow (the
/// value then `u64::MAX`, a `-` not applied).
#[must_use]
pub fn strtoull_checked(s: &[u8], base: u32) -> (u64, usize, bool) {
    let d = scan(s, base);
    if !d.any {
        return (0, 0, false);
    }
    if d.overflow_u64 {
        return (u64::MAX, d.end, true);
    }
    (if d.neg { d.mag.wrapping_neg() } else { d.mag }, d.end, false)
}

/// `strtol(s, &end, base)` with a 32-bit `long`.
#[must_use]
pub fn strtol(s: &[u8], base: u32) -> (i32, usize) {
    let d = scan(s, base);
    if !d.any {
        return (0, 0);
    }
    let limit = if d.neg { 1u64 << 31 } else { (1u64 << 31) - 1 };
    if d.overflow_u64 || d.mag > limit {
        return (if d.neg { i32::MIN } else { i32::MAX }, d.end);
    }
    let v = d.mag as i64;
    ((if d.neg { -v } else { v }) as i32, d.end)
}

/// `sscanf`'s `%x` (or `%u` when `base` is 10) into an `unsigned int` at the start of `s`: the value and the bytes
/// consumed, or `None` on a matching failure.
#[must_use]
pub fn scan_unsigned(s: &[u8], base: u32) -> Option<(u32, usize)> {
    let mut i = 0usize;
    while is_space(at(s, i)) {
        i += 1;
    }
    let mut neg = false;
    if matches!(at(s, i), b'+' | b'-') {
        neg = at(s, i) == b'-';
        i += 1;
    }
    if base == 16 && at(s, i) == b'0' && (at(s, i + 1) | 0x20) == b'x' {
        i += 2;
    }
    let start = i;
    let mut mag = 0u32;
    while let Some(d) = digit(at(s, i), base) {
        mag = mag.checked_mul(base).and_then(|m| m.checked_add(d)).unwrap_or(u32::MAX);
        i += 1;
    }
    if i == start {
        return None;
    }
    Some((if neg { mag.wrapping_neg() } else { mag }, i))
}

/// `strtod(s, &end)`: the value and the bytes consumed (0: no conversion).
#[must_use]
pub fn strtod(s: &[u8]) -> (f64, usize) {
    let mut i = 0usize;
    while is_space(at(s, i)) {
        i += 1;
    }
    let mut neg = false;
    if matches!(at(s, i), b'+' | b'-') {
        neg = at(s, i) == b'-';
        i += 1;
    }
    let signed = |v: f64| if neg { -v } else { v };
    let rest = &s[i.min(s.len())..];
    if let Some(n) = word(rest, b"infinity").or_else(|| word(rest, b"inf")) {
        return (signed(f64::INFINITY), i + n);
    }
    if let Some(n) = word(rest, b"nan") {
        let mut j = n;
        if at(rest, j) == b'(' {
            let mut k = j + 1;
            while at(rest, k).is_ascii_alphanumeric() || at(rest, k) == b'_' {
                k += 1;
            }
            if at(rest, k) == b')' {
                j = k + 1;
            }
        }
        return (signed(f64::NAN), i + j);
    }
    if at(s, i) == b'0'
        && (at(s, i + 1) | 0x20) == b'x'
        && let Some((v, n)) = hex_float(&s[i + 2..])
    {
        return (signed(v), i + 2 + n);
    }
    match decimal(&s[i.min(s.len())..]) {
        Some((v, n)) => (signed(v), i + n),
        None => (0.0, 0),
    }
}

/// `word` at the start of `s`, case-insensitive: its length.
fn word(s: &[u8], word: &[u8]) -> Option<usize> {
    let head = s.get(..word.len())?;
    head.eq_ignore_ascii_case(word).then_some(word.len())
}

/// A decimal floating constant at the start of `s`: digits, an optional fraction, an optional exponent (read only
/// when a digit follows its sign). Rust's parser rounds correctly, as the UCRT's does.
fn decimal(s: &[u8]) -> Option<(f64, usize)> {
    let mut i = 0usize;
    let mut mant = 0usize;
    while at(s, i).is_ascii_digit() {
        i += 1;
        mant += 1;
    }
    if at(s, i) == b'.' {
        i += 1;
        while at(s, i).is_ascii_digit() {
            i += 1;
            mant += 1;
        }
    }
    if mant == 0 {
        return None;
    }
    let mut end = i;
    if (at(s, i) | 0x20) == b'e' {
        let mut j = i + 1;
        if matches!(at(s, j), b'+' | b'-') {
            j += 1;
        }
        if at(s, j).is_ascii_digit() {
            while at(s, j).is_ascii_digit() {
                j += 1;
            }
            end = j;
        }
    }
    let text = core::str::from_utf8(&s[..end]).ok()?;
    // Rust takes "5." and ".5" as `strtod` does; an exponent too large for i32 makes it infinity or zero, as there.
    let v = text.parse::<f64>().ok().or_else(|| huge_exponent(text))?;
    Some((v, end))
}

/// Rust's parser refuses an exponent beyond its range; `strtod` saturates to infinity or zero.
fn huge_exponent(text: &str) -> Option<f64> {
    let (m, e) = text.split_once(['e', 'E'])?;
    let mantissa_zero = m.bytes().all(|b| b == b'0' || b == b'.');
    if mantissa_zero {
        return Some(0.0);
    }
    Some(if e.starts_with('-') { 0.0 } else { f64::INFINITY })
}

/// A hexadecimal floating constant after its `0x`: hex digits, an optional fraction, an optional binary exponent;
/// rounded to nearest, ties to even, with subnormals, exactly.
fn hex_float(s: &[u8]) -> Option<(f64, usize)> {
    /// One hex digit into `m`: kept while `m` has room (60 bits), else folded into the sticky bit.
    fn push(d: u32, frac: bool, m: &mut u64, exp2: &mut i64, sticky: &mut bool) {
        if *m >> 60 == 0 {
            *m = (*m << 4) | u64::from(d);
            if frac {
                *exp2 -= 4;
            }
        } else {
            *sticky |= d != 0;
            if !frac {
                *exp2 += 4;
            }
        }
    }
    let mut i = 0usize;
    let mut m: u64 = 0;
    let mut exp2: i64 = 0; // value = m × 2^exp2 (+ sticky)
    let mut sticky = false;
    let mut digits = 0usize;
    while let Some(d) = digit(at(s, i), 16) {
        push(d, false, &mut m, &mut exp2, &mut sticky);
        i += 1;
        digits += 1;
    }
    if at(s, i) == b'.' {
        let mut j = i + 1;
        let mut frac_digits = 0usize;
        while let Some(d) = digit(at(s, j), 16) {
            push(d, true, &mut m, &mut exp2, &mut sticky);
            j += 1;
            frac_digits += 1;
        }
        if digits + frac_digits > 0 {
            i = j;
            digits += frac_digits;
        }
    }
    if digits == 0 {
        return None;
    }
    let mut end = i;
    if (at(s, i) | 0x20) == b'p' {
        let mut j = i + 1;
        let mut eneg = false;
        if matches!(at(s, j), b'+' | b'-') {
            eneg = at(s, j) == b'-';
            j += 1;
        }
        if at(s, j).is_ascii_digit() {
            let mut e: i64 = 0;
            while at(s, j).is_ascii_digit() {
                e = (e * 10 + i64::from(at(s, j) - b'0')).min(1 << 40);
                j += 1;
            }
            exp2 += if eneg { -e } else { e };
            end = j;
        }
    }
    Some((compose(m, exp2, sticky), end))
}

/// `m × 2^exp2` (with `sticky` set when nonzero bits below `m` were dropped), rounded to an `f64`.
fn compose(m: u64, exp2: i64, sticky: bool) -> f64 {
    if m == 0 {
        return 0.0;
    }
    let bits = 64 - i64::from(m.leading_zeros());
    let top = exp2 + bits - 1; // the leading bit's binary exponent
    if top > 1023 {
        return f64::INFINITY;
    }
    // The quantum: 2^(top-52) for a normal result, 2^-1074 for a subnormal one. Sticky bits exist only when `m`
    // holds more than 60 bits, so then the shift is positive and they sit below the rounding bit.
    let q = (top - 52).max(-1074);
    let shift = q - exp2; // how far m must move right to be counted in quanta; >= -52
    let (mut n, round_up) = if shift <= 0 {
        (m << (-shift), false)
    } else if shift > 64 {
        (0u64, false) // below half the smallest subnormal, even with the sticky bits
    } else if shift == 64 {
        // all 64 bits of `m` sit below the smallest subnormal, whose half is `m`'s top bit: above the half is one
        // quantum, the half itself a tie to even, zero
        (0u64, m > 1 << 63 || (m == 1 << 63 && sticky))
    } else {
        let kept = m >> shift;
        let rem = m & ((1u64 << shift) - 1);
        let half = 1u64 << (shift - 1);
        let above = rem > half || (rem == half && (sticky || kept & 1 == 1));
        (kept, above)
    };
    if round_up {
        n += 1;
    }
    // n counts quanta of 2^q; n < 2^54 here.
    let mut e = q;
    if n >= 1 << 53 {
        n >>= 1;
        e += 1;
    }
    if n >= 1 << 52 {
        // normal: biased exponent of the leading bit
        let biased = e + 52 + 1023;
        if biased >= 2047 {
            return f64::INFINITY;
        }
        f64::from_bits(((biased as u64) << 52) | (n & ((1u64 << 52) - 1)))
    } else {
        // subnormal (e == -1074): the bits are the count
        f64::from_bits(n)
    }
}

/// A C `(u32)d` as MSVC's x64 code computes it: `cvttsd2si` to 64 bits, the low 32 kept; NaN and anything out of the
/// 64-bit signed range give 0 (`--battery nan` is a cell at 0.0 %, measured 2026-09-24).
#[must_use]
pub fn f64_to_u32_msvc(d: f64) -> u32 {
    // [-2^63, 2^63): what cvttsd2si converts; both ends are exact doubles
    if d.is_nan() || !((i64::MIN as f64)..-(i64::MIN as f64)).contains(&d) {
        return 0;
    }
    // the cast truncates toward zero, as `cvttsd2si` does
    (d as i64) as u32
}

/// A C `(u64)d` as MSVC's x64 code (`/O2`) computes it: truncation for a value that fits; 2⁶³ (the conversion's
/// indefinite integer) for NaN, infinity and 2⁶⁴ and above. Measured 2026-09-24 with a `wait` of each through the
/// reference implementation's scenario parser: NaN, infinity, `2e19`, `1e30`, `1.7976931348623157e308` and
/// `18446744073709551615` (a double of 2⁶⁴) give 9,223,372,036,854,775,808 steps; `18446744073709549568` (the
/// largest double below 2⁶⁴), `1e19` and `9223372036854775808` convert exactly. A negative value gives 2⁶³ too \[S\]
/// (unmeasured: no caller passes one).
#[must_use]
pub fn f64_to_u64_msvc(d: f64) -> u64 {
    if d.is_nan() || !(0.0..18_446_744_073_709_551_616.0).contains(&d) {
        return 1 << 63;
    }
    // the cast truncates toward zero
    d as u64
}

/// A script's step count (a `.scn` or FBUS script's): `strtod`, a negative refused (NaN passes), one `K`/`M`/`G`
/// suffix in either case scaling the double, then `(u64)(v + 0.5)` ([`f64_to_u64_msvc`]: C leaves the conversion of
/// a value that does not fit undefined; MSVC x64's was measured). The count and the bytes consumed, `None` when there
/// is no count.
#[must_use]
pub fn steps_prefix(s: &[u8]) -> Option<(u64, usize)> {
    let (mut v, mut n) = strtod(s);
    if n == 0 || v < 0.0 {
        return None;
    }
    match s.get(n) {
        Some(b'K' | b'k') => {
            v *= 1e3;
            n += 1;
        }
        Some(b'M' | b'm') => {
            v *= 1e6;
            n += 1;
        }
        Some(b'G' | b'g') => {
            v *= 1e9;
            n += 1;
        }
        _ => {}
    }
    Some((f64_to_u64_msvc(v + 0.5), n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strtoul_edges_as_measured() {
        assert_eq!(strtoul(b"0x", 0), (0, 0), "0x with no digit is no number");
        assert_eq!(strtoul(b"0xg", 0), (0, 0));
        assert_eq!(strtoul(b"08", 0), (0, 1), "octal stops at 8");
        assert_eq!(strtoul(b"010", 0), (8, 3));
        assert_eq!(strtoul(b"-4294967295", 0), (1, 11));
        assert_eq!(
            strtoul(b"-4294967296", 0),
            (u32::MAX, 11),
            "overflow: the maximum, no negation"
        );
        assert_eq!(strtoul(b" \t12=", 0), (12, 4));
        assert_eq!(strtoul(b"- 5", 0), (0, 0));
        assert_eq!(strtoul(b"0X0d", 0), (13, 4));
        assert_eq!(strtoul(b"ff", 16), (255, 2));
        assert_eq!(strtoul(b"0xff", 16), (255, 4));
        assert_eq!(strtoul(b"0x", 16), (0, 0));
        assert_eq!(strtoul(b"0x5", 10), (0, 1), "base 10 stops at the x");
    }

    #[test]
    fn strtoull_and_strtol() {
        assert_eq!(strtoull(b"-18446744073709551615", 0), (1, 21));
        assert_eq!(strtoull(b"0xFFFFFFFFFFFFFFFFF", 0), (u64::MAX, 19));
        assert_eq!(strtoull(b"-1", 0), (u64::MAX, 2));
        assert_eq!(strtol(b"-62", 0), (-62, 3));
        assert_eq!(strtol(b"99999999999", 0), (i32::MAX, 11));
        assert_eq!(strtol(b"-99999999999", 0), (i32::MIN, 12));
        assert_eq!(strtol(b"-2147483648", 0), (i32::MIN, 11));
        assert_eq!(strtol(b"0x10", 0), (16, 4));
    }

    #[test]
    fn scanf_hex_as_measured() {
        assert_eq!(scan_unsigned(b"89:", 16), Some((0x89, 2)));
        assert_eq!(scan_unsigned(b"fffffffff", 16), Some((u32::MAX, 9)));
        assert_eq!(scan_unsigned(b"-1", 16), Some((u32::MAX, 2)));
        assert_eq!(scan_unsigned(b"-fffffffff", 16), Some((1, 10)), "saturate, then negate");
        assert_eq!(scan_unsigned(b"0x", 16), None);
        assert_eq!(scan_unsigned(b"0x 5", 16), None);
        assert_eq!(scan_unsigned(b"-", 16), None);
        assert_eq!(scan_unsigned(b" 0x89", 16), Some((0x89, 5)));
        assert_eq!(scan_unsigned(b"00x5", 16), Some((0, 2)));
        assert_eq!(scan_unsigned(b"255.", 10), Some((255, 3)));
    }

    #[test]
    fn strtod_forms() {
        let v = |s: &str| strtod(s.as_bytes());
        assert_eq!(v("50"), (50.0, 2));
        assert_eq!(v(" 50"), (50.0, 3));
        assert_eq!(v("0x32"), (50.0, 4));
        assert_eq!(v("0x1p5"), (32.0, 5));
        assert_eq!(v("0x.8"), (0.5, 4));
        assert_eq!(v("1e2"), (100.0, 3));
        assert_eq!(v("1e"), (1.0, 1));
        assert_eq!(v("1e+"), (1.0, 1));
        assert_eq!(v(".5"), (0.5, 2));
        assert_eq!(v("5."), (5.0, 2));
        assert_eq!(v("0x"), (0.0, 1), "the 0, then the x stops it");
        assert!(v("nan").0.is_nan() && v("nan").1 == 3);
        assert_eq!(v("nan(123)").1, 8);
        assert_eq!(v("nan()").1, 5);
        assert_eq!(v("nanx").1, 3);
        assert_eq!(v("infinity"), (f64::INFINITY, 8));
        assert_eq!(v("-inf"), (f64::NEG_INFINITY, 4));
        assert_eq!(v("in"), (0.0, 0));
        assert_eq!(v("1e400"), (f64::INFINITY, 5));
        assert_eq!(v("1e-400"), (0.0, 6));
        assert_eq!(v("0x1p-1074"), (f64::from_bits(1), 9));
        assert_eq!(v("0x1p-1075"), (0.0, 9), "a tie rounds to even: zero");
        assert_eq!(v("0x3p-1076"), (f64::from_bits(1), 9));
        // a 64-bit mantissa whose top bit is half the smallest subnormal (measured 2026-10-10 against the UCRT's
        // `strtod`, ucrtbase 10.0.26100: above the half is the smallest subnormal, the half itself and below are zero)
        assert_eq!(v("0x8000000000000000p-1138"), (0.0, 24), "the half: a tie to even");
        assert_eq!(v("0x8000000000000001p-1138"), (f64::from_bits(1), 24));
        assert_eq!(
            v("0x80000000000000001p-1142"),
            (f64::from_bits(1), 25),
            "a bit past the 64th breaks the tie"
        );
        assert_eq!(v("0x80000000000000000p-1142"), (0.0, 25));
        assert_eq!(v("0xffffffffffffffffp-1138"), (f64::from_bits(1), 24));
        assert_eq!(v("0xffffffffffffffffp-1139"), (0.0, 24), "below the half");
        assert_eq!(v("0xEAB06BEB6d5f7f99F5P-1146"), (f64::from_bits(1), 26));
        assert_eq!(v("-0x8000000000000001p-1138"), (-f64::from_bits(1), 25));
        // a subnormal result is rounded once, from every digit read (measured the same day)
        assert_eq!(
            v("0x9927279Edd58e9efp-1086"),
            (f64::from_bits(0x0009_9272_79ED_D58F), 24)
        );
        assert_eq!(
            v("0X40eFFAc.C3f69cB6bcdE6dd0p-1049"),
            (f64::from_bits(0x0008_1DFF_5987_ED39), 32)
        );
        assert_eq!(
            v("-0xaFEeC0f039a793.F0p-1079"),
            (-f64::from_bits(0x0005_7F76_0781_CD3D), 26)
        );
        assert_eq!(v("0x1.fffffffffffff8p0"), (2.0, 20), "a tie rounds to even: up");
        assert_eq!(v("0x1.fffffffffffff7p0"), (f64::from_bits(0x3FFF_FFFF_FFFF_FFFF), 20));
        assert_eq!(v("0x1p1024"), (f64::INFINITY, 8));
        assert_eq!(v("0x1.8p1"), (3.0, 7));
        assert_eq!(v("0x123456789abcdef01p0").0, 0x1_2345_6789_ABCD_EF01_u128 as f64);
        assert_eq!(v("0x123456789abcdef08p0").0, 0x1_2345_6789_ABCD_EF08_u128 as f64);
        assert_eq!(
            v("0x1234567890abcdef1234p-8").0,
            0x1234_5678_90AB_CDEF_1234_u128 as f64 / 256.0
        );
    }

    #[test]
    fn float_to_int_as_msvc() {
        assert_eq!(f64_to_u32_msvc(f64::NAN), 0);
        assert_eq!(f64_to_u32_msvc(500.5), 500);
        assert_eq!(f64_to_u32_msvc(-0.0), 0);
        assert_eq!(f64_to_u64_msvc(5e6 + 0.5), 5_000_000);
        assert_eq!(f64_to_u64_msvc(f64::INFINITY), 1 << 63);
    }

    // The script languages' vectors: what a `.scn` script's numbers read as.

    #[test]
    fn strtod_takes_what_the_ucrt_takes() {
        assert_eq!(strtod(b"26M"), (26.0, 2));
        assert_eq!(strtod(b"1.5G"), (1.5, 3));
        assert_eq!(strtod(b" -3e2x"), (-300.0, 5));
        assert_eq!(strtod(b"1e"), (1.0, 1), "a bare e is not an exponent");
        assert_eq!(strtod(b"1e+"), (1.0, 1));
        assert_eq!(strtod(b".5"), (0.5, 2));
        assert_eq!(strtod(b"5."), (5.0, 2));
        assert_eq!(strtod(b"."), (0.0, 0));
        assert_eq!(strtod(b"x"), (0.0, 0));
        assert_eq!(strtod(b"0x10"), (16.0, 4));
        assert_eq!(strtod(b"0x1.8p1"), (3.0, 7));
        assert_eq!(strtod(b"0xg"), (0.0, 1), "the subject is the 0");
        assert_eq!(strtod(b"INFINITY"), (f64::INFINITY, 8));
        assert_eq!(strtod(b"infin"), (f64::INFINITY, 3));
        assert_eq!(
            strtod(b"1e99999999999999999999"),
            (f64::INFINITY, 22),
            "an exponent past Rust's range"
        );
        assert_eq!(strtod(b"-1e99999999999999999999").0, f64::NEG_INFINITY);
        assert_eq!(strtod(b"1e-99999999999999999999"), (0.0, 23));
        // a zero mantissa under an exponent near 2^63 is zero, at once (a fuzz finding); the others saturate
        assert_eq!(strtod(b"0x0p99999999999999999999"), (0.0, 24));
        assert_eq!(strtod(b"0x0.000p+9223372036854775807"), (0.0, 28));
        assert_eq!(strtod(b"0x1p99999999999999999999"), (f64::INFINITY, 24));
        assert_eq!(strtod(b"0x1p-99999999999999999999"), (0.0, 25));
        let (v, n) = strtod(b"nan(x_1)z");
        assert!(v.is_nan());
        assert_eq!(n, 8);
    }

    #[test]
    fn strtoul_and_strtoull_are_the_ucrts() {
        assert_eq!(strtoul(b"0x10,", 0), (16, 4));
        assert_eq!(strtoul(b"010", 0), (8, 3));
        assert_eq!(strtoul(b"-1", 0), (u32::MAX, 2));
        assert_eq!(strtoul(b"99999999999", 0), (u32::MAX, 11));
        assert_eq!(strtoul(b",", 0), (0, 0));
        assert_eq!(strtoull(b"ABCD,", 16), (0xABCD, 4));
        assert_eq!(strtoull(b"0x1", 16), (1, 3), "base 16 takes the prefix");
        assert_eq!(
            strtoull(b"0x", 16),
            (0, 0),
            "the UCRT: a prefix with no digit is no number"
        );
        assert_eq!(strtoul(b"0x,", 0), (0, 0));
        assert_eq!(
            strtoul(b"-4294967296", 0),
            (u32::MAX, 11),
            "an overflow: the maximum, no minus"
        );
        assert_eq!(strtoul(b"-4294967295", 0), (1, 11));
        assert_eq!(strtoull(b"FFFFFFFFFFFFFFFFF", 16), (u64::MAX, 17));
    }

    #[test]
    fn strtoull_reports_its_overflow() {
        assert_eq!(strtoull_checked(b"18446744073709551615", 0), (u64::MAX, 20, false));
        assert_eq!(strtoull_checked(b"18446744073709551616", 0), (u64::MAX, 20, true));
        assert_eq!(
            strtoull_checked(b"-18446744073709551616", 0),
            (u64::MAX, 21, true),
            "no minus"
        );
        assert_eq!(strtoull_checked(b"-1", 0), (u64::MAX, 2, false));
        assert_eq!(strtoull_checked(b"0x", 0), (0, 0, false), "no number");
        assert_eq!(
            strtoull_checked(b"0x", 8),
            (0, 1, false),
            "base 8 reads the 0 and stops at the x"
        );
        for s in [&b"0x1F"[..], b" 017=", b"-5", b"0xFFFFFFFFFFFFFFFFF", b"z", b""] {
            let (v, n, _) = strtoull_checked(s, 0);
            assert_eq!(strtoull(s, 0), (v, n));
        }
    }

    #[test]
    fn step_counts_parse_as_measured() {
        assert_eq!(steps_prefix(b"26M"), Some((26_000_000, 3)));
        assert_eq!(steps_prefix(b"1.5G:"), Some((1_500_000_000, 4)));
        assert_eq!(steps_prefix(b"0.4"), Some((0, 3)));
        assert_eq!(steps_prefix(b"2.5"), Some((3, 3)), "rounded half up");
        assert_eq!(steps_prefix(b"-1"), None);
        assert_eq!(steps_prefix(b"-0"), Some((0, 2)), "a negative zero is not negative");
        assert_eq!(steps_prefix(b"k"), None);
        // measured on the MSVC x64 build (see `f64_to_u64_msvc`)
        for s in [
            &b"1e30"[..],
            b"inf",
            b"infinity",
            b"nan",
            b"-nan",
            b"nan(123)",
            b"2e19",
            b"1e308G",
            b"1.7976931348623157e308",
            b"18446744073709551615",
            b"1.8446744073709552e19",
        ] {
            assert_eq!(
                steps_prefix(s),
                Some((1 << 63, s.len())),
                "{}",
                core::str::from_utf8(s).unwrap_or("?")
            );
        }
        assert_eq!(
            steps_prefix(b"18446744073709549568").unwrap().0,
            18_446_744_073_709_549_568
        );
        assert_eq!(steps_prefix(b"9223372036854775808").unwrap().0, 1 << 63);
        assert_eq!(steps_prefix(b"9.3e18").unwrap().0, 9_300_000_000_000_000_000);
        assert_eq!(steps_prefix(b"1e19").unwrap().0, 10_000_000_000_000_000_000);
        assert_eq!(
            steps_prefix(b"0.49999999999999994").unwrap().0,
            1,
            "0.5 added in double"
        );
        assert_eq!(steps_prefix(b"3e-400").unwrap().0, 0);
        assert_eq!(steps_prefix(b"0x1p4").unwrap().0, 16);
        assert_eq!(steps_prefix(b"0x10M").unwrap().0, 16_000_000);
        assert_eq!(steps_prefix(b".5K").unwrap().0, 500);
    }
}
