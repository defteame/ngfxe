// SPDX-License-Identifier: MPL-2.0

//! A converter's frames at the mixer's rate: their height, their length and their time, and what the filter lets by.

use ngfxe_device_bench::round_trip;
use ngfxe_emu_core::{ClockDomain, Time};
use ngfxe_part_audio::AUDIO_RATE;
use ngfxe_part_audio::resample::{BEHIND, Resampler};

/// 12 MHz by 195: the clock of a phone with two processors.
const HZ: u32 = 2_340_000_000;

/// The frames `x(n)` of `n` at one of every `clocks` of 12 MHz, from the first after tick `from` on, brought over:
/// the samples by their number.
fn brought(from: u64, clocks: u64, n: u64, x: impl Fn(u64) -> [i16; 2]) -> Vec<(u64, [i16; 2])> {
    let mut r = Resampler::new(HZ);
    let period = ClockDomain::new(195 * clocks, 1).unwrap();
    let mut got = Vec::new();
    let mut out = |k: u64, b: &[[i16; 2]]| got.extend((k..).zip(b.iter().copied()));
    for i in 0..n {
        let at = Time(from + (i + 1) * 195 * clocks);
        r.frame(at, period, x(i), &mut out);
    }
    r.end(&mut out);
    got
}

/// A level that stands comes out as it went in, at every rate the converter has, for as long as it stood.
#[test]
fn a_standing_level_keeps_its_height_and_length() {
    for clocks in [125, 136, 250, 272, 375, 1496, 1500] {
        let n = 12_000_000 / clocks / 10;
        let got = brought(0, clocks, n, |_| [10_000, -20_000]);
        let mid = &got[got.len() / 2 - 400..got.len() / 2 + 400];
        for (k, [l, r]) in mid {
            assert!((9_980..=10_020).contains(l), "{clocks}: {l} at {k}");
            assert!((-20_040..=-19_960).contains(r), "{clocks}: {r} at {k}");
        }
        let loud = got.iter().filter(|(_, [l, _])| *l > 5_000).count();
        assert!((1_599..=1_601).contains(&loud), "{clocks}: {loud} samples of 100 ms");
    }
}

/// The sine of `turns` whole turns, by its series: no libm.
fn sine(turns: f64) -> f64 {
    let x = (turns - turns.round()) * std::f64::consts::TAU;
    let (mut term, mut sum) = (x, x);
    for n in 1..12 {
        term *= -x * x / f64::from((2 * n) * (2 * n + 1));
        sum += term;
    }
    sum
}

/// The power of a tone of `hz` at 48 kHz once brought over, its own 1.
fn passed(hz: f64) -> f64 {
    const LEVEL: f64 = 20_000.0;
    let x = |n: u64| (LEVEL * sine(hz * n as f64 / 48_000.0)) as i16;
    let got = brought(777, 250, 9_600, |n| [x(n), 0]);
    let mid = &got[800..2_400];
    let power: f64 = mid.iter().map(|(_, [l, _])| f64::from(*l) * f64::from(*l)).sum();
    power / mid.len() as f64 / (LEVEL * LEVEL / 2.0)
}

/// A tone the mixer can carry passes; one it can't is gone, not another tone.
#[test]
fn a_tone_past_the_mixers_half_rate_is_gone() {
    for hz in [440.0, 1_000.0, 3_000.0, 6_000.0] {
        let p = passed(hz);
        assert!((0.98..=1.02).contains(&p), "{hz}: {p}");
    }
    for hz in [9_000.0, 12_000.0, 15_000.0, 20_000.0] {
        assert!(passed(hz) < 1e-5, "{hz}: {}", passed(hz));
    }
}

