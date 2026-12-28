// SPDX-License-Identifier: MPL-2.0
// What the UPP-OMAP1 factory module exports (src/emulator/apps/ngfxe-web-factory with its `upp-omap1` and `dsp-lle`,
// built by `cargo xtask web` into this folder as ngfxe_web_factory_upp_omap1.js and ngfxe_web_factory_upp_omap1_bg.wasm,
// neither committed): the factory module's exports, the same factory with the UPP-OMAP1 family
// (./ngfxe_web_factory.d.ts declares them). The factory's worker loads it for such a build, and for the files a page
// gives for one.

export * from "./ngfxe_web_factory.js";
export { default } from "./ngfxe_web_factory.js";
