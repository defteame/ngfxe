// SPDX-License-Identifier: MPL-2.0

//! The microphone: what the phone hears.
//!
//! The microphone hears a sound the host supplies (`--mic FILE.wav`, decoded by the host) or silence. Like the
//! network's cell it is the world outside the phone: a host-input store the DSP's speech server reads. The sound is
//! heard from its start each time the DSP starts listening, so a scenario's "user" speaks when the phone asks. It is
//! not in a snapshot.
//!
//! A live microphone is the host's (a desk microphone, a browser's `getUserMedia`): a stream at [`MIC_RATE`] in guest
//! time, sample `t` being what it heard at the machine's sample time `t` (machine tick × 8,000 / machine clock). The
//! host's sound arrives between steps ([`Mic::live_push`]), queued a target latency ahead of the machine, and a read
//! looks the stream up by time ([`Mic::read_heard`]). A dry queue is silent until the next push, which starts a target
//! ahead again; past twice the target, the oldest queued samples are dropped back to the target. These are the speaker
//! path's rules, mirrored (`ngfxe-app-driver`'s `native::resample`). The session steers its resampling toward the
//! target so neither happens while host and guest time run together. A restore starts the stream afresh
//! ([`Mic::live_reset`]); it is not in a snapshot either.

use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::cell::Cell;
use core::hash::{Hash, Hasher};

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_core::surface::MicStats;

/// The rate the DSP samples speech at.
pub const MIC_RATE: u32 = 8000;

/// How much a live microphone keeps of what it heard before the machine's time: one second.
pub const LIVE_HISTORY: u64 = MIC_RATE as u64;

/// The loudest sample of a headset microphone's own noise ([`headset_mic`]), 78 dB below full scale: four times the least
/// that keeps a full-rate speech coder from making a level of the exact zeros after a sound, as a reference coder does
/// too \[C:run\].
pub const HEADSET_NOISE: i16 = 4;

/// What a headset's microphone hands on for the sound `heard`, sample `n` of its listening: the sound and a faint noise
/// of its own, within [`HEADSET_NOISE`], as a real one's electronics have. The sound alone can be exact zeros (a pause in
/// a file, a muted or refused microphone, a browser's noise suppression), which a phone never hears from a headset. The
/// noise is a fixed sequence, so every run hears the same.
#[must_use]
pub const fn headset_mic(heard: i16, n: u64) -> i16 {
    // splitmix64's first two rounds, its upper half scaled to the span
    let x = n.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let span = 2 * HEADSET_NOISE as u64 + 1;
    let noise = (((x >> 32) * span) >> 32) as i16 - HEADSET_NOISE;
    heard.saturating_add(noise)
}

/// The sound the microphone hears, at [`MIC_RATE`]; empty is silence. With a live source the live stream is heard
/// instead of the sound.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Mic {
    pcm: Vec<i16>,
    /// The built-in sample's loop length in samples, its quiet included; 0 plays the sound once (a file's).
    repeat: usize,
    live: Option<Live>,
    /// The host's level meter ([`Mic::take_level`]).
    level: Level,
}

/// The loudest sample read since the host last looked: a host's meter, not the microphone's state. Nothing heard
/// depends on it, and it neither compares nor hashes (two microphones of the same sound are equal).
#[derive(Clone, Debug, Default)]
struct Level(Cell<u16>);

impl Level {
    /// `out`'s loudest sample, if louder than what was read before.
    fn heard(&self, out: &[i16]) {
        let loudest = out.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        if loudest > self.0.get() {
            self.0.set(loudest);
        }
    }
}

impl PartialEq for Level {
    fn eq(&self, _: &Level) -> bool {
        true
    }
}

impl Eq for Level {}

impl Hash for Level {
    fn hash<H: Hasher>(&self, _: &mut H) {}
}

