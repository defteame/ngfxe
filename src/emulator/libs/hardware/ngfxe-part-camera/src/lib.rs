// SPDX-License-Identifier: MPL-2.0

//! The camera accelerator at its host protocol, sensors and scenes, the byte-exact JPEG encoder.
//!
//! The accelerator ([`CamHwa`]) is emulated at its host boundary, the UIF camera link
//! (`docs/architecture/machine.md#ports`); its internal 8051 is not. The README lists its latent defects, which stay
//! as they are. Time is the node's ticks (`Ctx::now`). The VGA sensor a TIKU board reads itself, with no accelerator
//! between them, is [`Tcm8100`]; the 7610's camera module, whose pictures go to the chip's camera port with its own
//! JPEG coder and no accelerator between, is [`TsbMx`]. A node that takes either holds a [`Sensor`].
//!
//! `no_std` + `alloc`; no floating point, no host access.

#![no_std]

extern crate alloc;

pub mod camhwa;
pub mod exposure;
pub mod jpeg;
mod scene;
pub mod sensor;
pub mod tcm8100;
pub mod tsb_mx;

pub use camhwa::{
    CAM_PARTS, CAMHWA_FRAME_MAX, CAMHWA_JPEG_MAX, CAMHWA_OPEN_MAX, CAMHWA_QUALITY, CAMHWA_REGS, CamConfig, CamCounters,
    CamHwa, CamPart, CamProbe, CamXfer, cam_part,
};
pub use scene::{ImageScene, PATTERN_BARS, Part, Scene};
pub use sensor::Sensor;
pub use tcm8100::Tcm8100;
pub use tsb_mx::TsbMx;
