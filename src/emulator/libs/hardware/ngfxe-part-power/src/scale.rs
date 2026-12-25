// SPDX-License-Identifier: MPL-2.0

//! How a phone's software turns its converter's counts into volts and amps ([`Scale`]). The lines differ from phone to
//! phone, so a board brings its own; the UPP phones' are [`crate::battery`]'s constants.

/// The straight lines a phone's software reads VBAT and ICHAR by, where the phone holds no calibration of its own.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Scale {
    /// VBAT at count 0, µV.
    pub vbat_uv: u32,
    /// VBAT's step a count, µV.
    pub vbat_uv_per_count: u32,
    /// ICHAR at count 0, µA.
    pub ichar_ua: u32,
    /// ICHAR's step a count, µA.
    pub ichar_ua_per_count: u32,
}

impl Scale {
    /// Millivolts as the converter reads them on VBAT: the nearest count, 0 to `0x3FF`.
    #[must_use]
    pub const fn vbat_count(&self, mv: u32) -> u16 {
        let step = self.vbat_uv_per_count as u64;
        let above = (mv as u64 * 1000).saturating_sub(self.vbat_uv as u64);
        if step == 0 || above == 0 {
            return 0;
        }
        let count = (above + step / 2) / step;
        if count > 0x3FF { 0x3FF } else { count as u16 }
    }

    /// A VBAT count in millivolts, to the nearest.
    #[must_use]
    pub const fn vbat_mv(&self, count: u16) -> u32 {
        (self.vbat_uv + count as u32 * self.vbat_uv_per_count + 500) / 1000
    }

    /// An ICHAR count in whole milliamps.
    #[must_use]
    pub const fn ichar_ma(&self, count: u16) -> u32 {
        (self.ichar_ua + count as u32 * self.ichar_ua_per_count) / 1000
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 7610's lines.
    const S: Scale = Scale {
        vbat_uv: 2_508_392,
        vbat_uv_per_count: 2_881,
        ichar_ua: 4_080,
        ichar_ua_per_count: 1_401,
    };

    /// Every count's voltage reads back as that count; past either end the reading stays at the end.
    #[test]
    fn a_count_s_voltage_reads_back() {
        for count in 0..=0x3FF {
            assert_eq!(S.vbat_count(S.vbat_mv(count)), count);
        }
        assert_eq!((S.vbat_count(0), S.vbat_count(2_508)), (0, 0));
        assert_eq!((S.vbat_count(9_000), S.vbat_count(u32::MAX)), (0x3FF, 0x3FF));
        assert_eq!((S.vbat_mv(0x0228), S.ichar_ma(0x0180), S.ichar_ma(4)), (4_099, 542, 9));
        assert_eq!(
            (Scale::default().vbat_count(4_000), Scale::default().vbat_mv(7)),
            (0, 0)
        );
    }

    /// The UPP phones' constants as a [`Scale`] give the readings [`crate::vbat_raw`] and [`crate::vbat_mv`] give.
    #[test]
    fn the_upp_phones_constants_are_one_of_them() {
        let upp = Scale {
            vbat_uv: crate::VBAT_OFFSET_MV * 1000,
            vbat_uv_per_count: crate::VBAT_UV_PER_LSB,
            ichar_ua: 0,
            ichar_ua_per_count: crate::ICHAR_UA_PER_LSB,
        };
        for mv in 2_500..5_500 {
            assert_eq!(upp.vbat_count(mv), crate::vbat_raw(mv), "{mv} mV");
        }
        for count in 0..=0x3FF {
            assert_eq!(upp.vbat_mv(count), crate::vbat_mv(count), "count {count}");
        }
    }
}
