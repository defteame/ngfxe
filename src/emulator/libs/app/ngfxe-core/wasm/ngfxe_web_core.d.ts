// SPDX-License-Identifier: MPL-2.0
// What the web core's module exports (src/emulator/libs/app/ngfxe-app-driver, built by `cargo xtask web` into this folder as
// ngfxe_web_core.js and ngfxe_web_core_bg.wasm, neither committed): declared by hand, so the client type-checks
// before the module is built. `start` starts the core on a port.

import type { PcPhone, SoundAsk } from "../src/generated/protocol.ts";

/** What `init` accepts: the module's URL, its bytes, or a compiled module. */
export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

/** Loads and instantiates the module (fetching `ngfxe_web_core_bg.wasm` beside this file unless told otherwise). Its
 *  answer is what the module exports, its memory among it. */
export default function init(
  moduleOrPath?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>,
): Promise<{ readonly memory: WebAssembly.Memory }>;

/** Instantiates the module from its bytes, at once (Node). */
export function initSync(
  module: { module: BufferSource | WebAssembly.Module } | BufferSource | WebAssembly.Module,
): unknown;

/**
 * The core as the worker script holds it (`start`'s answer): what the content layer asks of the running phone for the
 * PC's own module, and the hook it gives the phone's driver. Nothing of the page's protocol.
 */
export class CoreHandle {
  private constructor();
  free(): void;
  /** The running phone for the PC module (the protocol's `PcPhone`: its image's identity, the links its board has,
   *  its number since the core started), or undefined while none runs. */
  pc_ident(): PcPhone | undefined;
  /** The hook the running phone's driver calls once a slice while the PC has work (null: none). Called with the
   *  guest time and the step (bigints), the links the PC holds (bits), the phone's bytes on FBUS and IrDA, the notes
   *  on each (strings), the links a restore re-plugged (bits); it answers `{ fbus, ir, want, lines, busy }`. It must
   *  call nothing of this module. */
  set_pc_hook(hook: ((...args: never[]) => unknown) | null | undefined): void;
  /** The PC module was given work (files, a command): the running phone's next slice exchanges with it. */
  pc_wake(): void;
  /** The built-in sounds' hook (null: none): called with the sound the machine asks for (the protocol's `SoundAsk`).
   *  It must call nothing of this module. */
  set_sound_hook(hook: ((ask: SoundAsk) => unknown) | null | undefined): void;
  /** A built-in sound the layer has ready: `sha256` (64 hexadecimal digits) and the decoding's samples or the frames
   *  file's bytes, given to the running phone at its next slice (the session checks them first). */
  supply_sound(sha256: string, pcm?: Int16Array | null, frames?: Uint8Array | null): void;
}

/** Starts the core on a port: a worker's global scope, or a `MessageChannel`'s end. Answers the core's handle. */
export function start(port: unknown): CoreHandle;

/** The factory revision this ngfxe makes dies with: half of what a pre-built image's fit is judged by. */
export function factory_revision(): number;

/** The machine behaviour the module runs: the other half of a pre-built image's fit. */
export function machine_behaviour(): number;

/** This build's identity for its translators' stores: the SHA-256 of the module's .wasm (64 lower-case hexadecimal
 *  digits), handed over by the worker script once the module runs; a phone that opens before keeps no store. */
export function set_build(module_sha256: string): void;
