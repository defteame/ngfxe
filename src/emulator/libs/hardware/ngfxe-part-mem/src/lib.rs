// SPDX-License-Identifier: MPL-2.0

//! Memories: the NOR flash die on the bus (CFI, AMD and Intel command sets, timing, banks), the SDRAM, NAND behind an
//! adapter or a DiskOnChip's controller, a memory card. SRAM and PSRAM are plain stores of the bus (`ngfxe-emu-bus`)
//! and have no model here.
//!
//! The NOR die's array is a store of the node's, and the attachment's region is backed by it, so the CPU fetches and
//! reads the array with no call while every write goes to the die's command state machine ([`nor::NorAttach`]). The die
//! counts the node's 26 MHz ticks; it converts an [`Access`](ngfxe_emu_core::Access)'s master time by
//! [`nor::NorConfig::master_per_tick`] (90 on UPP boards).
//!
//! `no_std` + `alloc`; no host access, no global mutable state; no allocation per access.

#![no_std]

extern crate alloc;

pub mod docg3;
pub mod mmc;
pub mod nand;
pub mod nor;
pub mod sdram;
