// SPDX-License-Identifier: MPL-2.0

//! The noise floor the MFI's receive path hears in LLE mode with no network, from `ngfxe-um`'s level model, in the
//! DSP's sample format (`ngfxe_ip_upp::mfi`).
//!
//! The samples \[D: `ngfxe_um::level`, `ngfxe_um::modem::channel::Channel::noise`\]: complex white Gaussian noise of
//! density [`ngfxe_um::NOISE_DBM`] (−110 dBm) over one symbol rate, from the channel's seeded generator, in
//! [`FORMAT`].
//!
//! The level \[S\] (16 LSB rms per component) is fixed: the DSP programs the AGC's gain into the RF die through the
//! SCU at every measurement (A 04.08 `0x01CEE7`, `0x01D232`), and with no network nothing applies it. The DSP takes a
//! window's power in 1/64 dB, subtracts its per-band, per-step gain table (the MCU's tuning, sent at boot) and picks
//! the AGC step from the previous one \[D: the code\]; with the gain unapplied, each step below the top reads 6 dB
//! high. At 16 LSB the AGC sits at its highest-gain step, as at the floor, and the RSSI reads −108 to −117 dBm on
//! RM-37's first band \[C: the runs\]. With the network on, the level is calibrated (the UPP node's `lle::air`).
//!
//! The MFI paces the samples (`ngfxe_ip_upp::mfi::MfiRx`: a block every 16 samples of a window the CTSI opens). HLE
//! mode builds none of this.

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_state::Visit;
use ngfxe_um::iq::{Iq, IqFormat};
use ngfxe_um::modem::channel::Channel;

/// The section's leaf (a flat name; LLE mode only).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mfi.air", STATE_VERSION);
/// Its version.
pub const STATE_VERSION: u32 = 1;

/// The air's fidelity: floor noise at a fixed level \[S\]; the RF die's gain and a signal come with the network (its
/// known-limitations row, `ngfxe-subsys-lead3::mfi.air`).
pub const FIDELITY: Fidelity = Fidelity {
    device: "mfi.air",
    rung: Rung::L1,
    target: Rung::L2,
};

/// The receive path's sample format: `osr` and `bits` from `ngfxe_ip_upp::mfi` \[D\]; the reference (a signal at
/// `ref_dbm` has amplitude `ref_amp`) \[S\].
pub const FORMAT: IqFormat = IqFormat {
    osr: 2,
    bits: 16,
    ref_dbm: -110,
    ref_amp: 16,
};

/// The noise density over one symbol rate, in hundredths of a dBm.
pub const FLOOR_CDBM: i32 = 100 * ngfxe_um::NOISE_DBM;

/// The generator's seed at build \[S\]: any fixed value, for deterministic runs.
pub const SEED: u64 = 0x0D32_4E4F_4953_4531;

/// The air at the noise floor.
#[derive(Visit, Clone, Debug, PartialEq, Eq)]
pub struct RxAir {
    /// The channel's SplitMix64 state (`ngfxe_digest::mix::SplitMix64`).
    #[state]
    pub rng: u64,
    /// Samples drawn.
    #[state]
    pub n_samples: u64,
}

impl Default for RxAir {
    fn default() -> RxAir {
        RxAir {
            rng: SEED,
            n_samples: 0,
        }
    }
}

impl RxAir {
    /// One block of `N` floor samples (`ngfxe_ip_upp::mfi::BLOCK_SAMPLES`) as (I, Q) pairs. Inlined: a call across the
    /// crate changes the device phase's register allocation.
    #[inline]
    pub fn block<const N: usize>(&mut self) -> [(i16, i16); N] {
        let mut ch = Channel::new(self.rng);
        let mut iq = [Iq::default(); N];
        ch.noise(&FORMAT, FLOOR_CDBM, &mut iq);
        self.rng = ch.rng.0;
        self.n_samples = self.n_samples.wrapping_add(N as u64);
        iq.map(|s| (s.i, s.q))
    }

    /// The report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "mfi.air   the noise floor ({} dBm over a symbol rate) at {} sample(s) a symbol, {}-bit words (a signal at {} \
             dBm {} LSB): {} sample(s) drawn",
            ngfxe_um::NOISE_DBM,
            FORMAT.osr,
            FORMAT.bits,
            FORMAT.ref_dbm,
            FORMAT.ref_amp,
            self.n_samples
        )
    }
}
