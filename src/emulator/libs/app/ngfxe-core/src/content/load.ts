// SPDX-License-Identifier: MPL-2.0
// The PC's own module as the browser loads it: a dynamic import, which the app's bundler splits into its own chunk with
// its .wasm beside, loaded the first time a page installs something (./layer.ts). `cargo xtask web` builds the module
// into ../../wasm (src/emulator/apps/ngfxe-web-pc), beside the core's module. Its .wasm is read here, not by the glue: an
// answer that stalls is asked for once more (../worker/stall.ts).

import { fetchModule } from "../worker/stall.ts";
import type { LoadPc } from "./layer.ts";

/** Loads and instantiates the PC's module (fetching `ngfxe_web_pc_bg.wasm` beside its glue). */
export const browserPc: LoadPc = async () => {
  const m = await import("../../wasm/ngfxe_web_pc.js");
  await m.default({ module_or_path: await fetchModule(new URL("../../wasm/ngfxe_web_pc_bg.wasm", import.meta.url)) });
  return m;
};
