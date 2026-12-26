// SPDX-License-Identifier: MPL-2.0

//! The mixer's contract, with no machine.

use ngfxe_device_bench::round_trip;
use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::save;
use ngfxe_part_audio::{
    AUDIO_EVENTS, AUDIO_RAMP, AUDIO_RATE, AUDIO_SOURCES, AUDIO_VOICES, Audio, GAIN_UNITY, SourceId, Tone, Wave,
    render_pairs,
};

/// The RH-20 machine clock.
const HZ: u32 = 26_000_000;
const RATE: usize = AUDIO_RATE as usize;
const RAMP: usize = AUDIO_RAMP as usize;

/// `s` seconds in machine ticks, truncated.
fn secs(s: f64) -> u64 {
    (s * f64::from(HZ)) as u64
}

/// `2^(n/12)` in Q16, `n = 0..12`: equal temperament.
const SEMITONE_Q16: [u32; 12] = [
    65536, 69433, 73562, 77936, 82570, 87480, 92682, 98193, 104032, 110218, 116772, 123715,
];

/// The tone a MIDI note plays in these tests' scenes: `key` on equal temperament (69 = A4 = 440 Hz), `velocity` 1..=127
/// as the level, duty 128.
fn note(key: u8, velocity: u8, wave: Wave) -> Tone {
    let d = i32::from(key) - 69;
    let f = (440_000u64 * u64::from(SEMITONE_Q16[d.rem_euclid(12) as usize])) >> 16; // mHz
    let oct = d.div_euclid(12);
    let f = if oct >= 0 { f << oct } else { f >> -oct };
    Tone {
        freq_mhz: [f as u32, 0],
        level: u16::from(velocity) * 258,
        wave: wave as u8,
        duty: 128,
    }
}

// No libm: the few trigonometric values the checks need, by series.
const PI: f64 = core::f64::consts::PI;

fn t_sin(mut x: f64) -> f64 {
    while x > PI {
        x -= 2.0 * PI;
    }
    while x < -PI {
        x += 2.0 * PI;
    }
    let (mut term, mut sum) = (x, x);
    for n in 1..12 {
        term *= -x * x / f64::from((2 * n) * (2 * n + 1));
        sum += term;
    }
    sum
}

fn t_cos(x: f64) -> f64 {
    t_sin(x + PI / 2.0)
}

/// Rising zero crossings over `[a, b)` per second.
fn freq_of(x: &[i16], a: usize, b: usize) -> f64 {
    let zc = (a + 1..b).filter(|&i| x[i - 1] < 0 && x[i] >= 0).count();
    zc as f64 * RATE as f64 / (b - a) as f64
}

