// SPDX-License-Identifier: MPL-2.0

//! A converter's stereo frames, at whatever rate it runs, brought to the mixer's ([`Resampler`]).
//!
//! Each of the mixer's samples is the frames around it weighed by a low-pass filter: a windowed sinc (Kaiser, 5) over
//! 12 samples to either side, flat to 6 kHz (0.02 dB), 6 dB down at 7.2 kHz and 55 dB down from 8.5 kHz on, so what
//! the mixer's rate can't carry doesn't come back as another tone. For frames slower than the mixer's the filter is
//! as much longer. A frame counts at the guest time it came, so a gap is silence of its own length, and two stretches
//! that meet add up as one.
//!
//! What comes out is behind what went in by the filter's half and a clip of [`CLIP`] pairs: [`BEHIND`] at most.
//! Integer arithmetic throughout.

use ngfxe_emu_core::{ClockDomain, Leaf, Time, leaf};
use ngfxe_emu_state::Visit;

use crate::mixer::AUDIO_RATE;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section.
pub const SECTION: Leaf = leaf!("resample", STATE_VERSION);
/// The pairs a clip has, 5 ms.
pub const CLIP: usize = 80;
/// A clip's last pair is worked out within this many of the mixer's samples of its first, for frames at 8 kHz or
/// more.
pub const BEHIND: u64 = 120;

/// The filter's half, in samples of the slower of the two rates.
const HALF: u64 = 12;
/// Its steps a sample.
const STEPS: u64 = 32;
/// The frames kept: the filter's whole length at 96 kHz.
const FRAMES: usize = 160;

/// The filter from its middle out, Q15, its sum over the samples 1.
#[rustfmt::skip]
const KERNEL: [i16; (HALF * STEPS) as usize + 1] = [
     29491,  29452,  29336,  29143,  28874,  28530,  28114,  27626,  27070,  26447,  25762,  25017,  24215,  23361,  22458,  21511,
     20524,  19502,  18449,  17369,  16269,  15152,  14025,  12890,  11755,  10622,   9498,   8387,   7293,   6220,   5174,   4157,
      3173,   2227,   1322,    459,   -357,  -1125,  -1842,  -2506,  -3117,  -3672,  -4171,  -4614,  -5000,  -5329,  -5602,  -5820,
     -5982,  -6092,  -6150,  -6158,  -6117,  -6032,  -5903,  -5733,  -5525,  -5283,  -5009,  -4707,  -4379,  -4029,  -3660,  -3276,
     -2880,  -2475,  -2065,  -1653,  -1242,   -834,   -434,    -43,    336,    700,   1047,   1376,   1683,   1968,   2229,   2465,
      2675,   2858,   3013,   3140,   3239,   3310,   3353,   3369,   3358,   3321,   3260,   3174,   3067,   2938,   2790,   2624,
      2442,   2245,   2037,   1818,   1590,   1356,   1117,    876,    634,    394,    156,    -77,   -303,   -522,   -731,   -929,
     -1115,  -1287,  -1446,  -1589,  -1716,  -1827,  -1921,  -1997,  -2056,  -2098,  -2122,  -2129,  -2119,  -2093,  -2051,  -1994,
     -1923,  -1838,  -1741,  -1633,  -1514,  -1387,  -1251,  -1109,   -961,   -809,   -655,   -499,   -343,   -187,    -34,    116,
       262,    402,    536,    663,    782,    892,    992,   1082,   1162,   1230,   1288,   1334,   1369,   1392,   1403,   1404,
      1393,   1372,   1340,   1299,   1248,   1189,   1122,   1047,    966,    879,    788,    692,    593,    491,    388,    285,
       181,     79,    -22,   -121,   -216,   -307,   -394,   -475,   -552,   -622,   -685,   -742,   -791,   -833,   -868,   -895,
      -914,   -926,   -930,   -926,   -916,   -899,   -874,   -844,   -808,   -766,   -719,   -667,   -612,   -553,   -491,   -427,
      -360,   -293,   -225,   -157,    -89,    -22,     43,    107,    168,    226,    282,    333,    381,    424,    463,    498,
       527,    552,    572,    587,    596,    601,    601,    596,    587,    573,    555,    533,    508,    479,    447,    412,
       375,    336,    296,    254,    211,    167,    124,     80,     37,     -5,    -46,    -85,   -123,   -158,   -192,   -223,
      -252,   -277,   -300,   -320,   -337,   -350,   -361,   -368,   -372,   -373,   -371,   -366,   -359,   -348,   -336,   -321,
      -304,   -285,   -264,   -241,   -218,   -193,   -168,   -142,   -116,    -89,    -63,    -37,    -11,     14,     38,     61,
        83,    103,    122,    139,    155,    169,    181,    192,    200,    207,    212,    215,    216,    215,    213,    209,
       203,    196,    188,    178,    168,    156,    143,    130,    116,    102,     87,     73,     58,     43,     28,     14,
         0,    -13,    -26,    -38,    -50,    -60,    -70,    -78,    -86,    -93,    -99,   -103,   -107,   -110,   -111,   -112,
      -112,   -110,   -108,   -105,   -102,    -98,    -93,    -87,    -81,    -75,    -68,    -61,    -54,    -47,    -39,    -32,
       -24,    -17,    -10,     -4,      3,      9,     15,     20,     25,     29,     33,     37,     40,     42,     44,     46,
        47,     47,     48,     47,     47,     45,     44,     42,     40,     38,     36,     33,     30,     28,     25,     22,
         0,
];

