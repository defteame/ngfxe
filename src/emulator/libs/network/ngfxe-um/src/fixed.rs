// SPDX-License-Identifier: MPL-2.0

//! Fixed-point mathematics for the burst modem: integer arithmetic only, so every host and the web build compute the
//! same samples bit for bit (no float transcendentals; the PRNG is in state).
//!
//! - **Phases** are [`Turns`]: 2^32 is one turn (2π); addition wraps.
//! - **Q-formats**: `Qn` is a value times 2^n: Q30 for the sine table and the phase pulse, Q32 for logarithms and
//!   exponentials, Q16 for the Gaussian samples.
//! - **Constants** (π, ln 2, ln 10, the sine table, the CORDIC angles) are computed at compile time in Q60 over
//!   `i128` from series (Machin's formula for π, atanh for the logarithms, Taylor for sine and atan), not copied; the
//!   tests hold them to identities and independent evaluations.

/// A phase: 2^32 is one turn.
pub type Turns = u32;

/// A quarter turn (π/2).
pub const QUARTER: Turns = 1 << 30;
/// Half a turn (π).
pub const HALF: Turns = 1 << 31;

/// A complex sample or gain.
#[derive(Copy, Clone, Default, PartialEq, Eq, Hash, Debug)]
pub struct Cplx {
    /// The real (in-phase) part.
    pub re: i32,
    /// The imaginary (quadrature) part.
    pub im: i32,
}

impl Cplx {
    /// A complex value.
    #[must_use]
    pub const fn new(re: i32, im: i32) -> Cplx {
        Cplx { re, im }
    }
}

// --- compile-time series in Q60 ------------------------------------------------------------------------------------

/// 1.0 in Q60.
const ONE: i128 = 1 << 60;

/// a·b in Q60 (floor).
const fn mul(a: i128, b: i128) -> i128 {
    (a * b) >> 60
}

/// `n / d` truncated toward zero, by a 64-bit division whenever both fit: the same quotient as `i128`'s without its
/// library call (`__divti3`, also in wasm), which the run-time series below would make per term (the network computes
/// levels for every block of samples the handset hears).
#[inline]
const fn div_t(n: i128, d: i128) -> i128 {
    if n >= i64::MIN as i128
        && n <= i64::MAX as i128
        && d >= i64::MIN as i128
        && d <= i64::MAX as i128
        && d != 0
        && !(n == i64::MIN as i128 && d == -1)
    {
        (n as i64 / d as i64) as i128
    } else {
        n / d
    }
}

/// atan(x) for |x| ≤ 1/2 (Q60) by its Taylor series.
const fn atan_q60(x: i128) -> i128 {
    let x2 = mul(x, x);
    let mut term = x;
    let mut sum = 0;
    let mut n = 0;
    while term != 0 && n < 80 {
        let t = term / (2 * n + 1);
        sum += if n % 2 == 0 { t } else { -t };
        term = mul(term, x2);
        n += 1;
    }
    sum
}

/// atanh(x) for |x| ≤ 1/3 (Q60) by its series: x + x^3/3 + x^5/5 + …
const fn atanh_q60(x: i128) -> i128 {
    let x2 = mul(x, x);
    let mut term = x;
    let mut sum = 0;
    let mut n = 0;
    while term != 0 && n < 80 {
        sum += div_t(term, 2 * n + 1);
        term = mul(term, x2);
        n += 1;
    }
    sum
}

/// π in Q60, by Machin's formula: π/4 = 4 atan(1/5) − atan(1/239).
pub const PI_Q60: i128 = 4 * (4 * atan_q60(ONE / 5) - atan_q60(ONE / 239));

/// ln 2 in Q60: 2 atanh(1/3).
pub const LN2_Q60: i128 = 2 * atanh_q60(ONE / 3);

/// ln 10 in Q60: 3 ln 2 + ln 1.25, ln 1.25 = 2 atanh(1/9).
pub const LN10_Q60: i128 = 3 * LN2_Q60 + 2 * atanh_q60(ONE / 9);

