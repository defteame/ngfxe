// SPDX-License-Identifier: MPL-2.0
// The core's worker with the WD2 machine module: the LLE module's core with the WD2 family (its node, its DSP on its
// own code), which the client starts in place of the machine or LLE module on a page that holds or makes a WD2 phone
// (`createCore({ family: "wd2" })`, ./families.ts). It holds the whole library and runs every phone of today's
// family and this one, so the page needs no other core meanwhile. Its glue and .wasm are fetched only then, so a visitor
// who never meets the family never downloads them. The translator's makers (for a phone of today's families run in it)
// are this module's own (./worker-maker-wd2.ts), as ./worker-lle.ts starts the LLE module's. The phone's DSP has a
// second worker (./worker-second-wd2.ts), started when such a phone first asks for it.

import * as glue from "../wasm/ngfxe_web_machine_wd2.js";
import { startMakers } from "./maker-start.ts";
import { SHORT, partsOf, secondCore } from "./second.ts";
import { runCoreWorker } from "./worker-run.ts";
import { workerConfig } from "./worker/config.ts";

startMakers(
  (i) =>
    new Worker(new URL("./worker-maker-wd2.ts", import.meta.url), {
      type: "module",
      name: `ngfxe-xlat-maker-${i}`,
    }),
);
const { second, threads } = workerConfig((self as unknown as { name?: string }).name);
if (partsOf(second).includes(0)) {
  secondCore(
    () => new Worker(new URL("./worker-second-wd2.ts", import.meta.url), { type: "module", name: "ngfxe-second" }),
    { sleeps: SHORT, ...(threads && { threads }) },
  );
}
await runCoreWorker(glue, true);
