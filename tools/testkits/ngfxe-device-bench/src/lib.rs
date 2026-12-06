// SPDX-License-Identifier: MPL-2.0

//! The device-test bench: a model's accesses through the device bracket, test fabrics, register rows, state round
//! trips. What the models' tests share (the IP blocks', the parts', the PMIC's, the DSP boundary's, the node's, the
//! network's, the framework's and the trials'), kept out of the models' crates; the README lists its items.
//!
//! Its graph is the framework's alone (`ngfxe-emu-core`, `ngfxe-emu-bus`, `ngfxe-emu-state`): a model crate's tests
//! take it as a dev-dependency and never link a second copy of a model through it. A crate's own helpers stay in its
//! `tests/support/` (a node's wiring, a model's harness around the bench).

mod bench;
mod fabric;
mod rows;
mod state;

pub use bench::Bench;
pub use fabric::{Cmd, NoDevices, NullSink, Recorder};
pub use rows::{assert_rows, assert_tool_rows, tool_access};
pub use state::{round_trip, round_trip_bytes};