/// sin(x) for 0 ≤ x ≤ π/2 (Q60) by its Taylor series.
const fn sin_q60(x: i128) -> i128 {
    let x2 = mul(x, x);
    let mut term = x;
    let mut sum = 0;
    let mut n = 1;
    while term != 0 && n < 60 {
        sum += term;
        term = -mul(term, x2) / ((2 * n) * (2 * n + 1));
        n += 1;
    }
    sum
}

/// Steps of the quarter-wave sine table, π/2048 each.
const SIN_STEPS: usize = 1024;

/// sin(k·(π/2)/1024) in Q30, k = 0..=1024, rounded: a quarter wave.
pub const SIN_Q30: [i32; SIN_STEPS + 1] = {
    let mut t = [0i32; SIN_STEPS + 1];
    let mut k = 0;
    while k <= SIN_STEPS {
        let x = PI_Q60 / 2 * k as i128 / SIN_STEPS as i128;
        let s = sin_q60(x);
        t[k] = ((s + (1 << 29)) >> 30) as i32;
        k += 1;
    }
    t
};

/// sin of a quarter-turn position `p` (0..=2^30) in Q30, linearly interpolated.
fn sin_quarter(p: u32) -> i32 {
    let idx = (p >> 20) as usize;
    let frac = i64::from(p & 0xF_FFFF);
    if frac == 0 {
        return SIN_Q30[idx];
    }
    let a = i64::from(SIN_Q30[idx]);
    let b = i64::from(SIN_Q30[idx + 1]);
    (a + (((b - a) * frac + (1 << 19)) >> 20)) as i32
}

/// (cos φ, sin φ) in Q30.
#[must_use]
pub fn cis(phase: Turns) -> (i32, i32) {
    let p = phase & (QUARTER - 1);
    let s = sin_quarter(p);
    let c = sin_quarter(QUARTER - p);
    match phase >> 30 {
        0 => (c, s),
        1 => (-s, c),
        2 => (-c, -s),
        _ => (s, -c),
    }
}

/// `amp`·e^{jφ}, each part rounded: the unit phasor of [`cis`] scaled.
#[must_use]
pub fn polar(amp: i32, phase: Turns) -> Cplx {
    let (c, s) = cis(phase);
    let r = |v: i32| ((i64::from(amp) * i64::from(v) + (1 << 29)) >> 30) as i32;
    Cplx::new(r(c), r(s))
}

/// `x` rotated by φ: x·e^{jφ}, rounded.
#[must_use]
pub fn rotate(x: Cplx, phase: Turns) -> Cplx {
    let (c, s) = cis(phase);
    let (re, im) = (i64::from(x.re), i64::from(x.im));
    let (c, s) = (i64::from(c), i64::from(s));
    let r = |v: i64| ((v + (1 << 29)) >> 30) as i32;
    Cplx::new(r(re * c - im * s), r(re * s + im * c))
}

/// The CORDIC angles atan(2^−i) in turns, i = 0..=31 (atan 1 = 1/8 turn exactly).
pub const ATAN_TURNS: [Turns; 32] = {
    let mut t = [0u32; 32];
    t[0] = 1 << 29;
    let mut i = 1;
    while i < 32 {
        let a = atan_q60(ONE >> i);
        // turns = a / 2π · 2^32 = a · 2^31 / π, rounded
        t[i] = ((a * (1 << 31) + PI_Q60 / 2) / PI_Q60) as u32;
        i += 1;
    }
    t
};

/// The angle of (x, y) in turns (0 for the origin), by CORDIC vectoring over [`ATAN_TURNS`]: exact on the axes,
/// within a few units of 2^−32 turn elsewhere.
#[must_use]
pub fn atan2(y: i64, x: i64) -> Turns {
    if y == 0 {
        return if x < 0 { HALF } else { 0 };
    }
    if x == 0 {
        return if y > 0 { QUARTER } else { HALF + QUARTER };
    }
    let (mut x, mut y, mut acc) = if x < 0 {
        (-i128::from(x), -i128::from(y), HALF)
    } else {
        (i128::from(x), i128::from(y), 0u32)
    };
    // scale up so that the shifts keep precision
    while x.abs() < (1 << 62) && y.abs() < (1 << 62) {
        x <<= 1;
        y <<= 1;
    }
    for (i, &a) in ATAN_TURNS.iter().enumerate() {
        let (dx, dy) = (y >> i, x >> i);
        if y > 0 {
            x += dx;
            y -= dy;
            acc = acc.wrapping_add(a);
        } else {
            x -= dx;
            y += dy;
            acc = acc.wrapping_sub(a);
        }
    }
    acc
}

