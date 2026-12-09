// SPDX-License-Identifier: MPL-2.0
// What the TIKU factory module exports (src/emulator/apps/ngfxe-web-factory with its `tiku` and `dsp-lle`, built by
// `cargo xtask web` into this folder as ngfxe_web_factory_tiku.js and ngfxe_web_factory_tiku_bg.wasm, neither
// committed): the factory module's exports, the same factory with the TIKU family (./ngfxe_web_factory.d.ts declares
// them). The factory's worker loads it for a TIKU build, and for the files a page gives for one.

export * from "./ngfxe_web_factory.js";
export { default } from "./ngfxe_web_factory.js";
