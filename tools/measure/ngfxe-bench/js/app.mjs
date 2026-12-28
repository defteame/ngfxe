// SPDX-License-Identifier: MPL-2.0
// `run` in the web app's core in a browser (the target: the worker placement at >= 26 M steps/s on every busy class).
// It takes ngfxe-bench's `run` arguments and runs them as the core's probe in headless Chrome (or Playwright's WebKit):
//
//   - the web build is served from DIST on a free loopback port and the web app opened at app/;
//   - the die, the held snapshot and the camera's scene go to the app's probe hook (`window.__ngfxe.probe`, over
//     `@ngfxe/core`'s `probe`) as files a person picked, through a file input this driver adds to the page;
//   - the session runs in the core's dedicated worker, unpaced, in slices of 1 M steps with a MessageChannel yield
//     between them (the phone's own placement), with no landmark set, as `run` runs and the held states were taken;
//   - the whole-run `speed` line is printed at the end, so an A/B reads it as it reads `run`'s.
//
//   node app.mjs (--dist DIR | --url URL) [--engine chrome|webkit] [--family NAME] [--xlat on|off|ab]
//                  [--mcu-xlat on|off|ab] [--switch NAME] [--speed-off NAME]... [--speed-on NAME]... [--maker on|off|ab|rounds]
//                  [--ring on|off|ab] [--slice N] [--makers N] [--not-isolated] [--rounds N] [--hashes] [--sounds] [--stamp N]
//                  [--then STEPS[@DIE][+snap]]... [--profile FILE] [--chrome-arg ARG]... [--draws]
//                  run DIE --steps N [--snapshot-in FILE] [--net off|gprs=1] [--camera FILE|pattern|none]
//                  [--keys SPEC] [--quiet] [--dsp hle|lle] [--store-in FILE] [--store-out FILE]
//
// `--family NAME` runs the core in that family's machine module (`tiku`: the 6230's, which runs every phone), as a page
// that holds one of its phones does: every family offered and that one kept in the page's storage.
//
// `--dsp lle` runs the phone's own DSP code: the page loads the core's LLE module (`?dsp=lle`) and the probe asks for
// LLE mode, so the bench's LLE classes run in the browser as `run --dsp lle` runs natively. A die's other media go with it
// as `run` finds them, the files beside it named by their slots (the 6230's `final.nand` beside `final.nor`, a memory
// card's `final.mmc`).
//
// LLE mode's DSP is translated there by default (the browser executor in the core's worker). `--xlat off` asks the probe
// for the interpreter alone; `--xlat ab` runs the two alternately in one page, `--rounds` times each (a line a run: its
// speed against real time, 26 M steps a guest second, and the translator's counts; then the medians). `--hashes` prints
// each run's end (the snapshot of the whole machine, the die and the sound's hash of each second), which must be the same
// for every run. `--sounds` gives the machine its built-in sounds as the app does (a call's far end speaks); without it
// they are silent.
// `--mcu-xlat on|off` asks the probe for the MCU's translator on or off (the node's speed switch `mcu-xlat` in the
// request's `speed`; left out, the core's build decides); `--mcu-xlat ab` runs the two alternately in one page (the
// interpreted MCU first in odd rounds), printing the lines that count the translator's runs after each. `--switch NAME`
// turns another of the node's speed switches the same way (`--switch ctsi-edges --mcu-xlat ab`: the switch on and off
// alternately, the pairs' median ratio). `--speed-off NAME` (again for more) turns the node's speed switch NAME off in
// each run's request (`mcu-wait`: the 6230's MCU runs its waiting loops, for a lever's A/B against a run without it);
// `--speed-on NAME` turns one on (`mcu-lead.always-back`, off as the 6230's node is built). `--engine webkit` runs the
// app in Playwright's WebKit (Safari's engine; `NGFXE_PLAYWRIGHT` names the folder holding its node_modules), which
// gives wall time only.
//
// The translator's blocks are made on a second worker beside the core's by default. `--maker off` opens the app with
// `?xlatmaker=off` (the core's worker makes them itself); `--maker ab` opens both pages and runs them alternately,
// `--rounds` times each (translated; a line a run, then the medians and whether every end is the same);
// `--maker rounds` lets a making ask the maker for a further round (`?xlatmaker=rounds`). `--makers N` starts N makers
// on the maker's page (`?xlatmakers=N`; else the app's own count). `--slice N` sets the probe's slice length in steps
// (default 1 M, the app's full speed; the paced app runs 4 ms of guest time a slice, 104,000 steps).
//
// The app is served with the build's own headers (the `_headers` `cargo xtask web` writes beside each page, read by
// tools/browser/site-headers.mjs): the site's CSP, cross-origin isolated as its servers serve it (COOP `same-origin`,
// COEP `require-corp`, CORP `same-origin`), so the maker's answers come back through shared memory within a slice.
// `--not-isolated` serves it without those three, so the answers come as messages (`--isolated` is the default).
// `--ring off` opens the app with `?xlatring=off` (the maker's answers as messages on the isolated page); `--ring ab`
// opens both and runs them alternately, the ring against messages in one browser. `--url URL` runs the app a server
// already serves (the Docker stack, with the real app's headers) instead of serving DIST. Each page's isolation is read,
// not assumed: the page's `crossOriginIsolated`, and whether the core's worker's maker answers through the ring.
//
// `--then STEPS[@DIE][+snap]` (again for more) runs the probe once more in the same page after the run, from the die's
// start (DIE, else the run's; with `+snap` from the run's `--snapshot-in` instead) for STEPS steps: the phone before
// closed and the next started in the same core's worker, with
// the maker still holding the makings of the one before when the run before was short (a phone restarted, another
// started). Each prints its speed, its stop if any, and with `--hashes` its end. `--profile FILE` (Chrome) records the
// core's worker's CPU profile over the first run into FILE (a `.cpuprofile`; a named build, `NGFXE_WASM_NAMES`, names
// its functions).
//
// `--store-in FILE` gives the session's translators a store an earlier run kept, taken as a phone's next start takes
// its store, and `--store-out FILE` keeps the records of the blocks they make from the start and writes the store they
// come to (the last run's, with `--rounds`) to FILE, as `run --store-in`, `--store-out` do natively: a phone's first
// start against its next. Both are kept under the web build's identity (its version and the SHA-256 of its core's
// module), so a store another build kept is refused, said on a `store` line. The `--then` runs take and keep none.
//
// `--stamp N` asks the probe to stamp the worker's clock at the end of each slice that crosses another N steps from the
// start (`ProbeRequest::stamp`; 26000000: each guest second) and prints them as a `stamps` line (`<steps>:<ms>` each);
// with 26 M a stamp it also prints the run's 20 gs window rates (`windows`: a call's cold 0-20 gs and its steady state
// 40-60 gs, 108), read from one run.
//
// `--chrome-arg ARG` (again for more) starts Chrome with one more argument (`--disable-direct-composition` where the
// computer's screen is off), and `--draws` prints the page's drawing rate before and after the runs (`draws`, frames a
// second; about ten while the frame clock is limited, which it is here: the page draws nothing over a run).
//
// Wall time is the worker's own, from its first slice to its last; the session's opening and the snapshot's restore
// come before it, as for `run`. CPU time is the renderer processes' (CDP's SystemInfo.getProcessInfo) from the request
// to the answer: the worker's thread, the page's idle main thread, V8's compiles and the session's opening.
import { createServer } from "node:http";
import { existsSync } from "node:fs";
import { readFile, writeFile } from "node:fs/promises";
import { basename, extname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { launch, openPage, until } from "../../../browser/cdp.mjs";
import { siteHeaders } from "../../../browser/site-headers.mjs";
import { median, runLines } from "./stats.mjs";

const USAGE =
  "usage: node app.mjs (--dist DIR | --url URL) [--engine chrome|webkit] [--family NAME] [--xlat on|off|ab] [--mcu-xlat on|off|ab] [--switch NAME] [--speed-off NAME]... [--speed-on NAME]... [--chrome-arg ARG]... [--draws] [--maker on|off|ab|rounds] [--ring on|off|ab] [--makers N] [--slice N] [--not-isolated] [--rounds N] [--hashes] [--sounds] [--stamp N] [--then STEPS[@DIE][+snap]]... [--profile FILE] run DIE " +
  "--steps N [--snapshot-in FILE] [--net off|gprs=1] [--camera FILE|pattern|none] [--keys SPEC] [--quiet] " +
  "[--dsp hle|lle] [--store-in FILE] [--store-out FILE]";
const argv = process.argv.slice(2);
let dist = null;
let engine = "chrome";
let xlat = null;
let mcuXlat = null;
const speedOff = [];
const speedOn = [];
const chromeArgs = [];
let draws = false;
let family = null;
// the node's speed switch `--mcu-xlat` turns
let switchName = "mcu-xlat";
let maker = "on";
let slice = 0;
let makers = 0;
let isolated = true;
let ring = "on";
let at = null;
let rounds = 1;
let hashes = false;
let sounds = false;
let stamp = 0;
const thens = [];
let profile = null;
while (argv.length && argv[0] !== "run") {
  const k = argv.shift();
  if (k === "--dist") {
    dist = argv.shift();
  } else if (k === "--engine") {
    engine = argv.shift();
  } else if (k === "--xlat") {
    xlat = argv.shift();
  } else if (k === "--mcu-xlat") {
    mcuXlat = argv.shift();
  } else if (k === "--speed-off") {
    speedOff.push(String(argv.shift()));
  } else if (k === "--speed-on") {
    speedOn.push(String(argv.shift()));
  } else if (k === "--chrome-arg") {
    chromeArgs.push(String(argv.shift()));
  } else if (k === "--draws") {
    draws = true;
  } else if (k === "--family") {
    family = argv.shift();
  } else if (k === "--switch") {
    switchName = argv.shift();
  } else if (k === "--maker") {
    maker = argv.shift();
  } else if (k === "--slice") {
    slice = Number(argv.shift());
  } else if (k === "--isolated") {
    isolated = true;
  } else if (k === "--not-isolated") {
    isolated = false;
  } else if (k === "--ring") {
    ring = argv.shift();
  } else if (k === "--url") {
    at = argv.shift();
  } else if (k === "--makers") {
    makers = Number(argv.shift());
  } else if (k === "--rounds") {
    rounds = Math.max(1, Number(argv.shift()) || 1);
  } else if (k === "--hashes") {
    hashes = true;
  } else if (k === "--sounds") {
    sounds = true;
  } else if (k === "--stamp") {
    stamp = Number(argv.shift());
  } else if (k === "--then") {
    // STEPS[@DIE][+snap]: `+snap` restores the run's own snapshot first (a held state opened again)
    const t = String(argv.shift());
    const snap = t.endsWith("+snap");
    const [n, d] = (snap ? t.slice(0, -5) : t).split("@");
    thens.push({ steps: Number(n), die: d || null, snap });
  } else if (k === "--profile") {
    profile = argv.shift();
  } else {
    console.error(`app.mjs: unknown option ${k}\n${USAGE}`);
    process.exit(2);
  }
}
argv.shift();
if (
  (!dist && !at) ||
  !argv.length ||
  !["chrome", "webkit"].includes(engine) ||
  ![null, "on", "off", "ab"].includes(xlat) ||
  ![null, "on", "off", "ab"].includes(mcuXlat) ||
  !["on", "off", "ab", "rounds"].includes(maker) ||
  !["on", "off", "ab"].includes(ring) ||
  !(slice >= 0) ||
  !(stamp >= 0) ||
  thens.some((t) => !(t.steps > 0)) ||
  (profile !== null && engine !== "chrome") ||
  [maker === "ab", xlat === "ab", ring === "ab", mcuXlat === "ab"].filter((x) => x).length > 1
) {
  console.error(USAGE);
  process.exit(2);
}
/// A run's end, the same for every way of running it: the machine, the die and each second of its sound, hashed (one with
/// no sample louder than none said to be silent).
const endOf = (res) => {
  const heard = (res.sound ?? []).map((s) => s.fnv + (s.peak > 0 ? "" : " silent"));
  return `step ${res.steps}: snapshot ${res.snapshot_sha256}, die ${res.die_sha256}, sound ${heard.join(", ") || "none"}`;
};
const die = argv[0];
// no landmark set, as `run` runs (the held states were taken without one)
const request = { steps: 0, image: basename(die), quiet: false, no_hashes: !hashes, no_landmarks: true };
if (sounds) request.sounds = true;
if (slice > 0) request.slice = slice;
if (stamp > 0) request.stamp = stamp;
let snapshot = null;
let scene = null;
// the translators' store taken (`--store-in`) and the file the one kept goes to (`--store-out`)
let storeIn = null;
let storeOut = null;
for (let i = 1; i < argv.length; i++) {
  const k = argv[i];
  const v = () => argv[++i];
  switch (k) {
    case "--steps":
      request.steps = Number(v());
      break;
    case "--snapshot-in": {
      const f = v();
      request.snapshot = basename(f);
      snapshot = resolve(f);
      break;
    }
    case "--net":
      request.net = v();
      break;
    case "--camera": {
      const c = v();
      request.camera = c;
      if (c !== "pattern" && c !== "none") {
        scene = resolve(c);
      }
      break;
    }
    case "--keys":
      request.keys = v();
      break;
    case "--quiet":
      request.quiet = true;
      break;
    case "--dsp": {
      const d = v();
      if (d !== "hle" && d !== "lle") {
        console.error(`app.mjs: --dsp ${d}: the browser runs hle or lle\n${USAGE}`);
        process.exit(2);
      }
      request.dsp = d;
      break;
    }
    case "--speed-every":
      v(); // the whole-run line is always printed
      break;
    case "--store-in": {
      const f = v();
      request.store = basename(f);
      storeIn = resolve(f);
      break;
    }
    case "--store-out":
      storeOut = resolve(v());
      request.keep_store = true;
      break;
    default:
      console.error(`app.mjs: ${k} is not an option the browser's probe takes\n${USAGE}`);
      process.exit(2);
  }
}
if (!(request.steps > 0)) {
  console.error(`app.mjs: run needs --steps\n${USAGE}`);
  process.exit(2);
}
// the page holds the file it was given as picked: a store written over it would not read again in a later run
if (storeIn !== null && storeIn === storeOut) {
  console.error(
    `app.mjs: --store-in and --store-out name one file (${storeIn}): give the kept store another\n${USAGE}`,
  );
  process.exit(2);
}
// the die's other media, as `run` finds them: the files beside it named by their slots (the 6230's `final.nand` beside
// `final.nor`, and a memory card's `final.mmc` where one is in its slot)
const beside = [".nand", ".mmc"].map((x) => resolve(die).replace(/\.[^./\\]*$/, "") + x).filter((f) => existsSync(f));
if (beside.length > 0) request.media = beside.map((f) => basename(f));
// the input's files in order: the image, then the snapshot, the scene, the die's other media and the store when there
// are; then each `--then`'s die and its other media
const files = [
  resolve(die),
  ...(snapshot ? [snapshot] : []),
  ...(scene ? [scene] : []),
  ...beside,
  ...(storeIn ? [storeIn] : []),
];
for (const t of thens) {
  const d = resolve(t.die ?? die);
  const other = [".nand"].map((x) => d.replace(/\.[^./\\]*$/, "") + x).filter((f) => existsSync(f));
  t.at = files.length;
  t.media = other.length;
  t.image = basename(d);
  t.mediaNames = other.map((f) => basename(f));
  files.push(d, ...other);
}

// the web build's files with the build's own headers (without isolation's three when not isolated), and this runner's
// media types and `no-cache` over them; a folder's page for a path ending in `/`; no links, as the probe needs none
const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".wasm": "application/wasm",
  ".json": "application/json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".webp": "image/webp",
  ".ini": "text/plain; charset=utf-8",
};
const ISOLATION = ["cross-origin-opener-policy", "cross-origin-embedder-policy", "cross-origin-resource-policy"];
const buildHeaders = dist ? siteHeaders(resolve(dist)) : () => ({});
/** The build's headers of an answer for `path`, as this run serves them: without isolation's three when not
 *  isolated. */