/// ln(x / 2^`frac`) in Q32 (x > 0), by ln m + e·ln 2 with m ∈ [1, 2) and ln m = 2 atanh((m−1)/(m+1)).
///
/// # Panics
///
/// If `x` is 0.
#[must_use]
pub fn ln(x: u64, frac: u32) -> i64 {
    assert!(x != 0, "ln of 0");
    let e = 63 - x.leading_zeros() as i32; // x = m·2^e, m ∈ [1, 2)
    let m = if e <= 60 {
        i128::from(x) << (60 - e)
    } else {
        i128::from(x) >> (e - 60)
    };
    let z = ((m - ONE) << 60) / (m + ONE); // (m − 1)/(m + 1) in Q60, in [0, 1/3)
    let ln_m = 2 * atanh_q60(z);
    let r = ln_m + i128::from(e - frac as i32) * LN2_Q60;
    ((r + (1 << 27)) >> 28) as i64
}

/// e^(x / 2^32) in Q32, saturating at `u64::MAX` (x up to about 2^32·21).
#[must_use]
pub fn exp(x: i64) -> u64 {
    // x = k·ln 2 + r, 0 ≤ r < ln 2, in Q60
    let x60 = i128::from(x) << 28;
    // the Euclidean quotient in 64 bits when `x60` fits (LN2_Q60 does)
    let k = match i64::try_from(x60) {
        Ok(v) => v.div_euclid(LN2_Q60 as i64) as i128,
        Err(_) => x60.div_euclid(LN2_Q60),
    };
    let r = x60 - k * LN2_Q60;
    let mut term = ONE;
    let mut sum = 0i128;
    let mut n = 1;
    while term != 0 && n < 60 {
        sum += term;
        term = div_t(mul(term, r), n);
        n += 1;
    }
    // sum·2^k in Q32: sum is Q60
    let shift = k - 28;
    if shift >= 0 {
        if shift >= 64 || (sum >> (64 - shift)) != 0 {
            return u64::MAX;
        }
        (sum << shift) as u64
    } else if -shift >= 127 {
        0
    } else {
        ((sum + (1 << (-shift - 1))) >> -shift) as u64
    }
}

/// 10^(cdb/1000) in Q32: the linear power ratio of `cdb` hundredths of a decibel.
#[must_use]
pub fn pow10_cdb(cdb: i32) -> u64 {
    // cdb/1000 · ln 10 truncated, as cdb · ⌊ln 10 / 1000⌋ + (cdb · (ln 10 mod 1000)) / 1000 with no 128-bit
    // division; both parts have cdb's sign, so the truncated quotient splits exactly
    const Q: i128 = LN10_Q60 / 1000;
    const R: i64 = (LN10_Q60 % 1000) as i64;
    let x60 = i128::from(cdb) * Q + i128::from(i64::from(cdb) * R / 1000);
    exp(((x60 + (1 << 27)) >> 28) as i64)
}

/// The linear amplitude ratio of `cdb` hundredths of a decibel, 10^(cdb/2000), in Q32.
#[must_use]
pub fn amplitude_cdb(cdb: i32) -> u64 {
    // sqrt(p·2^32 / 2^32)·2^32 = sqrt(p · 2^32)
    let p = u128::from(pow10_cdb(cdb));
    (p << 32).isqrt() as u64
}

/// The intervals of [1, 2) in [`NEAR`].
const NEARS: usize = 256;

