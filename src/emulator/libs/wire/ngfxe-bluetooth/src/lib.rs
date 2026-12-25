// SPDX-License-Identifier: MPL-2.0

//! Bluetooth's numbers and the air between two controllers: the host interface's commands, events and errors, and the
//! frames a phone's controller and the other device exchange.
//!
//! A phone's Bluetooth module is modelled down to its host controller interface ([`hci`]); behind it a controller keeps
//! the links. What two controllers settle over the radio crosses here as [`air`] frames, a byte stream each way on a
//! host link of the session, as the infrared's bytes are. Nothing here has a state or reads a clock.

#![no_std]
#![deny(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

pub mod air;
pub mod hci;
