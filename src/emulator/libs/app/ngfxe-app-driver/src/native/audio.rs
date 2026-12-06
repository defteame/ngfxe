// SPDX-License-Identifier: MPL-2.0

//! Native audio: the session thread pushes the phone's 16 kHz PCM into a lock-free SPSC ring ([`AudioSink`]); a `cpal`
//! output callback pulls it through the steered resampler at the device's own rate ([`AudioOut`]).
//!
//! As measured `[C]`: a 50 ms target (the ring longer than twice it, so the resync can fire,
//! [`crate::native::resample`]) with the callback thread at real-time priority, raised by its first callback
//! (`ngfxe_host::placement::audio_thread`: time-critical on Windows; `NGFXE_PLACEMENT=off` leaves it) because cpal's
//! own `realtime` feature is off in this build. A resync trims a fill past twice the target back to it, counted apart
//! from overflow; a flush on pause and restore is not an underrun (a pause is silence, not starvation); after
//! `StreamInvalidated` or a device change the stream is rebuilt at the device's new rate and the ring flushed, not
//! counted as underruns. The producer drops and counts overflow. At full speed the phone is silent (its sound at three
//! times the rate is noise and would only overflow the ring): the driver holds the output as for a pause.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use cpal::{FromSample, SampleFormat, SizedSample};

use crate::native::resample::{RING_MS, Steered, resync_excess};
use ngfxe_app_proto::protocol::AudioGap;
use ngfxe_app_proto::protocol::sound_ring::{KEY_HOLDOFF_US, ONSET_QUIET, QUIET, TARGET_MS};

/// The phone's mixer rate.
pub(crate) const PCM_RATE: u32 = 16_000;
/// The ring's length, 16 kHz samples.
pub(crate) const RING_LEN: usize = (PCM_RATE * RING_MS / 1_000) as usize;
/// The fill the steer aims at, 16 kHz samples.
pub(crate) const TARGET: usize = (PCM_RATE * TARGET_MS / 1_000) as usize;

