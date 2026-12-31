// SPDX-License-Identifier: MPL-2.0
// A phone of two nodes in wasm under Node: ngfxe-bench's `phone` with the same arguments, from the module that
// `cargo xtask bench --wasm` builds (src/wasm.rs's Phone).
//
//   node phone.mjs --dist DIR [--profile PREFIX --windows FROM-TO,...] phone NOR NAND --to SECONDS [--keys LIST] [--slice MS]
//     [--card FILE] [--rtc CLOCK] [--copies SECONDS,...] [--mpu-xlat on|off|check[:HOT[:AHEAD[:full]]]] [--dsp-xlat on|off]
//     [--engine SWITCH,...] [--warm FILE] [--keep FILE]
//
// Each second of the phone's time is run in slices of --slice milliseconds (8, about a page's turn).
// --profile: V8's samples of each window of the phone's seconds, as PREFIX-FROM-TO.cpuprofile.
// --engine: speed switches of the engine's turned on before its translators are made (`xlat-jumps`: their blocks go
// straight on into blocks of other functions; off in the apps).
// --warm, --keep: the translators' profile of an earlier run given to this one, and this one's written at its end.
// --copies: after each of these seconds three copies of the whole machine are timed, as the rewind ring takes them.
import { readFileSync, writeFileSync } from "node:fs";
import { Session } from "node:inspector/promises";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    dist: { type: "string" },
    profile: { type: "string" },
    windows: { type: "string" },
    to: { type: "string" },
    keys: { type: "string" },
    slice: { type: "string" },
    card: { type: "string" },
    rtc: { type: "string" },
    copies: { type: "string" },
    "mpu-xlat": { type: "string" },
    "dsp-xlat": { type: "string" },
    engine: { type: "string" },
    warm: { type: "string" },
    keep: { type: "string" },
  },
});
const { dist, profile: prefix } = values;
const [what, nor, nand] = positionals;
const to = Number(values.to);
const slice = Number(values.slice ?? 8);
if (!dist || what !== "phone" || !nand || !(to > 0) || !(slice > 0)) {
  console.error("usage: node phone.mjs --dist DIR phone NOR NAND --to SECONDS [--keys LIST] [--slice MS]");
  process.exit(2);
}
const mod = await import(pathToFileURL(join(dist, "ngfxe_bench.js")).href);
const wasm = mod.initSync({ module: readFileSync(join(dist, "ngfxe_bench_bg.wasm")) });
const megabytes = () => (wasm.memory.buffer.byteLength / 1048576).toFixed(0);
const card = values.card === undefined ? undefined : readFileSync(values.card);
const p = new mod.Phone(readFileSync(nor), readFileSync(nand), values.keys ?? "", card, values.rtc ?? "");
if (values.warm !== undefined) p.warm(readFileSync(values.warm));
if (values.engine !== undefined) p.engine_on(values.engine);
if (values["mpu-xlat"] !== undefined) p.mpu_xlat(values["mpu-xlat"]);
if (values["dsp-xlat"] !== undefined) p.dsp_xlat(values["dsp-xlat"]);
console.log(`MEMORY opened: ${megabytes()} MB of the module's own`);
console.log(`SECOND\tclock\twall ms\tthread ms\tprocess ms\t${mod.Phone.columns()}`);
const windows = (values.windows ?? "")
  .split(",")
  .filter(Boolean)
  .map((w) => [w, ...w.split("-").map(Number)]);
const inspector = prefix === undefined ? null : new Session();
if (inspector) {
  inspector.connect();
  await inspector.post("Profiler.enable");
  await inspector.post("Profiler.setSamplingInterval", { interval: 1000 });
}
const copies = (values.copies ?? "").split(",").filter(Boolean).map(Number);
let failed = null;
for (let s = 1; s <= to && failed === null; s++) {
  if (inspector && windows.some((w) => w[1] === s)) await inspector.post("Profiler.start");
  const [t, c] = [performance.now(), process.cpuUsage()];
  try {
    for (let ms = (s - 1) * 1000; ms < s * 1000;) {
      ms = Math.min(s * 1000, ms + slice);
      p.run(ms);
    }
  } catch (e) {
    failed = e;
  }
  const [w, d] = [performance.now() - t, process.cpuUsage(c)];
  const cpu = (d.user + d.system) / 1000;
  console.log(
    `SECOND ${s}\t${(performance.now() / 1000).toFixed(3)}\t${w.toFixed(1)}\t-\t${cpu.toFixed(1)}${p.counts()}`,
  );
  if (failed === null && copies.includes(s)) {
    let bytes = 0;
    const took = [0, 0, 0].map(() => {
      const from = performance.now();
      bytes = p.copy();
      return (performance.now() - from).toFixed(1);
    });
    console.log(`COPY ${s}\t${bytes} bytes, ms:\t${took.join("\t")}`);
    console.log(`STATE ${s}\t${p.sum()}`);
  }
  const ends = inspector && windows.find((w) => w[2] === s);
  if (ends) {
    const { profile } = await inspector.post("Profiler.stop");
    writeFileSync(`${prefix}-${ends[0]}.cpuprofile`, JSON.stringify(profile));
  }
}
console.log(`STANDS ${p.stands()}`);
if (values.keep !== undefined) {
  const kept = p.profile();
  if (kept !== undefined) writeFileSync(values.keep, kept);
  console.log(`PROFILE ${kept?.length ?? "none"} bytes`);
}
const dsp = p.dsp_xlat_report();
if (dsp !== undefined) console.log(`the DSP's:\n${dsp}`);
const report = p.mpu_xlat_report();
if (report !== undefined) console.log(report);
console.log(
  `MEMORY at the end: ${megabytes()} MB of the module's own, the process ${(process.memoryUsage().rss / 1048576).toFixed(0)} MB`,
);
if (failed !== null) {
  console.error(`phone.mjs: ${failed.message ?? failed}`);
  process.exit(1);
}
