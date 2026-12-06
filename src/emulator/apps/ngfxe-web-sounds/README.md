<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-web-sounds

The browser's sounds module: the built-in sounds' Opus decoder as a WebAssembly module of its own
(`ngfxe_web_sounds_bg.wasm`), loaded when a phone first needs a sound. Layer `apps`.

`@ngfxe/core`'s worker (`src/sounds/layer.ts`) fetches a sound's file, checks it, keeps it in the browser's private
storage and loads this module the first time the machine asks for a sound. Its one export, `decode`, gives the samples,
which the machine module checks against their digest. The decoder is `ngfxe-sounds`' `opus`, the one every host uses,
so the `sounds_decoders` test holds the module's samples to the native ones, bit for bit. `cargo xtask web` builds it
against its own budget.
