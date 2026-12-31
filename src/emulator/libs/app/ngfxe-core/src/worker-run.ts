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
// (./storage-count.ts), and the core is handed its build's identity for its translators' stores: the SHA-256 of its
// module's .wasm (`set_build`).

import type { CoreHandle } from "./content/layer.ts";
import { browserPc } from "./content/load.ts";
import { PROTOCOL } from "./generated/protocol.ts";
import { errorText } from "./images/rust-str.ts";
import { browserSoundFiles, browserSounds } from "./sounds/load.ts";
import { sayAlone, workerConfig } from "./worker/config.ts";
import { holdEarly } from "@ngfxe/host-web/early";
import { sha256Of, type CoreModule, type Port } from "./worker/layer.ts";
import { startCoreStack } from "./worker/stack.ts";
import { startWriter } from "./worker/writer.ts";
import { mendCount } from "./storage-count.ts";

/** What a web core module's glue exports (`../wasm/ngfxe_web_core.d.ts`; the LLE module's is the same). */
export interface CoreGlue extends CoreModule<CoreHandle> {
  default: () => Promise<unknown>;
  /** The build's identity for the translators' stores: its module's SHA-256 (lower-case hex). */
  set_build?: (moduleSha256: string) => void;
}

/** Starts `glue`'s module (its `default`) and answers its build's identity, the SHA-256 of the .wasm the glue fetched
 *  as it started: a copy of that answer, read beside the glue's own, so no module is named here and nothing is fetched
 *  twice. Null where the glue fetched none or the digest fails: the core then keeps no translators' store. */
async function startHashed(glue: CoreGlue): Promise<string | null> {
  const fetchOwn = globalThis.fetch;
  let digest: Promise<string | null> = Promise.resolve(null);
  globalThis.fetch = (input: RequestInfo | URL, init?: RequestInit) => {
    const answer = fetchOwn(input, init);
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    if (url.split("?")[0]?.endsWith(".wasm")) {
      // a copy taken before the glue's compile reads the answer
      digest = answer
        .then((r) => r.clone().arrayBuffer())
        .then((b) => sha256Of(new Uint8Array(b)))
        .catch(() => null);
    }
    return answer;
  };
  try {
    await glue.default();
  } finally {
    globalThis.fetch = fetchOwn;
  }
  return digest;
}

/** Starts `glue`'s core on this worker's scope (module head); `media`: its module keeps a die's other media (a family's
 *  with such a phone), so the images layer downloads them. The core is handed its build's identity (`startHashed`). */
export async function runCoreWorker(glue: CoreGlue, media = false): Promise<void> {
  const scope = self as unknown as Port & { name?: string };
  const release = holdEarly(scope);
  if (typeof Worker === "function" && typeof FileSystemFileHandle === "function") startWriter();
  // the browser's count of the file system put right where an earlier core left it below zero (./storage-count.ts),
  // read before this core writes anything
  void mendCount();
  try {
    const id = await startHashed(glue);
    if (id !== null) glue.set_build?.(id);
    const config = workerConfig(scope.name);
    sayAlone(config);
    const base = config.sounds;
    startCoreStack(scope, glue, {
      pc: browserPc,
      images: { media },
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
