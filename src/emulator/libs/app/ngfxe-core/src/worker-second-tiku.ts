// SPDX-License-Identifier: MPL-2.0
// The TIKU machine module's second worker (./second.ts): that module instantiated again, running the 6230's audio DSP
// ahead of the phone in the core's worker, with a maker of its own for the DSP's blocks (./worker-maker-tiku.ts).

import * as glue from "../wasm/ngfxe_web_machine_tiku.js";
import { runSecondWorker } from "./second.ts";

runSecondWorker(
  glue,
  () =>
    new Worker(new URL("./worker-maker-tiku.ts", import.meta.url), {
      type: "module",
      name: "ngfxe-xlat-maker-second",
    }),
);
