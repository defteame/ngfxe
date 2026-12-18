// SPDX-License-Identifier: MPL-2.0
// Tests of the gate's browser driver (`../js/browser.mjs`) over a stub page of the test's own, in a real Chrome
// (skipped without one). One world stalls on a server that never answers: the driver must fail the gate at the world's
// bound (`NGFXE_XLAT_WORLD_MS`, short here) with the world's time, the worlds done, the one in flight and the page's
// log, rather than wait for the test's own timer. The network list must report each failed request once, as it
// happens; list at the overrun the requests still in flight (the stalled world's address, a document whose body
// stalls) but not the page's loaded document; and name the page's first requests, made before its network agent is up.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";

import { findChrome, killTree } from "../../../browser/cdp.mjs";

const BROWSER = fileURLToPath(new URL("../js/browser.mjs", import.meta.url));
/// How many times longer the test's own limits run: the gate's NGFXE_TEST_TIME_SCALE on a host other runs load, else 1.
const SCALE = ((s) => (Number.isFinite(s) && s >= 1 ? s : 1))(Number(process.env.NGFXE_TEST_TIME_SCALE));
/// How long the test waits for the driver at most, its own timer: far past the bound it sets, in whole seconds.
const TEST_MS = Math.round(30 * SCALE) * 1000;
/// How long past a stalled world's bound the driver may take in all: the browser's start and close, the page's load
/// and the worlds before it, which a loaded host slows like the rest, in whole seconds.
const DRIVER_SLACK_MS = Math.round(15 * SCALE) * 1000;
/// The world's bound the test gives the driver.
const BOUND_MS = 3_000;

const made = [];
after(() => {
  for (const d of made) rmSync(d, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
});

/// A stub of the harness's page in the shape the driver reads (page.mjs's `window.__xl`); its worker fetches each world
/// in turn and reports it passed, fetching first the address a world's bytes name. The page asks for a missing file (a
/// 404) at its module's evaluation; `early`: its document also asks for a missing script as its first element, before
/// the network agent is up; `frame`: its document holds a frame of that address.
function stubPage({ early = false, frame = null } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "xlat-web-page-"));
  made.push(dir);
  writeFileSync(
    join(dir, "index.html"),
    '<!doctype html><meta charset="utf-8">' +
      (early ? '<script src="early.js"></script>' : "") +
      '<title>a page of the test</title><pre id="out"></pre><script type="module" src="page.mjs"></script>' +
      (frame ? `<iframe src="${frame}"></iframe>` : "") +
      "\n",
  );
  writeFileSync(
    join(dir, "page.mjs"),
    `const state = { done: false, lines: [], results: [], error: null };
window.__xl = state;
const show = (o) => state.lines.push(JSON.stringify(o));
const worlds = new URLSearchParams(location.search).getAll("world");
show({ kind: "page", worlds: worlds.map((u) => u.split("/").pop()) });
void fetch("/missing.bin").catch(() => {});
const w = new Worker(new URL("./worker.mjs", import.meta.url), { type: "module" });
w.onmessage = (e) => {
  const m = e.data;
  if (m.say) {
    show(m.say);
    if (m.say.kind === "gate") state.results.push(m.say);
  } else if (m.done) {
    state.done = true;
    show({ kind: "done" });
  }
};
w.postMessage(worlds);
`,
  );
  writeFileSync(
    join(dir, "worker.mjs"),
    `self.onmessage = async (e) => {
  for (const url of e.data) {
    const t = performance.now();
    const res = await fetch(url);
    const length = res.headers.get("content-length");
    const text = await res.text();
    if (text.startsWith("http://")) await (await fetch(text)).text();
    const s = (performance.now() - t) / 1000;
    self.postMessage({ say: { kind: "gate", file: url.split("/").pop(), ok: true, s, length, lines: [] } });
  }
  self.postMessage({ done: true });
};
`,
  );
  return dir;
}

