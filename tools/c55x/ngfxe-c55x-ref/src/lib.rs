// SPDX-License-Identifier: MPL-2.0

//! The N-version reference of the Lead3 core: its own decoder from SPRU375G, an executable specification, differential
//! drivers. It is a second C55x/Lead3, which the core (`ngfxe-cpu-c55x`) is tested against, written apart from the core
//! from SPRU375G's PDF and algebraic operation texts, SPRU371F and the named delta sources.
//!
//! **Independence.** Nothing here comes from the core, its decoder or any other implementation (radare2, gDSPsim, IDA):
//! an error both sides share proves nothing. SPRU374G, the core's manual, enters only through the delta register and
//! where the two manuals are compared, each place cited. The two sides share only [`shared`]: machine state, a row
//! identity and raw field bits. A disagreement the differential finds changes this crate only where its own sources
//! decide (SPRU375G's and SPRU371F's pages, the delta sources, the firmware's evidence through the delta register),
//! each change citing its page; where nothing decides, both sides stop.
//!
//! **Errata.** Where a manual contradicts itself (a worked example against its operation text, a chapter-5 opcode line
//! against Table 6-1), the text that decides is followed and the place names its erratum, `E1` to `E13`: the numbering
//! of the reference's conformance log (the delta register's `reference-log` source), continued by the differential's
//! triage.
//!
//! The modules: [`shared`] (data only), [`table`], [`pattern`], [`decode`], [`encode`], [`model`], [`diff`] (against
//! [`diff::C55xUnderTest`], which the core's adapter `ngfxe-c55x-kit` implements) and [`fault`] (the `faults`
//! feature); the README says what each holds.
//!
//! Clean room: TI's documents are sources of re-typed interface facts only (bit patterns, fields, syntax forms, example
//! values; `CONTRIBUTING.md#data-and-the-clean-room`); the patents are read as \[R\] facts. No host access, no
//! `unsafe`, no global state, no floating point.

#![no_std]

extern crate alloc;

pub mod decode;
pub mod diff;
pub mod encode;
pub mod fault;
pub mod model;
pub mod pattern;
pub mod shared;
pub mod table;
