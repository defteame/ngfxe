// SPDX-License-Identifier: MPL-2.0
// The factory's worker (./run.ts) with the factory module (`ngfxe_web_factory`). A build the factory module refuses
// because it must boot what that module leaves out (the DSP's own code: a phone that runs on it alone, the 7250i's)
// goes to the factory's LLE module (`ngfxe_web_factory_lle`, the same factory with LLE mode), loaded then as its own
// download, so a build under the stand-in never downloads it.

import * as glue from "../../wasm/ngfxe_web_factory.js";
import * as lle from "../../wasm/ngfxe_web_factory_lle.js";
import { runFactoryWorker } from "./run.ts";

runFactoryWorker(glue, lle);
