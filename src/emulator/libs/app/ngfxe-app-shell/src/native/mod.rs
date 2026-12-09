// SPDX-License-Identifier: MPL-2.0

//! The shell natively (feature `native`; `docs/architecture/apps.md#the-desktop-app`): the desktop's folders and what
//! is read of them without a machine: the phones in the data folder, the key map and the launcher's memory in the
//! configuration folder, the die caches ([`folders`]); the images identified and the caches listed ([`images`]); the
//! launcher's rows and panels ([`library`]); a launch's plan ([`launch`]); the imported skins ([`skins`]); the
//! pre-built images ([`premade`]) and their registries ([`registries`]); the launcher's DSP choice ([`dspfile`]) and
//! the sound's queue ([`audiofile`]); content read for the phone ([`content`]); the dialogs the core asks its window
//! for ([`dialogs`]). The desktop's core thread, which serves a page's requests over them and runs the phone, is the
//! session driver's (`ngfxe-app-driver`'s `native`).
//!
//! A host layer (the host boundary): it touches the files and the environment the portable modules must not.

#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "the native layer is the desktop's host: its files and its environment (module docs)"
)]

pub mod audiofile;
pub mod content;
pub mod dialogs;
pub mod dspfile;
pub mod folders;
pub mod images;
pub mod launch;
pub mod library;
pub mod premade;
pub mod registries;
pub mod savesfile;
pub mod skins;
