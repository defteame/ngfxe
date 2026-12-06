// SPDX-License-Identifier: MPL-2.0

//! The RF die on the UPP's RF control bus: the Helgo family's registers as the DSP's own code programs them. The family
//! is the DCT-4 boards' N500 (HELGO73A on RH-20, HLGA618A on RM-37), programmed through the SCU ([`helgo`]).
//!
//! The service manual says what crosses the bus: "the frequency band, mode of operation, and synthesizer channel …
//! exact timing information and receiver gain settings" (SYSMOD p.45) \[R\]. The model follows every RF-bus transfer
//! the six builds make in LLE mode (the lab's `rf-traffic`) and the code that forms them. It answers what the code
//! reads back (the version field it branches on), keeps what it writes, and derives the synthesiser's divider and the
//! frequency it tunes, the band, the ARFCN and the receiver's gain in dB. It exists in LLE mode only; HLE mode has no
//! RF die.
//!
//! Models never see descriptors: the node turns the board's `ngfxe_desc::RfPart` into a [`helgo::HelgoConfig`].

#![no_std]

pub mod helgo;

pub use helgo::{Band, Helgo, HelgoConfig};
