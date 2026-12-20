// SPDX-License-Identifier: MPL-2.0

//! The firmware's trace window on a board chip select: the OSMO sink, its geometry and tick from the node's wiring. It
//! is a write-only window of message ports, decoded by the board on a separate chip select outside the SoC's blocks,
//! where the phone's software writes its trace.
//!
//! The sink holds no board's values: [`OsmoConfig`], from a node's wiring, gives where the window sits, how wide a port
//! is, how many there are, the tick its messages are stamped in, and the text types the window declares beside `0xC0`.
//! Every board speaks the same protocol, whose constants (the command port, the type byte, the channels) are the
//! part's. Like every model it sees no descriptor (the descriptor rule), and it names no SoC.
//!
//! `no_std` + `alloc`; no floating point, no host access.

#![no_std]

extern crate alloc;

pub mod osmo;

pub use osmo::{Osmo, OsmoConfig, OsmoMsg};
