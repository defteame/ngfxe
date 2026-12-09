// SPDX-License-Identifier: MPL-2.0
// What the preview module exports (src/shared/apps/ngfxe-web-preview: built by `cargo xtask web` into this folder as
// ngfxe_web_preview.js and ngfxe_web_preview_bg.wasm, neither committed): declared by hand, so the package type-checks
// before the module is built. The preview worker loads it (../src/worker.ts).

/** What `init` accepts: the module's URL, its bytes, or a compiled module. */
export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

/** Loads and instantiates the module (fetching `ngfxe_web_preview_bg.wasm` beside this file unless told otherwise). */
export default function init(
  moduleOrPath?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>,
): Promise<unknown>;

/** Instantiates the module from its bytes, at once (Node). */
export function initSync(
  module: { module: BufferSource | WebAssembly.Module } | BufferSource | WebAssembly.Module,
): unknown;

/** A picture decoded: its frames are taken one by one. */
export class Decoded {
  private constructor();
  free(): void;
  readonly width: number;
  readonly height: number;
  /** How many frames it has. */
  readonly frames: number;
  /** How often it runs (0: without end). */
  readonly loops: number;
  /** The file ends early: these are the frames before that. */
  readonly cut: boolean;
  /** It stands on a light ground: one bit a pixel, or seen through somewhere. */
  readonly ground: boolean;
  /** How long frame `i` is shown, milliseconds. */
  ms(i: number): number;
  /** Frame `i`'s pixels, RGBA, let go in the module as they are given. */
  pixels(i: number): Uint8Array;
}

/** The picture a file of the kind `kind` (`gif`, `wbmp`) holds. Throws the refusal's word: `kind`, `too-large` or
 *  `damaged`. */
export function decode(kind: string, file: Uint8Array): Decoded;
