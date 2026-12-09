// SPDX-License-Identifier: MPL-2.0

//! The browser's files module: a phone's own files listed, read and zipped in a wasm module and worker of its own
//! (`docs/architecture/apps.md#a-phones-files`).
//!
//! The work is `ngfxe_app_files`' (one phone's files followed, the stability rule, what a save and an export take), the
//! same on the desktop and the command line; this module is its exports for the worker `@ngfxe/core` starts for each
//! phone whose files a page opens (`web`, wasm32). It links no session and no machine, and the machine's modules link
//! no reader; `cargo xtask web` checks both graphs and builds the module against its own budget.

#[cfg(target_arch = "wasm32")]
pub mod web;