/// The audio path's counters and flags, shared lock-free by the producer, the callback and the window.
#[derive(Debug)]
pub(crate) struct AudioShared {
    /// The output's rate, Hz.
    pub(crate) device_rate: AtomicU32,
    /// Samples the session produced.
    pub(crate) produced: AtomicU64,
    /// Samples dropped because the ring was full (overflow).
    pub(crate) overflow: AtomicU64,
    /// Samples dropped on purpose: a flush (pause, restore, rebuild).
    pub(crate) flushed: AtomicU64,
    /// Resyncs: the fill passed twice the target and was trimmed to it.
    pub(crate) trims: AtomicU32,
    /// Samples the resyncs dropped.
    pub(crate) trimmed: AtomicU64,
    /// Callbacks that ran dry after priming.
    pub(crate) underrun_events: AtomicU32,
    /// Output samples those callbacks filled with silence.
    pub(crate) underrun_samples: AtomicU64,
    /// Ring fill at the last callback.
    pub(crate) fill: AtomicU32,
    /// The resampler's steering, ppm.
    pub(crate) steer_ppm: AtomicI32,
    /// The lowest steering since the ring was primed, ppm (`i32::MAX`: none yet).
    pub(crate) steer_min_ppm: AtomicI32,
    /// The highest steering since the ring was primed, ppm (`i32::MIN`: none yet).
    pub(crate) steer_max_ppm: AtomicI32,
    /// Callbacks so far.
    pub(crate) callbacks: AtomicU64,
    /// The lowest fill a callback left behind since the counter was last taken (`u32::MAX`: none).
    pub(crate) fill_low: AtomicU32,
    /// The longest interval between callbacks since last taken, microseconds.
    pub(crate) gap_max_us: AtomicU32,
    /// Errors the stream reported.
    pub(crate) errors: AtomicU32,
    /// Streams rebuilt after an invalidation or a device change.
    pub(crate) rebuilds: AtomicU32,
    /// The session is paused: the callback plays silence and does not count underruns.
    pub(crate) paused: AtomicBool,
    /// Drop what is queued at the next callback (a restore; a resume after a pause).
    pub(crate) flush: AtomicBool,
    /// The stream must be rebuilt (it reported an invalidation or a device change).
    pub(crate) invalid: AtomicBool,
    /// The last error the stream reported.
    pub(crate) last_error: Mutex<String>,
    /// The gaps a listener heard (the census): [`GAP_LOG`] records of (start since [`Self::origin`], µs; length, µs;
    /// kind, `ngfxe_app_proto::protocol::AudioGap`'s), written by the callback at `gap_head` (the count written); a
    /// reader takes those after its own count.
    pub(crate) gap_log: [[AtomicU64; 3]; GAP_LOG],
    /// The gap records written so far.
    pub(crate) gap_head: AtomicU32,
    /// The clock the gaps' starts are counted from.
    pub(crate) origin: Instant,
    /// The queue before sound plays (the desktop's `audio.toml`): a sound starting after [`ONSET_QUIET`] of silence,
    /// with only silence queued and no key in the last [`KEY_HOLDOFF_US`], plays from this many 16 kHz samples queued
    /// (0: off), a later start nobody hears for that much cushion against the machine's slow stretches. The ring then
    /// holds that much, the silences after the sound too, until the cushion is spent (a run dry re-primes at the
    /// target, so no gap is longer than without a queue) or a key comes (the queue drops back to the target, so the
    /// key's sound, or the sound it stops, is heard at once).
    pub(crate) queue: AtomicU32,
    /// The samples the producer has put into the ring so far.
    pub(crate) written: AtomicU64,
    /// Where (in [`Self::written`]'s count) the last onset began: the callback drops the silence queued before it.
    pub(crate) onset_at: AtomicU64,
    /// The input samples since the last loud one (the producer's).
    pub(crate) since_loud: AtomicU64,
    /// The last key, µs since [`Self::origin`]: a key's own sound plays at once, never after a queue, and a key while a
    /// queued sound is held cuts the queue back to the target (the callback); 0: none yet.
    pub(crate) key_at_us: AtomicU64,
    /// The samples the callbacks have taken out of the ring so far (a rebuilt stream goes on counting).
    pub(crate) read: AtomicU64,
    /// The onset the callbacks last acted on.
    pub(crate) onset_done: AtomicU64,
}

/// The gap records the callback keeps for a reader ([`AudioShared::gap_log`]).
pub(crate) const GAP_LOG: usize = 64;

impl AudioShared {
    /// A gap heard: its start, its length (microseconds) and its kind, recorded for the reader.
    fn gap(&self, start: Instant, len_us: u64, kind: u8) {
        let n = self.gap_head.load(Relaxed);
        let r = &self.gap_log[n as usize % GAP_LOG];
        let at = u64::try_from(start.saturating_duration_since(self.origin).as_micros()).unwrap_or(u64::MAX);
        r[0].store(at, Relaxed);
        r[1].store(len_us, Relaxed);
        r[2].store(u64::from(kind), Relaxed);
        self.gap_head
            .store(n.wrapping_add(1), std::sync::atomic::Ordering::Release);
    }

    /// The gaps recorded after the reader's count `seen` (which advances): (start since [`Self::origin`], length,
    /// kind), µs.
    pub(crate) fn gaps_since(&self, seen: &mut u32) -> Vec<(u64, u64, u8)> {
        let head = self.gap_head.load(std::sync::atomic::Ordering::Acquire);
        let from = if head.wrapping_sub(*seen) as usize > GAP_LOG {
            head.wrapping_sub(GAP_LOG as u32)
        } else {
            *seen
        };
        let mut out = Vec::new();
        let mut i = from;
        while i != head {
            let r = &self.gap_log[i as usize % GAP_LOG];
            out.push((r[0].load(Relaxed), r[1].load(Relaxed), r[2].load(Relaxed) as u8));
            i = i.wrapping_add(1);
        }
        *seen = head;
        out
    }
}

