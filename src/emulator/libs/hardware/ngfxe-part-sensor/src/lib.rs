// SPDX-License-Identifier: MPL-2.0

//! Sensor parts: a compass's converter on the power chip's control bus, a thermometer on its converter.
//!
//! The parts of the `sensor` kind (`docs/architecture/repo-layout.md#kinds-the-prefix-its-group-and-its-layer`): what
//! measures the world around a phone for its software to read. A person sets what they measure ([`Sensor`]).
//!
//! `no_std`; no floating point, no host access.

#![no_std]

pub mod magic;
pub mod ntc;
pub mod setting;

pub use magic::{Activity, MODEL_KEY, Magic, MagicConfig};
pub use ntc::NtcConfig;
pub use setting::Sensor;
