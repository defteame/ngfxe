// SPDX-License-Identifier: MPL-2.0
// The hang watcher: when a page stops answering the DevTools (a capture, a touch or an evaluation unanswered while the
// run goes on), it keeps evidence of where it is stuck. Under `NGFXE_HANG_WATCH=DIR`, cdp.mjs's `launch` starts one per
// browser and its `attachPage` one per web view. It holds its own DevTools connection, so the driver's calls and its
// own never wait on each other, and every `PROBE_MS` it samples:
// - the browser's own answer (`Browser.getVersion`, `LIVE_MS`), asking no page;
// - each Chrome process's CPU time (`SystemInfo.getProcessInfo`): which process spins and which stands still;
// - this process's event-loop delay since the last sample (max, 99th percentile, mean): a deadline missed because of
//   this side is not the browser's;
// - each CPU's busy share since the last sample (`cpus`, percent): a run whose CPUs are all full while its calls go
//   unanswered is starved by other work, not stuck;
// - each page's liveness, a bare evaluation (`LIVE_MS`);
// - every `FRAME_EVERY_MS`, each page's frames: two animation frames (`FRAME_MS`).
// A hit is one of the driver's calls reaching its deadline (cdp.mjs's `onDeadline`), or `MISSES` probes of a page
// missed in a row. `NGFXE_HANG_PROBES=0` (`probes: false`) asks no page anything until a hit: the control for what the
// probes themselves change (the browser, processes, event loop and CPUs are still sampled). On the first hit per
// browser, while the stall may still be on, it writes into DIR/<label>-<time>/:
// 1. at once: the driver's last calls (`calls.json`) and the watch so far (`watch.json`); then together the browser's
//    children (`children-at.json`: the GPU process's id and start), the threads' states (`threads.json`), the trace's
//    end (`NGFXE_HANG_TRACE=1`: a ring buffer started with the browser), each page's CPU profile, each page and the
//    browser probed with a small capture (`at.json`), and the processes' CPU over `AFTER_MS` (`processes.json`);
// 2. the minidumps (`dumps.json`, `hangdump.ps1`), after the threads are read and the trace has ended (or
//    `TRACE_WAIT_MS` has passed), because a dump pauses a process and neither should see that;
// 3. then the pages and the browser probed again (`after.json`), the browser's children again (`children-after.json`;
//    `gpu.json` says whether the GPU process is the same, or why it cannot tell), Chrome's own log, and each step's
//    time from the hit, with the event-loop delay and the CPUs over the capture (`summary.txt`).
// A failing step is recorded there, never thrown. Without a hit nothing is kept; the trace buffer goes with the browser.
import { spawn } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { cpus } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { monitorEventLoopDelay } from "node:perf_hooks";
import { gzipSync } from "node:zlib";

import { Cdp } from "./cdp.mjs";

/// How often the watcher samples the processes and probes each page, milliseconds.
export const PROBE_MS = 2_000;
/// A liveness probe's deadline (a bare evaluation on the page's main thread), milliseconds.
export const LIVE_MS = 1_500;
/// How often a page's frames are probed, and the probe's deadline (two animation frames), milliseconds.
export const FRAME_EVERY_MS = 10_000;
export const FRAME_MS = 3_000;
/// Probes of one kind missed in a row that make a hit.
export const MISSES = 2;
/// How long the processes are watched from a hit, for their CPU's deltas, milliseconds.
export const AFTER_MS = 10_000;
/// How long the minidumps wait for the trace to end, from the hit, milliseconds; then they go ahead, and a trace that
/// ends later is still kept.
export const TRACE_WAIT_MS = 10_000;
/// How many process samples and probes per page are kept until a hit.
export const KEEP = 30;
/// A near miss: a call that waits on the page's frames or input (`SLOW_METHODS`) and ends after at least `SLOW_MS` but
/// before its deadline. Near misses are kept lightly at the browser's close, in a folder ending `-slow`: the calls,
/// probes and process samples around them, with no dumps or trace.
export const SLOW_MS = 5_000;
export const SLOW_METHODS = /^(Page\.captureScreenshot|Page\.navigate|Input\.)/;
/// The trace's categories (`NGFXE_HANG_TRACE=1`): a frame's path from page to screen, input and the GPU.
export const TRACE_CATEGORIES = [
  "toplevel",
  "benchmark",
  "gpu",
  "viz",
  "cc",
  "input",
  "renderer.scheduler",
  "blink",
  "disabled-by-default-devtools.timeline",
  "disabled-by-default-devtools.timeline.frame",
  "disabled-by-default-viz.surface_id_flow",
  "disabled-by-default-gpu.service",
];

