<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-web-files

The browser's files module: a phone's own files listed, read for a preview and zipped for a save, as a WebAssembly module
of its own (`ngfxe_web_files_bg.wasm`). Layer `apps`.

`@ngfxe/core` (`src/phone-files/`) starts a worker with it for each phone whose files a page opens, and ends it when they
are closed, when it takes too long or when it fails: a phone's flash is read here alone, never in the page or the core's
worker, so nothing in it can stop a running phone. The core's worker sends it the flash over a port of its own. The work
is `ngfxe-app-files`'; `cargo xtask web` builds the module against its own budget.
