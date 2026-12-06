// SPDX-License-Identifier: MPL-2.0

//! **The executable specification**: a deliberately naive C55x/Lead3 written from SPRU375G's operation texts and
//! SPRU371F, with the `Lead3Mdp` deltas from the patent family, SPRS076 and the firmware evidence. Clarity over speed:
//! every instruction computes on exact integers, every write is logged with its pipeline phase, every packet is a
//! transaction, and every case the sources leave undefined stops as `Unspecified` rather than guessing.
//!
//! - [`config`] — the page model and the knobs where the sources leave a choice;
//! - [`status`] — ST0..ST3, one per-bit table per page model;
//! - [`mmr`] — the memory-mapped registers, one map per page model;
//! - [`regs`] — the registers the executor names; the opcode register fields;
//! - [`addr`] — the addressing modes, circular and bit-reversed included;
//! - [`alu`] — the arithmetic (overflow, saturation, CARRY, shifts, rounding, the MAC product);
//! - [`ctx`] — one instruction's view and writes, and the read-before-write rule;
//! - [`sem`] — the rows' semantics;
//! - [`machine`] — the boundaries: packets, repeats, interrupts, IDLE, resets.

pub mod addr;
pub mod alu;
pub mod config;
pub mod ctx;
pub mod machine;
pub mod mmr;
pub mod regs;
pub mod sem;
pub mod status;

pub use config::{Config, Knobs};
pub use machine::Reference;
