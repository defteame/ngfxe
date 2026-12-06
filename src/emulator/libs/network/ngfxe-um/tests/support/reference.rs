// SPDX-License-Identifier: MPL-2.0

//! References independent of the library: elementary functions from `+ − × ÷` alone (no float transcendentals in the
//! workspace, and none of the library's integer code), 45.004's phase pulse by numerical integration of its
//! definitions, a GMSK modulator that evaluates §2.5's sum term by term, and the Gaussian tail Q(x) for the textbook
//! error-rate curves.

#![allow(dead_code)]

/// π and ln 2 to f64 precision.
pub(crate) const PI: f64 = core::f64::consts::PI;
pub(crate) const LN2: f64 = core::f64::consts::LN_2;

/// e^x: x = k·ln 2 + r, |r| ≤ ln 2 / 2, Taylor for e^r, 2^k by doubling or halving.
pub(crate) fn exp(x: f64) -> f64 {
    if x < -745.0 {
        return 0.0;
    }
    let k = (x / LN2).round();
    let r = x - k * LN2;
    let mut term = 1.0;
    let mut sum = 0.0;
    for n in 1..40 {
        sum += term;
        term = term * r / f64::from(n);
    }
    let mut p = sum;
    let mut kk = k as i64;
    while kk > 0 {
        p *= 2.0;
        kk -= 1;
    }
    while kk < 0 {
        p *= 0.5;
        kk += 1;
    }
    p
}

/// (cos x, sin x): x reduced to [−π, π], Taylor.
pub(crate) fn cos_sin(x: f64) -> (f64, f64) {
    let turns = (x / (2.0 * PI)).round();
    let r = x - turns * 2.0 * PI;
    let r2 = r * r;
    let (mut c, mut s) = (0.0, 0.0);
    let (mut tc, mut ts) = (1.0, r);
    for n in 0..30 {
        c += tc;
        s += ts;
        let n = f64::from(n);
        tc = -tc * r2 / ((2.0 * n + 1.0) * (2.0 * n + 2.0));
        ts = -ts * r2 / ((2.0 * n + 2.0) * (2.0 * n + 3.0));
    }
    (c, s)
}

/// Q(t) = ∫_(−∞)^t g(u) du of 45.004 §2.4–§2.5 for `bt`, at t = k·T/64 for k = 0..=192, by numerical integration
/// of the clause's definitions: h(t) = exp(−t²/(2δ²T²))/(√(2π)·δT), δ = √(ln 2)/(2π·BT); g = h ∗ rect(t/T) with
/// rect = 1/T on |t| < T/2. H(t) = ∫h by Simpson's rule over pairs of T/2048 steps (a T/1024 grid), g(t) =
/// H(t + T/2) − H(t − T/2) on that grid, Q = ∫g by Simpson over pairs of its steps; all over [−6T, 6T].
pub(crate) fn pulse(bt: f64) -> Vec<f64> {
    let delta = sqrt(LN2) / (2.0 * PI * bt);
    let span = 6.0;
    // grid A: T/2048
    let na = 2 * 6 * 2048 + 1;
    let da = 1.0 / 2048.0;
    let h: Vec<f64> = (0..na)
        .map(|i| {
            let t = i as f64 * da - span;
            exp(-t * t / (2.0 * delta * delta)) / (sqrt(2.0 * PI) * delta)
        })
        .collect();
    // grid B: T/1024, H by Simpson over pairs of A steps
    let nb = (na - 1) / 2 + 1;
    let mut big_h = vec![0.0; nb];
    for j in 1..nb {
        let i = 2 * j;
        big_h[j] = big_h[j - 1] + da / 3.0 * (h[i - 2] + 4.0 * h[i - 1] + h[i]);
    }
    let db = 1.0 / 1024.0;
    let half = 512; // T/2 on grid B
    let g: Vec<f64> = (0..nb)
        .map(|j| {
            if j >= half && j + half < nb {
                big_h[j + half] - big_h[j - half]
            } else {
                0.0
            }
        })
        .collect();
    // Q on grid C (T/512): Simpson over pairs of B steps
    let nc = (nb - 1) / 2 + 1;
    let mut q = vec![0.0; nc];
    for m in 1..nc {
        let j = 2 * m;
        q[m] = q[m - 1] + db / 3.0 * (g[j - 2] + 4.0 * g[j - 1] + g[j]);
    }
    let zero = 6 * 512; // grid C index of t = 0
    (0..=192).map(|k| q[zero + k * 8]).collect()
}

/// √x by Newton's method.
pub(crate) fn sqrt(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    let mut r = if x > 1.0 { x } else { 1.0 };
    for _ in 0..200 {
        r = 0.5 * (r + x / r);
    }
    r
}

/// Q(x) = P(Z > x) for a standard normal Z, by Simpson's rule over [x, x + 14].
pub(crate) fn q_function(x: f64) -> f64 {
    let n = 20_000;
    let dx = 14.0 / f64::from(n);
    let pdf = |z: f64| exp(-z * z / 2.0) / sqrt(2.0 * PI);
    let mut s = pdf(x) + pdf(x + 14.0);
    for i in 1..n {
        let z = x + f64::from(i) * dx;
        s += if i % 2 == 1 { 4.0 } else { 2.0 } * pdf(z);
    }
    s * dx / 3.0
}

/// A reference GMSK modulator: 45.004 §2.3's differential encoding with dummy 1s (§2.2) from 20 bits before the
/// burst to 4 after the window, and §2.5's sum φ(t) = Σ_i α_i·(π/2)·Q(t − iT) evaluated term by term with the pulse
/// `q` (Q at k·T/64, k = 0..=192; Q(−t) = 1 − Q(t); 0 and 1 beyond ±3T). Returns φ(t_n) for t_n = start + n·step
/// (τ = T/64), up to a constant.
pub(crate) fn phases(bits: &[u8], q: &[f64], start: i32, step: i32, count: usize) -> Vec<f64> {
    let pad = 20i32;
    let last = (bits.len() as i32 + pad).max((start + count as i32 * step) / 64 + 4);
    let d = |i: i32| -> u8 {
        if i < 0 || i >= bits.len() as i32 {
            1
        } else {
            bits[i as usize] & 1
        }
    };
    let alpha = |i: i32| -> f64 { if d(i) ^ d(i - 1) == 1 { -1.0 } else { 1.0 } };
    let qq = |x: i32| -> f64 {
        if x >= 192 {
            1.0
        } else if x <= -192 {
            0.0
        } else if x >= 0 {
            q[x as usize]
        } else {
            1.0 - q[(-x) as usize]
        }
    };
    (0..count)
        .map(|n| {
            let t = start + n as i32 * step;
            (-pad..last).map(|i| alpha(i) * PI / 2.0 * qq(t - 64 * i)).sum()
        })
        .collect()
}
