// SPDX-License-Identifier: MPL-2.0

//! The UIF's codec interface fed by the MCU (`ngfxe_ip_upp::uif::wave`): who has it, its frames and requests, what its
//! filter keeps and stops, the silence of an unpowered companion, and its state.

mod support;

use ngfxe_device_bench::{Bench, round_trip};
use ngfxe_emu_core::AccessKind;
use ngfxe_ip_upp::fixture::wiring::DSP;
use ngfxe_ip_upp::uif::codec::{BATCH, CLIP, FRAME_WORDS};
use ngfxe_ip_upp::uif::wave::{PHASE, TAPS, UifWave};
use ngfxe_ip_upp::uif::{CRCR, CRDB, CSER};
use support::bench;

/// The UPP's 26 MHz machine tick.
const MACHINE_HZ: u64 = 26_000_000;

/// The words' rate.
const WORD_HZ: f64 = 40_000.0;

/// `sin x` by its Taylor series past a reduction to [-π, π]: plain arithmetic, the same on every platform (the
/// workspace's lints bar `f64::sin`, `clippy.toml`).
fn sin(x: f64) -> f64 {
    let tau = 2.0 * core::f64::consts::PI;
    let x = x - tau * (x / tau).round();
    let (x2, mut term, mut sum) = (x * x, x, x);
    for n in 1..=14u32 {
        term *= -x2 / f64::from((2 * n) * (2 * n + 1));
        sum += term;
    }
    sum
}

/// A write of `v` to the register at `off` at machine tick `now`, by the MCU or the DSP.
fn wr(w: &mut UifWave, f: &mut Bench, dsp: bool, now: u64, off: u32, v: u16) {
    f.cx.now = now;
    if dsp {
        f.as_dsp(DSP);
    } else {
        f.as_mcu();
    }
    let a = f.access(off, 2, AccessKind::Write);
    w.write(&a, u32::from(v), DSP);
}

/// The DMA's answer to every request the interface has: words of `stream`, from its `at`.
fn bring(w: &mut UifWave, f: &mut Bench, now: u64, at: &mut usize, stream: &dyn Fn(usize) -> i16) {
    while w.dreq_take() {
        wr(w, f, false, now, CRDB, stream(*at) as u16);
        *at += 1;
    }
}

/// `frames` frames of `stream` from a start at tick 0, the companion's path on: the clips the mixer gets.
fn play(frames: usize, stream: &dyn Fn(usize) -> i16) -> Vec<i16> {
    let mut f = bench("uif.wave");
    let mut w = UifWave::new(MACHINE_HZ);
    wr(&mut w, &mut f, false, 0, CSER, 1);
    wr(&mut w, &mut f, false, 0, CRDB, stream(0) as u16);
    let (mut at, mut out) = (1, Vec::new());
    for _ in 0..frames {
        let now = w.due();
        bring(&mut w, &mut f, now, &mut at, stream);
        // silence comes back as no clip
        let quiet = (w.frames as usize + 1).is_multiple_of(BATCH);
        match w.end_frame(true) {
            Some(c) => out.extend(c),
            None if quiet => out.extend([0; CLIP]),
            None => {}
        }
    }
    assert_eq!((w.n_short, w.n_over), (0, 0));
    out
}

