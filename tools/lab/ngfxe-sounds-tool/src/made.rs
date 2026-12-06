// SPDX-License-Identifier: MPL-2.0

//! The sounds the project makes: no source, no licence but the project's own dedication (CC0). Plain tones, sweeps and
//! the keypad's tone pairs — test patterns, no melody of anyone else's and no sound mark (not the NBC chimes, not the
//! phone maker's tune or phrase, not a broadcaster's time pips).
//!
//! - **`echo-cue`**, the echo test's cue (555 0100): two rising tones — 600 Hz for 250 ms, 50 ms of quiet, 900 Hz for
//!   250 ms, each with 10 ms ramps — then quiet to one second, after which the far end returns what the phone sent.
//! - **`test-tones`**, a station (100.1 MHz): a line-up tone of 1 kHz for 4 s; from 4.5 s six tones an octave apart,
//!   125 Hz to 4 kHz, 750 ms each a second apart; from 10.5 s the same down; quiet to 17 s.
//! - **`slow-sweep`**, a station (103.7 MHz): a logarithmic sweep from 100 Hz to 7 kHz over 14 s, back down over 14 s,
//!   then a second of quiet (29 s).
//! - **`arpeggio`**, a contact's tune: four chords broken into plain tones, up and back — C, F, G and C major from C5,
//!   each note 220 ms a quarter-second apart, two seconds a chord — then the top C for 500 ms; quiet to 9 s.
//! - **`glide`**, a contact's tune: a logarithmic sweep across the telephone's band, 300 Hz to 3.4 kHz over 1.5 s and
//!   back over 1.5 s, then half a second of quiet, three times (10.5 s).
//! - **`keypad-tones`**, a contact's tune: the keypad's dual tones (ITU-T Q.23's pairs) of the digits 1 to 9 and 0,
//!   150 ms each a quarter-second apart, half a second's quiet, then 0 and 9 down to 1; quiet to 6 s.
//! - **`counting-pips`**, a contact's tune: pips of 1 kHz, 100 ms on and 100 ms off, in groups of one to five with
//!   600 ms between, then a pip of 1.5 kHz for 400 ms; quiet to 6.5 s.
//! - **`test-phrase`**, the microphone's sound when none is chosen: two phrases of plain tones (G4 A4 C5 D5 E5 D5 C5 A4,
//!   then C5 D5 E5 G5 E5 D5 C5 G4), each note 300 ms in 350 ms, 400 ms apart, then C5 for 600 ms; quiet to 7.5 s.

use anyhow::{Result, bail};
use ngfxe_sounds::manifest::Recipe;

/// The amplitude a pattern is drawn at, before the recipe sets its level.
const AMPLITUDE: f64 = 8_000.0;

/// The samples of `ms` milliseconds at `rate`.
fn samples(rate: u32, ms: u32) -> usize {
    (u64::from(rate) * u64::from(ms) / 1000) as usize
}

/// The envelope at sample `k` of `n`: ramps of `ramp` samples at each end.
fn envelope(k: usize, n: usize, ramp: usize) -> f64 {
    (k.min(n - 1 - k).min(ramp) as f64) / ramp as f64
}

/// Tones of `hz` (one, or two summed at half the amplitude each) from `from_ms` for `ms`, with 10 ms ramps, written into
/// `out` (mono, at `rate`).
fn tones(out: &mut [i16], rate: u32, hz: &[f64], from_ms: u32, ms: u32) {
    let start = samples(rate, from_ms);
    let n = samples(rate, ms);
    let ramp = (rate / 100) as usize;
    let a = AMPLITUDE / hz.len() as f64;
    for k in 0..n {
        let env = envelope(k, n, ramp);
        let t = k as f64 / f64::from(rate);
        let v: f64 = hz
            .iter()
            .map(|f| (2.0 * std::f64::consts::PI * f * t).sin() * a * env)
            .sum();
        if let Some(s) = out.get_mut(start + k) {
            *s = v.round() as i16;
        }
    }
}

/// A tone of `hz` from `from_ms` for `ms`, with 10 ms ramps, written into `out` (mono, at `rate`).
fn tone(out: &mut [i16], rate: u32, hz: f64, from_ms: u32, ms: u32) {
    tones(out, rate, &[hz], from_ms, ms);
}

/// A logarithmic sweep from `f0` to `f1` Hz from `from_ms` for `ms`, with 10 ms ramps, written into `out` (mono, at
/// `rate`).
fn sweep(out: &mut [i16], rate: u32, f0: f64, f1: f64, from_ms: u32, ms: u32) {
    let start = samples(rate, from_ms);
    let n = samples(rate, ms);
    let ramp = (rate / 100) as usize;
    let mut phase = 0.0f64;
    for k in 0..n {
        let f = f0 * (f1 / f0).powf(k as f64 / n as f64);
        phase += 2.0 * std::f64::consts::PI * f / f64::from(rate);
        let v = phase.sin() * AMPLITUDE * envelope(k, n, ramp);
        if let Some(s) = out.get_mut(start + k) {
            *s = v.round() as i16;
        }
    }
}

/// The frequency of the equal-tempered note `midi` (A4, 69, at 440 Hz).
fn note(midi: i32) -> f64 {
    440.0 * 2f64.powf(f64::from(midi - 69) / 12.0)
}

/// The keypad's dual tones of `digit` (ITU-T Q.23: the row's and the column's).
fn keypad(digit: u8) -> [f64; 2] {
    let (row, col) = match digit {
        1 => (697.0, 1209.0),
        2 => (697.0, 1336.0),
        3 => (697.0, 1477.0),
        4 => (770.0, 1209.0),
        5 => (770.0, 1336.0),
        6 => (770.0, 1477.0),
        7 => (852.0, 1209.0),
        8 => (852.0, 1336.0),
        9 => (852.0, 1477.0),
        _ => (941.0, 1336.0),
    };
    [row, col]
}

