// SPDX-License-Identifier: MPL-2.0
// The harness's page in a browser, driven from Node: the gate's wasm half in Chrome, the measurements in Chrome and
// WebKit.
//
//   node browser.mjs DIR gate|ab|warm|entry WORLD... [--engine chrome|webkit] [--rounds N] [--cfg SPEC] [--compile MODE]
//                    [--headed]
//   node browser.mjs DIR toy|wide|copr|mmr|rptcc [--engine chrome|webkit] [--headed]
//
// DIR is the built page (`cargo xtask xlat-web build`: the module, index.html and its scripts); a WORLD is a recorded
// world (`.xlw`) or a folder of them. A leg no world feeds (the programs: the toy guest, the 80 K preset, the hardware
// extensions' bundles, MMRs through a pointer, conditional repeats) runs its cases in the page's worker, each block and
// step held to a shadow interpreter, as `run.mjs` runs them in Node. The page and the worlds are served on a free port
// of 127.0.0.1 only, to the browser this driver starts: the worlds are private and never served beyond this machine.
// The page runs the job in its worker; this driver prints its lines (JSON) and exits 1 when a gate or a leg fails.
// Chrome is found as tools/browser/cdp.mjs finds it (NGFXE_CHROME); WebKit is Playwright's build (Apache-2.0; `npm i
// playwright && npx playwright install webkit` outside the tree) in the folder NGFXE_PLAYWRIGHT names.
//
// The gate holds each world to a bound (`WORLD_MS`) from the page's start or the previous world, and a leg to the same
// bound from the page's start. A world or a leg not reported in time fails with a `gate-overrun` line giving its time
// and the page's state (the worlds done, the one in flight, those not reached, the page's last lines, its console and
// exceptions, whether it still answered), and the driver ends rather than wait on a stopped page.
//
// In Chrome the page's network list is kept, its worker's with it (the Network domain, from before the page loads, and
// in each worker from before its first line runs, held by `openPage`'s `workerStart`). A failed request (a status of 400
// or more, or no answer) is reported once, as it happens, in a `network` line naming its address, and an overrun lists
// the requests still in flight with their age, their status, their body's bytes so far and their length, and those
// that failed. A document's end is its frame's DOMContentLoaded, as Chrome sends a navigation's document no end of its
// own, so one whose body stalls stays in flight. The browser's log of the page and its worker (the Log domain: "Failed
// to load resource" with its address) joins the console's lines and names a refused request the network events
// missed: the network agent of a new renderer comes up only as the page's first requests go, so a request's start can
// pass unseen while its answer, or the log, still names it.

import { createServer } from "node:http";
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { worldsOf } from "./worlds.mjs";

const USAGE =
  "usage: browser.mjs DIR gate|ab|warm|entry WORLD... [--engine chrome|webkit] [--rounds N] [--cfg SPEC] [--compile sync|async|worker] [--headed] | browser.mjs DIR toy|wide|copr|mmr|rptcc [--engine chrome|webkit] [--headed]";