/// A stub of the harness's page for the legs no world feeds (`?run=LEG`), in the shape the driver reads: its worker
/// reports `copr` passed and `mmr` failed, and never reports `rptcc`.
function stubLegPage() {
  const dir = mkdtempSync(join(tmpdir(), "xlat-web-page-"));
  made.push(dir);
  writeFileSync(
    join(dir, "index.html"),
    '<!doctype html><meta charset="utf-8"><title>a page of the test</title><script type="module" src="page.mjs"></script>\n',
  );
  writeFileSync(
    join(dir, "page.mjs"),
    `const state = { done: false, lines: [], results: [], error: null };
window.__xl = state;
const run = new URLSearchParams(location.search).get("run");
const w = new Worker(new URL("./worker.mjs", import.meta.url), { type: "module" });
w.onmessage = (e) => {
  const m = e.data;
  if (m.say) {
    state.lines.push(JSON.stringify(m.say));
    if (m.say.kind === run) state.results.push(m.say);
  } else if (m.done) {
    state.done = true;
  }
};
w.postMessage(run);
`,
  );
  writeFileSync(
    join(dir, "worker.mjs"),
    `self.onmessage = (e) => {
  const leg = e.data;
  if (leg === "rptcc") return;
  self.postMessage({ say: { kind: leg, ok: leg === "copr", lines: [] } });
  self.postMessage({ done: true });
};
`,
  );
  return dir;
}

/// A server that takes every request and never answers it: the address a stalling world names.
async function silent() {
  const held = [];
  const srv = createServer((req, res) => held.push(res));
  await new Promise((ok) => srv.listen(0, "127.0.0.1", ok));
  return {
    url: `http://127.0.0.1:${String(srv.address().port)}/never`,
    close: () => {
      for (const r of held) r.destroy();
      srv.closeAllConnections?.();
      srv.close();
    },
  };
}

/// A server whose every answer starts and never ends: its status and the first bytes of a document, then nothing --
/// a document whose body stalls.
async function half() {
  const held = [];
  const srv = createServer((req, res) => {
    res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
    res.write("<!doctype html><title>half</title><p>the first bytes, and no more");
    held.push(res);
  });
  await new Promise((ok) => srv.listen(0, "127.0.0.1", ok));
  return {
    url: `http://127.0.0.1:${String(srv.address().port)}/half`,
    close: () => {
      for (const r of held) r.destroy();
      srv.closeAllConnections?.();
      srv.close();
    },
  };
}

/// The driver run as the gate runs it (`node browser.mjs DIR gate WORLDS`, or `DIR LEG` for a leg no world feeds)
/// with the world's bound `boundMs`: its exit (null when the test's own timer ended it), its time, its lines (JSON,
/// parsed) and its standard error.
function drive(page, worlds, boundMs, cmd = "gate") {
  return new Promise((ok) => {
    const t0 = Date.now();
    const p = spawn(process.execPath, [BROWSER, page, cmd, ...(worlds ? [worlds] : [])], {
      env: { ...process.env, NGFXE_XLAT_WORLD_MS: String(boundMs) },
      stdio: ["ignore", "pipe", "pipe"],
    });
    let out = "";
    let err = "";
    p.stdout.on("data", (d) => (out += d));
    p.stderr.on("data", (d) => (err += d));
    let cut = false;
    const timer = setTimeout(() => {
      cut = true;
      // the driver and the browser it started: its own tree alone
      killTree(p);
    }, TEST_MS);
    p.on("exit", (code) => {
      clearTimeout(timer);
      const lines = out
        .split(/\r?\n/)
        .filter((l) => l.startsWith("{"))
        .map((l) => JSON.parse(l));
      ok({ code: cut ? null : code, ms: Date.now() - t0, lines, err });
    });
  });
}

const noChrome = findChrome() ? false : "no Chrome on this host";

/// The scenario the tests run: four worlds, the third stalling on `hang`'s address; the driver's run. `page`: the stub
/// page's options.
async function stalled(hang, page = {}) {
  const dir = stubPage(page);
  const worlds = mkdtempSync(join(tmpdir(), "xlat-web-worlds-"));
  made.push(worlds);
  writeFileSync(join(worlds, "a.xlw"), "a");
  writeFileSync(join(worlds, "b.xlw"), "b");
  writeFileSync(join(worlds, "c-stall.xlw"), hang.url);
  writeFileSync(join(worlds, "d.xlw"), "d");
  return drive(dir, worlds, BOUND_MS);
}