/// A live microphone's stream.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
struct Live {
    /// The machine clock, ticks a second: what converts a tick to a sample time.
    machine_hz: u64,
    /// The sample time of `buf[0]`.
    base: u64,
    /// What was heard from `base` on.
    buf: VecDeque<i16>,
    /// Something has been pushed since the stream (re)started: a dry queue is then an underrun, not the start.
    started: bool,
    /// The counters.
    stats: MicStats,
}

/// What one [`Mic::live_push`] did.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct LivePush {
    /// Samples queued ahead of the machine before the push.
    pub ahead_before: u64,
    /// After it.
    pub ahead: u64,
    /// Samples of silence it put first (the queue was dry).
    pub silence: u64,
    /// Samples it dropped (the queue ran past twice the target).
    pub trimmed: u64,
}

/// The sample time of machine tick `tick` at `machine_hz`.
#[must_use]
pub fn sample_time(tick: u64, machine_hz: u64) -> u64 {
    u64::try_from(u128::from(tick) * u128::from(MIC_RATE) / u128::from(machine_hz.max(1))).unwrap_or(u64::MAX)
}

impl Mic {
    /// Hears `pcm` at `rate` Hz, resampled to [`MIC_RATE`] by linear interpolation in 32.32 fixed point (the same
    /// samples on every host), in place of the previous sound. An empty sound, or one too short for a single 8 kHz
    /// sample, is silence.
    ///
    /// # Errors
    ///
    /// `ERR_INVAL` for a rate of 0 (what was heard before is kept).
    pub fn load(&mut self, pcm: &[i16], rate: u32) -> Result<(), ResultCode> {
        if rate == 0 {
            return Err(ResultCode::ErrInval);
        }
        self.pcm.clear();
        self.repeat = 0;
        let n = pcm.len();
        if n == 0 {
            return Ok(());
        }
        let out = (n as u64).wrapping_mul(u64::from(MIC_RATE)) / u64::from(rate);
        if out == 0 {
            return Ok(());
        }
        let step = (u64::from(rate) << 32) / u64::from(MIC_RATE);
        let mut pos = 0u64;
        self.pcm.reserve_exact(out as usize);
        for _ in 0..out {
            let k = (pos >> 32) as usize;
            let frac = ((pos >> 16) & 0xFFFF).cast_signed();
            // k < n for every sample the loop makes (k <= i * rate / 8000 < out * rate / 8000 <= n) [D]
            let a = i64::from(pcm.get(k).copied().unwrap_or(0));
            let b = if k + 1 < n { i64::from(pcm[k + 1]) } else { a };
            self.pcm.push((a + (((b - a) * frac) >> 16)) as i16);
            pos = pos.wrapping_add(step);
        }
        Ok(())
    }

    /// Hears the built-in sample (the microphone's default, the project's "Test phrase"): `pcm` at [`MIC_RATE`], heard
    /// from its start each time the DSP listens and repeated after `pause` samples of quiet.
    pub fn load_looped(&mut self, pcm: &[i16], pause: usize) {
        self.pcm = pcm.to_vec();
        self.repeat = if pcm.is_empty() { 0 } else { pcm.len() + pause };
    }

    /// The sound of [`Mic::samples`] and [`Mic::pause`], told elsewhere.
    pub fn load_as(&mut self, pcm: &[i16], pause: Option<usize>) {
        self.load_looped(pcm, pause.unwrap_or(0));
        if pause.is_none() {
            self.repeat = 0;
        }
    }

    /// The samples of quiet after which the built-in sample is heard again; `None` for a sound heard once.
    #[must_use]
    pub fn pause(&self) -> Option<usize> {
        self.repeat.checked_sub(self.pcm.len()).filter(|_| self.repeat != 0)
    }

    /// `out.len()` samples from sample `from` of a listening (the DSP's microphone port): the sound, looped if built
    /// in, else silence after its end.
    pub fn read(&self, from: u32, out: &mut [i16]) {
        self.sound(from, out);
        self.level.heard(out);
    }