impl Default for AudioShared {
    fn default() -> Self {
        AudioShared {
            device_rate: AtomicU32::new(0),
            produced: AtomicU64::new(0),
            overflow: AtomicU64::new(0),
            flushed: AtomicU64::new(0),
            trims: AtomicU32::new(0),
            trimmed: AtomicU64::new(0),
            underrun_events: AtomicU32::new(0),
            underrun_samples: AtomicU64::new(0),
            fill: AtomicU32::new(0),
            steer_ppm: AtomicI32::new(0),
            steer_min_ppm: AtomicI32::new(i32::MAX),
            steer_max_ppm: AtomicI32::new(i32::MIN),
            callbacks: AtomicU64::new(0),
            fill_low: AtomicU32::new(u32::MAX),
            gap_max_us: AtomicU32::new(0),
            errors: AtomicU32::new(0),
            rebuilds: AtomicU32::new(0),
            paused: AtomicBool::new(false),
            flush: AtomicBool::new(false),
            invalid: AtomicBool::new(false),
            last_error: Mutex::new(String::new()),
            gap_log: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU64::new(0))),
            gap_head: AtomicU32::new(0),
            origin: Instant::now(),
            queue: AtomicU32::new(0),
            written: AtomicU64::new(0),
            onset_at: AtomicU64::new(0),
            since_loud: AtomicU64::new(1 << 40),
            key_at_us: AtomicU64::new(0),
            read: AtomicU64::new(0),
            onset_done: AtomicU64::new(0),
        }
    }
}

/// The producer's end: the session thread pushes the phone's PCM here.
pub(crate) struct AudioSink {
    producer: rtrb::Producer<i16>,
    shared: Arc<AudioShared>,
}

impl AudioSink {
    /// Pushes samples; what does not fit is dropped and counted (overflow).
    pub(crate) fn push(&mut self, pcm: &[i16]) {
        if pcm.is_empty() {
            return;
        }
        self.shared.produced.fetch_add(pcm.len() as u64, Relaxed);
        let room = self.producer.slots().min(pcm.len());
        // the queue's onset: the first loud sample after a silence, with no key just before; where it begins, so the
        // callback drops the silence queued before it
        let s = &self.shared;
        let written = s.written.load(Relaxed);
        let mut since = s.since_loud.load(Relaxed);
        let now = u64::try_from(s.origin.elapsed().as_micros()).unwrap_or(u64::MAX);
        let key = s.key_at_us.load(Relaxed);
        let keyed = key != 0 && now.saturating_sub(key) <= KEY_HOLDOFF_US;
        // the samples not yet played: an onset only where they are all silence (a rest inside a sound is no onset)
        let unread = written.saturating_sub(s.read.load(Relaxed));
        for (i, &v) in pcm[..room].iter().enumerate() {
            if v.unsigned_abs() >= QUIET {
                if since >= ONSET_QUIET && since >= unread + i as u64 && !keyed {
                    s.onset_at.store(written + i as u64, Relaxed);
                }
                since = 0;
            } else {
                since += 1;
            }
        }
        s.since_loud.store(since, Relaxed);
        if let Ok(chunk) = self.producer.write_chunk_uninit(room) {
            let _ = chunk.fill_from_iter(pcm[..room].iter().copied());
        }
        s.written
            .store(written + room as u64, std::sync::atomic::Ordering::Release);
        if room < pcm.len() {
            self.shared.overflow.fetch_add((pcm.len() - room) as u64, Relaxed);
        }
    }

    /// The shared counters.
    #[must_use]
    pub(crate) fn shared(&self) -> &Arc<AudioShared> {
        &self.shared
    }
}

/// The output's end: a `cpal` stream pulling from the ring, owned by the window's thread (a stream is not `Send` on
/// every host).
pub(crate) struct AudioOut {
    stream: Option<cpal::Stream>,
    consumer: Arc<Mutex<rtrb::Consumer<i16>>>,
    shared: Arc<AudioShared>,
    /// Host, device, rate, channels, format.
    pub(crate) description: String,
    last_rebuild: Option<Instant>,
}

