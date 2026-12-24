// SPDX-License-Identifier: MPL-2.0
// The core's worker with the TIKU machine module: the LLE module's core with the TIKU family (the Nokia 6230's node,
// its two DSPs on their own code), which the client starts in place of the machine or LLE module on a page that holds
// or makes a TIKU phone (`createCore({ family: "tiku" })`, ./families.ts). It holds the whole library and runs every
// phone, so the page needs no other core meanwhile. Its glue and .wasm are fetched only then, so a visitor who never
// meets the family never downloads them. The translator's makers (for a phone of today's families run in it) are this
// module's own (./worker-maker-tiku.ts), as ./worker-lle.ts starts the LLE module's.

import * as glue from "../wasm/ngfxe_web_machine_tiku.js";
import { startMakers } from "./maker-start.ts";
import { secondCore } from "./second.ts";
import { runCoreWorker } from "./worker-run.ts";

startMakers(
  (i) =>
    new Worker(new URL("./worker-maker-tiku.ts", import.meta.url), {
      type: "module",
      name: `ngfxe-xlat-maker-${i}`,
    }),
);
secondCore(
  () => new Worker(new URL("./worker-second-tiku.ts", import.meta.url), { type: "module", name: "ngfxe-second" }),
);
await runCoreWorker(glue, true);
