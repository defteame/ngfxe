// SPDX-License-Identifier: MPL-2.0

//! The DSP's accumulator arithmetic as the audio chain's routines and the synthesiser's output stage run it — SATD on
//! (sums saturated to 32 bits), FRCT on (products doubled), RDM = 0 (rounding by + 2^15) — on `i64`s standing for the
//! 40-bit accumulators. One copy, shared by the frequency-domain block, the FIRs, v4 and RM-37's high-pass.

/// Saturated to 32 bits.
#[inline]
pub(crate) fn sat32(v: i64) -> i64 {
    v.clamp(-0x8000_0000, 0x7FFF_FFFF)
}

/// Saturated to 16 bits.
#[inline]
pub(crate) fn sat16(v: i64) -> i16 {
    v.clamp(-0x8000, 0x7FFF) as i16
}

/// `rnd`: + 2^15, saturated, bits 15–0 cleared.
#[inline]
pub(crate) fn rnd(v: i64) -> i64 {
    sat32(v + 0x8000) & !0xFFFF
}

/// `HI(ACx)`.
#[inline]
pub(crate) fn hi16(v: i64) -> i16 {
    (v >> 16) as i16
}

/// An accumulator's bits 32–16 as the multiplier takes them.
#[inline]
pub(crate) fn hi17(v: i64) -> i64 {
    ((v >> 16) << 47) >> 47
}

/// A product with FRCT: `2ab`, saturated.
#[inline]
pub(crate) fn prod(a: i16, b: i16) -> i64 {
    sat32(2 * i64::from(a) * i64::from(b))
}

/// `MPYMR`: `HI(rnd(2ab))`.
#[inline]
pub(crate) fn mpymr(a: i16, b: i16) -> i16 {
    hi16(rnd(prod(a, b)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rounded_high_word_saturates_at_the_top() {
        // the synthesiser's output stage took the high word of a saturated value rounded so
        for (v, hi) in [
            (0, 0),
            (0x7FFF, 0),
            (0x8000, 1),
            (-0x8000, 0),
            (-0x8001, -1),
            (0x7FFF_7FFF, 0x7FFF),
            (0x7FFF_8000, 0x7FFF),
            (0x7FFF_FFFF, 0x7FFF),
            (-0x8000_0000, -0x8000),
        ] {
            assert_eq!(hi16(rnd(sat32(v))), hi, "{v:#x}");
        }
        // over the 32-bit range: + 2^15, the top saturated to 0x7FFF, else bits 31–16
        let mut v = i64::from(i32::MIN);
        while v <= i64::from(i32::MAX) {
            let r = v + 0x8000;
            let want = if r > 0x7FFF_FFFF {
                0x7FFF
            } else {
                ((r >> 16) & 0xFFFF) as u16 as i16
            };
            assert_eq!(hi16(rnd(sat32(v))), want, "{v:#x}");
            v += 0x1_2345;
        }
    }

    #[test]
    fn the_multipliers_seventeen_bits_are_sign_extended() {
        assert_eq!(hi17(0x0000_FFFF_0000), 0xFFFF);
        assert_eq!(hi17(0x0001_0000_0000), -0x1_0000);
        assert_eq!(hi17(0x0001_FFFF_0000), -1);
        assert_eq!(hi17(-0x1_0000), -1);
        // bits 32–16 taken and their sign extended, over the 40-bit range
        let mut v = -(1i64 << 39);
        while v < 1i64 << 39 {
            let h = (v >> 16) & 0x1_FFFF;
            assert_eq!(hi17(v), if h & 0x1_0000 != 0 { h - 0x2_0000 } else { h }, "{v:#x}");
            v += 0x0123_4567;
        }
    }
}
