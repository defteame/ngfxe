// SPDX-License-Identifier: MPL-2.0

//! The synthesiser's arithmetic, as the DSP's code computes it: the C runtime's 32-bit multiply and divisions, the
//! 16.16 fixed-point multiply and divide, the sample-rate factor and the step, each exact to the bit \[C\].

/// A 32-bit word as the DSP's accumulators hold it: two 16-bit words, high first.
#[inline]
pub(crate) fn dbl(w: &[u16], o: usize) -> i32 {
    (u32::from(w[o]) << 16 | u32::from(w[o + 1])).cast_signed()
}

/// [`dbl`], unsigned.
#[inline]
pub(crate) fn udbl(w: &[u16], o: usize) -> u32 {
    u32::from(w[o]) << 16 | u32::from(w[o + 1])
}

/// Stores a 32-bit word, high first.
#[inline]
pub(crate) fn set_dbl(w: &mut [u16], o: usize, v: u32) {
    w[o] = (v >> 16) as u16;
    w[o + 1] = v as u16;
}

/// A word as a signed 16-bit value.
#[inline]
pub(crate) fn s16(v: u16) -> i32 {
    i32::from(v.cast_signed())
}

/// The C runtime's 32 × 32 → 32 multiply (`0x8535B2`): the product's low word.
#[inline]
pub(crate) fn mul32(a: i32, b: i32) -> i32 {
    a.wrapping_mul(b)
}

/// The C runtime's signed division, truncating toward zero; 0 by 0 is 0 here (the helper saturates, and no caller
/// divides by 0: every divisor is a constant or checked first) \[D\].
#[inline]
pub(crate) fn div32(a: i32, b: i32) -> i32 {
    if b == 0 {
        return 0;
    }
    let q = a.unsigned_abs() / b.unsigned_abs();
    let q = q.cast_signed();
    if (a >= 0) == (b >= 0) { q } else { q.wrapping_neg() }
}

/// What the C runtime's 32-bit division helpers (`0x852F3C` unsigned, `0x85295E` signed) leave in AC3's low word:
/// they shift the divisor's magnitude left until it reaches the dividend's (`T1` times, halved back once if it reached
/// bit 31), then keep `1 − divisor` in AC3 — or leave AC3 alone when no shift was needed \[C: `0x852FA6`,
/// `0x8529CD`\]. One allocation reads it through a null voice (`lists::find_voice`).
pub(crate) fn norm_ac3(num: i32, den: i32) -> Option<u16> {
    norm_ac3_u(num.unsigned_abs(), den.unsigned_abs())
}

/// [`norm_ac3`] for the unsigned helper's operands.
#[cold]
pub(crate) fn norm_ac3_u(n: u32, d: u32) -> Option<u16> {
    if d == 0 {
        return None;
    }
    let (mut a, mut t) = (d, 0u32);
    if n & 0x8000_0000 != 0 {
        while a != 0 && a & 0x8000_0000 == 0 {
            a <<= 1;
            t += 1;
        }
    } else {
        while a < n {
            a <<= 1;
            t += 1;
        }
    }
    if a & 0x8000_0000 != 0 && t > 0 {
        a >>= 1;
        t -= 1;
    }
    (t > 0).then(|| 1u32.wrapping_sub(a) as u16)
}

/// The 16.16 multiply (`0x0477B1`): unsigned 16-bit partial products, the 64-bit product's bits 16..47; 0 when either
/// operand is 0.
#[inline]
pub(crate) fn fixmul(a: u32, b: u32) -> u32 {
    if a == 0 || b == 0 {
        return 0;
    }
    ((u64::from(a) * u64::from(b)) >> 16) as u32
}

/// The 16.16 divide (`0x04781A`): sixteen quotient bits from 2¹⁶ down to 2¹, the divisor halved each round.
#[cold]
pub(crate) fn fixdiv(a: u32, b: u32) -> u32 {
    if a == 0 || b == 0 {
        return 0;
    }
    let (mut a, mut b) = (a, b);
    let (mut q, mut bit) = (0u32, 0x1_0000u32);
    for _ in 0..16 {
        if a >= b {
            loop {
                if bit == 0 || a == 0 {
                    break;
                }
                a = a.wrapping_sub(b);
                q = q.wrapping_add(bit);
                if a < b {
                    break;
                }
            }
        }
        b >>= 1;
        bit >>= 1;
    }
    q
}

/// A sample's rate factor (`0x04784D`): `x / 5512.5` by a reciprocal's partial products, `x` the sample rate 16.16
/// shifted right by 2 — so 22 050 Hz gives 1.0 and 11 025 Hz `0x7FFF` (miniBAE's exact division gives `0x8000`).
#[cold]
pub(crate) fn rate_factor(x: u32) -> u32 {
    if x == 0 {
        return 0;
    }
    let (xh, xl) = (x >> 16, x & 0xFFFF);
    let c = ((xh * 0xDF18) + ((xl * 0xDF18) >> 16)) >> 16;
    let d = (xl * 0x5F) >> 13;
    ((xh * 0x2F8) + d + c) >> 6
}

/// The per-sample step, 20.12, from a pitch 16.16 (`0x04496A`): the pitch over `16 · 16000 / 22050` at 16 kHz
/// (`0x000B9C27`), over `16 · 8000 / 22050` at 8 kHz (`0x0005CE14`), unchanged at another rate code.
pub(crate) fn step_of(pitch: u32, rate: u32) -> u32 {
    match rate {
        3 => fixdiv(pitch, 0x000B_9C27),
        0 => fixdiv(pitch, 0x0005_CE14),
        _ => pitch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rate_factor_is_the_dsps() {
        // [C] traced in LLE mode (03.10): 11025 Hz, 15.66 kHz and 11.25 kHz samples
        assert_eq!(rate_factor(0x0AC4_4000), 0x7FFF);
        assert_eq!(rate_factor(0x0F55_0000), 0xB646);
        assert_eq!(rate_factor(0x0AEB_0000), 0x81CC);
    }

    #[test]
    fn the_division_helpers_leave_their_normaliser() {
        // [C] traced: each (dividend, divisor) and AC3's low word after the helper
        for (n, d, want) in [
            (22140, 100, 0x9C01),
            (16192, 127, 0xC081),
            (112_268, 127, 0x0401),
            (2984, 127, 0xF021),
            (31740, 127, 0x8101),
            (500_000, 50000, 0xCB01),
            (-12680, 40, 0xB001),
            (7168, 410, 0xCCC1),
        ] {
            assert_eq!(norm_ac3(n, d), Some(want), "{n} / {d}");
        }
        assert_eq!(norm_ac3(100, 127), None, "no shift, AC3 untouched");
    }

    #[test]
    fn fixed_point_basics() {
        assert_eq!(fixmul(0x1_0000, 0x1_2345), 0x1_2345);
        assert_eq!(fixdiv(0x1_0000, 0x1_0000), 0x1_0000);
        assert_eq!(div32(-7, 2), -3);
        assert_eq!(div32(7, -2), -3);
    }
}