    /// One sample, at tick `at`: a live sound's as it comes ([`Mic::read_heard`]), else sample `n` of the file
    /// ([`Mic::read`]).
    #[must_use]
    pub fn sample(&self, at: u64, n: u64) -> i16 {
        let mut s = [0i16];
        if self.is_live() {
            self.read_heard(at, 0, &mut s);
        } else {
            self.read(u32::try_from(n).unwrap_or(u32::MAX), &mut s);
        }
        s[0]
    }

    fn sound(&self, from: u32, out: &mut [i16]) {
        for (i, o) in out.iter_mut().enumerate() {
            let mut k = from as usize + i;
            if self.repeat != 0 {
                k %= self.repeat;
            }
            *o = self.pcm.get(k).copied().unwrap_or(0);
        }
    }

    /// What a listening will hear from sample `from` on, `n` samples of it, for a copy of the phone that runs ahead:
    /// [`Mic::read`]'s sound, which the level meter does not count as heard. Empty where there is no sound.
    #[must_use]
    pub fn ahead(&self, from: u32, n: usize) -> Vec<i16> {
        let mut out = alloc::vec![0; if self.pcm.is_empty() { 0 } else { n }];
        self.sound(from, &mut out);
        out
    }

    /// The loudest sample the phone read since the last call (0 to 32,768; 0 for silence or nothing read), then resets
    /// it: the host's level meter of what the phone hears, its own sound or the live one.
    #[must_use]
    pub fn take_level(&self) -> u16 {
        self.level.0.replace(0)
    }

    /// The sound at [`MIC_RATE`].
    #[must_use]
    pub fn samples(&self) -> &[i16] {
        &self.pcm
    }

    // --- a live microphone ---------------------------------------------------------------------------------

    /// Makes the microphone live from now on (`machine_hz`: the machine clock, which converts ticks to sample times),
    /// silent until its first push; `None` returns to the loaded sound.
    pub fn set_live(&mut self, machine_hz: Option<u64>) {
        self.live = machine_hz.map(|hz| Live {
            machine_hz: hz.max(1),
            ..Live::default()
        });
    }

    /// Whether the microphone is live.
    #[must_use]
    pub fn is_live(&self) -> bool {
        self.live.is_some()
    }

    /// Starts the live stream afresh, keeping its counters: a restore moves the machine's time, so what was queued
    /// belongs to another time. Does nothing when not live.
    pub fn live_reset(&mut self) {
        if let Some(l) = self.live.as_mut() {
            l.buf.clear();
            l.base = 0;
            l.started = false;
        }
    }

    /// The live microphone's counters (zero when not live).
    #[must_use]
    pub fn live_stats(&self) -> MicStats {
        self.live.as_ref().map_or_else(MicStats::default, |l| l.stats)
    }

    /// Samples queued ahead of the machine at tick `now` (0 when not live).
    #[must_use]
    pub fn live_ahead(&self, now: u64) -> u64 {
        self.live.as_ref().map_or(0, |l| {
            let t = sample_time(now, l.machine_hz);
            (l.base + l.buf.len() as u64).saturating_sub(t)
        })
    }

    /// What a live microphone has queued from tick `now` on: the sample time of the first, and the samples. `None` when
    /// not live. A copy of the phone that runs ahead hears the same by them, until the next push.
    #[must_use]
    pub fn live_queued(&self, now: u64) -> Option<(u64, Vec<i16>)> {
        let l = self.live.as_ref()?;
        let from = sample_time(now, l.machine_hz).max(l.base);
        let at = usize::try_from(from - l.base).unwrap_or(usize::MAX).min(l.buf.len());
        Some((from, l.buf.range(at..).copied().collect()))
    }

    /// Hears what another copy of the phone has queued ([`Mic::live_queued`]) and silence after it; `None`: the loaded
    /// sound.
    pub fn live_take(&mut self, machine_hz: u64, queued: Option<(u64, Vec<i16>)>) {
        self.live = queued.map(|(base, buf)| Live {
            machine_hz: machine_hz.max(1),
            base,
            buf: buf.into(),
            started: true,
            ..Live::default()
        });
    }

