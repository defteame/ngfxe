// SPDX-License-Identifier: MPL-2.0

//! What a receiver measures of the power on the air: a burst's power at the handset's antenna, the energy of a receive
//! window's samples, and 3GPP TS 45.008 §8.1.4's received signal level, RXLEV.
//!
//! **The model**, held by this crate's tests; in LLE mode the handset's DSP code measures against it, which checks the
//! calibration end to end:
//!
//! 1. **The level.** A burst's power at the antenna is its [`AirBurst::power_cdbm`](crate::burst::AirBurst). A cell
//!    configured at `rxlev` dBm (`--net rxlev=`, whole dBm) is put **half a decibel up**, at the middle of the 1 dB
//!    interval [rxlev, rxlev + 1) that 45.008 §8.1.4 maps to RXLEV = rxlev + 111 ([`centre_cdbm`]): a receiver
//!    measuring within ±0.5 dB reports the configured RXLEV, and an exact one is not left on a class edge \[D\].
//! 2. **The gain.** The receive chain's gain (the AGC, set by the caller's MFI binding) is the sample format's
//!    reference: a GMSK signal of power P has amplitude A = ref_amp·10^((P − ref_dbm)/20) LSB
//!    ([`IqFormat::amplitude_cdbm`]). GMSK's envelope is constant (45.004 §2.6), so every sample has |s|² = A² up to
//!    rounding.
//! 3. **The measurement.** A receiver that knows its gain reads P = ref_dbm + 10·log10(E / ref_amp²) from the mean
//!    sample energy E ([`cdbm_of_energy`]) and reports its class ([`rxlev`]).
//! 4. **The noise floor.** Thermal noise of spectral density N0 = [`NOISE_DBM`](crate::NOISE_DBM) over one symbol
//!    rate (1/T = 270.833 kHz) is under every window: alone on an unused carrier
//!    ([`Channel::noise`](crate::modem::channel::Channel::noise)), under a burst at Eb/N0 = P − NOISE_DBM
//!    ([`Channel::receive`](crate::modem::channel::Channel::receive) with `ebn0_cdb`). White at the sample rate, it
//!    puts osr times that power in the samples: an unfiltered quiet carrier reads NOISE_DBM + 10·log10(osr) (−104 dBm
//!    at 4 samples a symbol), one filtered to the symbol rate NOISE_DBM; a burst reads P plus
//!    10·log10(1 + osr·10^((NOISE_DBM − P)/10)) dB, 0.017 dB at −80 dBm and 4 samples a symbol, 0.0017 dB at −70
//!    \[D\].
//!
//! Integer arithmetic only ([`crate::fixed`]).

use crate::fixed;
use crate::iq::{Iq, IqFormat};

/// The received signal level of a power of `cdbm` hundredths of a dBm (45.008 §8.1.4): RXLEV 0 below −110 dBm,
/// n for −111 + n ≤ P < −110 + n dBm (n = 1..62), 63 from −48 dBm up.
#[must_use]
pub const fn rxlev(cdbm: i32) -> u8 {
    let n = cdbm.div_euclid(100) + 111;
    if n < 0 {
        0
    } else if n > 63 {
        63
    } else {
        n as u8
    }
}

/// Where the network puts a cell configured at `dbm` whole dBm, in hundredths of a dBm: the middle of [dbm, dbm + 1),
/// so its RXLEV is `rxlev(100·dbm)` with half a decibel to spare either way.
#[must_use]
pub const fn centre_cdbm(dbm: i32) -> i32 {
    100 * dbm + 50
}

/// The summed energy Σ(i² + q²) of a window's samples.
#[must_use]
pub fn energy(iq: &[Iq]) -> u64 {
    iq.iter()
        .map(|s| {
            let (i, q) = (i64::from(s.i), i64::from(s.q));
            (i * i + q * q) as u64
        })
        .sum()
}

/// The power a receiver that knows its gain reads from `n` samples of summed energy `sum` in `fmt`:
/// ref_dbm + 10·log10(sum / (n·ref_amp²)) in hundredths of a dBm, rounded; `None` for no energy, no samples or no
/// reference amplitude.
#[must_use]
pub fn cdbm_of_energy(fmt: &IqFormat, sum: u64, n: usize) -> Option<i32> {
    if sum == 0 || n == 0 || fmt.ref_amp <= 0 {
        return None;
    }
    // ln(sum / (n·ref_amp²)) in Q32, a logarithm per factor so no product overflows
    let amp = u64::from(fmt.ref_amp.unsigned_abs());
    let l = i128::from(fixed::ln(sum, 0)) - i128::from(fixed::ln(n as u64, 0)) - 2 * i128::from(fixed::ln(amp, 0));
    // hundredths of a dB: 1000·log10(ratio) = 1000·ln(ratio)/ln 10, ln 10 in Q32
    let ln10 = fixed::LN10_Q60 >> 28;
    let x = l * 1000;
    let cdb = if x >= 0 {
        (x + ln10 / 2) / ln10
    } else {
        (x - ln10 / 2) / ln10
    };
    Some(100 * i32::from(fmt.ref_dbm) + cdb.clamp(-100_000, 100_000) as i32)
}

/// The power a receiver reads from a whole window ([`cdbm_of_energy`] over its samples).
#[must_use]
pub fn window_cdbm(fmt: &IqFormat, iq: &[Iq]) -> Option<i32> {
    cdbm_of_energy(fmt, energy(iq), iq.len())
}
