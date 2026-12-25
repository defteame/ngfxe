// SPDX-License-Identifier: MPL-2.0

//! USB between a phone and a PC: the bus as a device controller meets it, and the frames a PC's requests and their
//! results cross the cable in.
//!
//! A phone's USB device controller is modelled at its registers and answers the bus as [`bus::Device`]. A PC's drivers
//! hand their host controller whole requests, and the host controller turns them into transactions, a frame at a time;
//! so the host controller stands at the phone's end of the emulated cable, inside the machine, and the requests and
//! their results cross as [`cable`] frames, a byte stream each way on a host link of the session. All that comes in
//! is then an input of the run. Nothing here has a state or reads a clock.

#![no_std]
#![deny(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

pub mod bus;
pub mod cable;
