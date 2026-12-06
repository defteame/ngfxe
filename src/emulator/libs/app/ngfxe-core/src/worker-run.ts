// SPDX-License-Identifier: MPL-2.0
// The core's worker, whichever module it runs: a module worker that loads a web core's module (ngfxe-app-driver, put in
// ../wasm by `cargo xtask web`) and starts it on this worker's scope behind the worker's layers (./worker/stack.ts):
// the pre-built images layer (./images/layer.ts), which answers the images' commands itself; the firmware table's
// (./worker/firmware.ts); the content layer (./content/layer.ts), which installs content with the PC's own module,
// loaded the first time a page installs something (./content/load.ts); and the sounds layer (./sounds/layer.ts), which
// gives the machine the built-in sounds it asks for, from the folder the client named in this worker's name
// (`… sounds=<URL>`, ./worker/config.ts), decoded by its own module (./sounds/load.ts).
//
// Two entries import it with their module's glue: ./worker.ts the machine module (the stand-in, HLE mode) and
// ./worker-lle.ts the LLE module (the same core with the phone's own DSP code on the emulated Lead3). Messages that
// arrive while the module loads (the page's first) are kept and handed to the core, in order, once it has started. As
// it starts, the browser's count of the file system is put right where an earlier core left it below zero
// (./storage-count.ts).

import type { CoreHandle } from "./content/layer.ts";
import { browserPc } from "./content/load.ts";
import { PROTOCOL } from "./generated/protocol.ts";
import { errorText } from "./images/rust-str.ts";
import { browserSoundFiles, browserSounds } from "./sounds/load.ts";
import { workerConfig } from "./worker/config.ts";
import { holdEarly } from "@ngfxe/host-web/early";
import type { CoreModule, Port } from "./worker/layer.ts";
import { startCoreStack } from "./worker/stack.ts";
import { mendCount } from "./storage-count.ts";

/** What a web core module's glue exports (`../wasm/ngfxe_web_core.d.ts`; the LLE module's is the same). */
export interface CoreGlue extends CoreModule<CoreHandle> {
  default: () => Promise<unknown>;
}

/** Starts `glue`'s core on this worker's scope (module head). */
export async function runCoreWorker(glue: CoreGlue): Promise<void> {
  const scope = self as unknown as Port & { name?: string };
  const release = holdEarly(scope);
  // the browser's count of the file system put right where an earlier core left it below zero (./storage-count.ts),
  // read before this core writes anything
  void mendCount();
  try {
    await glue.default();
    const base = workerConfig(scope.name).sounds;
    startCoreStack(scope, glue, {
      pc: browserPc,
      sounds: { files: base === null ? null : browserSoundFiles(base), load: browserSounds },
    });
    // the core's `start` has set the scope's own handler meanwhile: the page's first messages go to it
    release();
  } catch (e) {
    // the page learns why at once (it would otherwise wait for `ready` forever)
    scope.postMessage({
      protocol: PROTOCOL,
      event: { type: "panic", message: `the core did not start: ${errorText(e)}` },
    });
  }
}
