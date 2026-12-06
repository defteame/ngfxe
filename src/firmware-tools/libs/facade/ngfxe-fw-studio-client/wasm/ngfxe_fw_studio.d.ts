// SPDX-License-Identifier: MPL-2.0
// The firmware studio's core module (src/firmware-tools/apps/ngfxe-fw-studio without its default features: built by
// `cargo xtask web` into this folder as ngfxe_fw_studio.js and ngfxe_fw_studio_bg.wasm, neither committed): declared by
// hand, so the studio worker type-checks before the module is built. Its `main` runs at `init`: in a dedicated worker
// it installs the worker's message handler (the studio protocol, `../src/generated/studio.ts`).

/** What `init` accepts: the module's URL, its bytes, or a compiled module. */
export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

/** Loads and instantiates the module (fetching `ngfxe_fw_studio_bg.wasm` beside this file unless told otherwise). */
export default function init(
  moduleOrPath?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>,
): Promise<unknown>;
