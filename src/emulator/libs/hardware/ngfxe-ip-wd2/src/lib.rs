// SPDX-License-Identifier: MPL-2.0

//! Nokia's PDA-generation blocks, first met on WD2 and on TIKU's die: a module per block it models.
//!
//! Each module models its block as the 6230's software uses it, at the base TIKU's die gives it, with its own state
//! section. The bases and extents are the 6230 images' register-block table's, the names Nokia's register database's
//! \[C:fw\]. BRAIN here is the PDA generation's system controller, never the UPP8M's. The fast infrared block (IR4M),
//! which no driver of the TIKU builds read drives, has no module; the node's map refuses it, naming the block.
//!
//! Models never see descriptors (the descriptor rule): a node turns a board's facts into their configuration. `no_std`;
//! no host access.

#![no_std]

pub mod brain;
pub mod icv;
pub mod sdma;

pub mod ccp;
pub mod dif;
pub mod gpio;
pub mod mmc;
pub mod rtc;
pub mod timer;

mod lanes;
