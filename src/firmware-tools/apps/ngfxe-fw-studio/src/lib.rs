// SPDX-License-Identifier: MPL-2.0

//! The firmware studio: its core, its desktop program (Tauri) and its web modules. It shows a firmware file as a tree,
//! any node's bytes in a hex view and a die's checks (`docs/architecture/apps.md#the-firmware-tools-and-their-studio`).
//!
//! The studio never parses firmware: every byte and fact comes from the engine through `ngfxe-fw-proto` requests
//! addressed by VFS path, answered by the facade's dispatcher (`ngfxe_fw_facade::rpc`), in this process natively
//! ([`backend::local`]) or in a web worker in the browser (`web`). The [`core`] drives the model and speaks the studio
//! protocol (`ngfxe_fw_proto::studio`) to the page, `@ngfxe/fw-studio-ui`, the studio's one UI
//! (`docs/decisions.md#one-ui`).
//!
//! | module | what |
//! |---|---|
//! | [`backend`] | the `Backend` trait (send a request, poll events and one `Done` per request, cancel); the native and the worker backends |
//! | [`core`] | the core loop: the protocol's commands to the model, the model's state as events, a `StudioHost` for what differs between hosts |
//! | [`model`] | the view models, plain Rust: the explorer, the hex view's pages, paths and deep links, the log, the recent inputs |
//! | `native` | the command line (`PATH[#NodePath]`, `--out`), the core thread and host the desktop window runs over (the window is the binary's `shell`), exports to files |
//! | `web` | the studio worker (the core over the engine's worker) and the engine's worker (the facade over `File`s) |
//!
//! Privacy: the engine masks unit data unless the user reveals them for a node after a confirmation; a reveal is never
//! kept, exporting revealed data asks again, and nothing is sent anywhere.

#![allow(clippy::print_stdout, clippy::print_stderr)] // an app: it prints its usage, results and errors

pub mod backend;
pub mod core;
pub mod model;

#[cfg(all(not(target_arch = "wasm32"), feature = "engine"))]
pub mod native;

#[cfg(target_arch = "wasm32")]
pub mod web;
