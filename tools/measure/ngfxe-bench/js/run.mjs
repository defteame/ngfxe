// SPDX-License-Identifier: MPL-2.0
// `run` in wasm under Node, or under Bun (JavaScriptCore, Safari's engine: `bun run.mjs …`): ngfxe-bench's `run`, with
// the same arguments and machine (the crate's wasm module, src/wasm.rs, built by `cargo xtask bench --wasm` in
// profile.wasm-machine), stepped from JavaScript in calls of --call steps (default 1 M). It prints the whole-run `speed`
// line and `run`'s counts at the end, so an A/B reads it as it reads `run`:
//
//   node run.mjs --dist DIR [--call N] [--profile-in FILE] [--profile-out FILE] [--knobs SPEC] [--xab SPEC [--slice N] [--skip N]]
//                [--mcu-ab N [--mcu-skip K] [--mcu-ab-heads]]
//                [--maker] [--maker-msg] [--makers N] [--warm-ahead N] run DIE --steps N [--snapshot-in FILE]
//                [--camera FILE|pattern|none] ...
//
// LLE mode's DSP translator is the module's own, the browser executor, as in the web core (`run --xlat off`: the
// interpreter alone). `--profile-in` gives it an earlier run's profile for a warm start (each block made at its first
// meeting), `--profile-out` writes this run's at the end; its counts are printed. `--maker` (Bun, whose scope has the
// web's `Worker`) makes the translator's blocks on a second worker (./maker.mjs) as the web core's LLE worker does; the
// loop then yields after every call so the answers come in (through shared memory, read within a call; `--maker-msg`:
// as messages only, taken between calls). `--warm-ahead N`: how many of a warm start's makings may be in flight ahead
// of their first meeting (0: each at its first meeting). `--makers N`: how many makers (default one).
//
// This side reads the files (the die, the snapshot, the camera's scene) and keeps the clocks from the first call to the
// last (the module's compile, the machine's assembly and the snapshot's restore come before, as for `run`): wall time,
// and CPU time from process.cpuUsage() (user + system, every thread, V8's tier-up compiles included).
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

import { median } from "./stats.mjs";

const USAGE =
  "usage: node run.mjs --dist DIR [--call N] [--profile-in FILE] [--profile-out FILE] [--knobs SPEC] [--xab SPEC [--slice N] [--skip N]] [--mcu-ab N [--mcu-skip K] [--mcu-ab-heads]] [--maker] [--maker-msg] [--makers N] [--warm-ahead N] run DIE --steps N [run's options]";
const argv = process.argv.slice(2);
let dist = null;
let call = 1e6;
let profileIn = null;
let profileOut = null;
let knobs = null;
let xab = null;
let slice = 26e6;
let skip = 2;
let maker = false;
let ring = true;
let warmAhead;
let makers = 1;
let mcuAb = null;
let mcuSkip = 8;
let mcuAbHeads = false;
while (argv.length && argv[0] !== "run") {
  const k = argv.shift();
  if (k === "--dist") {
    dist = argv.shift();
  } else if (k === "--profile-in") {
    profileIn = argv.shift();
  } else if (k === "--profile-out") {
    profileOut = argv.shift();
  } else if (k === "--knobs") {
    // The translator under measurement knobs (`NAME=VALUE,...`, `run --xlat native`'s)
    knobs = argv.shift();
  } else if (k === "--xab") {
    // The in-process A/B: translator A (--knobs, else the node's own) and B (this spec) in turns over the same machine,
    // --slice steps each (a guest second), each turn timed; B/A of the pairs after --skip
    xab = argv.shift();
  } else if (k === "--mcu-ab") {
    // The MCU translator's in-process A/B (with `run --mcu-xlat on` among run's options): paused (A) and running (B) in
    // turns of N steps, A B B A, the first --mcu-skip turns skipped (the blocks' making)
    mcuAb = Number(argv.shift());
  } else if (k === "--mcu-skip") {
    mcuSkip = Number(argv.shift());
  } else if (k === "--mcu-ab-heads") {
    // the A/B's sides: the translator, running in both, offered a run at every plain step's top (A) or only at a head (B)
    mcuAbHeads = true;
  } else if (k === "--slice") {
    slice = Number(argv.shift());
  } else if (k === "--skip") {
    skip = Number(argv.shift());
  } else if (k === "--maker") {
    maker = true;
  } else if (k === "--maker-msg") {
    maker = true;
    ring = false;
  } else if (k === "--warm-ahead") {
    warmAhead = Number(argv.shift());
  } else if (k === "--makers") {
    maker = true;
    makers = Number(argv.shift());
  } else if (k === "--call") {
    call = Number(argv.shift());
  } else {
    console.error(`run.mjs: unknown option ${k}\n${USAGE}`);
    process.exit(2);
  }
}
argv.shift();
if (!dist || !argv.length || !(call > 0)) {
  console.error(USAGE);
  process.exit(2);
}
const args = argv; // run's arguments, the die first
const value = (k) => {
  const i = args.indexOf(k);
  return i >= 0 ? args[i + 1] : undefined;
};
const snapshot = value("--snapshot-in");
// `--snapshot-out FILE`: the machine's snapshot at the run's end, to compare with the native run's
const snapshotOut = value("--snapshot-out");
const camera = value("--camera");
const scene = camera !== undefined && camera !== "pattern" && camera !== "none" ? camera : undefined;