/// The legs no world feeds (the page's worker runs them).
const LEGS = ["toy", "wide", "copr", "mmr", "rptcc"];
const argv = process.argv.slice(2);
const [dir, cmd] = argv;
const leg = LEGS.includes(cmd);
if (!dir || !(["gate", "ab", "warm", "entry"].includes(cmd) || leg)) {
  console.error(USAGE);
  process.exit(2);
}
const opt = { engine: "chrome", rounds: 5, cfg: "", compile: "sync", headed: false };
const worlds = [];
for (let i = 2; i < argv.length; i++) {
  const a = argv[i];
  if (a === "--engine") opt.engine = argv[++i];
  else if (a === "--rounds") opt.rounds = Number(argv[++i]);
  else if (a === "--cfg") opt.cfg = argv[++i];
  else if (a === "--compile") opt.compile = argv[++i];
  else if (a === "--headed") opt.headed = true;
  else if (a.startsWith("--")) {
    console.error(`browser.mjs: unknown option ${a}\n${USAGE}`);
    process.exit(2);
  } else worlds.push(...worldsOf(a));
}

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".mjs": "text/javascript",
  ".js": "text/javascript",
  ".wasm": "application/wasm",
  ".xlw": "application/octet-stream",
};
const byName = new Map(worlds.map((w) => [path.basename(w), w]));
const server = createServer((req, res) => {
  const url = new URL(req.url, "http://x");
  let file = null;
  if (url.pathname.startsWith("/w/")) {
    file = byName.get(decodeURIComponent(url.pathname.slice(3))) ?? null;
  } else {
    const rel = decodeURIComponent(url.pathname === "/" ? "/index.html" : url.pathname).replace(/^\/+/, "");
    const p = path.resolve(dir, rel);
    const inside = path.relative(dir, p);
    const out = inside === ".." || inside.startsWith(`..${path.sep}`) || path.isAbsolute(inside);
    if (!out && fs.existsSync(p) && fs.statSync(p).isFile()) file = p;
  }
  if (!file) {
    res.writeHead(404).end();
    return;
  }
  // every answer with its length: Chrome 153 stops a worker's chunked body (one with no length and no content
  // encoding) after 4 MiB while a DevTools session is attached to it, so a world sent chunked could hang the gate
  res.writeHead(200, {
    "content-type": TYPES[path.extname(file)] ?? "application/octet-stream",
    "cache-control": "no-store",
    "content-length": String(fs.statSync(file).size),
  });
  fs.createReadStream(file).pipe(res);
});
await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
const port = server.address().port;
const q = new URLSearchParams({ run: cmd, rounds: String(opt.rounds), cfg: opt.cfg, compile: opt.compile });
for (const w of worlds) q.append("world", `/w/${path.basename(w)}`);
const pageUrl = `http://127.0.0.1:${port}/index.html?${q}`;

