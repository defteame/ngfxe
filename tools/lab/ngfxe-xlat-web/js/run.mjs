// SPDX-License-Identifier: MPL-2.0
// The harness from the command line, in Node (V8) or Bun (JavaScriptCore):
//
//   node run.mjs DIR gate WORLD...                    the wasm half: each world's lockstep test (exit 1 on a failure)
//   node run.mjs DIR ab WORLD... [--rounds N] [--cfg SPEC] [--slice N] [--compile async|worker]
//   node run.mjs DIR warm WORLD... [--cfg SPEC]       the warm start: the profile made ahead in batches
//   node run.mjs DIR entry [--runs N]                 a block entry's cost (a loop of 1 and of 16 bundles), linked and not
//   node run.mjs DIR toy [--programs N]               the ARM-shaped toy guest over the browser executor
//   node run.mjs DIR wide                             the 80 K preset over the browser executor
//   node run.mjs DIR copr                             the hardware extensions' bundles over the browser executor
//   node run.mjs DIR mmr                              soft-dual packets reading MMRs through a pointer, over it
//   node run.mjs DIR rptcc                            conditional single repeats over it
//
// DIR holds the built module (ngfxe_xlat_web.js, ngfxe_xlat_web_bg.wasm: `cargo xtask xlat-web build`); a WORLD is a
// recorded world (`.xlw`, private: outside the tree) or a folder of them. SPEC is the harness's `configure`
// (batch=N,flush=N,waiting=interp|safe,chain=0|1,io=any|first|never,hot=N,clean=0|1). `--compile async` compiles the
// executor's modules with WebAssembly.compile (off the run's thread, arriving between slices; --slice defaults to
// 200000 then), `--compile worker` on a second thread (a worker_threads Worker; the compiled WebAssembly.Module posted
// back). Each result is a JSON line.

import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { ab, compiler, warm } from "./harness.mjs";
import { worldsOf } from "./worlds.mjs";

const USAGE =
  "usage: run.mjs DIR gate|ab|warm WORLD... [--rounds N] [--cfg SPEC] [--slice N] [--compile async|worker] | run.mjs DIR entry [--runs N] | run.mjs DIR toy [--programs N] | run.mjs DIR wide|copr|mmr|rptcc";
const argv = process.argv.slice(2);
const [dir, cmd] = argv;
if (!dir || !["gate", "ab", "warm", "entry", "toy", "wide", "copr", "mmr", "rptcc"].includes(cmd)) {
  console.error(USAGE);
  process.exit(2);
}
const worlds = [];
const opt = { rounds: 5, cfg: "", slice: 0, compile: "sync", runs: 2000000 };
for (let i = 2; i < argv.length; i++) {
  const a = argv[i];
  if (a === "--rounds") opt.rounds = Number(argv[++i]);
  else if (a === "--cfg") opt.cfg = argv[++i];
  else if (a === "--slice") opt.slice = Number(argv[++i]);
  else if (a === "--compile") opt.compile = argv[++i];
  else if (a === "--runs") opt.runs = Number(argv[++i]);
  else if (a === "--programs") opt.programs = Number(argv[++i]);
  else if (a.startsWith("--")) {
    console.error(`run.mjs: unknown option ${a}\n${USAGE}`);
    process.exit(2);
  } else worlds.push(...worldsOf(a));
}
if (opt.compile !== "sync" && !opt.slice) opt.slice = 200000;

const engine = typeof Bun !== "undefined" ? `Bun ${Bun.version} (JavaScriptCore)` : `Node ${process.version} (V8)`;
const glue = await import(pathToFileURL(path.join(dir, "ngfxe_xlat_web.js")).href);
await glue.default({ module_or_path: fs.readFileSync(path.join(dir, "ngfxe_xlat_web_bg.wasm")) });
const say = (o) => console.log(JSON.stringify(o));
say({ kind: "engine", engine, cmd, ...opt });

const yieldNow = () => new Promise((ok) => setImmediate(ok));

/// Node's second thread for the compiler (harness.mjs's `compiler`): a worker_threads Worker over compile-worker.mjs,
/// which does not keep the process alive.
async function compileWorker() {
  const { Worker } = await import("node:worker_threads");
  return (got) => {
    const w = new Worker(new URL("./compile-worker.mjs", import.meta.url));
    w.on("message", ({ t, module }) => got(t, module));
    w.unref();
    return (message, transfer) => w.postMessage(message, transfer);
  };
}

const legs = {
  toy: () => (opt.programs ? glue.toy_run(opt.programs) : glue.toy_gate()),
  wide: glue.wide_gate,
  copr: glue.copr_gate,
  mmr: glue.mmr_gate,
  rptcc: glue.rptcc_gate,
};
if (legs[cmd]) {
  const t = JSON.parse(legs[cmd]());
  say({ engine, ...t });
  process.exit(t.ok ? 0 : 1);
}

if (cmd === "entry") {
  for (const bundles of [1, 16]) {
    for (const line of glue.entry(bundles, opt.runs).trim().split(/\n/)) say({ engine, ...JSON.parse(line) });
  }
  process.exit(0);
}

let failed = 0;
for (const file of worlds) {
  const h = new glue.Harness(new Uint8Array(fs.readFileSync(file)));
  if (opt.cfg) h.configure(opt.cfg);
  if (opt.compile !== "sync") {
    const c = compiler(opt.compile, await compileWorker());
    h.set_compiler(c.submit, c.poll);
  }
  const name = path.basename(file);
  if (cmd === "gate") {
    const g = JSON.parse(h.gate());
    say({ kind: "gate", file: name, engine, ...g });
    if (!g.ok) failed++;
  } else if (cmd === "ab") {
    await ab(h, { rounds: opt.rounds, slice: opt.slice, yieldNow, say: (o) => say({ file: name, ...o }) });
  } else {
    await warm(h, { say: (o) => say({ file: name, ...o }) });
  }
  h.free();
}
if (cmd === "gate") {
  say({ kind: "gate-summary", engine, worlds: worlds.length, failed });
  process.exit(failed ? 1 : 0);
}
