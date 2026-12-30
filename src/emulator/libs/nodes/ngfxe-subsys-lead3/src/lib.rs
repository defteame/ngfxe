// SPDX-License-Identifier: MPL-2.0

//! The Lead3 DSP subsystem as nodes compose it: each DSP an agent on the node's fabric, its shared stores and bank
//! windows. It serves any node with Lead3 DSPs, whatever blocks surround them (the UPP node's one, the TIKU line's
//! two). "The DSP subsystem" is TI's name for the megacell and what serves it on the die (`ngfxe-ip-lead3`'s blocks are
//! TI IP inside it).
//!
//! Layer `subsystems`, between the models and the nodes. The node answers for its blocks (a bank's owner, the receive
//! path's block length) and hands this crate plain facts, never a descriptor (the descriptor rule); nothing here
//! reaches the world outside the phone. The blocks a DSP reaches (its RHEA page, API RAM and doorbells, DSP and memory
//! interfaces, trace interface) stay each node's, in their IP crates, on the instance's I/O view; the node answers this
//! crate's questions from them ([`bus::Lead3Host`], [`bus::Lead3Side`]). The UPP node keeps its own DSP bus over the
//! instance's methods ([`bus`]).
//!
//! The feature `dsp-lle`, turned on by a node's `dsp-lle`, is LLE mode's half. Without it, as in the web's machine
//! module, [`agent`] is a stand-in whose types have no value, so a node names one path in both builds and compiles no
//! core.
//!
//! `no_std` + `alloc`; no host access, no global state, no floating point.

#![no_std]

extern crate alloc;

#[cfg(feature = "dsp-lle")]
pub mod agent;
#[cfg(not(feature = "dsp-lle"))]
#[path = "agent_absent.rs"]
pub mod agent;
mod agent_types;
pub mod ahead;
pub mod beside;
pub mod bus;
pub mod code;
pub mod dma;
pub mod fabric;
pub mod gain;
pub mod instance;
pub mod line;
#[cfg(not(target_arch = "wasm32"))]
pub mod link;
pub mod peer;
#[cfg(not(target_arch = "wasm32"))]
pub mod pipe;
pub mod routes;
pub mod run;
pub mod rx;
pub mod safe;
pub mod wire;
