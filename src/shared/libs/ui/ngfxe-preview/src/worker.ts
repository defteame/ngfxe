// SPDX-License-Identifier: MPL-2.0
// The preview worker (./run.ts) with the preview module's glue: its own worker entry, so the bundler emits it apart,
// fetched the first time a page shows a picture the browser has no decoder for.

import * as glue from "../wasm/ngfxe_web_preview.js";
import { runPreviewWorker, type Scope } from "./run";

runPreviewWorker(glue, self as unknown as Scope);
