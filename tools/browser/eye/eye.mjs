// SPDX-License-Identifier: MPL-2.0
// The eye: the web app as it ships, a phone run in real time in a browser as a person runs it, read each second from the
// core worker's report. Every speed window takes this reading beside the probe's ratio (`read.mjs` makes the figures).
// It drives the browsers through Playwright, which runs all three engines alike; Playwright is installed outside the
// repository (`NGFXE_PLAYWRIGHT`) and not pinned.
//
//   node eye.mjs --dist DIR --port N --engine chromium|firefox|webkit [--channel chrome] [--profile DIR]
//                --plan FILE --out FILE.jsonl --label NAME [--shots DIR] [--query K=V&...] [--trace FILE.json]
//                [--storage K=V&...]
//
// `--query` adds the app's own switches to its address (`mcuxlat=off` interprets the MCU's code where the core is built
// to translate it; `xlat=off`, …), beside the plan's `dsp`: one build, the page with and without a switch. Each report
// gives the mode the machine ran (`mcu_xlat`).
//
// `--storage` seeds the page's localStorage before the app's first script, on every load (`ngfxe.audioQueue=1500`, say:
// the sound buffer, one build in every arm).
//
// It serves the web build (`--dist`, as `cargo xtask web build --out` leaves it) on 127.0.0.1:N only, with the build's
// own headers (its `_headers`: the site's policy, cross-origin isolated). **A port it cannot bind stops it before any
// browser starts**: two drivers on one port would drive each other's servers. NGFXE_PLAYWRIGHT names the folder with
// node_modules/playwright (PLAYWRIGHT_BROWSERS_PATH its browsers).
//
// The plan (JSON): `{ "dsp": "lle"|"hle", "phones": [PHONE, …] }`. Each phone is made from its die in a new browser
// profile (a first visit) unless `--profile` keeps one, then powered on and run through its items in order:
//
//   PHONE = { "id": NAME, "die": FILE, "idle": STEPS, "items": [ITEM, …] }
//   ITEM  = { "id": NAME, "kind": "ring",  "gs": N }              a call arrives (Phone › Incoming call), rings N gs
//         | { "id": NAME, "kind": "call",  "gs": N }              the call answered (the green key) for N gs, then ended
//         | { "id": NAME, "kind": "held",  "snap": FILE, "gs": N, "keys": [[STEP, KEY, HOLD?], …] }
//                                                                 a held state loaded (Emulator › Load snapshot…) and
//                                                                 played N gs, the keys at their steps from its start;
//                                                                 the load is seen by the log's "restored" line or by
//                                                                 the phone reaching the snapshot's step (a game's
//                                                                 trace can fill the log's 40 lines within a second)
//         | { "id": NAME, "kind": "keys",  "keys": [[KEY, WAIT_STEPS], …] }     keys pressed, unmeasured (a menu path)
//         | { "id": NAME, "kind": "watch", "gs": N, "keys": [[STEP, KEY, HOLD?], …] }
//                                                                 N gs measured from where the phone is, the keys at
//                                                                 their steps from its start (a melody opened, an
//                                                                 alarm waited for)
//
// The boot is always the first item: power-on to `idle` steps. Each phase (`<phone>-boot`, `<phone>-<id>`; `nav-`,
// `load-`, `close-` between) labels the reports in it, one line each in `--out`. KEY is the phone's key in the app's
// default map (`select`, `up`, `down`, `left`, `right`, `send`, `end`, `lsk`, `rsk`, `*`, `#`, digits).
//
// **A key reaches the phone before it is released**; otherwise Firefox and Linux WebKit lose keys whose press and
// release fall between the same two slices. Each press waits until the phone's status shows the key down
// (`keys_down`), holds it HOLD steps (default 3 M) from that step, and waits until the status shows it up before the
// next.
import { appendFileSync, createReadStream, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { extname, join, normalize, resolve, sep } from "node:path";
import { pathToFileURL } from "node:url";

import * as drive from "../../../src/emulator/apps/ngfxe-app-ui/test/drive.mjs";
import { until as waitFor } from "../cdp.mjs";
import { siteHeaders } from "../site-headers.mjs";

const USAGE =
  "usage: node eye.mjs --dist DIR --port N --engine chromium|firefox|webkit [--channel chrome] [--profile DIR] " +
  "--plan FILE --out FILE.jsonl --label NAME [--shots DIR] [--query K=V&...] [--trace FILE.json] " +
  "[--storage K=V&... (localStorage seeded for a first visit)]";
const a = process.argv.slice(2);
const o = {};
while (a.length) {
  const k = a.shift();
  if (!k.startsWith("--") || a.length === 0) {
    console.error(`eye.mjs: ${k}?\n${USAGE}`);
    process.exit(2);
  }
  o[k.slice(2)] = a.shift();
}
for (const k of ["dist", "port", "engine", "plan", "out", "label"]) {
  if (!o[k]) {
    console.error(`eye.mjs: --${k} is needed\n${USAGE}`);
    process.exit(2);
  }
}
// --storage K=V&...: a pair without `=` is refused
const seeded = [];
for (const kv of o.storage ? o.storage.split("&") : []) {
  const at = kv.indexOf("=");
  if (at < 1) {
    console.error(`eye.mjs: --storage ${JSON.stringify(kv)} has no key=value: write it K=V\n${USAGE}`);
    process.exit(2);
  }
  seeded.push([kv.slice(0, at), kv.slice(at + 1)]);
}
const home = process.env.NGFXE_PLAYWRIGHT;
if (!home) {
  console.error("eye.mjs: NGFXE_PLAYWRIGHT names the folder with node_modules/playwright");
  process.exit(2);
}
const plan = JSON.parse(readFileSync(o.plan, "utf8"));
const M = 1_000_000;
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
const out = (rec) => appendFileSync(o.out, JSON.stringify({ label: o.label, ...rec }) + "\n");

// --- the web build, served as the site serves it, on the loopback alone ----------------------------------------------
const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".wasm": "application/wasm",
  ".json": "application/json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".webp": "image/webp",
  ".ico": "image/x-icon",
  ".woff2": "font/woff2",
  ".txt": "text/plain; charset=utf-8",
};
const root = resolve(o.dist);
// every answer, 404s too, carries the build's headers (the nearest folder's `_headers`, `../site-headers.mjs`); a file
// adds this server's media type and `no-store` over them
const headersFor = siteHeaders(root);
const server = createServer((req, res) => {
  const asked = decodeURIComponent(new URL(req.url, "http://x").pathname);
  const site = headersFor(asked);
  const path = asked.endsWith("/") ? `${asked}index.html` : asked;
  const file = normalize(join(root, path));
  if (!file.startsWith(root + sep) || req.method !== "GET") {
    res.writeHead(404, site).end();
    return;
  }
  let st;
  try {
    st = statSync(file);
  } catch {
    res.writeHead(404, site).end();
    return;
  }
  if (!st.isFile()) {
    res.writeHead(404, site).end();
    return;
  }
  res.writeHead(200, {
    ...site,
    "Content-Type": TYPES[extname(file)] ?? "application/octet-stream",
    "Content-Length": st.size,
    "Cache-Control": "no-store",
  });
  createReadStream(file).pipe(res);
});
await new Promise((ok) => {
  server.once("error", (e) => {
    // above all EADDRINUSE: another driver's server, whose pages this one must never drive
    console.error(`eye.mjs: REFUSED: cannot serve on 127.0.0.1:${o.port} (${e.code ?? e.message}); nothing driven`);
    process.exit(3);
  });
  server.listen(Number(o.port), "127.0.0.1", ok);
});
const url = `http://127.0.0.1:${o.port}`;