test(
  "a world that stalls fails the gate at its bound: its time, the worlds done, the one in flight and the page's log",
  { skip: noChrome },
  async () => {
    const hang = await silent();
    try {
      const r = await stalled(hang);
      const reported = r.lines.filter((l) => l.kind === "gate").map((l) => l.file);
      assert.notEqual(
        r.code,
        null,
        `still waiting after ${String(TEST_MS / 1000)} s, cut by the test's own timer: ` +
          `${String(reported.length)} world(s) reported (${reported.join(", ")})`,
      );
      assert.equal(r.code, 1, `the gate failed: exit ${String(r.code)}; ${r.err.slice(-400)}`);
      assert.deepEqual(reported, ["a.xlw", "b.xlw"]);
      // each world served with its length (a chunked body can stop after 4 MiB in a worker the DevTools watch)
      assert.deepEqual(
        r.lines.filter((l) => l.kind === "gate").map((l) => l.length),
        ["1", "1"],
        "each world's answer carries its length",
      );
      const over = r.lines.find((l) => l.kind === "gate-overrun");
      assert.ok(over, `a line that says the overrun: ${JSON.stringify(r.lines.map((l) => l.kind))}`);
      assert.equal(over.world, "c-stall.xlw", "the world in flight");
      assert.equal(over.bound_ms, BOUND_MS);
      assert.ok(over.ms >= BOUND_MS && over.ms < BOUND_MS + 5_000, `its time: ${String(over.ms)} ms`);
      assert.deepEqual(
        over.done.map((d) => [d.file, d.ok]),
        [
          ["a.xlw", true],
          ["b.xlw", true],
        ],
      );
      assert.deepEqual(over.waiting, ["d.xlw"], "the worlds not reached");
      assert.ok(
        over.page.some((l) => l.includes('"kind":"page"')),
        `the page's own lines: ${JSON.stringify(over.page)}`,
      );
      assert.ok(Array.isArray(over.log), "the page's log (its console and exceptions)");
      const summary = r.lines.find((l) => l.kind === "gate-summary");
      assert.equal(summary.failed, 2, "the world in flight and the one after it");
      assert.ok(r.ms < BOUND_MS + DRIVER_SLACK_MS, `the driver's time: ${String(r.ms)} ms`);
    } finally {
      hang.close();
    }
  },
);

test(
  "the page's network list: a request that failed said as it happens, and at an overrun those still in flight",
  { skip: noChrome },
  async () => {
    const hang = await silent();
    try {
      const r = await stalled(hang);
      assert.notEqual(r.code, null, `still waiting after ${String(TEST_MS / 1000)} s, cut by the test's own timer`);
      const refused = r.lines.filter((l) => l.kind === "network");
      assert.ok(
        refused.some((l) => l.url.endsWith("/missing.bin") && l.status === 404 && l.from === "page"),
        `the page's 404 named: ${JSON.stringify(refused)}`,
      );
      assert.equal(refused.filter((l) => l.url.endsWith("/missing.bin")).length, 1, "named once");
      const over = r.lines.find((l) => l.kind === "gate-overrun");
      assert.ok(over?.network, `the overrun's network list: ${JSON.stringify(over)}`);
      assert.ok(over.network.failed.some((f) => f.url.endsWith("/missing.bin") && f.status === 404));
      const stuck = over.network.in_flight.find((f) => f.url === hang.url);
      assert.ok(stuck, `the world's address in flight: ${JSON.stringify(over.network.in_flight)}`);
      assert.equal(stuck.from, "worker");
      assert.ok(stuck.ms >= BOUND_MS - 1_000, `its age: ${String(stuck.ms)} ms`);
      // no answer at all: no byte of a body, no length
      assert.equal(stuck.bytes, 0, `its bytes so far: ${JSON.stringify(stuck)}`);
      assert.equal(stuck.length, null, `its length: ${JSON.stringify(stuck)}`);
      // the page's own document loaded long before the overrun: not still in flight
      assert.ok(
        !over.network.in_flight.some((f) => f.from === "page" && new URL(f.url).pathname === "/index.html"),
        `the page's own document in flight: ${JSON.stringify(over.network.in_flight)}`,
      );
      assert.ok(
        over.log.some((l) => l.includes("404") && l.includes("/missing.bin")),
        `the browser's log of the 404, its address with it: ${JSON.stringify(over.log)}`,
      );
    } finally {
      hang.close();
    }
  },
);