/// The converter's frames on their way to the mixer.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
pub struct Resampler {
    /// Guest ticks a second.
    #[skip(wiring)]
    machine_hz: u32,
    /// The last frames, left and right, each at its number modulo [`FRAMES`].
    #[state]
    ring: [u16; 2 * FRAMES],
    /// The frames of the stretch under way; 0: none is.
    #[state]
    frames: u64,
    /// When the last one came.
    #[state]
    last: u64,
    /// Ticks a frame ...
    #[state]
    num: u64,
    /// ... over this.
    #[state]
    den: u64,
    /// The mixer's sample to work out next.
    #[state]
    next: u64,
    /// The clip's pairs so far, those before `next`.
    #[state]
    clip: [u16; 2 * CLIP],
    /// How many.
    #[state]
    held: u8,
}

impl Resampler {
    /// One with nothing under way, for a machine whose ticks run at `machine_hz`.
    #[must_use]
    pub const fn new(machine_hz: u32) -> Resampler {
        Resampler {
            machine_hz,
            ring: [0; 2 * FRAMES],
            frames: 0,
            last: 0,
            num: 1,
            den: 1,
            next: 0,
            clip: [0; 2 * CLIP],
            held: 0,
        }
    }

    /// The tick the mixer's sample `k` falls on.
    fn tick_of(&self, k: u64) -> u64 {
        (u128::from(k) * u128::from(self.machine_hz)).div_ceil(u128::from(AUDIO_RATE)) as u64
    }

    /// The filter's half in ticks.
    fn reach(&self) -> u64 {
        let ours = u64::from(self.machine_hz.div_ceil(AUDIO_RATE));
        HALF * self.num.div_ceil(self.den).max(ours)
    }

    /// The frame `lr` came at `at`, one of every `period`. A clip that is full goes to `out` with its first sample's
    /// number; one of silence alone doesn't.
    pub fn frame(&mut self, at: Time, period: ClockDomain, lr: [i16; 2], out: &mut impl FnMut(u64, &[[i16; 2]])) {
        let (num, den) = period.ratio();
        if self.frames != 0 {
            let due = self.last + self.num / self.den;
            if (num, den) != (self.num, self.den) || at.0.abs_diff(due) > 1 {
                self.end(out);
            }
        }
        if self.frames == 0 {
            (self.num, self.den) = (num, den);
            let from = at.0.saturating_sub(self.reach());
            let k = u128::from(from) * u128::from(AUDIO_RATE) / u128::from(self.machine_hz);
            self.next = k as u64;
        }
        let slot = 2 * (self.frames % FRAMES as u64) as usize;
        self.ring[slot..slot + 2].copy_from_slice(&lr.map(i16::cast_unsigned));
        self.frames += 1;
        self.last = at.0;
        while self.tick_of(self.next) + self.reach() <= at.0 {
            self.step(out);
        }
    }