/// A ring, its producer's end and its output's end with the default device playing it.
///
/// # Errors
/// A readable reason when there is no device or the stream cannot be built (the phone then runs silent).
pub(crate) fn start() -> Result<(AudioSink, AudioOut), String> {
    let (producer, consumer) = rtrb::RingBuffer::<i16>::new(RING_LEN);
    let shared = Arc::new(AudioShared::default());
    let consumer = Arc::new(Mutex::new(consumer));
    let (stream, description) = build_stream(&consumer, &shared)?;
    Ok((
        AudioSink {
            producer,
            shared: Arc::clone(&shared),
        },
        AudioOut {
            stream: Some(stream),
            consumer,
            shared,
            description,
            last_rebuild: None,
        },
    ))
}

impl AudioOut {
    /// Rebuilds the stream at most once a second after an invalidation or a device change: the device's new rate, the
    /// ring flushed. Called once a frame by the window.
    pub(crate) fn maintain(&mut self) {
        if !self.shared.invalid.load(Relaxed) {
            return;
        }
        if self.last_rebuild.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return;
        }
        self.last_rebuild = Some(Instant::now());
        self.stream = None;
        self.shared.invalid.store(false, Relaxed);
        self.shared.flush.store(true, Relaxed);
        match build_stream(&self.consumer, &self.shared) {
            Ok((s, d)) => {
                self.stream = Some(s);
                self.description = d;
                self.shared.rebuilds.fetch_add(1, Relaxed);
            }
            Err(e) => {
                *self.shared.last_error.lock().unwrap_or_else(PoisonError::into_inner) = e;
                self.shared.invalid.store(true, Relaxed); // try again later
            }
        }
    }
}

