// SPDX-License-Identifier: MPL-2.0
// `run` in a browser's dedicated worker: ngfxe-bench's `run`, with the same arguments and machine (the crate's wasm
// module, src/wasm.rs, built by `cargo xtask bench --wasm`), in headless Chrome (V8) or Playwright's WebKit
// (JavaScriptCore, Safari's engine). It prints the whole-run `speed` line and `run`'s counts at the end, so an A/B reads
// it as it reads `run`:
//
//   node browser.mjs --dist DIR [--engine chrome|webkit] [--call N] [--yield] [--maker] [--profile FILE]
//                    [--profile-in FILE] run DIE --steps N [run's options]
//
// The module, this folder's page (index.html, worker.mjs) and the run's files (the die, the snapshot, the scene) are
// served on a free port of 127.0.0.1 only, to the browser this driver starts: the die and the snapshot are private and
// never served beyond this machine. Wall time is the worker's own, from its first call to its last (the module's
// compile, the machine's assembly and the snapshot's restore come before, as for `run`).
//
// `--yield` yields through a MessageChannel after every call, as the web app's core does between slices.
// `--profile-in FILE` gives LLE mode's DSP translator an earlier run's profile (`run.mjs --profile-out`) for a warm
// start, as run.mjs's `--profile-in` does under Node and Bun; the translator's report is printed at the end. `--maker`
// makes the translator's blocks on a second worker beside the run's (./maker.mjs), as the web core's LLE worker does
// (the run then yields between calls). `--isolated` serves the page cross-origin isolated (COOP and COEP), so the
// maker's answers come through shared memory. `--warm-ahead N`: how many of a warm start's makings may be in flight
// ahead of their first meeting (0: each at its first meeting). `--makers N`: how many makers (default one).
// `--maker-delay MS` holds each answer back a pseudo-random 0..MS ms (an exactness sweep). `--hashes` prints the end
// snapshot's SHA-256. `--profile FILE` (Chrome) writes the worker's CPU profile (CDP's sampling profiler, 100 µs) as a
// .cpuprofile. Chrome is found as tools/browser/cdp.mjs finds it (NGFXE_CHROME); WebKit is Playwright's build
// (Apache-2.0; `npm i playwright && npx playwright install webkit` outside the tree) in the folder NGFXE_PLAYWRIGHT
// names.

import { createServer } from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

import { median } from "./stats.mjs";

const USAGE =
  "usage: node browser.mjs --dist DIR [--engine chrome|webkit] [--call N] [--yield] [--maker] [--isolated] [--warm-ahead N] [--makers N] [--maker-delay MS] [--hashes] [--profile FILE] [--profile-in FILE] run DIE --steps N [run's options]";
const argv = process.argv.slice(2);
const opt = {
  dist: null,
  engine: "chrome",
  call: 1e6,
  yield: false,
  maker: false,
  isolated: false,
  warm: null,
  makers: 1,
  delay: 0,
  hashes: false,
  profile: null,
  profileIn: null,
  mcuAb: null,
  mcuSkip: 8,
  mcuAbHeads: false,
};
while (argv.length && argv[0] !== "run") {
  const k = argv.shift();
  if (k === "--dist") opt.dist = argv.shift();
  else if (k === "--engine") opt.engine = argv.shift();
  else if (k === "--call") opt.call = Number(argv.shift());
  else if (k === "--yield") opt.yield = true;
  else if (k === "--maker") opt.maker = true;
  else if (k === "--isolated") opt.isolated = true;
  else if (k === "--warm-ahead") opt.warm = argv.shift();
  else if (k === "--makers") opt.makers = Number(argv.shift());
  else if (k === "--maker-delay") opt.delay = Number(argv.shift());
  else if (k === "--hashes") opt.hashes = true;
  else if (k === "--profile") opt.profile = argv.shift();
  else if (k === "--profile-in") opt.profileIn = argv.shift();
  // the MCU translator's in-process A/B in the browser (run.mjs's `--mcu-ab`): paused (A) and running (B) in turns of
  // N steps, A B B A, the first --mcu-skip turns skipped (with `--mcu-xlat on` among run's options)
  else if (k === "--mcu-ab") opt.mcuAb = Number(argv.shift());
  else if (k === "--mcu-skip") opt.mcuSkip = Number(argv.shift());
  // the A/B's sides: the translator, running in both, offered a run at every plain step's top (A) or only at a head (B)
  else if (k === "--mcu-ab-heads") opt.mcuAbHeads = true;
  else {
    console.error(`browser.mjs: unknown option ${k}\n${USAGE}`);
    process.exit(2);
  }
}
argv.shift();
if (!opt.dist || !argv.length || !(opt.call > 0) || !["chrome", "webkit"].includes(opt.engine)) {
  console.error(USAGE);
  process.exit(2);
}
const args = argv; // run's arguments, the die first
const value = (k) => {
  const i = args.indexOf(k);
  return i >= 0 ? args[i + 1] : undefined;
};
const camera = value("--camera");
const files = {
  die: args[0],
  snapshot: value("--snapshot-in"),
  scene: camera !== undefined && camera !== "pattern" && camera !== "none" ? camera : undefined,
  profile: opt.profileIn ?? undefined,
};

