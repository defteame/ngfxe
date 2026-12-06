// SPDX-License-Identifier: MPL-2.0

//! The browser's factory: a person's firmware files identified and built into a flash image, in a separate wasm module
//! (`docs/architecture/apps.md#the-web-app`). It runs the factory that the desktop's core and `ngfxe factory` run
//! (`ngfxe_emu_factory::personal`), its stages as sessions in process. The files are the data package installer and,
//! where the model needs it, the Phoenix product file.
//!
//! | Module | What | Where it runs |
//! |---|---|---|
//! | [`module`] | `identify` (a file's role and builds; a loose package file's members), `identify_files` (a folder given whole), `refusal` (why this module does not build an image), `variants` (a build's variants from the files given), `build` (over a die cache in memory: the image and its stamp returned, progress reported) | everywhere (tested natively) |
//! | `web` | the same five as exports, `build`'s progress to a callback | wasm32 |
//!
//! `@ngfxe/core` runs it in its own worker (`src/emulator/libs/app/ngfxe-core/src/factory/`), started when a page first
//! identifies or builds, so a running phone never waits on a build, and *Cancel* ends the worker. The page stores the
//! image as an imported die cache (the core's `import`, with its `origin`). Its graph holds the factory and the session,
//! with no GUI crate, no PC and no LLE mode; `cargo xtask web` checks it and builds it against its own budget.
//!
//! With `dsp-lle` it builds the factory's LLE module (`ngfxe_web_factory_lle`), the DSP's own code interpreted. The
//! worker loads it only for builds whose factory boots that code (`refusal`; the 7250i's), so other builds never
//! download it.

pub mod module;

#[cfg(target_arch = "wasm32")]
pub mod web;
