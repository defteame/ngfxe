// SPDX-License-Identifier: MPL-2.0

//! The guest-time audio mixer and the PCM source and microphone ports.
//!
//! - [`Audio`] is the mixer: one mono 16 kHz stream in guest time that every sound source feeds (the DSP's tones and
//!   MIDI player, the UEM's buzzer), with its `audio` section. Producers reach it through signal ports
//!   (`docs/architecture/machine.md#ports`); the runner renders it every 10 ms and at the end of a run.
//! - [`Mic`] is the microphone: a sound the host supplies, resampled to 8 kHz, or a live stream the host feeds between
//!   steps ([`Mic::live_push`]), read by the DSP's speech server (a query port). It is the world outside the phone, not
//!   in a snapshot. A headset's has a faint noise of its own besides ([`headset_mic`]).
//! - [`aic23b`] is a stereo codec beside an application processor: its registers, its serial port and what it plays.
//!   [`resample`] brings its frames to the mixer's rate.
//! - [`lm4855`] is an amplifier for a loudspeaker and a stereo headset: its three-line port and what plays where.
//!
//! Every call carries the guest time at which a sound starts or changes, and the stream depends on the events and
//! their times alone: rendering in one call or in a thousand gives the same stream. Integer arithmetic throughout
//! (phases `u32` turns, amplitudes Q15, sums `i32`) makes it the same on every host. Nothing feeds back into the
//! machine: the guest never reads the mixer.
//!
//! The level the companion's amplifiers give a sound is the node's (`ngfxe_pmic_uem::level`): on a clip before it
//! reaches the mixer, or as a source's gain the mixer applies as it renders (`Audio::set_gain`). Not modelled: which
//! transducer a sound reaches.
//!
//! `no_std` + `alloc`; no floating point on any sample path (the report prints its seconds as a float to two places,
//! exact, ties to even).

#![no_std]

extern crate alloc;

pub mod aic23b;
pub mod lm4855;
mod mic;
pub mod mixer;
pub mod resample;

pub use aic23b::Aic23b;
pub use lm4855::Lm4855;
pub use mic::{HEADSET_NOISE, LIVE_HISTORY, LivePush, MIC_RATE, Mic, headset_mic, sample_time};
pub use mixer::{
    AUDIO_BLOCK, AUDIO_CLIPS, AUDIO_EVENTS, AUDIO_RAMP, AUDIO_RATE, AUDIO_SOURCES, AUDIO_VOICES, Audio, GAIN_UNITY,
    SourceCounters, SourceId, Tone, Wave, render_pairs,
};
