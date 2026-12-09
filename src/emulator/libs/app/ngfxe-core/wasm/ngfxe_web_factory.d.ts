// SPDX-License-Identifier: MPL-2.0
// What the factory's own module exports (src/emulator/apps/ngfxe-web-factory: built by `cargo xtask web` into this
// folder as ngfxe_web_factory.js and ngfxe_web_factory_bg.wasm, neither committed): declared by hand, so the factory's
// worker type-checks before the module is built. The worker runs it the first time a page builds.

/** What `init` accepts: the module's URL, its bytes, or a compiled module. */
export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

/** Loads and instantiates the module (fetching `ngfxe_web_factory_bg.wasm` beside this file unless told otherwise). */
export default function init(
  moduleOrPath?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>,
): Promise<unknown>;

/** Instantiates the module from its bytes, at once (Node). */
export function initSync(
  module: { module: BufferSource | WebAssembly.Module } | BufferSource | WebAssembly.Module,
): unknown;

/** What a file given for a build is: `{ what, role, builds, members? }` as JSON (the protocol's `FirmwareFile`'s
 *  fields). */
export function identify(name: string, bytes: Uint8Array): string;

/** What a folder given whole is: its files — `files`, each named in `names` by its path under the folder — identified
 *  as one set; `identify`'s JSON. */
export function identify_files(name: string, names: string[], files: Uint8Array[]): string;

/** Why this module does not make `build`'s image (its factory boots the DSP's own code, which the factory module leaves
 *  out; the factory's LLE module makes it), or undefined where it does. */
export function refusal(build: string): string | undefined;

/** The variants a build of `build` from the files a person gave offers (`files`, each named in `names`, as `build`
 *  takes them): the `firmware_variants` event's `{ build, entries, why? }` as JSON. */
export function variants(build: string, names: string[], files: Uint8Array[]): string;

/** What a build returns: the image and its stamp for the page's die cache (`dies/`-relative paths), its SHA-256, and
 *  whether it is byte for byte the build's reference image (or, without a product file, the image pinned in its
 *  place). The TIKU factory module also returns the image's other media beside it (`media`: the 6230's NAND,
 *  `<die id>/r<N>/final.nand`). */
export interface FactoryBuilt {
  die_rel: string;
  die: Uint8Array;
  stamp_rel: string;
  stamp: Uint8Array;
  sha256: string;
  reference: boolean;
  media?: { rel: string; bytes: Uint8Array }[];
}

/** Builds `build`'s image from the files a person gave for it, whole: `files`, each named in `names` (a folder's by its
 *  path under it), the installer or the package's loose files, and the product file when given (without one, the image
 *  is laid without it where the model allows). `variant` is a slug (undefined: the reference variant);
 *  `progress(stage, done, of)` is called as it goes. Throws the reason when it cannot. */
export function build(
  build: string,
  variant: string | undefined,
  names: string[],
  files: Uint8Array[],
  progress: (stage: string, done: number, of: number) => void,
): FactoryBuilt;
