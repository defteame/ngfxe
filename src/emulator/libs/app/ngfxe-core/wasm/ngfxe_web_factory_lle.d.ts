// SPDX-License-Identifier: MPL-2.0
// What the factory's LLE module exports (src/emulator/apps/ngfxe-web-factory with its `dsp-lle`, built by
// `cargo xtask web` into this folder as ngfxe_web_factory_lle.js and ngfxe_web_factory_lle_bg.wasm, neither committed):
// the factory module's exports, the same factory with LLE mode (./ngfxe_web_factory.d.ts declares them). The factory's
// worker loads it for a build whose factory boots the DSP's own code.

export * from "./ngfxe_web_factory.js";
export { default } from "./ngfxe_web_factory.js";
