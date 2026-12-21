// SPDX-License-Identifier: MPL-2.0
// What the WD2 factory module exports (src/emulator/apps/ngfxe-web-factory with its `wd2` and `dsp-lle`, built by
// `cargo xtask web` into this folder as ngfxe_web_factory_wd2.js and ngfxe_web_factory_wd2_bg.wasm, neither
// committed): the factory module's exports, the same factory with the WD2 family (./ngfxe_web_factory.d.ts declares
// them). The factory's worker loads it for a WD2 build, and for the files a page gives for one.

export * from "./ngfxe_web_factory.js";
export { default } from "./ngfxe_web_factory.js";
