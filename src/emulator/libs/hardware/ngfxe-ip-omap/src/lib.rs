// SPDX-License-Identifier: MPL-2.0

//! TI's OMAP blocks on the phones' dies, a module per block under the line that introduced it.
//!
//! [`w2fc`] is the USB function controller, which TIKU carries beside Nokia's own blocks. [`omap1`] holds the first
//! line's, the OMAP310's and the OMAP1510's, whose public manuals are the OMAP5910's. What each block does and leaves
//! out is its row in the known limitations.
//!
//! Models never see descriptors (the descriptor rule): a node turns a board's facts into their configuration. `no_std`;
//! no host access.

#![no_std]
// `regs!` expands one line per step: the DMA controller's table has 127 rows (`omap1::dma::REGS`), the default limit is
// 128
#![recursion_limit = "256"]

extern crate alloc;

pub mod omap1;
pub mod w2fc;
