// SPDX-License-Identifier: MPL-2.0

//! SyncML 1.1, the service's side: what a phone's Sync program talks to.
//!
//! - [`wbxml`]: the binary form of its messages (WAP-192) as a tree, read and written; [`tag`]: SyncML's own tags.
//! - [`message`]: a message's header and commands, read from the tree.
//! - [`Service`]: the service: the stores of contacts, of the calendar and tasks and of notes, and a session with one
//!   phone. [`Service::answer`] takes the phone's message and gives the service's. [`Service::octets`] carries it to
//!   another program.
//!
//! The service holds no connection: the emulated operator's server carries its messages over HTTP (`ngfxe-ipnet`), a
//! PC's side would carry them over a cable, infrared or Bluetooth.
//!
//! `no_std` + `alloc`; nothing here panics, and the reader is fuzzed (`ngfxe-fuzz`'s `syncml` harness).
//!
//! Written from SyncML's Representation Protocol, Sync Protocol, Meta Information and Device Information, version 1.1
//! \[D\], and WAP-192 (WBXML).

#![no_std]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]
#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects
)]
#![cfg_attr(
    test,
    allow(
        clippy::indexing_slicing,
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::arithmetic_side_effects
    )
)]

extern crate alloc;

mod alike;
pub mod message;
mod octets;
mod service;
mod store;
pub mod tag;
pub mod wbxml;

pub use self::service::{
    ITEMS_MAX, Names, OCTETS_MAX, Refused, STORES, Service, Session, Stage, Syncing, TYPE_WBXML, Told, Unput, Waited,
};
pub use self::store::{Entry, Old, Store};
