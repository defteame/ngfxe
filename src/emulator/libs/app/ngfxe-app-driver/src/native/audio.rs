// SPDX-License-Identifier: MPL-2.0

//! Native audio: the session thread pushes the phone's 16 kHz PCM into a lock-free SPSC ring ([`AudioSink`]), a frame of
//! left and right a sample (the same twice while the phone plays one channel); a `cpal`
//! output callback pulls it through the steered resampler at the device's own rate ([`Speakers`]), its stream kept
//! playing by [`crate::native::output`].
//!
//! As measured `[C]`: a 50 ms target (the ring longer than twice it, so the resync can fire,
//! [`crate::native::resample`]) with the callback thread at real-time priority, raised by its first callback
//! (`ngfxe_host::placement::audio_thread`: time-critical on Windows; `NGFXE_PLACEMENT=off` leaves it) because cpal's
//! own `realtime` feature is off in this build. A resync trims a fill past twice the target back to it, counted apart
//! from overflow; a flush on pause and restore is not an underrun (a pause is silence, not starvation); a stream that
//! ended is opened again at the present device's rate and the ring flushed, not counted as underruns. The producer
//! drops and counts overflow. At full speed the phone is silent (its sound at three times the rate is noise and would
//! only overflow the ring): the driver holds the output as for a pause.
//!
//! A host whose machines are often too slow for a phone has its sound made longer in place of torn
//! ([`crate::native::stretch`]): from where the ring would have run dry on, and nothing is changed before.

use std::any::Any;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use cpal::{FromSample, SampleFormat, SizedSample};

use crate::native::SoundTo;
use crate::native::output::{Output, Outputs};
use crate::native::resample::{Heard, RING_MS, Steered, resync_excess};
use crate::native::stretch::Stretch;
use ngfxe_app_proto::protocol::AudioGap;
use ngfxe_app_proto::protocol::sound_ring::{
    Behind, Cover, DRAIN_CALM_US, DRAIN_SILENCE, FAINT, Hearing, KEY_HOLDOFF_SAMPLES, KEY_HOLDOFF_US, ONSET_QUIET,
    QUIET, STEADY_BAND_PCT, TARGET_MS, talk,
};

/// The phone's mixer rate.
pub(crate) const PCM_RATE: u32 = 16_000;
/// The ring's length, 16 kHz samples.
pub(crate) const RING_LEN: usize = (PCM_RATE * RING_MS / 1_000) as usize;
/// The fill the steer aims at, 16 kHz samples.
pub(crate) const TARGET: usize = (PCM_RATE * TARGET_MS / 1_000) as usize;

/// How the phone's sound gets on with other programs', for a host that is asked to give way to them: the core's own, over
/// every phone's output ([`crate::native::NativeCore::hush`], [`crate::native::NativeCore::sounding`]).
#[derive(Debug)]
pub(crate) struct Beside {
    /// The output plays silence; everything else goes on, the counters and the ring too.
    hushed: AtomicBool,
    /// When the phone last made a sound that is no silence, µs since `origin` (0: not yet), heard or hushed.
    loud_us: AtomicU64,
    origin: Instant,
}

impl Default for Beside {
    fn default() -> Beside {
        Beside {
            hushed: AtomicBool::new(false),
            loud_us: AtomicU64::new(0),
            origin: Instant::now(),
        }
    }
}

impl Beside {
    pub(crate) fn hush(&self, on: bool) {
        self.hushed.store(on, Relaxed);
    }

    fn us(&self, now: Instant) -> u64 {
        u64::try_from(now.duration_since(self.origin).as_micros())
            .unwrap_or(u64::MAX)
            .max(1)
    }

    fn loud(&self, now: Instant) {
        self.loud_us.store(self.us(now), Relaxed);
    }

    /// What of a buffer is heard: all of it, or, hushed, silence.
    fn leave(&self, out: &mut [Heard]) {
        if self.hushed.load(Relaxed) {
            out.fill([0.0; 2]);
        }
    }

    /// Whether it sounded within `last` before `now`.
    pub(crate) fn sounded(&self, now: Instant, last: Duration) -> bool {
        let at = self.loud_us.load(Relaxed);
        at != 0 && self.us(now).saturating_sub(at) <= u64::try_from(last.as_micros()).unwrap_or(u64::MAX)
    }
}

/// The audio path's counters and flags, shared lock-free by the producer, the callback and the window.
#[derive(Debug)]
pub(crate) struct AudioShared {
    /// Other programs' sound.
    pub(crate) beside: Arc<Beside>,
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
    /// Streams opened again after one that ended or stood still.
    pub(crate) rebuilds: AtomicU32,
    /// The number of the stream in use: a stream given up while it hung plays silence should it come back.
    pub(crate) stream: AtomicU32,
    /// No output device can be opened: the phone's sound is heard nowhere.
    pub(crate) silent: AtomicBool,
    /// The session is paused: the callback plays silence and does not count underruns.
    pub(crate) paused: AtomicBool,
    /// Drop what is queued at the next callback (a restore; a resume after a pause), up to [`Self::flush_to`].
    pub(crate) flush: AtomicBool,
    /// Where (in [`Self::written`]'s count) that flush ends: the sound put in after it is played.
    pub(crate) flush_to: AtomicU64,
    /// The sound that begins at [`Self::onset_at`] waits for the queue, calm or not ([`AudioSink::queue_next`]).
    pub(crate) queue_next: AtomicBool,
    /// The stream reported an error it does not go on from ([`goes_on`]): another is due.
    pub(crate) invalid: AtomicBool,
    /// The last error the output met, kept once the sound is back.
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
    /// What a key leaves queued of a held cushion, 16 kHz samples (`sound_ring::KEY_FLOOR_MS`: the target, or a
    /// run's own: [`key_cut`]).
    pub(crate) floor: AtomicU32,
    /// Adaptive (`sound_ring::ADAPTIVE_ARMED_MS`): calm from the start and after a flush, armed only by a slowdown.
    pub(crate) adaptive: AtomicBool,
    /// The samples the producer has put into the ring so far.
    pub(crate) written: AtomicU64,
    /// Where (in [`Self::written`]'s count) the last onset began: the callback drops the silence queued before it.
    pub(crate) onset_at: AtomicU64,
    /// The input samples since the last loud one (the producer's).
    pub(crate) since_loud: AtomicU64,
    /// The last key, µs since [`Self::origin`]: a key's own sound plays at once, never after a queue, and a key while a
    /// queued sound is held cuts the queue back to the target (the callback); 0: none yet.
    pub(crate) key_at_us: AtomicU64,
    /// Where (in [`Self::produced`]'s count) that key's interval ends, whatever the wall says ([`KEY_HOLDOFF_SAMPLES`]).
    pub(crate) key_to: AtomicU64,
    /// The samples the callbacks have taken out of the ring so far (a rebuilt stream goes on counting).
    pub(crate) read: AtomicU64,
    /// The onset the callbacks last acted on.
    pub(crate) onset_done: AtomicU64,
    /// The callback's goal is a queued sound's (the cushion held), for the producer's drain.
    pub(crate) held: AtomicBool,
    /// Since when the machine has kept up, µs since [`Self::origin`]: the callback's last run dry, resync's trim, stall
    /// or flush.
    pub(crate) steady_from_us: AtomicU64,
    /// Since when the machine counts as behind, µs since [`Self::origin`] (the callback's [`Behind`]; 0: it does not).
    pub(crate) behind_us: AtomicU64,
    /// The cushion let go in a long silence ([`DRAIN_CALM_US`]; the producer's): no onset queues until the callback
    /// finds the machine no longer keeping up and clears it.
    pub(crate) calm: AtomicBool,
    /// A silence's rest being let go now (the producer's; a loud sample ends it): the callback's goal follows the fill
    /// down as it plays, never under the target, and the cushion stays where it was left.
    pub(crate) draining: AtomicBool,
    /// A silence came since the last loud sample (the producer's [`Hearing`]): a run dry then is none inside a sound.
    pub(crate) rested: AtomicBool,
    /// A call is connected ([`AudioSink::talk`]).
    pub(crate) talk: AtomicBool,
    /// A call's rules hold (`sound_ring::talk`; the callback's): no onset queues and no silence is let go as it comes in.
    pub(crate) in_call: AtomicBool,
}

/// The gap records the callback keeps for a reader ([`AudioShared::gap_log`]).
pub(crate) const GAP_LOG: usize = 64;

/// Whether a stream goes on after an error of this kind: an overrun of the host's own buffer, or a real-time priority
/// refused. After any other kind it has ended or plays to a device no longer in use.
fn goes_on(kind: cpal::ErrorKind) -> bool {
    matches!(kind, cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied)
}