fn build_stream(
    consumer: &Arc<Mutex<rtrb::Consumer<i16>>>,
    shared: &Arc<AudioShared>,
) -> Result<(cpal::Stream, String), String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "no default output device".to_owned())?;
    let supported = device
        .default_output_config()
        .map_err(|e| format!("no default output config: {e}"))?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    shared.device_rate.store(config.sample_rate, Relaxed);
    let name = device
        .description()
        .map_or_else(|_| "an unnamed device".to_owned(), |d| d.to_string());
    let description = format!(
        "{:?} {name}, {} Hz × {} {format:?}; ring {RING_MS} ms, target {TARGET_MS} ms",
        host.id(),
        config.sample_rate,
        config.channels
    );
    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, config, consumer, shared)?,
        SampleFormat::I16 => build::<i16>(&device, config, consumer, shared)?,
        SampleFormat::U16 => build::<u16>(&device, config, consumer, shared)?,
        other => return Err(format!("unsupported sample format {other:?}")),
    };
    stream.play().map_err(|e| format!("cannot start the stream: {e}"))?;
    Ok((stream, description))
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    consumer: &Arc<Mutex<rtrb::Consumer<i16>>>,
    shared: &Arc<AudioShared>,
) -> Result<cpal::Stream, String> {
    let channels = usize::from(config.channels.max(1));
    let mut resampler = Steered::new(PCM_RATE, config.sample_rate, TARGET);
    let mut mono = vec![0.0f32; 16_384];
    let consumer = Arc::clone(consumer);
    let counters = Arc::clone(shared);
    let errors = Arc::clone(shared);
    let mut last: Option<Instant> = None;
    // a run dry not yet over: its first silent sample and its output frames of silence so far
    let mut gap: Option<(Instant, u64)> = None;
    let out_rate = u64::from(config.sample_rate.max(1));
    // the queue's goal: the fill the ring primes to and steers toward (the target, or a queue's), and a queued onset
    // not playing yet (its wait logged, kind 13)
    let mut goal = TARGET;
    let mut onset_wait: Option<Instant> = None;
    // the last key this callback acted on (`AudioShared::key_at_us`'s)
    let mut key_seen = 0u64;
    // the callback's thread raised by its first callback, unless the placement is off
    let mut raised = !crate::native::inputs::placement().audio;
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _info: &cpal::OutputCallbackInfo| {
                if !raised {
                    raised = true;
                    let _ = ngfxe_host::placement::audio_thread();
                }
                let now = Instant::now();
                if let Some(prev) = last {
                    let between = now.duration_since(prev);
                    let us = u32::try_from(between.as_micros()).unwrap_or(u32::MAX);
                    counters.gap_max_us.fetch_max(us, Relaxed);
                    // the callbacks themselves stopped long enough to be heard while sound played
                    if us > 50_000 && resampler.primed() {
                        counters.gap(prev, u64::from(us), AudioGap::STALLED);
                    }
                }
                last = Some(now);
                counters.callbacks.fetch_add(1, Relaxed);
                let frames = data.len() / channels;
                if mono.len() < frames {
                    mono.resize(frames, 0.0);
                }
                let out = &mut mono[..frames];
                // the ring is shared with a rebuilt stream only while this one is being dropped: never wait for it
                let Ok(mut ring) = consumer.try_lock() else {
                    out.fill(0.0);
                    write(data, channels, out);
                    return;
                };
                // what the callbacks have read so far and the onset they last acted on (a rebuilt stream's go on)
                let mut read = counters.read.load(Relaxed);
                let mut onset_done = counters.onset_done.load(Relaxed);
                if counters.flush.swap(false, Relaxed) {
                    if let Some((at, frames)) = gap.take() {
                        counters.gap(at, frames * 1_000_000 / out_rate, AudioGap::RAN_DRY);
                    }
                    let n = ring.slots();
                    if let Ok(c) = ring.read_chunk(n) {
                        c.commit_all();
                    }
                    read += n as u64;
                    goal = TARGET;
                    resampler.set_target(goal);
                    counters.flushed.fetch_add(n as u64, Relaxed);
                    resampler.unprime();
                }
                if counters.paused.load(Relaxed) {
                    counters.read.store(read, Relaxed);
                    if let Some((at, frames)) = gap.take() {
                        counters.gap(at, frames * 1_000_000 / out_rate, AudioGap::RAN_DRY);
                    }
                    out.fill(0.0);
                    resampler.unprime();
                    write(data, channels, out);
                    return;
                }
                // a key while a queued sound is held: the queue drops back to the target, so the key's own sound, or
                // the sound it stops (a melody, a ring), is heard at once; the skip is logged as a trim
                let key = counters.key_at_us.load(Relaxed);
                if key != key_seen {
                    key_seen = key;
                    if goal > TARGET {
                        let n = ring.slots().saturating_sub(TARGET);
                        if n > 0
                            && let Ok(c) = ring.read_chunk(n)
                        {
                            c.commit_all();
                            read += n as u64;
                            counters.trims.fetch_add(1, Relaxed);
                            counters.trimmed.fetch_add(n as u64, Relaxed);
                            counters.gap(now, n as u64 * 1_000_000 / u64::from(PCM_RATE), AudioGap::TRIM);
                        }
                        goal = TARGET;
                        resampler.set_target(goal);
                    }
                }
                // an onset: the silence queued before it is dropped, and play resumes once the queue's samples are
                // queued (none while a queue is held: its cushion is there already)
                let onset = counters.onset_at.load(Relaxed);
                let queue = counters.queue.load(Relaxed) as usize;
                if onset > onset_done {
                    if queue > 0 && goal == TARGET && onset > read {
                        // a run dry still open was silence (nothing loud for 300 ms): nobody heard it
                        gap = None;
                        let n = usize::try_from(onset - read).unwrap_or(0).min(ring.slots());
                        if let Ok(c) = ring.read_chunk(n) {
                            c.commit_all();
                        }
                        read += n as u64;
                        counters.flushed.fetch_add(n as u64, Relaxed);
                        onset_wait = Some(now);
                        goal = queue.max(TARGET);
                        resampler.set_target(goal);
                        resampler.unprime();
                    }
                    onset_done = onset;
                }
                let fill = ring.slots();
                let excess = resync_excess(fill, goal, resampler.primed());
                if excess > 0
                    && let Ok(c) = ring.read_chunk(excess)
                {
                    c.commit_all();
                    read += excess as u64;
                    counters.trims.fetch_add(1, Relaxed);
                    counters.trimmed.fetch_add(excess as u64, Relaxed);
                    counters.gap(now, excess as u64 * 1_000_000 / u64::from(PCM_RATE), AudioGap::TRIM);
                }
                let fill = ring.slots();
                let was_primed = resampler.primed();
                let before = ring.slots();
                let done = resampler.render(out, fill, || ring.pop().ok());
                read += (before - ring.slots()) as u64;
                if done.underrun {
                    // the cushion spent: primed again at the target, no gap longer than without a queue
                    goal = TARGET;
                    resampler.set_target(goal);
                    counters.underrun_events.fetch_add(1, Relaxed);
                    counters.underrun_samples.fetch_add(done.missing as u64, Relaxed);
                    let missing = done.missing as u64;
                    let start =
                        now + Duration::from_micros((frames as u64).saturating_sub(missing) * 1_000_000 / out_rate);
                    let g = gap.get_or_insert((start, 0));
                    g.1 += missing;
                } else if !was_primed
                    && resampler.primed()
                    && let Some(at) = onset_wait.take()
                {
                    counters.gap(
                        at,
                        u64::try_from(now.duration_since(at).as_micros()).unwrap_or(0),
                        AudioGap::QUEUE_WAIT,
                    );
                } else if !was_primed && let Some((at, frames_silent)) = gap.as_mut() {
                    if resampler.primed() {
                        counters.gap(*at, *frames_silent * 1_000_000 / out_rate, AudioGap::RAN_DRY);
                        gap = None;
                    } else {
                        *frames_silent += frames as u64;
                    }
                }
                let steer = resampler.steer_ppm();
                if resampler.primed() {
                    counters
                        .fill_low
                        .fetch_min(u32::try_from(ring.slots()).unwrap_or(u32::MAX), Relaxed);
                    counters.steer_min_ppm.fetch_min(steer, Relaxed);
                    counters.steer_max_ppm.fetch_max(steer, Relaxed);
                }
                counters.fill.store(u32::try_from(fill).unwrap_or(u32::MAX), Relaxed);
                counters.steer_ppm.store(steer, Relaxed);
                counters.read.store(read, Relaxed);
                counters.onset_done.store(onset_done, Relaxed);
                write(data, channels, out);
            },
            move |err| {
                errors.errors.fetch_add(1, Relaxed);
                let kind = err.kind();
                if matches!(
                    kind,
                    cpal::ErrorKind::StreamInvalidated
                        | cpal::ErrorKind::DeviceChanged
                        | cpal::ErrorKind::DeviceNotAvailable
                ) {
                    errors.invalid.store(true, Relaxed);
                }
                *errors.last_error.lock().unwrap_or_else(PoisonError::into_inner) = format!("{kind:?}: {err}");
            },
            None,
        )
        .map_err(|e| format!("cannot build the output stream: {e}"))
}

