// SPDX-License-Identifier: MPL-2.0
// The factory's worker (./run.ts) with the UPP-OMAP1 factory module (`ngfxe_web_factory_upp_omap1`: the factory with the
// UPP-OMAP1 family, LLE mode in it): such a phone's packages identified and its image built, the modem's memory and the
// application engine's disk. The client starts it for such a build, and for the files a page gives on such a model's
// page (../families.ts), so a page that never builds one never downloads it.

import * as glue from "../../wasm/ngfxe_web_factory_upp_omap1.js";
import { runFactoryWorker } from "./run.ts";

runFactoryWorker(glue);