// --- the browser --------------------------------------------------------------------------------------------------
const pw = await import(pathToFileURL(join(home, "node_modules", "playwright", "index.mjs")).href);
// sound allowed to start without a gesture where the engine has a switch for it (Start's click is one)
const lopts = { headless: true, viewport: { width: 1280, height: 900 } };
if (o.channel) lopts.channel = o.channel;
if (o.engine === "chromium") lopts.args = ["--autoplay-policy=no-user-gesture-required"];
if (o.engine === "firefox")
  lopts.firefoxUserPrefs = { "media.autoplay.default": 0, "media.autoplay.blocking_policy": 0 };
const browser = o.profile ? null : await pw[o.engine].launch(lopts);
const ctx = o.profile
  ? await pw[o.engine].launchPersistentContext(o.profile, lopts)
  : await browser.newContext({ viewport: lopts.viewport });
// the page's localStorage seeded before the app's first script (--storage)
if (seeded.length) {
  await ctx.addInitScript((pairs) => {
    try {
      for (const [k, v] of pairs) window.localStorage.setItem(k, v);
    } catch {
      // a document without storage (about:blank)
    }
  }, seeded);
}
const page = ctx.pages()[0] ?? (await ctx.newPage());
// a trace of the whole session (what the core's worker did around a gap: GC, compiles, samples) by Chromium's tracing:
// the browser's on a first visit, the page's DevTools session on a kept profile's context (which has no browser
// handle); streamed out at the end
const TRACE_CATEGORIES = [
  "devtools.timeline",
  "disabled-by-default-devtools.timeline",
  "v8",
  "v8.execute",
  "disabled-by-default-v8.gc",
  "disabled-by-default-v8.compile",
  "disabled-by-default-v8.cpu_profiler",
  "toplevel",
  "blink.user_timing",
];
let cdpTrace = null;
if (o.trace && o.engine === "chromium") {
  if (browser) {
    await browser.startTracing(page, { path: o.trace, categories: TRACE_CATEGORIES });
  } else {
    cdpTrace = await ctx.newCDPSession(page);
    await cdpTrace.send("Tracing.start", {
      transferMode: "ReturnAsStream",
      traceConfig: { includedCategories: TRACE_CATEGORIES },
    });
  }
}
page.on("pageerror", (e) => console.log(`pageerror ${e.message}`));
page.on("crash", () => console.log("page crashed"));

