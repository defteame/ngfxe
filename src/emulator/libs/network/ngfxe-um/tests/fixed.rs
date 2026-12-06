// SPDX-License-Identifier: MPL-2.0

//! The modem's integer mathematics against references built from `+ − × ÷` alone, and against its identities.

#[path = "support/reference.rs"]
mod reference;

use ngfxe_testkit::Rng;
use ngfxe_um::fixed::{self, HALF, QUARTER};

const Q30: f64 = (1u64 << 30) as f64;
const Q32: f64 = (1u64 << 32) as f64;

/// The sine table's interpolation error is at most (π/2048)²/8 ≈ 2.9·10⁻⁷ \[D\]: 400 LSB of Q30.
#[test]
fn cis_follows_the_circle() {
    let mut rng = Rng::from_env(0xD52_0001);
    let mut worst = 0.0f64;
    for n in 0..20_000u32 {
        let ph = if n < 16 { n.wrapping_mul(QUARTER / 4) } else { rng.u32() };
        let (c, s) = fixed::cis(ph);
        let (rc, rs) = reference::cos_sin(f64::from(ph) / Q32 * 2.0 * reference::PI);
        worst = worst
            .max((f64::from(c) / Q30 - rc).abs())
            .max((f64::from(s) / Q30 - rs).abs());
    }
    assert!(worst < 400.0 / Q30, "worst error {worst:e}");
    assert_eq!(fixed::cis(HALF + QUARTER), (0, -(1 << 30)));
}

#[test]
fn atan2_points_where_the_vector_does() {
    let mut rng = Rng::from_env(0xD52_0002);
    for n in 0..5_000 {
        let scale = 1i64 << (n % 40);
        let x = (i64::from(rng.u32() as i32)).wrapping_mul(scale) >> 8;
        let y = (i64::from(rng.u32() as i32)).wrapping_mul(scale) >> 8;
        if x == 0 && y == 0 {
            continue;
        }
        let th = fixed::atan2(y, x);
        let (c, s) = reference::cos_sin(f64::from(th) / Q32 * 2.0 * reference::PI);
        let (xf, yf) = (x as f64, y as f64);
        let r = reference::sqrt(xf * xf + yf * yf);
        // (c, s) points along the vector: no cross product, a positive dot product
        assert!(((xf * s - yf * c) / r).abs() < 1e-7, "({x}, {y}) -> {th}");
        assert!((xf * c + yf * s) / r > 0.999_999);
    }
    // the axes are exact; elsewhere CORDIC's residual is a few units of 2^−32 turn
    assert_eq!(fixed::atan2(0, 5), 0);
    assert_eq!(fixed::atan2(0, -3), HALF);
    assert_eq!(fixed::atan2(4, 0), QUARTER);
    assert_eq!(fixed::atan2(-4, 0), HALF + QUARTER);
    assert!((fixed::atan2(7, 7).wrapping_sub(1 << 29) as i32).abs() <= 8);
}

#[test]
fn ln_and_exp_invert_each_other_and_keep_their_identities() {
    let ln2 = fixed::ln(2 << 32, 32);
    assert!((ln2 as f64 / Q32 - reference::LN2).abs() < 1e-9);
    assert_eq!(fixed::ln(1 << 32, 32), 0);
    assert_eq!(fixed::exp(0), 1 << 32);
    assert!((fixed::exp(ln2) as f64 / Q32 - 2.0).abs() < 1e-9);
    let mut rng = Rng::from_env(0xD52_0003);
    for _ in 0..2_000 {
        // x in (0, 2^20) in Q32
        let x = (rng.u64() >> 12).max(1);
        let l = fixed::ln(x, 32);
        let want = reference_ln(x as f64 / Q32);
        assert!((l as f64 / Q32 - want).abs() < 1e-8, "ln {x}");
        let back = fixed::exp(l) as f64;
        assert!((back - x as f64).abs() <= 1e-8 * x as f64 + 2.0, "exp(ln {x}) = {back}");
    }
}

/// ln by bisection on the reference exp.
fn reference_ln(x: f64) -> f64 {
    let (mut lo, mut hi) = (-60.0, 60.0);
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if reference::exp(mid) < x { lo = mid } else { hi = mid }
    }
    0.5 * (lo + hi)
}

#[test]
fn decibels_become_ratios() {
    let ratio = |cdb: i32| fixed::pow10_cdb(cdb) as f64 / Q32;
    assert!((ratio(1000) - 10.0).abs() < 1e-8);
    assert!((ratio(2000) - 100.0).abs() < 1e-6);
    // absolute tolerances are 1.5 LSB of Q32 (2^−32 ≈ 2.3·10⁻¹⁰)
    let lsb = 1.5 / Q32;
    assert!((ratio(-3000) - 0.001).abs() < lsb);
    assert!(
        (ratio(301) - 2.0).abs() < 2e-3,
        "3.01 dB is a factor two to within 0.1 %"
    );
    assert!(
        (fixed::amplitude_cdb(2000) as f64 / Q32 - 10.0).abs() < 1e-8,
        "20 dB is ten times the amplitude"
    );
    for cdb in (-3000..3000).step_by(37) {
        let want = reference::exp(f64::from(cdb) / 1000.0 * core::f64::consts::LN_10);
        assert!((ratio(cdb) - want).abs() < (want * 1e-8).max(lsb), "{cdb} cdB");
    }
}

/// Box–Muller over the fixed-point ln and sine gives a standard normal's moments and tails, within sampling error.
#[test]
fn the_gaussian_samples_are_standard_normal() {
    let mut rng = Rng::from_env(0xD52_0004);
    let n = 1 << 17;
    let (mut s1, mut s2, mut s4) = (0.0, 0.0, 0.0);
    let (mut over2, mut over3) = (0u32, 0u32);
    for _ in 0..n / 2 {
        let (a, b) = fixed::gauss_pair(rng.u32(), rng.u32());
        for z in [a, b] {
            let z = f64::from(z) / 65536.0;
            s1 += z;
            s2 += z * z;
            s4 += z * z * z * z;
            over2 += u32::from(z.abs() > 2.0);
            over3 += u32::from(z.abs() > 3.0);
        }
    }
    let nf = f64::from(n);
    assert!((s1 / nf).abs() < 4.0 / reference::sqrt(nf), "mean {}", s1 / nf);
    assert!((s2 / nf - 1.0).abs() < 0.02, "variance {}", s2 / nf);
    assert!((s4 / nf - 3.0).abs() < 0.12, "fourth moment {}", s4 / nf);
    let (p2, p3) = (2.0 * reference::q_function(2.0), 2.0 * reference::q_function(3.0));
    let tol = |p: f64| 4.0 * reference::sqrt(p * (1.0 - p) / nf);
    assert!(
        (f64::from(over2) / nf - p2).abs() < tol(p2),
        "P(|z| > 2) {} vs {p2}",
        f64::from(over2) / nf
    );
    assert!(
        (f64::from(over3) / nf - p3).abs() < tol(p3),
        "P(|z| > 3) {} vs {p3}",
        f64::from(over3) / nf
    );
}
