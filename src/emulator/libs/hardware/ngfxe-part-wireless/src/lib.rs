// SPDX-License-Identifier: MPL-2.0

//! The radios beside the cellular one: an FM tuner on pins and the stations it hears, an IrDA transceiver, three
//! Bluetooth modules and the controller behind them, and a wireless network's controller.
//!
//! The parts of the `wireless` kind (`docs/architecture/repo-layout.md#kinds-the-prefix-its-group-and-its-layer`), one
//! module per chip, each answering its software through the buses and pins its board wires it to. The FM tuners
//! ([`tea5757`] and [`tea5767`]) use the same stations in [`air`]; [`outputs`] is what a tuner's audio outputs carry.
//!
//! `no_std`; no floating point, no host access. [`tnetw`] alone allocates: its memories are on the heap.

#![no_std]

extern crate alloc;

pub mod air;
pub mod bc213143a;
pub mod bluecore2;
pub mod cim50m5a;
pub mod controller;
pub mod lrb5;
pub mod outputs;
pub mod tea5757;
pub mod tea5767;
pub mod tnetw;

pub use bluecore2::BlueCore2;
pub use cim50m5a::Cim50m5a;
pub use controller::{Controller, ControllerConfig, Ring};
pub use lrb5::Lrb5;
pub use tea5767::{Air, Tea5767, TunerConfig};
pub use tnetw::Tnetw;

/// `us` microseconds in steps of `step_hz` a second, at least one.
const fn steps(us: u64, step_hz: u64) -> u64 {
    let s = us * step_hz / 1_000_000;
    if s == 0 { 1 } else { s }
}