const here = path.dirname(fileURLToPath(import.meta.url));
const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".mjs": "text/javascript",
  ".js": "text/javascript",
  ".wasm": "application/wasm",
};
const server = createServer((req, res) => {
  const url = new URL(req.url, "http://x");
  const name = decodeURIComponent(url.pathname).replace(/^\/+/, "") || "index.html";
  let file = null;
  if (name.startsWith("f/")) file = files[name.slice(2)] ?? null;
  else if (["index.html", "worker.mjs", "maker.mjs", "maker-hook.mjs", "maker-ring.mjs"].includes(name)) {
    file = path.join(here, name);
  } else if (name === "ngfxe_bench.js" || name === "ngfxe_bench_bg.wasm") file = path.join(opt.dist, name);
  if (!file || !fs.existsSync(file)) {
    res.writeHead(404).end();
    return;
  }
  const isolation = opt.isolated
    ? { "cross-origin-opener-policy": "same-origin", "cross-origin-embedder-policy": "require-corp" }
    : {};
  res.writeHead(200, {
    "content-type": TYPES[path.extname(file)] ?? "application/octet-stream",
    "cache-control": "no-store",
    ...isolation,
  });
  fs.createReadStream(file).pipe(res);
});
await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
const q = new URLSearchParams({
  args: JSON.stringify(args),
  call: String(opt.call),
  yield: opt.yield ? "1" : "0",
  maker: opt.maker ? "1" : "0",
});
if (opt.warm !== null) q.set("warm", String(opt.warm));
q.set("makers", String(opt.makers));
if (opt.delay > 0) q.set("delay", String(opt.delay));
if (opt.hashes) q.set("hashes", "1");
if (opt.mcuAb !== null) q.set("mcuab", String(opt.mcuAb));
if (opt.mcuAbHeads) q.set("mcuabheads", "1");
for (const [k, v] of Object.entries(files)) if (v !== undefined) q.set(k, `/f/${k}`);
const pageUrl = `http://127.0.0.1:${server.address().port}/index.html?${q}`;

