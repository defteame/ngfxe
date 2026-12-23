// SPDX-License-Identifier: MPL-2.0

//! The translator's test support: an ARM-shaped toy guest and run loop, test compile schedules, C55x worlds and their
//! lockstep. What the engine's, the executors' and the front ends' tests and harnesses share, kept out of the
//! translator's crates.
//!
//! - [`toy`]: the toy guest, the proof that the engine assumes no C55x (its interpreter, front end, wire, scenario and
//!   [`toy::check`], which holds an executor to the interpreter);
//! - [`run`]: the toy's run loop, a dispatcher of the plainest kind over any guest and executor;
//! - [`sched`]: an executor over any guest whose blocks' code comes back on a schedule the test decides, and the
//!   makings through the wire;
//! - `replay` (feature `replay`; `lsd1` adds a world from an LSD1 trace): the C55x's recorded worlds over memory and the
//!   lockstep driver;
//! - `steps` (feature `replay`): a loop of the C55x's that reads a port, run ahead over the machine's steps, one
//!   beginning at each of its bundles.
//!
//! `no_std` + `alloc`, as the translator is: `ngfxe-xlat-web` builds it for wasm32.

#![no_std]

extern crate alloc;

#[cfg(feature = "replay")]
pub mod replay;
pub mod run;
pub mod sched;
#[cfg(feature = "replay")]
pub mod steps;
pub mod toy;
