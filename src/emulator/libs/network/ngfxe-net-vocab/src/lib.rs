// SPDX-License-Identifier: MPL-2.0

//! Network words the machine and its hosts share: `--net` choices, relay rules, internet and push-to-talk limits,
//! routes, bands, the parts of a text, what a service message, a cell broadcast and a special text hold.
//!
//! The machine's network (`ngfxe-ipnet`) and its hosts (`ngfxe-host-fetch`, `ngfxe-hostlink`, `ngfxe-gateway`, the
//! apps' model) sit in layers that may not name each other, so a fact both sides keep lives here once. The machine
//! takes it through `ngfxe-emu-core`, a host through `ngfxe-emu-proto`; no other crate names this one.
//!
//! `no_std`, no allocation (serde's, with its feature, aside); nothing here panics.

#![no_std]
#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects
)]

#[cfg(test)]
extern crate alloc;

pub mod band;
pub mod broadcast;
pub mod gateway;
pub mod internet;
pub mod net_options;
pub mod poc;
pub mod position;
pub mod push;
pub mod relay;
pub mod smart;
pub mod sms;
