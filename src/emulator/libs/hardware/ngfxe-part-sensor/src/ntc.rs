// SPDX-License-Identifier: MPL-2.0

//! An NTC thermometer on a divider (the Nokia 5140's): the NTC at the foot of a divider from a supply, the divider's
//! two ends read by the power chip's converter. For a temperature a person sets, the supply end reads its fixed level
//! and the NTC's end `supply · R / (r_top + R)`, with the NTC's resistance by its B equation,
//! `R = R25 · e^(B·(1/T − 1/T25))`. That is the inverse of what the phone computes from the two readings, so the phone
//! shows the temperature set, within a reading's rounding.
//!
//! Integers only: the exponential is in Q40 fixed point (a power of two times a Taylor series on `[0, ln 2)`).

use ngfxe_emu_core::surface::sensor::SensorSetting;

/// The divider and the NTC, as the board gives them (`ngfxe_desc::companion::uem::UemThermometer`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct NtcConfig {
    /// What the supply end reads.
    pub supply_reading: u16,
    /// The divider's resistor above the NTC, ohms.
    pub r_top_ohm: u32,
    /// The NTC's resistance at 25 °C, ohms.
    pub r25_ohm: u32,
    /// The NTC's B constant, kelvin.
    pub beta_k: u16,
}

/// The temperatures a person may set, tenths of a degree Celsius: −40 °C to +125 °C (the NTC's range \[S\]), the
/// setting's range (`SensorSetting::TEMPERATURE`).
pub const RANGE_TENTHS: (i32, i32) = (SensorSetting::TEMPERATURE.min, SensorSetting::TEMPERATURE.max);

/// One in Q40.
const ONE: i128 = 1 << 40;
/// ln 2 in Q40.
const LN2: i128 = 762_123_384_786;

/// e^x for `x` in Q40.
fn exp_q40(x: i128) -> i128 {
    let k = x.div_euclid(LN2);
    let r = x - k * LN2;
    // e^r, 0 <= r < ln 2: the series' terms fall below one unit well within 24 terms
    let (mut sum, mut term) = (ONE, ONE);
    for n in 1..24 {
        term = term * r / ONE / n;
        if term == 0 {
            break;
        }
        sum += term;
    }
    if k >= 0 { sum << k } else { sum >> (-k) }
}

/// The NTC's end's reading at `tenths_c` (clamped to [`RANGE_TENTHS`]), rounded.
#[must_use]
pub fn sense_reading(cfg: &NtcConfig, tenths_c: i32) -> u16 {
    let t = tenths_c.clamp(RANGE_TENTHS.0, RANGE_TENTHS.1);
    // the temperatures in twentieths of a kelvin: T = (2 t + 5463) / 20, T25 = 5963 / 20
    let tu = i128::from(2 * t + 5463);
    let t25u: i128 = 5963;
    // x = B (1/T - 1/T25) = B · 20 (T25u - Tu) / (Tu · T25u)
    let x = (i128::from(cfg.beta_k) * 20 * (t25u - tu) * ONE) / (tu * t25u);
    let r = i128::from(cfg.r25_ohm) * exp_q40(x);
    let top = i128::from(cfg.r_top_ohm) * ONE;
    let s = i128::from(cfg.supply_reading);
    let b = (2 * s * r + (top + r)) / (2 * (top + r));
    u16::try_from(b).unwrap_or(u16::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIVIDER: NtcConfig = NtcConfig {
        supply_reading: 800,
        r_top_ohm: 68_000,
        r25_ohm: 10_000,
        beta_k: 3380,
    };

    /// The exponential within a part in a million of its true value over the range used.
    #[test]
    fn the_exponential_is_close() {
        for (x_milli, want) in [
            (0, 1.0f64),
            (1000, core::f64::consts::E),
            (-1000, 1.0 / core::f64::consts::E),
            (2500, 12.182_493_960_703_473),
            (-3000, 0.049_787_068_367_863_944),
        ] {
            let got = exp_q40(i128::from(x_milli) * ONE / 1000) as f64 / ONE as f64;
            assert!((got / want - 1.0).abs() < 1e-6, "{x_milli}: {got} {want}");
        }
    }

    /// The 5140's divider: at 25 °C it gives 10k of 78k of the supply (103), colder reads higher and warmer lower,
    /// and six readings match the NTC's equation worked out apart.
    #[test]
    fn the_readings_follow_the_ntc() {
        assert_eq!(sense_reading(&DIVIDER, 250), 103);
        let mut last = u16::MAX;
        for t in (-400..=1250).step_by(50) {
            let b = sense_reading(&DIVIDER, t);
            // falling, and strictly over the range a person lives in
            assert!(b <= last && (b < last || t > 800), "{t}: {b} {last}");
            last = b;
        }
        // the readings the NTC's equation gives, worked out apart (800 R / (68k + R), R = 10k e^(3380 (1/T -
        // 1/298.15))): 419.64, 234.65, 169.14, 102.56, 69.30 and 34.23, rounded
        for (t, want) in [(-200, 420), (0, 235), (100, 169), (250, 103), (370, 69), (600, 34)] {
            assert_eq!(sense_reading(&DIVIDER, t), want, "{t}");
        }
        assert_eq!(sense_reading(&DIVIDER, -1000), sense_reading(&DIVIDER, -400));
    }
}