test(
  "a document whose body stalls stays in flight at an overrun, the page's own, loaded, never: its end is its frame's DOMContentLoaded",
  { skip: noChrome },
  async () => {
    const hang = await silent();
    const frame = await half();
    try {
      const r = await stalled(hang, { frame: frame.url });
      assert.notEqual(r.code, null, `still waiting after ${String(TEST_MS / 1000)} s, cut by the test's own timer`);
      const over = r.lines.find((l) => l.kind === "gate-overrun");
      assert.ok(over?.network, `the overrun's network list: ${JSON.stringify(over)}`);
      const stalledDoc = over.network.in_flight.find((f) => f.url === frame.url);
      assert.ok(stalledDoc, `the frame's stalled document in flight: ${JSON.stringify(over.network.in_flight)}`);
      assert.equal(stalledDoc.status, 200, "its answer begun: its status");
      assert.ok(stalledDoc.bytes > 0, `its first bytes counted: ${JSON.stringify(stalledDoc)}`);
      assert.ok(
        !over.network.in_flight.some((f) => new URL(f.url).pathname === "/index.html"),
        `the page's own document in flight: ${JSON.stringify(over.network.in_flight)}`,
      );
    } finally {
      frame.close();
      hang.close();
    }
  },
);

test(
  "the page's first requests, made before its network agent can be up, named every time: a script its document asks for as it is parsed, and a fetch at its module's evaluation",
  { skip: noChrome },
  async () => {
    const hang = await silent();
    try {
      const r = await stalled(hang, { early: true });
      assert.notEqual(r.code, null, `still waiting after ${String(TEST_MS / 1000)} s, cut by the test's own timer`);
      const refused = r.lines.filter((l) => l.kind === "network");
      const over = r.lines.find((l) => l.kind === "gate-overrun");
      for (const name of ["/early.js", "/missing.bin"]) {
        const named = refused.filter((l) => l.url.endsWith(name));
        assert.equal(named.length, 1, `${name} named once: ${JSON.stringify(refused)}`);
        assert.equal(named[0].status, 404, `${name}'s status`);
        assert.equal(named[0].from, "page", `${name} asked by the page`);
        assert.ok(
          over?.network.failed.some((f) => f.url.endsWith(name) && f.status === 404),
          `${name} in the overrun's list: ${JSON.stringify(over?.network)}`,
        );
      }
    } finally {
      hang.close();
    }
  },
);

test(
  "a leg no world feeds passes on its result passed, and fails on a result failed or none within its bound",
  { skip: noChrome },
  async () => {
    const page = stubLegPage();
    const passed = await drive(page, null, BOUND_MS, "copr");
    assert.equal(passed.code, 0, `the leg passed: exit ${String(passed.code)}; ${passed.err.slice(-400)}`);
    const failed = await drive(page, null, BOUND_MS, "mmr");
    assert.equal(failed.code, 1, `the leg failed: exit ${String(failed.code)}; ${failed.err.slice(-400)}`);
    const stalled = await drive(page, null, BOUND_MS, "rptcc");
    assert.notEqual(stalled.code, null, `still waiting after ${String(TEST_MS / 1000)} s, cut by the test's own timer`);
    assert.equal(stalled.code, 1, `a leg not reported fails: exit ${String(stalled.code)}`);
    const over = stalled.lines.find((l) => l.kind === "gate-overrun");
    assert.ok(over, `a line that says the overrun: ${JSON.stringify(stalled.lines.map((l) => l.kind))}`);
    assert.equal(over.leg, "rptcc", "the leg in flight");
    assert.ok(over.ms >= BOUND_MS && over.ms < BOUND_MS + 5_000, `its time: ${String(over.ms)} ms`);
  },
);