/// For each interval of m ∈ [1, 2), 1/256 wide: c near 1/m in its middle, in Q30, and −ln c in Q40, rounded. So
/// ln m = −ln c + ln(m·c), with m·c within 2^−9 of 1.
static NEAR: [(u32, i64); NEARS] = {
    let mut t = [(0u32, 0i64); NEARS];
    let mut i = 0;
    while i < NEARS {
        // the middle is (513 + 2i)/512
        let d = 513 + 2 * i as i128;
        let c = ((512 << 30) + d / 2) / d;
        // −ln c = 2 atanh((1 − c)/(1 + c)), c in Q30
        let one = 1i128 << 30;
        let l = 2 * atanh_q60(((one - c) << 60) / (one + c));
        t[i] = (c as u32, ((l + (1 << 19)) >> 20) as i64);
        i += 1;
    }
    t
};

/// How far [`radius`]'s quick logarithm may lie from [`ln`]'s, in Q32's units of −2 ln U: the two roundings (1 and 2),
/// the series' floors and the table's (below ½ together), with room.
const NEARLY: i64 = 8;

/// sqrt(−2 ln U) in Q16 with U = (u + ½)/2^32: the root of [`ln`]'s value, floored. The channel's noise asks for one a
/// sample, so the logarithm comes from `NEAR` and four terms of its series in 64 bits; where that value lies within
/// `NEARLY` of a square, the one place where its error could change the root, [`ln`] decides.
#[must_use]
pub fn radius(u: u32) -> i64 {
    let x = 2 * u64::from(u) + 1;
    let e = 63 - x.leading_zeros(); // x = m·2^e, m ∈ [1, 2), e ≤ 32
    let m = x << (32 - e); // Q32
    let (c, l) = NEAR[(m >> 24) as usize & (NEARS - 1)];
    // z = m·c − 1 in Q62, then Q40: |z| < 2^−9
    let z = ((m * u64::from(c)) as i64 - (1 << 62)) >> 22;
    let z2 = (z * z) >> 40;
    let z3 = (z2 * z) >> 40;
    let z4 = (z3 * z) >> 40;
    let ln_m = l + z - z2 / 2 + z3 / 3 - z4 / 4;
    const LN2_Q40: i64 = ((LN2_Q60 + (1 << 19)) >> 20) as i64;
    // −2 ln U, Q40 then Q32
    let near = (2 * (i64::from(33 - e) * LN2_Q40 - ln_m) + (1 << 7)) >> 8;
    let r = near.max(0).unsigned_abs().isqrt() as i64;
    if near - r * r >= NEARLY && (r + 1) * (r + 1) - near > NEARLY {
        return r;
    }
    let l = -2 * ln(x, 33); // −2 ln U, Q32, ≥ 0
    (l as u64).isqrt() as i64
}

/// A pair of independent standard normal samples in Q16 from two uniform words, by the Box–Muller transform:
/// sqrt(−2 ln U1)·(cos 2πU2, sin 2πU2) with U1 = (u1 + ½)/2^32 (never 0).
#[must_use]
pub fn gauss_pair(u1: u32, u2: u32) -> (i32, i32) {
    let r = radius(u1); // sqrt(−2 ln U1) in Q16
    let (c, s) = cis(u2);
    let f = |v: i32| ((r * i64::from(v) + (1 << 29)) >> 30) as i32;
    (f(c), f(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pi_and_the_logarithms_are_right_to_q60() {
        // π·2^60 = 3622009729038561421.19…; ln 2·2^60 = 799144290325165978.74…; ln 10·2^60 = 2654699869899991813.73…
        // (50-digit decimal arithmetic). The floored terms leave a few tens of LSB (10^−17), far below the Q30 and Q32
        // results they feed.
        assert!((PI_Q60 - 3_622_009_729_038_561_421).abs() <= 256);
        assert!((LN2_Q60 - 799_144_290_325_165_979).abs() <= 256);
        assert!((LN10_Q60 - 2_654_699_869_899_991_814).abs() <= 256);
    }

    #[test]
    fn the_sine_table_ends_where_it_should() {
        assert_eq!(SIN_Q30[0], 0);
        assert_eq!(SIN_Q30[SIN_STEPS], 1 << 30);
        assert_eq!(cis(0), (1 << 30, 0));
        assert_eq!(cis(QUARTER), (0, 1 << 30));
        assert_eq!(cis(HALF), (-(1 << 30), 0));
    }
}