/// A world's bound in the gate, milliseconds (`NGFXE_XLAT_WORLD_MS` sets another, for a test): from the page's start, or
/// the previous world's report, to this world's. The slowest world takes about 11 s (in Node and in this page in
/// Chrome), so five minutes passes a loaded host's world and cuts a stopped page within minutes, not hours.
const WORLD_MS = Number(process.env.NGFXE_XLAT_WORLD_MS) || 300_000;
/// How many of the page's lines and log lines an overrun says.
const TAIL = 20;
/// How long turning on each of a held worker's domains may take, ms. These answer in a few ms, so one this slow is not
/// coming, and the worker runs unwatched by it rather than not at all.
const WATCH_MS = 5000;
const said = [];
const say = (o) => console.log(typeof o === "string" ? o : JSON.stringify(o));
/// The page's console and exceptions, printed as they come; the last `TAIL` kept for an overrun.
const logged = (text) => {
  said.push(text.slice(0, 400));
  if (said.length > TAIL) said.shift();
  say({ kind: "console", text });
};
let browser;
let read;
/// The page's network list (Chrome): each request by its id -- its address, where it was asked (the page or its
/// worker), when, its status, whether it ended -- and the page's requests that failed.
const requests = new Map();
const failedRequests = [];
/// A request's status the browser told before the request itself was seen (its extra information may come first).
const early = new Map();
if (opt.engine === "webkit") {
  const home = process.env.NGFXE_PLAYWRIGHT;
  if (!home) {
    console.error("browser.mjs: --engine webkit needs NGFXE_PLAYWRIGHT (a folder with node_modules/playwright)");
    process.exit(2);
  }
  const pw = await import(pathToFileURL(path.join(home, "node_modules", "playwright", "index.mjs")).href);
  const b = await pw.webkit.launch({ headless: !opt.headed });
  const page = await b.newPage();
  page.on("console", (m) => logged(m.text()));
  await page.goto(pageUrl);
  browser = { close: () => b.close(), product: `WebKit ${b.version()} (Playwright)` };
  read = () => page.evaluate(() => (window.__xl ? { ...window.__xl } : null));
} else {
  const cdpPath = new URL("../../../browser/cdp.mjs", import.meta.url);
  const { launch, openPage } = await import(cdpPath.href);
  const b = await launch({ headless: !opt.headed });
  // who asked a request, by its session: the page, or a worker
  const who = new Map();
  /// Holds a page's worker at its start until its network and its log are watched (`openPage`'s `workerStart`), so
  /// none of its requests passes unseen: its first fetches, and its own script's end, which comes in its session. Each
  /// domain is turned on within `WATCH_MS`; a failure is reported in the page's log, and the worker runs all the same.
  const watchWorker = async (s, t) => {
    who.set(s, t.type ?? "worker");
    await Promise.all(["Network.enable", "Log.enable"].map((m) => b.cdp.send(m, {}, s, { deadline: WATCH_MS })));
  };
  // the page first blank, its network and its log watched, then loaded: none of its requests goes unseen
  const page = await openPage(b.cdp, "about:blank", logged, { workerStart: watchWorker });
  who.set(page.sessionId, "page");
  const watchSession = (s) => {
    b.cdp.send("Network.enable", {}, s).catch(() => {});
    b.cdp.send("Log.enable", {}, s).catch(() => {});
  };
  /// A request that failed, reported once: its address, where it was asked, its status, the browser's error.
  const refused = (r, error) => {
    if (r.refused) return;
    r.refused = true;
    // once, whichever of its network events and the log says it first
    if (failedRequests.some((f) => f.url === r.url && f.status === r.status)) return;
    const f = { url: r.url, from: r.from, status: r.status, ...(error ? { error } : {}) };
    failedRequests.push(f);
    say({ kind: "network", ...f });
  };
  b.cdp.on((msg) => {
    const s = msg.sessionId;
    const p = msg.params ?? {};
    if (!who.has(s)) {
      return;
    } else if (msg.method === "Network.requestWillBeSent") {
      // by its id alone: a worker's script is asked in the page's session and ends in the worker's
      const r = { url: p.request.url, from: who.get(s), at: Date.now(), status: null, ended: false };
      requests.set(p.requestId, r);
      if (early.has(p.requestId)) {
        r.status = early.get(p.requestId);
        early.delete(p.requestId);
        if (r.status >= 400) refused(r, null);
      }
    } else if (msg.method === "Network.responseReceived" || msg.method === "Network.responseReceivedExtraInfo") {
      // its status as soon as either says it: the browser's own word (the extra information) comes first, the
      // page's (`responseReceived`) late or not at all for a body the page never reads
      const status = msg.method === "Network.responseReceived" ? p.response.status : p.statusCode;
      let r = requests.get(p.requestId);
      if (!r && msg.method === "Network.responseReceivedExtraInfo") {
        early.set(p.requestId, status);
        return;
      }
      if (!r) {
        // a request whose start went by before the page's network agent was up (the page's first ones, as it loads):
        // its answer names it
        r = { url: p.response.url, from: who.get(s), at: null, status, ended: false };
        requests.set(p.requestId, r);
      }
      r.status = status;
      // its length, where the answer gives one
      const headers = msg.method === "Network.responseReceived" ? p.response.headers : p.headers;
      const length = Object.entries(headers ?? {}).find(([k]) => k.toLowerCase() === "content-length")?.[1];
      if (length !== undefined) r.length = Number(length);
      if (status >= 400) refused(r, null);
    } else if (msg.method === "Network.dataReceived") {
      // its body's bytes so far (decoded), for an overrun's list
      const r = requests.get(p.requestId);
      if (r) r.bytes = (r.bytes ?? 0) + (p.dataLength ?? 0);
    } else if (msg.method === "Network.loadingFinished" || msg.method === "Network.loadingFailed") {
      const r = requests.get(p.requestId);
      if (!r) return;
      r.ended = true;
      if (msg.method === "Network.loadingFailed") refused(r, p.errorText);
    } else if (msg.method === "Page.lifecycleEvent" && p.name === "DOMContentLoaded") {
      // a document's end is its frame's DOMContentLoaded, not the network's: Chrome sends a navigation's document no
      // end of its own (only its start, its extra information and its answer), and its frame's DOMContentLoaded comes
      // once its bytes are all read. A navigation's request has the loader's id; a document whose body stalls never
      // gets there, and stays in flight.
      const r = requests.get(p.loaderId);
      if (r) r.ended = true;
    } else if (msg.method === "Log.entryAdded") {
      const e = p.entry;
      // its warnings and errors: a request refused, a script that failed (not the browser's verbose notes)
      if (e.level !== "error" && e.level !== "warning") return;
      logged(`${who.get(s)} ${e.level} ${e.source}: ${e.text}${e.url ? ` (${e.url})` : ""}`);
      // a refused request the network events missed: the log keeps what came before it was asked for (its entries
      // so far sent when it is turned on), so the page's own first requests are never lost
      if (e.source === "network" && e.url && !failedRequests.some((f) => f.url === e.url)) {
        const status = Number(/status of (\d+)/.exec(e.text)?.[1]) || null;
        refused({ url: e.url, from: who.get(s), status }, status ? null : e.text);
      }
    }
  });
  watchSession(page.sessionId);
  // its frames' lifecycle, for a document's end (its DOMContentLoaded): before it loads
  await page.send("Page.setLifecycleEventsEnabled", { enabled: true });
  await page.send("Page.navigate", { url: pageUrl });
  browser = { close: () => b.close(), product: b.product };
  // a page whose own thread does not answer is read again at the next look, not waited on
  read = () => page.eval("window.__xl ? JSON.parse(JSON.stringify(window.__xl)) : null", { deadline: 10_000 });
}
say({ kind: "browser", product: browser.product, url: pageUrl.replace(/\?.*/, ""), cmd, ...opt });