const headersFor = (path) =>
  Object.fromEntries(
    Object.entries(buildHeaders(path)).filter(([k]) => isolated || !ISOLATION.includes(k.toLowerCase())),
  );
const server = createServer(async (req, res) => {
  const asked = decodeURIComponent(new URL(req.url, "http://x").pathname);
  const headers = headersFor(asked);
  let path = asked.replace(/^\/+/, "");
  if (path === "" || path.endsWith("/")) {
    path += "index.html";
  }
  if (path.split(/[\\/]/).some((p) => p === ".." || p.includes(":"))) {
    res.writeHead(403, headers).end();
    return;
  }
  try {
    const body = await readFile(join(dist, path));
    res.writeHead(200, {
      ...headers,
      "Content-Type": TYPES[extname(path)] ?? "application/octet-stream",
      "Cache-Control": "no-cache",
    });
    res.end(body);
  } catch {
    res.writeHead(404, headers).end();
  }
});
if (!at) await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
const base = at ? new URL(at).href : `http://127.0.0.1:${server.address().port}/app/`;
// a page's address: the maker's page (`withMaker`) or the core's own making's, and whether the maker's answers may
// come through the ring (`withRing`)
const urlOf = (withMaker, withRing = ring !== "off") => {
  const u = new URL(base);
  const q = u.searchParams;
  // always named: the page's own default is the phone's own DSP code, the bench's the request's
  q.set("dsp", request.dsp === "lle" ? "lle" : "hle");
  // a family's machine module (`--family`): every family offered, that one kept as the page keeps it
  if (family !== null) for (const flag of ["early", "next"]) q.set(`flag.models.${flag}`, "on");
  if (!withMaker) q.set("xlatmaker", "off");
  else if (maker === "rounds") q.set("xlatmaker", "rounds");
  if (withMaker && makers > 0) q.set("xlatmakers", String(makers));
  if (withMaker && !withRing) q.set("xlatring", "off");
  return u.href;
};

