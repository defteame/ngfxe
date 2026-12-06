// SPDX-License-Identifier: MPL-2.0

//! The downlink heard **continuously**: the carrier a handset is tuned to, sample by sample at machine ticks, for a
//! receive path that streams like the MFI (`ngfxe_ip_upp::mfi`: a window from a strobe, 2 samples a symbol, in blocks
//! the DSP reads). [`Bts::receive`] gives one timeslot's burst in one window instead.
//!
//! **Where each sample comes from** \[D\]: a sample at tick `t` falls in frame `k = t / ticks_per_frame` (frames begin
//! at `k · ticks_per_frame`, [`Bts::advance`]), in timeslot `tn`, `u` τ past the timeslot's start ([`TAU_PER_SLOT`]).
//! It is timeslot `tn`'s burst in frame `k`, modulated (45.004, `ngfxe_um::modem::gmsk`) and read `u` τ from its
//! nominal timing (bit 0's instant at the timeslot's start, `ngfxe_um::iq`); past its 148 bits, the modulator's
//! continuation into the guard period. Another carrier, a tick outside the frame on the air, or no frame yet gives the
//! noise floor alone.
//!
//! **The randomness depends on where a sample falls, not on who asks** \[S\]: each burst's carrier phase φ₀ (45.004
//! §2.6) and bit errors (`--net ber=`) are keyed by the channel's seed, the frame count and the timeslot; each sample's
//! thermal noise (`ngfxe_um::level`'s noise floor, item 4) by the seed and the tick. So a sample is the same however
//! often and in whatever pieces it is heard, a restored machine hears what the saved one would, and hearing (`&self`)
//! leaves the channel's generator, and so [`Bts::receive`], untouched.
//!
//! **The level** comes from `fmt`'s reference, the receive chain's gain the caller sets, as for [`Bts::receive`].

use ngfxe_digest::mix::splitmix64;
use ngfxe_um::burst::BITS;
use ngfxe_um::fixed::{self, Turns};
use ngfxe_um::iq::{Iq, IqFormat};
use ngfxe_um::modem::gmsk;
use ngfxe_um::{NOISE_DBM, modem::channel::flip_of_ppm};

use super::Bts;

/// Fine time units (τ = T/64) in a TDMA frame: 1,250 bit periods (45.002 §4.3.1, §5.2.1).
pub const TAU_PER_FRAME: u64 = 1_250 * 64;
/// τ in a timeslot: 156.25 bit periods.
pub const TAU_PER_SLOT: u64 = TAU_PER_FRAME / 8;

/// The generator's salts: the carrier phase, the bit errors, the noise.
const SALT_PHASE: u64 = 0x5048_4153_4530_0001;
const SALT_FLIP: u64 = 0x464C_4950_5330_0002;
const SALT_NOISE: u64 = 0x4E4F_4953_4530_0003;

/// The counter-based generator's draw for `(seed, salt, a, b)`: the counters mixed in turn, each through SplitMix64's
/// output (its finaliser over `key + γ`).
const fn keyed(seed: u64, salt: u64, a: u64, b: u64) -> u64 {
    splitmix64(
        splitmix64(seed ^ salt)
            .wrapping_add(a)
            .wrapping_mul(0xD1B5_4A32_D192_ED03)
            ^ b,
    )
}

/// A hearing's samples, counted by what they held.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Hearing {
    /// Samples of the cell's bursts.
    pub burst: u32,
    /// Samples of a carrier nobody transmits on, or before the first frame (the noise floor alone).
    pub quiet: u32,
    /// Samples at ticks outside the frame on the air (the noise floor alone; heard too early or too late).
    pub outside: u32,
}

/// τ into a frame of `tpf` ticks at `ticks` into it: `ticks · TAU_PER_FRAME / tpf`, in 64 bits when the product fits
/// (equal to the 128-bit division, without its library call per sample); `None` when the result does not fit 64 bits.
fn tau_of(ticks: u64, tpf: u64) -> Option<u64> {
    match ticks.checked_mul(TAU_PER_FRAME) {
        Some(n) => Some(n / tpf),
        None => u64::try_from(u128::from(ticks) * u128::from(TAU_PER_FRAME) / u128::from(tpf)).ok(),
    }
}

impl Bts {
    /// The count (machine ticks / ticks per frame) of the frame on the air; `None` before the first push.
    #[must_use]
    pub const fn frame_count(&self) -> Option<u64> {
        if self.started {
            Some(self.next.wrapping_sub(1))
        } else {
            None
        }
    }