const names = worlds.map((w) => path.basename(w));
let shown = 0;
let st = null;
// the world in flight's clock: from the page's start, then from each world's report
let since = Date.now();
let reported = 0;
let over = null;
for (;;) {
  const now = await read().catch(() => null);
  // whether the page answered this look (an overrun says it)
  const answering = now !== null;
  if (now) st = now;
  if (st) {
    for (; shown < st.lines.length; shown++) say(st.lines[shown]);
    if (st.done) break;
    if (st.results.length > reported) {
      reported = st.results.length;
      since = Date.now();
    }
  }
  const ms = Date.now() - since;
  if ((cmd === "gate" || leg) && ms > WORLD_MS) {
    const done = st?.results ?? [];
    over = {
      kind: "gate-overrun",
      ...(leg ? { leg: cmd } : {}),
      world: names[done.length] ?? null,
      ms,
      bound_ms: WORLD_MS,
      done: done.map((r) => ({ file: r.file, ok: r.ok, s: r.s })),
      waiting: names.slice(done.length + 1),
      answering,
      page: (st?.lines ?? []).slice(-TAIL).map((l) => l.slice(0, 400)),
      log: [...said],
      network: {
        failed: [...failedRequests],
        in_flight: [...requests.values()]
          .filter((r) => !r.ended && !r.refused)
          .map((r) => ({
            url: r.url,
            from: r.from,
            status: r.status,
            bytes: r.bytes ?? 0,
            length: r.length ?? null,
            ms: r.at === null ? null : Date.now() - r.at,
          })),
      },
    };
    say(over);
    break;
  }
  await new Promise((ok) => setTimeout(ok, 500));
}
await browser.close();
server.close();
// a leg fails without its one result passed: an overrun, an error, a result not ok or none at all
const failed = leg
  ? Number(over !== null || st.error !== null || !st.results.some((r) => r.kind === cmd && r.ok === true))
  : over
    ? worlds.length - over.done.filter((r) => r.ok).length
    : st.error
      ? 1
      : st.results.filter((r) => r.kind === "gate" && !r.ok).length;
if (cmd === "gate") say({ kind: "gate-summary", engine: browser.product, worlds: worlds.length, failed });
process.exit(failed ? 1 : 0);
