// SPDX-License-Identifier: MPL-2.0

//! **The translator's ARM7TDMI front end**: the UPP MCU's ARM and Thumb code as engine IR, exactly as mGBA's handlers
//! run it. Each instruction does what `ngfxe-cpu-arm`'s handler does: registers, flags, shifter leftovers, cycles at
//! the fetch window's wait states, the view's read and write counts and the tripwire's counts.
//!
//! The machine's side (when a run may start, its budget, the TLB's fills, the code pages, the core's landing) is
//! `ngfxe-node-upp`'s `mcu_xlat`. **Exact**: each instruction's one side exit comes before it counts or writes, so a
//! run ends at an instruction boundary with the state the interpreter's steps leave. The SingleStepTests check
//! (`tests/singlestep.rs`) holds every translated instruction to the interpreter; the journaled lockstep holds the
//! machine's runs.
//!
//! `no_std` + `alloc`; no `unsafe`, no host access, no global state.

#![no_std]

extern crate alloc;

pub mod copies;
pub mod dispatch;
pub mod front;
pub mod guest;
pub mod wire;
