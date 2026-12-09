// SPDX-License-Identifier: MPL-2.0
// The factory's worker (./run.ts) with the TIKU factory module (`ngfxe_web_factory_tiku`: the factory with the TIKU
// family, LLE mode in it): a TIKU package identified and its image built. The client starts it for a TIKU build, and
// for the files a page gives on a TIKU model's page (../families.ts), so a page that never builds one never downloads
// it.

import * as glue from "../../wasm/ngfxe_web_factory_tiku.js";
import { runFactoryWorker } from "./run.ts";

runFactoryWorker(glue);