/// Goertzel power of `f` Hz over `[a, b)`, normalised by the length.
fn power_at(x: &[i16], a: usize, b: usize, f: f64) -> f64 {
    let w = 2.0 * PI * f / RATE as f64;
    let c = 2.0 * t_cos(w);
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for &xi in &x[a..b] {
        let s0 = f64::from(xi) / 32768.0 + c * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    let p = s1 * s1 + s2 * s2 - c * s1 * s2;
    p / ((b - a) as f64 * (b - a) as f64)
}

fn peak_of(x: &[i16], a: usize, b: usize) -> i32 {
    x[a..b].iter().map(|&v| i32::from(v).abs()).max().unwrap_or(0)
}

fn all_zero(x: &[i16], a: usize, b: usize) -> bool {
    x[a..b].iter().all(|&v| v == 0)
}

/// The refusals (a clock of 0, a source past the last, a bad source or voice, a rate of 0) and the tick-to-sample map.
#[test]
fn test_basics() {
    assert_eq!(Audio::new(0).unwrap_err(), ResultCode::ErrInval);
    let mut a = Audio::new(HZ).unwrap();
    for i in 0..AUDIO_SOURCES as u32 {
        assert_eq!(a.source("s"), Some(SourceId(i)));
    }
    assert_eq!(a.source("one too many"), None);
    let t = Tone::default();
    assert_eq!(a.tone(SourceId(99), 0, 0, &t), Err(ResultCode::ErrInval));
    assert_eq!(
        a.tone(SourceId(0), AUDIO_VOICES as u32, 0, &t),
        Err(ResultCode::ErrInval)
    );
    assert_eq!(a.pcm(SourceId(0), 0, 0, &[]), Err(ResultCode::ErrInval));
    // a tick maps to the first sample at or after it
    assert_eq!(a.sample_of(0), 0);
    assert_eq!(a.sample_of(1), 1);
    assert_eq!(a.sample_of(u64::from(HZ / AUDIO_RATE)), 1);
    assert_eq!(a.sample_of(u64::from(HZ)), u64::from(AUDIO_RATE));
}

/// One scripted scene.
fn scene(a: &mut Audio, src: SourceId) {
    let t = Tone {
        freq_mhz: [1_000_000, 0], // 1 kHz sine, 0.10 .. 0.60 s
        level: 0x4000,
        wave: Wave::Sine as u8,
        duty: 0,
    };
    a.tone(src, 0, secs(0.10), &t).unwrap();
    a.off(src, 0, secs(0.60)).unwrap();
    let t = Tone {
        freq_mhz: [770_000, 1_336_000], // DTMF 5, 0.70 .. 0.90 s
        level: 0x2000,
        ..Tone::default()
    };
    a.tone(src, 1, secs(0.70), &t).unwrap();
    a.off(src, 1, secs(0.90)).unwrap();
    let t = Tone {
        freq_mhz: [999_800, 0], // the buzzer: 14 % pulse, 1.0 .. 1.3 s
        level: 0x3000,
        wave: Wave::Pulse as u8,
        duty: 36,
    };
    a.tone(src, 2, secs(1.00), &t).unwrap();
    a.off(src, 2, secs(1.30)).unwrap();
}

/// The scene's tones where their events put them (the sine, the DTMF pair, the pulse's duty), and the stream the same
/// whatever the render cadence.
#[test]
fn test_tones() {
    let mut a = Audio::new(HZ).unwrap();
    let mut b = Audio::new(HZ).unwrap();
    let (mut ca, mut cb) = (Vec::<i16>::new(), Vec::<i16>::new());
    let sa = a.source("t").unwrap();
    let sb = b.source("t").unwrap();
    scene(&mut a, sa);
    scene(&mut b, sb);

    // a: one render; b: 997 ragged ones, with a zero-length one mixed in
    a.render(secs(1.5), |p| ca.extend_from_slice(p));
    let mut t = 0u64;
    let mut i = 0u32;
    while t < secs(1.5) {
        t += u64::from(2311 + i.wrapping_mul(7919) % 50021);
        if t > secs(1.5) {
            t = secs(1.5);
        }
        b.render(t, |p| cb.extend_from_slice(p));
        if i == 5 {
            b.render(t, |p| cb.extend_from_slice(p));
        }
        i += 1;
    }
    // the stream does not depend on the render cadence
    assert_eq!(ca.len(), RATE * 3 / 2);
    assert_eq!(cb.len(), ca.len());
    assert_eq!(ca, cb);

    let x = &ca;
    // silence, exactly, until the first event
    assert!(all_zero(x, 0, RATE / 10));
    // the sine: 1 kHz, peak at its level once the ramp is over
    assert!((freq_of(x, RATE / 5, RATE / 2) - 1000.0).abs() < 5.0);
    let pk = peak_of(x, RATE / 5, RATE / 2);
    assert!((0x4000 - 64..=0x4000 + 1).contains(&pk), "sine peak {pk}");
    // ... and silence again once its release ramp is done
    assert!(all_zero(x, RATE * 6 / 10 + RAMP + 1, RATE * 7 / 10));
    // DTMF: both components, and nothing much elsewhere
    let (d0, d1) = (RATE * 72 / 100, RATE * 88 / 100);
    let (p770, p1336) = (power_at(x, d0, d1, 770.0), power_at(x, d0, d1, 1336.0));
    let (p1000, p1209) = (power_at(x, d0, d1, 1000.0), power_at(x, d0, d1, 1209.0));
    assert!(p770 > 0.01 && p1336 > 0.01);
    assert!(p770 > 100.0 * p1000 && p1336 > 100.0 * p1209);
    // the pulse: its frequency and its duty (36/256 = 14 %), counted above the middle of its swing, its mean taken out
    let (b0, b1) = (RATE * 105 / 100, RATE * 125 / 100);
    assert!((freq_of(x, b0, b1) - 999.8).abs() < 5.0);
    let pulse: Vec<f64> = x[b0..b1].iter().map(|&v| f64::from(v)).collect();
    let (low, top) = pulse
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, t), &v| (l.min(v), t.max(v)));
    let high = pulse.iter().filter(|&&v| v > f64::midpoint(low, top)).count();
    let duty = high as f64 / pulse.len() as f64;
    assert!(duty > 0.12 && duty < 0.16, "pulse duty {duty}");
    let mean = pulse.iter().sum::<f64>() / pulse.len() as f64;
    assert!(mean.abs() < 100.0, "pulse mean {mean}");

    // accounting: three voices sounded for 0.5 + 0.2 + 0.3 s plus ramps
    let snd = a.sounding_samples() as f64 / RATE as f64;
    assert!(snd > 0.99 && snd < 1.02, "sounding seconds {snd}");
    let c = a.source_counters(sa).unwrap();
    assert_eq!((c.n_tones, c.n_offs, c.n_late), (3, 3, 0));
    assert_eq!(a.n_clipped(), 0);
}

