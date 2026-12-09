<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-web-preview

The pages' preview module: the decoders of the pictures a browser has none for, as a WebAssembly module of its own
(`ngfxe_web_preview_bg.wasm`). Layer `apps`.

`@ngfxe/preview` runs it in a worker of its own (`src/worker.ts`), started when a page first shows an animated GIF or a
wireless bitmap and ended when a file takes too long. Its one export, `decode`, gives a picture's frames. The decoders
are `ngfxe-media-image`'s. It links base crates alone, which `cargo xtask web` checks, and is held to its own budget.

It stands in `src/shared/apps/` because the pages of both products may use it.
