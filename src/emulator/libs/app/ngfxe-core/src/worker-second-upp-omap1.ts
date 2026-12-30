// SPDX-License-Identifier: MPL-2.0
// The UPP-OMAP1 machine module's second worker (./second.ts): that module instantiated again, running the modem's DSP
// ahead of it in the core's worker, with a maker of its own for the DSP's blocks (./worker-maker-upp-omap1.ts).

import * as glue from "../wasm/ngfxe_web_machine_upp_omap1.js";
import { runSecondWorker } from "./second.ts";

runSecondWorker(
  glue,
  () =>
    new Worker(new URL("./worker-maker-upp-omap1.ts", import.meta.url), {
      type: "module",
      name: "ngfxe-xlat-maker-second",
    }),
);
