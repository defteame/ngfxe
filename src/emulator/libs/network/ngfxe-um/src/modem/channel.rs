// SPDX-License-Identifier: MPL-2.0

//! A seeded radio channel between a burst and a receive window, its randomness in state: additive white Gaussian noise
//! at a set Eb/N0, frequency and timing offsets, an optional static second path, and raw bit errors at a set rate,
//! whose RXQUAL class a receiver must report (45.008 §8.2.4; [`RXQUAL_EDGES_PPM`], [`RXQUAL_TEST_PPM`]).
//!
//! Integer only: the generator is `ngfxe-digest`'s SplitMix64 on a `u64`, the Gaussians Box–Muller over [`fixed::ln`]
//! and the sine table, the samples Q8 until rounded to the format's word width. The same seed and bursts give the same
//! samples on every host.
//!
//! **Eb/N0.** A GMSK signal of amplitude A carries Eb = A²·T; noise of N0 over the sample rate osr/T has a variance
//! of A²·osr/(2·Eb/N0) per component \[D\], at which a matched filter sees 2·Eb/N0 per bit, as for BPSK.
//! **Raw bit errors** are drawn on the burst's coded bits before modulation, so a receiver that demodulates the burst
//! cleanly sees exactly them: the injected rate is the "BER before channel decoding" RXQUAL measures, whatever the
//! receiver's demodulation performance \[S\].

use super::gmsk;
use crate::burst::{AirBurst, BITS};
use crate::fixed::{self, Cplx, Turns};
use crate::iq::{Iq, IqFormat};
use ngfxe_digest::mix::SplitMix64;

/// Two independent standard normal samples, Q16, from one draw of `rng`: its high half and its low.
fn gauss_pair(rng: &mut SplitMix64) -> (i32, i32) {
    let w = rng.next_u64();
    fixed::gauss_pair((w >> 32) as u32, w as u32)
}

/// A static second path: the burst again, `delay` τ later, scaled by `gain` (Q15: 32768 is 1).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct TwoPath {
    /// The second path's delay, τ.
    pub delay: i32,
    /// Its complex gain relative to the first path, Q15.
    pub gain: Cplx,
}

/// The channel: its generator and its settings.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Channel {
    /// The generator, a plain `u64` as saved.
    pub rng: SplitMix64,
    /// Additive white Gaussian noise at this Eb/N0, in hundredths of a decibel; `None`: no noise.
    pub ebn0_cdb: Option<i32>,
    /// A frequency offset added to every burst's, in Hz.
    pub freq: i32,
    /// A timing offset added to every burst's, in τ.
    pub timing: i32,
    /// A static second path.
    pub two_path: Option<TwoPath>,
    /// Raw bit errors: each coded bit of a burst is flipped before modulation with probability `flip`/2^32.
    pub flip: u32,
}

impl Channel {
    /// An ideal channel seeded with `seed`: no noise, offsets, second path or errors; the carrier phase is still
    /// random, as 45.004 §2.6's φ₀ is.
    #[must_use]
    pub const fn new(seed: u64) -> Channel {
        Channel {
            rng: SplitMix64(seed),
            ebn0_cdb: None,
            freq: 0,
            timing: 0,
            two_path: None,
            flip: 0,
        }
    }

    /// The noise's standard deviation per component for a signal of amplitude `amp_q8`, both Q8 LSB, by the Eb/N0
    /// relation above; 0 without noise.
    #[must_use]
    pub fn sigma_q8(&self, amp_q8: i32, osr: u8) -> u64 {
        let Some(cdb) = self.ebn0_cdb else { return 0 };
        let lin = u128::from(fixed::pow10_cdb(cdb)).max(1); // Eb/N0, Q32
        let a2 = u128::from(amp_q8.unsigned_abs()).pow(2);
        let var = ((a2 * u128::from(osr)) << 32) / (2 * lin);
        var.isqrt() as u64
    }

