// SPDX-License-Identifier: MPL-2.0

//! The pre-registered analysis of the DSP's sound, fixed as code before the first analysed run.
//!
//! It covers the earpiece words with their dither removed, a tone's components by Goertzel against the `F3/00`
//! record's, a tune's note onsets against the note starts the HLE's synthesiser schedules for the same song, and the
//! notes' harmonics.
//!
//! Plain arithmetic, so every host gets the same numbers: the library policy bars `f64::cos` and friends.

use ngfxe_dsp::ports::{McuPeek, NoPort};
use ngfxe_dsp_hle_mdi::midi::{Event, Midi};

/// The earpiece words' rate: five a frame, 8,000 frames a second.
pub const WORD_HZ: f64 = 40_000.0;
/// The frames' rate: the DSP's audio samples.
pub const FRAME_HZ: f64 = 8_000.0;
/// The step clock: the UPP's system clock.
pub const STEP_HZ: f64 = ngfxe_ip_upp::clock::SYSCLK_HZ as f64;

/// `cos x` by its Taylor series past a reduction to [-π, π].
#[must_use]
pub fn cos(x: f64) -> f64 {
    let tau = 2.0 * std::f64::consts::PI;
    let x = x - tau * (x / tau).round();
    let (x2, mut term, mut sum) = (x * x, 1.0f64, 1.0f64);
    for n in 1..=15u32 {
        term *= -x2 / f64::from((2 * n - 1) * (2 * n));
        sum += term;
    }
    sum
}

/// `10 log10 x` by a series: `ln x` from the exponent and a 16-term atanh series of the mantissa.
#[must_use]
pub fn db(x: f64) -> f64 {
    if x <= 0.0 {
        return f64::NEG_INFINITY;
    }
    // x = m · 2^e with m in [1, 2)
    let (mut m, mut e) = (x, 0i32);
    while m >= 2.0 {
        m /= 2.0;
        e += 1;
    }
    while m < 1.0 {
        m *= 2.0;
        e -= 1;
    }
    let y = (m - 1.0) / (m + 1.0);
    let (y2, mut term, mut sum) = (y * y, y, 0.0f64);
    for k in 0..16 {
        sum += term / f64::from(2 * k + 1);
        term *= y2;
    }
    let ln = 2.0 * sum + f64::from(e) * std::f64::consts::LN_2;
    10.0 * ln / std::f64::consts::LN_10
}

/// The dither removed: `s[n] = (w[n] + w[n + 1]) / 2`, one shorter than `w`.
#[must_use]
pub fn dither_free(w: &[i16]) -> Vec<f64> {
    w.windows(2)
        .map(|p| (f64::from(p[0]) + f64::from(p[1])) / 2.0)
        .collect()
}

/// `x` under a Hann window.
#[must_use]
pub fn hann(x: &[f64]) -> Vec<f64> {
    let n = x.len() as f64;
    x.iter()
        .enumerate()
        .map(|(k, &v)| v * (0.5 - 0.5 * cos(2.0 * std::f64::consts::PI * k as f64 / n)))
        .collect()
}