/// A PCM clip resampled into place, a late event applied at once and counted, the power's stop, a full queue's refusal.
#[test]
fn test_pcm_late_stop() {
    let mut a = Audio::new(HZ).unwrap();
    let mut c = Vec::<i16>::new();
    let s = a.source("pcm").unwrap();

    // 0.1 s of a 500 Hz sine at 8 kHz, from 0.2 s: resampled, it is 0.2 s ... 0.3 s of 500 Hz at 16 kHz
    let clip: Vec<i16> = (0..800)
        .map(|i| (10000.0 * t_sin(2.0 * PI * 500.0 * f64::from(i) / 8000.0)) as i16)
        .collect();
    assert_eq!(a.pcm(s, secs(0.2), 8000, &clip), Ok(()));
    a.render(secs(0.5), |p| c.extend_from_slice(p));
    assert_eq!(c.len(), RATE / 2);
    assert!(all_zero(&c, 0, RATE / 5));
    assert!((freq_of(&c, RATE / 5 + 10, RATE * 3 / 10 - 10) - 500.0).abs() < 10.0);
    let pk = peak_of(&c, RATE / 5, RATE * 3 / 10);
    assert!(pk > 9500 && pk <= 10000, "clip peak {pk}");
    assert!(all_zero(&c, RATE * 3 / 10 + 2, RATE / 2));
    assert_eq!(a.source_counters(s).unwrap().clips, 0); // played, freed

    // an event in the past is applied now, and counted
    let t = Tone {
        freq_mhz: [2_000_000, 0],
        level: 0x1000,
        ..Tone::default()
    };
    assert_eq!(a.tone(s, 3, secs(0.1), &t), Ok(()));
    assert_eq!(a.source_counters(s).unwrap().n_late, 1);
    a.render(secs(0.6), |p| c.extend_from_slice(p));
    let (on, f) = a.sounding();
    assert!(on);
    assert_eq!(f, 2_000_000);
    assert!(peak_of(&c, RATE / 2 + RAMP, c.len()) > 0x0F00);

    // the power goes: everything stops, clips still to come are dropped
    assert_eq!(a.pcm(s, secs(0.9), 8000, &clip), Ok(()));
    a.stop_all(secs(0.7));
    assert_eq!(a.source_counters(s).unwrap().clips, 0);
    a.render(secs(1.0), |p| c.extend_from_slice(p));
    assert!(!a.sounding().0);
    assert!(all_zero(&c, RATE * 7 / 10 + RAMP + 1, c.len()));

    // a full queue refuses, and says so
    for i in 0..AUDIO_EVENTS as u64 {
        let _ = a.off(s, 0, secs(2.0) + i);
    }
    assert_eq!(a.off(s, 0, secs(3.0)), Err(ResultCode::ErrNomem));
    assert_eq!(a.source_counters(s).unwrap().n_dropped, 1);
}

