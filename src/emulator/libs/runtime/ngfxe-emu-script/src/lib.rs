// SPDX-License-Identifier: MPL-2.0

//! The scripted inputs: the scenario engine and language, key scripts, the FBUS and network host scripts.
//!
//! Each driver is a host-free, `Send` value the session's [`ngfxe_emu_machine::Runner`] calls at its cadence (item 17,
//! `docs/architecture/machine.md#the-step`). It takes its options as the session parsed them (`SessionOptions`),
//! reaches the machine only through a port the session implements (this crate knows no node and no model:
//! `docs/architecture/overview.md#generic-machine-rule`), and returns what it did as data: lines
//! ([`ngfxe_emu_core::Diag::Line`]) and the step a session command's replay record is keyed by.
//!
//! | Module | Driver | Step item |
//! |---|---|---|
//! | [`keys`] | key edges and plugs (`--keys`, a session's, a scenario's, a frontend's) and their lines | 17: inputs |
//! | [`scenario`] | `--scenario`: the `.scn` language, the engine, the screen hash, `expect=` | 17: scenario; 4 |
//! | [`fbus`] | the scripted PC on the FBUS cable (`--fbus-send`, `-until`, `-walk`, `-log`) | 17: FBUS |
//! | [`net`] | the network's host script (`--sms-in`, `--call-in`, `--hangup`, `--settings-in`, a session's) | 17: network |
//!
//! [`uart::HostUart`] is a phone's serial port seen from outside: the port the session implements for the FBUS script
//! and the host links.
//!
//! `no_std` + `alloc`; no host access, no global state. Numbers are read as MSVC's C runtime reads them (`strtod`,
//! `strtoul`, `strtoull`), since existing scripts were written against it: `ngfxe-bytes`' `cnum`, re-exported as
//! `ngfxe_emu_spec::cnum`. Floating point appears only in a script's step count, read by `strtod`, scaled and rounded
//! in `f64` (`ngfxe_emu_spec::cnum::steps_prefix`).

#![no_std]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::{Diag, Stream};

pub mod fbus;
pub mod keys;
pub mod net;
pub mod scenario;
pub mod uart;

/// A line printed to `stdout`, as data.
pub(crate) fn say(out: &mut Vec<Diag>, text: String) {
    out.push(Diag::Line {
        stream: Stream::Stdout,
        text,
    });
}