const LIVE = "performance.now()";
// a hidden page draws no frames by design: reported "hidden" at once, never counted as a miss
const FRAME =
  'document.visibilityState !== "visible" ? "hidden" : ' +
  "new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(() => ok(true))))";
/// Whether a probe's failure is the page not answering (its deadline) rather than a page between two documents (a
/// context gone mid-navigation), which is no miss.
const unanswered = (r) => !r.ok && /no answer in/.test(r.error ?? "");

const here = dirname(fileURLToPath(import.meta.url));

/// A time for a folder's name: `2026-11-15T21-04-05-123Z`.
function stamp(t = Date.now()) {
  return new Date(t).toISOString().replace(/[:.]/g, "-");
}

function said(e) {
  return String(e?.message ?? e).split("\n")[0];
}

function keep(list, item, n = KEEP) {
  list.push(item);
  if (list.length > n) list.splice(0, list.length - n);
}

/// A promise's outcome within `ms`: `{ ok, ms, value }` or `{ ok: false, ms, error }`.
async function within(promise, ms, what) {
  const t = Date.now();
  let timer = null;
  try {
    const value = await Promise.race([
      promise,
      new Promise((_, fail) => {
        timer = setTimeout(() => fail(new Error(`${what}: nothing in ${ms / 1000} s`)), ms);
      }),
    ]);
    return { ok: true, ms: Date.now() - t, value };
  } catch (e) {
    return { ok: false, ms: Date.now() - t, error: said(e) };
  } finally {
    clearTimeout(timer);
  }
}

/// Looks inside the processes with `hangdump.ps1` (Windows PowerShell; nothing elsewhere): `browser`'s children into
/// `folder/children` (when a browser is given), the thread states (`threads`) or minidumps (`dumps`) of `pids`, the
/// findings into `folder/name`. Returns `{ code, out }`: the script's exit code and the tail of its output.
export function runDump({
  folder,
  pids = [],
  browser = null,
  children = "children.json",
  threads = true,
  dumps = true,
  name = "dump.json",
  timeoutMs = 180_000,
}) {
  if (process.platform !== "win32") return Promise.resolve({ code: null, out: "not on Windows: no dump" });
  const args = ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", join(here, "hangdump.ps1"), "-Out", folder];
  if (pids.length > 0) args.push("-Pids", pids.join(","));
  if (browser) args.push("-Browser", String(browser), "-Children", children);
  if (!threads) args.push("-NoThreads");
  if (!dumps) args.push("-NoDump");
  args.push("-Name", name);
  return new Promise((ok) => {
    const ps = spawn("powershell", args, { stdio: ["ignore", "pipe", "pipe"] });
    let out = "";
    const take = (d) => {
      out = (out + d).slice(-4000);
    };
    ps.stdout.on("data", take);
    ps.stderr.on("data", take);
    const timer = setTimeout(() => ps.kill(), timeoutMs);
    ps.on("exit", (code) => {
      clearTimeout(timer);
      ok({ code, out });
    });
    ps.on("error", (e) => {
      clearTimeout(timer);
      ok({ code: null, out: said(e) });
    });
  });
}

