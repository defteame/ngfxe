// SPDX-License-Identifier: MPL-2.0

//! TI's OMAP blocks on the phones' dies: the USB function controller W2FC.
//!
//! TIKU carries it beside Nokia's own blocks ([`w2fc`]).
//!
//! Models never see descriptors (the descriptor rule): a node turns a board's facts into their configuration. `no_std`;
//! no host access.

#![no_std]

pub mod w2fc;
