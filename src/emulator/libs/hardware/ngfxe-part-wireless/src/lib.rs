// SPDX-License-Identifier: MPL-2.0

//! The radios beside the cellular one: an FM tuner on pins and the stations it hears, an IrDA transceiver.
//!
//! The parts of the `wireless` kind (`docs/architecture/repo-layout.md#kinds-the-prefix-its-group-and-its-layer`), one
//! module per chip, each answering its software through the buses and pins its board wires it to. The FM tuner
//! ([`tea5767`]) takes its read frame from [`air`] through a function the node lends, so every phone hears the same
//! stations.
//!
//! `no_std`; no allocation, no floating point, no host access.

#![no_std]

pub mod air;
pub mod cim50m5a;
pub mod tea5767;

pub use cim50m5a::Cim50m5a;
pub use tea5767::{Air, Tea5767, TunerConfig};