// drive.mjs's page: eval, click, key, files. Of the DevTools methods, which not every engine has, only the pointer move
// (drive.mjs's powerOn moves it off the toasts first), through Playwright's mouse
const p = {
  eval: (expr) => page.evaluate(expr),
  click: (x, y) => page.mouse.click(x, y),
  key: async (k, down) => (down ? page.keyboard.down(k.code) : page.keyboard.up(k.code)),
  setFiles: (id, files) => page.setInputFiles(`#${id}`, files),
  send: (method, params) =>
    method === "Input.dispatchMouseEvent" && params?.type === "mouseMoved"
      ? page.mouse.move(params.x, params.y)
      : Promise.reject(new Error(`no DevTools protocol in this engine (${method})`)),
};
const state = () => drive.state(p);

// --- each second's report, labelled with its phase -----------------------------------------------------------------
let phase = "open";
let lastHost = -1;
let sampling = true;
const sampler = (async () => {
  while (sampling) {
    try {
      const s = await state();
      const st = s?.core?.stats;
      if (st?.driver && st.driver.host_us !== lastHost) {
        lastHost = st.driver.host_us;
        const d = st.driver;
        out({
          kind: "report",
          phase,
          t: Date.now(),
          host_us: d.host_us,
          guest_us: d.guest_us,
          steps: s.phone?.steps ?? null,
          speed_pct: s.phone?.speed_pct ?? null,
          call: s.phone?.call ?? null,
          slices: d.slices,
          frames_made: d.frames_made,
          frames_sent: d.frames_sent,
          gap_max_us: d.gap_max_us,
          sleeps: d.sleeps,
          run_us: st.run_us,
          persists: st.persists,
          persist_max_us: st.persist_max_us,
          key_edges: st.key_edges,
          audio: d.audio,
          audio_trims: st.audio_trims,
          parts: st.parts ?? null,
          // the MCU's code translated or not, as the machine ran it
          mcu_xlat: st.mcu_xlat ?? null,
          // the driver's timeline and the sound's gaps: each report repeats the last few seconds' rows and gaps (a
          // reader takes each once, by its time)
          rows: st.rows ?? null,
          gaps: st.gaps ?? null,
          // the block makers' time so far (the page's path that the run share leaves out)
          maker_us: st.maker_us ?? null,
        });
      }
    } catch {
      // the page between loads
    }
    await sleep(200);
  }
})();

