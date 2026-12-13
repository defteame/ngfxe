// SPDX-License-Identifier: MPL-2.0

//! Models of the Helgo and HAGAR RF dies on the UPP's control bus.
//!
//! The Helgo family fills N500 on the RH-20 (HELGO73A) and RM-37 (HLGA618A) and is programmed through the SCU
//! ([`helgo`]).
//!
//! The service manual says what crosses the bus: "the frequency band, mode of operation, and synthesizer channel …
//! exact timing information and receiver gain settings" (SYSMOD p.45) \[R\]. The model follows every RF-bus transfer
//! the six builds make in LLE mode (the lab's `rf-traffic`) and the code that forms them. It answers what the code
//! reads back (the version field it branches on), keeps what it writes, and derives the synthesiser's divider and the
//! frequency it tunes, the band, the ARFCN and the receiver's gain in dB. It exists in LLE mode only; HLE mode has no
//! RF die.
//!
//! The NHM-7 board fits [`hagar`]. The node turns the board's `ngfxe_desc::RfPart` into the corresponding die model.

#![no_std]

pub mod hagar;
pub mod helgo;

pub use helgo::{Band, Helgo, HelgoConfig};
