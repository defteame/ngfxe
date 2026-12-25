// SPDX-License-Identifier: MPL-2.0

//! What phones' files are and how they are named: kinds from bytes, whether a file is whole, safe names, decoders'
//! limits.
//!
//! - [`kind`]: [`sniff`] gives a file's [`Kind`] from its bytes; a [`Hint`] (its name, its store's type id) speaks only
//!   where the bytes cannot.
//! - [`header`]: picture and MIDI headers; [`manifest`]: a JAR's manifest and a JAD; [`midlet`]: a Java app's name, maker,
//!   version and icon by them.
//! - [`symbian`]: a Symbian app's name, by its installation file.
//! - [`mod@whole`]: whether a file reaches its format's end ([`Whole`]).
//! - [`names`]: what a file is called on a person's computer, in an archive and on the screen.
//! - [`mail`]: mail messages, their heads and their parts.
//! - [`mms`]: multimedia messages, as the network sends them and the phones keep them; [`wsp`]: the encodings they share
//!   with the operator's WAP gateway.
//! - [`mod@length`]: how long a sound or a video plays ([`length_ms`]).
//! - [`limits`]: what a decoder may spend on one file ([`Limits`]).
//! - [`personal`]: contacts, messages, the calendar and calls as records, and the open formats they are exported in.
//!
//! `no_std` + `alloc`; nothing here panics, and every reader is fuzzed (`ngfxe-fuzz`'s `media` harness).

// `no_std` but for the protocols' TypeScript generators (feature `ts`: ts-rs's derive names `std`)
#![cfg_attr(not(feature = "ts"), no_std)]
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

extern crate alloc;

pub mod header;
pub mod kind;
pub mod length;
pub mod limits;
pub mod mail;
pub mod manifest;
pub mod midlet;
pub mod mms;
pub mod names;
pub mod personal;
pub mod symbian;
pub mod whole;
pub mod wsp;

pub use kind::{By, Class, Hint, Kind, Sniffed, sniff};
pub use length::length_ms;
pub use limits::Limits;
pub use whole::{Whole, whole};
