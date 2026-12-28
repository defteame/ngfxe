// SPDX-License-Identifier: MPL-2.0

//! Input parts: a functional cover as a peer on its contacts' bus; an identified accessory on the Pop-Port's accessory
//! line; a keyboard behind a controller of its own; the controller of a touch screen.
//!
//! The parts of the `input` kind (`docs/architecture/repo-layout.md#kinds-the-prefix-its-group-and-its-layer`): what
//! brings a person's actions to a phone from outside its keypad matrix. The [`cover`] is a device on the phone's Phonet
//! router; the [`aci`] accessory's line engine is the UPP's (`ngfxe_ip_upp::pup::accline`); the [`cop8`] keyboard
//! controller is on the application engine's I²C and the [`tsc2046`] touch controller on its MicroWire.
//!
//! `no_std`; no floating point, no host access.

#![no_std]

extern crate alloc;

pub mod aci;
pub mod cop8;
pub mod cover;
pub mod tsc2046;

pub use cop8::KeyController;
pub use cover::{ADDRESS, Cover, CoverLines, Pins, Shell};
pub use tsc2046::TouchController;