/// A producer that posts ahead of the machine, stopped while a note it posted for a later tick waits in the queue. An
/// `off` at the stop's tick sorts before that note, which then sounds for good; `silence` withdraws what was posted for
/// later samples, turns off what sounds, and the source is silent from the stop on.
#[test]
fn test_silence_withdraws_what_was_posted_ahead() {
    let (mut a, mut b) = (Audio::new(HZ).unwrap(), Audio::new(HZ).unwrap());
    let (sa, sb) = (a.source("dsp-midi").unwrap(), b.source("dsp-midi").unwrap());
    let (mut ca, mut cb) = (Vec::<i16>::new(), Vec::<i16>::new());
    for (x, s) in [(&mut a, sa), (&mut b, sb)] {
        // A4 on voice 0 from 0.10 s; voice 1's note from 0.20 s, its off at 0.45 s; then, posted ahead as the
        // synthesiser does 40 ms before their time, A4's off and A5 on voice 0 at 0.50 s (A5's own off is not yet due
        // to be posted)
        x.tone(s, 0, secs(0.10), &note(69, 100, Wave::Triangle)).unwrap();
        x.tone(s, 1, secs(0.20), &note(64, 100, Wave::Triangle)).unwrap();
        x.off(s, 1, secs(0.45)).unwrap();
        x.render(secs(0.47), |_| {});
        x.off(s, 0, secs(0.50)).unwrap();
        x.tone(s, 0, secs(0.50), &note(81, 100, Wave::Triangle)).unwrap();
    }
    let stop = secs(0.48);
    // the stop as an off per sounding voice: before the queued note, which sounds from 0.50 s for good
    b.off(sb, 0, stop).unwrap();
    b.render(secs(3.0), |p| cb.extend_from_slice(p));
    let (on, f) = b.sounding();
    assert!(on && f == 880_000, "A5 still sounds 2.5 s after the stop ({f} mHz)");
    assert!(peak_of(&cb, cb.len() - RATE / 10, cb.len()) > 0x1000);

    // the stop as a silence: the queued off and note withdrawn, voice 0 turned off at the stop (voice 1's own off at
    // 0.45 s is before it and stays; it sounds no more at the stop, so it gets none)
    assert_eq!(a.silence(sa, stop), Ok(()));
    let c = a.source_counters(sa).unwrap();
    assert_eq!(
        (c.pending, c.n_offs, c.n_tones),
        (1, 3, 3),
        "one off queued; the withdrawn ones stay asked for"
    );
    assert_eq!(
        a.last_pending(sa).map(|(k, off, _)| (k, off)),
        Some((a.sample_of(stop), true))
    );
    a.render(secs(3.0), |p| ca.extend_from_slice(p));
    assert!(!a.sounding().0);
    let k = a.sample_of(stop) as usize - RATE * 47 / 100; // the stop's sample in what this render wrote
    assert!(peak_of(&ca, 0, k) > 0x1000, "A4 up to the stop");
    assert!(
        all_zero(&ca, k + RAMP + 1, ca.len()),
        "silent from the stop, after its ramp"
    );
    assert_eq!(a.silence(SourceId(9), stop), Err(ResultCode::ErrInval));
}

/// With nothing queued past its tick, a silence posts exactly the offs of an `off` per sounding voice, in voice order
/// (the same mixer, counters, sequence and queue). A change for the silence's own sample stays; a silence before what
/// was rendered is late for its offs and withdraws every queued change; a clip not yet started is withdrawn and one
/// playing plays out.
#[test]
fn test_silence_with_nothing_ahead_is_an_off_per_sounding_voice() {
    let (mut a, mut b) = (Audio::new(HZ).unwrap(), Audio::new(HZ).unwrap());
    let (sa, sb) = (a.source("dsp-midi").unwrap(), b.source("dsp-midi").unwrap());
    for (x, s) in [(&mut a, sa), (&mut b, sb)] {
        x.tone(s, 2, secs(0.10), &note(60, 90, Wave::Triangle)).unwrap();
        x.tone(s, 5, secs(0.12), &note(67, 90, Wave::Triangle)).unwrap();
        x.tone(s, 7, secs(0.14), &note(72, 90, Wave::Triangle)).unwrap();
        x.off(s, 5, secs(0.20)).unwrap();
        x.render(secs(0.15), |_| {});
        // a note for the stop's own tick, asked for before the stop
        x.tone(s, 9, secs(0.30), &note(76, 90, Wave::Triangle)).unwrap();
    }
    for v in [2, 7, 9] {
        b.off(sb, v, secs(0.30)).unwrap();
    }
    assert_eq!(a.silence(sa, secs(0.30)), Ok(()));
    assert_eq!(a, b, "the offs an off per sounding voice posts, and nothing else");

    // late: every queued change is after the stop; the offs go at the render position
    let mut c = Audio::new(HZ).unwrap();
    let s = c.source("dsp-midi").unwrap();
    c.tone(s, 0, secs(0.10), &note(69, 100, Wave::Triangle)).unwrap();
    c.tone(s, 1, secs(0.60), &note(70, 100, Wave::Triangle)).unwrap();
    let clip: Vec<i16> = (0..1600).map(|i: i32| ((i * 37) % 4000 - 2000) as i16).collect();
    c.pcm(s, secs(0.40), 8000, &clip).unwrap();
    c.pcm(s, secs(0.80), 8000, &clip).unwrap();
    c.render(secs(0.50), |_| {});
    assert_eq!(c.silence(s, secs(0.45)), Ok(()));
    let k = c.source_counters(s).unwrap();
    assert_eq!(
        (k.pending, k.clips, k.n_late, k.n_offs),
        (1, 1, 1, 1),
        "one late off; the playing clip kept"
    );
    let mut pcm = Vec::new();
    c.render(secs(1.0), |p| pcm.extend_from_slice(p));
    assert!(
        peak_of(&pcm, 0, RATE / 10) > 0,
        "the clip started before the stop plays out"
    );
    assert!(
        all_zero(&pcm, RATE / 10 + 1, pcm.len()),
        "then nothing: no note, no clip"
    );
}

