// SPDX-License-Identifier: MPL-2.0

//! The emulator apps' page-to-core protocol: commands, events, the library, the phone's face, and its TypeScript. It is
//! written over the app's model (`ngfxe-app-model`), and both hosts speak it: the web core in the browser's worker and
//! the desktop's core (`ngfxe-app-driver`). The modules are listed in the README.
//!
//! Host-free: no file, clock, thread, socket or console is touched here, so every target builds it.

pub mod face;
pub mod glass;
pub mod library;
pub mod lights;
pub mod links;
pub mod premade;
pub mod protocol;
pub mod status;
pub mod support;

#[cfg(feature = "ts")]
pub mod typescript;