    /// Queues `samples` the host heard (at [`MIC_RATE`]) after what is queued at tick `now`: a dry queue starts
    /// `target` samples ahead of the machine, silence first, and one past twice `target` drops its oldest samples back
    /// to it. What is older than [`LIVE_HISTORY`] before the machine's time is forgotten. `None` when not live.
    pub fn live_push(&mut self, now: u64, samples: &[i16], target: u64) -> Option<LivePush> {
        let l = self.live.as_mut()?;
        let t = sample_time(now, l.machine_hz);
        let mut r = LivePush {
            ahead_before: (l.base + l.buf.len() as u64).saturating_sub(t),
            ..LivePush::default()
        };
        // what is older than the history forgotten; an empty queue starts at the machine's time
        let keep_from = t.saturating_sub(LIVE_HISTORY);
        if l.base < keep_from {
            let drop = usize::try_from(keep_from - l.base)
                .unwrap_or(usize::MAX)
                .min(l.buf.len());
            l.buf.drain(..drop);
            l.base += drop as u64;
        }
        if l.buf.is_empty() {
            l.base = t;
        }
        // a dry queue: the samples start a target ahead of the machine, silence before them
        let w = l.base + l.buf.len() as u64;
        if w <= t {
            if l.started {
                l.stats.underruns += 1;
            }
            let start = t + target.saturating_sub(samples.len() as u64);
            r.silence = start - w;
            l.buf
                .extend(core::iter::repeat_n(0i16, usize::try_from(r.silence).unwrap_or(0)));
            l.stats.silence += r.silence;
        }
        l.buf.extend(samples.iter().copied());
        l.stats.pushed += samples.len() as u64;
        l.started |= !samples.is_empty();
        // past twice the target: the oldest queued samples dropped, back to the target
        let ahead = (l.base + l.buf.len() as u64).saturating_sub(t);
        if ahead > 2 * target && target != 0 {
            let excess = ahead - target;
            let at = usize::try_from(t.saturating_sub(l.base))
                .unwrap_or(usize::MAX)
                .min(l.buf.len());
            let n = usize::try_from(excess).unwrap_or(usize::MAX).min(l.buf.len() - at);
            l.buf.drain(at..at + n);
            r.trimmed = n as u64;
            l.stats.trimmed += n as u64;
        }
        r.ahead = (l.base + l.buf.len() as u64).saturating_sub(t);
        Some(r)
    }

