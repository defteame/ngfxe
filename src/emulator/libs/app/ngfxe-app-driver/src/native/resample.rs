// SPDX-License-Identifier: MPL-2.0

//! The steered resampler: 16 kHz mono in, the output device's rate out, the ratio nudged by at most ±0.5 % toward the
//! ring's target fill, so the device clock and the pacer's clock may drift apart indefinitely without the ring running
//! dry or over.
//!
//! As measured `[C]`: a 50 ms target (30 ms left 0.1 ms of margin under load), and a resync: after a stall the catch-up
//! burst would sit in the ring indefinitely (the ±0.5 % steer drains 50 ms in ~10 s), so a fill past twice the target
//! is trimmed back to the target, counted apart from overflow ([`resync_excess`]); a flush on pause and restore starts
//! it over, and neither is an underrun ([`Steered::unprime`]).
//!
//! The ring is longer than twice the target: at exactly twice, it is full where the resync would trim, so the resync
//! never fires and the producer's overflow trims instead (`[C]`, 60 s paced on a loaded host: 0 trims, 45,884 samples
//! of overflow). The room above the trim is headroom, never latency: the steer holds the fill at the target. It is 4.5
//! s because a held queue (up to 2 s) is the target, and the trim at twice that must still come before overflow
//! ([`Steered::set_target`]).
//!
//! Linear interpolation: the phone's mixer runs at 16 kHz and its tones are well under 4 kHz, so a polyphase low-pass
//! is not needed. The web worklet (`@ngfxe/core`'s `src/audio-worklet.ts`) is a line-for-line twin.

/// The largest correction of the nominal ratio (±0.5 %).
pub(crate) const MAX_STEER: f64 = 0.005;
/// The ring's length, milliseconds of 16 kHz input: room past twice the largest target (a queue's 2 s), so the resync's
/// trim comes before overflow. The web worklet's twin: `@ngfxe/core`'s `src/audio-ring.ts`.
pub(crate) const RING_MS: u32 = 4_500;

/// How many input samples to drop before rendering (the resync): the excess over the target once the fill has passed
/// twice the target and the output is primed; 0 otherwise.
#[must_use]
pub(crate) fn resync_excess(fill: usize, target: usize, primed: bool) -> usize {
    if primed && fill > 2 * target { fill - target } else { 0 }
}
/// Correction per unit of relative fill error: half the target off gives the full ±0.5 %.
const GAIN: f64 = 0.01;
/// Weight of the newest fill reading in the running average (a time constant of about 20 callbacks).
const SMOOTHING: f64 = 0.05;

/// What one [`Steered::render`] call did.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Rendered {
    /// The ring ran dry after it had been primed.
    pub(crate) underrun: bool,
    /// Output samples filled with silence because of it.
    pub(crate) missing: usize,
}

/// The resampler's state.
#[derive(Clone, Debug)]
pub(crate) struct Steered {
    step: f64,
    pos: f64,
    cur: f32,
    next: f32,
    target: f64,
    fill_avg: f64,
    steer: f64,
    primed: bool,
}

impl Steered {
    /// A resampler from `in_rate` to `out_rate` that keeps `target_fill` input samples queued.
    #[must_use]
    pub(crate) fn new(in_rate: u32, out_rate: u32, target_fill: usize) -> Steered {
        Steered {
            step: f64::from(in_rate) / f64::from(out_rate.max(1)),
            pos: 0.0,
            cur: 0.0,
            next: 0.0,
            target: target_fill.max(1) as f64,
            fill_avg: 0.0,
            steer: 0.0,
            primed: false,
        }
    }

    /// The current correction, parts per million (positive: consuming faster than nominal).
    #[must_use]
    pub(crate) fn steer_ppm(&self) -> i32 {
        (self.steer * 1e6).round() as i32
    }

    /// A new target fill (a queued sound's, then the target again): the priming and the steer aim at it from now.
    pub(crate) fn set_target(&mut self, target_fill: usize) {
        self.target = target_fill.max(1) as f64;
    }

    /// Whether the ring has reached its target fill since the start or the last underrun.
    #[must_use]
    pub(crate) fn primed(&self) -> bool {
        self.primed
    }

    /// Starts over: silence until the ring reaches its target fill again, not counted as an underrun (a pause, a
    /// flush after a restore, a rebuilt stream).
    pub(crate) fn unprime(&mut self) {
        self.primed = false;
    }