impl AudioShared {
    /// Why the sound is heard nowhere now; empty while an output is there.
    pub(crate) fn unheard(&self) -> String {
        if !self.silent.load(Relaxed) {
            return String::new();
        }
        self.last_error.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The output met this error.
    pub(crate) fn error(&self, why: String) {
        *self.last_error.lock().unwrap_or_else(PoisonError::into_inner) = why;
    }

    /// Stream `number` reported an error: another is due, unless it goes on or is no longer the one in use.
    fn reported(&self, number: u32, kind: cpal::ErrorKind, err: &str) {
        if self.stream.load(Relaxed) != number {
            return;
        }
        self.errors.fetch_add(1, Relaxed);
        self.error(format!("{kind:?}: {err}"));
        if !goes_on(kind) {
            self.invalid.store(true, Relaxed);
        }
    }

    /// The next callback drops what is queued up to `to` (in [`Self::written`]'s count).
    pub(crate) fn drop_to(&self, to: u64) {
        self.flush_to.store(to, Relaxed);
        self.flush.store(true, std::sync::atomic::Ordering::Release);
    }

    /// Whether `now` is within the last key's interval, by the wall or by the samples produced since.
    fn keyed(&self, now: Instant) -> bool {
        let key = self.key_at_us.load(Relaxed);
        self.produced.load(Relaxed) < self.key_to.load(Relaxed)
            || (key != 0 && self.us(now).saturating_sub(key) <= KEY_HOLDOFF_US)
    }

    /// `at` as the shared clock has it, µs since [`Self::origin`].
    fn us(&self, at: Instant) -> u64 {
        u64::try_from(at.saturating_duration_since(self.origin).as_micros()).unwrap_or(u64::MAX)
    }

    /// Since when the machine counts as behind, as the producer reads it.
    fn fell_behind(&self, behind: &Behind) {
        self.behind_us.store(behind.since().map_or(0, |at| at.max(1)), Relaxed);
    }

    /// The machine stopped keeping up at `at` (a run dry, a resync's trim, a stall, a flush): the queue armed again.
    fn unsteady(&self, at: Instant) {
        self.steady_from_us.store(self.us(at), Relaxed);
        self.calm.store(false, Relaxed);
    }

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
            beside: Arc::default(),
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
            stream: AtomicU32::new(0),
            silent: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            flush: AtomicBool::new(false),
            flush_to: AtomicU64::new(0),
            queue_next: AtomicBool::new(false),
            invalid: AtomicBool::new(false),
            last_error: Mutex::new(String::new()),
            gap_log: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU64::new(0))),
            gap_head: AtomicU32::new(0),
            origin: Instant::now(),
            queue: AtomicU32::new(0),
            floor: AtomicU32::new(TARGET as u32),
            adaptive: AtomicBool::new(false),
            written: AtomicU64::new(0),
            onset_at: AtomicU64::new(0),
            since_loud: AtomicU64::new(1 << 40),
            key_at_us: AtomicU64::new(0),
            key_to: AtomicU64::new(0),
            read: AtomicU64::new(0),
            onset_done: AtomicU64::new(0),
            held: AtomicBool::new(false),
            steady_from_us: AtomicU64::new(0),
            behind_us: AtomicU64::new(0),
            calm: AtomicBool::new(false),
            draining: AtomicBool::new(false),
            rested: AtomicBool::new(true),
            talk: AtomicBool::new(false),
            in_call: AtomicBool::new(false),
        }
    }
}

/// Longer than this from one callback to the next, the output stood still.
const STOOD: Duration = Duration::from_millis(100);

/// The producer's end: the session thread pushes the phone's PCM here.
pub(crate) struct AudioSink {
    producer: rtrb::Producer<[i16; 2]>,
    shared: Arc<AudioShared>,
    /// The frames of a push kept (all but a long silence's let go), reused.
    kept: Vec<[i16; 2]>,
    /// Count incoming samples even when the drain lets them go or the ring is full.
    key_left: usize,
    /// Tells a silence from a soft place in a sound that goes on.
    hearing: Hearing,
    /// A sound began with a sample above [`FAINT`] or the driver's word, and nothing in it was loud yet.
    faint: bool,
}

impl AudioSink {
    /// A key cuts the queue back to its target on the next callback.
    pub(crate) fn key(&mut self, now: u64) {
        let to = self.shared.produced.load(Relaxed) + KEY_HOLDOFF_SAMPLES as u64;
        self.shared.key_to.store(to, Relaxed);
        self.shared.key_at_us.store(now.max(1), Relaxed);
        self.key_left = KEY_HOLDOFF_SAMPLES;
    }

    /// Discard queued samples on the next callback.
    pub(crate) fn flush(&mut self) {
        self.shared.queue_next.store(false, Relaxed);
        self.shared.drop_to(self.shared.written.load(Relaxed));
        self.shared.key_to.store(0, Relaxed);
        self.key_left = 0;
        self.faint = false;
    }

    /// A sound begins with the samples pushed next, and waits for the queue as after a slowdown
    /// ([`crate::driver::host::Host::audio_queue_next`]), though the callback may still have a flush to do.
    pub(crate) fn queue_next(&mut self) {
        let s = &self.shared;
        self.hearing.loud();
        self.faint = true;
        s.since_loud.store(0, Relaxed);
        s.draining.store(false, Relaxed);
        s.calm.store(false, Relaxed);
        s.onset_at.store(s.written.load(Relaxed), Relaxed);
        s.queue_next.store(true, std::sync::atomic::Ordering::Release);
    }

    /// A call is connected from the samples pushed so far on, or none is.
    pub(crate) fn talk(&mut self, on: bool) {
        self.shared.talk.store(on, Relaxed);
    }

    /// Pushes samples: `pcm` the mean of the two channels, `side` half the left less the right for each, or empty for
    /// one channel ([`crate::driver::host::Host::pcm`]). What does not fit is dropped and counted (overflow).
    pub(crate) fn push(&mut self, pcm: &[i16], side: &[i16]) {
        let now = self.shared.us(Instant::now());
        self.push_at(now, pcm, side);
    }

    /// The same at `now`, µs since the shared clock's origin.
    fn push_at(&mut self, now: u64, pcm: &[i16], side: &[i16]) {
        if pcm.is_empty() {
            return;
        }
        self.shared.produced.fetch_add(pcm.len() as u64, Relaxed);
        let room = self.producer.slots().min(pcm.len());
        // the queue's onset: the first loud sample after a silence, or the first of a faint beginning, with no key just
        // before and the cushion not let go; where it begins, so the callback drops the silence queued before it
        let s = &self.shared;
        let written = s.written.load(Relaxed);
        let mut since = s.since_loud.load(Relaxed);
        let key = s.key_at_us.load(Relaxed);
        let keyed = key != 0 && now.saturating_sub(key) <= KEY_HOLDOFF_US;
        // the cushion's drain: past the silence kept whole, the machine keeping up and a queued sound's cushion held (or
        // let go already), nothing more of the silence while the ring holds more than its target
        let steady = now.saturating_sub(s.steady_from_us.load(Relaxed)) >= DRAIN_CALM_US;
        let held = s.held.load(Relaxed);
        let mut calm = s.calm.load(Relaxed);
        let in_call = s.in_call.load(Relaxed);
        let mut draining = s.draining.load(Relaxed) && !in_call;
        let behind = Some(s.behind_us.load(Relaxed)).filter(|&at| at != 0);
        let queued = s.queue.load(Relaxed) > 0;
        // the samples not yet played: an onset only where they are all silence (a rest inside a sound is no onset)
        let unread = written.saturating_sub(s.read.load(Relaxed));
        let key_left = self.key_left;
        self.key_left = key_left.saturating_sub(pcm.len());
        self.kept.clear();
        for (i, &v) in pcm[..room].iter().enumerate() {
            let at = self.kept.len() as u64;
            let half = side.get(i).copied().unwrap_or(0);
            let level = v.unsigned_abs().max(half.unsigned_abs());
            self.hearing.sample(level);
            let queues = since >= ONSET_QUIET && since >= unread + at && !keyed && i >= key_left && !calm && !in_call;
            if level >= QUIET {
                let rested = self.hearing.loud();
                if queues {
                    if rested || Behind::lately(behind, now) {
                        s.onset_at.store(written + at, Relaxed);
                    } else if queued && !held && steady {
                        // a soft place in a sound that goes on: it plays on, in step where the machine kept up
                        calm = true;
                        s.calm.store(true, Relaxed);
                    }
                }
                since = 0;
                self.faint = false;
                draining = false;
            } else if level > FAINT && self.hearing.rested() && queues && queued && !held {
                // a sound that begins faint: its beginning waits with the rest of it
                self.hearing.loud();
                s.onset_at.store(written + at, Relaxed);
                since = 0;
                self.faint = true;
                draining = false;
            } else {
                since += 1;
                // a sound with nothing loud in it yet is no silence
                let quiet = if self.faint {
                    since.min(self.hearing.silent())
                } else {
                    since
                };
                if quiet >= DRAIN_SILENCE && unread + at > TARGET as u64 && (calm || (held && steady)) && !in_call {
                    calm = true;
                    draining = true;
                    continue;
                }
            }
            self.kept.push([v.saturating_add(half), v.saturating_sub(half)]);
        }
        s.since_loud.store(since, Relaxed);
        if since < pcm.len() as u64 {
            s.beside.loud(Instant::now());
        }
        s.draining.store(draining, Relaxed);
        s.rested.store(self.hearing.rested(), Relaxed);
        let kept = self.kept.len();
        if kept < room {
            s.calm.store(true, Relaxed);
            s.flushed.fetch_add((room - kept) as u64, Relaxed);
        }
        if let Ok(chunk) = self.producer.write_chunk_uninit(kept) {
            let _ = chunk.fill_from_iter(self.kept.iter().copied());
        }
        s.written
            .store(written + kept as u64, std::sync::atomic::Ordering::Release);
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

/// The computer's audio: a `cpal` stream on the default device pulling from the ring.
struct Speakers {
    consumer: Arc<Mutex<rtrb::Consumer<[i16; 2]>>>,
    shared: Arc<AudioShared>,
    /// [`crate::native::Options::stretches_sound`].
    stretches: bool,
    to: SoundTo,
}

/// A ring, its producer's end and its output's end, the default device's stream being opened. A computer without a
/// device runs silent until it has one ([`crate::native::output`]). `beside`: what other programs' sound asks of it; `stretches`:
/// [`crate::native::Options::stretches_sound`]; `to`: another output than the default, or silence.
pub(crate) fn start(beside: Arc<Beside>, stretches: bool, to: SoundTo) -> (AudioSink, Output) {
    let (producer, consumer) = rtrb::RingBuffer::<[i16; 2]>::new(RING_LEN);
    let shared = Arc::new(AudioShared {
        beside,
        ..AudioShared::default()
    });
    let speakers = Speakers {
        consumer: Arc::new(Mutex::new(consumer)),
        shared: Arc::clone(&shared),
        stretches,
        to,
    };
    let sink = AudioSink {
        producer,
        shared: Arc::clone(&shared),
        kept: Vec::new(),
        key_left: 0,
        hearing: Hearing::default(),
        faint: false,
    };
    (sink, Output::start(Arc::new(speakers), shared, Instant::now()))
}

impl Outputs for Speakers {
    fn open(&self, number: u32) -> Result<Box<dyn Any>, String> {
        let host = cpal::default_host();
        let device = match &self.to {
            SoundTo::Default | SoundTo::Silence => host
                .default_output_device()
                .ok_or_else(|| "no default output device".to_owned())?,
            SoundTo::Named(name) => host
                .output_devices()
                .map_err(|e| format!("the audio system lists no outputs: {e}"))?
                .find(|d| crate::native::mic::name_of(d) == *name)
                .ok_or_else(|| format!("no output named {name}"))?,
        };
        let supported = device
            .default_output_config()
            .map_err(|e| format!("no default output config: {e}"))?;
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        self.shared.device_rate.store(config.sample_rate, Relaxed);
        let fill = filler(
            number,
            config.sample_rate,
            Arc::clone(&self.consumer),
            Arc::clone(&self.shared),
            self.stretches.then(Stretch::new),
        );
        let stream = match format {
            SampleFormat::F32 => build::<f32>(&device, config, number, fill, self)?,
            SampleFormat::I16 => build::<i16>(&device, config, number, fill, self)?,
            SampleFormat::U16 => build::<u16>(&device, config, number, fill, self)?,
            other => return Err(format!("unsupported sample format {other:?}")),
        };
        stream.play().map_err(|e| format!("cannot start the stream: {e}"))?;
        Ok(Box::new(stream))
    }
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    number: u32,
    mut fill: impl FnMut(&mut [Heard], Instant) + Send + 'static,
    speakers: &Speakers,
) -> Result<cpal::Stream, String> {
    let shared = &speakers.shared;
    let silent = speakers.to == SoundTo::Silence;
    let channels = usize::from(config.channels.max(1));
    let mut heard = vec![[0.0f32; 2]; 16_384];
    let errors = Arc::clone(shared);
    let beside = Arc::clone(&shared.beside);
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
                let frames = data.len() / channels;
                if heard.len() < frames {
                    heard.resize(frames, [0.0; 2]);
                }
                fill(&mut heard[..frames], Instant::now());
                beside.leave(&mut heard[..frames]);
                write(data, channels, &heard[..frames]);
                if silent {
                    data.fill(T::EQUILIBRIUM);
                }
            },
            move |err| errors.reported(number, err.kind(), &err.to_string()),
            None,
        )
        .map_err(|e| format!("cannot build the output stream: {e}"))
}

