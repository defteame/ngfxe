// SPDX-License-Identifier: MPL-2.0

//! A phone on the PC's USB: as much of a PC's USB system as a phone's cable needs.
//!
//! - [`host`]: the port the cable is in: requests to the phone and their ends, and the phone found and set up
//!   (enumeration), or found as it was set up before;
//! - [`descriptor`]: what the phone says of itself: its interfaces, and which of them belong together;
//! - [`pipe`]: a pair of bulk endpoints as a plain way of bytes ([`crate::io::Line`]), over which OBEX or a modem's
//!   commands run;
//! - [`serial`]: the phone's modem as a serial port;
//! - [`session`]: what a PC's job does over the cable.
//!
//! The port's own frames are `ngfxe-usb`'s: a request goes over the link whole, and the bus's transactions are made at
//! the phone's end of it. A job begins with the bus as the last one left it: a PC doesn't set a phone up anew for each
//! program that talks to it. The phone keeps the address [`host::ADDRESS`] for as long as the bus isn't reset, so a
//! phone that answers there is set up, and one that was unplugged meanwhile, or started again, doesn't answer.
//!
//! Sources: the Universal Serial Bus Specification 2.0, chapter 9; the Class Definitions for Communications Devices 1.1
//! and its subclass specification for wireless mobile communications devices 1.0 \[C:doc\].

pub mod descriptor;
pub mod host;
pub mod pipe;
pub mod serial;
pub mod session;

pub use host::{Host, Phone};
pub use pipe::Pair;

#[cfg(test)]
mod tests;
