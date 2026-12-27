// SPDX-License-Identifier: MPL-2.0

//! The session options' parsers: options judged from their spellings, the C number syntax, step counts, the `--dsp`
//! request.
//!
//! Parsing a spelling needs no machine, so the argument parser (`ngfxe-args`), host links and scripts use these
//! without the session. The session judges the same spellings with the same functions during the open, and
//! re-exports these modules.
//!
//! - [`spec`]: the options judged after the image is read (`--keys`, `--adc`, `--battery`, `--sim`, `--fold-at`,
//!   panel, camera, listen address); a refusal is an [`OpenError`].
//! - [`cnum`]: the C runtime's number syntax as MSVC's runtime reads it (`strtoul`, `strtoull`, `strtol`, `strtod`,
//!   `sscanf`'s `%x` and `%u`), measured, and a script's step count over it. Re-exported from `ngfxe-bytes`.
//! - [`count`]: a step count as a person writes one (`250M`, `0x100`).
//! - [`dsp`]: the DSP a frontend asked for ([`dsp::DspRequest`], `--dsp`); the session resolves it against the image's
//!   board.
//! - [`OpenError`]: why an open refuses: the stage, the exit, the run's lines.
//!
//! `no_std` + `alloc`; no host access, no global state. Floating point only in `--battery`'s percentage, which `cnum`'s
//! `strtod` reads as the C runtime does.

#![no_std]

extern crate alloc;

pub mod count;
pub mod dsp;
mod refusal;
pub mod spec;

pub use ngfxe_bytes::cnum;
pub use refusal::{Apart, OpenError, Setting, Settings, TakenBy};
