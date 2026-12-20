// SPDX-License-Identifier: MPL-2.0

//! The RF die on the UPP's RF control bus: the transceiver's registers as the DSP's own code programs them through
//! the SCU. One seam, [`RfDie`], holds whichever die a board fits ([`die`]); each family is a module of its own: the
//! Helgo family ([`helgo`]: the DCT-4 boards' N500, HELGO73A on RH-20, HLGA618A on RM-37, HELGO85 on RH-37, NPL-5
//! and RH-51), HAGAR 5 ([`hagar`]: the NHM-7's), the Mjoelner ([`mjoelner`]: PMB3346, N601 on RH-19) and the Hugin+
//! ([`hugin`]: PMB3258, N7600 on RH-64). The GSM band plan they share is the crate's ([`band`]).
//!
//! The service manual says what crosses the bus: "the frequency band, mode of operation, and synthesizer channel …
//! exact timing information and receiver gain settings" (SYSMOD p.45) \[R\]. A model follows every RF-bus transfer
//! its builds make in LLE mode (the lab's `rf-traffic`) and the code that forms them. It answers what the code reads
//! back, keeps what it writes, and derives what the node's receive and transmit paths need: the carrier the die is
//! tuned to and the receiver's gain in dB. It exists in LLE mode only; HLE mode has no RF die.
//!
//! Models never see descriptors: the node turns the board's `ngfxe_desc::RfPart` into a model by its key
//! ([`RfDie::of`]).

#![no_std]

pub mod band;
pub mod die;
pub mod hagar;
pub mod helgo;
pub mod hugin;
pub mod mjoelner;

pub use band::{Band, arfcn, arfcn_tx, rx_hz, tx_hz};
pub use die::{MODEL_KEYS, Programs, RfDie};
pub use helgo::{Helgo, HelgoConfig};
pub use hugin::Hugin;
pub use mjoelner::Mjoelner;
