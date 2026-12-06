// SPDX-License-Identifier: MPL-2.0
// What the sounds module exports (src/emulator/apps/ngfxe-web-sounds: built by `cargo xtask web` into this folder as
// ngfxe_web_sounds.js and ngfxe_web_sounds_bg.wasm, neither committed): declared by hand, so the sounds layer
// type-checks before the module is built. The worker script loads it the first time the machine asks for a sound that
// is a decoding (../src/sounds/load.ts).

/** What `init` accepts: the module's URL, its bytes, or a compiled module. */
export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

/** Loads and instantiates the module (fetching `ngfxe_web_sounds_bg.wasm` beside this file unless told otherwise). */
export default function init(
  moduleOrPath?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>,
): Promise<unknown>;

/** Instantiates the module from its bytes, at once (Node). */
export function initSync(
  module: { module: BufferSource | WebAssembly.Module } | BufferSource | WebAssembly.Module,
): unknown;

/** The samples of an Ogg Opus file at `rate` with `channels` (interleaved), as every host makes them
 *  (`ngfxe_sounds::opus`, the fixed-point decoder). Throws the decoder's refusal. */
export function decode(file: Uint8Array, rate: number, channels: number): Int16Array;
