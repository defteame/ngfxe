// SPDX-License-Identifier: MPL-2.0

//! The UPP's IP blocks and TIKU's revisions of them, one module per block, with their shared LLE and clock helpers.
//!
//! Each block keeps its fields, counters, arithmetic and saved bytes, declares its fidelity and takes a plain
//! configuration; the UPP node (`ngfxe-node-upp`) gives the bases, subscribers and device-phase order. A block's
//! sub-engines and TIKU's revision of it sit under its module.
//!
//! - Time: a block counts in [`clock`]'s ticks (90 master ticks a tick on the UPP line), so a node that composes these
//!   blocks runs on [`clock::TIME_BASE`].
//! - Ports: a block reaches another model only through a port trait it defines, which its node adapts. An unbound peer
//!   is `()` or a named inert type such as [`pup::NoBoard`] (`docs/architecture/machine.md#ports`).
//! - Wiring: what a block's interrupts drive and its scheduler callback id are its configuration. The UPP8M's are the
//!   node's table (`ngfxe_node_upp::wiring`); the feature `fixture` gives the tests the same values.
//! - Sections: each block saves its own. On a one-node UPP board a section is named `upp.<leaf>[.<instance>][.<sub>]`
//!   (`docs/architecture/machine.md#sections`).

#![no_std]
// `regs!` expands one line per step: the CTSI's LLE-mode table has 147 (`ctsi::dsp::REGS_LLE`), past the default limit
// of 128
#![recursion_limit = "256"]

extern crate alloc;

pub mod accif;
pub mod brain;
pub mod cdma;
pub mod clock;
pub mod coder;
pub mod ctsi;
pub mod dspmif;
pub mod ebusc;
#[cfg(feature = "fixture")]
pub mod fixture;
pub mod lead3mmi;
pub mod lle;
pub mod mdi;
pub mod mfi;
pub mod pll;
pub mod pup;
pub mod quiet;
pub mod reset_latch;
pub mod resetpath;
pub mod rxm;
pub mod scu;
pub mod simif;
pub mod sti;
pub mod stwire;
pub mod testif;
pub mod uif;
