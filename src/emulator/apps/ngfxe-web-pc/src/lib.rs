// SPDX-License-Identifier: MPL-2.0

//! The browser's virtual PC: the install flow and the PC's engines as a wasm module of its own, beside the web core's
//! (`docs/architecture/apps.md#content-install`). It stays outside the machine module and its budget: the machine
//! module lends it the phone's cable (`ngfxe_hostlink::PcCable`), and once a slice the worker passes it what the cable
//! saw and takes back what the PC writes, on the machine's guest time.
//!
//! | Module | What | Where it runs |
//! |---|---|---|
//! | `ngfxe_app_model::content::module` | the install flow (as on the desktop and the CLI) and `ngfxe-pc`'s engines, one per link; the desktop's core runs it natively | everywhere (tested natively) |
//! | `web` | the exports: `VirtualPc` with `add` (files dropped or picked), `command`, `exchange` (a slice's bytes both ways) and `view` (the queue) | wasm32 |
//!
//! `@ngfxe/core`'s worker loads the module the first time a page installs something, makes a `VirtualPc` for the
//! running phone (its identity and links, the machine module's `pc_ident`) and gives the machine module the hook it
//! calls once a slice. Its graph holds no session and no machine; `cargo xtask web` checks it and builds it against its
//! own budget.

#[cfg(target_arch = "wasm32")]
pub mod web;
