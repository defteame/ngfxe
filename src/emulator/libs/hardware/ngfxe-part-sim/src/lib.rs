// SPDX-License-Identifier: MPL-2.0

//! The ISO 7816 card seam and the built-in GSM 11.11 test card.
//!
//! The seam keeps two layers apart (`docs/architecture/machine.md#ports`). The phone's SIM UART (SIMIF, in
//! `ngfxe-ip-upp`) sees only characters and their timing. [`SimCard`], the ISO 7816-3 T=0 character engine, turns them
//! into commands for an [`ApduBackend`], whose file system never sees a character. [`MiniSim`] is the built-in backend,
//! and [`Holder`] builds the card `--sim` asks for. The SIM is an HLE boundary.
//!
//! The engine and the card keep their latent defects, which the crate README lists. A snapshot whose indices would
//! take the model outside its arrays is refused with a reason; a model never panics on one.
//!
//! `no_std` + `alloc`; no floating point, no host access.

#![no_std]

extern crate alloc;

pub mod card;
mod holder;
pub mod minisim;

pub use card::{ATR_MAX, ApduBackend, CMD_MAX, DATA_MAX, OUTQ_LEN, SimCard, T0Engine, T0State};
pub use holder::Holder;
pub use minisim::{MINISIM_FILES, MINISIM_POOL, MiniSim, MiniSimFile};