// --- the phone's keys --------------------------------------------------------------------------------------------
const CODE = {
  select: "Space",
  up: "ArrowUp",
  down: "ArrowDown",
  left: "ArrowLeft",
  right: "ArrowRight",
  send: "F3",
  end: "F4",
  "#": "NumpadDivide",
  "*": "NumpadMultiply",
  lsk: "Enter",
  rsk: "Backspace",
};
const codeOf = (k) => CODE[k] ?? `Digit${k}`;

/** The running phone's status once `pred` holds of it. */
async function phoneWhen(pred, ms, what) {
  const t0 = Date.now();
  for (;;) {
    const s = await state();
    if (s?.phone?.open && typeof s.phone.steps === "number") {
      if (s.phone.state !== "running") throw new Error(`the phone is ${s.phone.state} (${what})`);
      if (pred(s.phone)) return s.phone;
    }
    if (Date.now() - t0 > ms) throw new Error(`timed out: ${what}`);
    await sleep(40);
  }
}
const steps = async () => (await phoneWhen(() => true, 120000, "the phone's steps")).steps;
/** Waits until the machine has run `n` more steps than at `from`; the step then. */
const until = async (from, n) => (await phoneWhen((ph) => ph.steps >= from + n, 3600000, `step ${from + n}`)).steps;

let lostWaits = 0;
/** Presses a key for `hold` steps (default 3 M, as the scenarios' `key`); the phone sees the press and the release
 *  each before the next step goes on (see the head). */
async function press(k, hold = 3 * M) {
  const downs = (ph) => String(ph.keys_down);
  const before = downs(await phoneWhen(() => true, 120000, "the keys"));
  await page.keyboard.down(codeOf(k));
  let at;
  try {
    at = (await phoneWhen((ph) => downs(ph) !== before, 20000, `${k} down in the phone`)).steps;
  } catch (e) {
    // a key the map lacks, or one the status never shows: held by steps alone
    lostWaits += 1;
    out({ kind: "key-unseen", phase, key: k, why: String(e.message) });
    at = await steps();
  }
  await until(at, hold);
  await page.keyboard.up(codeOf(k));
  await phoneWhen((ph) => downs(ph) === before, 20000, `${k} up in the phone`).catch(() => {
    lostWaits += 1;
    out({ kind: "key-unseen", phase, key: k, why: "the release" });
  });
}

/** [relative steps, key, hold] pressed in order from step `from`, for `length` steps. */
async function play(from, keys, length) {
  for (const [at, k, hold] of keys) {
    if (at >= length) break;
    await until(from, at);
    await press(k, hold ?? 3 * M);
  }
  return until(from, length);
}

/** The screen as the page shows it, into --shots. */
async function shot(name) {
  if (!o.shots) return;
  mkdirSync(o.shots, { recursive: true });
  await page
    .locator("[data-lcd]")
    .first()
    .screenshot({ path: join(o.shots, `${o.label}-${name}.png`) })
    .catch(() => null);
}