fn write<T: SizedSample + FromSample<f32>>(data: &mut [T], channels: usize, mono: &[f32]) {
    for (frame, &m) in data.chunks_mut(channels).zip(mono.iter()) {
        for s in frame {
            *s = T::from_sample(m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The callback's gap records reach a reader once each, the oldest lost past the log's length.
    #[test]
    fn the_gaps_are_read_once_each_and_the_log_keeps_its_last() {
        let s = AudioShared::default();
        let mut seen = 0;
        assert!(s.gaps_since(&mut seen).is_empty());
        let at = s.origin + Duration::from_micros(5_000);
        s.gap(at, 120_000, AudioGap::RAN_DRY);
        s.gap(at, 50_000, AudioGap::TRIM);
        let g = s.gaps_since(&mut seen);
        assert_eq!(g, vec![(5_000, 120_000, 1), (5_000, 50_000, 2)]);
        assert!(s.gaps_since(&mut seen).is_empty(), "each once");
        for i in 0..(GAP_LOG as u64 + 10) {
            s.gap(at, i, AudioGap::STALLED);
        }
        let g = s.gaps_since(&mut seen);
        assert_eq!(g.len(), GAP_LOG, "the log's length at most");
        assert_eq!(g.last().map(|x| x.1), Some(GAP_LOG as u64 + 9), "the newest kept");
    }

    /// The queue: a loud sample after 300 ms of silence is an onset where it was written, unless a key came just before
    /// (a key's own sound plays at once); what did not fit is no onset, and the written count is what fit.
    #[test]
    fn an_onset_is_a_loud_sample_after_a_silence_never_just_after_a_key_or_inside_a_sound() {
        let (producer, _consumer) = rtrb::RingBuffer::<i16>::new(RING_LEN);
        let shared = Arc::new(AudioShared::default());
        let mut sink = AudioSink {
            producer,
            shared: Arc::clone(&shared),
        };
        sink.push(&[0; 5_000]);
        sink.push(&[0, 0, 900, 900]);
        assert_eq!(shared.onset_at.load(Relaxed), 5_002, "the loud sample's place");
        assert_eq!(shared.written.load(Relaxed), 5_004);
        // a loud stretch is one onset; a short silence makes none
        sink.push(&[0; 1_000]);
        sink.push(&[900]);
        assert_eq!(shared.onset_at.load(Relaxed), 5_002);
        // after a silence again, but a key just now: none
        sink.push(&[0; 5_000]);
        let now = u64::try_from(shared.origin.elapsed().as_micros()).unwrap_or(0);
        shared.key_at_us.store(now.max(1), Relaxed);
        sink.push(&[900]);
        assert_eq!(shared.onset_at.load(Relaxed), 5_002, "a key's own sound");
        // a rest inside a sound not yet played (loud samples still queued): none
        shared.key_at_us.store(0, Relaxed);
        sink.push(&[0; 5_000]);
        sink.push(&[900]);
        assert_eq!(shared.onset_at.load(Relaxed), 5_002, "a rest inside a sound");
        // once all of it has played, a sound after a silence is one
        shared.read.store(shared.written.load(Relaxed), Relaxed);
        sink.push(&[0; 5_000]);
        sink.push(&[900]);
        assert_eq!(shared.onset_at.load(Relaxed), shared.written.load(Relaxed) - 1);
        // a ring that cannot take it all: what fit counted, the rest overflow
        let room = RING_LEN as u64 - shared.written.load(Relaxed);
        sink.push(&vec![0; usize::try_from(room).unwrap_or(0) + 10]);
        assert_eq!(shared.written.load(Relaxed), RING_LEN as u64);
        assert_eq!(shared.overflow.load(Relaxed), 10);
    }

    /// The longest queue the launcher offers (2 s), held as the ring's goal, and the resync's trim past twice it, both
    /// fit in the ring before it overflows ([`crate::native::resample::RING_MS`]'s rule).
    #[test]
    fn the_longest_queue_and_the_trims_room_fit_before_the_overflow() {
        let longest = ngfxe_app_proto::protocol::sound_ring::QUEUES_MS
            .iter()
            .copied()
            .max()
            .unwrap_or(0);
        assert_eq!(longest, 2_000);
        let goal = (longest * PCM_RATE / 1_000) as usize;
        assert_eq!(goal, 32_000);
        // the trim comes once the fill is past twice the goal: that fill, and a sample more, still fit
        assert!(2 * goal < RING_LEN, "{} past twice {goal}", RING_LEN);
        assert_eq!(
            resync_excess(2 * goal + 1, goal, true),
            goal + 1,
            "the trim to the goal"
        );
        assert_eq!(resync_excess(2 * goal, goal, true), 0, "no trim at twice the goal");
    }
}