/// A mixer restored mid-scene (a tone sounding, one ramping, a clip half played, changes still queued) renders the rest
/// sample for sample as the original.
#[test]
fn test_state_roundtrip() {
    let mut a = Audio::new(HZ).unwrap();
    let mut b = Audio::new(HZ).unwrap();
    let sa = a.source("dsp").unwrap();
    let sb = b.source("dsp").unwrap();
    assert_eq!(sa, sb);
    let (mut ca, mut cb) = (Vec::<i16>::new(), Vec::<i16>::new());
    scene(&mut a, sa);
    let clip: Vec<i16> = (0..800).map(|i: i32| ((i * 37) % 4000 - 2000) as i16).collect();
    a.pcm(sa, secs(0.40), 8000, &clip).unwrap();
    a.render(secs(0.45), |p| ca.extend_from_slice(p)); // mid-tone, mid-clip
    let before = ca.len();
    round_trip("audio", &mut a, &mut b);
    a.render(secs(1.50), |p| ca.extend_from_slice(p));
    b.render(secs(1.50), |p| cb.extend_from_slice(p));
    assert_eq!(cb.len(), ca.len() - before);
    assert!(!cb.is_empty());
    assert_eq!(ca[before..], cb[..]);
    assert_eq!(b.sounding_samples(), a.sounding_samples());
}

/// The mixer's share of the runner's synthetic run: 0.1 s of a silent machine at 26 MHz with the runner's three sources
/// in its order (`buzzer`, `dsp`, `dsp-midi`) is exactly 1,600 zero samples, and the report prints its pinned lines.
#[test]
fn test_audio_the_mixers_share() {
    let mut a = Audio::new(HZ).unwrap();
    for name in ["buzzer", "dsp", "dsp-midi"] {
        a.source(name).unwrap();
    }
    let mut pcm = Vec::new();
    a.render(2_600_000, |p| pcm.extend_from_slice(p));
    assert_eq!(pcm.len(), 1600);
    assert!(pcm.iter().all(|&x| x == 0));
    let mut r = String::new();
    a.report(&mut r).unwrap();
    assert!(
        r.contains("audio     16000 Hz mono: 0.10 s rendered, sound in 0.00 s"),
        "{r}"
    );
    assert_eq!(
        r,
        "audio     16000 Hz mono: 0.10 s rendered, sound in 0.00 s, peak 0/32767, 0 clipped sample(s)\n\
         audio     source buzzer   tones=0 offs=0 clips=0 sounding 0.00 s  late=0 dropped=0\n\
         audio     source dsp      tones=0 offs=0 clips=0 sounding 0.00 s  late=0 dropped=0\n\
         audio     source dsp-midi tones=0 offs=0 clips=0 sounding 0.00 s  late=0 dropped=0\n"
    );
    // Its section: 48 bytes of stream and 712 per idle source, restored into a mixer built the same way.
    assert_eq!(save("audio", &mut a).unwrap().len(), 48 + 3 * 712);
    let mut b = Audio::new(HZ).unwrap();
    for name in ["buzzer", "dsp", "dsp-midi"] {
        b.source(name).unwrap();
    }
    round_trip("audio", &mut a, &mut b);
}