let browser;
let read;
let profiling = null;
if (opt.engine === "webkit") {
  const home = process.env.NGFXE_PLAYWRIGHT;
  if (!home) {
    console.error("browser.mjs: --engine webkit needs NGFXE_PLAYWRIGHT (a folder with node_modules/playwright)");
    process.exit(2);
  }
  const pw = await import(pathToFileURL(path.join(home, "node_modules", "playwright", "index.mjs")).href);
  const b = await pw.webkit.launch({ headless: true });
  const page = await b.newPage();
  page.on("console", (m) => console.error(`console: ${m.text()}`));
  await page.goto(pageUrl);
  browser = { close: () => b.close(), product: `WebKit ${b.version()} (Playwright)` };
  read = () => page.evaluate(() => (window.__bench ? { ...window.__bench } : null));
} else {
  const cdpPath = new URL("../../../browser/cdp.mjs", import.meta.url);
  const { launch, openPage } = await import(cdpPath.href);
  const b = await launch({ args: ["--mute-audio"], unthrottled: false });
  if (opt.profile) {
    // the worker's session, when it attaches: its profiler started before the job arrives
    profiling = new Promise((ok) => {
      b.cdp.on((msg) => {
        if (msg.method === "Target.attachedToTarget" && msg.params.targetInfo.type === "worker") {
          const s = msg.params.sessionId;
          b.cdp
            .send("Profiler.enable", {}, s)
            .then(() => b.cdp.send("Profiler.setSamplingInterval", { interval: 100 }, s))
            .then(() => b.cdp.send("Profiler.start", {}, s))
            .then(() => ok(s));
        }
      });
    });
  }
  const page = await openPage(b.cdp, pageUrl, (line) => console.error(line));
  browser = { close: () => b.close(), product: b.product };
  read = () => page.eval("window.__bench ? JSON.parse(JSON.stringify(window.__bench)) : null");
  browser.cdp = b.cdp;
}

let st;
for (;;) {
  st = await read().catch(() => null);
  if (st && st.done) break;
  await new Promise((ok) => setTimeout(ok, 250));
}
if (profiling && st.result) {
  const s = await profiling;
  const { profile } = await browser.cdp.send("Profiler.stop", {}, s);
  fs.writeFileSync(opt.profile, JSON.stringify(profile));
}
await browser.close();
server.close();
if (st.error) {
  console.error(`browser.mjs: ${st.error}`);
  process.exit(1);
}
const r = st.result;
const wall = r.ms / 1e3;
const rate = (s) => (s > 0 ? r.ran / s / 1e6 : 0).toFixed(2);
// the worker's wall time stands for its CPU time too (a dedicated worker on an otherwise idle page), so an A/B reading
// the CPU figure reads the worker's
console.log(
  `speed     the run, ${r.ran} steps: ${rate(wall)} M/s of wall time (${wall.toFixed(3)} s), ` +
    `${rate(wall)} M/s of CPU time (${wall.toFixed(3)} s)`,
);
console.log(
  `browser   ${browser.product}, run's machine in a dedicated worker, calls of ${opt.call} steps` +
    (opt.maker ? `, the translator's blocks made on ${opt.makers} worker(s) beside` : "") +
    (opt.isolated ? " (cross-origin isolated)" : ""),
);
console.log(r.counts);
console.log(r.proxy);
if (r.parts) console.log(r.parts);
if (r.xlat) process.stdout.write(r.xlat);
if (r.mcu) process.stdout.write(r.mcu);
if (r.makings) console.log(`makers    ${r.makings.jobs} jobs; by guest tag ${JSON.stringify(r.makings.by)}`);
if (r.mcuTurns) {
  // A/B of the pairs' wall time after the skipped turns (A paused, B running: the translator's speed-up), as run.mjs's
  const kept = r.mcuTurns.slice(opt.mcuSkip);
  const a = kept.filter((t) => !t[1]).map((t) => t[0]);
  const b = kept.filter((t) => t[1]).map((t) => t[0]);
  const n = Math.min(a.length, b.length);
  const xs = Array.from({ length: n }, (_, i) => a[i] / b[i]);
  const order = xs.map((x) => x.toFixed(3)).join(" ");
  xs.sort((p, q) => p - q);
  const sum = (v) => v.slice(0, n).reduce((p, q) => p + q, 0);
  console.log(
    `mcuab     ${n} pair(s) of ${opt.mcuAb} steps after ${opt.mcuSkip} turn(s): the translator's speed-up by the wall ` +
      `(A / B) median ${median(xs).toFixed(4)}, totals ${(sum(a) / sum(b)).toFixed(4)}; ` +
      `A ${(sum(a) / 1e3).toFixed(3)} s, B ${(sum(b) / 1e3).toFixed(3)} s`,
  );
  console.log(`mcuab     the pairs in order: ${order}`);
}
if (r.snapshot) console.log(`end       step ${r.steps}: snapshot ${r.snapshot}`);
if (r.stop) console.log(`stop      ${r.stop} at step ${r.steps}`);