/** Evaluated in the core's worker: whether the worker is cross-origin isolated and its maker's answers come through
 *  the ring, and the makers' time making and the engine's compile time on the core's worker so far (ms). */
const MAKER_STATE = `(() => {
  const h = self.ngfxeXlatMaker;
  return {
    isolated: self.crossOriginIsolated === true,
    maker: !!h,
    alive: h ? h.alive : null,
    ring: h ? h.ring : null,
    answers: h && h.answers ? { ...h.answers } : null,
    busyMs: h && typeof h.busyMs === "number" ? h.busyMs : null,
    compileMs: h && typeof h.compileMs === "number" ? h.compileMs : null,
  };
})()`;

/** The frames the page draws in a second (`--draws`). */
const DRAWS = `new Promise((ok) => {
  let first = null;
  let n = 0;
  const frame = (t) => {
    if (first === null) first = t;
    else n += 1;
    if (t - first < 1000) requestAnimationFrame(frame);
    else ok(Math.round((n * 10000) / (t - first)) / 10);
  };
  requestAnimationFrame(frame);
})`;

/** The page, in Chrome over CDP or in Playwright's WebKit: its state, a file input's files, an expression's value (a
 *  promise awaited), the renderers' CPU time (Chrome only), and its core worker's maker (`maker()`: MAKER_STATE's
 *  answer, null without an LLE worker). */
