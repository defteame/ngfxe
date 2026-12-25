// SPDX-License-Identifier: MPL-2.0

//! USB parts: a device controller on a phone's flash bus, and the PC's port at the cable's other end.
//!
//! The parts of the `usb` kind (`docs/architecture/repo-layout.md#kinds-the-prefix-its-group-and-its-layer`). A device
//! controller ([`isp1182`]) is modelled at its registers and answers the bus as [`ngfxe_usb::bus::Device`]; the
//! [`port`] drives any such device with what the PC asks for.
//!
//! `no_std` with `alloc` (the port's buffers); no floating point, no host access.

#![no_std]

extern crate alloc;

pub mod isp1182;
pub mod port;

pub use isp1182::Isp1182;
pub use port::Port;

/// `ns` nanoseconds in steps of `step_hz` a second, rounded up.
const fn steps(ns: u64, step_hz: u64) -> u64 {
    (ns * step_hz).div_ceil(1_000_000_000)
}
