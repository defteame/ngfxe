// SPDX-License-Identifier: MPL-2.0

//! **The translator's ARM front ends**: the ARM7TDMI's code as engine IR exactly as mGBA's handlers run it, the TI925T's
//! as the architecture core does. The ARM7TDMI is the UPP's MCU, the TI925T ([`ti925t`]) TIKU's, the TI915T
//! ([`ti915t`]) WD2's, and the TI925T with its caches' time ([`cached`]) the OMAP1510's.
//!
//! The ARM7TDMI's does each instruction as mGBA's handler in `ngfxe-cpu-arm` does: registers, flags, shifter leftovers,
//! cycles at the fetch window's wait states, the view's read and write counts and the tripwire's counts.
//!
//! The machine's side (when a run may start, its budget, the TLB's fills, the code pages, the core's landing) is each
//! node's `mcu_xlat` (`ngfxe-node-upp`, `ngfxe-node-tiku`). **Exact**: each instruction's one side exit comes before it counts or writes, so a
//! run ends at an instruction boundary with the state the interpreter's steps leave. The SingleStepTests check
//! (`tests/singlestep.rs`, `tests/singlestep_ti925t.rs`) holds every translated instruction to the interpreter; the
//! journaled lockstep holds the machine's runs.
//!
//! `no_std` + `alloc`; no `unsafe`, no host access, no global state.

#![no_std]

extern crate alloc;

pub mod cached;
pub mod copies;
pub mod dispatch;
pub mod front;
pub mod guest;
pub mod guests;
pub mod ti915t;
pub mod ti925t;
pub mod wire;