/// A streamed sound: a producer that carries on from where its source's last clip ends (`Audio::clips_end`) and starts
/// a clip on a sample (`Audio::tick_of`) joins its clips sample for sample, whatever the cadence.
#[test]
fn clips_streamed_from_where_the_last_ends_join_up() {
    let whole: Vec<i16> = (0..4_000).map(|i| ((i * 37) % 2_000 - 1_000) as i16).collect();
    let mut one = Audio::new(HZ).unwrap();
    let s = one.source("s").unwrap();
    assert_eq!(one.clips_end(s), None);
    one.pcm(s, one.tick_of(100), AUDIO_RATE, &whole).unwrap();
    assert_eq!(one.clips_end(s), Some(100 + 4_000));
    assert_eq!(one.sample_of(one.tick_of(100)), 100);
    assert_eq!(one.sample_of(one.tick_of(0)), 0);
    let mut a: Vec<i16> = Vec::new();
    one.render(secs(0.5), |b| a.extend_from_slice(b));
    // the same samples posted in pieces of 160, each from the last one's end
    let mut many = Audio::new(HZ).unwrap();
    let s = many.source("s").unwrap();
    let mut at = 100u64;
    for chunk in whole.chunks(160) {
        let from = many.clips_end(s).unwrap_or(at);
        many.pcm(s, many.tick_of(from), AUDIO_RATE, chunk).unwrap();
        at = from + chunk.len() as u64;
        many.render(many.tick_of(at.saturating_sub(80)), |_| {});
    }
    let mut b: Vec<i16> = Vec::new();
    many.render(secs(0.5), |x| b.extend_from_slice(x));
    assert_eq!(&a[a.len() - b.len()..], &b[..], "the pieces join up");
    // an 8 kHz clip lasts twice its samples
    let mut h = Audio::new(HZ).unwrap();
    let s = h.source("h").unwrap();
    h.pcm(s, 0, 8_000, &[1, 2, 3]).unwrap();
    assert_eq!(h.clips_end(s), Some(6));
}

/// A sound at half the mixer's rate that comes in stretches, each with the last sample before it, is one sound: a level
/// stays level over the joints, where clips of their own dip.
#[test]
fn stretches_at_half_the_rate_join_up() {
    let heard = |play: &dyn Fn(&mut Audio, SourceId, u64, u64)| {
        let mut a = Audio::new(HZ).unwrap();
        let s = a.source("s").unwrap();
        for n in 0..4 {
            let at = a.tick_of(n * 32);
            play(&mut a, s, at, n);
        }
        let mut b: Vec<i16> = Vec::new();
        a.render(a.tick_of(129), |x| b.extend_from_slice(x));
        b
    };
    let whole = heard(&|a, s, at, n| {
        let mut p = [1_000; 17];
        p[0] = if n == 0 { 0 } else { 1_000 };
        a.stream(s, at, &p).unwrap();
    });
    assert_eq!((whole[0], whole[1..].iter().all(|&x| x == 1_000)), (500, true));
    let apart = heard(&|a, s, at, _| a.pcm(s, at, AUDIO_RATE / 2, &[1_000; 16]).unwrap());
    assert_eq!(apart.iter().filter(|&&x| x == 500).count(), 4);
}

/// A response like a small buzzer's: loudest at 3 kHz.
const RESPONSE: [(u16, u8); 5] = [(500, 12), (1500, 9), (3000, 0), (4000, 8), (8000, 26)];

/// `10^(-dB/20)` of [`RESPONSE`] at `hz`, on its straight lines.
fn response_at(hz: f64) -> f64 {
    const DOWN: [f64; 5] = [0.251_19, 0.354_81, 1.0, 0.398_11, 0.050_12];
    let i = RESPONSE
        .iter()
        .position(|p| f64::from(p.0) >= hz)
        .expect("a point above");
    if i == 0 {
        return DOWN[0];
    }
    let (a, b) = (f64::from(RESPONSE[i - 1].0), f64::from(RESPONSE[i].0));
    DOWN[i - 1] + (DOWN[i] - DOWN[i - 1]) * (hz - a) / (b - a)
}

/// One second of a pulse of `duty`/256 at `mhz`, as `wave` plays it.
fn pulse(wave: Wave, mhz: u32, duty: u8, response: &[(u16, u8)]) -> Vec<i16> {
    let mut a = Audio::new(HZ).unwrap();
    let src = a.source("buzzer").unwrap();
    a.set_sounder(response.iter().copied());
    let t = Tone {
        freq_mhz: [mhz, 0],
        level: 0x4000,
        wave: wave as u8,
        duty,
    };
    a.tone(src, 0, 0, &t).unwrap();
    let mut x = Vec::new();
    a.render(secs(1.1), |p| x.extend_from_slice(p));
    x[RATE / 10..].to_vec()
}

