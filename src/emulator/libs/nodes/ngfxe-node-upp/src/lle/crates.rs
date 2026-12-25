// SPDX-License-Identifier: MPL-2.0

//! The two crates LLE mode composes: [`agent`], the Lead3 subsystem's agent 1 (`ngfxe-subsys-lead3`), with [`dma`], what
//! moves the words of the megacell's DMA, and [`megacell`], `ngfxe-ip-lead3` (the RHEA bridge, the private pages, the
//! DMA). Both are dependencies in every build; the subsystem's feature `dsp-lle` selects its agent over a stand-in. This
//! crate's `dsp-lle` turns LLE mode on: natively through the assembly, and in the web's LLE module; the web's machine
//! module leaves it out (`cargo xtask web` refuses it there).
//!
//! Without LLE mode the node's LLE-mode code ([`crate::lle`]) still compiles: its parts are
//! `Option<ngfxe_emu_core::lle::LlePart<_>>`, always `None`, and the session refuses `--dsp lle`. The node names these
//! crates' items through this file alone (features select crates, never behaviour). Elsewhere the feature is tested
//! only where there is no stand-in: two sections in `node.rs` (the coder's fire-code unit and the MFI's transmit side),
//! to keep the web module's section table small (`docs/decisions.md#size`), and the one fabric's `io_region_peek`, used
//! only by the translator.

pub use ngfxe_ip_lead3 as megacell;
pub use ngfxe_subsys_lead3::{agent, dma};

/// The DSP's translated code (`ngfxe-xlat-c55x`) over the one fabric, which lends the translated blocks the DSP's
/// internal RAM and its ports. Without `dsp-lle` there is no translator.
#[cfg(feature = "dsp-lle")]
pub mod xlat;
