// SPDX-License-Identifier: MPL-2.0
// The core's worker with the machine module (the stand-in, HLE mode; the app's for a visitor who keeps the stand-in):
// ./worker-run.ts starts it. The client spawns it
// (`new Worker(new URL("./worker.ts", import.meta.url), { type: "module" })`), so the app's Vite bundles it with the
// module's glue and emits the .wasm beside; the LLE module's worker is ./worker-lle.ts.

import * as glue from "../wasm/ngfxe_web_core.js";
import { runCoreWorker } from "./worker-run.ts";

await runCoreWorker(glue);
