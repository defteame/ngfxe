// SPDX-License-Identifier: MPL-2.0

//! The sound's ring before the speakers, by every host's rules: the fill it aims at, and the queue (a sound after a
//! silence plays once the queue's length of it is queued, never right after a key; its cushion let go in a long
//! silence once the machine keeps up). The desktop's output keeps them
//! (`ngfxe-app-driver`'s `native::audio` and `native::resample`); the browser's worklet is their twin (`@ngfxe/core`'s
//! `audio-worklet.ts` and `audio-ring.ts`, via `gen ts`'s `SOUND_RING` and `AUDIO_QUEUES`); the driver's census models
//! them. What a listener hears of the ring is an [`AudioGap`](super::AudioGap) of a kind (`GAP_KINDS`).
//!
//! The worklet reports to the web core on its port ([`report`]) at the places written here (`WORKLET_REPORT`,
//! `WORKLET_COUNTER`), and the core tells one put in place of another where its ring stands ([`carry`],
//! `WORKLET_CARRY`).

/// The phone's mixer rate, the ring's input, Hz.
pub const RATE: u32 = 16_000;
/// The fill the ring aims at, milliseconds of 16 kHz sound (measured `[C]`: a 30 ms target left 0.1 ms of margin under
/// load; `native::resample`).
pub const TARGET_MS: u32 = 50;
/// A sample under this is silence for the queue's onsets (of 32,768: -42 dBFS), so a stray low sample in a call's setup
/// does not hold off the onset after it.
pub const QUIET: u16 = 256;
/// The silence before a loud sample that makes it an onset, 16 kHz samples (300 ms).
pub const ONSET_QUIET: u64 = 4_800;
/// No onset this long after a key on the wall clock, in microseconds.
pub const KEY_HOLDOFF_US: u64 = 300_000;
/// Protect the same interval in the incoming sound too. When the machine falls behind, a key's
/// response can arrive after the wall interval and would otherwise wait for the queue as well.
pub const KEY_HOLDOFF_SAMPLES: usize = (KEY_HOLDOFF_US * RATE as u64 / 1_000_000) as usize;
/// What a key leaves queued of a held cushion, milliseconds: the target, so the key's own sound (or the sound it stops)
/// is heard at once. A run may set more ([`crate::protocol::Command::AudioQueue`]'s `floor_ms`): the cushion it keeps
/// then rides out a slow stretch right after the key (a camera's photo), and the key's sound comes that much later.
pub const KEY_FLOOR_MS: u32 = TARGET_MS;
/// The queue's cushion goes once the machine keeps up: for this long, microseconds, no run dry, no resync's trim, no
/// stall, and while a cushion is held its fill within [`STEADY_BAND_PCT`] of the goal (lower, the machine fell behind;
/// higher, it is catching up: a pacing debt paid back); a key's cut is the person's, not the machine's. Then, past the
/// first [`DRAIN_SILENCE`] of a silence in the sound as made, the rest of the silence is not kept while the ring holds
/// more than its target, the goal following the fill down only while it drains (so a silence cut short leaves the
/// cushion there), and the sound after it is back in step with the picture; no sound after a silence queues again (it
/// plays at once) until the machine stops keeping up, which arms the queue again. Ten seconds: a row with a slow second
/// every few (a camera's photos) never lets its cushion go, so its slow seconds never run dry.
pub const DRAIN_CALM_US: u64 = 10_000_000;
/// The fill a held cushion keeps while the machine keeps up, percent of the goal: lower and higher, unsteady.
pub const STEADY_BAND_PCT: (u32, u32) = (75, 125);
/// The silence kept whole before the cushion's drain starts, 16 kHz samples (1 s): a rest shorter than this, inside a
/// tune or between words, keeps its length.
pub const DRAIN_SILENCE: u64 = 16_000;
/// The cushion an adaptive queue arms, milliseconds, unless a run sets another
/// ([`crate::protocol::Command::AudioQueue`]'s `adaptive`): the sound plays at once, in step with the picture, while
/// the machine keeps up; the first run dry, trim or stall arms the queue (that gap is heard once), the next sound
/// after a silence queues this much, and the cushion goes again in the next long silence once the machine keeps up
/// ([`DRAIN_CALM_US`]).
pub const ADAPTIVE_ARMED_MS: u32 = 1_500;
/// The queue lengths offered, milliseconds: off, then four lengths. One launcher setting (the desktop's `audio.toml`,
/// the browser's storage); the ring's room is sized for the longest.
pub const QUEUES_MS: [u32; 5] = [0, 400, 800, 1_500, 2_000];

pub mod report {
    //! The audio worklet's reports on its port, a `Float64Array` each, told apart by the first number: its counters
    //! ([`COUNTERS`], each at its place below, [`LEN`] numbers in all), or the gaps a listener heard since the last
    //! report ([`GAPS`], then three numbers per gap: its start in `Date.now()` milliseconds, its length in
    //! microseconds, its kind).

    /// A report of the worklet's counters.
    pub const COUNTERS: u8 = 1;
    /// A report of the gaps a listener heard.
    pub const GAPS: u8 = 2;
    /// The `AudioContext`'s rate, Hz.
    pub const RATE: usize = 1;
    /// Render quanta that found the ring empty after it had been primed.
    pub const UNDERRUN_EVENTS: usize = 2;
    /// Output samples those quanta filled with silence.
    pub const UNDERRUN_SAMPLES: usize = 3;
    /// The ring's fill at the last quantum, 16 kHz samples.
    pub const FILL: usize = 4;
    /// The fill the resampler steers toward.
    pub const TARGET: usize = 5;
    /// The resampler's steering, parts per million.
    pub const STEER_PPM: usize = 6;
    /// Samples dropped because the ring was full.
    pub const OVERFLOW: usize = 7;
    /// Samples the ring was given.
    pub const RECEIVED: usize = 8;
    /// Samples dropped on purpose to bound the latency.
    pub const FLUSHED: usize = 9;
    /// The resynchronisations after a stall (the fill past twice the target trimmed).
    pub const TRIMS: usize = 10;
    /// The samples they dropped.
    pub const TRIMMED: usize = 11;
    /// A counters report's numbers, its kind among them.
    pub const LEN: usize = 12;
}

pub mod carry {
    //! The ring of an output put in place of another while the machine keeps up, as the core gives it to the new
    //! worklet before anything else: a `Float64Array`, each number at its place below, then the sound still to play.

    /// The fill the ring primes to, 16 kHz samples.
    pub const GOAL: usize = 0;
    /// The input samples between the last loud one and the sound that follows.
    pub const SINCE_LOUD: usize = 1;
    /// 1: the cushion let go, so no sound after a silence queues until the machine stops keeping up.
    pub const CALM: usize = 2;
    /// 1: the queue is adaptive.
    pub const ADAPTIVE: usize = 3;
    /// The numbers in all.
    pub const LEN: usize = 4;
}
