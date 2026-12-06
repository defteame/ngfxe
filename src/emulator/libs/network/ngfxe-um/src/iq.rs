// SPDX-License-Identifier: MPL-2.0

//! Complex baseband samples ([`Iq`]) and their format ([`IqFormat`]): the radio boundary below
//! [`AirBurst`](crate::burst::AirBurst), what a burst modem hands the MFI. Samples cross it as a slice of [`Iq`], an
//! [`IqFormat`] and the first sample's time `start`, in τ relative to the timeslot's nominal burst timing (t' = 0 of
//! 45.004 §2.5, bit 0's instant), the samples `step()` τ apart.
//!
//! [`IqFormat`] holds rate, word width and scaling as values, so the modem's mathematics serves any format. The MFI's
//! are bound in `ngfxe-subsys-lead3` and `ngfxe-node-upp`: the receive path's 2 samples a symbol and 16-bit components
//! (`ngfxe_ip_upp::mfi` \[D\]) with its reference level \[S\] (the subsystem's `rx::FORMAT`, the node's
//! `lle::air::cell_format`), and the transmit path's as the network's receiver takes them (`lle::air::TX_FORMAT`).

use crate::fixed;

/// A sample format.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct IqFormat {
    /// Samples per symbol period T: 1, 2, 4, 8, 16, 32 or 64 (the modem's time grid is τ = T/64).
    pub osr: u8,
    /// Bits per component, 2..=16: each component is clamped to −2^(bits−1)..2^(bits−1) − 1.
    pub bits: u8,
    /// The received power, in dBm, at which a GMSK signal has amplitude `ref_amp`: the receive chain's gain, which
    /// the caller's AGC sets.
    pub ref_dbm: i16,
    /// The amplitude, in LSB, of a signal at `ref_dbm`.
    pub ref_amp: i32,
}

impl IqFormat {
    /// The time between samples, in τ.
    #[must_use]
    pub const fn step(&self) -> i32 {
        crate::modem::gmsk::TAU_PER_SYMBOL / self.osr as i32
    }

    /// The amplitude, in LSB, of a signal at `power_cdbm` hundredths of a dBm: `ref_amp`·10^((power − ref)/20),
    /// rounded.
    #[must_use]
    pub fn amplitude_cdbm(&self, power_cdbm: i32) -> i32 {
        let cdb = i64::from(power_cdbm) - 100 * i64::from(self.ref_dbm);
        let ratio = fixed::amplitude_cdb(cdb.clamp(-30_000, 30_000) as i32);
        let a = (i128::from(self.ref_amp) * i128::from(ratio) + (1 << 31)) >> 32;
        a.clamp(0, i128::from(i32::MAX)) as i32
    }

    /// A component value clamped to the word width.
    #[must_use]
    pub const fn clamp(&self, v: i32) -> i16 {
        let hi = (1i32 << (self.bits - 1)) - 1;
        let lo = -(1i32 << (self.bits - 1));
        (if v > hi {
            hi
        } else if v < lo {
            lo
        } else {
            v
        }) as i16
    }
}

/// One complex sample.
#[derive(Copy, Clone, Default, PartialEq, Eq, Hash, Debug)]
pub struct Iq {
    /// In phase.
    pub i: i16,
    /// Quadrature.
    pub q: i16,
}
