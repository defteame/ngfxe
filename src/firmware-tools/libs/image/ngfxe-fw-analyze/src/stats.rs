// SPDX-License-Identifier: MPL-2.0

//! Byte statistics summed in integers, so the same on every host: `log2` in fixed point, the entropy of a byte string
//! and the chi-square of its byte counts against uniform (what TIKU's analysis, [`crate::c55x::tiku`], measures its
//! dense runs by).

/// `log2(x)` for `x ≥ 1` in fixed point with 32 fractional bits, by integer arithmetic only (the integer part from the
/// leading bit, each fractional bit by squaring the mantissa): the same on every host, as no float function is.
#[must_use]
pub fn log2_q32(x: u64) -> u64 {
    if x == 0 {
        return 0;
    }
    let ip = 63 - u64::from(x.leading_zeros());
    let mut m: u128 = if ip <= 32 {
        u128::from(x) << (32 - ip)
    } else {
        u128::from(x) >> (ip - 32)
    };
    let mut frac = 0u64;
    for i in 1..=32 {
        m = (m * m) >> 32;
        if m >= 2u128 << 32 {
            m >>= 1;
            frac |= 1 << (32 - i);
        }
    }
    (ip << 32) | frac
}

/// The byte counts of `b`.
fn counts(b: &[u8]) -> [u64; 256] {
    let mut c = [0u64; 256];
    for x in b {
        if let Some(n) = c.get_mut(usize::from(*x)) {
            *n += 1;
        }
    }
    c
}

/// The entropy of `b` in bits a byte, fixed point with 32 fractional bits: `(n log2 n − Σ c log2 c) / n`.
#[must_use]
pub fn entropy_q32(b: &[u8]) -> u64 {
    let n = b.len() as u64;
    if n == 0 {
        return 0;
    }
    let sum: u128 = counts(b)
        .iter()
        .filter(|c| **c > 0)
        .map(|c| u128::from(*c) * u128::from(log2_q32(*c)))
        .sum();
    ((u128::from(n) * u128::from(log2_q32(n)) - sum) / u128::from(n)) as u64
}

/// The entropy of `b` in bits a byte ([`entropy_q32`], for reading).
#[must_use]
pub fn entropy(b: &[u8]) -> f64 {
    entropy_q32(b) as f64 / 4_294_967_296.0
}

/// The chi-square of `b`'s byte counts against uniform: `Σ (256 c − n)² / (256 n)`, its sum in integers.
#[must_use]
pub fn chi_square(b: &[u8]) -> f64 {
    let n = b.len() as i128;
    if n == 0 {
        return 0.0;
    }
    let sum: i128 = counts(b)
        .iter()
        .map(|c| {
            let d = 256 * i128::from(*c as i64) - n;
            d * d
        })
        .sum();
    sum as f64 / (256 * n) as f64
}