/// Starts a browser's watcher. `url`: the browser's DevTools address; `driver`: the run's client (its `recent` and
/// `onDeadline` are set here); `proc`: the browser's process; `profile`: its folder (for `chrome_debug.log`); `dir`:
/// where a hit is kept. `connect`, `dump`, `pause` and the times are for tests. Returns `{ stop, trigger, hit }`:
/// `stop()` ends the watch (finishing a capture under way), `trigger(why)` makes a hit, and `hit()` returns the
/// capture's folder once one is kept (null before).
export async function startWatch({
  url,
  driver = null,
  proc = null,
  profile = null,
  dir,
  label = "browser",
  trace = process.env.NGFXE_HANG_TRACE === "1",
  probes = process.env.NGFXE_HANG_PROBES !== "0",
  connect = (u) => new Cdp(u).open(),
  dump = runDump,
  pause = (ms) => new Promise((ok) => setTimeout(ok, ms)),
  every = PROBE_MS,
  liveMs = LIVE_MS,
  frameEvery = FRAME_EVERY_MS,
  frameMs = FRAME_MS,
  misses = MISSES,
  afterMs = AFTER_MS,
  traceWaitMs = TRACE_WAIT_MS,
  traceMs = 60_000,
  slowMs = SLOW_MS,
  cpuTimes = () => cpus().map((c) => c.times),
  log = (line) => console.error(`hangwatch: ${line}`),
}) {
  const cdp = await connect(url);
  const samples = [];
  const pages = new Map();
  let lastFrame = Date.now();
  let busy = false;
  let stopped = false;
  let capture = null;
  let folder = null;
  let tracing = false;

  const send = (method, params = {}, sessionId = undefined, deadline = 5_000) =>
    cdp.send(method, params, sessionId, { deadline });

  // this process's event-loop delay since the last look, milliseconds
  const loop = monitorEventLoopDelay({ resolution: 10 });
  loop.enable();
  const loopNow = () => {
    const r =
      loop.count > 0
        ? {
            max_ms: Math.round(loop.max / 1e5) / 10,
            p99_ms: Math.round(loop.percentile(99) / 1e5) / 10,
            mean_ms: Math.round(loop.mean / 1e5) / 10,
          }
        : { max_ms: null, p99_ms: null, mean_ms: null };
    loop.reset();
    return r;
  };

  // each CPU's busy share since the last look, percent (null for a CPU with no time elapsed)
  let lastCpus = cpuTimes();
  const cpuNow = () => {
    const now = cpuTimes();
    const busy = now.map((t, i) => {
      const was = lastCpus[i];
      if (!was) return null;
      const all = (x) => x.user + x.nice + x.sys + x.idle + x.irq;
      const span = all(t) - all(was);
      return span > 0 ? Math.round((100 * (span - (t.idle - was.idle))) / span) : null;
    });
    lastCpus = now;
    return busy;
  };

  const attaching = new Set();
  const attach = async (info) => {
    if (info.type !== "page" || attaching.has(info.targetId)) return;
    if ([...pages.values()].some((p) => p.targetId === info.targetId)) return;
    attaching.add(info.targetId);
    try {
      const { sessionId } = await send("Target.attachToTarget", { targetId: info.targetId, flatten: true });
      const page = { targetId: info.targetId, url: info.url, miss: 0, frameMiss: 0, probes: [], profiling: false };
      pages.set(sessionId, page);
      if (trace) {
        await send("Profiler.enable", {}, sessionId);
        await send("Profiler.setSamplingInterval", { interval: 1000 }, sessionId);
        await send("Profiler.start", {}, sessionId);
        page.profiling = true;
      }
    } catch (e) {
      log(`a page not watched (${info.url}): ${said(e)}`);
    } finally {
      attaching.delete(info.targetId);
    }
  };

  const off = cdp.on((msg) => {
    if (msg.method === "Target.targetCreated") void attach(msg.params.targetInfo);
    else if (msg.method === "Target.targetInfoChanged") {
      for (const p of pages.values())
        if (p.targetId === msg.params.targetInfo.targetId) p.url = msg.params.targetInfo.url;
    } else if (msg.method === "Target.detachedFromTarget") pages.delete(msg.params.sessionId);
  });

  const probe = async (sessionId, expression, ms, awaitPromise = false) => {
    const t = Date.now();
    try {
      await cdp.send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise }, sessionId, {
        deadline: ms,
      });
      return { ok: true, ms: Date.now() - t };
    } catch (e) {
      return { ok: false, ms: Date.now() - t, error: said(e) };
    }
  };

  const processes = async () => {
    try {
      const { processInfo } = await send("SystemInfo.getProcessInfo", {}, undefined, liveMs);
      return processInfo;
    } catch (e) {
      return { error: said(e) };
    }
  };

  // the browser's own answer, asking no page
  const browserProbe = async (ms = liveMs) => {
    const t = Date.now();
    try {
      await send("Browser.getVersion", {}, undefined, ms);
      return { ok: true, ms: Date.now() - t };
    } catch (e) {
      return { ok: false, ms: Date.now() - t, error: said(e) };
    }
  };

  // near misses: the driver's slow calls as each is seen, with the probes and samples of the moment
  const slow = [];
  const noted = new Set();
  const noteSlow = () => {
    for (const c of driver?.recent ?? []) {
      if (noted.has(c.id) || c.how === "waiting" || (c.ms ?? 0) < slowMs || !SLOW_METHODS.test(c.method)) continue;
      noted.add(c.id);
      slow.push({
        ...c,
        seen: Date.now(),
        samples: samples.slice(-5),
        pages: [...pages.values()].map((p) => ({ url: p.url, probes: p.probes.slice(-10) })),
      });
    }
  };

  const tick = async () => {
    if (busy || stopped || capture) return;
    busy = true;
    try {
      const t = Date.now();
      noteSlow();
      const browser = await browserProbe();
      keep(samples, { t, loop: loopNow(), cpus: cpuNow(), browser, processes: await processes() });
      const frames = t - lastFrame >= frameEvery;
      if (frames) lastFrame = t;
      for (const [sessionId, page] of probes ? [...pages] : []) {
        const live = await probe(sessionId, LIVE, liveMs);
        const frame = frames ? await probe(sessionId, FRAME, frameMs, true) : null;
        keep(page.probes, { t, live, frame });
        page.miss = unanswered(live) ? page.miss + 1 : 0;
        if (frame) page.frameMiss = unanswered(frame) ? page.frameMiss + 1 : 0;
        if (page.miss >= misses) trigger(`${page.url}: no answer to ${misses} liveness probes in a row`);
        else if (page.frameMiss >= misses) trigger(`${page.url}: no frame for ${misses} frame probes in a row`);
      }
    } finally {
      busy = false;
    }
  };

  const steps = [];
  const write = (name, value) =>
    writeFileSync(
      join(folder, name),
      typeof value === "string" || Buffer.isBuffer(value) ? value : JSON.stringify(value, null, 1),
    );

  const save = async (reason) => {
    const at = Date.now();
    folder = join(dir, `${label}-${stamp(at)}`);
    mkdirSync(folder, { recursive: true });
    log(`a hit: ${reason}; kept in ${folder}`);
    // a step, recorded with its start time from the trigger
    const timed = async (name, fn) => {
      const from = Date.now() - at;
      const t = Date.now();
      try {
        const v = await fn();
        steps.push(`${name}: done in ${String(Date.now() - t)} ms (from +${String(from)} ms)`);
        return v;
      } catch (e) {
        steps.push(`${name}: ${said(e)} (after ${String(Date.now() - t)} ms, from +${String(from)} ms)`);
        return null;
      }
    };
    const before = processes();
    await timed("calls", () => write("calls.json", driver?.recent ?? []));
    await timed("watch", () =>
      write("watch.json", {
        reason,
        probes,
        at: new Date(at).toISOString(),
        browser_pid: proc?.pid ?? null,
        loop: loopNow(),
        cpus: cpuNow(),
        samples,
        pages: [...pages].map(([sessionId, p]) => ({ sessionId, targetId: p.targetId, url: p.url, probes: p.probes })),
      }),
    );

    // 1. at the trigger, together: the threads (and the browser's children), the trace's end, the profiles, the
    // probes and the processes' CPU from here. The processes are the browser's newest list (it may not answer now)
    // plus the GPU's children the script finds.
    const now = await Promise.race([before, pause(Math.min(liveMs, 500)).then(() => null)]);
    const good = [...samples].reverse().find((x) => Array.isArray(x.processes))?.processes;
    const listed = Array.isArray(now) ? now : Array.isArray(good) ? good : await before;
    const known = Array.isArray(listed) ? listed : [];
    const pids = [
      ...new Set([
        ...(proc?.pid ? [proc.pid] : []),
        ...known.filter((p) => p.type === "browser" || p.type === "GPU").map((p) => p.id),
        ...known
          .filter((p) => p.type === "renderer")
          .map((p) => p.id)
          .slice(-6),
      ]),
    ];
    const browser = proc?.pid ?? known.find((p) => p.type === "browser")?.id ?? null;
    const threads = timed("threads", async () => {
      const r = await dump({ folder, pids, browser, children: "children-at.json", dumps: false, name: "threads.json" });
      write("threads.txt", `exit ${String(r.code)}\n${r.out}`);
      if (r.code !== 0) throw new Error(`hangdump.ps1 exit ${String(r.code)}`);
    });
    const traced = tracing ? timed("trace", () => endTrace()) : Promise.resolve();
    const profiled = Promise.all(
      [...pages]
        .filter(([, p]) => p.profiling)
        .map(([sessionId, p]) =>
          timed(`profile ${p.url}`, async () => {
            const { profile: prof } = await send("Profiler.stop", {}, sessionId, 30_000);
            write(`page-${sessionId.slice(0, 8)}.cpuprofile`, prof);
          }),
        ),
    );
    const probed = timed("at", async () => write("at.json", await probeAll()));
    const cpu = timed("processes", async () => {
      const first = await before;
      await pause(Math.max(0, afterMs - (Date.now() - at)));
      const later = await processes();
      write("processes.json", { before: first, after: later, after_ms: Date.now() - at });
    });

    // 2. the minidumps, once the threads are read and the trace is ended (or its wait is over)
    await threads;
    await Promise.race([traced, pause(Math.max(0, traceWaitMs - (Date.now() - at)))]);
    await timed("dumps", async () => {
      const r = await dump({
        folder,
        pids,
        browser,
        children: "children-dumps.json",
        threads: false,
        name: "dumps.json",
      });
      write("dumps.txt", `exit ${String(r.code)}\n${r.out}`);
      if (r.code !== 0) throw new Error(`hangdump.ps1 exit ${String(r.code)}`);
    });

    // 3. then: the probes again, the browser's children again (is the GPU process the same one?), the log
    await probed;
    await timed("after", async () => write("after.json", await probeAll()));
    await timed("children after", async () => {
      const r = await dump({ folder, browser, children: "children-after.json", threads: false, dumps: false });
      if (r.code !== 0) throw new Error(`hangdump.ps1 exit ${String(r.code)}`);
    });
    await cpu;
    await timed("gpu", () => write("gpu.json", gpuAround(folder, known)));
    await profiled;
    await traced;
    if (profile) {
      await timed("chrome log", () => {
        const from = join(profile, "chrome_debug.log");
        if (!existsSync(from)) throw new Error("no chrome_debug.log in the profile");
        copyFileSync(from, join(folder, "chrome_debug.log"));
      });
    }
    const l = loopNow();
    steps.push(
      `this process's event loop over the capture: largest delay ${String(l.max_ms)} ms, 99th percentile ${String(l.p99_ms)} ms`,
      `the CPUs over the capture, busy %: ${cpuNow()
        .map((c) => String(c))
        .join(" ")}`,
    );
    write("summary.txt", `${reason}\n${steps.join("\n")}\n`);
    return folder;
  };

  // each page probed (liveness, frames, a small capture) and the browser's own answer, deadlines of 5 s
  const probeAll = async () => {
    const browser = browserProbe(5_000);
    const out = [];
    for (const [sessionId, p] of [...pages]) {
      const live = await probe(sessionId, LIVE, 5_000);
      const frame = await probe(sessionId, FRAME, 5_000, true);
      const shot = await within(
        send(
          "Page.captureScreenshot",
          { format: "png", clip: { x: 0, y: 0, width: 64, height: 64, scale: 1 } },
          sessionId,
          5_000,
        ),
        6_000,
        "Page.captureScreenshot",
      );
      out.push({ url: p.url, live, frame, shot: { ok: shot.ok, ms: shot.ms, error: shot.error } });
    }
    return { browser: await browser, pages: out };
  };

  // the GPU process at the trigger and after the capture: its id and start from the script's lists of the browser's
  // children, and its id from the browser's own list. `same` is null (`unknown` says why) when a list is missing or
  // names no child of the browser; a browser that has gone lists none, which says nothing about its GPU
  const gpuAround = (at, known) => {
    const json = (name) => {
      const f = join(at, name);
      return existsSync(f) ? JSON.parse(readFileSync(f, "utf8").replace(/^\uFEFF/, "")) : null;
    };
    const children = (name) => {
      const list = json(name);
      if (list === null) return null;
      const kids = list.children ?? [];
      return Array.isArray(kids) ? kids : kids ? [kids] : [];
    };
    const gpus = (kids) =>
      kids === null
        ? null
        : kids
            .filter((k) => k.type === "gpu-process")
            .map((k) => ({ pid: k.pid, started: k.started, switches: k.switches }));
    const atKids = children("children-at.json");
    const afterKids = children("children-after.json");
    const first = gpus(atKids);
    const last = gpus(afterKids);
    // if the browser did not answer after the dumps (`after.json`), that is why it lists no child
    const answer = json("after.json")?.browser;
    const unknown = [
      ["at the trigger", atKids, null],
      ["after the capture", afterKids, answer && !answer.ok ? answer.error : null],
    ]
      .filter(([, kids]) => kids === null || kids.length === 0)
      .map(
        ([when, kids, why]) =>
          `${when}: ${kids === null ? "no list of the browser's children" : "no child of the browser listed"}` +
          (why ? ` (the browser's own answer then: ${why})` : ""),
      );
    const key = (list) =>
      (list ?? [])
        .map((k) => `${String(k.pid)}@${String(k.started)}`)
        .sort()
        .join(",");
    return {
      at: first,
      after: last,
      listed_at: known.filter((p) => p.type === "GPU").map((p) => p.id),
      same: unknown.length > 0 ? null : key(first) === key(last),
      ...(unknown.length > 0 ? { unknown: unknown.join("; ") } : {}),
    };
  };

  const endTrace = async () => {
    const complete = new Promise((ok) => {
      const stop = cdp.on((msg) => {
        if (msg.method === "Tracing.tracingComplete") {
          stop();
          ok(msg.params);
        }
      });
    });
    await send("Tracing.end", {}, undefined, traceMs);
    const done = await within(complete, traceMs, "Tracing.tracingComplete");
    if (!done.ok) throw new Error(done.error);
    const handle = done.value.stream;
    const chunks = [];
    for (;;) {
      const r = await send("IO.read", { handle, size: 1 << 20 }, undefined, 10_000);
      chunks.push(r.base64Encoded ? Buffer.from(r.data, "base64") : Buffer.from(r.data ?? ""));
      if (r.eof) break;
    }
    await send("IO.close", { handle }).catch(() => {});
    write("trace.json.gz", gzipSync(Buffer.concat(chunks)));
  };

  const trigger = (reason) => {
    if (capture || stopped) return capture;
    capture = save(reason).catch((e) => {
      log(`the capture failed: ${said(e)}`);
      return folder;
    });
    return capture;
  };

  if (driver) {
    driver.recent = [];
    driver.onDeadline = ({ method, ms }) => {
      void trigger(`the driver's ${method}: no answer in ${String(ms / 1000)} s`);
    };
  }
  try {
    await send("Target.setDiscoverTargets", { discover: true });
    const { targetInfos } = await send("Target.getTargets");
    for (const info of targetInfos ?? []) await attach(info);
    if (trace) {
      await send("Tracing.start", {
        traceConfig: { recordMode: "recordContinuously", includedCategories: TRACE_CATEGORIES },
        transferMode: "ReturnAsStream",
      });
      tracing = true;
    }
  } catch (e) {
    log(`the watch is partial: ${said(e)}`);
  }
  const timer = setInterval(() => void tick(), every);
  timer.unref?.();

  return {
    trigger,
    hit: () => folder,
    async stop() {
      clearInterval(timer);
      const kept = capture ? await capture : null;
      stopped = true;
      loop.disable();
      noteSlow();
      if (!kept && slow.length > 0) {
        try {
          const near = join(dir, `${label}-${stamp()}-slow`);
          mkdirSync(near, { recursive: true });
          writeFileSync(join(near, "slow.json"), JSON.stringify({ slow, calls: driver?.recent ?? [] }, null, 1));
          log(`${String(slow.length)} slow call(s), kept in ${near}`);
        } catch (e) {
          log(`the slow calls not kept: ${said(e)}`);
        }
      }
      off();
      try {
        cdp.close();
      } catch {
        // a connection already gone
      }
      return kept;
    },
  };
}
