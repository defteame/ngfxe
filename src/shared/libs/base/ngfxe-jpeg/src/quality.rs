// SPDX-License-Identifier: MPL-2.0

//! The IJG quality scale and a quantisation table scaled by it.

/// A quality on the IJG scale, 1 (the smallest stream) to 100 (the finest). Where an encoder's own quality is off the
/// scale, the encoder says what happens: [`Quality::new`] refuses it, [`Quality::clamped`] takes the nearer end.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Quality(u32);

impl Quality {
    /// `quality` if it is on the scale (1 to 100), else `None`.
    #[must_use]
    pub const fn new(quality: u32) -> Option<Quality> {
        if quality >= 1 && quality <= 100 {
            Some(Quality(quality))
        } else {
            None
        }
    }

    /// `quality`, taken to the nearer end of the scale when it is off it.
    #[must_use]
    pub fn clamped(quality: u32) -> Quality {
        Quality(quality.clamp(1, 100))
    }

    /// The scaling factor in percent, the IJG convention: `5000 / q` below 50, `200 - 2q` from 50 (100 % at 50, 0 %
    /// at 100).
    fn percent(self) -> u32 {
        let q = self.0;
        if q < 50 {
            5000u32.checked_div(q).unwrap_or(5000)
        } else {
            200u32.saturating_sub(q.saturating_mul(2))
        }
    }

    /// `table` scaled at this quality, each entry `(v × percent + 50) / 100` held to 1 to 255 (a baseline table's
    /// 8-bit entries); the order of the entries is kept.
    #[must_use]
    pub fn scale(self, table: &[u8; 64]) -> [u8; 64] {
        let percent = self.percent();
        let mut out = [0u8; 64];
        for (o, &v) in out.iter_mut().zip(table) {
            let scaled = u32::from(v).saturating_mul(percent).saturating_add(50) / 100;
            *o = u8::try_from(scaled.clamp(1, 255)).unwrap_or(u8::MAX);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CHROMA_QUANT, LUMA_QUANT};

    #[test]
    fn the_scale_has_two_ends() {
        assert_eq!(Quality::new(0), None);
        assert_eq!(Quality::new(101), None);
        assert_eq!(Quality::new(1), Some(Quality(1)));
        assert_eq!(Quality::new(100), Some(Quality(100)));
        assert_eq!(Quality::clamped(0), Quality(1));
        assert_eq!(Quality::clamped(255), Quality(100));
        assert_eq!(Quality::clamped(75), Quality(75));
    }

    #[test]
    fn fifty_is_the_tables_as_they_are() {
        assert_eq!(Quality(50).scale(&LUMA_QUANT), LUMA_QUANT);
        assert_eq!(Quality(50).scale(&CHROMA_QUANT), CHROMA_QUANT);
    }

    #[test]
    fn the_ends_hold_to_one_and_255() {
        // 100: every entry 1; 1: fifty times larger, every entry held to 255
        assert_eq!(Quality(100).scale(&LUMA_QUANT), [1; 64]);
        assert_eq!(Quality(1).scale(&LUMA_QUANT), [255; 64]);
        // 75: half, rounded (16 → 8, 11 → 6, 10 → 5)
        let t = Quality(75).scale(&LUMA_QUANT);
        assert_eq!(t[..3], [8, 6, 5]);
        // 25: twice (16 → 32)
        assert_eq!(Quality(25).scale(&LUMA_QUANT)[0], 32);
    }
}