/// What stream `number`'s callback does, a buffer of frames at the device's `rate` at a time and when: the ring
/// pulled through a resampler of its own, by way of `stretch` where the sound is made longer in place of torn.
fn filler(
    number: u32,
    rate: u32,
    consumer: Arc<Mutex<rtrb::Consumer<[i16; 2]>>>,
    counters: Arc<AudioShared>,
    mut stretch: Option<Stretch>,
) -> impl FnMut(&mut [Heard], Instant) + Send + 'static {
    let mut resampler = Steered::new(PCM_RATE, rate, TARGET);
    let mut last: Option<Instant> = None;
    // a run dry not yet over: its first silent sample and its output frames of silence so far
    let mut gap: Option<(Instant, u64)> = None;
    let out_rate = u64::from(rate.max(1));
    // the queue's goal: the fill the ring primes to and steers toward (the target, or a queue's), and a queued onset
    // not playing yet (its wait logged, kind 13)
    let mut goal = TARGET;
    let mut onset_wait: Option<Instant> = None;
    // what stays queued past the target after a run dry; none while a queue is held
    let mut cover = Cover::default();
    // whether the machine fell behind lately, for the producer
    let mut behind = Behind::default();
    // the last key this callback acted on (`AudioShared::key_at_us`'s)
    let mut key_seen = 0u64;
    // a call's rules (`sound_ring::talk`): whether they hold, whether what plays is in a quiet, and how far the machine
    // fell behind
    let mut in_call = false;
    let mut still = talk::Still::default();
    let mut fell = talk::Fell::default();
    let stretches = stretch.is_some();
    move |out: &mut [Heard], now: Instant| {
        if counters.stream.load(Relaxed) != number {
            // given up, and another in use
            out.fill([0.0; 2]);
            return;
        }
        // the output stood still since its last callback, as one slow to start does after its first
        let mut stood = false;
        if let Some(prev) = last {
            let between = now.duration_since(prev);
            stood = between > STOOD;
            let us = u32::try_from(between.as_micros()).unwrap_or(u32::MAX);
            counters.gap_max_us.fetch_max(us, Relaxed);
            // the callbacks themselves stopped long enough to be heard while sound played
            if us > 50_000 && resampler.primed() {
                counters.gap(prev, u64::from(us), AudioGap::STALLED);
                counters.unsteady(now);
            }
        }
        last = Some(now);
        counters.callbacks.fetch_add(1, Relaxed);
        // the ring is shared with a rebuilt stream only while this one is being dropped: never wait for it
        let Ok(mut ring) = consumer.try_lock() else {
            out.fill([0.0; 2]);
            return;
        };
        // what the callbacks have read so far and the onset they last acted on (a rebuilt stream's go on)
        let mut read = counters.read.load(Relaxed);
        let mut onset_done = counters.onset_done.load(Relaxed);
        if counters.flush.swap(false, std::sync::atomic::Ordering::Acquire) {
            if let Some((at, frames)) = gap.take() {
                counters.gap(at, frames * 1_000_000 / out_rate, AudioGap::RAN_DRY);
            }
            let to = counters.flush_to.load(Relaxed).saturating_sub(read);
            let n = usize::try_from(to).unwrap_or(usize::MAX).min(ring.slots());
            if let Ok(c) = ring.read_chunk(n) {
                c.commit_all();
            }
            read += n as u64;
            goal = TARGET;
            cover = Cover::default();
            counters.flushed.fetch_add(n as u64, Relaxed);
            resampler.unprime();
            counters.unsteady(now);
            fell.rest(counters.produced.load(Relaxed));
            // adaptive: in step again after a pause or a restore, until a slowdown arms the queue
            if counters.adaptive.load(Relaxed) {
                counters.calm.store(true, Relaxed);
            }
        }

        if counters.paused.load(Relaxed) {
            counters.read.store(read, Relaxed);
            if let Some((at, frames)) = gap.take() {
                counters.gap(at, frames * 1_000_000 / out_rate, AudioGap::RAN_DRY);
            }
            out.fill([0.0; 2]);
            resampler.unprime();
            return;
        }
        // a key while a queued sound is held: the queue drops back to the target, so the key's own sound, or
        // the sound it stops (a melody, a ring), is heard at once; the skip is logged as a trim
        let key = counters.key_at_us.load(Relaxed);
        if key != key_seen {
            key_seen = key;
            still.pressed();
            // what a sound run dry again waits for is cut too, and what is queued of one made longer, the oldest first
            let mut held = (goal + cover.past() as usize).max(cover.again() as usize);
            if let Some(s) = stretch.as_mut().filter(|s| s.works()) {
                s.cut();
                held = held.max(ring.slots());
            }
            cover.at_once();
            if held > TARGET {
                let (n, keep) = key_cut(ring.slots(), held, counters.floor.load(Relaxed) as usize);
                if n > 0
                    && let Ok(c) = ring.read_chunk(n)
                {
                    c.commit_all();
                    read += n as u64;
                    counters.trims.fetch_add(1, Relaxed);
                    counters.trimmed.fetch_add(n as u64, Relaxed);
                    counters.gap(now, n as u64 * 1_000_000 / u64::from(PCM_RATE), AudioGap::TRIM);
                }
                goal = goal.min(keep);
                cover.keep((keep - goal) as f64);
            }
        }
        // an onset: the silence queued before it is dropped, and play resumes once the queue's samples are
        // queued (none while a queue is held: its cushion is there already)
        // the driver's word for one counts after a flush too, with nothing queued before it
        let told = counters.queue_next.swap(false, std::sync::atomic::Ordering::Acquire);
        if told {
            counters.calm.store(false, Relaxed);
        }
        let onset = counters.onset_at.load(Relaxed);
        let queue = counters.queue.load(Relaxed) as usize;
        if onset > onset_done || told {
            if queue > 0 && goal == TARGET && !in_call && (onset > read || told) {
                // a run dry still open was silence (nothing loud for 300 ms): nobody heard it
                gap = None;
                let n = usize::try_from(onset.saturating_sub(read))
                    .unwrap_or(0)
                    .min(ring.slots());
                if let Ok(c) = ring.read_chunk(n) {
                    c.commit_all();
                }
                read += n as u64;
                counters.flushed.fetch_add(n as u64, Relaxed);
                onset_wait = Some(now);
                goal = queue.max(TARGET);
                cover = Cover::default();
                resampler.unprime();
            }
            onset_done = onset;
        }
        if let Some(s) = &mut stretch {
            s.hurry(usize::try_from(still.before_tone()).unwrap_or(usize::MAX));
        }
        // while the sound is made longer the stretch keeps what is queued: no resync, no steer, no wait in a quiet
        let longer = stretch.as_ref().is_some_and(|s| resampler.primed() && s.works());
        // a call's rules (`sound_ring::talk`) from where it is connected until what it left is played; and in a quiet
        // of it, what is queued past the goal skipped, or a wait where the ring falls short
        let (at, came) = (counters.us(now), counters.produced.load(Relaxed));
        fell.look(at, came, in_call && still.quiet());
        let on = counters.talk.load(Relaxed) && queue > 0;
        // a sound made longer is whole without a cushion for what the machine falls behind
        let most = |fell: &talk::Fell| if stretches { 0 } else { fell.most() };
        let aims = |fell: &talk::Fell| talk::goal(queue as u32, counters.adaptive.load(Relaxed), most(fell)) as usize;
        if on && !in_call {
            in_call = true;
            fell.connects(at, came);
            // a quiet it is connected in
            let since = counters.since_loud.load(Relaxed);
            still = talk::Still::since(since.saturating_sub(ring.slots() as u64));
            cover = Cover::default();
            onset_wait = None;
            goal = aims(&fell);
            let before = ring.slots().saturating_sub(goal);
            if let Some(s) = stretch.as_mut().filter(|_| before > 0) {
                s.cut();
            }
            if let Ok(c) = ring.read_chunk(before) {
                c.commit_all();
            }
            read += before as u64;
            counters.flushed.fetch_add(before as u64, Relaxed);
        } else if in_call && !on && counters.since_loud.load(Relaxed) >= ring.slots() as u64 {
            in_call = false;
            goal = TARGET;
            resampler.set_target(goal);
            let left = ring.slots().saturating_sub(goal);
            if let Ok(c) = ring.read_chunk(left) {
                c.commit_all();
            }
            read += left as u64;
            counters.flushed.fetch_add(left as u64, Relaxed);
        }
        counters.in_call.store(in_call, Relaxed);
        if in_call {
            let aim = aims(&fell);
            if resampler.primed() {
                goal = aim;
            }
            if still.quiet() && !longer {
                let past = ring.slots().saturating_sub(aim);
                let mut skipped = 0;
                while skipped < past && ring.peek().is_ok_and(|&f| loudness(f) < QUIET) {
                    let _ = ring.pop();
                    skipped += 1;
                }
                read += skipped as u64;
                counters.flushed.fetch_add(skipped as u64, Relaxed);
                if ring.slots() + TARGET < aim {
                    goal = aim;
                    resampler.unprime();
                }
            }
            resampler.set_target(goal);
        }
        // sound that waited for an output standing still, past the goal, is late (the web worklet's rule after a gap in
        // rendering); while it played, the resync below judges it
        let late = ring.slots().saturating_sub(goal + cover.past() as usize);
        if stood
            && !in_call
            && !resampler.primed()
            && late > 0
            && let Ok(c) = ring.read_chunk(late)
        {
            c.commit_all();
            read += late as u64;
            counters.flushed.fetch_add(late as u64, Relaxed);
        }
        let fill = ring.slots();
        // the producer letting a silence's rest go: the goal follows the fill down as it plays (never a jump,
        // which would trim the sound still queued before the silence)
        let draining = counters.draining.load(Relaxed);
        if draining && !in_call {
            goal = goal.min(fill.max(TARGET));
            cover.keep(fill.saturating_sub(TARGET) as f64);
        }
        // a held cushion this short would have run dry at the target: the machine fell behind
        let cushion = goal > TARGET && resampler.primed() && !draining && !in_call;
        if cushion && fill + TARGET < goal {
            behind.short(counters.us(now));
            counters.fell_behind(&behind);
        }
        // a held cushion's fill out of its band: the machine fell behind, or is catching up (a pacing debt
        // paid back)
        let (low, high) = STEADY_BAND_PCT;
        if cushion && (fill * 100 < goal * low as usize || fill * 100 > goal * high as usize) {
            counters.unsteady(now);
        }
        let samples = |frames: u64| (frames * u64::from(PCM_RATE)) as f64 / out_rate as f64;
        if resampler.primed() {
            cover.plays(counters.us(now), fill as f64, samples(out.len() as u64));
        }
        let aim = goal + cover.past() as usize;
        let excess = if in_call {
            let late = queue + talk::samples(talk::LATE_MS) as usize;
            if resampler.primed() && fill > late {
                fill - goal
            } else {
                0
            }
        } else {
            resync_excess(fill, aim, resampler.primed() && !longer)
        };
        if excess > 0
            && let Ok(c) = ring.read_chunk(excess)
        {
            c.commit_all();
            read += excess as u64;
            counters.trims.fetch_add(1, Relaxed);
            counters.trimmed.fetch_add(excess as u64, Relaxed);
            counters.gap(now, excess as u64 * 1_000_000 / u64::from(PCM_RATE), AudioGap::TRIM);
            counters.unsteady(now);
        }
        let fill = ring.slots();
        let was_primed = resampler.primed();
        let before = ring.slots();
        // primed at the goal, or at what a sound run dry again waits for; past that nothing waits for the cover
        resampler.set_target(if was_primed {
            aim
        } else {
            goal.max(cover.again() as usize)
        });
        // a quiet is counted by the phone's own samples, as they leave the ring
        let mut taken = |f: [i16; 2]| still.sample(loudness(f));
        let done = if let Some(s) = &mut stretch {
            if !was_primed {
                s.clear();
            }
            let done = resampler.render(out, if longer { aim } else { fill }, || s.frame(&mut ring, &mut taken));
            if !longer && s.works() {
                // the cushion spent, as by a run dry, but nothing is missing
                goal = TARGET;
                cover = Cover::default();
                counters.unsteady(now);
            }
            done
        } else {
            resampler.render(out, fill, || ring.pop().ok().inspect(|&f| taken(f)))
        };
        read += (before - ring.slots()) as u64;
        if done.underrun {
            // the cushion spent: primed again at the target, no gap longer than without a queue, or at what the cover
            // says
            goal = TARGET;
            counters.unsteady(now);
            behind.ran_dry(counters.us(now));
            counters.fell_behind(&behind);
            // nothing holds a key's tone up
            let inside = !counters.rested.load(Relaxed) && !counters.keyed(now) && !(in_call && still.hurries());
            cover.runs_dry(counters.us(now), if inside { queue as f64 } else { 0.0 });
            counters.underrun_events.fetch_add(1, Relaxed);
            counters.underrun_samples.fetch_add(done.missing as u64, Relaxed);
            let missing = done.missing as u64;
            let start = now + Duration::from_micros((out.len() as u64).saturating_sub(missing) * 1_000_000 / out_rate);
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
                // inside a sound: what the machine makes up of it stays, but in a call
                if !counters.rested.load(Relaxed) && !in_call {
                    cover.ran_dry(counters.us(now), samples(*frames_silent), queue as f64);
                }
                gap = None;
            } else {
                *frames_silent += out.len() as u64;
            }
        }
        // the producer's drain sees whether a queued sound's cushion is held
        counters.held.store(goal > TARGET && !in_call, Relaxed);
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
    }
}

