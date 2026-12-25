// SPDX-License-Identifier: MPL-2.0
// What the WD2 machine module exports (src/emulator/libs/app/ngfxe-app-driver with its `wd2` and `dsp-lle`, built by
// `cargo xtask web` into this folder as ngfxe_web_machine_wd2.js and ngfxe_web_machine_wd2_bg.wasm, neither committed):
// the LLE module's exports, the same core with the WD2 family (./ngfxe_web_core.d.ts declares them).

export * from "./ngfxe_web_core.js";
export { default } from "./ngfxe_web_core.js";

/** LLE mode's blocks made on a second worker: a making's job made — the frontend over its copies, the block lowered
 *  once — and its answer, in a worker that runs this module for it (`src/worker-maker-wd2.ts`). */
export function xlat_make(job: Uint8Array): Uint8Array;

/** One service of a second worker that runs a processor of the core's phone ahead (`src/second.ts`): false where it
 *  could not be made. */
export function second_serve(far: import("../src/second.ts").FarEnd): boolean;
