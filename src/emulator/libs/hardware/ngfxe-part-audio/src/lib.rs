// SPDX-License-Identifier: MPL-2.0

//! The guest-time audio mixer and the PCM source and microphone ports.
//!
//! - [`Audio`] is the mixer: one mono 16 kHz stream in guest time that every sound source feeds (the DSP's tones and
//!   MIDI player, the UEM's buzzer), with its `audio` section. Producers reach it through signal ports
//!   (`docs/architecture/machine.md#ports`); the runner renders it every 10 ms and at the end of a run.
//! - [`Mic`] is the microphone: a sound the host supplies, resampled to 8 kHz, or a live stream the host feeds between
//!   steps ([`Mic::live_push`]), read by the DSP's speech server (a query port). It is the world outside the phone, not
//!   in a snapshot.
//!
//! Every call carries the guest time at which a sound starts or changes, and the stream depends on the events and
//! their times alone: rendering in one call or in a thousand gives the same stream. Integer arithmetic throughout
//! (phases `u32` turns, amplitudes Q15, sums `i32`) makes it the same on every host. Nothing feeds back into the
//! machine: the guest never reads the mixer.
//!
//! Not modelled: which transducer a sound reaches, the UEM codec's routing, the hands-free (IHF) amplifier.
//!
//! `no_std` + `alloc`; no floating point on any sample path (the report prints its seconds as a float to two places,
//! exact, ties to even).

#![no_std]

extern crate alloc;

mod mic;
pub mod mixer;

pub use mic::{LIVE_HISTORY, LivePush, MIC_RATE, Mic};
pub use mixer::{
    AUDIO_BLOCK, AUDIO_CLIPS, AUDIO_EVENTS, AUDIO_RAMP, AUDIO_RATE, AUDIO_SOURCES, AUDIO_VOICES, Audio, SourceCounters,
    SourceId, Tone, Wave,
};
