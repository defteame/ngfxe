// SPDX-License-Identifier: MPL-2.0

//! The radios beside the cellular one: an FM tuner on pins and the stations it hears, an IrDA transceiver, three
//! Bluetooth modules and the controller behind them.
//!
//! The parts of the `wireless` kind (`docs/architecture/repo-layout.md#kinds-the-prefix-its-group-and-its-layer`), one
//! module per chip, each answering its software through the buses and pins its board wires it to. The FM tuners
//! ([`tea5757`] and [`tea5767`]) use the same stations in [`air`].
//!
//! `no_std`; no allocation, no floating point, no host access.

#![no_std]

pub mod air;
pub mod bc213143a;
pub mod bluecore2;
pub mod cim50m5a;
pub mod controller;
pub mod hci;
pub mod lrb5;
pub mod tea5757;
pub mod tea5767;

pub use bc213143a::Bc213143a;
pub use bluecore2::BlueCore2;
pub use cim50m5a::Cim50m5a;
pub use controller::{Controller, ControllerConfig};
pub use lrb5::Lrb5;
pub use tea5767::{Air, Tea5767, TunerConfig};