    /// Every frame up to `now` has come: where one was due before it, the stretch has ended ([`Resampler::end`]).
    pub fn until(&mut self, now: Time, out: &mut impl FnMut(u64, &[[i16; 2]])) {
        if self.frames != 0 && now.0 > self.last + self.num.div_ceil(self.den) {
            self.end(out);
        }
    }

    /// No frame follows: the rest of the stretch goes to `out`, as if silence came after it.
    pub fn end(&mut self, out: &mut impl FnMut(u64, &[[i16; 2]])) {
        if self.frames == 0 {
            return;
        }
        while self.tick_of(self.next) < self.last + self.reach() {
            self.step(out);
        }
        self.give(out);
        self.frames = 0;
    }

    /// The next sample into the clip.
    fn step(&mut self, out: &mut impl FnMut(u64, &[[i16; 2]])) {
        let at = 2 * usize::from(self.held);
        let pair = self.pair(self.tick_of(self.next));
        self.clip[at..at + 2].copy_from_slice(&pair.map(i16::cast_unsigned));
        self.held += 1;
        self.next += 1;
        if usize::from(self.held) == CLIP {
            self.give(out);
        }
    }

    /// The clip as far as it is filled.
    fn give(&mut self, out: &mut impl FnMut(u64, &[[i16; 2]])) {
        let n = usize::from(self.held);
        self.held = 0;
        if self.clip[..2 * n].iter().all(|&x| x == 0) {
            return;
        }
        let pairs: [[i16; 2]; CLIP] =
            core::array::from_fn(|k| [self.clip[2 * k], self.clip[2 * k + 1]].map(u16::cast_signed));
        out(self.next - n as u64, &pairs[..n]);
    }

    /// What is heard at tick `t`.
    fn pair(&self, t: u64) -> [i16; 2] {
        const ONE: u128 = (STEPS as u128) << 32;
        let (num, den) = (u128::from(self.num), u128::from(self.den));
        let (rate, hz) = (u128::from(AUDIO_RATE), u128::from(self.machine_hz));
        // the filter's steps a tick and from a frame to the next, Q32: a step is a part of the slower rate's sample
        let (scale, apart) = if num * rate >= hz * den {
            (ONE * den / num, ONE)
        } else {
            (ONE * rate / hz, ONE * num * rate / (den * hz))
        };
        let (scale, apart) = (scale as i64, apart as i64);
        let end = ((HALF * STEPS) << 32) as i64;
        // from the last frame back
        let mut x = (t.cast_signed() - self.last.cast_signed()) * scale;
        let mut sum = [0i64; 2];
        for back in 0..self.frames.min(FRAMES as u64) {
            if x >= end {
                break;
            }
            if x > -end {
                let at = x.unsigned_abs();
                let (i, part) = ((at >> 32) as usize, (at >> 16 & 0xFFFF) as i64);
                let (a, b) = (i64::from(KERNEL[i]), i64::from(KERNEL[i + 1]));
                let weight = a + (((b - a) * part) >> 16);
                let slot = 2 * ((self.frames - 1 - back) % FRAMES as u64) as usize;
                for (sum, w) in sum.iter_mut().zip(&self.ring[slot..]) {
                    *sum += weight * i64::from(w.cast_signed());
                }
            }
            x += apart;
        }
        // a frame's share of a sample, Q16
        let share = apart / (ONE >> 16) as i64;
        sum.map(|s| ((s * share + (1 << 30)) >> 31).clamp(i16::MIN.into(), i16::MAX.into()) as i16)
    }
}
