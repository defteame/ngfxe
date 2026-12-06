// SPDX-License-Identifier: MPL-2.0
// The web core under Node through its client (the wasm build boots 04.08 to the same folds as native under Node): the
// module `cargo xtask web` built, started in this process on a MessageChannel (`startNodeCore`), driven only through
// `@ngfxe/core`'s API — `ready`, `probe` (the core's own sliced loop, yielding between slices as a phone runs), and
// with `--open N` a phone: the image taken in (`import`), listed (`library`), powered on at full speed (`open`,
// `command`) until N steps, closed. Prints one JSON line: `{ ready, probe, phone }` (tests/tests/web_core.rs compares
// the probe's folds with native). With `--dsp lle` the LLE module runs (`startNodeCore`'s `dsp`), its phone the phone's
// own DSP code.
//
// `--snapshot FILE` gives the probe the snapshot its request names (`snapshot`), beside the image.
//
//   node node-boot.ts --wasm DIR --request JSON --image FILE [--open STEPS] [--dsp hle|lle] [--snapshot FILE]

import { readFileSync } from "node:fs";
import { basename } from "node:path";

import type { ProbeRequest } from "../src/generated/protocol.ts";
import { opt, startNodeCore } from "./node-core.ts";

const wasm = opt("--wasm");
const request = opt("--request");
const image = opt("--image");
const openSteps = Number(opt("--open") ?? "0");
const dsp = opt("--dsp") === "lle" ? "lle" : "hle";
const snapshot = opt("--snapshot");
if (!wasm || !request || !image) {
  console.error("usage: node node-boot.ts --wasm DIR --request JSON --image FILE [--open STEPS] [--dsp hle|lle]");
  process.exit(2);
}

const core = await startNodeCore(wasm, { dsp });
try {
  const ready = await core.ready();
  const bytes = new Uint8Array(readFileSync(image));
  const probe = await core.probe(
    JSON.parse(request) as ProbeRequest,
    bytes,
    snapshot ? { snapshot: new Uint8Array(readFileSync(snapshot)) } : {},
  );
  let phone: unknown = null;
  if (openSteps > 0) {
    const report = await core.import([new File([bytes], basename(image))]);
    const model = await core.library();
    const row = model.images.find((i) => i.why == null);
    if (!row) {
      throw new Error(`no firmware image runs: ${JSON.stringify(model.images)}`);
    }
    const options = model.options.find(([k]) => k === row.key)?.[1] ?? model.defaults;
    const states: unknown[] = [];
    core.on("state", (e) => states.push(e.state));
    const face = await core.open(row.key, { ...options, sound: false });
    const t0 = performance.now();
    core.command({ cmd: "full_speed", on: true });
    const status = await new Promise<{ steps: number; powered: boolean; display_light: number }>((ok) => {
      const off = core.on("status", (s) => {
        if (s.steps >= openSteps) {
          off();
          ok(s);
        }
      });
    });
    const ms = performance.now() - t0;
    const closed = new Promise<void>((ok) => {
      const off = core.on("state", (e) => {
        if (e.state === "closed") {
          off();
          ok();
        }
      });
    });
    core.close();
    await closed;
    phone = {
      dsp: core.dsp,
      report: report.report,
      row: row.key,
      keys: face.names.length,
      lcd: [face.lcd_w, face.lcd_h],
      steps: status.steps,
      powered: status.powered,
      display_light: status.display_light,
      states,
      ms: Math.round(ms),
    };
  }
  process.stdout.write(`${JSON.stringify({ ready, probe, phone })}\n`);
} finally {
  core.dispose();
  // disposed, the core holds nothing open: the process ends by itself. Should anything keep it, report it and fail
  // rather than hang the test run (the timer itself holds nothing).
  setTimeout(() => {
    console.error("node-boot: something held the process open after dispose()");
    process.exit(3);
  }, 10_000).unref();
}