/// A single frame comes out around its own time, both sides alike.
#[test]
fn a_frame_is_heard_at_its_time() {
    // frame 480 of 48 kHz is the mixer's sample 160
    let got = brought(0, 250, 960, |n| if n == 479 { [30_000, 30_000] } else { [0, 0] });
    let (at, most) = got.iter().max_by_key(|(_, [l, _])| *l).unwrap();
    assert_eq!((*at, most[0]), (160, most[1]));
    for k in 1..12 {
        let of = |k: u64| got.iter().find(|(n, _)| *n == k).map_or(0, |(_, p)| p[0]);
        assert!(of(160 - k).abs_diff(of(160 + k)) <= 1, "{k} beside it");
    }
}

/// Silence posts nothing, and a stretch after a gap starts at its own time.
#[test]
fn silence_and_gaps_post_nothing() {
    assert_eq!(brought(0, 250, 4_800, |_| [0, 0]), []);
    let mut r = Resampler::new(HZ);
    let period = ClockDomain::new(195 * 250, 1).unwrap();
    // 10 ms at the start and 10 ms a second later
    let mut got = Vec::new();
    let mut out = |k: u64, b: &[[i16; 2]]| got.extend(k..k + b.len() as u64);
    for start in [0, u64::from(HZ)] {
        for i in 1..=480 {
            r.frame(Time(start + i * 195 * 250), period, [9_000, 9_000], &mut out);
        }
    }
    r.end(&mut out);
    let first = got.iter().filter(|k| **k < 8_000).count();
    assert!((160..=190).contains(&first), "{first} samples");
    let second = &got[first..];
    assert!((160..=190).contains(&second.len()), "{} samples", second.len());
    assert!((15_980..16_000).contains(&second[0]), "from {}", second[0]);
}

/// A stretch no frame follows is whole as soon as the next one's time is past, and no earlier.
#[test]
fn a_stretch_ends_with_the_frame_that_does_not_come() {
    let period = ClockDomain::new(195 * 1500, 1).unwrap();
    let mut r = Resampler::new(HZ);
    let mut got = Vec::new();
    let mut out = |k: u64, b: &[[i16; 2]]| got.extend((k..).zip(b.iter().copied()));
    for i in 1..=800 {
        r.frame(Time(i * 195 * 1500), period, [10_000, -20_000], &mut out);
    }
    r.until(Time(801 * 195 * 1500), &mut out);
    let before = got.len();
    let mut out = |k: u64, b: &[[i16; 2]]| got.extend((k..).zip(b.iter().copied()));
    r.until(Time(801 * 195 * 1500 + 1), &mut out);
    assert!(before < got.len(), "{before} samples before and after");
    assert_eq!(got, brought(0, 1500, 800, |_| [10_000, -20_000]));
}

/// A clip is whole within the delay its owner posts it with.
#[test]
fn a_clip_is_whole_in_time() {
    for clocks in [250, 1500] {
        let mut r = Resampler::new(HZ);
        let period = ClockDomain::new(195 * clocks, 1).unwrap();
        for i in 1..=6_000 {
            let at = i * 195 * clocks;
            let now = at / u64::from(HZ / AUDIO_RATE);
            r.frame(Time(at), period, [1, 1], &mut |k, _| {
                assert!(now <= k + BEHIND, "{clocks}: sample {k} at {now}");
            });
        }
    }
}

/// A stretch goes on from a snapshot as if none had been made.
#[test]
fn a_stretch_goes_on_from_its_section() {
    let period = ClockDomain::new(195 * 250, 1).unwrap();
    let play = |r: &mut Resampler, from: u64| {
        let mut got = Vec::new();
        for i in from..from + 500 {
            let x = (i * 7_919 % 20_011) as i16;
            r.frame(Time(i * 195 * 250), period, [x, -x], &mut |k, b| {
                got.push((k, b.to_vec()))
            });
        }
        got
    };
    let (mut a, mut b) = (Resampler::new(HZ), Resampler::new(HZ));
    assert!(!play(&mut a, 1).is_empty());
    round_trip("resample", &mut a, &mut b);
    assert_eq!(a, b);
    assert_eq!(play(&mut a, 501), play(&mut b, 501));
}