    /// Carrier `arfcn` heard continuously: `out[k]` is the sample at machine tick `t0 + k · step`, in format `fmt`. The
    /// ticks should fall in the frame on the air, so a receive path hears its samples before [`Bts::advance`] moves on;
    /// a sample outside it is the noise floor alone (counted).
    pub fn hear(&self, arfcn: u16, fmt: &IqFormat, t0: u64, step: u64, out: &mut [Iq]) -> Hearing {
        let mut h = Hearing::default();
        let tpf = self.layout.ticks_per_frame.max(1);
        let seed = self.cfg.seed;
        let amp_noise = fmt.amplitude_cdbm(100 * NOISE_DBM).saturating_mul(256);
        let sigma = if self.cfg.noise_floor {
            (u128::from(amp_noise.unsigned_abs()).pow(2) * u128::from(fmt.osr) / 2).isqrt() as i64
        } else {
            0
        };
        let on_air = self.frame_count().filter(|_| arfcn == self.layout.arfcn);
        let flip = flip_of_ppm(self.cfg.ber_ppm);
        let tau_step = gmsk::TAU_PER_SYMBOL / i32::from(fmt.osr.max(1));
        let mut k = 0;
        while k < out.len() {
            let t = t0.wrapping_add(step.wrapping_mul(k as u64));
            let frame = t / tpf;
            // the samples of one burst in a run: the same frame and timeslot
            let (run, tn, u) = match on_air {
                Some(f) if f == frame => {
                    let tau = tau_of(t - frame * tpf, tpf).unwrap_or(0);
                    let tn = (tau / TAU_PER_SLOT).min(7);
                    let u = tau - tn * TAU_PER_SLOT;
                    // how many more samples stay in this timeslot of this frame
                    let slot_end = (tn + 1) * TAU_PER_SLOT;
                    let mut n = 1;
                    while k + n < out.len() {
                        let t2 = t0.wrapping_add(step.wrapping_mul((k + n) as u64));
                        if t2 / tpf != frame {
                            break;
                        }
                        if tau_of(t2 - frame * tpf, tpf).unwrap_or(u64::MAX) >= slot_end {
                            break;
                        }
                        n += 1;
                    }
                    (n, Some(tn as u8), u)
                }
                Some(_) => {
                    h.outside = h.outside.saturating_add(1);
                    (1, None, 0)
                }
                None => {
                    h.quiet = h.quiet.saturating_add(1);
                    (1, None, 0)
                }
            };
            let seg = &mut out[k..k + run];
            match tn {
                Some(tn) => {
                    h.burst = h.burst.saturating_add(run as u32);
                    let b = &self.air[usize::from(tn)];
                    let n = b.kind.len();
                    let mut bits = b.bits;
                    if flip != 0 {
                        let mut i = 0u64;
                        for &(a, e) in b.kind.coded() {
                            for bit in &mut bits[a..e] {
                                if (keyed(seed, SALT_FLIP, frame, u64::from(tn) << 8 | i) >> 32) < u64::from(flip) {
                                    *bit ^= 1;
                                }
                                i += 1;
                            }
                        }
                    }
                    let phase0 = (keyed(seed, SALT_PHASE, frame, u64::from(tn)) >> 32) as Turns;
                    let amp = fmt.amplitude_cdbm(b.power_cdbm).saturating_mul(256);
                    let start = i32::try_from(u).unwrap_or(i32::MAX).saturating_sub(b.timing);
                    let mut chunk = [fixed::Cplx::default(); 64];
                    let mut j = 0;
                    while j < seg.len() {
                        let len = (seg.len() - j).min(chunk.len());
                        let s0 = start.saturating_add(tau_step.saturating_mul(j as i32));
                        gmsk::modulate(
                            &gmsk::GSM,
                            &bits[..n.min(BITS)],
                            fmt.osr,
                            s0,
                            amp,
                            phase0,
                            &mut chunk[..len],
                        );
                        for (m, c) in chunk[..len].iter().enumerate() {
                            let ts = t0.wrapping_add(step.wrapping_mul((k + j + m) as u64));
                            seg[j + m] = sample(fmt, i64::from(c.re), i64::from(c.im), sigma, seed, ts);
                        }
                        j += len;
                    }
                }
                None => {
                    for (m, o) in seg.iter_mut().enumerate() {
                        let ts = t0.wrapping_add(step.wrapping_mul((k + m) as u64));
                        *o = sample(fmt, 0, 0, sigma, seed, ts);
                    }
                }
            }
            k += run;
        }
        h
    }
}

/// A sample: the signal `(re, im)` (Q8 LSB) plus the noise floor's draw for tick `t` (σ Q8 LSB a component), rounded
/// to `fmt`'s word.
fn sample(fmt: &IqFormat, re: i64, im: i64, sigma: i64, seed: u64, t: u64) -> Iq {
    let (mut re, mut im) = (re, im);
    if sigma != 0 {
        let w = keyed(seed, SALT_NOISE, t, 0);
        let (zi, zq) = fixed::gauss_pair((w >> 32) as u32, w as u32);
        re += (sigma * i64::from(zi) + (1 << 15)) >> 16;
        im += (sigma * i64::from(zq) + (1 << 15)) >> 16;
    }
    let q = |x: i64| fmt.clamp(((x + 128) >> 8).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32);
    Iq { i: q(re), q: q(im) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tau_in_64_bits_is_the_128_bit_quotient() {
        let wide =
            |ticks: u64, tpf: u64| u64::try_from(u128::from(ticks) * u128::from(TAU_PER_FRAME) / u128::from(tpf)).ok();
        for tpf in [1u64, 120_000, 10_800_000, u64::MAX] {
            for ticks in [
                0u64,
                1,
                119_999,
                10_799_999,
                1 << 40,
                u64::MAX / TAU_PER_FRAME,
                u64::MAX / TAU_PER_FRAME + 1,
                u64::MAX,
            ] {
                assert_eq!(tau_of(ticks, tpf), wide(ticks, tpf), "{ticks} {tpf}");
            }
        }
    }
}
