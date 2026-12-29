<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-web-factory

The browser's firmware image builds: a person's firmware files (the data package installer and, where the model needs
one, another phone's package or the Phoenix product file) identified and built into a flash image in the browser, as a
WebAssembly module of its own (`ngfxe_web_factory_bg.wasm`) beside the web core's. Layer `apps`. It runs the same
factory as the desktop and `ngfxe factory` (`ngfxe_emu_factory::personal`, through `ngfxe-app-factory`); an installer is
read, never run.

- `module` (portable, tested natively): `identify`, `identify_files`, `refusal`, `variants` and `build`, over a die
  cache in memory.
- `web` (wasm32): the same five as exports, answering in JSON.

`@ngfxe/core` runs it in its own worker (`src/factory/`), started when a page first identifies a file, so a page that
never builds never downloads it; *Cancel* ends the worker. The image is stored as an imported die cache. With the
feature `dsp-lle` it is the factory's LLE module (`ngfxe_web_factory_lle_bg.wasm`), loaded only for builds whose
factory boots the DSP's own code. `cargo xtask web` builds both against their own budgets and checks their graphs (the
factory and its session; no GUI crate, no PC).

Design: [the web app](../../../../docs/architecture/apps.md#the-web-app).
