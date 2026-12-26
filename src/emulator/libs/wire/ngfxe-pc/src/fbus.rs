// SPDX-License-Identifier: MPL-2.0

//! A PC at the far end of the phone's FBUS cable, sans-IO.
//!
//! The emulator puts the phone's FBUS UART on a link: a TCP port (`--fbus-tcp`) or the virtual PC. This module is the
//! PC: FBUS v2 framing for a DKU-5 or Pop-Port cable ([`frame`]), a session with the tools' sequence numbers and ACKs
//! ([`link`]), the requests of gnokii 0.6.31 (`nk6510.c`) and Gammu 1.42 (`n6510.c`, `dct4func.c`) byte for byte, the
//! Level 0–1 probes and caller scripts ([`seq`]), the answers' decoders ([`decode`]), and what a person takes off a phone:
//! its personal data ([`personal`]) and its files ([`files`]). The same services answer on the phone's USB, where a
//! message needs no frames ([`packets`]): a session is on one or the other. Some phones have their OBEX server on the
//! cable too ([`pipe`]). The scripted PC end that an FBUS script drives lives with the script
//! (`ngfxe_emu_script::fbus::pc`): the browser's factory runs FBUS scripts without this
//! crate.
//!
//! **Each run is a new session, as with the tools.** gnokii sets bit 0x20 in its first frame's sequence byte
//! ("initialise the sequence counter in the phone"); Gammu does not. RH-20 06.34 ACKs a frame with an unexpected
//! sequence with bit 7 set and does not act on it, so a Gammu session straight after another can go unanswered.
//! Every session here ends with a frame that prevents it ([`link::closing_frame`]).

pub mod decode;
pub mod files;
pub mod frame;
pub mod link;
pub mod packets;
pub mod personal;
pub mod pipe;
pub mod seq;

use alloc::string::String;
use core::fmt;

pub use link::{Ack, Dialect, Frame, Link, Message, Trace};

/// Why a sequence stopped.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Error {
    /// The phone did not answer, or answered something else; the message names the request.
    NoAnswer(String),
    /// An answer too short for its decoder.
    Malformed(String),
    /// The phone refuses every request for what was asked: it gives it to no PC, or it is still starting and has not got
    /// to it. Which of the two, its answer does not say.
    NotServed(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoAnswer(s) | Error::Malformed(s) | Error::NotServed(s) => f.write_str(s),
        }
    }
}

impl core::error::Error for Error {}

/// The phonebook memories gnokii's `get_memory_type()` names for nk6510.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Memory {
    /// The phone's own memory (`ME`, 0x05).
    Phone,
    /// The SIM's (`SM`, 0x06).
    Sim,
}

impl Memory {
    /// The memory's byte in a request.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Memory::Phone => 0x05,
            Memory::Sim => 0x06,
        }
    }

    /// `ME` or `SM`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Memory> {
        match s {
            "ME" => Some(Memory::Phone),
            "SM" => Some(Memory::Sim),
            _ => None,
        }
    }
}
