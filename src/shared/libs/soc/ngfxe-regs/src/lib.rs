// SPDX-License-Identifier: MPL-2.0

//! The SoCs' register maps both tracks read: the UPP8M's 22 MMIO blocks as the firmware's own access-control table
//! states them.
//!
//! | Module | What |
//! |---|---|
//! | [`upp8m`] | the UPP8M's MMIO blocks as the MCU addresses them ([`upp8m::BLOCKS`]: base, size, name) |
//!
//! A map lives here when both tracks read it: the node that decodes the blocks and the tools that name what an image
//! touches (a tools crate never reaches a node crate, the tools-track rule). What only a node knows of a block (how it
//! answers, which widths it takes) stays the node's. Plain constants: no dependency, `no_std`, no allocation.

#![no_std]

pub mod upp8m;