/** A snapshot file's own step (its D4SN header's steps at the save, `ngfxe-emu-state`'s `d4sn`), or null. */
function snapshotStep(file) {
  try {
    const b = readFileSync(file);
    return b.length >= 64 && b.toString("latin1", 0, 4) === "D4SN" ? Number(b.readBigUInt64LE(48)) : null;
  } catch {
    return null;
  }
}

/** A menu of the app's menu bar opened and its item clicked. */
async function menu(menuName, item) {
  await drive.click(p, '[role="menubar"] button', menuName);
  await waitFor(() => p.eval(`!!document.querySelector('[role="menuitem"]')`), 5000, `the ${menuName} menu`);
  await drive.click(p, '[role="menuitem"]', item);
}

/** A phase measured: `gs` guest seconds of the phone's from now, its start and end marked in the output. */
async function measured(id, gs, keys = []) {
  phase = id;
  const from = await steps();
  out({ kind: "play", id, step: from, t: Date.now() });
  await play(from, keys, Math.round(gs * 26 * M));
  out({ kind: "played", id, t: Date.now() });
  await shot(id);
}

const t0 = Date.now();
try {
  await page.goto(`${url}/app/?dsp=${plan.dsp ?? "lle"}${o.query ? `&${o.query}` : ""}`);
  const ready = await drive.stateWhen(p, (s) => s && s.phase !== "starting" && !s.model?.scanning, 180000, "the app");
  if (ready.phase !== "ready") throw new Error(`the app did not start: ${ready.startError}`);
  out({
    kind: "start",
    ua: await page.evaluate("navigator.userAgent"),
    isolated: await page.evaluate("crossOriginIsolated"),
    port: Number(o.port),
  });
  // a phone that fails (an item refused, a wait run out) is recorded and stopped, and the next phone runs, so a
  // window's sessions keep the same phones on both sides of a comparison
  let failed = 0;
  for (const ph of plan.phones) {
    try {
      phase = `make-${ph.id}`;
      const s0 = await state();
      // a return visit (a kept profile, one phone per profile): a new phone from the image the first visit stored, its
      // first session warm from the DSP program's translator profile; its die is the image's (the first phone's kept
      // die is not the held states')
      const kept = o.profile ? s0.firmwareImages?.find((i) => i.why === null) : undefined;
      let made = kept ? await drive.makePhone(p, kept) : undefined;
      if (!made) {
        const before = s0.firmwareImages.map((i) => i.key);
        await p.setFiles("ngfxe_open", [ph.die]);
        const s = await drive.stateWhen(
          p,
          (x) => x && !x.model.scanning && x.firmwareImages.some((i) => i.why === null && !before.includes(i.key)),
          300000,
          "the die among the images",
        );
        // the page's own name for it (typing one asks for the DevTools protocol, which not every engine has)
        made = await drive.makePhone(
          p,
          s.firmwareImages.find((i) => i.why === null && !before.includes(i.key)),
        );
      }
      out({ kind: "phone", id: ph.id, name: made.name, kept: !!kept });
      phase = `${ph.id}-boot`;
      out({ kind: "play", id: phase, step: 0, t: Date.now() });
      await drive.powerOn(p, 1, 600000, made.name);
      await until(0, ph.idle);
      out({ kind: "played", id: phase, t: Date.now() });
      await shot(`${ph.id}-idle`);
      for (const it of ph.items) {
        const id = `${ph.id}-${it.id}`;
        if (it.kind === "keys") {
          phase = `nav-${id}`;
          for (const [k, w] of it.keys) {
            await press(k);
            await until(await steps(), w * M);
          }
        } else if (it.kind === "ring") {
          phase = `nav-${id}`;
          await phoneWhen((x) => x.net === "registered", 600000, "the phone on the network");
          await menu("Phone", "Incoming call");
          await waitFor(() => p.eval(`!!document.querySelector('[role="dialog"]')`), 5000, "the call's dialog");
          await drive.click(p, '[role="dialog"] button', "Call the phone");
          await phoneWhen((x) => x.call === "ringing", 600000, "the call ringing");
          await measured(id, it.gs);
        } else if (it.kind === "call") {
          phase = `nav-${id}`;
          await press("send");
          await phoneWhen((x) => x.call === "active", 600000, "the call connected");
          await measured(id, it.gs);
          phase = `close-${id}`;
          await press("end");
          await phoneWhen((x) => x.call === "none", 600000, "the call ended");
          await until(await steps(), 52 * M);
        } else if (it.kind === "watch") {
          await measured(id, it.gs, it.keys ?? []);
        } else if (it.kind === "held") {
          phase = `load-${id}`;
          const at = snapshotStep(it.snap);
          // a phone within a guest second of the snapshot's step could reach it by running on, so it runs past it
          // first (the 7250i at 1189 M steps, its Triple Pop held at 1214 M)
          const now = (await state()).phone.steps;
          if (at !== null && now >= at - 26 * M && now <= at + 26 * M) await until(at, 27 * M);
          const before = (await state()).phone.steps;
          // the phone reaching the snapshot's step from elsewhere (back from a later step, which only a load does, or
          // on from one well before it) is a load, even if its log line is gone
          const seen = (st) =>
            at !== null &&
            typeof st === "number" &&
            st >= at &&
            ((before > at && st < before) || (before < at - 26 * M && st < at + 260 * M));
          await p.setFiles("ngfxe_snapshot", [it.snap]);
          await drive.stateWhen(
            p,
            (x) => {
              const n = x?.notice?.text ?? "";
              if (n.includes("refused")) throw new Error(`${it.id}: ${n}`);
              if (x?.log.some((l) => l.startsWith("restored") && l.includes(it.snap.split(/[\\/]/).pop()))) return x;
              return seen(x?.phone?.steps) ? x : null;
            },
            120000,
            `${it.id}'s held state loaded`,
          );
          out({ kind: "loaded", id, from: before, at: (await state()).phone.steps });
          await measured(id, it.gs, it.keys ?? []);
        } else {
          throw new Error(`an item of no kind I know: ${JSON.stringify(it)}`);
        }
      }
    } catch (e) {
      failed += 1;
      out({ kind: "error", phase, phone: ph.id, error: String(e?.stack ?? e) });
      console.log(`ERROR ${ph.id}: ${e?.message ?? e}`);
      await shot(`${ph.id}-error`);
    }
    phase = `stop-${ph.id}`;
    await drive.stop(p, "Stop now").catch((e) => out({ kind: "note", what: `stop: ${e.message}` }));
  }
  phase = "done";
  out({ kind: "end", ms: Date.now() - t0, unseen: lostWaits, failed });
} catch (e) {
  out({ kind: "error", phase, error: String(e?.stack ?? e) });
  console.log(`ERROR ${e?.message ?? e}`);
  await shot("error");
} finally {
  sampling = false;
  await sampler;
  if (o.trace && browser && o.engine === "chromium")
    await browser.stopTracing().catch((e) => console.log(`trace: ${e}`));
  if (cdpTrace) {
    try {
      const complete = new Promise((ok) => cdpTrace.once("Tracing.tracingComplete", ok));
      await cdpTrace.send("Tracing.end");
      const { stream } = await complete;
      const parts = [];
      for (;;) {
        const r = await cdpTrace.send("IO.read", { handle: stream, size: 1 << 22 });
        parts.push(r.base64Encoded ? Buffer.from(r.data, "base64") : Buffer.from(r.data));
        if (r.eof) break;
      }
      await cdpTrace.send("IO.close", { handle: stream });
      writeFileSync(o.trace, Buffer.concat(parts));
    } catch (e) {
      console.log(`trace: ${e}`);
    }
  }
  await ctx.close();
  if (browser) await browser.close();
  server.close();
}
console.log(`EYE-DONE ${o.label} ${Math.round((Date.now() - t0) / 1000)} s`);
