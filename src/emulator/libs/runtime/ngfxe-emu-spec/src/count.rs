// SPDX-License-Identifier: MPL-2.0

//! A step count as a person writes one, for the runner's step options: `421080000`, `250M`, `1.5M`, `40K`, `2G`, or
//! hex (`0x100`). `.scn` scripts and `--fbus-send` read steps with `cnum::steps_prefix` (MSVC's `strtod`) instead, and
//! the network options with `ngfxe-args`' `net_steps`.
//!
//! Exact decimal arithmetic, never a float: `1.5M` is 1,500,000 and `0.25K` is 250. A fraction of a step rounds half
//! up; fraction digits past the ninth are read and dropped. Hex takes no suffix and no fraction.

use ngfxe_bytes::hex::digit;

/// Parses a count at the start of `s`: the value and the number of bytes read, suffix included.
///
/// `None` when `s` does not start with a digit, or the count does not fit 64 bits.
#[must_use]
pub fn parse_count(s: &str) -> Option<(u64, usize)> {
    let b = s.as_bytes();
    let at = |i: usize| b.get(i).copied().unwrap_or(0);
    if !at(0).is_ascii_digit() {
        return None;
    }
    let mut p = 0usize;
    let mut v: u64 = 0;

    if at(0) == b'0' && (at(1) == b'x' || at(1) == b'X') && digit(at(2)).is_some() {
        p = 2;
        while let Some(d) = digit(at(p)) {
            if v > (u64::MAX >> 4) {
                return None;
            }
            v = (v << 4) | u64::from(d);
            p += 1;
        }
        return Some((v, p));
    }

    while at(p).is_ascii_digit() {
        let d = u64::from(at(p) - b'0');
        if v > (u64::MAX - d) / 10 {
            return None;
        }
        v = v * 10 + d;
        p += 1;
    }
    let (mut frac, mut scale): (u64, u64) = (0, 1);
    if at(p) == b'.' && at(p + 1).is_ascii_digit() {
        p += 1;
        while at(p).is_ascii_digit() {
            if scale < 1_000_000_000 {
                frac = frac * 10 + u64::from(at(p) - b'0');
                scale *= 10;
            }
            p += 1;
        }
    }
    let mult: u64 = match at(p) {
        b'K' | b'k' => 1_000,
        b'M' | b'm' => 1_000_000,
        b'G' | b'g' => 1_000_000_000,
        _ => 1,
    };
    if mult != 1 {
        p += 1;
    }
    if v > u64::MAX / mult {
        return None;
    }
    v *= mult;
    // frac < scale <= 1e9 and mult <= 1e9: the product fits 64 bits.
    let part = (frac * mult + scale / 2) / scale;
    if v > u64::MAX - part {
        return None;
    }
    Some((v + part, p))
}

/// The whole of `s` is one count, nothing before or after it.
#[must_use]
pub fn parse_count_all(s: &str) -> Option<u64> {
    match parse_count(s) {
        Some((v, n)) if n == s.len() => Some(v),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value, or 0xDEAD when refused.
    fn count_of(s: &str) -> u64 {
        parse_count_all(s).unwrap_or(0xDEAD)
    }

    /// The reference cases.
    #[test]
    fn count_reference_cases() {
        assert_eq!(count_of("421080000"), 421_080_000);
        assert_eq!(count_of("250M"), 250_000_000);
        assert_eq!(count_of("40k"), 40_000);
        assert_eq!(count_of("2G"), 2_000_000_000);
        assert_eq!(count_of("0x10"), 16);
        // exact decimal, not a double: 1.5M is 1,500,000 and a count near 2^53 keeps its last digit
        assert_eq!(count_of("1.5M"), 1_500_000);
        assert_eq!(count_of("0.25K"), 250);
        assert_eq!(count_of("1.123456789G"), 1_123_456_789);
        assert_eq!(count_of("9007199254740993"), 9_007_199_254_740_993);
        assert_eq!(count_of("18446744073709551615"), u64::MAX);
        // refused: nothing to read, something after the count, a sign, overflow
        assert_eq!(count_of(""), 0xDEAD);
        assert_eq!(count_of("M"), 0xDEAD);
        assert_eq!(count_of("60Q"), 0xDEAD);
        assert_eq!(count_of("-5"), 0xDEAD);
        assert_eq!(count_of("18446744073709551616"), 0xDEAD);
        assert_eq!(count_of("20000000000G"), 0xDEAD);
        // a count inside a longer spec ends after its suffix
        let (v, n) = parse_count("250M:send").unwrap();
        assert_eq!(v, 250_000_000);
        assert_eq!(&"250M:send"[n..], ":send");
    }

    /// The forms the runner's options use, and the edges of the grammar.
    #[test]
    fn grammar_edges() {
        assert_eq!(count_of("60M"), 60_000_000);
        assert_eq!(count_of("1.5G"), 1_500_000_000);
        assert_eq!(count_of("5M"), 5_000_000);
        assert_eq!(count_of("0xFFFFFFFFFFFFFFFF"), u64::MAX);
        assert_eq!(count_of("0x10000000000000000"), 0xDEAD, "hex overflow is refused");
        assert_eq!(count_of("0x10K"), 0xDEAD, "hex takes no suffix");
        assert_eq!(count_of("0x1.5"), 0xDEAD, "nor a fraction");
        // "0x" with no hex digit is the decimal 0 followed by junk
        assert_eq!(parse_count("0xg"), Some((0, 1)));
        assert_eq!(count_of("0xg"), 0xDEAD);
        // a fraction with no suffix rounds to the nearest step, half up
        assert_eq!(count_of("1.5"), 2);
        assert_eq!(count_of("1.4"), 1);
        assert_eq!(count_of("0.5"), 1);
        // a '.' without a digit after it is not a fraction; the suffix check then sees '.'
        assert_eq!(parse_count("7.K"), Some((7, 1)));
        assert_eq!(count_of("7."), 0xDEAD);
        // more than nine fraction digits are read and dropped: the tenth never rounds
        assert_eq!(count_of("1.000000001G"), 1_000_000_001);
        assert_eq!(count_of("1.0000000009G"), 1_000_000_000);
        assert_eq!(count_of("1.00000000099999G"), 1_000_000_000);
        assert_eq!(count_of("0.000000001G"), 1);
        assert_eq!(count_of("0.0000000005G"), 0);
        // lower- and upper-case suffixes
        assert_eq!(count_of("3m"), 3_000_000);
        assert_eq!(count_of("3g"), 3_000_000_000);
        assert_eq!(count_of("3K"), 3_000);
        // overflow in the multiply and in the fraction's add
        assert_eq!(count_of("18446744073709551G"), 0xDEAD);
        assert_eq!(count_of("18446744073.709551615G"), u64::MAX);
        assert_eq!(
            count_of("18446744073.7095516159G"),
            u64::MAX,
            "the 10th digit is dropped"
        );
        assert_eq!(count_of("18446744073.709551616G"), 0xDEAD, "one step past the maximum");
        assert_eq!(count_of("18446744073.7095517G"), 0xDEAD);
        assert_eq!(count_of(" 5"), 0xDEAD, "no leading space");
        assert_eq!(count_of("5 "), 0xDEAD, "nor a trailing one");
    }
}