    /// What the microphone heard for a listening the DSP reads at tick `now`: `out.len()` samples from sample `from`.
    /// Not live, the sound ([`Mic::read`]). Live, by time: sample `from` is what it heard `from` samples after `now`,
    /// and silence where nothing was heard.
    pub fn read_heard(&self, now: u64, from: u32, out: &mut [i16]) {
        let Some(l) = self.live.as_ref() else {
            self.read(from, out);
            return;
        };
        let t0 = sample_time(now, l.machine_hz) + u64::from(from);
        for (i, o) in out.iter_mut().enumerate() {
            let t = t0 + i as u64;
            *o = t
                .checked_sub(l.base)
                .and_then(|k| usize::try_from(k).ok())
                .and_then(|k| l.buf.get(k).copied())
                .unwrap_or(0);
        }
        self.level.heard(out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_level_is_the_loudest_sample_read_since_the_last_look_and_neither_compares_nor_hashes() {
        let mut m = Mic::default();
        assert_eq!(m.take_level(), 0, "nothing read");
        m.load_looped(&[100, -3000, 200], 0);
        let mut out = [0i16; 3];
        m.read(0, &mut out);
        assert_eq!(m.take_level(), 3000);
        assert_eq!(m.take_level(), 0, "read once");
        // a live stream's too
        m.set_live(Some(8000));
        let _ = m.live_push(0, &[-32768, 5], 0);
        let mut heard = [0i16; 2];
        m.read_heard(0, 0, &mut heard);
        assert_eq!(m.take_level(), heard.iter().map(|s| s.unsigned_abs()).max().unwrap());
        // a host's meter: two microphones of the same sound are the same, whatever was read of one
        let a = Mic::default();
        let b = Mic::default();
        a.read(0, &mut [0i16; 1]);
        a.level.0.set(7);
        assert_eq!(a, b);
    }

    /// Silence comes out of a headset as a faint noise with every value in its span and none standing for long, the same
    /// each time; a sound keeps its own level, and full scale holds.
    #[test]
    fn a_headset_s_microphone_is_never_quite_silent() {
        let quiet: Vec<i16> = (0..8_000).map(|n| headset_mic(0, n)).collect();
        for v in -HEADSET_NOISE..=HEADSET_NOISE {
            assert!(quiet.contains(&v), "{v}");
        }
        assert!(quiet.iter().all(|v| v.unsigned_abs() <= HEADSET_NOISE.unsigned_abs()));
        let sum = |b: &[i16]| b.iter().map(|&v| i32::from(v)).sum::<i32>();
        // 10 ms: neither a level nor a tone, its mean near 0 and its sign changing
        for b in quiet.chunks(80) {
            let turns = b.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count();
            assert!(sum(b).abs() < 5 * 80 && turns > 20, "{b:?}");
        }
        assert!(quiet.iter().zip(0..).all(|(&v, n)| headset_mic(1_000, n) == 1_000 + v));
        assert_eq!(
            (headset_mic(i16::MIN, 0), headset_mic(0, 0)),
            (i16::MIN, -HEADSET_NOISE)
        );
        assert!((0..100).any(|n| headset_mic(i16::MAX, n) == i16::MAX));
    }

    #[test]
    fn the_built_in_sample_loops_after_its_pause() {
        let mut m = Mic::default();
        m.load_looped(&[1, 2, 3], 2);
        let mut out = [9i16; 12];
        m.read(0, &mut out);
        assert_eq!(out, [1, 2, 3, 0, 0, 1, 2, 3, 0, 0, 1, 2]);
        m.load(&[4, 5], 8_000).unwrap();
        let mut out = [9i16; 4];
        m.read(0, &mut out);
        assert_eq!(out, [4, 5, 0, 0], "a file's sound once");
    }

    #[test]
    fn a_sound_told_elsewhere_is_the_same_sound() {
        let (mut looped, mut once) = (Mic::default(), Mic::default());
        looped.load_looped(&[1, 2, 3], 2);
        once.load(&[4, 5], 8_000).unwrap();
        for (m, pause) in [(looped, Some(2)), (once, None), (Mic::default(), None)] {
            assert_eq!(m.pause(), pause);
            let mut told = Mic::default();
            told.load_looped(&[9; 7], 1);
            told.load_as(m.samples(), m.pause());
            assert_eq!(told, m);
        }
    }

    #[test]
    fn a_sound_at_16k_is_halved_and_silence_follows_it() {
        let mut m = Mic::default();
        let x: Vec<i16> = (0..100).map(|i| i * 10).collect();
        m.load(&x, 16_000).unwrap();
        assert_eq!(m.samples().len(), 50);
        assert_eq!(&m.samples()[..3], &[0, 20, 40]);
        let mut out = [7i16; 4];
        m.read(48, &mut out);
        assert_eq!(out, [960, 980, 0, 0]);
        assert_eq!(m.load(&x, 0), Err(ResultCode::ErrInval));
        assert_eq!(m.samples().len(), 50, "a refused load keeps what was heard");
        m.load(&x[..1], 16_000).unwrap();
        assert!(m.samples().is_empty(), "too short for one 8 kHz sample: silence");
    }

    /// A machine clock of 8 kHz: a tick is a sample time.
    const HZ: u64 = 8_000;

    #[test]
    fn a_live_microphone_is_heard_by_time_a_target_ahead() {
        let mut m = Mic::default();
        m.load(&[5, 5, 5], 8_000).unwrap();
        m.set_live(Some(HZ));
        assert!(m.is_live());
        let mut out = [9i16; 4];
        m.read_heard(100, 0, &mut out);
        assert_eq!(out, [0; 4], "live and nothing pushed: silence, not the file's sound");
        // the first push starts a target (8) ahead of the machine at t = 100: silence 100..105, the samples 105..108
        let r = m.live_push(100, &[1, 2, 3], 8).unwrap();
        assert_eq!((r.ahead_before, r.silence, r.ahead, r.trimmed), (0, 5, 8, 0));
        let mut out = [9i16; 10];
        m.read_heard(100, 0, &mut out);
        assert_eq!(out, [0, 0, 0, 0, 0, 1, 2, 3, 0, 0]);
        // the listening's own offset and a later machine time address the same stream
        let mut out = [9i16; 3];
        m.read_heard(102, 3, &mut out);
        assert_eq!(out, [1, 2, 3]);
        // queued samples follow on; the stats count them
        let r = m.live_push(104, &[4, 5], 8).unwrap();
        assert_eq!((r.ahead_before, r.silence, r.ahead), (4, 0, 6));
        assert_eq!(m.live_ahead(104), 6);
        let (from, queued) = m.live_queued(104).unwrap();
        let mut heard = [0i16; 6];
        m.read_heard(104, 0, &mut heard);
        assert_eq!(
            (from, &queued[..]),
            (sample_time(104, HZ), &heard[..]),
            "what it will hear"
        );
        let mut copy = Mic::default();
        copy.live_take(HZ, Some((from, queued)));
        for ahead in 0..9 {
            let mut both = [[0i16]; 2];
            m.read_heard(104 + ahead, 0, &mut both[0]);
            copy.read_heard(104 + ahead, 0, &mut both[1]);
            assert_eq!(both[0], both[1], "{ahead} ticks ahead");
        }
        copy.live_take(HZ, None);
        assert!(!copy.is_live());
        m.set_live(None);
        let mut out = [9i16; 2];
        m.read_heard(0, 1, &mut out);
        assert_eq!(out, [5, 5], "live no more: the sound again");
    }

    #[test]
    fn a_dry_queue_is_an_underrun_and_an_overfull_one_drops_its_oldest() {
        let mut m = Mic::default();
        m.set_live(Some(HZ));
        let _ = m.live_push(0, &[1; 8], 8).unwrap();
        // the machine ran past everything queued: a gap of silence, the next samples a target ahead again
        let r = m.live_push(40, &[2; 4], 8).unwrap();
        assert_eq!(
            (r.ahead_before, r.silence, r.ahead),
            (0, 36, 8),
            "silence from the queue's end at 8 to 44"
        );
        assert_eq!(m.live_stats().underruns, 1);
        // far too much at once: back to the target, the oldest queued dropped, the newest kept
        let r = m.live_push(40, &[3; 30], 8).unwrap();
        assert_eq!((r.ahead_before, r.trimmed, r.ahead), (8, 30, 8));
        let mut out = [0i16; 8];
        m.read_heard(40, 0, &mut out);
        assert_eq!(out, [3; 8], "the newest samples are heard next");
        assert_eq!(m.live_stats().trimmed, 30);
        // history older than a second is forgotten; a reset starts afresh without an underrun
        let _ = m.live_push(40 + 3 * LIVE_HISTORY, &[4; 8], 8).unwrap();
        let mut out = [9i16; 1];
        m.read_heard(40, 0, &mut out);
        assert_eq!(out, [0]);
        m.live_reset();
        let before = m.live_stats().underruns;
        let _ = m.live_push(7, &[1], 8).unwrap();
        assert_eq!(m.live_stats().underruns, before);
    }
}
