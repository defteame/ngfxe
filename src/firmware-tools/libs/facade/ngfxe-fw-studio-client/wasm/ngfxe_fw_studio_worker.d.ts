// SPDX-License-Identifier: MPL-2.0
// The firmware studio's engine module (src/firmware-tools/apps/ngfxe-fw-studio's `ngfxe-fw-studio-worker` with its feature
// `engine`: built by `cargo xtask web` into this folder as ngfxe_fw_studio_worker.js and
// ngfxe_fw_studio_worker_bg.wasm, neither committed): declared by hand. Its `main` runs at `init`: in a dedicated
// worker it answers the studio core's requests (the tools' protocol, `ngfxe-fw-proto`) over the browser's `File`
// handles.

/** What `init` accepts: the module's URL, its bytes, or a compiled module. */
export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

/** Loads and instantiates the module (fetching `ngfxe_fw_studio_worker_bg.wasm` beside this file unless told otherwise). */
export default function init(
  moduleOrPath?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>,
): Promise<unknown>;