async function open(url) {
  if (engine === "webkit") {
    const home = process.env.NGFXE_PLAYWRIGHT;
    if (!home) throw new Error("--engine webkit needs NGFXE_PLAYWRIGHT (a folder with node_modules/playwright)");
    const pw = await import(pathToFileURL(join(home, "node_modules", "playwright", "index.mjs")).href);
    const wb = await pw.webkit.launch({ headless: true });
    const page = await wb.newPage();
    await page.goto(url);
    return {
      product: `WebKit ${wb.version()} (Playwright)`,
      state: () => page.evaluate(() => (window.__ngfxe ? window.__ngfxe.state() : null)).catch(() => null),
      eval: (e) => page.evaluate(e),
      setFiles: (id, fs) => page.setInputFiles(`#${id}`, fs),
      cpu: null,
      maker: async () => {
        for (const w of page.workers().reverse()) {
          if (!/worker-(lle|tiku|wd2|upp-omap1)/.test(w.url())) continue;
          const v = await w.evaluate(MAKER_STATE).catch(() => null);
          if (v) return v;
        }
        return null;
      },
      close: () => wb.close(),
    };
  }
  // the frame rate stays limited: the page is idle while the worker runs, and an unlimited frame clock would spend a
  // core on it
  const cb = await launch({ args: ["--mute-audio", ...chromeArgs], unthrottled: false });
  const p = await openPage(cb.cdp, url);
  return {
    product: cb.product,
    state: () => p.state(),
    eval: async (e) => {
      const r = await p.send("Runtime.evaluate", {
        expression: e,
        awaitPromise: true,
        returnByValue: true,
        userGesture: true,
      });
      if (r.exceptionDetails) {
        throw new Error(`the probe hook: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
      }
      return r.result.value;
    },
    setFiles: (id, fs) => p.setFiles(id, fs),
    // the LLE worker that answers (the last attached first: a worker the page replaced may still be listed)
    maker: async () => {
      for (const w of p.workers().reverse()) {
        if (w.type !== "worker" || !/worker-(lle|tiku|wd2|upp-omap1)/.test(w.url)) continue;
        const v = await p.evalIn(w.session, MAKER_STATE).catch(() => null);
        if (v) return v;
      }
      return null;
    },
    cpu: async () => {
      const { processInfo } = await cb.cdp.send("SystemInfo.getProcessInfo");
      return processInfo.filter((x) => x.type === "renderer").reduce((a, x) => a + x.cpuTime, 0);
    },
    // the core's worker's CPU profile (`--profile`): started on its session, stopped into its JSON
    profiler: async () => {
      const w = p
        .workers()
        .reverse()
        .find((x) => x.type === "worker" && /worker-(lle|tiku|wd2|upp-omap1)/.test(x.url));
      if (!w) throw new Error("--profile: no core's worker to profile");
      await cb.cdp.send("Profiler.enable", {}, w.session);
      await cb.cdp.send("Profiler.setSamplingInterval", { interval: 500 }, w.session);
      await cb.cdp.send("Profiler.start", {}, w.session);
      return async () => (await cb.cdp.send("Profiler.stop", {}, w.session)).profile;
    },
    close: () => cb.close(),
  };
}

/** A page of the app opened and made ready for the probe (its file input holding the run's files). */
async function ready(url) {
  const p = await open(url);
  const started = () =>
    until(
      async () => {
        const s = await p.state();
        return s && s.phase !== "starting" && !s.model.scanning ? s : null;
      },
      60000,
      "the web app's launcher",
    );
  let s = await started();
  // a family's machine module: the page keeps the family (`ngfxe.family`) and starts that module when opened again
  if (family !== null && s.phase === "ready") {
    await p.eval(`localStorage.setItem("ngfxe.family", ${JSON.stringify(family)})`);
    await p.eval("setTimeout(() => location.reload(), 0)");
    await new Promise((ok) => setTimeout(ok, 2000));
    s = await started();
  }
  if (s.phase !== "ready") {
    throw new Error(`the web app did not start: ${s.startError}`);
  }
  // the probe's picker: a file input of this driver's, never shown
  await p.eval(`(() => {
    const i = document.createElement("input");
    i.type = "file";
    i.multiple = true;
    i.id = "bench_probe";
    i.hidden = true;
    document.body.append(i);
  })()`);
  await p.setFiles("bench_probe", files);
  // its isolation as read: the page's, and in LLE mode its core's worker's maker
  p.isolated = await p.eval("globalThis.crossOriginIsolated === true");
  p.makerState =
    request.dsp === "lle"
      ? await until(async () => (await p.maker().catch(() => null)) ?? null, 30000, "the LLE worker's maker").catch(
          () => null,
        )
      : null;
  return p;
}

/** The store a run kept (`--store-out`), taken from the page in pieces and written to its file; a run that kept none
 *  (its machine without translators) says so. */
async function keptStore(pg, res) {
  const n = res.store_bytes ?? 0;
  if (!(n > 0)) {
    console.log("store     the run kept no store (its machine has no translators)");
    return;
  }
  const parts = [];
  const PIECE = 4 << 20;
  for (let at = 0; at < n; at += PIECE) {
    const b64 = await pg.eval(`(async () => {
      const a = new Uint8Array(await window.__benchStore.slice(${at}, ${at + PIECE}).arrayBuffer());
      let s = "";
      for (let i = 0; i < a.length; i += 0x8000) s += String.fromCharCode.apply(null, a.subarray(i, i + 0x8000));
      return btoa(s);
    })()`);
    parts.push(Buffer.from(b64, "base64"));
  }
  const bytes = Buffer.concat(parts);
  if (bytes.length !== n) throw new Error(`the store kept: ${bytes.length} of ${n} bytes taken from the page`);
  await writeFile(storeOut, bytes);
  console.log(`store     kept: ${n} bytes, written to ${storeOut}`);
}

/** How a page's maker answers, as text: the ring, messages, or none. */
const howOf = (p) =>
  p.makerState === null
    ? "no maker"
    : !p.makerState.maker
      ? "no maker (the core's worker makes its blocks)"
      : p.makerState.ring
        ? "the maker's answers through the ring (shared memory)"
        : "the maker's answers as messages";

let b;
let pages = [];
let code = 0;
try {
  // one page; with `--maker ab` two: the second worker's (`m`) and the core's own making's (`w`); with `--ring ab` two:
  // the maker's answers through the ring (`m`) and as messages
  const withMaker = maker !== "off";
  b = await ready(urlOf(withMaker));
  pages = [b];
  const other = maker === "ab" ? await ready(urlOf(false)) : ring === "ab" ? await ready(urlOf(true, false)) : null;
  if (other) pages.push(other);
  for (const pg of pages) {
    console.log(`page      ${pg === b ? "a" : "b"}: crossOriginIsolated ${pg.isolated}; ${howOf(pg)}`);
  }
  // the runs: one as asked, or the interpreter and the translator alternately (the translator first in even rounds),
  // or the second worker's making and the core's own alternately
  // (each run's MCU translator: as asked, or both alternately)
  const plan = [];
  const mx = mcuXlat === null || mcuXlat === "ab" ? null : mcuXlat === "on";
  for (let k = 1; k <= rounds; k++) {
    if (xlat === "ab") plan.push(...(k % 2 ? [false, true] : [true, false]).map((x) => [k, x, withMaker, mx]));
    else if (maker === "ab" || ring === "ab")
      plan.push(...(k % 2 ? [true, false] : [false, true]).map((m) => [k, true, m, mx]));
    else if (mcuXlat === "ab")
      plan.push(
        ...(k % 2 ? [false, true] : [true, false]).map((u) => [k, xlat === null ? null : xlat === "on", withMaker, u]),
      );
    else plan.push([k, xlat === null ? null : xlat === "on", withMaker, mx]);
  }
  const done = [];
  const drawn = draws ? await b.eval(DRAWS) : null;
  for (const [k, x, m, u] of plan) {
    const pg = (maker === "ab" || ring === "ab") && !m ? other : b;
    let req = x === null ? request : { ...request, xlat: x };
    if (u !== null) req = { ...req, speed: [{ name: switchName, on: u }] };
    if (speedOff.length > 0 || speedOn.length > 0)
      req = {
        ...req,
        speed: [
          ...(req.speed ?? []),
          ...speedOn.map((name) => ({ name, on: true })),
          ...speedOff.map((name) => ({ name, on: false })),
        ],
      };
    const c0 = pg.cpu ? await pg.cpu() : 0;
    // the core's worker's CPU profile over the first run (`--profile`)
    let stopProfile = profile !== null && done.length === 0 ? await pg.profiler() : null;
    // the probe's whole call: the session's opening and the snapshot's restore before the first slice, and the answer
    // after the last (the phone's start, which the run's own wall time leaves out)
    const tc = performance.now();
    const value = await pg.eval(`(async () => {
      const f = document.getElementById("bench_probe").files;
      const more = {};
      let n = 1;
      if (${snapshot ? "true" : "false"}) more.snapshot = f[n++];
      if (${scene ? "true" : "false"}) more.scene = f[n++];
      more.media = Array.from(f).slice(n, n + ${beside.length});
      if (${storeIn ? "true" : "false"}) more.store = f[n + ${beside.length}];
      const r = await window.__ngfxe.probe(${JSON.stringify(req)}, f[0], more);
      // the store kept stays in the page for this driver to take in pieces (keptStore)
      window.__benchStore = r.kept_store ?? null;
      delete r.kept_store;
      return JSON.stringify(r);
    })()`);
    const callMs = performance.now() - tc;
    if (stopProfile) {
      await writeFile(profile, JSON.stringify(await stopProfile()));
      stopProfile = null;
      console.log(`profile   the core's worker over run ${k}: ${profile}`);
    }
    const c = pg.cpu ? (await pg.cpu()) - c0 : 0;
    const res = JSON.parse(value);
    if (res.error) {
      throw new Error(res.error);
    }
    done.push({ k, x, m, u, res });
    if (res.store) console.log(res.store);
    if (storeOut !== null) await keptStore(pg, res);
    const wall = res.ms / 1e3;
    const rate = (t) => (t > 0 ? res.ran / t / 1e6 : 0).toFixed(2);
    if (plan.length === 1) {
      console.log(
        `speed     the run, ${res.ran} steps: ${rate(wall)} M/s of wall time (${wall.toFixed(3)} s), ` +
          (b.cpu ? `${rate(c)} M/s of CPU time (${c.toFixed(3)} s)` : "no CPU time (WebKit)"),
      );
      console.log(
        `start     the probe's call ${callMs.toFixed(1)} ms, its run ${res.ms.toFixed(1)} ms: ` +
          `${(callMs - res.ms).toFixed(1)} ms outside the run (the session's opening, the restore, the answer)`,
      );
    } else {
      const rt = wall > 0 ? res.ran / 26e6 / wall : 0;
      const what =
        mcuXlat === "ab"
          ? switchName !== "mcu-xlat"
            ? `${switchName} ${u ? "on" : "off"}`
            : u
              ? "the MCU's code translated"
              : "the MCU's code interpreted"
          : maker === "ab"
            ? m
              ? "blocks made on the second worker"
              : "blocks made in the core's worker"
            : ring === "ab"
              ? m
                ? "the maker's answers through the ring"
                : "the maker's answers as messages"
              : x === null
                ? "as the page asks"
                : x
                  ? "translated"
                  : "interpreted";
      console.log(
        `run       round ${k}, ${what}: ${res.ran} steps, ${rate(wall)} M/s of wall time (${wall.toFixed(3)} s), ` +
          `${rt.toFixed(3)}x real time`,
      );
    }
    const lines = (res.xlat ?? "").split(/\r?\n/);
    const first = lines[0];
    if (first) console.log(`xlat      ${first.replace(/^xlat\s+/, "")}`);
    for (const l of lines.slice(1).filter((l) => /^xlat\s+\d+ block entries/.test(l)))
      console.log(`xlat      ${l.replace(/^xlat\s+/, "")}`);
    for (const l of lines.filter((l) => /^xlat\s+wasm:/.test(l))) console.log(`xlat      ${l.replace(/^xlat\s+/, "")}`);
    // a processor of the phone's that ran in a second worker: how often it was there, and why it came back
    for (const l of lines.filter((l) => /\btwo-cores out /.test(l))) console.log(`second    ${l.trim()}`);
    // the MCU's code as it ran (translated as the core is built; the result's `mcu_xlat` is its translator's report
    // when one ran), and the lines that count the translator's runs
    const mcu = runLines(res.mcu_xlat);
    console.log(`mcu       ${mcu.length > 0 ? "translated" : "interpreted"}`);
    for (const l of mcu) console.log(`mcuxlat   ${l}`);
    const stamps = res.stamps ?? [];
    if (stamps.length) {
      console.log(`stamps    ${stamps.map(([s, ms]) => `${s}:${ms.toFixed(1)}`).join(" ")}`);
      // each 20 gs window's rate, from the stamp nearest its ends (the run's start its first)
      if (stamp === 26e6) {
        const first = res.steps - res.ran;
        const at = (gs) => (gs === 0 ? [first, 0] : stamps.find(([s]) => s >= first + gs * 26e6));
        const ws = [];
        for (let a = 0; a + 20 <= res.ran / 26e6 + 1e-9; a += 20) {
          const [p, q] = [at(a), at(a + 20)];
          if (p && q && q[1] > p[1])
            ws.push(`${a}-${a + 20} gs ${((q[0] - p[0]) / 26e6 / ((q[1] - p[1]) / 1e3)).toFixed(3)}x`);
        }
        if (ws.length) console.log(`windows   ${ws.join(", ")} real time`);
      }
    }
    if (hashes) console.log(`end       ${endOf(res)}`);
    if (res.stop) {
      console.log(`stop      ${res.stop} at step ${res.steps}`);
    }
  }
  if (plan.length > 1 && ring === "ab") {
    const rt = (m) => median(done.filter((d) => d.m === m).map((d) => d.res.ran / 26e6 / (d.res.ms / 1e3)));
    const [msg, rg] = [rt(false), rt(true)];
    // each round's pair: messages' wall time over the ring's (> 1: the ring faster)
    const pairs = [];
    for (let k = 1; k <= rounds; k++) {
      const a = done.find((d) => d.k === k && d.m);
      const c = done.find((d) => d.k === k && !d.m);
      if (a && c && a.res.ms > 0) pairs.push(c.res.ms / a.res.ms);
    }
    const ends = new Set(done.map((d) => endOf(d.res)));
    console.log(
      `median    as messages ${msg.toFixed(3)}x, through the ring ${rg.toFixed(3)}x real time` +
        (msg > 0 && rg > 0 ? ` (x${(rg / msg).toFixed(3)})` : "") +
        (pairs.length > 0
          ? `; paired x${median(pairs).toFixed(3)} (${Math.min(...pairs).toFixed(2)}-${Math.max(...pairs).toFixed(2)})`
          : "") +
        (hashes ? `; the ends ${ends.size === 1 ? "the same" : "DIFFER"}` : ""),
    );
    if (hashes && ends.size !== 1) code = 1;
  } else if (plan.length > 1 && maker === "ab") {
    const rt = (m) => median(done.filter((d) => d.m === m).map((d) => d.res.ran / 26e6 / (d.res.ms / 1e3)));
    const [w, mk] = [rt(false), rt(true)];
    const ends = new Set(done.map((d) => endOf(d.res)));
    console.log(
      `median    the core's own making ${w.toFixed(3)}x, the second worker's ${mk.toFixed(3)}x real time` +
        (w > 0 && mk > 0 ? ` (x${(mk / w).toFixed(3)})` : "") +
        (hashes ? `; the ends ${ends.size === 1 ? "the same" : "DIFFER"}` : ""),
    );
    if (hashes && ends.size !== 1) code = 1;
  } else if (plan.length > 1 && mcuXlat === "ab") {
    // the MCU's interpreter against its translator, each round's pair beside the medians
    const rt = (u) => median(done.filter((d) => d.u === u).map((d) => d.res.ran / 26e6 / (d.res.ms / 1e3)));
    const [i, t] = [rt(false), rt(true)];
    const pairs = [];
    for (let k = 1; k <= rounds; k++) {
      const a = done.find((d) => d.k === k && d.u);
      const c = done.find((d) => d.k === k && !d.u);
      if (a && c && a.res.ms > 0) pairs.push(c.res.ms / a.res.ms);
    }
    const ends = new Set(done.map((d) => endOf(d.res)));
    console.log(
      (switchName !== "mcu-xlat"
        ? `median    ${switchName} off ${i.toFixed(3)}x, on ${t.toFixed(3)}x real time`
        : `median    the MCU interpreted ${i.toFixed(3)}x, translated ${t.toFixed(3)}x real time`) +
        (i > 0 && t > 0 ? ` (x${(t / i).toFixed(3)})` : "") +
        (pairs.length > 0
          ? `; paired x${median(pairs).toFixed(3)} (${Math.min(...pairs).toFixed(2)}-${Math.max(...pairs).toFixed(2)})`
          : "") +
        (hashes ? `; the ends ${ends.size === 1 ? "the same" : "DIFFER"}` : ""),
    );
    if (hashes && ends.size !== 1) code = 1;
  } else if (plan.length > 1) {
    const rt = (x) => median(done.filter((d) => d.x === x).map((d) => d.res.ran / 26e6 / (d.res.ms / 1e3)));
    const [i, t] = [rt(false), rt(true)];
    const ends = new Set(done.map((d) => endOf(d.res)));
    console.log(
      `median    interpreted ${i.toFixed(3)}x, translated ${t.toFixed(3)}x real time` +
        (i > 0 && t > 0 ? ` (x${(t / i).toFixed(2)})` : "") +
        (hashes ? `; the ends ${ends.size === 1 ? "the same" : "DIFFER"}` : ""),
    );
    if (hashes && ends.size !== 1) code = 1;
  }
  // `--then`: the probe again in the same page, from each die's start: the phone before closed and the next started
  // in the same core's worker
  for (const [i, t] of thens.entries()) {
    const req = { ...request, steps: t.steps, image: t.image };
    delete req.store;
    delete req.keep_store;
    // the translators as the run asked (`--xlat`, `--mcu-xlat` on or off)
    if (xlat === "on" || xlat === "off") req.xlat = xlat === "on";
    if (mcuXlat === "on" || mcuXlat === "off") req.speed = [{ name: "mcu-xlat", on: mcuXlat === "on" }];
    if (!t.snap) delete req.snapshot;
    delete req.keys;
    if (t.mediaNames.length > 0) req.media = t.mediaNames;
    else delete req.media;
    const value = await b.eval(`(async () => {
      const f = document.getElementById("bench_probe").files;
      const more = { media: Array.from(f).slice(${t.at + 1}, ${t.at + 1 + t.media}) };
      if (${t.snap && snapshot ? "true" : "false"}) more.snapshot = f[1];
      return JSON.stringify(await window.__ngfxe.probe(${JSON.stringify(req)}, f[${t.at}], more));
    })()`);
    const res = JSON.parse(value);
    if (res.error) throw new Error(`--then ${i + 1}: ${res.error}`);
    const wall = res.ms / 1e3;
    console.log(
      `then      ${i + 1}: ${t.image}, ${res.ran} steps, ${(wall > 0 ? res.ran / wall / 1e6 : 0).toFixed(2)} M/s of ` +
        `wall time (${wall.toFixed(3)} s)` +
        (res.stop ? `; stop: ${res.stop} at step ${res.steps}` : "; ran on"),
    );
    const first = (res.xlat ?? "").split(/\r?\n/)[0];
    if (first) console.log(`then      ${i + 1}: xlat ${first.replace(/^xlat\s+/, "")}`);
    for (const l of runLines(res.mcu_xlat)) console.log(`then      ${i + 1}: mcuxlat ${l}`);
    if (hashes) console.log(`then      ${i + 1}: end ${endOf(res)}`);
    if (res.stop) code = 1;
  }
  // the answers each page's maker gave, by the path they came (the ring's evidence)
  for (const pg of pages) {
    const st = request.dsp === "lle" ? await pg.maker().catch(() => null) : null;
    if (st?.answers) {
      console.log(
        `answers   page ${pg === b ? "a" : "b"}: ${st.answers.ring} through the ring, ${st.answers.messages} as messages`,
      );
    }
    if (st && (st.busyMs !== null || st.compileMs !== null)) {
      console.log(
        `maker     page ${pg === b ? "a" : "b"}: the makers busy ${(st.busyMs ?? 0).toFixed(1)} ms, the engine's ` +
          `compiles on the core's worker ${(st.compileMs ?? 0).toFixed(1)} ms (the page's life so far)`,
      );
    }
  }
  if (draws) console.log(`draws     ${drawn} frames a second before the runs, ${await b.eval(DRAWS)} after them`);
  console.log(
    `browser   ${b.product}, the web app's core in a dedicated worker, ${done[0]?.res.slices ?? 0} slices` +
      (b.isolated ? ", cross-origin isolated" : ", not cross-origin isolated") +
      (at ? ` (the app at ${base})` : ""),
  );
} catch (e) {
  console.error(`app.mjs: ${e.message ?? e}`);
  code = 1;
} finally {
  for (const p of pages) await p.close();
  if (!at) server.close();
}
process.exit(code);