    /// Fills `out` with mono output samples, pulling input samples from `pull` (`None`: the ring is empty); `fill` is
    /// the number queued before the call. Until the ring first reaches the target fill (and again after an underrun)
    /// the output is silence, not counted as an underrun.
    pub(crate) fn render(&mut self, out: &mut [f32], fill: usize, mut pull: impl FnMut() -> Option<i16>) -> Rendered {
        let mut done = Rendered::default();
        if !self.primed {
            if (fill as f64) < self.target {
                out.fill(0.0);
                return done;
            }
            self.primed = true;
            self.fill_avg = fill as f64;
            self.pos = 0.0;
            self.cur = pull().map_or(0.0, to_f32);
            self.next = pull().map_or(self.cur, to_f32);
        }
        self.fill_avg += (fill as f64 - self.fill_avg) * SMOOTHING;
        let error = (self.fill_avg - self.target) / self.target;
        self.steer = (error * GAIN).clamp(-MAX_STEER, MAX_STEER);
        let step = self.step * (1.0 + self.steer);
        let mut starved = false;
        for o in out.iter_mut() {
            if starved {
                *o = 0.0;
                done.missing += 1;
                continue;
            }
            *o = self.cur + (self.next - self.cur) * self.pos as f32;
            self.pos += step;
            while self.pos >= 1.0 {
                self.pos -= 1.0;
                self.cur = self.next;
                match pull() {
                    Some(s) => self.next = to_f32(s),
                    None => {
                        starved = true;
                        break;
                    }
                }
            }
        }
        if starved {
            done.underrun = true;
            self.primed = false;
        }
        done
    }
}

fn to_f32(s: i16) -> f32 {
    f32::from(s) / 32_768.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_the_target_then_interpolates() {
        let mut r = Steered::new(16_000, 48_000, 4);
        let mut out = [1.0f32; 6];
        let mut src = vec![0i16, 3_000, 6_000, 9_000, 12_000, 15_000].into_iter();
        assert_eq!(r.render(&mut out, 3, || src.next()), Rendered::default());
        assert_eq!(out, [0.0; 6], "not primed: silence");
        let mut src = vec![0i16, 3_000, 6_000, 9_000, 12_000, 15_000].into_iter();
        let d = r.render(&mut out, 4, || src.next());
        assert!(!d.underrun);
        // ×3 upsampling of a ramp is the ramp in thirds (the steer is 0: the fill equals the target)
        let want = [0.0, 1_000.0, 2_000.0, 3_000.0, 4_000.0, 5_000.0];
        for (o, w) in out.iter().zip(want) {
            assert!((o * 32_768.0 - w).abs() < 0.5, "{o} vs {w}");
        }
    }

    #[test]
    fn steers_toward_the_target_within_half_a_percent() {
        let mut r = Steered::new(16_000, 48_000, 480);
        let mut out = [0.0f32; 480];
        let _ = r.render(&mut out, 960, || Some(0));
        assert!(r.steer_ppm() > 0, "over-full: consume faster");
        for _ in 0..200 {
            let _ = r.render(&mut out, 5_000, || Some(0));
        }
        assert_eq!(r.steer_ppm(), 5_000);
        for _ in 0..500 {
            let _ = r.render(&mut out, 0, || Some(0));
        }
        assert_eq!(r.steer_ppm(), -5_000);
    }

    #[test]
    fn a_fill_past_twice_the_target_is_trimmed_to_it() {
        assert_eq!(resync_excess(1_600, 800, true), 0);
        assert_eq!(resync_excess(1_601, 800, true), 801);
        assert_eq!(resync_excess(5_000, 800, false), 0, "priming waits, it does not trim");
        let mut r = Steered::new(16_000, 48_000, 4);
        let mut out = [0.0f32; 3];
        let _ = r.render(&mut out, 4, || Some(0));
        assert!(r.primed());
        r.unprime();
        assert!(!r.primed());
        let d = r.render(&mut out, 1, || Some(0));
        assert_eq!(d, Rendered::default(), "silence after an unprime is no underrun");
    }

    #[test]
    fn an_empty_ring_is_an_underrun_and_re_primes() {
        let mut r = Steered::new(16_000, 48_000, 2);
        let mut out = [0.5f32; 30];
        let mut n = 0;
        let d = r.render(&mut out, 4, || {
            n += 1;
            (n <= 4).then_some(1_000)
        });
        assert!(d.underrun);
        assert!(d.missing > 0 && d.missing < 30);
        assert!(!r.primed());
        assert_eq!(out[29], 0.0);
    }
}