/// A frame's magnitude, of its two channels the larger.
fn loudness([l, r]: [i16; 2]) -> u16 {
    l.unsigned_abs().max(r.unsigned_abs())
}

/// A key while a queued sound's cushion is held (`goal` past the target, `fill` queued): the samples it drops and the
/// goal it leaves, the floor's worth kept (the target unless a run set more), never more than the cushion.
fn key_cut(fill: usize, goal: usize, floor: usize) -> (usize, usize) {
    let keep = floor.max(TARGET).min(goal);
    (fill.saturating_sub(keep), keep)
}

/// The frames on the device's channels: the first two are left and right, any other their mean, as is the one of a
/// device with one.
fn write<T: SizedSample + FromSample<f32>>(data: &mut [T], channels: usize, heard: &[Heard]) {
    for (frame, &[l, r]) in data.chunks_mut(channels).zip(heard) {
        let mean = f32::midpoint(l, r);
        for (c, s) in frame.iter_mut().enumerate() {
            *s = T::from_sample(match c {
                0 if channels > 1 => l,
                1 => r,
                _ => mean,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A phone's sound is known whether it is heard or hushed; silence is no sound, and a sound is over some time after.
    #[test]
    fn a_hushed_phone_is_silent_and_still_known_to_sound() {
        let beside = Arc::new(Beside::default());
        let (producer, _consumer) = rtrb::RingBuffer::<[i16; 2]>::new(RING_LEN);
        let mut sink = AudioSink {
            producer,
            shared: Arc::new(AudioShared {
                beside: Arc::clone(&beside),
                ..AudioShared::default()
            }),
            kept: Vec::new(),
            key_left: 0,
            hearing: Hearing::default(),
            faint: false,
        };
        let long = Duration::from_secs(60);
        assert!(!beside.sounded(Instant::now(), long));
        sink.push(&[0; 160], &[]);
        assert!(!beside.sounded(Instant::now(), long), "silence");
        beside.hush(true);
        sink.push(&[0, 9_000, 0], &[]);
        assert!(beside.sounded(Instant::now(), long));
        assert!(!beside.sounded(Instant::now() + long * 2, long), "over");
        let mut out = [[0.5f32; 2]; 3];
        beside.leave(&mut out);
        assert_eq!(out, [[0.0; 2]; 3]);
        beside.hush(false);
        out = [[0.5; 2]; 3];
        beside.leave(&mut out);
        assert_eq!(out, [[0.5; 2]; 3]);
    }

    #[test]
    fn a_late_key_sound_uses_its_place_in_the_input() {
        for (quiet, split, flush, queued) in [
            (1_600, 800, false, false),
            (4_799, 0, false, false),
            (4_800, 4_700, false, true),
            (4_800, 4_800, false, true),
            (1_600, 800, true, true),
        ] {
            let (producer, _consumer) = rtrb::RingBuffer::<[i16; 2]>::new(RING_LEN);
            let shared = Arc::new(AudioShared {
                origin: Instant::now().checked_sub(Duration::from_secs(2)).unwrap(),
                ..AudioShared::default()
            });
            let mut sink = AudioSink {
                producer,
                shared: Arc::clone(&shared),
                kept: Vec::new(),
                key_left: 0,
                hearing: Hearing::default(),
                faint: false,
            };
            // The wall clock has crossed the key interval before the phone hands over the sound.
            sink.key(1);
            sink.push(&vec![0; split], &[]);
            if flush {
                sink.flush();
            }
            let mut tail = vec![0; quiet - split];
            tail.push(900);
            sink.push(&tail, &[]);
            assert_eq!(shared.written.load(Relaxed), quiet as u64 + 1);
            let position = if queued { quiet as u64 } else { 0 };
            assert_eq!(shared.onset_at.load(Relaxed), position, "late key sound at {quiet}");
        }
    }

    /// The two channels go to the device's first two apart, their mean to any other and to a device with one; the same
    /// sample twice is every channel's.
    #[test]
    fn the_two_channels_reach_the_devices_own() {
        let heard = [[0.5f32, -0.25], [0.125, 0.125]];
        for (channels, want) in [
            (1, vec![0.125, 0.125]),
            (2, vec![0.5, -0.25, 0.125, 0.125]),
            (3, vec![0.5, -0.25, 0.125, 0.125, 0.125, 0.125]),
        ] {
            let mut data = vec![9.0f32; 2 * channels];
            write(&mut data, channels, &heard);
            assert_eq!(data, want, "{channels} channel(s)");
        }
    }

    /// A push of two channels is queued as left and right, and a sound in their difference alone is a sound.
    #[test]
    fn a_push_in_stereo_is_queued_as_left_and_right() {
        let (producer, mut consumer) = rtrb::RingBuffer::<[i16; 2]>::new(RING_LEN);
        let shared = Arc::new(AudioShared::default());
        let mut sink = AudioSink {
            producer,
            shared: Arc::clone(&shared),
            kept: Vec::new(),
            key_left: 0,
            hearing: Hearing::default(),
            faint: false,
        };
        sink.push(&[100, 0, 32_000, 7], &[20, 900, 32_000, 0]);
        sink.push(&[-5], &[]);
        let queued: Vec<[i16; 2]> = std::iter::from_fn(|| consumer.pop().ok()).collect();
        assert_eq!(queued, [[120, 80], [900, -900], [i16::MAX, 0], [7, 7], [-5, -5]]);
        assert_eq!(shared.since_loud.load(Relaxed), 2, "the third the last loud one");
    }

    /// A stream's callback: what it fills, and when it is called.
    type Callback = Box<dyn FnMut(&mut [Heard], Instant)>;

    /// A phone that makes sound without a pause and what an output does with it, 10 ms at a time on the test's own clock,
    /// through the ring and the callback.
    struct Rig {
        sink: AudioSink,
        consumer: Arc<Mutex<rtrb::Consumer<[i16; 2]>>>,
        /// The stream open now: its callback and the frames of 10 ms.
        stream: Option<(Callback, Vec<Heard>)>,
        now: Instant,
        /// The sound is made longer in place of torn.
        stretches: bool,
    }
    impl Rig {
        /// The queue before sound plays, milliseconds, and whether only a slowdown arms it. The phone is quiet at first.
        fn new(queue_ms: u32, adaptive: bool) -> Rig {
            let (producer, consumer) = rtrb::RingBuffer::<[i16; 2]>::new(RING_LEN);
            let shared = Arc::new(AudioShared::default());
            shared.queue.store(queue_ms * PCM_RATE / 1_000, Relaxed);
            shared.adaptive.store(adaptive, Relaxed);
            shared.calm.store(adaptive, Relaxed);
            let now = shared.origin;
            let mut sink = AudioSink {
                producer,
                shared,
                kept: Vec::new(),
                key_left: 0,
                hearing: Hearing::default(),
                faint: false,
            };
            sink.push(&[0; 6_400], &[]);
            Rig {
                sink,
                consumer: Arc::new(Mutex::new(consumer)),
                stream: None,
                now,
                stretches: false,
            }
        }
        /// Another stream in use, as [`crate::native::output`] opens one.
        fn open(&mut self, rate: u32) {
            let shared = self.sink.shared();
            let number = shared.stream.fetch_add(1, Relaxed) + 1;
            shared.drop_to(u64::MAX);
            let stretch = self.stretches.then(Stretch::new);
            let fill = filler(number, rate, Arc::clone(&self.consumer), Arc::clone(shared), stretch);
            self.stream = Some((Box::new(fill), vec![[0.0; 2]; rate as usize / 100]));
        }
        /// 10 ms of the phone's sound at this level, which the output takes or not: the loudest it plays.
        fn step(&mut self, level: i16, takes: bool) -> f32 {
            self.now += Duration::from_millis(10);
            self.sink.push(&[level; 160], &[]);
            match self.stream.as_mut() {
                Some((fill, out)) if takes => {
                    fill(out, self.now);
                    out.iter().flatten().copied().fold(0.0, f32::max)
                }
                _ => 0.0,
            }
        }
        /// `ms` of the phone's sound.
        fn pass(&mut self, ms: u32, takes: bool) {
            for _ in 0..ms / 10 {
                self.step(8_000, takes);
            }
        }
        /// How long after the phone makes a sound it is heard, milliseconds.
        fn delay(&mut self) -> u32 {
            for n in 1..500 {
                if self.step(16_000, true) > 0.4 {
                    self.pass(6_000, true);
                    return n * 10;
                }
            }
            panic!("not heard within 5 s");
        }
    }

    /// What is played after three loud seconds and before a key cuts the queue, then, seconds of loud sound later, before
    /// three loud seconds more, 24 ms a letter (`L` loud, `s` soft, `1` the softest there is, `0` silence, `x` silence
    /// with a stray sample, `d` 120 ms in which nothing comes), and how many sounds wait for their queue after the key.
    /// The rows of the driver's model's test and of the worklet's (`driver::census`, `audio-worklet.test.ts`).
    const SOFT_PLACES: [(&str, usize, &str, usize); 10] = [
        // a soft place plays on, however soft
        ("", 1, "ssssssssssssssss", 0),
        ("", 1, "1111111111111111", 0),
        // a silence is one, a stray sample in it or not, before a loud sound and before a soft beginning
        ("", 1, "0000000000000000", 1),
        ("", 1, "0000000x00000000", 1),
        ("", 1, "0000000000000000ssssssssssssssss", 1),
        // two run drys are a hiccup; three, or a held cushion short, and the machine fell behind: a soft place buys one
        ("", 1, "LLLLdLLLLdLLLLssssssssssssssss", 0),
        ("", 1, "LLLLdLLLLdLLLLLLLLLLdddLLLLLLLLLLssssssssssssssss", 1),
        ("dL", 1, "ssssssssssssssss", 1),
        // the sound after a later silence queues, but not where the machine had kept up: in step from the soft place on
        ("", 1, "ssssssssssssssssLLLL0000000000000000", 1),
        ("", 11, "ssssssssssssssssLLLL0000000000000000", 0),
    ];

    /// The samples of a letter of [`SOFT_PLACES`].
    fn letter(c: char) -> Vec<i16> {
        (0..384)
            .map(|i| match (c, i) {
                ('L', _) => [1_000, -1_000][i % 2],
                ('s', _) => [100, -100][i % 2],
                ('1', _) => [1, -1][i % 2],
                ('x', 200) => 65,
                _ => 0,
            })
            .collect()
    }

    /// A soft place in a sound that goes on makes no onset, unless the machine fell behind lately.
    #[test]
    fn a_soft_place_waits_for_no_queue_unless_the_machine_fell_behind() {
        for (before, seconds, between, waits) in SOFT_PLACES {
            let mut r = Rig::new(1_500, false);
            r.open(48_000);
            let (fill, _) = r.stream.as_mut().expect("open");
            let shared = Arc::clone(r.sink.shared());
            let second = "L".repeat(42);
            let (three, some) = (second.repeat(3), second.repeat(seconds));
            let script = ["0000000000000000", &three, before, "K", &some, between, &three].concat();
            let mut now = shared.origin;
            let mut gaps = 0;
            let mut out = vec![[0.0; 2]; 1_152];
            fill(&mut out, now);
            for c in script.chars() {
                match c {
                    'K' => {
                        r.sink.key(shared.us(now));
                        shared.gaps_since(&mut gaps);
                    }
                    'd' => {
                        for _ in 0..5 {
                            now += Duration::from_millis(24);
                            fill(&mut out, now);
                        }
                    }
                    _ => {
                        now += Duration::from_millis(24);
                        r.sink.push_at(shared.us(now), &letter(c), &[]);
                        fill(&mut out, now);
                    }
                }
            }
            let heard = shared.gaps_since(&mut gaps);
            let n = heard.iter().filter(|g| g.2 == AudioGap::QUEUE_WAIT).count();
            assert_eq!(n, waits, "{before}, {seconds} s, {between}: {heard:?}");
        }
    }

    /// A machine that stands still for a quarter of a second again and again in a loud sound, and makes it up at once:
    /// the first stop is heard, and then what was made up covers the others ([`Cover`]), but with the queue off. It goes
    /// at a key and, once nothing stops any more, by itself; a call holds as much by rules of its own, and goes on
    /// holding it. The rows of the driver's model's test and of the worklet's (`driver::census`,
    /// `audio-worklet.test.ts`).
    #[test]
    fn what_is_made_up_after_a_run_dry_covers_the_next() {
        for (queue, talk, heard) in [(1_500, false, 1), (400, false, 1), (1_500, true, 1), (0, false, 4)] {
            let what = format!("{queue} ms queued, a call: {talk}");
            let mut r = Rig::new(queue, false);
            r.open(48_000);
            r.sink.talk(talk);
            r.pass(4_000, true);
            let key = |r: &mut Rig| {
                let at = r.sink.shared().us(r.now);
                r.sink.key(at);
            };
            key(&mut r);
            let stops = |r: &mut Rig| {
                for ms in [250, 200, 200, 200] {
                    for _ in 0..ms / 10 {
                        r.now += Duration::from_millis(10);
                        let (fill, out) = r.stream.as_mut().expect("open");
                        fill(out, r.now);
                    }
                    r.sink.push(&vec![8_000; ms * 16], &[]);
                    r.pass(2_000, true);
                }
            };
            stops(&mut r);
            let dries = |r: &Rig| r.sink.shared().underrun_events.load(Relaxed);
            let left = |r: &Rig| r.sink.shared().fill.load(Relaxed) / 16;
            assert_eq!(dries(&r), heard, "{what}");
            let late = if heard == 1 { 180..=280 } else { 10..=100 };
            assert!(late.contains(&left(&r)), "{what}: {} ms", left(&r));
            // a key's sound isn't behind it
            key(&mut r);
            r.pass(10, true);
            assert!(left(&r) <= 60, "{what}: {} ms after a key", left(&r));
            // and a cover not needed any more is gone after a while
            stops(&mut r);
            r.pass(72_000, true);
            let ms = r.delay();
            assert!(ms <= if talk { 340 } else { 100 }, "{what}: {ms} ms at the end");
            assert_eq!(dries(&r), 2 * heard, "{what}");
        }
    }

    /// A sound made at a third of its time, 33 ms every 100 ms, stops less often than at the target alone (the
    /// worklet's rows) once the key's own interval is over, and a key's sound after it waits for the target's worth.
    #[test]
    fn a_sound_that_goes_on_running_dry_waits_for_more_at_a_time() {
        for (queue, talk, stops) in [
            (1_500, false, 9..=12),
            (100, false, 14..=17),
            (1_500, true, 17..=21),
            (0, false, 29..=33),
        ] {
            let what = format!("{queue} ms queued, a call: {talk}");
            let mut r = Rig::new(queue, false);
            r.open(48_000);
            r.sink.talk(talk);
            r.pass(4_000, true);
            let key = |r: &mut Rig| {
                let at = r.sink.shared().us(r.now);
                r.sink.key(at);
            };
            // `pcm` made, then 100 ms played: the loudest
            let slow = |r: &mut Rig, pcm: &[i16]| {
                r.sink.push(pcm, &[]);
                let mut loudest = 0.0f32;
                for _ in 0..10 {
                    r.now += Duration::from_millis(10);
                    let (fill, out) = r.stream.as_mut().expect("open");
                    fill(out, r.now);
                    loudest = out.iter().flatten().copied().fold(loudest, f32::max);
                }
                loudest
            };
            key(&mut r);
            let dries = |r: &Rig| r.sink.shared().underrun_events.load(Relaxed);
            let before = dries(&r);
            for _ in 0..60 {
                slow(&mut r, &[8_000; 533]);
            }
            let heard = dries(&r) - before;
            assert!(stops.contains(&heard), "{what}: {heard}");
            slow(&mut r, &[8_000; 533]);
            key(&mut r);
            assert!(
                slow(&mut r, &[16_000; 800]) > 0.4,
                "{what}: the key's sound isn't heard"
            );
            // the rest of it as well, though the ring ran dry again before it came
            assert!(slow(&mut r, &[16_000; 800]) > 0.4, "{what}: nor its rest");
        }
    }

    /// The words of a call as the output plays them, the machine at `pace` hundredths of real time: each 1.6 s with a
    /// quiet of 0.4 s after it, at a level of its own; from each of `stalls` (a step of 10 ms) on nothing comes for
    /// 500 ms, then all of it at once. How long after it was made each begins, the silence inside it and what of it is
    /// not played, milliseconds.
    fn words(r: &mut Rig, n: usize, pace: usize, stalls: &[usize]) -> Vec<[usize; 3]> {
        const WORD: usize = 25_600;
        const ROUND: usize = 32_000;
        let level = |word: usize| 3_000 + 1_100 * word;
        let mut made = vec![0; n];
        // the first and the last frame heard of each, and how many
        let mut heard = vec![[0_usize; 3]; n];
        let (mut sent, mut frame, mut before) = (0, 0, 0.0);
        for step in 0..n * 20_000 / pace + 300 {
            let stalled = stalls.iter().any(|&from| (from..from + 50).contains(&step));
            let due = if stalled {
                sent
            } else {
                (n * ROUND).min((step + 1) * 160 * pace / 100)
            };
            let mut pcm = Vec::new();
            for i in sent..due {
                let word = i / ROUND;
                if i % ROUND == 0 {
                    made[word] = frame;
                }
                let loud = i % ROUND < WORD;
                pcm.push(if loud { i16::try_from(level(word)).unwrap() } else { 0 });
            }
            sent = due;
            r.now += Duration::from_millis(10);
            r.sink.push(&pcm, &[]);
            let (fill, out) = r.stream.as_mut().expect("open");
            fill(out, r.now);
            for &[v, _] in out.iter() {
                // two alike: not the slope between a word and its quiet
                let steady = std::mem::replace(&mut before, v).to_bits() == v.to_bits();
                let v = f64::from(v) * 32_768.0;
                let word = (0..n).find(|&word| (v - level(word) as f64).abs() < 2.0);
                if let Some(word) = word.filter(|_| steady) {
                    let h = &mut heard[word];
                    if h[2] == 0 {
                        h[0] = frame;
                    }
                    (h[1], h[2]) = (frame, h[2] + 1);
                }
                frame += 1;
            }
        }
        let ms = |frames: usize| frames / 48;
        made.iter()
            .zip(&heard)
            .map(|(&made, &[first, last, count])| {
                [
                    ms(first.saturating_sub(made)),
                    ms(last + 1 - first - count),
                    ms((WORD * 3 * 995 / 1_000).saturating_sub(count)),
                ]
            })
            .collect()
    }

    /// `steps` of 10 ms played while `n` samples of `level` come in each: how many of them hold silence.
    fn slow(r: &mut Rig, steps: usize, n: usize, level: i16) -> usize {
        let silent = (0..steps).filter(|_| {
            r.now += Duration::from_millis(10);
            r.sink.push(&vec![level; n], &[]);
            let (fill, out) = r.stream.as_mut().expect("open");
            fill(out, r.now);
            out.iter().any(|f| f[0] == 0.0)
        });
        silent.count()
    }

    /// A call keeps rules of its own (`sound_ring::talk`; the worklet's rows are `audio-worklet.test.ts`'s): heard as
    /// late as the machine needs and no later, its words whole, and a tune after it queued as before it.
    #[test]
    fn a_calls_words_are_heard_whole_and_no_later_than_the_machine_needs() {
        let called = |queue_ms, adaptive| {
            let mut r = Rig::new(queue_ms, adaptive);
            r.open(48_000);
            r.sink.talk(true);
            r
        };
        for (queue_ms, adaptive, late) in [
            (1_500, false, 280..340),
            (400, false, 280..340),
            (1_500, true, 40..90),
            (0, false, 40..90),
        ] {
            let heard = words(&mut called(queue_ms, adaptive), 5, 100, &[]);
            for w in &heard[1..] {
                assert!(late.contains(&w[0]), "{queue_ms} {adaptive}: {heard:?}");
                assert!(w[1] < 2 && w[2] < 2, "{queue_ms} {adaptive}: {heard:?}");
            }
        }
        let stalled = words(&mut called(1_500, false), 9, 100, &[480, 1_480]);
        assert_eq!(stalled.iter().filter(|w| w[1] > 1).count(), 1, "once: {stalled:?}");
        // the first word begins softly, with the output
        assert!(stalled.iter().all(|w| w[2] < 4), "nothing dropped: {stalled:?}");
        assert!(
            (500..620).contains(&stalled[8][0]),
            "as much as that stall: {stalled:?}"
        );
        let late = words(&mut called(1_500, false), 14, 80, &[]);
        assert!(
            late[4..].iter().all(|w| w[1] < 2 && w[2] < 2),
            "in the quiets: {late:?}"
        );
        assert!(late.iter().all(|w| w[0] < 1_310), "no later than a second: {late:?}");

        // a key's tone is heard at once, in the middle of a word
        let mut r = called(1_500, false);
        let _ = words(&mut r, 3, 100, &[]);
        r.pass(1_000, true);
        let at = r.sink.shared().us(r.now);
        r.sink.key(at);
        let tone = r.delay();
        assert!(tone <= 70, "{tone} ms");
        // also after the phone's silence before it; a longer one is a quiet that waits
        for (quiet, at_once) in [(40, true), (100, false)] {
            let at = r.sink.shared().us(r.now);
            r.sink.key(at);
            for _ in 0..quiet {
                r.step(0, true);
            }
            let tone = r.delay();
            assert_eq!(tone <= 70, at_once, "{tone} ms after {quiet}");
        }

        // the quiet a call is connected in sets the ring right: a stop in the first word isn't heard
        let mut r = called(1_500, false);
        for _ in 0..50 {
            r.step(0, true);
        }
        r.pass(500, true);
        assert_eq!(slow(&mut r, 25, 0, 8_000), 0, "in the first word");

        // a last sound is whole on a slow machine though the call ends in it, and nothing of it stays queued
        let mut r = called(1_500, false);
        let _ = words(&mut r, 6, 80, &[]);
        let _ = slow(&mut r, 50, 128, 0);
        let _ = slow(&mut r, 120, 128, 8_000);
        r.sink.talk(false);
        assert_eq!(slow(&mut r, 80, 128, 8_000), 0, "after the call");
        for _ in 0..200 {
            r.step(0, true);
        }
        let left = r.sink.shared().fill.load(Relaxed) as usize;
        assert!(left < 2 * TARGET, "{left} left");

        let mut r = called(1_500, false);
        let _ = words(&mut r, 3, 100, &[]);
        r.sink.talk(false);
        for _ in 0..100 {
            r.step(0, true);
        }
        let waits = (1..300).find(|_| r.step(8_000, true) > 0.1).expect("heard");
        assert!((140..160).contains(&waits), "a tune waits its queue: {waits}0 ms");
    }

    /// A call on a machine that never keeps up, its sound made longer in place of torn: the words are whole, and heard
    /// sooner than where each quiet waits for as much as the machine falls behind; a stall is heard for less long. A key's
    /// tone comes as soon as without that, in a call or out of one. On a machine that keeps up the call's own rules hold.
    #[test]
    fn a_slow_machines_call_is_whole_without_a_wait_where_its_sound_is_made_longer() {
        for (queue_ms, adaptive) in [(1_500, false), (1_500, true), (0, false)] {
            let plays = |stretches, talks| {
                let mut r = Rig::new(queue_ms, adaptive);
                r.stretches = stretches;
                r.open(48_000);
                r.sink.talk(talks);
                r
            };
            // the silence inside a word: none, but where half of the sound is missing a little at its end
            for (pace, silent) in [(50, 15), (80, 0)] {
                let heard = words(&mut plays(true, true), 7, pace, &[]);
                assert!(
                    heard.iter().all(|w| w[1] <= silent && w[2] < 2),
                    "{queue_ms} {adaptive} {pace}: {heard:?}"
                );
                // the first waits as the call begins
                assert!(
                    heard[1..].iter().all(|w| w[0] <= 130),
                    "{queue_ms} {adaptive} {pace}: {heard:?}"
                );
                for (talks, silence) in [(true, 100), (true, 320), (true, 800), (false, 320)] {
                    let tone = |stretches| key_after_a_word(&mut plays(stretches, talks), pace, silence);
                    let (longer, torn) = (tone(true), tone(false));
                    // an empty ring plays once its target is made
                    assert!(
                        longer <= torn.max(50 * 100 / pace),
                        "{queue_ms} {adaptive} {pace} {talks} {silence}: {longer} {torn}"
                    );
                }
            }
            let stalled = |stretches| words(&mut plays(stretches, true), 9, 100, &[480, 1_480]);
            let (longer, torn) = (stalled(true), stalled(false));
            let silent = |heard: &[[usize; 3]]| heard.iter().map(|w| w[1]).max();
            assert!(
                silent(&longer) < silent(&torn),
                "{queue_ms} {adaptive}: {longer:?} {torn:?}"
            );
            assert_eq!(
                words(&mut plays(true, true), 5, 100, &[]),
                words(&mut plays(false, true), 5, 100, &[]),
                "{queue_ms} {adaptive}: a machine that keeps up"
            );
        }
    }

    /// Two words, a key inside the third, `silence` ms of the phone's own and then the key's tone, the machine at `pace`
    /// hundredths of real time: how long after it was made the tone is heard, milliseconds.
    fn key_after_a_word(r: &mut Rig, pace: usize, silence: usize) -> usize {
        let n = 160 * pace / 100;
        let _ = words(r, 2, pace, &[]);
        let _ = slow(r, 80, n, 8_000);
        let at = r.sink.shared().us(r.now);
        r.sink.key(at);
        let _ = slow(r, silence * 10 / pace, n, 0);
        let waits = (1..500).find(|_| {
            r.now += Duration::from_millis(10);
            r.sink.push(&vec![20_000; n], &[]);
            let (fill, out) = r.stream.as_mut().expect("open");
            fill(out, r.now);
            out.iter().any(|f| f[0] > 0.5)
        });
        waits.expect("heard") * 10
    }

    /// The rates a stream opens at, the one after it at another.
    const RATES: [(u32, u32); 2] = [(48_000, 44_100), (44_100, 48_000)];

    /// An output that starts late, at once or after a first buffer, takes the sound up at its usual delay and keeps it:
    /// what waited is dropped, whether it fits in the ring or not.
    #[test]
    fn a_late_output_leaves_no_delay_behind() {
        for (rate, _) in RATES {
            for (queue_ms, adaptive) in [(0, false), (1_500, true)] {
                for late in [0, 1_000, 1_700, 8_000] {
                    for first_buffer in [0, 10] {
                        let mut r = Rig::new(queue_ms, adaptive);
                        r.open(rate);
                        r.pass(first_buffer, true);
                        r.pass(late, false);
                        r.pass(200, true);
                        for when in ["at the start", "six seconds later"] {
                            let ms = r.delay();
                            assert!(
                                ms <= 70,
                                "{ms} ms {when}: {late} late, {first_buffer} first, queue {queue_ms}"
                            );
                        }
                    }
                }
            }
        }
    }

    /// The same for a stream opened after one that stopped, or after a time without any device.
    #[test]
    fn a_reopened_output_leaves_no_delay_behind() {
        for (rate, next) in RATES {
            for (queue_ms, adaptive) in [(0, false), (1_500, true)] {
                for (without, late) in [(0, 0), (1_000, 0), (1_000, 1_700), (20_000, 0), (20_000, 1_700)] {
                    let mut r = Rig::new(queue_ms, adaptive);
                    r.open(rate);
                    r.pass(3_000, true);
                    r.pass(without, false);
                    r.open(next);
                    r.pass(late, false);
                    r.pass(200, true);
                    for when in ["at the start", "six seconds later"] {
                        let ms = r.delay();
                        assert!(
                            ms <= 70,
                            "{ms} ms {when}: {without} without, {late} late, queue {queue_ms}"
                        );
                    }
                }
            }
        }
    }

    /// A queue the person set is the usual delay of a sound that waits for it; an output that stands still after its first
    /// buffer adds nothing to it.
    #[test]
    fn a_late_output_adds_nothing_to_a_queue() {
        for late in [0, 1_000, 1_700, 2_900, 8_000] {
            let mut r = Rig::new(1_500, false);
            r.open(48_000);
            r.pass(10, true);
            for _ in 0..40 {
                r.step(0, false);
            }
            r.pass(late, false);
            r.pass(3_000, true);
            let ms = r.delay();
            assert!((1_480..=1_530).contains(&ms), "{ms} ms: {late} late");
        }
    }

    /// Every kind of error the library has asks for another stream, but the two a stream goes on from; one from a stream
    /// given up says nothing about the one in use.
    #[test]
    fn an_error_of_any_kind_asks_for_another_stream() {
        use cpal::ErrorKind as K;
        for kind in [
            K::DeviceBusy,
            K::DeviceChanged,
            K::DeviceNotAvailable,
            K::HostUnavailable,
            K::InvalidInput,
            K::PermissionDenied,
            K::RealtimeDenied,
            K::ResourceExhausted,
            K::StreamInvalidated,
            K::UnsupportedConfig,
            K::UnsupportedOperation,
            K::Xrun,
            K::BackendError,
            K::Other,
        ] {
            let s = AudioShared::default();
            s.stream.store(3, Relaxed);
            s.reported(2, kind, "gone");
            assert!(
                !s.invalid.load(Relaxed) && s.last_error.lock().unwrap().is_empty(),
                "{kind:?} of an older stream"
            );
            s.reported(3, kind, "gone");
            assert_eq!(
                s.invalid.load(Relaxed),
                !matches!(kind, K::Xrun | K::RealtimeDenied),
                "{kind:?}"
            );
            assert_eq!(*s.last_error.lock().unwrap(), format!("{kind:?}: gone"));
        }
    }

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
        let (producer, _consumer) = rtrb::RingBuffer::<[i16; 2]>::new(RING_LEN);
        let shared = Arc::new(AudioShared::default());
        let mut sink = AudioSink {
            producer,
            shared: Arc::clone(&shared),
            kept: Vec::new(),
            key_left: 0,
            hearing: Hearing::default(),
            faint: false,
        };
        sink.push(&[0; 5_000], &[]);
        sink.push(&[0, 0, 900, 900], &[]);
        assert_eq!(shared.onset_at.load(Relaxed), 5_002, "the loud sample's place");
        assert_eq!(shared.written.load(Relaxed), 5_004);
        // a loud stretch is one onset; a short silence makes none
        sink.push(&[0; 1_000], &[]);
        sink.push(&[900], &[]);
        assert_eq!(shared.onset_at.load(Relaxed), 5_002);
        // after a silence again, but a key just now: none
        sink.push(&[0; 5_000], &[]);
        let now = u64::try_from(shared.origin.elapsed().as_micros()).unwrap_or(0);
        shared.key_at_us.store(now.max(1), Relaxed);
        sink.push(&[900], &[]);
        assert_eq!(shared.onset_at.load(Relaxed), 5_002, "a key's own sound");
        // a rest inside a sound not yet played (loud samples still queued): none
        shared.key_at_us.store(0, Relaxed);
        sink.push(&[0; 5_000], &[]);
        sink.push(&[900], &[]);
        assert_eq!(shared.onset_at.load(Relaxed), 5_002, "a rest inside a sound");
        // once all of it has played, a sound after a silence is one
        shared.read.store(shared.written.load(Relaxed), Relaxed);
        sink.push(&[0; 5_000], &[]);
        sink.push(&[900], &[]);
        assert_eq!(shared.onset_at.load(Relaxed), shared.written.load(Relaxed) - 1);
        // a ring that cannot take it all: what fit counted, the rest overflow
        let room = RING_LEN as u64 - shared.written.load(Relaxed);
        sink.push(&vec![0; usize::try_from(room).unwrap_or(0) + 10], &[]);
        assert_eq!(shared.written.load(Relaxed), RING_LEN as u64);
        assert_eq!(shared.overflow.load(Relaxed), 10);
    }

    /// The cushion's drain: with a queued sound's cushion held and the machine keeping up, a silence past its first
    /// second is not written while the ring holds more than its target; the callback is told, and no onset queues
    /// until the callback's next run dry or trim arms the queue again.
    #[test]
    fn a_long_silence_lets_the_cushion_go_once_the_machine_keeps_up() {
        let (producer, _consumer) = rtrb::RingBuffer::<[i16; 2]>::new(RING_LEN);
        // the machine kept up since the origin, twenty seconds back
        let origin = Instant::now()
            .checked_sub(Duration::from_secs(20))
            .expect("twenty seconds back");
        let shared = Arc::new(AudioShared {
            origin,
            ..AudioShared::default()
        });
        let mut sink = AudioSink {
            producer,
            shared: Arc::clone(&shared),
            kept: Vec::new(),
            key_left: 0,
            hearing: Hearing::default(),
            faint: false,
        };
        sink.push(&[0; 5_000], &[]);
        sink.push(&[900; 100], &[]);
        assert_eq!(shared.onset_at.load(Relaxed), 5_000, "a queued sound");
        // the callback holds its cushion: two seconds of silence, its first second written, the rest not
        shared.held.store(true, Relaxed);
        sink.push(&vec![0; 32_000], &[]);
        assert_eq!(
            shared.written.load(Relaxed),
            5_100 + 15_999,
            "the silence's first second kept"
        );
        assert_eq!(shared.flushed.load(Relaxed), 16_001);
        assert!(
            shared.calm.load(Relaxed) && shared.draining.load(Relaxed),
            "the callback told"
        );
        // The next input interval falls entirely inside silence let go by the producer.
        sink.key(1);
        let written = shared.written.load(Relaxed);
        sink.push(&vec![0; KEY_HOLDOFF_SAMPLES], &[]);
        assert_eq!(shared.written.load(Relaxed), written);
        assert_eq!(sink.key_left, 0, "the key interval expires in drained silence");
        // calm: a sound after the silence plays at once, no onset; the drain over
        sink.push(&[900], &[]);
        assert_eq!(shared.onset_at.load(Relaxed), 5_000, "no queue while calm");
        assert!(!shared.draining.load(Relaxed), "a sound ends the drain");
        // a run dry (the callback's) arms the queue again: the next sound after a silence is an onset
        shared.unsteady(Instant::now());
        assert!(!shared.calm.load(Relaxed));
        shared.read.store(shared.written.load(Relaxed), Relaxed);
        sink.push(&[0; 5_000], &[]);
        sink.push(&[900], &[]);
        assert_eq!(
            shared.onset_at.load(Relaxed),
            shared.written.load(Relaxed) - 1,
            "queued again"
        );
    }

    /// Adaptive: calm from the start, so a sound after a silence makes no onset (it plays at once, in step) until the
    /// callback's first run dry, trim or stall arms the queue.
    #[test]
    fn an_adaptive_queue_makes_no_onset_until_a_slowdown_arms_it() {
        let (producer, _consumer) = rtrb::RingBuffer::<[i16; 2]>::new(RING_LEN);
        let shared = Arc::new(AudioShared::default());
        shared.adaptive.store(true, Relaxed);
        shared.calm.store(true, Relaxed);
        let mut sink = AudioSink {
            producer,
            shared: Arc::clone(&shared),
            kept: Vec::new(),
            key_left: 0,
            hearing: Hearing::default(),
            faint: false,
        };
        sink.push(&[0; 5_000], &[]);
        sink.push(&[900], &[]);
        assert_eq!(shared.onset_at.load(Relaxed), 0, "in step: no onset");
        // a run dry (the callback's) arms the queue: the next sound after a silence is an onset
        shared.unsteady(Instant::now());
        shared.read.store(shared.written.load(Relaxed), Relaxed);
        sink.push(&[0; 5_000], &[]);
        sink.push(&[900], &[]);
        assert_eq!(
            shared.onset_at.load(Relaxed),
            shared.written.load(Relaxed) - 1,
            "armed: an onset"
        );
    }

    /// A sound that begins faint waits for the queue with its beginning, but for a key's own; one with nothing loud in it is
    /// kept whole, however long the machine has kept up.
    #[test]
    fn a_sound_that_begins_faint_waits_with_its_beginning() {
        for (keyed, waits) in [(false, 1_500), (true, 50)] {
            let mut r = Rig::new(1_500, false);
            r.open(16_000);
            for _ in 0..50 {
                r.step(0, true);
            }
            if keyed {
                let now = r.sink.shared().us(r.now);
                r.sink.key(now);
            }
            let mut heard = Vec::new();
            for n in 0..250 {
                heard.push(r.step(if n < 10 { 100 } else { 8_000 }, true));
            }
            let from = |over: f32| heard.iter().position(|&v| v > over).expect("heard") * 10;
            assert!(from(0.002).abs_diff(waits) <= 20, "keyed {keyed}: {} ms", from(0.002));
            assert!(
                (from(0.1) - from(0.002)).abs_diff(100) <= 10,
                "keyed {keyed}: {heard:?}"
            );
        }
        let mut r = Rig::new(1_500, false);
        r.open(16_000);
        for _ in 0..1_200 {
            r.step(0, true);
        }
        let mut played = 0;
        for n in 0..600 {
            played += usize::from(r.step(if n < 400 { 100 } else { 0 }, true) > 0.002);
        }
        assert!(played.abs_diff(400) <= 4, "{played} times 10 ms of 4 s");
    }

    /// A sound just after a flush, the callback not come yet: none of it is dropped, its faint beginning neither, and all of
    /// it waits for the queue only where the driver said so ([`AudioSink::queue_next`]).
    #[test]
    fn a_sound_right_after_a_flush_is_whole_and_waits_for_the_queue_where_it_is_told_to() {
        for (told, waits) in [(false, 50), (true, 1_500)] {
            let mut r = Rig::new(1_500, true);
            r.open(16_000);
            for _ in 0..50 {
                r.step(0, true);
            }
            r.sink.flush();
            if told {
                r.sink.queue_next();
            }
            let from = r.sink.shared().written.load(Relaxed);
            r.sink.push(&[100; 160], &[]);
            let mut heard = Vec::new();
            for _ in 0..200 {
                heard.push(r.step(8_000, true));
            }
            let after = |level: f32| heard.iter().position(|&h| h > level).expect("heard") * 10;
            let (faint, loud) = (after(0.001), after(0.2));
            assert!(faint.abs_diff(waits) <= 20, "told {told}: heard after {faint} ms");
            assert!(
                (faint..=faint + 20).contains(&loud),
                "told {told}: loud after {loud} ms"
            );
            assert_eq!(
                r.sink.shared().flush_to.load(Relaxed),
                from,
                "the sound's beginning kept"
            );
            assert_eq!(r.sink.shared().trimmed.load(Relaxed), 0);
        }
    }

    /// Even with the queue armed by a slowdown, a response in the key's input interval plays in step.
    #[test]
    fn a_late_key_response_stays_immediate_when_the_queue_arms() {
        let (producer, _consumer) = rtrb::RingBuffer::<[i16; 2]>::new(RING_LEN);
        let shared = Arc::new(AudioShared {
            origin: Instant::now().checked_sub(Duration::from_secs(2)).unwrap(),
            ..AudioShared::default()
        });
        shared.adaptive.store(true, Relaxed);
        shared.calm.store(true, Relaxed);
        let mut sink = AudioSink {
            producer,
            shared: Arc::clone(&shared),
            kept: Vec::new(),
            key_left: 0,
            hearing: Hearing::default(),
            faint: false,
        };
        sink.key(1);
        sink.push(&[0; 1_600], &[]);
        shared.unsteady(Instant::now());
        shared.read.store(shared.written.load(Relaxed), Relaxed);
        sink.push(&[900], &[]);
        assert!(!shared.calm.load(Relaxed));
        assert_eq!(shared.onset_at.load(Relaxed), 0);
        shared.read.store(shared.written.load(Relaxed), Relaxed);
        sink.push(&[0; 5_000], &[]);
        sink.push(&[900], &[]);
        assert_eq!(shared.onset_at.load(Relaxed), shared.written.load(Relaxed) - 1);
    }

    /// A key's cut keeps the floor's worth of a held cushion (the target by default), never more than the cushion,
    /// and leaves the goal there.
    /// `seconds` of a tone through the ring and the callback, a queue held as `queue_ms` says, `made` giving the 10 ms
    /// steps' worth of sound made in each step: what is heard, and the counters.
    fn tone_heard(stretches: bool, queue_ms: u32, seconds: usize, made: impl Fn(usize) -> usize) -> (Vec<Heard>, Rig) {
        let mut rig = Rig::new(queue_ms, false);
        rig.stretches = stretches;
        rig.open(48_000);
        let (mut heard, mut at) = (Vec::new(), 0usize);
        for step in 0..seconds * 100 {
            for _ in 0..made(step) {
                let pcm: Vec<i16> = (at..at + 160)
                    .map(|i| ((i as f64 * 0.1728).sin() * 9_000.0) as i16)
                    .collect();
                at += 160;
                let us = u64::try_from(rig.now.duration_since(rig.sink.shared().origin).as_micros()).unwrap();
                rig.sink.push_at(us, &pcm, &[]);
            }
            if step == 700 {
                rig.sink.flush();
            }
            rig.now += Duration::from_millis(10);
            let (fill, out) = rig.stream.as_mut().expect("a stream");
            fill(out, rig.now);
            heard.extend_from_slice(out);
        }
        (heard, rig)
    }

    /// On a machine that keeps up a host that has its sound made longer hears the very samples another does: late steps
    /// made up at once, a trim, a held queue and a flush among them.
    #[test]
    fn nothing_is_changed_where_the_ring_never_runs_dry() {
        // two steps late and made up for, now and then, and once a burst that is trimmed
        let made = |step: usize| match step % 37 {
            11 | 12 => 0,
            13 => 3,
            _ if step == 400 => 9,
            _ => 1,
        };
        for queue_ms in [0, 500] {
            let (plain, a) = tone_heard(false, queue_ms, 12, made);
            let (whole, b) = tone_heard(true, queue_ms, 12, made);
            assert!(plain == whole, "a queue of {queue_ms} ms: not the same samples");
            for rig in [&a, &b] {
                let s = rig.sink.shared();
                assert_eq!(s.underrun_events.load(Relaxed), 0, "run dry");
                assert!(queue_ms > 0 || s.trims.load(Relaxed) > 0, "no trim");
            }
        }
    }

    /// A machine at 60 % of full speed: torn without the stretch, whole with it, whatever queue was held at first; and once
    /// it keeps up no more is queued than ever.
    #[test]
    fn a_slow_machines_sound_is_whole() {
        let made = |step: usize| if step < 600 { usize::from(step % 5 < 3) } else { 1 };
        for queue_ms in [0, 500] {
            let (_, torn) = tone_heard(false, queue_ms, 14, made);
            assert!(torn.sink.shared().underrun_events.load(Relaxed) > 2, "never torn");
            let (whole, rig) = tone_heard(true, queue_ms, 14, made);
            let s = rig.sink.shared();
            assert_eq!(s.underrun_events.load(Relaxed), 0, "run dry");
            // from the first second, the queue filled by then, to the flush: no place as long as 5 ms is silent
            let still = whole[48_000 * 3 / 2..48_000 * 6]
                .chunks(240)
                .filter(|c| c.iter().all(|f| f[0].abs() < 0.02))
                .count();
            assert_eq!(still, 0, "a queue of {queue_ms} ms: silent places");
            assert!(
                s.fill.load(Relaxed) as usize <= 2 * TARGET,
                "{} queued",
                s.fill.load(Relaxed)
            );
        }
    }

    #[test]
    fn a_key_cuts_a_held_cushion_back_to_its_floor() {
        // the default: the target, the key's sound at once
        assert_eq!(key_cut(24_000, 24_000, TARGET), (24_000 - TARGET, TARGET));
        // a run's 250 ms: 4,000 samples kept, the goal there
        assert_eq!(key_cut(24_000, 24_000, 4_000), (20_000, 4_000));
        // never more than the cushion held, nor under the target
        assert_eq!(key_cut(2_000, 3_000, 4_000), (0, 3_000));
        assert_eq!(key_cut(24_000, 24_000, 0), (24_000 - TARGET, TARGET));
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