/// The samples of the sound `id` at the recipe's rate (mono).
pub(crate) fn make(id: &str, r: &Recipe) -> Result<Vec<i16>> {
    if r.channels != 1 {
        bail!("{id}: a sound the project makes is mono");
    }
    let rate = r.rate;
    let quiet = |ms: u32| vec![0i16; samples(rate, ms)];
    match id {
        "echo-cue" => {
            let mut v = quiet(1000);
            tone(&mut v, rate, 600.0, 0, 250);
            tone(&mut v, rate, 900.0, 300, 250);
            Ok(v)
        }
        "test-tones" => {
            let mut v = quiet(17_000);
            tone(&mut v, rate, 1000.0, 0, 4000);
            let ladder = [125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0];
            for (k, hz) in ladder.iter().enumerate() {
                tone(&mut v, rate, *hz, 4500 + 1000 * k as u32, 750);
            }
            for (k, hz) in ladder.iter().rev().enumerate() {
                tone(&mut v, rate, *hz, 10_500 + 1000 * k as u32, 750);
            }
            Ok(v)
        }
        "slow-sweep" => {
            let mut v = quiet(29_000);
            sweep(&mut v, rate, 100.0, 7000.0, 0, 14_000);
            sweep(&mut v, rate, 7000.0, 100.0, 14_000, 14_000);
            Ok(v)
        }
        "arpeggio" => {
            let mut v = quiet(9000);
            // C, F, G and C major from C5: root, third, fifth, octave, fifth, third, root
            for (c, root) in [72, 77, 79, 72].into_iter().enumerate() {
                for (k, step) in [0, 4, 7, 12, 7, 4, 0].into_iter().enumerate() {
                    tone(&mut v, rate, note(root + step), 2000 * c as u32 + 250 * k as u32, 220);
                }
            }
            tone(&mut v, rate, note(84), 8000, 500);
            Ok(v)
        }
        "glide" => {
            let mut v = quiet(10_500);
            for k in 0..3u32 {
                sweep(&mut v, rate, 300.0, 3400.0, 3500 * k, 1500);
                sweep(&mut v, rate, 3400.0, 300.0, 3500 * k + 1500, 1500);
            }
            Ok(v)
        }
        "keypad-tones" => {
            let mut v = quiet(6000);
            let up = [1u8, 2, 3, 4, 5, 6, 7, 8, 9, 0];
            let down = [0u8, 9, 8, 7, 6, 5, 4, 3, 2, 1];
            for (k, d) in up.iter().enumerate() {
                tones(&mut v, rate, &keypad(*d), 250 * k as u32, 150);
            }
            for (k, d) in down.iter().enumerate() {
                tones(&mut v, rate, &keypad(*d), 3000 + 250 * k as u32, 150);
            }
            Ok(v)
        }
        "counting-pips" => {
            let mut v = quiet(6500);
            let mut at = 0u32;
            for group in 1..=5u32 {
                for _ in 0..group {
                    tone(&mut v, rate, 1000.0, at, 100);
                    at += 200;
                }
                at += 600;
            }
            tone(&mut v, rate, 1500.0, at, 400);
            Ok(v)
        }
        "test-phrase" => {
            let mut v = quiet(7500);
            let first = [67, 69, 72, 74, 76, 74, 72, 69];
            let second = [72, 74, 76, 79, 76, 74, 72, 67];
            for (k, m) in first.into_iter().enumerate() {
                tone(&mut v, rate, note(m), 350 * k as u32, 300);
            }
            for (k, m) in second.into_iter().enumerate() {
                tone(&mut v, rate, note(m), 3200 + 350 * k as u32, 300);
            }
            tone(&mut v, rate, note(72), 6400, 600);
            Ok(v)
        }
        other => bail!("{other}: no such sound is made here"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recipe(rate: u32) -> Recipe {
        Recipe {
            from_ms: 0,
            length_ms: 0,
            fade_in_ms: 0,
            fade_out_ms: 0,
            rate,
            channels: 1,
            rms_dbfs: -24,
            peak_dbfs: -1,
            bitrate: 16_000,
            music: false,
            frames: Vec::new(),
        }
    }

    /// Each pattern is as long as its words say, sounds, and ends in quiet (so a pattern heard over and over joins up).
    #[test]
    fn each_pattern_is_its_length_and_ends_in_quiet() {
        for (id, rate, ms) in [
            ("echo-cue", 8000, 1000),
            ("test-tones", 16_000, 17_000),
            ("slow-sweep", 16_000, 29_000),
            ("arpeggio", 8000, 9000),
            ("glide", 8000, 10_500),
            ("keypad-tones", 8000, 6000),
            ("counting-pips", 8000, 6500),
            ("test-phrase", 8000, 7500),
        ] {
            let v = make(id, &recipe(rate)).unwrap();
            assert_eq!(v.len(), samples(rate, ms), "{id}");
            assert!(v.iter().any(|&s| s.unsigned_abs() > 4000), "{id}: it sounds");
            assert_eq!(v.last(), Some(&0), "{id}: it ends in quiet");
        }
        assert!(make("merry-go", &recipe(8000)).is_err());
    }

    /// The keypad's pairs are Q.23's: the digit 5 is 770 Hz with 1336 Hz, 0 is 941 Hz with 1336 Hz.
    #[test]
    fn the_keypad_s_pairs_are_the_standard_s() {
        assert_eq!(keypad(5), [770.0, 1336.0]);
        assert_eq!(keypad(0), [941.0, 1336.0]);
        assert!((note(69) - 440.0).abs() < 1e-9);
        assert!((note(72) - 523.251).abs() < 1e-3);
    }
}