/// The power of `w` (sampled at `rate`) at `f` Hz: a single-bin DFT by Goertzel's recurrence.
#[must_use]
pub fn power_at(w: &[f64], rate: f64, f: f64) -> f64 {
    let c = 2.0 * cos(2.0 * std::f64::consts::PI * f / rate);
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for &v in w {
        let s = v + c * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    s1 * s1 + s2 * s2 - c * s1 * s2
}

/// One asked component and the measured one matched to it.
#[derive(Clone, Debug)]
pub struct Matched {
    /// The record's frequency, Hz.
    pub asked: f64,
    /// The measured component's refined frequency, Hz.
    pub heard: f64,
    /// Its power relative to the strongest measured component, dB.
    pub rel_db: f64,
}

/// A tone's components.
#[derive(Clone, Debug)]
pub struct ToneComponents {
    /// The analysis bin, Hz: `WORD_HZ / N`.
    pub bin: f64,
    /// Each asked component with its measured match (matched nearest first).
    pub matched: Vec<Matched>,
}

impl ToneComponents {
    /// The tones' first clause: every asked component within one bin of its match.
    #[must_use]
    pub fn within_a_bin(&self) -> bool {
        !self.matched.is_empty() && self.matched.iter().all(|m| (m.heard - m.asked).abs() <= self.bin)
    }
}

/// The components of `s` (the dither-free words at [`WORD_HZ`]) against the `asked` frequencies.
#[must_use]
pub fn tone_components(s: &[f64], asked: &[f64]) -> ToneComponents {
    let mut asked: Vec<f64> = asked.to_vec();
    asked.sort_by(f64::total_cmp);
    asked.dedup();
    let x = hann(s);
    let bin = WORD_HZ / s.len() as f64;
    // the spectrum on the whole-Hz grid, 100 to 3,900 Hz
    let grid: Vec<(f64, f64)> = (100..=3_900)
        .map(|f| (f64::from(f), power_at(&x, WORD_HZ, f64::from(f))))
        .collect();
    let mut maxima: Vec<(f64, f64)> = grid
        .windows(3)
        .filter(|w| w[1].1 > w[0].1 && w[1].1 >= w[2].1)
        .map(|w| w[1])
        .collect();
    maxima.sort_by(|a, b| b.1.total_cmp(&a.1));
    // the K largest at least 2Δ apart
    let mut picked: Vec<(f64, f64)> = Vec::new();
    for m in maxima {
        if picked.len() == asked.len() {
            break;
        }
        if picked.iter().all(|p| (p.0 - m.0).abs() >= 2.0 * bin) {
            picked.push(m);
        }
    }
    // each refined over ±2 Hz in 0.01 Hz steps
    let refined: Vec<(f64, f64)> = picked
        .iter()
        .map(|&(f0, _)| {
            let mut best = (f0, f64::MIN);
            for k in -200..=200 {
                let f = f0 + f64::from(k) / 100.0;
                let p = power_at(&x, WORD_HZ, f);
                if p > best.1 {
                    best = (f, p);
                }
            }
            best
        })
        .collect();
    let strongest = refined.iter().map(|r| r.1).fold(f64::MIN, f64::max);
    // matched nearest first
    let mut free: Vec<(f64, f64)> = refined;
    let mut pairs: Vec<(f64, usize)> = Vec::new();
    for (i, &a) in asked.iter().enumerate() {
        for (j, h) in free.iter().enumerate() {
            pairs.push(((h.0 - a).abs(), i * 64 + j));
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut used_a = vec![false; asked.len()];
    let mut used_h = vec![false; free.len()];
    let mut matched = Vec::new();
    for (_, ij) in pairs {
        let (i, j) = (ij / 64, ij % 64);
        if used_a[i] || used_h[j] {
            continue;
        }
        used_a[i] = true;
        used_h[j] = true;
        matched.push(Matched {
            asked: asked[i],
            heard: free[j].0,
            rel_db: db(free[j].1 / strongest),
        });
    }
    free.clear();
    matched.sort_by(|a, b| a.asked.total_cmp(&b.asked));
    ToneComponents { bin, matched }
}

/// A tone's duration: from `s` at [`WORD_HZ`] starting at the tone's record, the rms of 1 ms windows; the onset is the
/// first 1 ms reaching half the median rms of the analysis window `[a, b)` (1 ms indices), the end the last.
#[must_use]
pub fn tone_span_ms(s: &[f64], a: usize, b: usize) -> Option<(usize, usize)> {
    let per = (WORD_HZ / 1_000.0) as usize;
    let rms: Vec<f64> = s
        .chunks(per)
        .map(|c| (c.iter().map(|v| v * v).sum::<f64>() / c.len() as f64).sqrt())
        .collect();
    let mut window: Vec<f64> = rms.get(a..b.min(rms.len()))?.to_vec();
    if window.is_empty() {
        return None;
    }
    window.sort_by(f64::total_cmp);
    let half = window[window.len() / 2] / 2.0;
    let on = rms.iter().position(|&r| r >= half)?;
    let off = rms.iter().rposition(|&r| r >= half)?;
    Some((on, off + 1))
}

/// A note of the schedule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    /// Seconds after the play.
    pub t: f64,
    /// The key, 0..127.
    pub key: u8,
    /// Its channel.
    pub ch: u8,
}

/// A note's fundamental, Hz.
#[must_use]
fn key_hz(key: u8) -> f64 {
    // 440 · 2^((key − 69)/12), by repeated semitone ratios (no powf)
    let semitone = 1.059_463_094_359_295_3_f64;
    let mut f = 440.0f64;
    let d = i32::from(key) - 69;
    for _ in 0..d.unsigned_abs() {
        if d > 0 {
            f *= semitone;
        } else {
            f /= semitone;
        }
    }
    f
}

/// The HLE's schedule of the song the descriptor at DSP word `desc` names in `bank`, opened with `open`'s rate, voices
/// and mix level (the `E9/00` words): the synthesiser's note starts in time order, each at its slice's time, and the
/// song's end (its `E9/14`), in seconds after the play (the first slice). `None` when the synthesiser refuses the
/// song.
pub fn schedule<B: McuPeek + ?Sized>(bank: &B, desc: u32, open: (u16, u16, u16)) -> Option<(Vec<Note>, f64)> {
    let hz = STEP_HZ as u64;
    let (rate, voices, mix) = open;
    let mut m = Midi::open(rate, voices.min(255) as u8, mix, hz);
    if !m.load(Some(bank), desc) || !m.play(Some(bank), 0) {
        return None;
    }
    let mut notes = Vec::new();
    let mut end = None;
    while end.is_none() {
        // the next slice's time (the play's at 0)
        let k = m.k;
        let now = k * hz / 100;
        if now > 120 * hz {
            return None;
        }
        let mut on_end = |e: Event| {
            if let Event::Ended(t, _) = e {
                end = Some(t);
            }
        };
        m.service(
            Some(bank),
            None::<&mut NoPort>,
            0,
            now,
            &mut on_end,
            &mut ngfxe_dsp_hle_mdi::audio::AudioServer::default(),
            false,
        );
        if m.k != k {
            notes.extend(m.synth.notes_of_last_slice().map(|(ch, key)| Note {
                t: now as f64 / STEP_HZ,
                key,
                ch,
            }));
        }
    }
    notes.sort_by(|a, b| a.t.total_cmp(&b.t));
    Some((notes, end? as f64 / STEP_HZ))
}

// ---------------------------------------------------------------------------------------------------------------
// The MIDI file's event times, and the onsets per instrument after a fitted tempo

/// A song file's note-ons (seconds after the file's start) and its program changes after the first note.
#[derive(Clone, Debug, Default)]
pub struct FileNotes {
    /// The note-ons of velocity > 0, in time order.
    pub notes: Vec<Note>,
    /// Program changes after the file's first note-on: (channel, count).
    pub program_changes: Vec<(u8, u32)>,
}

/// A variable-length quantity at `b[*p..]`.
fn vlq(b: &[u8], p: &mut usize) -> Option<u32> {
    let mut v = 0u32;
    for _ in 0..4 {
        let x = *b.get(*p)?;
        *p += 1;
        v = (v << 7) | u32::from(x & 0x7F);
        if x & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

/// A Standard MIDI File's note-ons by its tempo map: format 0 or 1, the header found in
/// the file's first bytes, the tracks merged by time, running status, system-exclusive and meta events skipped by their
/// lengths, the tempo meta events applied (500,000 µs a quarter until the first). `None` for a file this reader does
/// not take (no header, format 2, an SMPTE division, a track that runs past the file).
#[must_use]
pub fn smf_notes(file: &[u8]) -> Option<FileNotes> {
    let h = file.windows(4).take(0xBB6).position(|w| w == b"MThd")?;
    let at = |i: usize| file.get(h + i).copied();
    let format = u16::from_be_bytes([at(8)?, at(9)?]);
    let ntracks = u16::from_be_bytes([at(10)?, at(11)?]);
    let division = u16::from_be_bytes([at(12)?, at(13)?]);
    if format >= 2 || division & 0x8000 != 0 || division == 0 {
        return None;
    }
    // every track's events as (tick, order, bytes): a tempo (0xFF 0x51) as [0xFF, t2, t1, t0]
    let mut events: Vec<(u64, u32, [u8; 4])> = Vec::new();
    let mut p = h + 8 + usize::try_from(u32::from_be_bytes([at(4)?, at(5)?, at(6)?, at(7)?])).ok()?;
    let mut order = 0u32;
    for _ in 0..ntracks {
        // the next track chunk
        while file.get(p..p + 4)? != b"MTrk" {
            let len = u32::from_be_bytes(file.get(p + 4..p + 8)?.try_into().ok()?);
            p += 8 + usize::try_from(len).ok()?;
        }
        let len = usize::try_from(u32::from_be_bytes(file.get(p + 4..p + 8)?.try_into().ok()?)).ok()?;
        let (mut q, end) = (p + 8, p + 8 + len);
        if end > file.len() {
            return None;
        }
        let t = &file[..end];
        let (mut tick, mut status) = (0u64, 0u8);
        while q < end {
            tick += u64::from(vlq(t, &mut q)?);
            let mut s = *t.get(q)?;
            if s & 0x80 != 0 {
                q += 1;
            } else {
                s = status;
            }
            match s {
                0xFF => {
                    let kind = *t.get(q)?;
                    q += 1;
                    let n = usize::try_from(vlq(t, &mut q)?).ok()?;
                    if kind == 0x51 && n == 3 {
                        events.push((tick, order, [0xFF, *t.get(q)?, *t.get(q + 1)?, *t.get(q + 2)?]));
                        order += 1;
                    }
                    if kind == 0x2F {
                        break;
                    }
                    q += n;
                }
                0xF0 | 0xF7 => {
                    let n = usize::try_from(vlq(t, &mut q)?).ok()?;
                    q += n;
                }
                0x80..=0xEF => {
                    status = s;
                    let n = if matches!(s & 0xF0, 0xC0 | 0xD0) { 1 } else { 2 };
                    let d = t.get(q..q + n)?;
                    events.push((tick, order, [s, d[0], d.get(1).copied().unwrap_or(0), 0]));
                    order += 1;
                    q += n;
                }
                _ => return None,
            }
        }
        p = end;
    }
    events.sort_by_key(|e| (e.0, e.1));
    // ticks to seconds by the tempo map, exact in µs × ticks
    let mut out = FileNotes::default();
    let (mut last_tick, mut us, mut tempo) = (0u64, 0u128, 500_000u128);
    let mut changes: Vec<(u8, u32)> = Vec::new();
    for (tick, _, e) in events {
        us += u128::from(tick - last_tick) * tempo;
        last_tick = tick;
        let secs = us as f64 / f64::from(division) / 1_000_000.0;
        match e[0] {
            0xFF => tempo = u128::from(e[1]) << 16 | u128::from(e[2]) << 8 | u128::from(e[3]),
            s if s & 0xF0 == 0x90 && e[2] > 0 => out.notes.push(Note {
                t: secs,
                key: e[1],
                ch: s & 0x0F,
            }),
            s if s & 0xF0 == 0xC0 && !out.notes.is_empty() => {
                let ch = s & 0x0F;
                match changes.iter_mut().find(|c| c.0 == ch) {
                    Some(c) => c.1 += 1,
                    None => changes.push((ch, 1)),
                }
            }
            _ => {}
        }
    }
    out.program_changes = changes;
    Some(out)
}

/// The song file the descriptor at DSP word `desc` names, as the DSP's synthesiser finds it: its DSP word at the
/// descriptor's word `0x25`, its length in bytes at words `0x26`–`0x27` (high first) \[C: the synthesiser's
/// `song_start`\], its bytes in order from that word (the bank's words big-endian).
pub fn song_file<B: McuPeek + ?Sized>(bank: &B, desc: u32) -> Option<Vec<u8>> {
    let word = |w: u32| -> Option<u16> {
        let a = ngfxe_dsp_hle_mdi::bank::shm_mcu(w & 0xFFFF);
        let mut b = [0u8; 2];
        (a != 0 && bank.peek(a, &mut b)).then(|| u16::from_be_bytes(b))
    };
    let file = u32::from(word(desc + 0x25)?);
    let len = u32::from(word(desc + 0x26)?) << 16 | u32::from(word(desc + 0x27)?);
    let a = ngfxe_dsp_hle_mdi::bank::shm_mcu(file);
    if a == 0 || len == 0 || len > 0x1_0000 {
        return None;
    }
    let mut out = vec![0u8; usize::try_from(len).ok()?];
    bank.peek(a, &mut out).then_some(out)
}

/// A note's onset by the per-instrument fit.
#[derive(Clone, Copy, Debug)]
pub struct FitOnset {
    /// The note (its time the file's `E_k`).
    pub note: Note,
    /// Its onset in the final pass, s after the play's take, when found.
    pub onset: Option<f64>,
    /// Its residual from the fitted model, s (timed notes only).
    pub residual: Option<f64>,
    /// Left out, and why.
    pub excluded: Option<&'static str>,
}

/// The per-instrument fit of a song.
#[derive(Clone, Debug)]
pub struct InstrumentFit {
    /// Every note, timed or left out.
    pub onsets: Vec<FitOnset>,
    /// The tempo factor `a`.
    pub tempo: f64,
    /// Each channel's latency, s, and its timed notes.
    pub latency: Vec<(u8, f64, usize)>,
}

impl InstrumentFit {
    /// The timed notes' residuals, s.
    #[must_use]
    pub fn residuals(&self) -> Vec<f64> {
        self.onsets.iter().filter_map(|o| o.residual).collect()
    }
    /// The criterion: every timed note within `tol` s, and at least `min` timed.
    #[must_use]
    pub fn met(&self, tol: f64, min: usize) -> bool {
        let r = self.residuals();
        r.len() >= min && r.iter().all(|x| x.abs() <= tol)
    }
    /// The count left out for `why`.
    #[must_use]
    pub fn left_out(&self, why: &str) -> usize {
        self.onsets.iter().filter(|o| o.excluded == Some(why)).count()
    }
}

/// Why a note is left out.
pub const PERCUSSION: &str = "percussion";
/// See [`PERCUSSION`].
pub const SAME_KEY: &str = "an earlier note of the same key within 50 ms";
/// See [`PERCUSSION`].
pub const UNHEARD: &str = "unheard";
/// See [`PERCUSSION`].
pub const MASKED: &str = "masked";
/// See [`PERCUSSION`].
pub const FEW: &str = "a channel of fewer than 3 notes";
/// See [`PERCUSSION`].
pub const PAST_END: &str = "past the end";
/// Post hoc only ([`fit_instruments_with`]): a note of the same key, any channel, began shortly before.
pub const SOUNDING: &str = "its key sounding";

/// The onsets of the file's `notes` (`t` their `E_k`) in `x` ([`FRAME_HZ`], sample `k` at `t0 + k / FRAME_HZ` s after
/// the play's take), the sound searched to `end` s after the take: the pre-registered passes, fit and exclusions.
#[must_use]
pub fn fit_instruments(x: &[f64], t0: f64, notes: &[Note], end: f64) -> InstrumentFit {
    fit_instruments_with(x, FRAME_HZ, t0, notes, end, None)
}

/// Post hoc only, never the verdict: [`fit_instruments`] over a series at `rate` (the 40 kHz words, without the
/// decimation's aliasing). With `sounding` set, a note is also left out when a note of the same key on any channel
/// began less than `sounding` s before it ([`SOUNDING`]).
#[must_use]
pub fn fit_instruments_with(
    x: &[f64],
    rate: f64,
    t0: f64,
    notes: &[Note],
    end: f64,
    sounding: Option<f64>,
) -> InstrumentFit {
    let win = (rate * 0.020).round() as usize; // 20 ms
    let window: Vec<f64> = hann(&vec![1.0; win]);
    let power = |t: f64, f: f64| -> f64 {
        let k = ((t - t0) * rate).round() as i64 - (win as i64) / 2;
        if k < 0 || (k as usize) + win > x.len() {
            return 0.0;
        }
        let seg: Vec<f64> = x[k as usize..k as usize + win]
            .iter()
            .zip(&window)
            .map(|(a, b)| a * b)
            .collect();
        power_at(&seg, rate, f)
    };
    // (onset, the span's maximum, the power at the span's first point)
    let search = |lo: f64, hi: f64, f: f64| -> (Option<f64>, f64, f64) {
        let n = ((hi - lo) * 1_000.0).round() as i64;
        let ps: Vec<(f64, f64)> = (0..=n)
            .map(|i| {
                let t = lo + i as f64 / 1_000.0;
                (t, power(t, f))
            })
            .collect();
        let max = ps.iter().map(|p| p.1).fold(0.0f64, f64::max);
        if max <= 0.0 {
            return (None, 0.0, 0.0);
        }
        (ps.iter().find(|p| p.1 >= max / 2.0).map(|p| p.0), max, ps[0].1)
    };
    let mut out: Vec<FitOnset> = notes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let excluded = if n.ch == 9 {
                Some(PERCUSSION)
            } else if notes[..i]
                .iter()
                .any(|m| m.key == n.key && n.t - m.t < 0.050 && n.t >= m.t)
            {
                Some(SAME_KEY)
            } else if sounding.is_some_and(|w| notes[..i].iter().any(|m| m.key == n.key && m.ch != 9 && n.t - m.t < w))
            {
                Some(SOUNDING)
            } else {
                None
            };
            FitOnset {
                note: *n,
                onset: None,
                residual: None,
                excluded,
            }
        })
        .collect();
    // pass 1, and the unheard
    let mut peaks = vec![0.0f64; out.len()];
    let mut first = vec![None; out.len()];
    for (i, o) in out.iter_mut().enumerate() {
        if o.excluded.is_some() {
            continue;
        }
        if o.note.t + 0.500 > end {
            o.excluded = Some(PAST_END);
            continue;
        }
        let (on, max, start) = search(o.note.t - 0.050, o.note.t + 0.500, key_hz(o.note.key));
        peaks[i] = max;
        // a masked note gives no onset in the pass
        first[i] = on.filter(|_| start < max / 2.0);
    }
    let loudest = peaks.iter().copied().fold(0.0f64, f64::max);
    for (i, o) in out.iter_mut().enumerate() {
        if o.excluded.is_none() && (peaks[i] <= 0.0 || peaks[i] < loudest / 100.0) {
            o.excluded = Some(UNHEARD);
        }
    }
    // the start: a = 1, each channel's latency the median of its pass-1 lags
    let mut chans: Vec<u8> = out.iter().filter(|o| o.excluded.is_none()).map(|o| o.note.ch).collect();
    chans.sort_unstable();
    chans.dedup();
    let mut tempo = 1.0f64;
    let lags_of = |c: Option<u8>| -> Option<f64> {
        let mut v: Vec<f64> = out
            .iter()
            .zip(&first)
            .filter(|(o, _)| o.excluded.is_none() && c.is_none_or(|c| o.note.ch == c))
            .filter_map(|(o, f)| f.map(|f| f - o.note.t))
            .collect();
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).copied()
    };
    // a channel with no unmasked pass-1 onset starts at the song's median lag
    let song_lag = lags_of(None).unwrap_or(0.0);
    let mut lat: Vec<(u8, f64)> = chans
        .iter()
        .map(|&c| (c, lags_of(Some(c)).unwrap_or(song_lag)))
        .collect();
    let lat_of = |lat: &[(u8, f64)], c: u8| lat.iter().find(|l| l.0 == c).map_or(0.0, |l| l.1);
    // passes 2 and 3, each followed by the least squares
    for pass in 0..2 {
        for o in out.iter_mut() {
            if matches!(o.excluded, Some(PERCUSSION | SAME_KEY | SOUNDING | UNHEARD | PAST_END)) {
                continue;
            }
            o.excluded = None;
            let c = tempo * o.note.t + lat_of(&lat, o.note.ch);
            if c + 0.150 > end {
                o.excluded = Some(PAST_END);
                continue;
            }
            let (on, max, start) = search(c - 0.050, c + 0.150, key_hz(o.note.key));
            // masked in any pass: no onset in it; excluded in the final pass
            let masked = on.is_none() || start >= max / 2.0;
            o.onset = on.filter(|_| !masked);
            if pass == 1 && masked {
                o.excluded = Some(MASKED);
            }
        }
        // a channel with fewer than 3 notes left
        for &c in &chans {
            let n = out
                .iter()
                .filter(|o| o.excluded.is_none() && o.note.ch == c && o.onset.is_some())
                .count();
            if n < 3 {
                for o in out.iter_mut().filter(|o| o.excluded.is_none() && o.note.ch == c) {
                    o.excluded = Some(FEW);
                }
            }
        }
        // the least squares: a over the channels' centred sums, each L_c from its means
        let timed: Vec<(u8, f64, f64)> = out
            .iter()
            .filter(|o| o.excluded.is_none())
            .filter_map(|o| o.onset.map(|on| (o.note.ch, o.note.t, on)))
            .collect();
        let means: Vec<(u8, f64, f64)> = chans
            .iter()
            .filter_map(|&c| {
                let v: Vec<&(u8, f64, f64)> = timed.iter().filter(|x| x.0 == c).collect();
                (!v.is_empty()).then(|| {
                    let n = v.len() as f64;
                    (
                        c,
                        v.iter().map(|x| x.1).sum::<f64>() / n,
                        v.iter().map(|x| x.2).sum::<f64>() / n,
                    )
                })
            })
            .collect();
        let (mut sxy, mut sxx) = (0.0f64, 0.0f64);
        for &(c, e, o) in &timed {
            let m = means.iter().find(|m| m.0 == c).copied().unwrap_or((c, 0.0, 0.0));
            sxy += (e - m.1) * (o - m.2);
            sxx += (e - m.1) * (e - m.1);
        }
        if sxx > 0.0 {
            tempo = sxy / sxx;
        }
        lat = means.iter().map(|m| (m.0, m.2 - tempo * m.1)).collect();
    }
    for o in &mut out {
        if o.excluded.is_none() {
            o.residual = o.onset.map(|on| on - (tempo * o.note.t + lat_of(&lat, o.note.ch)));
        }
    }
    let latency = lat
        .iter()
        .map(|&(c, l)| {
            (
                c,
                l,
                out.iter().filter(|o| o.note.ch == c && o.residual.is_some()).count(),
            )
        })
        .collect();
    InstrumentFit {
        onsets: out,
        tempo,
        latency,
    }
}

/// The 8 kHz series: `x[f] = s[5f + 2]` from the frames' five words each.
#[must_use]
pub fn series_8k(frames: &[[i16; 5]]) -> Vec<f64> {
    let w: Vec<i16> = frames.iter().flat_map(|f| f.iter().copied()).collect();
    let s = dither_free(&w);
    (0..frames.len()).filter_map(|f| s.get(5 * f + 2).copied()).collect()
}

/// A note's onset measured.
#[derive(Clone, Copy, Debug)]
pub struct Onset {
    /// The note.
    pub note: Note,
    /// Its first pass's onset, s after the play, when found.
    pub first: Option<f64>,
    /// The second pass's.
    pub second: Option<f64>,
    /// Its span's maximum power (the first pass's).
    pub peak: f64,
    /// Left out: an earlier note of the same key still sounding within 50 ms, or unheard.
    pub excluded: Option<&'static str>,
}

/// The onsets of `notes` in `x` ([`FRAME_HZ`], sample `k` at `t0 + k / FRAME_HZ` s after the play), and the latency
/// `L`.
#[must_use]
pub fn onsets(x: &[f64], t0: f64, notes: &[Note]) -> (Vec<Onset>, Option<f64>) {
    const WIN: usize = 160; // 20 ms
    let window: Vec<f64> = hann(&vec![1.0; WIN]);
    let at = |t: f64| -> Option<usize> {
        let k = ((t - t0) * FRAME_HZ).round() as i64 - (WIN as i64) / 2;
        (k >= 0 && (k as usize) + WIN <= x.len()).then_some(k as usize)
    };
    let power = |t: f64, f: f64| -> f64 {
        at(t).map_or(0.0, |k| {
            let seg: Vec<f64> = x[k..k + WIN].iter().zip(&window).map(|(a, b)| a * b).collect();
            power_at(&seg, FRAME_HZ, f)
        })
    };
    let onset_in = |lo: f64, hi: f64, f: f64| -> (Option<f64>, f64) {
        let n = ((hi - lo) * 1_000.0).round() as i64;
        let ps: Vec<(f64, f64)> = (0..=n)
            .map(|i| {
                let t = lo + i as f64 / 1_000.0;
                (t, power(t, f))
            })
            .collect();
        let max = ps.iter().map(|p| p.1).fold(0.0f64, f64::max);
        if max <= 0.0 {
            return (None, 0.0);
        }
        (ps.iter().find(|p| p.1 >= max / 2.0).map(|p| p.0), max)
    };
    let mut out: Vec<Onset> = notes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let (first, peak) = onset_in(n.t - 0.050, n.t + 0.500, key_hz(n.key));
            // an earlier note of the same key beginning within 50 ms before
            let overlap = notes[..i]
                .iter()
                .any(|m| m.key == n.key && n.t - m.t < 0.050 && n.t >= m.t);
            Onset {
                note: *n,
                first,
                second: None,
                peak,
                excluded: overlap.then_some("an earlier note of the same key within 50 ms"),
            }
        })
        .collect();
    let loudest = out.iter().map(|o| o.peak).fold(0.0f64, f64::max);
    for o in &mut out {
        if o.excluded.is_none() && o.peak < loudest / 100.0 {
            o.excluded = Some("unheard (below 1 % of the loudest note)");
        }
    }
    let mut lags: Vec<f64> = out
        .iter()
        .filter(|o| o.excluded.is_none())
        .filter_map(|o| o.first.map(|f| f - o.note.t))
        .collect();
    lags.sort_by(f64::total_cmp);
    let latency = (!lags.is_empty()).then(|| lags[lags.len() / 2]);
    if let Some(l) = latency {
        for o in out.iter_mut().filter(|o| o.excluded.is_none()) {
            o.second = onset_in(o.note.t + l - 0.050, o.note.t + l + 0.150, key_hz(o.note.key)).0;
        }
    }
    (out, latency)
}