    /// `burst` through the channel into a receive window: `out[n]` is the sample at `start` + n·`fmt.step()` τ from
    /// the timeslot's nominal timing, in `fmt`. Returns the bits modulated: the burst's, with the injected errors.
    ///
    /// The generator's draws, in order: one per coded bit if `flip` is set, the carrier phase, then one Gaussian pair
    /// a sample if there is noise.
    pub fn receive(&mut self, burst: &AirBurst, fmt: &IqFormat, start: i32, out: &mut [Iq]) -> [u8; BITS] {
        let mut bits = burst.bits;
        if self.flip != 0 {
            for &(a, b) in burst.kind.coded() {
                for bit in &mut bits[a..b] {
                    if self.rng.next_u32() < self.flip {
                        *bit ^= 1;
                    }
                }
            }
        }
        let n = burst.kind.len();
        let phase0: Turns = self.rng.next_u32();
        let amp_q8 = fmt.amplitude_cdbm(burst.power_cdbm).saturating_mul(256);
        let offset = burst.timing + self.timing;
        let freq = i128::from(burst.freq) + i128::from(self.freq);
        let sigma = self.sigma_q8(amp_q8, fmt.osr) as i64;
        let step = fmt.step();
        let mut chunk = [Cplx::default(); 64];
        let mut second = [Cplx::default(); 64];
        let mut k0 = 0;
        while k0 < out.len() {
            let len = (out.len() - k0).min(64);
            let t0 = start + k0 as i32 * step - offset;
            gmsk::modulate(&gmsk::GSM, &bits[..n], fmt.osr, t0, amp_q8, phase0, &mut chunk[..len]);
            if let Some(tp) = self.two_path {
                gmsk::modulate(
                    &gmsk::GSM,
                    &bits[..n],
                    fmt.osr,
                    t0 - tp.delay,
                    amp_q8,
                    phase0,
                    &mut second[..len],
                );
                for (c, s) in chunk[..len].iter_mut().zip(&second[..len]) {
                    let re = i64::from(s.re) * i64::from(tp.gain.re) - i64::from(s.im) * i64::from(tp.gain.im);
                    let im = i64::from(s.re) * i64::from(tp.gain.im) + i64::from(s.im) * i64::from(tp.gain.re);
                    c.re = c.re.saturating_add(((re + (1 << 14)) >> 15) as i32);
                    c.im = c.im.saturating_add(((im + (1 << 14)) >> 15) as i32);
                }
            }
            for (j, c) in chunk[..len].iter().enumerate() {
                let t = i128::from(start + (k0 + j) as i32 * step);
                let mut v = *c;
                if freq != 0 {
                    // 2π·f·t: t in τ is t·T/64 = t·6/(1625000·64) s, so turns = f·t·3·2^32/52,000,000
                    let turns = (freq * t * 3 * (1i128 << 32)).div_euclid(52_000_000) as u64 as u32;
                    v = fixed::rotate(v, turns);
                }
                let (mut re, mut im) = (i64::from(v.re), i64::from(v.im));
                if sigma != 0 {
                    let (zi, zq) = gauss_pair(&mut self.rng);
                    re += (sigma * i64::from(zi) + (1 << 15)) >> 16;
                    im += (sigma * i64::from(zq) + (1 << 15)) >> 16;
                }
                let q = |x: i64| fmt.clamp(((x + 128) >> 8).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32);
                out[k0 + j] = Iq { i: q(re), q: q(im) };
            }
            k0 += len;
        }
        bits
    }

    /// A receive window on an unused carrier: complex white Gaussian noise whose spectral density over one symbol rate
    /// (1/T = 270.833 kHz) is `power_cdbm` hundredths of a dBm, [`crate::level`]'s noise floor and the density
    /// [`Channel::receive`] adds under a burst at Eb/N0 = P − `power_cdbm`. White at the sample rate, its samples hold
    /// `osr` times that power: a variance of A²·osr/2 per component, A the amplitude of a signal at `power_cdbm`
    /// \[D: [`Channel::sigma_q8`] at Eb/N0 = 1\].
    ///
    /// The generator's draws: one Gaussian pair a sample.
    pub fn noise(&mut self, fmt: &IqFormat, power_cdbm: i32, out: &mut [Iq]) {
        let amp_q8 = fmt.amplitude_cdbm(power_cdbm).saturating_mul(256);
        let a2 = u128::from(amp_q8.unsigned_abs()).pow(2);
        let sigma = (a2 * u128::from(fmt.osr) / 2).isqrt() as i64;
        for o in out.iter_mut() {
            let (zi, zq) = gauss_pair(&mut self.rng);
            let re = (sigma * i64::from(zi) + (1 << 15)) >> 16;
            let im = (sigma * i64::from(zq) + (1 << 15)) >> 16;
            let q = |x: i64| fmt.clamp(((x + 128) >> 8).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32);
            *o = Iq { i: q(re), q: q(im) };
        }
    }
}

/// The raw bit-error rates that divide the RXQUAL classes, in parts per million: RXQUAL_0 below 0.2 %, RXQUAL_1 to
/// 0.4 %, … RXQUAL_7 above 12.8 % (45.008 §8.2.4). The clause leaves the edges open; a rate on one takes the higher
/// class \[S\].
pub const RXQUAL_EDGES_PPM: [u32; 7] = [2_000, 4_000, 8_000, 16_000, 32_000, 64_000, 128_000];

/// The class of a raw bit-error rate in parts per million (45.008 §8.2.4).
#[must_use]
pub fn rxqual(ber_ppm: u32) -> u8 {
    RXQUAL_EDGES_PPM.iter().filter(|&&e| ber_ppm >= e).count() as u8
}

/// For each RXQUAL class, the "range of actual BER" 45.008 §8.2.4 tests it at under static conditions, in parts per
/// million: below 0.1 %, 0.26–0.30 %, 0.51–0.64 %, 1.0–1.3 %, 1.9–2.7 %, 3.8–5.4 %, 7.6–11.0 %, above 15.0 % (closed
/// here at 20 % \[S\]).
pub const RXQUAL_TEST_PPM: [(u32, u32); 8] = [
    (0, 1_000),
    (2_600, 3_000),
    (5_100, 6_400),
    (10_000, 13_000),
    (19_000, 27_000),
    (38_000, 54_000),
    (76_000, 110_000),
    (150_000, 200_000),
];

/// The [`Channel::flip`] probability of a raw bit-error rate of `ppm` parts per million (at most 10^6).
#[must_use]
pub const fn flip_of_ppm(ppm: u32) -> u32 {
    let p = if ppm > 1_000_000 { 1_000_000 } else { ppm as u64 };
    let f = (p << 32) / 1_000_000;
    if f > u32::MAX as u64 { u32::MAX } else { f as u32 }
}

/// The [`Channel::flip`] probability at the middle of RXQUAL class `class`'s test range.
#[must_use]
pub fn rxqual_flip(class: u8) -> u32 {
    let (lo, hi) = RXQUAL_TEST_PPM[usize::from(class.min(7))];
    flip_of_ppm((lo + hi) / 2)
}
