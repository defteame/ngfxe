// SPDX-License-Identifier: MPL-2.0

//! TIKU's own blocks: the memory controller, the pad functions, the GPRS cipher, the block beside the 2G body, the
//! A-DSP's transfer block and its hardware extensions for image and video.
//!
//! These are the blocks of TIKU's die that belong neither to the 2G body (`ngfxe-ip-upp`), the Lead3 megacell
//! (`ngfxe-ip-lead3`) nor the PDA generation (`ngfxe-ip-wd2`). Each module is a device with its own state section. The
//! bases and extents are the 6230 images' register-block table's, the names Nokia's register database's \[C:fw\]. The
//! die's other own blocks, which no driver of the TIKU builds read drives (KASUMI, SST, SSR and SFI of the cipher
//! group, and TI's I²C controller), have no module; the node's map refuses them, naming each.
//!
//! Models never see descriptors (the descriptor rule): a node turns a board's facts into their configuration. `no_std`;
//! no host access.

#![no_std]

pub mod tc;

pub mod funcif;
pub mod gprscip;
pub mod hwe;
pub mod unnamed_c349;
pub mod xfer;
