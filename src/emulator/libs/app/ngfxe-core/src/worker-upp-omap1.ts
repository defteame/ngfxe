// SPDX-License-Identifier: MPL-2.0
// The core's worker with the UPP-OMAP1 machine module: the LLE module's core with the UPP-OMAP1 family (the application
// engine's node beside the modem's, each DSP on its own code), which the client starts in place of the machine or LLE
// module on a page that holds or makes such a phone (`createCore({ family: "upp-omap1" })`, ./families.ts). It holds
// the whole library and runs every phone of today's family and this one, so the page needs no other core meanwhile. Its
// glue and .wasm are fetched only then, so a visitor who never meets the family never downloads them. The translator's
// makers are this module's own (./worker-maker-upp-omap1.ts), as ./worker-lle.ts starts the LLE module's. The modem's
// DSP has a second worker (./worker-second-upp-omap1.ts), started when such a phone first asks for it, and is out there
// while a processor core is free. So has the engine's where the page asks for it.

import * as glue from "../wasm/ngfxe_web_machine_upp_omap1.js";
import { startMakers } from "./maker-start.ts";
import { PIECES, SHORT, partsOf, secondCore } from "./second.ts";
import { runCoreWorker } from "./worker-run.ts";
import { workerConfig } from "./worker/config.ts";

startMakers(
  (i) =>
    new Worker(new URL("./worker-maker-upp-omap1.ts", import.meta.url), {
      type: "module",
      name: `ngfxe-xlat-maker-${i}`,
    }),
);
const { second, threads } = workerConfig((self as unknown as { name?: string }).name);
const parts = partsOf(second, threads);
if (parts.length !== 0) {
  secondCore(
    () =>
      new Worker(new URL("./worker-second-upp-omap1.ts", import.meta.url), { type: "module", name: "ngfxe-second" }),
    { orders: PIECES, sleeps: SHORT, parts, ...(threads && { threads }) },
  );
}
await runCoreWorker(glue, true);