/// A thin pulse through a sounder is its note's overtones below 8 kHz and nothing else. Each is as strong as the pulse
/// has it, `4/(πk) · sin(πkd)`, at the response there. The pulse itself, as the mixer plays it, has tones between them
/// that are folded back from above 8 kHz.
#[test]
fn a_sounder_gives_back_the_overtones_and_no_tone_between_them() {
    const NOTE: f64 = 1319.0;
    const DUTY: f64 = 16.0 / 256.0;
    let power = |x: &[i16], hz: f64| power_at(x, 0, RATE, hz);
    let heard = pulse(Wave::Sounder, 1_319_000, 16, &RESPONSE);
    let plain = pulse(Wave::Pulse, 1_319_000, 16, &RESPONSE);
    for k in 1..=6 {
        let k = f64::from(k);
        let pulse = 4.0 / (PI * k) * t_sin(PI * k * DUTY);
        let want = pulse * response_at(NOTE * k) * 0.5; // the level is half of full scale
        // a steady tone's Goertzel power is a quarter of its amplitude squared
        let got = 2.0 * power(&heard, NOTE * k).sqrt();
        assert!(
            (got - want).abs() < 0.01 * want + 0.0001,
            "overtone {k}: {got} for {want}"
        );
    }
    // the 7th to the 11th overtone, folded back at 8 kHz
    for k in 7..=11 {
        let folded = 16_000.0 - NOTE * f64::from(k);
        let (p, s) = (power(&plain, folded), power(&heard, folded));
        assert!(p > 1e-6, "the plain pulse has overtone {k} at {folded} Hz: {p}");
        assert!(s < 1e-9, "the sounder has nothing there: {s}");
    }
    // none of its notes reaches full scale, and a tone at or past half the rate is silence
    assert!(peak_of(&heard, 0, RATE) < 0x4000);
    assert!(all_zero(&pulse(Wave::Sounder, 8_000_000, 128, &RESPONSE), 0, RATE));
    // so is a pulse of no width, and a sounder with no response
    assert!(all_zero(&pulse(Wave::Sounder, 1_319_000, 0, &RESPONSE), 0, RATE));
    assert!(all_zero(&pulse(Wave::Sounder, 1_319_000, 16, &[]), 0, RATE));
}

/// Another response is heard from the next sample on, in the middle of a note, and is in no state: the mixers stay
/// equal and save the same bytes, and a saved one loads into a mixer with the other response and plays on with that.
#[test]
fn a_response_is_heard_at_once_and_is_not_state() {
    const OTHER: [(u16, u8); 2] = [(1000, 0), (8000, 40)];
    let mut a = Audio::new(HZ).unwrap();
    let src = a.source("buzzer").unwrap();
    a.set_sounder(RESPONSE);
    let t = Tone {
        freq_mhz: [740_000, 0],
        level: 0x4000,
        wave: Wave::Sounder as u8,
        duty: 10,
    };
    a.tone(src, 0, 0, &t).unwrap();
    a.render(secs(0.5), |_| {});
    let mut b = a.clone();
    b.set_sounder(OTHER);
    assert_eq!(a, b, "a response is no state");
    let saved = save("audio", &mut a).unwrap();
    assert_eq!(save("audio", &mut b).unwrap(), saved);
    let mut c = Audio::new(HZ).unwrap();
    c.source("buzzer").unwrap();
    c.set_sounder(OTHER);
    ngfxe_emu_state::load("audio", &mut c, &saved).unwrap();
    let on = |m: &mut Audio| {
        let mut x = Vec::new();
        m.render(secs(0.6), |p| x.extend_from_slice(p));
        x
    };
    let (xa, xb, xc) = (on(&mut a), on(&mut b), on(&mut c));
    assert_eq!(xb, xc, "the loaded one plays on with the response it was given");
    assert_ne!(xa[..8], xb[..8], "heard from the next sample");
    // 740 Hz is 11 dB down in the first response and nothing down in the other
    let p = |x: &[i16]| power_at(x, 0, x.len(), 740.0);
    assert!(p(&xb) > 8.0 * p(&xa), "{} for {}", p(&xb), p(&xa));
}

