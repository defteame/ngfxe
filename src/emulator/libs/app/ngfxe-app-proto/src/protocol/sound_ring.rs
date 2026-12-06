// SPDX-License-Identifier: MPL-2.0

//! The sound's ring before the speakers, by every host's rules: the fill it aims at, and the queue (a sound after a
//! silence plays once the queue's length of it is queued, never right after a key). The desktop's output keeps them
//! (`ngfxe-app-driver`'s `native::audio` and `native::resample`); the browser's worklet is their twin (`@ngfxe/core`'s
//! `audio-worklet.ts` and `audio-ring.ts`, via `gen ts`'s `SOUND_RING` and `AUDIO_QUEUES`); the driver's census models
//! them. What a listener hears of the ring is an [`AudioGap`](super::AudioGap) of a kind (`GAP_KINDS`).
//!
//! The worklet reports to the web core on its port ([`report`]) at the places written here (`WORKLET_REPORT`,
//! `WORKLET_COUNTER`).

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
/// No onset this long after a key, microseconds: a key's own sound plays at once.
pub const KEY_HOLDOFF_US: u64 = 300_000;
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
