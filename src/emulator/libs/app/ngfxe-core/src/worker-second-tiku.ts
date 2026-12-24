// SPDX-License-Identifier: MPL-2.0
// The TIKU machine module's second worker (./second.ts): that module instantiated again, running the 6230's audio DSP
// ahead of the phone in the core's worker.

import * as glue from "../wasm/ngfxe_web_machine_tiku.js";
import { runSecondWorker } from "./second.ts";

runSecondWorker(glue);