/// A source's gain scales what it plays from the next sample rendered, a tone already sounding too, and leaves the other
/// sources alone; at unity the stream is the same sample for sample; it is no state.
#[test]
fn a_gain_follows_a_sounding_tone_and_is_not_state() {
    let t = Tone {
        freq_mhz: [1_000_000, 0],
        level: 0x4000,
        wave: Wave::Sine as u8,
        duty: 0,
    };
    let mk = || {
        let mut m = Audio::new(HZ).unwrap();
        let (s, o) = (m.source("dsp").unwrap(), m.source("other").unwrap());
        m.tone(s, 0, 0, &t).unwrap();
        m.tone(o, 0, secs(1.0), &t).unwrap();
        (m, s)
    };
    let (mut a, _) = mk();
    let (mut b, sb) = mk();
    let (mut xa, mut xb) = (Vec::<i16>::new(), Vec::<i16>::new());
    a.render(secs(0.5), |p| xa.extend_from_slice(p));
    b.set_gain(sb, GAIN_UNITY);
    b.render(secs(0.5), |p| xb.extend_from_slice(p));
    assert_eq!(xa, xb, "unity leaves the stream as it was");
    // 12 dB down (a quarter) from here on, the tone still sounding
    b.set_gain(sb, GAIN_UNITY / 4);
    b.set_gain(SourceId(AUDIO_SOURCES as u32), 0); // ignored
    assert_eq!(a, b, "a gain is no state");
    assert_eq!(save("audio", &mut b).unwrap(), save("audio", &mut a).unwrap());
    a.render(secs(1.5), |p| xa.extend_from_slice(p));
    b.render(secs(1.5), |p| xb.extend_from_slice(p));
    let (h, one) = (RATE / 2, RATE);
    let (pa, pb) = (peak_of(&xa, h + RAMP, one), peak_of(&xb, h + RAMP, one));
    assert!((pa / 4 - 1..=pa / 4 + 1).contains(&pb), "{pb} for {pa}");
    // the other source's tone, from 1 s, is the same in both: what differs is the first source's three quarters
    let d: Vec<i16> = xa.iter().zip(&xb).map(|(&x, &y)| x - y).collect();
    let q = peak_of(&d, one + 2 * RAMP, RATE * 3 / 2);
    assert!((pa * 3 / 4 - 2..=pa * 3 / 4 + 2).contains(&q), "{q} for {pa}");
}

/// Two mixers, the mean's and half the difference's, make a phone's left and right.
#[test]
fn a_mean_and_half_a_difference_render_as_left_and_right() {
    // a tick a sample
    let mut mean = Audio::new(AUDIO_RATE).unwrap();
    let a = mean.source("codec").unwrap();
    let mut side = mean.beside();
    mean.pcm(a, 0, AUDIO_RATE, &[2_000; 1_200]).unwrap();
    side.pcm(a, 600, AUDIO_RATE, &[500; 100]).unwrap();
    let (mut out, mut blocks) = (Vec::new(), 0);
    render_pairs(&mut mean, &mut side, 1_000, |b| {
        blocks += 1;
        out.extend_from_slice(b);
    });
    assert_eq!((out.len(), blocks), (2_000, 2));
    for (k, lr) in out.chunks_exact(2).enumerate() {
        let want = if (600..700).contains(&k) {
            [2_500, 1_500]
        } else {
            [2_000; 2]
        };
        assert_eq!(lr, want, "sample {k}");
    }
    assert_eq!((mean.pos(), side.pos()), (1_000, 1_000));
}

/// A mixer beside one already under way has its sources and its place in the stream, and none of its sound.
#[test]
fn a_mixer_beside_another_starts_where_it_stands() {
    let mut mean = Audio::new(AUDIO_RATE).unwrap();
    let a = mean.source("buzzer").unwrap();
    let b = mean.source("dsp").unwrap();
    mean.pcm(a, 0, AUDIO_RATE, &[900; 700]).unwrap();
    let mut alone = Vec::new();
    mean.render(500, |x| alone.extend_from_slice(x));
    let mut side = mean.beside();
    assert_eq!((side.pos(), side.clips_end(a), side.clips_end(b)), (500, None, None));
    assert!(side.pcm(b, 500, AUDIO_RATE, &[1]).is_ok(), "the same sources");
    let mut side = mean.beside();
    let mut out = Vec::new();
    render_pairs(&mut mean, &mut side, 800, |x| out.extend_from_slice(x));
    let want: Vec<i16> = (500..800).flat_map(|k| [if k < 700 { 900 } else { 0 }; 2]).collect();
    assert_eq!(out, want);
}
