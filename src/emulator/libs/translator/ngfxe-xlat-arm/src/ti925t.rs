// SPDX-License-Identifier: MPL-2.0

//! **The TI925T's guest and front end**: the 6230's main processor's ARM and Thumb code as engine IR, exactly as
//! `ngfxe-cpu-arm`'s architecture core (`Arm<Ti925tLe, _>`) runs it, beside the ARM7TDMI's ([`crate::guest`],
//! [`crate::front`]), which models mGBA's core.
//!
//! What differs from the ARM7TDMI's:
//!
//! - every access is little-endian;
//! - no cycles (each instruction is one tick of the core's clock), no shifter leftovers, no tripwire: a block counts
//!   its steps, its data reads and its data writes;
//! - the CPSR's bits 27–0 are kept as they are, so a block asks nothing of them but the state in its key.
//!
//! A block, its options and what it reads at translation are the ARM7TDMI's types ([`crate::front::Block`],
//! [`crate::front::FrontOptions`], [`crate::front::Src`]), so a dispatcher can take either front end.
//!
//! `tests/singlestep_ti925t.rs` holds every translated instruction to the interpreter.

pub mod front;
pub mod guest;
