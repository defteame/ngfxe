// SPDX-License-Identifier: MPL-2.0
// The second worker of LLE mode's translator for the UPP-OMAP1 machine module (./maker-worker.ts): that module
// instantiated again, making the blocks the core's worker hands it.

import * as glue from "../wasm/ngfxe_web_machine_upp_omap1.js";
import { runMakerWorker } from "./maker-worker.ts";

await runMakerWorker(glue);
