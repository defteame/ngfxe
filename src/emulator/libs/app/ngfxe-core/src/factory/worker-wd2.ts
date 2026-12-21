// SPDX-License-Identifier: MPL-2.0
// The factory's worker (./run.ts) with the WD2 factory module (`ngfxe_web_factory_wd2`: the factory with the WD2
// family, LLE mode in it): a WD2 installer identified and its image built. The client starts it for a WD2 build, and
// for the files a page gives on a WD2 model's page (../families.ts), so a page that never builds one never downloads
// it.

import * as glue from "../../wasm/ngfxe_web_factory_wd2.js";
import { runFactoryWorker } from "./run.ts";

runFactoryWorker(glue);