/// The interface is the DSP's until the MCU sets `UIFCSER` bit 0, and its frames run from the first word the MCU then
/// writes: five words each 3,250 ticks, which it asks for at once, four at the start (the first came by hand).
#[test]
fn the_mcus_first_word_starts_the_frames() {
    let mut f = bench("uif.wave");
    let mut w = UifWave::new(MACHINE_HZ);
    assert_eq!(w.frame_ticks, 3_250, "five words at 40 kHz");
    // the DSP's words, and the MCU's without UIFCSER, are not this interface's
    wr(&mut w, &mut f, true, 10, CRDB, 100);
    wr(&mut w, &mut f, false, 20, CRDB, 100);
    wr(&mut w, &mut f, true, 30, CSER, 1);
    assert_eq!(
        (w.on, w.due(), w.dreq_due(), w.dreq_take()),
        (false, u64::MAX, u64::MAX, false)
    );
    // the interface taken: nothing runs before a word
    wr(&mut w, &mut f, false, 40, CSER, 1);
    assert_eq!(
        (w.on, w.running, w.due(), w.dreq_due()),
        (true, false, u64::MAX, u64::MAX)
    );
    wr(&mut w, &mut f, false, 1_000, CRDB, 7);
    assert_eq!((w.running, w.start, w.due(), w.dreq_due()), (true, 1_000, 4_250, 0));
    // the DSP's own words do not join the MCU's
    wr(&mut w, &mut f, true, 1_010, CRDB, 100);
    let mut at = 1;
    bring(&mut w, &mut f, 1_001, &mut at, &|k| k as i16);
    assert_eq!((at, w.n_words, w.dreq_due()), (5, 5, u64::MAX), "four asked for");
    // the frame's end asks for five more, and a frame without them is short
    assert_eq!(w.end_frame(true), None);
    assert_eq!((w.due(), w.dreq_due(), w.n_short), (7_500, 0, 0));
    bring(&mut w, &mut f, 4_251, &mut at, &|k| k as i16);
    assert_eq!((at, w.n_words), (10, 10));
    // a sixth word is dropped
    wr(&mut w, &mut f, false, 4_260, CRDB, 1);
    assert_eq!((w.n_words, w.n_over), (10, 1));
    let _ = w.end_frame(true);
    let _ = w.end_frame(true);
    assert_eq!((w.n_frames, w.n_short), (3, 1));
    // given back: no frame, no request
    wr(&mut w, &mut f, false, 11_000, CSER, 0);
    assert_eq!(
        (w.on, w.running, w.due(), w.dreq_due()),
        (false, false, u64::MAX, u64::MAX)
    );
    // the ten zeros the driver ends with go nowhere, nor does any other register
    for _ in 0..10 {
        wr(&mut w, &mut f, false, 11_010, CRDB, 0);
    }
    wr(&mut w, &mut f, false, 11_020, CRCR, 0x2800);
    assert_eq!((w.running, w.n_words, w.n_starts), (false, 10, 1));
    // the next sound starts its own frames
    wr(&mut w, &mut f, false, 20_000, CSER, 1);
    wr(&mut w, &mut f, false, 20_000, CRDB, 7);
    assert_eq!((w.due(), w.n_starts), (23_250, 2));
    // the UPP's reset
    w.reset();
    assert_eq!(
        (w.on, w.due(), w.dreq_due(), w.n_starts),
        (false, u64::MAX, u64::MAX, 2)
    );
}

/// The filter's taps are one symmetric low-pass: a constant comes out as itself, at both ends of the range, and a clip
/// is 32 samples, 2 ms.
#[test]
fn a_constant_passes_unchanged_and_nothing_overflows() {
    assert_eq!(PHASE.iter().sum::<i32>(), 1 << 15);
    assert_eq!(TAPS, 40);
    for v in [1, 1_000, i16::MAX, -1, i16::MIN] {
        let out = play(2 * BATCH, &|_| v);
        // past the filter's 40 words
        assert!(out[CLIP..].iter().all(|&y| y == v), "{v}: {:?}", &out[CLIP..]);
    }
    // the largest swing the taps allow saturates and does not wrap: each word at the sign of its tap
    let out = play(BATCH, &|k| {
        let tap = 39 - (k % TAPS);
        if PHASE[tap] < 0 { i16::MIN } else { i16::MAX }
    });
    assert_eq!(out.iter().max(), Some(&i16::MAX));
}

/// The level of the mixer's samples for a tone of `hz` at amplitude 16,000, over 64 ms past the filter's start.
fn level(hz: f64) -> f64 {
    let tone = move |k: usize| (16_000.0 * sin(2.0 * core::f64::consts::PI * hz * k as f64 / WORD_HZ)) as i16;
    let out = play(BATCH * 33, &tone);
    let rest = &out[CLIP..];
    let power: f64 = rest.iter().map(|&y| f64::from(y) * f64::from(y)).sum::<f64>() / rest.len() as f64;
    (2.0 * power).sqrt() / 16_000.0
}

