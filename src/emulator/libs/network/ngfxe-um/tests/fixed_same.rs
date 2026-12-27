// SPDX-License-Identifier: MPL-2.0

//! The logarithm and exponential without 128-bit divisions (quotients in 64 bits where they fit, `pow10_cdb`'s division
//! by 1000 split) equal their wide forms, with every quotient in 128 bits, value for value; and the noise's radius by a
//! table equals the root of the whole logarithm.

use ngfxe_testkit::Rng;
use ngfxe_um::fixed::{self, LN2_Q60, LN10_Q60};

const ONE: i128 = 1 << 60;

const fn mul(a: i128, b: i128) -> i128 {
    (a * b) >> 60
}

/// atanh(x) for |x| ≤ 1/3 (Q60), the wide form.
fn atanh_q60_wide(x: i128) -> i128 {
    let x2 = mul(x, x);
    let mut term = x;
    let mut sum = 0;
    let mut n = 0;
    while term != 0 && n < 80 {
        sum += term / (2 * n + 1);
        term = mul(term, x2);
        n += 1;
    }
    sum
}

/// `fixed::ln`'s wide form.
fn ln_wide(x: u64, frac: u32) -> i64 {
    let e = 63 - x.leading_zeros() as i32;
    let m = if e <= 60 {
        i128::from(x) << (60 - e)
    } else {
        i128::from(x) >> (e - 60)
    };
    let z = ((m - ONE) << 60) / (m + ONE);
    let ln_m = 2 * atanh_q60_wide(z);
    let r = ln_m + i128::from(e - frac as i32) * LN2_Q60;
    ((r + (1 << 27)) >> 28) as i64
}

/// `fixed::exp`'s wide form.
fn exp_wide(x: i64) -> u64 {
    let x60 = i128::from(x) << 28;
    let k = x60.div_euclid(LN2_Q60);
    let r = x60 - k * LN2_Q60;
    let mut term = ONE;
    let mut sum = 0i128;
    let mut n = 1;
    while term != 0 && n < 60 {
        sum += term;
        term = mul(term, r) / n;
        n += 1;
    }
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

/// `fixed::pow10_cdb`'s wide form.
fn pow10_cdb_wide(cdb: i32) -> u64 {
    let x60 = i128::from(cdb) * LN10_Q60 / 1000;
    exp_wide(((x60 + (1 << 27)) >> 28) as i64)
}

#[test]
fn ln_is_its_wide_form() {
    let mut rng = Rng::from_env(0xD58_0001);
    for n in 0..200_000u64 {
        let x = match n {
            0..64 => 1u64 << n,
            64..128 => (1u64 << (n - 64)).wrapping_sub(1).max(1),
            _ => (rng.u64() >> (n % 64)).max(1),
        };
        for frac in [0, 16, 32, 33] {
            assert_eq!(fixed::ln(x, frac), ln_wide(x, frac), "ln({x}, {frac})");
        }
    }
}

/// `fixed::radius` for the words `us`: the root of −2 ln U by the whole logarithm.
fn radius_is_the_root(us: impl Iterator<Item = u32>) {
    for u in us {
        let want = ((-2 * fixed::ln(2 * u64::from(u) + 1, 33)) as u64).isqrt() as i64;
        assert_eq!(fixed::radius(u), want, "radius({u:#010x})");
    }
}

/// The noise's radius: every word near a power of two, at both ends and at a stride, and those where the radius takes
/// its next value, each with its neighbours (there an error of the quick logarithm would show).
#[test]
fn the_noises_radius_is_the_root_of_the_whole_logarithm() {
    let near = |u: u32| (0..64).flat_map(move |d| [u.wrapping_add(d), u.wrapping_sub(d)]);
    radius_is_the_root((0..32).flat_map(|k| near(1 << k)));
    radius_is_the_root(near(0));
    radius_is_the_root((0..1u32 << 20).map(|k| k * 4_093));
    // the radius falls as the word grows: the first word with a radius below `r`, by bisection
    for r in (1..430_000u32).step_by(23) {
        let r = i64::from(r);
        let (mut lo, mut hi) = (0u32, u32::MAX);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if fixed::radius(mid) < r {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        radius_is_the_root((0..4).flat_map(|d| [lo.saturating_add(d), lo.saturating_sub(d)]));
    }
}

/// All 2^32 of them (minutes on every processor of a large machine: run by name).
#[test]
#[ignore = "2^32 logarithms: minutes"]
fn the_noises_radius_is_the_root_for_every_word() {
    let n = std::thread::available_parallelism().map_or(4, |n| n.get() as u64);
    std::thread::scope(|s| {
        for k in 0..n {
            let (lo, hi) = ((k << 32) / n, ((k + 1) << 32) / n);
            s.spawn(move || radius_is_the_root((lo..hi).map(|u| u as u32)));
        }
    });
}

#[test]
fn exp_and_pow10_are_their_wide_forms() {
    let mut rng = Rng::from_env(0xD58_0002);
    for n in 0..200_000i64 {
        // the useful range (saturating above about 2^32·21) and past it both ways
        let x = match n {
            0..2_000 => (n - 1_000) << 28,
            _ => (rng.u64() as i64) >> (n % 64),
        };
        assert_eq!(fixed::exp(x), exp_wide(x), "exp({x})");
    }
    for cdb in -40_000..=40_000 {
        assert_eq!(fixed::pow10_cdb(cdb), pow10_cdb_wide(cdb), "pow10_cdb({cdb})");
    }
    for _ in 0..20_000 {
        let cdb = rng.u32() as i32;
        assert_eq!(fixed::pow10_cdb(cdb), pow10_cdb_wide(cdb), "pow10_cdb({cdb})");
    }
}