const mod = await import(pathToFileURL(join(dist, "ngfxe_bench.js")).href);
const wasm = readFileSync(join(dist, "ngfxe_bench_bg.wasm"));
mod.initSync({ module: wasm });
let hook = null;
if (maker) {
  if (typeof Worker !== "function") {
    console.error("run.mjs: --maker needs the web's Worker (Bun's; not Node's)");
    process.exit(2);
  }
  const { useMaker } = await import("./maker-hook.mjs");
  const ws = [];
  for (let i = 0; i < makers; i++) {
    const w = new Worker(new URL("./maker.mjs", import.meta.url).href, { type: "module" });
    w.postMessage({ glue: pathToFileURL(join(dist, "ngfxe_bench.js")).href, wasm: new Uint8Array(wasm) });
    ws.push(w);
  }
  hook = useMaker(ws, false, ring, warmAhead);
}
let m;
try {
  m = new mod.Bench(
    readFileSync(args[0]),
    snapshot === undefined ? undefined : readFileSync(snapshot),
    scene === undefined ? undefined : readFileSync(scene),
    args,
  );
} catch (e) {
  console.error(`run.mjs: ${e.message ?? e}`);
  process.exit(1);
}

if (xab !== null && !(typeof m.xlat_xab === "function" && m.xlat_xab(knobs ?? "", xab))) {
  console.error(`run.mjs: --xab ${xab}: not taken (no translator, or a module without LLE mode)`);
  process.exit(1);
}
if (xab === null && knobs !== null && !(typeof m.xlat_knobs === "function" && m.xlat_knobs(knobs))) {
  console.error(`run.mjs: --knobs ${knobs}: not taken (no translator, or a module without LLE mode)`);
  process.exit(1);
}
if (profileIn !== null && !m.xlat_warm(readFileSync(profileIn))) {
  console.error(`run.mjs: --profile-in ${profileIn}: not taken (no translator, or not a profile)`);
  process.exit(1);
}
// The in-process A/B's other translator is warmed from the same profile; a cold B runs 3-4 % slower than A in either
// order (its blocks made at their 1,024th meeting where A's are made at the first)
if (profileIn !== null && xab !== null) {
  m.xlat_swap();
  const taken = m.xlat_warm(readFileSync(profileIn));
  m.xlat_swap();
  if (!taken) {
    console.error(`run.mjs: --profile-in ${profileIn}: not taken by --xab's translator`);
    process.exit(1);
  }
}
const mcuSide = (on) => (mcuAbHeads ? m.mcu_xlat_heads(on) : m.mcu_xlat_pause(!on));
if (
  mcuAb !== null &&
  !(typeof m.mcu_xlat_pause === "function" && (!mcuAbHeads || typeof m.mcu_xlat_heads === "function") && mcuSide(false))
) {
  console.error("run.mjs: --mcu-ab: not taken (no MCU translator: run's --mcu-xlat on)");
  process.exit(1);
}
const s0 = m.steps();
const c0 = process.cpuUsage();
const t0 = performance.now();
// the in-process A/B's turns: [wall s, CPU s] each, A's at the even turns
const turns = [];
// the MCU translator's turns: [wall s, running] each
const mcuTurns = [];
while (!m.done()) {
  if (mcuAb !== null) {
    const on = mcuTurns.length % 4 === 1 || mcuTurns.length % 4 === 2;
    mcuSide(on);
    const end = m.steps() + mcuAb;
    const tw = performance.now();
    while (!m.done() && m.steps() < end) {
      m.run(Math.min(call, end - m.steps()));
    }
    mcuTurns.push([(performance.now() - tw) / 1e3, on]);
    continue;
  }
  if (xab === null) {
    // the web core's slices with a maker (its driver's SLICE_MAKER, SLICE_MAKING while makings wait on the loop)
    m.run(hook && !hook.ring ? Math.min(call, hook.busy() >= 1 ? 26000 : 104000) : call);
    // the maker's answers are messages (or in the ring): a turn of the event loop takes them
    if (hook) await new Promise((ok) => setImmediate(ok));
    continue;
  }
  const end = m.steps() + slice;
  const [tc, tw] = [process.cpuUsage(), performance.now()];
  while (!m.done() && m.steps() < end) {
    m.run(Math.min(call, end - m.steps()));
  }
  const u = process.cpuUsage(tc);
  turns.push([(performance.now() - tw) / 1e3, (u.user + u.system) / 1e6]);
  m.xlat_swap();
}
const wall = (performance.now() - t0) / 1e3;
const c = process.cpuUsage(c0);
const cpu = (c.user + c.system) / 1e6;
const ds = m.steps() - s0;
const rate = (s) => (s > 0 ? ds / s / 1e6 : 0).toFixed(2);
console.log(
  `speed     the run, ${ds} steps: ${rate(wall)} M/s of wall time (${wall.toFixed(3)} s), ` +
    `${rate(cpu)} M/s of CPU time (${cpu.toFixed(3)} s)`,
);
console.log(m.counts());
if (typeof m.proxy === "function") {
  console.log(m.proxy());
}
if (xab !== null) {
  // B/A of each pair's time after the warm-up: wall (this thread's turn) and CPU (every thread's), medians and totals
  const pairs = Math.floor(turns.length / 2);
  const r = (k) => {
    const xs = [];
    let [sa, sb] = [0, 0];
    for (let i = skip; i < pairs; i++) {
      xs.push(turns[2 * i + 1][k] / turns[2 * i][k]);
      sa += turns[2 * i][k];
      sb += turns[2 * i + 1][k];
    }
    const order = xs.slice();
    xs.sort((a, b) => a - b);
    return { med: median(xs), tot: sb / sa, xs, order };
  };
  const [w, c] = [r(0), r(1)];
  console.log(
    `xab       A \`${knobs ?? ""}\` against B \`${xab}\`: ${pairs} pair(s) of ${slice} steps, the first ${skip} skipped; ` +
      `B/A wall median ${w.med.toFixed(4)}, totals ${w.tot.toFixed(4)}; CPU median ${c.med.toFixed(4)}, totals ` +
      `${c.tot.toFixed(4)}; wall ratios ${w.xs.map((x) => x.toFixed(3)).join(" ")}`,
  );
  // The pairs in order (the skipped ones too), so a window -- cold, the steady state -- can be read
  const all = Array.from({ length: pairs }, (_, i) => turns[2 * i + 1][0] / turns[2 * i][0]);
  console.log(`xab       the pairs in order, by the wall: ${all.map((x) => x.toFixed(3)).join(" ")}`);
}
if (mcuAb !== null) {
  // A/B of the pairs' wall time after the skipped turns (A paused, B running: the translator's speed-up)
  const kept = mcuTurns.slice(mcuSkip);
  const a = kept.filter((t) => !t[1]).map((t) => t[0]);
  const b = kept.filter((t) => t[1]).map((t) => t[0]);
  const n = Math.min(a.length, b.length);
  const xs = Array.from({ length: n }, (_, i) => a[i] / b[i]);
  const order = xs.map((x) => x.toFixed(3)).join(" ");
  xs.sort((p, q) => p - q);
  const sum = (v) => v.slice(0, n).reduce((p, q) => p + q, 0);
  console.log(
    `mcuab     ${n} pair(s) of ${mcuAb} steps after ${mcuSkip} turn(s): the translator's speed-up by the wall (A / B) ` +
      `median ${median(xs).toFixed(4)}, totals ${(sum(a) / sum(b)).toFixed(4)}; A ${sum(a).toFixed(3)} s, ` +
      `B ${sum(b).toFixed(3)} s`,
  );
  console.log(`mcuab     the pairs in order: ${order}`);
  m.mcu_xlat_pause(false);
  if (mcuAbHeads) m.mcu_xlat_heads(true);
}
if (typeof m.mcu_xlat === "function") process.stdout.write(m.mcu_xlat());
const xlat = m.xlat();
if (xlat) process.stdout.write(xlat);
if (profileOut !== null) writeFileSync(profileOut, m.xlat_profile());
if (snapshotOut !== undefined) writeFileSync(snapshotOut, m.snapshot());
const stop = m.stop();
if (stop !== undefined) {
  console.log(`stop      ${stop} at step ${m.steps()}`);
}
if (hook) process.exit(0);