/// A note's harmonics relative to its fundamental: the Goertzel power at `2f` and `3f` against `f`, dB, over 20 ms from
/// 30 ms after the onset `on` (s after the play).
#[must_use]
pub fn harmonics(x: &[f64], t0: f64, on: f64, key: u8) -> Option<(f64, f64)> {
    let k = ((on + 0.030 - t0) * FRAME_HZ).round() as i64;
    if k < 0 || (k as usize) + 160 > x.len() {
        return None;
    }
    let seg = hann(&x[k as usize..k as usize + 160]);
    let f = key_hz(key);
    let p1 = power_at(&seg, FRAME_HZ, f);
    if p1 <= 0.0 || 3.0 * f >= FRAME_HZ / 2.0 {
        return None;
    }
    Some((
        db(power_at(&seg, FRAME_HZ, 2.0 * f) / p1),
        db(power_at(&seg, FRAME_HZ, 3.0 * f) / p1),
    ))
}

/// `sin x`, from [`cos`].
#[must_use]
pub fn sin(x: f64) -> f64 {
    cos(x - std::f64::consts::FRAC_PI_2)
}

/// The power of `hz` in 8 kHz `x`, by Goertzel.
#[allow(
    clippy::disallowed_methods,
    reason = "a Goertzel filter: a test's analysis in floating point, never the machine's"
)]
#[must_use]
pub fn goertzel(x: &[i16], hz: f64) -> f64 {
    let w = 2.0 * std::f64::consts::PI * hz / 8_000.0;
    let c = 2.0 * w.cos();
    let (mut s1, mut s2) = (0f64, 0f64);
    for &v in x {
        let s0 = f64::from(v) + c * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    s1 * s1 + s2 * s2 - c * s1 * s2
}

#[cfg(test)]
mod tests {
    //! Known answers fixed with the analysis.

    use super::*;

    /// A synthetic tone of the DSP's shape (770 + 1,336 Hz, 90 ms, 40,000 words a second under the DSP's 20 kHz
    /// dither of ±200 word by word) is measured within 0.05 Hz, its weaker component 6 dB under.
    #[test]
    fn a_two_component_tone_under_the_dither_is_measured_within_a_twentieth_of_a_hertz() {
        let n = (0.090 * WORD_HZ) as usize;
        let words: Vec<i16> = (0..n)
            .map(|k| {
                let t = k as f64 / WORD_HZ;
                let v = 3_000.0 * sin(2.0 * std::f64::consts::PI * 770.0 * t)
                    + 6_000.0 * sin(2.0 * std::f64::consts::PI * 1_336.0 * t)
                    + if k % 2 == 0 { 200.0 } else { -200.0 };
                v.round() as i16
            })
            .collect();
        let c = tone_components(&dither_free(&words), &[1_336.0, 770.0]);
        assert!(
            c.within_a_bin() && c.matched.iter().all(|m| (m.heard - m.asked).abs() < 0.05),
            "the synthetic tone: {:?}",
            c.matched
        );
        assert!(
            c.matched.len() != 2 || (c.matched[0].rel_db + 6.0).abs() <= 0.5,
            "the synthetic tone's levels: {:?}",
            c.matched
        );
    }

    /// A synthetic tune of eight instant attacks (sines at their keys' fundamentals, held 300 ms, 25 ms after the
    /// schedule) has each onset within 1 ms of its time after the median latency (the method's 1 ms grid), and a
    /// latency of 25 ms plus the window's ~2 ms.
    #[test]
    fn a_tune_of_instant_attacks_has_each_onset_within_a_millisecond_after_its_latency() {
        let keys = [60u8, 64, 67, 72, 62, 65, 69, 74];
        let notes: Vec<Note> = keys
            .iter()
            .enumerate()
            .map(|(i, &key)| Note {
                t: 0.2 + 0.35 * i as f64,
                key,
                ch: 0,
            })
            .collect();
        let len = (3.5 * FRAME_HZ) as usize;
        let x: Vec<f64> = (0..len)
            .map(|k| {
                let t = k as f64 / FRAME_HZ;
                notes
                    .iter()
                    .filter(|nt| t >= nt.t + 0.025 && t < nt.t + 0.325)
                    .map(|nt| 4_000.0 * sin(2.0 * std::f64::consts::PI * key_hz(nt.key) * (t - nt.t)))
                    .sum()
            })
            .collect();
        let (ons, lat) = onsets(&x, 0.0, &notes);
        let l = lat.expect("the synthetic tune's latency");
        for o in &ons {
            assert!(
                o.excluded.is_none() && o.second.is_some_and(|s| (s - o.note.t - l).abs() <= 0.0011),
                "the synthetic tune's note at {:.3} s: {o:?}, latency {l}",
                o.note.t
            );
        }
        // an instant attack reaches half power when a 20 ms Hann window's centre is ~2.2 ms past it
        assert!(
            (0.025..=0.030).contains(&l),
            "the synthetic tune's latency {l} s (25 ms plus the window's ~2 ms)"
        );
    }

    #[test]
    fn db_and_key_hz_at_known_points() {
        assert!(
            (db(100.0) - 20.0).abs() <= 1e-9 && (db(0.5) + 3.010_299_956_639_812).abs() <= 1e-9,
            "db: {} {}",
            db(100.0),
            db(0.5)
        );
        assert!(
            (key_hz(69) - 440.0).abs() <= 1e-9
                && (key_hz(81) - 880.0).abs() <= 1e-6
                && (key_hz(60) - 261.625_565).abs() <= 1e-5,
            "key_hz: {} {} {}",
            key_hz(69),
            key_hz(81),
            key_hz(60)
        );
    }

    /// The per-instrument fit on a synthetic two-channel tune played 1 % slow (one channel an instant attack 12 ms
    /// late, the other a 40 ms linear attack 20 ms late): each timed note within 1.5 ms, the tempo within 0.1 %, a
    /// masked re-struck note and a percussion note left out.
    #[test]
    fn the_per_instrument_fit_finds_the_tempo_and_each_instruments_latency() {
        let mut notes = Vec::new();
        for i in 0..10 {
            notes.push(Note {
                t: 0.1 + 0.3 * f64::from(i),
                key: [72u8, 74, 76, 77, 79][i as usize % 5],
                ch: 0,
            });
            notes.push(Note {
                t: 0.25 + 0.3 * f64::from(i),
                key: [48u8, 50, 52, 53, 55][i as usize % 5],
                ch: 1,
            });
        }
        // a re-struck note of channel 0's key 72 while the first still sounds (80 ms long, soft), and a drum
        notes.push(Note {
            t: 0.27,
            key: 72,
            ch: 0,
        });
        notes.push(Note { t: 0.5, key: 60, ch: 9 });
        notes.sort_by(|a, b| a.t.total_cmp(&b.t));
        let a = 1.01f64;
        let len = (3.6 * FRAME_HZ) as usize;
        let x: Vec<f64> = (0..len)
            .map(|k| {
                let t = k as f64 / FRAME_HZ;
                notes
                    .iter()
                    .filter(|n| n.ch != 9)
                    .map(|n| {
                        let (lat, attack) = if n.ch == 0 { (0.012, 0.0) } else { (0.020, 0.040) };
                        let dur = if (n.t - 0.27).abs() < 1e-9 { 0.08 } else { 0.2 };
                        let s = a * n.t + lat;
                        if t < s || t >= s + dur {
                            return 0.0;
                        }
                        let env = if attack > 0.0 { ((t - s) / attack).min(1.0) } else { 1.0 };
                        // the re-struck note soft (a fifth of the first's amplitude): no rise to see under the first
                        let amp = if (n.t - 0.27).abs() < 1e-9 { 800.0 } else { 4_000.0 };
                        amp * env * sin(2.0 * std::f64::consts::PI * key_hz(n.key) * (t - s))
                    })
                    .sum()
            })
            .collect();
        let f = fit_instruments(&x, 0.0, &notes, 3.6);
        assert!((f.tempo - a).abs() <= 0.001, "the fit's tempo {} for {a}", f.tempo);
        let r = f.residuals();
        assert!(
            r.len() >= 16 && r.iter().all(|x| x.abs() <= 0.0015),
            "the fit's residuals {r:?}; tempo {}, latencies {:?}; {:?}",
            f.tempo,
            f.latency,
            f.onsets
                .iter()
                .map(|o| (o.note.t, o.note.ch, o.onset, o.excluded))
                .collect::<Vec<_>>()
        );
        assert!(
            f.left_out(PERCUSSION) == 1 && f.left_out(MASKED) + f.left_out(SAME_KEY) >= 1,
            "the fit's exclusions {:?}",
            f.onsets.iter().map(|o| o.excluded).collect::<Vec<_>>()
        );
    }

    /// The MIDI file's reader on a two-track file with a tempo change and running status: at 480 ticks a quarter, the
    /// first quarter at 500,000 µs, the second at 250,000, then the last two notes at once.
    #[test]
    fn the_midi_reader_follows_two_tracks_a_tempo_change_and_running_status() {
        let mut smf = b"MThd\0\0\0\x06\0\x01\0\x02\x01\xE0".to_vec();
        let t1: &[u8] = &[
            0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, 0x83, 0x60, 0xFF, 0x51, 0x03, 0x03, 0xD0, 0x90, 0x00, 0xFF, 0x2F,
            0x00,
        ];
        let t2: &[u8] = &[
            0x00, 0x90, 60, 100, 0x83, 0x60, 62, 100, 0x83, 0x60, 64, 0, 0x00, 0xC0, 5, 0x00, 0x90, 65, 90, 0x00, 0xFF,
            0x2F, 0x00,
        ];
        for t in [t1, t2] {
            smf.extend_from_slice(b"MTrk");
            smf.extend_from_slice(&(t.len() as u32).to_be_bytes());
            smf.extend_from_slice(t);
        }
        let n = smf_notes(&smf).expect("the reader takes its own file");
        let got: Vec<(u8, u64)> = n.notes.iter().map(|x| (x.key, (x.t * 1e6).round() as u64)).collect();
        assert_eq!(got, vec![(60, 0), (62, 500_000), (65, 750_000)], "the reader's notes");
        assert_eq!(n.program_changes, vec![(0, 1)], "the reader's program changes");
    }
}
