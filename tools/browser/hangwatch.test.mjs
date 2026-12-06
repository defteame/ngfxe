// SPDX-License-Identifier: MPL-2.0
// Tests of the hang watcher (`./hangwatch.mjs`), over a fake browser connection that answers as each test says and the
// run's client over a socket that never answers: the capture's contents and order, the samples, the hit rules, failing
// steps, and a web view's page under the watch (`cdp.mjs`'s `attachPage`).
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { cpus, tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { gunzipSync } from "node:zlib";

import { attachPage, Cdp, until } from "./cdp.mjs";
import { startWatch } from "./hangwatch.mjs";

const alive = setInterval(() => {}, 60_000);
const made = [];
after(() => {
  clearInterval(alive);
  for (const d of made) rmSync(d, { recursive: true, force: true });
});

function temp() {
  const d = mkdtempSync(join(tmpdir(), "hangwatch-test-"));
  made.push(d);
  return d;
}

const NEVER = Symbol("never");

/// A fake DevTools connection that answers each call as `answer(method, params, sessionId, conn)` says: a value, an
/// `Error` (the call fails), or `NEVER` (it waits and fails at its deadline, as `cdp.mjs`'s calls do).
function browser(answer) {
  const listeners = new Set();
  const conn = {
    sent: [],
    closed: false,
    send(method, params = {}, sessionId = undefined, { deadline = 0 } = {}) {
      conn.sent.push({ method, params, sessionId });
      return new Promise((ok, fail) => {
        const timer =
          deadline > 0
            ? setTimeout(() => fail(new Error(`${method}: no answer in ${deadline / 1000} s`)), deadline)
            : null;
        Promise.resolve(answer(method, params, sessionId, conn)).then((r) => {
          if (r === NEVER) return;
          if (timer) clearTimeout(timer);
          if (r instanceof Error) fail(r);
          else ok(r);
        });
      });
    },
    on(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    emit(msg) {
      for (const l of [...listeners]) l(msg);
    },
    close() {
      conn.closed = true;
    },
  };
  return conn;
}

const PROCESSES = [
  { type: "browser", id: 100, cpuTime: 1 },
  { type: "GPU", id: 101, cpuTime: 2 },
  ...[102, 103, 104, 105, 106, 107, 108].map((id) => ({ type: "renderer", id, cpuTime: 3 })),
  { type: "utility", id: 109, cpuTime: 4 },
];

/// The default answers: one page, its probes answered, the processes listed; `over` replaces some.
function usual(over = {}) {
  return (method, params, sessionId, conn) => {
    if (method in over) return over[method](params, sessionId, conn);
    switch (method) {
      case "Target.getTargets":
        return { targetInfos: [{ targetId: "T1", type: "page", url: "http://127.0.0.1/app/" }] };
      case "Target.attachToTarget":
        return { sessionId: "S1-session" };
      case "SystemInfo.getProcessInfo":
        return { processInfo: PROCESSES };
      case "Page.captureScreenshot":
        return { data: "" };
      default:
        return {};
    }
  };
}

/// The run's client, over a socket that never answers (as in `cdp.test.mjs`).
function driver() {
  const cdp = new Cdp("ws://unused");
  cdp.ws = { send: () => {}, close: () => {} };
  return cdp;
}

/// The browser's children as `hangdump.ps1` lists them, with GPU process `gpu` started at `started`.
function kids(gpu, started) {
  return {
    browser: 100,
    children: [
      { pid: gpu, type: "gpu-process", started, switches: ["type", "gpu-preferences"] },
      { pid: 102, type: "renderer", started: "2026-11-16T00:00:00.000Z", switches: ["type"] },
    ],
  };
}

async function watch(answer, opts = {}) {
  const conn = browser(answer);
  const dumps = [];
  const w = await startWatch({
    url: "ws://test",
    connect: async () => conn,
    dump: async (a) => {
      dumps.push(a);
      // also in the connection's list, which gives the order of the capture's parts
      conn.sent.push({ method: `dump ${a.name ?? "children"}` });
      if (a.browser && a.children) {
        const list = opts.children?.(a.children) ?? kids(101, "2026-11-16T00:00:00.000Z");
        writeFileSync(join(a.folder, a.children), JSON.stringify(list));
      }
      if (opts.dumpMs) await new Promise((ok) => setTimeout(ok, opts.dumpMs));
      return opts.dumpResult ?? { code: 0, out: "dumped" };
    },
    pause: async () => {},
    every: 1e9,
    afterMs: 5,
    log: () => {},
    ...opts,
  });
  return { conn, dumps, w };
}

test("a driver's call reaching its deadline makes one capture, and a second makes none", async () => {
  const dir = temp();
  const profile = temp();
  writeFileSync(join(profile, "chrome_debug.log"), "[GPU] a line of Chrome's\n");
  const d = driver();
  const { dumps, w } = await watch(usual(), { driver: d, dir, profile, proc: { pid: 100 } });
  // a call still waiting at the hit (it is among the driver's last calls)
  d.send("Runtime.evaluate", { expression: "1" }, "s", { deadline: 60_000 }).catch(() => {});
  await assert.rejects(d.send("Page.captureScreenshot", {}, "s", { deadline: 30 }), /no answer in 0\.03 s/);
  await assert.rejects(d.send("Input.dispatchTouchEvent", {}, "s", { deadline: 30 }), /no answer/);
  const folder = await w.stop();
  assert.ok(folder, "a capture kept");
  assert.deepEqual(readdirSync(dir).length, 1, "one capture for two deadlines");
  const calls = JSON.parse(readFileSync(join(folder, "calls.json"), "utf8"));
  assert.deepEqual(
    calls.map((c) => [c.method, c.how]),
    [
      ["Runtime.evaluate", "waiting"],
      ["Page.captureScreenshot", "no answer"],
    ],
  );
  const watched = JSON.parse(readFileSync(join(folder, "watch.json"), "utf8"));
  assert.match(watched.reason, /the driver's Page\.captureScreenshot: no answer in 0\.03 s/);
  assert.equal(watched.pages[0].url, "http://127.0.0.1/app/");
  for (const name of ["at.json", "after.json"]) {
    const probed = JSON.parse(readFileSync(join(folder, name), "utf8"));
    assert.equal(probed.browser.ok, true, name);
    assert.equal(probed.pages[0].live.ok, true, name);
    assert.equal(probed.pages[0].shot.ok, true, name);
  }
  assert.ok(existsSync(join(folder, "processes.json")));
  // the threads, then the dumps, of the browser, its GPU and its six newest renderers (no utility process); then the
  // browser's children only
  assert.deepEqual(
    dumps.map((a) => [a.name ?? "children", a.threads ?? true, a.dumps ?? true, a.browser]),
    [
      ["threads.json", true, false, 100],
      ["dumps.json", false, true, 100],
      ["children", false, false, 100],
    ],
  );
  assert.deepEqual(dumps[0].pids, [100, 101, 103, 104, 105, 106, 107, 108]);
  assert.deepEqual(dumps[1].pids, dumps[0].pids);
  assert.equal(readFileSync(join(folder, "chrome_debug.log"), "utf8"), "[GPU] a line of Chrome's\n");
  const summary = readFileSync(join(folder, "summary.txt"), "utf8");
  assert.match(summary, /threads: done in \d+ ms \(from \+\d+ ms\)/);
  assert.match(summary, /dumps: done/);
  assert.match(summary, /event loop over the capture: largest delay/);
});

test("the capture's order: the threads at the trigger, the trace ended before the dumps, the probes again after", async () => {
  const dir = temp();
  const { conn, w } = await watch(
    usual({
      "Tracing.end": (_, __, c) => {
        setTimeout(() => c.emit({ method: "Tracing.tracingComplete", params: { stream: "H1" } }), 60);
        return {};
      },
      "IO.read": () => ({ data: "[]", eof: true }),
    }),
    {
      dir,
      trace: true,
      dumpMs: 10,
      traceWaitMs: 5_000,
      pause: (ms) => new Promise((ok) => setTimeout(ok, ms)),
    },
  );
  const at = conn.sent.length;
  w.trigger("a test's hit");
  const folder = await w.stop();
  const order = conn.sent.slice(at).map((c) => c.method);
  const first = (m) => order.indexOf(m);
  const last = (m) => order.lastIndexOf(m);
  assert.ok(first("dump threads.json") >= 0 && first("dump threads.json") < first("Tracing.end"), order.join(" "));
  assert.ok(last("IO.read") < first("dump dumps.json"), "the trace read before the dumps");
  // the pages probed at the trigger, before the dumps, and again after them
  assert.ok(first("Runtime.evaluate") < first("dump dumps.json"));
  assert.ok(last("Runtime.evaluate") > first("dump dumps.json"));
  assert.ok(last("Browser.getVersion") > first("dump dumps.json"));
  assert.ok(first("dump children") > first("dump dumps.json"), "the children again after the dumps");
  assert.ok(existsSync(join(folder, "trace.json.gz")));
});

test("a trace that never ends holds the dumps only until its wait is over, and is said", async () => {
  const dir = temp();
  const { conn, w } = await watch(usual(), {
    dir,
    trace: true,
    traceWaitMs: 50,
    traceMs: 400,
    pause: (ms) => new Promise((ok) => setTimeout(ok, ms)),
  });
  const t = Date.now();
  w.trigger("a test's hit");
  const folder = await w.stop();
  assert.ok(conn.sent.some((c) => c.method === "dump dumps.json"));
  const summary = readFileSync(join(folder, "summary.txt"), "utf8").split("\n");
  const dumped = summary.findIndex((l) => l.startsWith("dumps: done"));
  const traced = summary.findIndex((l) => l.startsWith("trace: Tracing.tracingComplete: nothing in 0.4 s"));
  assert.ok(dumped >= 0 && traced > dumped, summary.join("\n"));
  assert.ok(Date.now() - t >= 400);
});

test("the GPU process before and after: a new one said, the same one said", async () => {
  for (const [after, same] of [
    [kids(201, "2026-11-16T00:46:57.700Z"), false],
    [kids(101, "2026-11-16T00:00:00.000Z"), true],
  ]) {
    const dir = temp();
    const { w } = await watch(usual(), {
      dir,
      children: (name) => (name === "children-after.json" ? after : kids(101, "2026-11-16T00:00:00.000Z")),
    });
    w.trigger("a test's hit");
    const folder = await w.stop();
    const gpu = JSON.parse(readFileSync(join(folder, "gpu.json"), "utf8"));
    assert.equal(gpu.same, same);
    assert.deepEqual(
      gpu.at.map((g) => g.pid),
      [101],
    );
    assert.deepEqual(
      gpu.after.map((g) => g.pid),
      [after.children[0].pid],
    );
    assert.deepEqual(gpu.listed_at, [101]);
  }
});

test("a browser gone by the capture's end: its GPU process unknown, never said to have changed", async () => {
  const dir = temp();
  let gone = false;
  const alive = usual();
  // from the dumps on, the browser is gone: every call fails as on a closed connection, and it lists no child
  const { w } = await watch(
    (method, params, sessionId, conn) =>
      gone ? new Error(`${method}: the browser's DevTools connection closed`) : alive(method, params, sessionId, conn),
    {
      dir,
      children: (name) => {
        if (name === "children-at.json") return kids(101, "2026-11-16T00:00:00.000Z");
        gone = true;
        return { browser: 100, children: [] };
      },
    },
  );
  w.trigger("a test's hit");
  const folder = await w.stop();
  const gpu = JSON.parse(readFileSync(join(folder, "gpu.json"), "utf8"));
  assert.equal(gpu.same, null, "unknown: the browser listed no child after the capture");
  assert.match(gpu.unknown, /after the capture: no child of the browser listed/);
  assert.match(gpu.unknown, /Browser\.getVersion: the browser's DevTools connection closed/);
  assert.deepEqual(
    gpu.at.map((g) => g.pid),
    [101],
  );
  assert.deepEqual(gpu.after, []);
});

test("a browser still there that lists no GPU process after the capture: its GPU process said to have changed", async () => {
  const dir = temp();
  const { w } = await watch(usual(), {
    dir,
    children: (name) =>
      name === "children-after.json"
        ? {
            browser: 100,
            children: [{ pid: 102, type: "renderer", started: "2026-11-16T00:00:00.000Z", switches: ["type"] }],
          }
        : kids(101, "2026-11-16T00:00:00.000Z"),
  });
  w.trigger("a test's hit");
  const folder = await w.stop();
  const gpu = JSON.parse(readFileSync(join(folder, "gpu.json"), "utf8"));
  assert.equal(gpu.same, false);
  assert.equal(gpu.unknown, undefined);
  assert.deepEqual(gpu.after, []);
});

test("each sample has the browser's own answer and the event loop's delay, with the probes off too", async () => {
  const dir = temp();
  const { conn, w } = await watch(usual({ "Browser.getVersion": () => ({ product: "HeadlessChrome/0" }) }), {
    dir,
    probes: false,
    every: 10,
  });
  await new Promise((ok) => setTimeout(ok, 120));
  assert.equal(conn.sent.filter((c) => c.method === "Runtime.evaluate").length, 0);
  w.trigger("a test's hit");
  const folder = await w.stop();
  const watched = JSON.parse(readFileSync(join(folder, "watch.json"), "utf8"));
  assert.ok(watched.samples.length >= 2);
  for (const x of watched.samples) {
    assert.equal(x.browser.ok, true);
    assert.ok("max_ms" in x.loop && "p99_ms" in x.loop);
    // the machine's CPUs, each busy 0-100 % (or null when no time elapsed)
    assert.equal(x.cpus.length, cpus().length);
    assert.ok(x.cpus.every((c) => c === null || (c >= 0 && c <= 100)));
  }
  assert.ok("max_ms" in watched.loop);
});

test("each CPU's busy share is its time not idle over the time gone by since the last sample", async () => {
  const dir = temp();
  const at = (busy, idle) => ({ user: busy, nice: 0, sys: 0, idle, irq: 0 });
  // two CPUs: the first busy 3 of 4 parts, the second idle throughout, then no time elapsed on either
  const readings = [
    [at(0, 0), at(0, 0)],
    [at(300, 100), at(0, 400)],
    [at(300, 100), at(0, 400)],
  ];
  let n = 0;
  const { w } = await watch(usual(), {
    dir,
    every: 1e9,
    cpuTimes: () => readings[Math.min(n++, readings.length - 1)],
  });
  w.trigger("a test's hit");
  const folder = await w.stop();
  const watched = JSON.parse(readFileSync(join(folder, "watch.json"), "utf8"));
  assert.deepEqual(watched.cpus, [75, 0]);
  assert.match(readFileSync(join(folder, "summary.txt"), "utf8"), /the CPUs over the capture, busy %: null null/);
});

test("liveness probes missed in a row make a hit, one alone does not", async () => {
  const dir = temp();
  // the page's liveness probes: the first unanswered, the second answered, the third and fourth unanswered (the hit),
  // every one after answered (the capture's own probes)
  let n = 0;
  const { w } = await watch(
    usual({
      "Runtime.evaluate": () => {
        n += 1;
        return n === 2 || n > 4 ? {} : NEVER;
      },
    }),
    { dir, every: 10, liveMs: 30, misses: 2 },
  );
  for (let i = 0; i < 200 && w.hit() === null; i++) await new Promise((ok) => setTimeout(ok, 10));
  const folder = await w.stop();
  assert.ok(folder, "two misses in a row: a hit");
  const watched = JSON.parse(readFileSync(join(folder, "watch.json"), "utf8"));
  assert.match(watched.reason, /no answer to 2 liveness probes in a row/);
  // the miss before the answer made none: the hit came with the third and fourth probes, not the first
  assert.deepEqual(
    watched.pages[0].probes.slice(0, 4).map((p) => p.live.ok),
    [false, true, false, false],
  );
});

test("deadline alone (probes off): no page is asked anything before a hit, and a deadline still makes one", async () => {
  const dir = temp();
  const d = driver();
  const { conn, w } = await watch(usual(), { driver: d, dir, probes: false, every: 10 });
  await new Promise((ok) => setTimeout(ok, 120));
  assert.equal(conn.sent.filter((c) => c.method === "Runtime.evaluate").length, 0, "no liveness or frame probe sent");
  assert.ok(
    conn.sent.some((c) => c.method === "SystemInfo.getProcessInfo"),
    "the processes still sampled",
  );
  await assert.rejects(d.send("Input.dispatchTouchEvent", {}, "s", { deadline: 30 }), /no answer/);
  const folder = await w.stop();
  assert.ok(folder, "a deadline makes a hit");
  const watched = JSON.parse(readFileSync(join(folder, "watch.json"), "utf8"));
  assert.equal(watched.probes, false);
  assert.match(watched.reason, /Input\.dispatchTouchEvent/);
});

test("a probe failing on a page between documents is no miss: only an unanswered one is", async () => {
  const dir = temp();
  const { w } = await watch(
    usual({ "Runtime.evaluate": () => new Error("Runtime.evaluate: Execution context was destroyed.") }),
    { dir, every: 10, liveMs: 30, misses: 2 },
  );
  await new Promise((ok) => setTimeout(ok, 300));
  assert.equal(w.hit(), null);
  assert.equal(await w.stop(), null);
});

test("a step that fails is said in the summary, never thrown", async () => {
  const dir = temp();
  const { w } = await watch(usual({ "Page.captureScreenshot": () => new Error("Page.captureScreenshot: refused") }), {
    dir,
    dumpResult: { code: 1, out: "open: error 5" },
  });
  w.trigger("a test's hit");
  const folder = await w.stop();
  const summary = readFileSync(join(folder, "summary.txt"), "utf8");
  assert.match(summary, /^a test's hit/);
  assert.match(summary, /threads: hangdump\.ps1 exit 1/);
  assert.match(summary, /dumps: hangdump\.ps1 exit 1/);
  assert.match(readFileSync(join(folder, "dumps.txt"), "utf8"), /open: error 5/);
  const after = JSON.parse(readFileSync(join(folder, "after.json"), "utf8"));
  assert.equal(after.pages[0].shot.ok, false);
});

test("the trace is kept from its stream, and each page's CPU profile", async () => {
  const dir = temp();
  const chunks = ['[{"name":', '"frame"}]'];
  const { w } = await watch(
    usual({
      "Tracing.end": (_, __, conn) => {
        setTimeout(() => conn.emit({ method: "Tracing.tracingComplete", params: { stream: "H1" } }), 5);
        return {};
      },
      "IO.read": () => {
        const data = chunks.shift();
        return { data, eof: chunks.length === 0 };
      },
      "Profiler.stop": () => ({ profile: { nodes: [], samples: [] } }),
    }),
    { dir, trace: true },
  );
  w.trigger("a test's hit");
  const folder = await w.stop();
  assert.equal(gunzipSync(readFileSync(join(folder, "trace.json.gz"))).toString(), '[{"name":"frame"}]');
  const profiles = readdirSync(folder).filter((f) => f.endsWith(".cpuprofile"));
  assert.equal(profiles.length, 1);
  assert.match(readFileSync(join(folder, "summary.txt"), "utf8"), /trace: done/);
});

test("a call answered slowly, under its deadline, is kept as a near miss, light: the call and the probes", async () => {
  const dir = temp();
  const sent = [];
  const d = new Cdp("ws://unused");
  d.ws = { send: (text) => sent.push(JSON.parse(text)), close: () => {} };
  const { w } = await watch(usual(), { driver: d, dir, slowMs: 50 });
  const shot = d.send("Page.captureScreenshot", {}, "s", { deadline: 30_000 });
  // a slow evaluation is the page's own work (a promise awaited): never a near miss
  const ev = d.send("Runtime.evaluate", { expression: "1" }, "s", { deadline: 30_000 });
  await new Promise((ok) => setTimeout(ok, 80));
  d.dispatch({ id: sent[0].id, result: { data: "" } });
  d.dispatch({ id: sent[1].id, result: {} });
  await Promise.all([shot, ev]);
  assert.equal(await w.stop(), null, "no hit");
  const folders = readdirSync(dir);
  assert.equal(folders.length, 1);
  assert.match(folders[0], /-slow$/);
  const kept = JSON.parse(readFileSync(join(dir, folders[0], "slow.json"), "utf8"));
  assert.deepEqual(
    kept.slow.map((c) => c.method),
    ["Page.captureScreenshot"],
  );
  assert.ok(kept.slow[0].ms >= 50);
});

test("without a hit nothing is kept, and the watch's connection is closed", async () => {
  const dir = join(temp(), "hits");
  mkdirSync(dir);
  const { conn, w } = await watch(usual(), { dir });
  assert.equal(await w.stop(), null);
  assert.deepEqual(readdirSync(dir), []);
  assert.equal(conn.closed, true);
  // a trigger after the stop keeps nothing
  assert.equal(w.trigger("late"), null);
});

// --- a web view's page under the watch (`cdp.mjs`'s `attachPage`) --------------------------------------------------

/// A fake web view's DevTools on a port of the test's own, as `attachPage` finds them: `/json/version` and a WebSocket
/// (text frames each way, a close) that answers each call as `answer` says, for the page's client and a watch's
/// connection alike. `sockets`: the connections made, each marked `closed` once it is.
async function webView(answer) {
  const sockets = [];
  const raw = new Set();
  const srv = createServer((_, res) => {
    const at = `ws://127.0.0.1:${String(srv.address().port)}/devtools/browser/wv`;
    res.writeHead(200, { "content-type": "application/json" });
    res.end(JSON.stringify({ Browser: "Edg/142.0.3595.53", webSocketDebuggerUrl: at }));
  });
  srv.on("upgrade", (req, socket) => {
    raw.add(socket);
    const key = `${req.headers["sec-websocket-key"]}258EAFA5-E914-47DA-95CA-C5AB0DC85B11`;
    const accept = createHash("sha1").update(key).digest("base64");
    socket.write(
      "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n" +
        `Sec-WebSocket-Accept: ${accept}\r\n\r\n`,
    );
    const s = { closed: false };
    sockets.push(s);
    const send = (value) => {
      const body = Buffer.from(JSON.stringify(value));
      let head;
      if (body.length < 126) head = Buffer.from([0x81, body.length]);
      else if (body.length < 65536) head = Buffer.from([0x81, 126, body.length >> 8, body.length & 255]);
      else {
        head = Buffer.alloc(10);
        head[0] = 0x81;
        head[1] = 127;
        head.writeBigUInt64BE(BigInt(body.length), 2);
      }
      if (!socket.destroyed) socket.write(Buffer.concat([head, body]));
    };
    let buf = Buffer.alloc(0);
    socket.on("data", (d) => {
      buf = Buffer.concat([buf, d]);
      for (;;) {
        if (buf.length < 2) return;
        const op = buf[0] & 15;
        let len = buf[1] & 127;
        let at = 2;
        if (len === 126) {
          if (buf.length < 4) return;
          len = buf.readUInt16BE(2);
          at = 4;
        } else if (len === 127) {
          if (buf.length < 10) return;
          len = Number(buf.readBigUInt64BE(2));
          at = 10;
        }
        if (buf.length < at + 4 + len) return;
        const mask = buf.subarray(at, at + 4);
        const body = Buffer.from(buf.subarray(at + 4, at + 4 + len)).map((b, i) => b ^ mask[i % 4]);
        buf = buf.subarray(at + 4 + len);
        if (op === 8) {
          s.closed = true;
          socket.end(Buffer.from([0x88, 0]));
          return;
        }
        if (op !== 1) continue;
        const { id, method, params, sessionId } = JSON.parse(body.toString("utf8"));
        void Promise.resolve(answer(method, params ?? {}, sessionId, s)).then((r) => {
          if (r === NEVER) return;
          send(r instanceof Error ? { id, error: { message: r.message } } : { id, result: r });
        });
      }
    });
    socket.on("close", () => {
      s.closed = true;
    });
    socket.on("error", () => {});
  });
  await new Promise((ok) => srv.listen(0, "127.0.0.1", ok));
  return {
    port: srv.address().port,
    sockets,
    close: () => {
      for (const r of raw) r.destroy();
      return new Promise((ok) => srv.close(ok));
    },
  };
}

/// A call of the page's driver that is never answered: the page is stuck on it.
const STUCK = "'stuck'";
const stuck = usual({
  "Runtime.evaluate": (params) => (params.expression === STUCK ? NEVER : { result: { value: 1 } }),
});

test("a web view's page attached under the watch: its own call reaching its deadline makes one capture, its web view's", async () => {
  const dir = temp();
  const wv = await webView(stuck);
  const dumps = [];
  try {
    const p = await attachPage(wv.port, "http://127.0.0.1/app/", {
      ms: 5_000,
      watch: {
        dir,
        dump: async (a) => {
          dumps.push(a);
          return { code: 0, out: "dumped" };
        },
        pause: async () => {},
        every: 1e9,
        afterMs: 5,
        log: () => {},
      },
    });
    await assert.rejects(p.eval(STUCK, { deadline: 30 }), /Runtime\.evaluate: no answer in 0\.03 s/);
    const kept = await p.close?.();
    const folders = readdirSync(dir);
    assert.equal(folders.length, 1, "one capture");
    assert.match(folders[0], new RegExp(`^webview-${String(wv.port)}-`), "named for the web view's port");
    assert.equal(kept, join(dir, folders[0]), "the page's close answers the capture's folder");
    const watched = JSON.parse(readFileSync(join(dir, folders[0], "watch.json"), "utf8"));
    assert.match(watched.reason, /the driver's Runtime\.evaluate: no answer in 0\.03 s/);
    assert.equal(watched.pages[0].url, "http://127.0.0.1/app/");
    const calls = JSON.parse(readFileSync(join(dir, folders[0], "calls.json"), "utf8"));
    assert.deepEqual(calls.at(-1).method, "Runtime.evaluate");
    assert.equal(calls.at(-1).how, "no answer");
    assert.ok(dumps.length > 0, "the threads and dumps asked");
    // both the page's connection and the watch's are closed
    assert.equal(wv.sockets.length, 2);
    await until(() => wv.sockets.every((s) => s.closed), 5_000, "both connections closed");
  } finally {
    await wv.close();
  }
});

test("under NGFXE_HANG_WATCH a web view's page has a watch on a connection of its own; `watch: null` none; nothing kept without a hit", async () => {
  const dir = join(temp(), "hits");
  mkdirSync(dir);
  const had = process.env.NGFXE_HANG_WATCH;
  process.env.NGFXE_HANG_WATCH = dir;
  const watched = await webView(stuck);
  const plain = await webView(stuck);
  try {
    const p = await attachPage(watched.port, "http://127.0.0.1/app/", { ms: 5_000 });
    assert.equal(watched.sockets.length, 2, "the page's connection and the watch's");
    assert.equal(await p.close?.(), null, "no hit: nothing kept");
    assert.deepEqual(readdirSync(dir), []);
    const q = await attachPage(plain.port, "http://127.0.0.1/app/", { ms: 5_000, watch: null });
    assert.equal(plain.sockets.length, 1, "the page's connection alone");
    await q.close?.();
  } finally {
    if (had === undefined) delete process.env.NGFXE_HANG_WATCH;
    else process.env.NGFXE_HANG_WATCH = had;
    await watched.close();
    await plain.close();
  }
});
