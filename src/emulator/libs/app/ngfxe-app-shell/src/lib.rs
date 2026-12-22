// SPDX-License-Identifier: MPL-2.0

//! The emulator app without a machine: kept phones and images, identification, library cards, launch plans, skins,
//! storage. It is what the app does before a phone runs and beside one that does, on both hosts (each host's storage
//! being the browser's origin storage or the desktop's folders). The session driver (`ngfxe-app-driver`) runs the phone
//! and holds the two hosts' loops, which serve a page's requests over this crate. The modules are listed in the README.
//!
//! One launcher, two storages: what the library lists and says, how a launch is planned and what a phone's operations
//! write are decided once, in the portable modules, from the facts a host read ([`cards`], [`library`], [`launch`],
//! [`phones`], [`keys`]); a host only reads and writes (the browser's storage, awaited, in `web` and the driver's web
//! core; the desktop's folders in `native`).

pub mod cards;
pub mod dsp;
pub mod face;
pub mod image;
pub mod intake;
pub mod journal;
pub mod kept;
pub mod keys;
pub mod launch;
pub mod library;
pub mod phones;
pub mod pins;
pub mod resume;
pub mod skin;
pub mod skincheck;
pub mod skinedit;
pub mod skinsvg;
pub mod startdie;
pub mod storage;
pub mod storage_use;
pub mod xlat_store;
pub mod zip;

#[cfg(not(target_arch = "wasm32"))]
pub mod skinfile;

#[cfg(target_arch = "wasm32")]
pub mod web;

#[cfg(all(not(target_arch = "wasm32"), feature = "native"))]
pub mod native;
