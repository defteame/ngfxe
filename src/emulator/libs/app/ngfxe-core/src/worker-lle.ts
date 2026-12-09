// SPDX-License-Identifier: MPL-2.0
// The core's worker with the LLE module: the web core with the phone's own DSP code on the emulated Lead3, which the
// client starts in place of ./worker.ts's machine module when a page asks for it (`createCore({ dsp: "lle" })`, the
// app's default). Its glue and .wasm are fetched only then, so a visitor on the stand-in never downloads them.
// ./worker-run.ts starts it.
//
// The translator's blocks are made on a worker beside this one (./maker.ts, ./worker-maker-lle.ts), started here before
// the core unless the client named this worker `… nomaker` (`createCore({ xlatMaker: false })`, the app's
// `?xlatmaker=off`) or this scope has no `Worker`. Measurement switches in the name: `… rounds` (`?xlatmaker=rounds`)
// lets a making ask a maker for another round, `… warm0` (`?xlatmaker=warm0`) makes a warm start's blocks only when
// first met, `… makers=N` (`?xlatmakers=N`) starts N makers, `… noring` (`?xlatring=off`) keeps answers to messages on
// a cross-origin isolated page (./maker-start.ts).

import * as glue from "../wasm/ngfxe_web_core_lle.js";
import { startMakers } from "./maker-start.ts";
import { runCoreWorker } from "./worker-run.ts";

startMakers(
  (i) =>
    new Worker(new URL("./worker-maker-lle.ts", import.meta.url), {
      type: "module",
      name: `ngfxe-xlat-maker-${i}`,
    }),
);
await runCoreWorker(glue);