/// What the filter keeps and what it stops, through the words and the samples: flat to 6.5 kHz, half the power near
/// 7.5 kHz, and a tone from 9.5 kHz on (which would come back at 6.5 kHz and below) gone.
#[test]
fn the_filter_keeps_the_mixers_band_and_stops_what_would_fold_into_it() {
    for hz in [100.0, 440.0, 1_000.0, 3_000.0, 5_000.0, 6_500.0] {
        let l = level(hz);
        assert!((0.985..=1.005).contains(&l), "{hz} Hz: {l}");
    }
    let l = level(7_500.0);
    assert!((0.6..0.75).contains(&l), "7.5 kHz: {l}");
    for hz in [9_500.0, 10_000.0, 12_000.0, 15_900.0, 19_000.0] {
        let l = level(hz);
        assert!(l < 0.001, "{hz} Hz: {l}");
    }
}

/// A tone keeps its pitch: the zero crossings of 1,000 Hz over 64 ms of the mixer's samples.
#[test]
fn a_tone_keeps_its_pitch() {
    let out = play(BATCH * 33, &|k| {
        (16_000.0 * sin(2.0 * core::f64::consts::PI * 1_000.0 * k as f64 / WORD_HZ)) as i16
    });
    let up = out[CLIP..].windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
    assert!((63..=65).contains(&up), "{up} periods in 64 ms");
}

/// Words are heard only while the companion's sound path is on: a frame ended without it is silence, and a clip of
/// silence does not reach the mixer.
#[test]
fn an_unpowered_companion_is_silence() {
    let mut f = bench("uif.wave");
    let mut w = UifWave::new(MACHINE_HZ);
    wr(&mut w, &mut f, false, 0, CSER, 1);
    wr(&mut w, &mut f, false, 0, CRDB, 5_000);
    let mut at = 1;
    for _ in 0..4 * BATCH {
        let now = w.due();
        bring(&mut w, &mut f, now, &mut at, &|_| 5_000);
        assert_eq!(w.end_frame(false), None);
    }
    assert_eq!((w.n_clips, w.n_words), (0, 4 * 5 * BATCH as u64));
    // powered: the next clip is heard
    for k in 1..=BATCH {
        let now = w.due();
        bring(&mut w, &mut f, now, &mut at, &|_| 5_000);
        assert_eq!(w.end_frame(true).is_some(), k == BATCH);
    }
    assert_eq!(w.n_clips, 1);
}

/// The state round-trips in the middle of a frame and of a clip, and the twin goes on with the same words.
#[test]
fn the_state_round_trips_in_the_middle_of_a_tone() {
    let mut f = bench("uif.wave");
    let mut w = UifWave::new(MACHINE_HZ);
    let tone = |k: usize| (12_000.0 * sin(0.11 * k as f64)) as i16;
    wr(&mut w, &mut f, false, 77, CSER, 1);
    wr(&mut w, &mut f, false, 78, CRDB, tone(0) as u16);
    let mut at = 1;
    for _ in 0..BATCH + 5 {
        let now = w.due();
        bring(&mut w, &mut f, now, &mut at, &tone);
        let _ = w.end_frame(true);
    }
    // two of the next frame's words are in
    for _ in 0..2 {
        assert!(w.dreq_take());
        wr(&mut w, &mut f, false, 90_000, CRDB, tone(at) as u16);
        at += 1;
    }
    w.unheard(5, true);
    let mut b = UifWave::new(MACHINE_HZ);
    let s = round_trip("upp.uif.wave", &mut w, &mut b);
    assert!(!s.is_empty());
    assert_eq!(w, b);
    assert_eq!((b.n, b.asked, b.n_dsp_words, b.n_dsp_clips), (2, 3, 5, 1));
    let mut at_b = at;
    for _ in 0..2 * BATCH {
        let now = w.due();
        assert_eq!(b.due(), now);
        bring(&mut w, &mut f, now, &mut at, &tone);
        bring(&mut b, &mut f, now, &mut at_b, &tone);
        assert_eq!(w.end_frame(true), b.end_frame(true));
    }
    assert_eq!(w, b);
    let (mut r, mut q) = (String::new(), String::new());
    w.report(&mut r).unwrap();
    b.report(&mut q).unwrap();
    assert_eq!(r, q);
    assert!(r.starts_with("uif.wave  running: 1 sound(s) from the MCU"), "{r}");
    assert_eq!(FRAME_WORDS, 5);
}
