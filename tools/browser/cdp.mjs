// SPDX-License-Identifier: MPL-2.0
// A minimal Chrome DevTools Protocol client for the web build's tests and measurements, on Node 22's built-in WebSocket
// (`./ws-rpc.mjs`, shared with bidi.mjs). It launches its own browser with a throw-away profile, never the person's
// browser or profile, and removes the profile after. The desktop drivers attach to their program's web view with it
// (`startWebView`, `attachPage`).
//
// Not Puppeteer or Playwright: this needs no npm packages, bidi.mjs answers the same CDP-shaped calls on stock Firefox
// (so one set of scene helpers runs on Chrome, WebView2 and Firefox), and the per-method deadlines feed the hang watcher.
import { spawn, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

import { findChrome } from "./find.mjs";
import { RECENT, WsRpc } from "./ws-rpc.mjs";

export { findChrome };

/// Per-method call deadlines, ms: a call the browser never answers fails its own row
/// (`Page.captureScreenshot: no answer in 30 s`) instead of holding the whole run. An evaluation waits on the page's
/// work, so it gets longer. Other methods: `DEADLINE`. A caller may give its own (`send(…, { deadline })`,
/// `eval(expression, { deadline })`; 0: none).
export const DEADLINES = {
  "Page.captureScreenshot": 30_000,
  "Page.navigate": 60_000,
  "Runtime.evaluate": 300_000,
};
export const DEADLINE = 60_000;

/// A call's deadline: the caller's, else its method's, else `DEADLINE`.
export function deadlineOf(method, given = undefined) {
  return given ?? DEADLINES[method] ?? DEADLINE;
}

export { RECENT };

/// The DevTools client over `WsRpc`: CDP's error shape (`error.message`), flat-mode sessions and per-method deadlines.
export class Cdp extends WsRpc {
  constructor(url) {
    super(url, { words: "DevTools", socket: "CDP" });
  }

  failure(msg) {
    return msg.error ? msg.error.message : null;
  }

  /// A call. It fails on the browser's error, a lost connection or its deadline (`deadlineOf`; `{ deadline: 0 }`: none);
  /// an answer after the deadline is dropped.
  send(method, params = {}, sessionId = undefined, { deadline = undefined } = {}) {
    return this.call(method, { method, params, sessionId }, deadlineOf(method, deadline), { sessionId });
  }
}

/// Chrome features every suite's browser turns off, beside the caller's: Windows' occlusion test, which stops drawing a
/// window it takes for covered (as when the display is off), and the network time service, which asks Google's clock
/// at start. The back-forward cache stays on, as in people's browsers. With it on, a pinch followed by a navigation to
/// another address leaves the tab's touch input stuck (`openPage`'s guard reports it): a row that needs that sequence
/// turns the cache off for its own browser (`--disable-features=BackForwardCache`) or opens a fresh page.
const OFF_FEATURES = ["CalculateNativeWinOcclusion", "NetworkTimeServiceQuerying"];

/// Host rules that keep a suite's browser off the network: every name but this machine's resolves to nothing (put after
/// a caller's own rules; the first match wins). This covers ngfxe's public registry (a page's default) and the browser's
/// own calls its switches do not stop (Google accounts, push check-in, component updates).
const OFFLINE = "MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost, EXCLUDE ::1";

/// Chrome's own log for the hang watcher (`NGFXE_HANG_WATCH`): `chrome_debug.log` in the profile, with more detail from
/// the parts a hang may sit in (display compositor, GPU channel and watchdog, input routing).
export const WATCH_LOG_ARGS = [
  "--enable-logging",
  "--v=0",
  "--vmodule=*/viz/*=1,*/gpu/ipc/*=1,*gpu_watchdog*=1,*render_widget_host_input_event_router*=1,*input_router*=1",
];

/// The switches every suite's browser starts with, beside the caller's: a window or page that is behind another or
/// covered keeps drawing and running its timers. The caller's `--disable-features=` is merged with ours into one switch,
/// as Chrome keeps only the last.
export function windowArgs(args) {
  const features = new Set(OFF_FEATURES);
  const rest = [];
  for (const a of args) {
    if (a.startsWith("--disable-features=")) {
      for (const f of a.slice("--disable-features=".length).split(",")) if (f !== "") features.add(f);
    } else rest.push(a);
  }
  return [
    "--disable-backgrounding-occluded-windows",
    "--disable-renderer-backgrounding",
    `--disable-features=${[...features].join(",")}`,
    ...rest.filter((a) => a !== "--disable-backgrounding-occluded-windows" && a !== "--disable-renderer-backgrounding"),
  ];
}

/// A started browser's DevTools URL, from its stderr line or the `DevToolsActivePort` file in its profile, whichever
/// comes first. The wait fails only after `quiet` ms with no progress (nothing on stderr, nothing new in the profile) or
/// after `cap` ms in all: under load Chrome can stay silent on stderr for 30 s while it still starts. A browser that
/// exits fails at once, with its exit code and stderr.
export function devToolsUrl(proc, dir, { quiet = 30_000, cap = 120_000, poll = 250 } = {}) {
  return new Promise((ok, fail) => {
    const started = Date.now();
    let last = started;
    let text = "";
    let seen = "";
    let done = false;
    let timer = null;
    const finish = (f, v) => {
      if (done) return;
      done = true;
      clearInterval(timer);
      f(v);
    };
    /** The profile's top-level entries with their sizes and times, which change while the browser starts. */
    const profile = () => {
      try {
        return readdirSync(dir)
          .map((f) => {
            try {
              const st = statSync(join(dir, f));
              return `${f}:${String(st.size)}:${String(st.mtimeMs)}`;
            } catch {
              return f;
            }
          })
          .join("|");
      } catch {
        return "";
      }
    };
    /** The URL the browser's `DevToolsActivePort` file names (its port, then its path), or null before it is there. */
    const fromFile = () => {
      try {
        const [port, path] = readFileSync(join(dir, "DevToolsActivePort"), "utf8").split(/\r?\n/);
        return port && path ? `ws://127.0.0.1:${port.trim()}${path.trim()}` : null;
      } catch {
        return null;
      }
    };
    proc.stderr.on("data", (d) => {
      text += d;
      last = Date.now();
      const m = /DevTools listening on (ws:\/\/\S+)/.exec(text);
      if (m) finish(ok, m[1]);
    });
    proc.on("exit", (code, signal) => {
      finish(
        fail,
        Object.assign(new Error(`Chrome exited (${code ?? signal}) at its start:\n${text}`), { exited: true }),
      );
    });
    // a process that never started (access refused, out of memory) fails at once too
    proc.on("error", (err) => {
      finish(fail, Object.assign(new Error(`Chrome did not start: ${err.message}`), { exited: true }));
    });
    timer = setInterval(() => {
      const url = fromFile();
      if (url) {
        finish(ok, url);
        return;
      }
      const now = Date.now();
      const p = profile();
      if (p !== seen) {
        seen = p;
        last = now;
      }
      if (now - last > quiet || now - started > cap) {
        const s = Math.round((now - started) / 1000);
        const since = Math.round((now - last) / 1000);
        const e = new Error(`no DevTools URL in ${String(s)} s (no sign of progress for ${String(since)} s):\n${text}`);
        finish(fail, Object.assign(e, { text, seconds: s }));
      }
    }, poll);
  });
}

/// Kills a browser and its child processes (renderer, GPU) by its PID.
export function killTree(proc) {
  if (proc.exitCode !== null) return;
  if (process.platform === "win32" && proc.pid) {
    spawnSync("taskkill", ["/pid", String(proc.pid), "/t", "/f"], { stdio: "ignore" });
  } else {
    proc.kill("SIGKILL");
  }
}

/// How long a closed browser gets to exit before its process tree is killed, ms. Chrome asked to close can go on writing
/// its profile (a phone's memory in the origin's storage) for 20 s or more.
export const EXIT_MS = 10_000;

/// Whether `proc` exits within `ms` (at once where it has).
export function exitsWithin(proc, ms) {
  if (proc.exitCode !== null || proc.signalCode) return Promise.resolve(true);
  return new Promise((ok) => {
    const on = () => {
      clearTimeout(timer);
      ok(true);
    };
    const timer = setTimeout(() => {
      proc.off("exit", on);
      ok(false);
    }, ms);
    proc.once("exit", on);
  });
}

/// Closes a launched browser: `ask()` (`Browser.close`), then waits up to `exitMs` for `proc` (the harness's own child)
/// to exit, else kills its process tree by PID (`kill`, [`killTree`]; never another browser), then removes its profile
/// (`remove()` returns whether it went; `null` for a profile the caller keeps). Returns each step's time in ms:
/// `{ answered_ms, exit, exit_ms, removed, removed_ms, ms }`. `answered_ms` is null when the browser did not answer
/// (`unanswered` says why); `exit` is "exited" or "ended".
export async function closeBrowser({ ask, proc, remove = null, exitMs = EXIT_MS, kill = killTree }) {
  const t0 = Date.now();
  const r = { answered_ms: null };
  try {
    await ask();
    r.answered_ms = Date.now() - t0;
  } catch (e) {
    r.unanswered = String(e.message ?? e);
  }
  const t1 = Date.now();
  if (await exitsWithin(proc, exitMs)) {
    r.exit = "exited";
  } else {
    kill(proc);
    r.exit = (await exitsWithin(proc, 5_000)) ? "ended" : "ended, not seen to exit";
  }
  r.exit_ms = Date.now() - t1;
  if (remove) {
    const t2 = Date.now();
    r.removed = remove();
    r.removed_ms = Date.now() - t2;
  }
  r.ms = Date.now() - t0;
  return r;
}

/// The [`closeBrowser`] records of `launch`'s browsers since the last call, for a suite's log.
const closes = [];
export function takeCloses() {
  return closes.splice(0);
}

/// Starts a browser and gets its DevTools URL; `start(dir)` starts the process in a profile folder. A browser that shows
/// no progress is killed (`kill`) and started once more in a fresh profile (`fresh()`, else the same folder); a second
/// failure is final (`Chrome start: no DevTools URL in N s (retried once)`). One that exits fails at once, not retried.
export async function startChrome(start, { dir, fresh = null, wait = {}, kill = killTree } = {}) {
  // a reused profile's DevToolsActivePort names an old port; the browser writes a new one
  const begin = (d) => {
    rmSync(join(d, "DevToolsActivePort"), { force: true });
    return start(d);
  };
  const first = begin(dir);
  try {
    return { proc: first, url: await devToolsUrl(first, dir, wait), dir };
  } catch (e) {
    if (e.exited) throw e;
    kill(first);
    let again = dir;
    if (fresh) {
      again = fresh();
      try {
        rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
      } catch {
        // a temporary folder: a file still locked is left for the OS
      }
    }
    const second = begin(again);
    try {
      return { proc: second, url: await devToolsUrl(second, again, wait), dir: again };
    } catch (e2) {
      if (e2.exited) throw e2;
      kill(second);
      const head = e2.message.split("\n")[0];
      throw Object.assign(new Error(`Chrome start: ${head} (retried once):\n${e2.text ?? ""}`), { retried: true });
    }
  }
}

/// Starts a browser with a fresh profile and connects to it. `profile` reuses a profile folder (a reload test's second
/// browser), which is kept. `unthrottled: false` keeps headless Chrome's frame clock limited (a measurement of an idle
/// page). Covered windows keep drawing (`windowArgs`); nothing off this machine is asked (`OFFLINE`). There is no
/// startup window (`--no-startup-window`), so the caller's pages (`openPage`) are the browser's only window: Chrome's
/// startup tab otherwise often opens a second window, and a tab opened later in front can land there. What a page saves
/// lies in the profile's `downloads`, unless its caller sets another folder (`chromeDownloads`).
export async function launch({ headless = true, args = [], profile = null, unthrottled = true } = {}) {
  const watching = process.env.NGFXE_HANG_WATCH || null;
  const chrome = findChrome();
  if (!chrome) {
    throw new Error("no Chrome found: set NGFXE_CHROME");
  }
  const dir = profile ?? mkdtempSync(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), "ngfxe-cdp-"));
  // `OFFLINE` after the caller's own host rules
  const rules = args.findIndex((a) => a.startsWith("--host-resolver-rules="));
  if (rules >= 0) args = args.map((a, i) => (i === rules ? `${a}, ${OFFLINE}` : a));
  else args = [...args, `--host-resolver-rules=${OFFLINE}`];
  const argv = [
    ...(headless ? ["--headless=new"] : []),
    "--remote-debugging-port=0",
    `--user-data-dir=${dir}`,
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-extensions",
    // one window, the caller's pages (see above)
    "--no-startup-window",
    "--disable-sync",
    // no background-service calls or component updates
    "--disable-background-networking",
    "--disable-component-update",
    // macOS alone: Chrome asks the keychain for its key, and its first page waits for the answer to the system's window
    "--use-mock-keychain",
    // nobody at the computer hears a page
    "--mute-audio",
    // headless Chrome runs its frame clock at 10 Hz without this once the display is off; with it, the same on or off
    ...(unthrottled ? ["--disable-frame-rate-limit"] : []),
    ...windowArgs(args),
    // for the hang watcher: Chrome's log in the profile, kept with a hang's capture (`./hangwatch.mjs`)
    ...(watching ? WATCH_LOG_ARGS : []),
    "about:blank",
  ];
  const started = await startChrome(
    (d) =>
      spawn(
        chrome,
        argv.map((a) => (a === `--user-data-dir=${dir}` ? `--user-data-dir=${d}` : a)),
        { stdio: ["ignore", "ignore", "pipe"] },
      ),
    { dir, fresh: profile ? null : () => mkdtempSync(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), "ngfxe-cdp-")) },
  );
  const { proc, url } = started;
  const used = started.dir;
  const cdp = await new Cdp(url).open();
  const { product } = await cdp.send("Browser.getVersion");
  // a new profile has the person's own Downloads folder until it is told another
  await cdp.send("Browser.setDownloadBehavior", { behavior: "allow", downloadPath: join(used, "downloads") });
  // NGFXE_HANG_WATCH=DIR: a watcher on its own connection keeps a hang's evidence in DIR (`./hangwatch.mjs`)
  const watcher = watching
    ? await (await import("./hangwatch.mjs")).startWatch({ url, driver: cdp, proc, profile: used, dir: watching })
    : null;
  let closing = false;
  // a browser that exits before close() is reported with its stderr's tail, which explains a test's failing requests
  let tail = "";
  proc.stderr.on("data", (d) => {
    tail = (tail + d).slice(-2000);
  });
  proc.on("exit", (code, signal) => {
    if (!closing) {
      console.error(`cdp.mjs: the browser exited (${code ?? signal}) while in use: ${tail}`);
    }
  });
  return {
    cdp,
    product,
    chrome,
    profile: used,
    /// Closes it ([`closeBrowser`]); the timing record goes to [`takeCloses`] and stderr.
    async close() {
      closing = true;
      // finish a hang capture under way before the browser goes
      await watcher?.stop();
      const r = await closeBrowser({
        ask: () => cdp.send("Browser.close").finally(() => cdp.close()),
        proc,
        remove: profile
          ? null
          : () => {
              try {
                // the browser's helpers let go of their files a little after it exits (Windows: EBUSY until then)
                rmSync(used, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
                return true;
              } catch {
                // a temporary folder: a file still locked is left for the OS
                return false;
              }
            },
      });
      closes.push(r);
      console.error(
        `cdp.mjs: closed in ${String(r.ms)} ms: Browser.close ${r.answered_ms === null ? "unanswered" : `answered in ${String(r.answered_ms)} ms`}, ` +
          `${r.exit} after ${String(r.exit_ms)} ms` +
          (r.removed === undefined ? "" : `, profile ${r.removed ? "removed" : "left"} in ${String(r.removed_ms)} ms`),
      );
      return r;
    },
  };
}

/// Reports a window `error` event that carries no Error, which the DevTools never report (a ResizeObserver loop:
/// "ResizeObserver loop completed with undelivered notifications", dispatched on the window alone), as a console error
/// (`console.error: window error: …`), where a suite already reads its page's errors. An event with an Error, and an
/// unhandled rejection, already arrive as `Runtime.exceptionThrown`. Installed before the page's own scripts.
export const WINDOW_ERRORS = `window.addEventListener("error", (e) => {
  if (!e.error) console.error("window error: " + e.message);
});`;

/// Counts the page's touches (`window.__ngfxeTouches`) with a passive window listener installed before the page's
/// scripts; `openPage`'s touch guard reads it.
export const TOUCHES_SEEN = `window.__ngfxeTouches = 0;
window.addEventListener("touchstart", () => { window.__ngfxeTouches++; }, { capture: true, passive: true });`;

/// How long the first touch after a navigation may take to reach the page before the touch guard fails, ms.
export const TOUCH_SEEN_MS = 5000;

/// The deadline of each call `openPage`'s worker hold makes, ms. These calls answer in a few ms, so one this slow is not
/// coming, and the worker is let run.
export const WORKER_START_MS = 5000;

/// Opens a tab, attaches to it and its workers (for their console, and for `workers()`/`evalIn`), and navigates it to
/// `url`. `windowErrors`: also report the window's own errors (`WINDOW_ERRORS`).
///
/// **Worker hold.** A page's workers run as soon as they are attached, so a worker's first requests can pass before a
/// driver has turned anything on in its session. With `workerStart(session, targetInfo)`, each worker of the page's tree
/// (its workers, and theirs) is held before its first line runs while the hook is awaited (e.g. the xlat-web check's
/// network list), then let run whatever the hook does; a hook that throws is reported through `log`, and the worker
/// runs unwatched. Each call the hold makes is bounded by `WORKER_START_MS`; the hook bounds its own. Without the hook
/// nothing is held.
///
/// **Touch guard.** The first touch start sent through `send` after each main-frame navigation is checked to reach the
/// page (`TOUCHES_SEEN`, within `TOUCH_SEEN_MS`); if it does not, the call fails with "the page takes no touch", the
/// address and the one before. Measured on Chrome 153: after a two-finger pinch and a navigation to another address in
/// the same tab (not a reload), no touch reaches that page or any later one in the tab, while wheel and mouse still do.
/// The cause is the back-forward cache: turning it off (`--disable-features=BackForwardCache`) fixes it; turning off
/// RenderDocument, toggling touch emulation, setting the metrics again, bringing the page to the front or reloading do
/// not. The suites keep the cache on (`OFF_FEATURES`).
export async function openPage(cdp, url, log = () => {}, { windowErrors = false, workerStart = null } = {}) {
  const { targetId } = await cdp.send("Target.createTarget", { url: "about:blank" });
  const { sessionId } = await cdp.send("Target.attachToTarget", { targetId, flatten: true });
  // the page's workers, their own workers too: session → type, URL and title
  const workers = new Map();
  const held = workerStart !== null;
  // the sessions of the page's tree (the page's and its workers'): over the one connection, the workers of every page
  // open are told, and with `workerStart` only this tree's are held
  const own = new Set([sessionId]);
  /// Holds a worker of the page's tree: its own workers are held the same way, the hook is awaited, then the worker
  /// runs whatever the outcome.
  const start = async (s, t) => {
    try {
      await cdp.send("Target.setAutoAttach", { autoAttach: true, waitForDebuggerOnStart: true, flatten: true }, s, {
        deadline: WORKER_START_MS,
      });
      await workerStart(s, t);
    } catch (e) {
      log(
        `a worker held at its start (${t.type ?? "worker"} ${t.url ?? ""}) let run unwatched: ` +
          `${e instanceof Error ? e.message : String(e)}`,
      );
    } finally {
      cdp.send("Runtime.runIfWaitingForDebugger", {}, s).catch(() => {});
    }
  };
  cdp.on((msg) => {
    if (msg.method === "Runtime.consoleAPICalled") {
      log(`console.${msg.params.type}: ${msg.params.args.map((a) => a.value ?? a.description).join(" ")}`);
    } else if (msg.method === "Runtime.exceptionThrown") {
      log(`exception: ${msg.params.exceptionDetails.exception?.description ?? msg.params.exceptionDetails.text}`);
    } else if (msg.method === "Page.javascriptDialogOpening" && msg.sessionId === sessionId) {
      // a page that asks before it is left (the web app while a phone runs): leave, as a person would
      if (msg.params.type === "beforeunload") {
        cdp.send("Page.handleJavaScriptDialog", { accept: true }, sessionId).catch(() => {});
      }
    } else if (msg.method === "Target.attachedToTarget" && msg.params.sessionId) {
      const s = msg.params.sessionId;
      const t = msg.params.targetInfo ?? {};
      const ours = own.has(msg.sessionId);
      if (ours) {
        own.add(s);
        workers.set(s, { type: t.type ?? "", url: t.url ?? "", title: t.title ?? "" });
      }
      cdp.send("Runtime.enable", {}, s).catch(() => {});
      if (held && ours) {
        // held (`workerStart`): runs once its hook has watched it
        void start(s, t);
        return;
      }
      // a worker's own workers (LLE mode's second worker, the core's), attached as the page's are
      cdp
        .send("Target.setAutoAttach", { autoAttach: true, waitForDebuggerOnStart: false, flatten: true }, s)
        .catch(() => {});
      cdp.send("Runtime.runIfWaitingForDebugger", {}, s).catch(() => {});
    } else if (msg.method === "Target.detachedFromTarget" && msg.params.sessionId) {
      workers.delete(msg.params.sessionId);
      own.delete(msg.params.sessionId);
    }
  });
  await cdp.send("Runtime.enable", {}, sessionId);
  await cdp.send("Page.enable", {}, sessionId);
  if (windowErrors) await cdp.send("Page.addScriptToEvaluateOnNewDocument", { source: WINDOW_ERRORS }, sessionId);
  await cdp.send("Page.addScriptToEvaluateOnNewDocument", { source: TOUCHES_SEEN }, sessionId);
  await cdp.send("DOM.enable", {}, sessionId);
  await cdp.send("Target.setAutoAttach", { autoAttach: true, waitForDebuggerOnStart: held, flatten: true }, sessionId);
  // the main frame's navigations: the address now and the one before, and whether a touch has reached it since
  const nav = { url: "about:blank", from: null, checked: true };
  cdp.on((msg) => {
    if (msg.method !== "Page.frameNavigated" || msg.sessionId !== sessionId || msg.params.frame.parentId) return;
    nav.from = nav.url;
    nav.url = msg.params.frame.url;
    nav.checked = false;
  });
  await cdp.send("Page.navigate", { url }, sessionId);
  const seen = () =>
    cdp.send("Runtime.evaluate", { expression: "window.__ngfxeTouches ?? null", returnByValue: true }, sessionId).then(
      (r) => r.result?.value ?? null,
      () => null,
    );
  /// Sends a touch start; the first after a navigation is checked to reach the page (the touch guard).
  const touch = async (params, opts) => {
    const before = await seen();
    const answer = await cdp.send("Input.dispatchTouchEvent", params, sessionId, opts);
    if (before === null) return answer;
    const end = Date.now() + TOUCH_SEEN_MS;
    for (;;) {
      const now = await seen();
      if (now === null || now > before) {
        nav.checked = true;
        return answer;
      }
      if (Date.now() > end) {
        throw new Error(
          `the page takes no touch: ${nav.url} (after the navigation from ${nav.from ?? "nothing"}; a touch sent ` +
            `into it went nowhere in ${String(TOUCH_SEEN_MS)} ms. A pinch, then a navigation to another address in ` +
            `the tab, leaves Chrome's touches stuck so: cdp.mjs, openPage)`,
        );
      }
      await sleep(50);
    }
  };
  const send = (method, params = {}, opts = {}) =>
    method === "Input.dispatchTouchEvent" && params.type === "touchStart" && !nav.checked
      ? touch(params, opts)
      : cdp.send(method, params, sessionId, opts);
  const page = Object.assign(pageOf(cdp, sessionId, send), {
    targetId,
    /// The page's workers attached now, no other page's: `{ session, type, url, title }` each.
    workers() {
      return [...workers].map(([session, w]) => ({ session, ...w }));
    },
    /// An expression's value in a worker's scope (`session`: one of `workers()`'s), a promise awaited.
    evalIn: (session, expression, opts = {}) => evaluate(cdp, session, expression, opts),
    /// Sets the files of the page's `<input id=ID type=file>` (a picker the person answered).
    async setFiles(id, files) {
      const { root } = await page.send("DOM.getDocument", { depth: 1 });
      const { nodeId } = await page.send("DOM.querySelector", { nodeId: root.nodeId, selector: `#${id}` });
      if (!nodeId) {
        throw new Error(`no #${id} on the page`);
      }
      await page.send("DOM.setFileInputFiles", { nodeId, files });
    },
    async reload() {
      await page.send("Page.reload", { ignoreCache: true });
    },
  });
  return page;
}

/// Evaluates an expression in a session (a page's or a worker's), awaiting a promise; an exception is thrown with the
/// expression named.
async function evaluate(cdp, sessionId, expression, opts = {}) {
  const r = await cdp.send(
    "Runtime.evaluate",
    { expression, returnByValue: true, awaitPromise: true },
    sessionId,
    opts,
  );
  if (r.exceptionDetails) {
    throw new Error(`eval ${expression}: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
  }
  return r.result.value;
}

/// The page object `openPage` and `attachPage` both return: `send` (a method in that session), `eval`, the web app's
/// `state`, a mouse `click` and a `key`; each adds its own members.
function pageOf(cdp, sessionId, send) {
  const page = {
    sessionId,
    send,
    eval: (expression, opts = {}) => evaluate(cdp, sessionId, expression, opts),
    /// The web app's state as its test hooks give it (`window.__ngfxe.state()`), or null before they are there.
    state: () => page.eval("window.__ngfxe ? window.__ngfxe.state() : null"),
    async click(x, y) {
      for (const type of ["mousePressed", "mouseReleased"]) {
        await page.send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
      }
    },
    async key(k, down, extra = {}) {
      await page.send("Input.dispatchKeyEvent", { type: down ? "keyDown" : "keyUp", ...k, ...extra });
    },
  };
  return page;
}

/// The switches a suite's web view starts with (WebView2's `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`, one command line),
/// merged with any it already had (`had`, from the caller's environment): DevTools on `port`; a mouse with hover (a host
/// with no mouse, such as a console session, reports a finger and no hover, and the page would lay itself out for a
/// touch tablet); an unlimited frame clock, no sound heard, and nothing asked off this machine, all as for `launch`'s
/// browser (`OFFLINE` after the caller's rules). A limited clock follows the display and whether it is on, so a scene's
/// frame times would say how the host stood: 56 frames a second with the display off, the worst 22 ms apart, on a page at
/// rest. One `--disable-features=` carries the caller's features with ours; WebView2 merges the program's own (Tauri's)
/// into it.
export function webViewArgs(port, had = "") {
  const features = new Set(["NetworkTimeServiceQuerying"]);
  let rules = null;
  const rest = [];
  for (const t of had.match(/"[^"]*"|\S+/g) ?? []) {
    const a = t.replace(/^"(.*)"$/, "$1");
    if (a.startsWith("--disable-features=")) {
      for (const f of a.slice("--disable-features=".length).split(",")) if (f !== "") features.add(f);
    } else if (a.startsWith("--host-resolver-rules=")) {
      rules = a.slice("--host-resolver-rules=".length);
    } else if (!a.startsWith("--remote-debugging-port=")) {
      rest.push(a);
    }
  }
  const ours = [
    `--remote-debugging-port=${String(port)}`,
    "--blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2",
    "--disable-background-networking",
    "--disable-component-update",
    "--disable-frame-rate-limit",
    "--mute-audio",
    `--disable-features=${[...features].join(",")}`,
    `--host-resolver-rules=${rules ? `${rules}, ${OFFLINE}` : OFFLINE}`,
  ];
  return [...ours, ...rest.filter((a) => !ours.includes(a))].map((a) => (/\s/.test(a) ? `"${a}"` : a)).join(" ");
}

/// Starts `exe` with `argv`, a program that shows its page in a WebView2 (the desktop app, the firmware studio),
/// with the web view's DevTools on `port` and a suite's switches (`webViewArgs`). `env` adds to its environment;
/// `echo(text)` gets its stderr as it comes. Returns its process, its exit (the code) and the tail of its stderr.
export function startWebView(exe, argv, { port, env = {}, echo = null } = {}) {
  const had = env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS ?? process.env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS ?? "";
  const proc = spawn(exe, argv, {
    env: { ...process.env, ...env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: webViewArgs(port, had) },
    stdio: ["ignore", "ignore", "pipe"],
  });
  let tail = "";
  proc.stderr.on("data", (d) => {
    tail = (tail + d).slice(-4000);
    echo?.(d);
  });
  const exited = new Promise((ok) => proc.on("exit", (code) => ok(code)));
  return { proc, exited, tail: () => tail };
}

/// Attaches to the page `startWebView`'s program shows: waits up to `ms` for the web view's DevTools on `port`, then up
/// to `ms` for a page whose address starts with `origin` (`what` names it in the failure). Returns `openPage`'s page
/// object plus `host(request)`, the test host behind the program (`test_host`: queue dialog answers, play a drag or a
/// drop, close the window; returns what was asked since the last call). `errors` collects the page's exceptions and
/// console errors as text; `onError(kind, text)` gets each (`exception`, `console.error`). `pageDomain: false` leaves
/// the Page domain off (no screenshots, no dialogs). Under `NGFXE_HANG_WATCH=DIR` the web view is watched as `launch`'s
/// browser is, on its own connection: a call of this page's client reaching its deadline is a hit, kept in DIR as
/// `webview-<port>-<time>`. `watch` gives the watch's own options instead (`dir` and `startWatch`'s), `null` none.
/// `close()` ends the watch (finishing a capture under way) and the connection, and returns a capture's folder or null.
export async function attachPage(
  port,
  origin,
  {
    ms = 120000,
    what = "the app's page",
    pageDomain = true,
    onError = null,
    watch = process.env.NGFXE_HANG_WATCH ? { dir: process.env.NGFXE_HANG_WATCH } : null,
  } = {},
) {
  const version = await until(
    async () => {
      try {
        const r = await fetch(`http://127.0.0.1:${port}/json/version`);
        return r.ok ? await r.json() : null;
      } catch {
        return null;
      }
    },
    ms,
    "the web view's DevTools",
  );
  const cdp = await new Cdp(version.webSocketDebuggerUrl).open();
  // watched from here on, while its page is waited for too
  const watcher = watch
    ? await (
        await import("./hangwatch.mjs")
      ).startWatch({ url: version.webSocketDebuggerUrl, driver: cdp, label: `webview-${String(port)}`, ...watch })
    : null;
  const errors = [];
  let target;
  let sessionId;
  try {
    target = await until(
      async () => {
        const { targetInfos } = await cdp.send("Target.getTargets");
        return targetInfos.find((t) => t.type === "page" && t.url.startsWith(origin)) ?? null;
      },
      ms,
      what,
    );
    ({ sessionId } = await cdp.send("Target.attachToTarget", { targetId: target.targetId, flatten: true }));
    cdp.on((msg) => {
      if (msg.sessionId !== sessionId) return;
      let kind;
      let text;
      if (msg.method === "Runtime.exceptionThrown") {
        kind = "exception";
        text = msg.params.exceptionDetails.exception?.description ?? msg.params.exceptionDetails.text;
      } else if (msg.method === "Runtime.consoleAPICalled" && msg.params.type === "error") {
        kind = "console.error";
        text = msg.params.args.map((a) => a.value ?? a.description).join(" ");
      } else {
        return;
      }
      errors.push(text);
      onError?.(kind, text);
    });
    await cdp.send("Runtime.enable", {}, sessionId);
    if (pageDomain) await cdp.send("Page.enable", {}, sessionId);
  } catch (e) {
    // no page attached: end the watch, keeping a capture under way
    await watcher?.stop();
    throw e;
  }
  const send = (method, params = {}, opts = {}) => cdp.send(method, params, sessionId, opts);
  let closing = null;
  const p = Object.assign(pageOf(cdp, sessionId, send), {
    cdp,
    errors,
    product: version.Browser,
    url: target.url,
    host: (request) =>
      p.eval(`window.__TAURI_INTERNALS__.invoke("test_host", { request: ${JSON.stringify(request)} })`),
    close() {
      closing ??= (async () => {
        const kept = watcher ? await watcher.stop() : null;
        cdp.close();
        return kept;
      })();
      return closing;
    },
  });
  return p;
}

export const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));

/// Waits until `f()` returns a truthy value (polled), or throws after `ms`.
export async function until(f, ms, what) {
  const end = Date.now() + ms;
  for (;;) {
    const v = await f();
    if (v) {
      return v;
    }
    if (Date.now() > end) {
      throw new Error(`timed out waiting for ${what}`);
    }
    await sleep(200);
  }
}

/// The page's downloads into `dir`, as Chrome reports them (`Browser.setDownloadBehavior` with events; each file is
/// written under its download's guid, so no two share a path). `wait(suffix, ms)` returns the next download whose
/// suggested name ends in `suffix` once Chrome reports it completed and its file holds every byte Chrome counted
/// (`totalBytes`), never a file still being written. The file is then moved under its suggested name (the page's name
/// for it) into its own folder, `<guid>.d`, and that path is returned: a caller that reads the name, or hands the file
/// to a page, sees the name a person's file would have. A cancelled download fails at once; a wait that runs out says
/// what it last saw. Each download is returned once, in the order they began; `stop()` drops the events.
export async function chromeDownloads(cdp, dir) {
  const begun = [];
  const byGuid = new Map();
  const stop = cdp.on((msg) => {
    if (msg.method === "Browser.downloadWillBegin") {
      const { guid, suggestedFilename: name } = msg.params;
      const d = { guid, name, state: "begun", received: 0, total: 0, taken: false };
      byGuid.set(guid, d);
      begun.push(d);
    } else if (msg.method === "Browser.downloadProgress") {
      const d = byGuid.get(msg.params.guid);
      if (d) {
        d.state = msg.params.state;
        d.received = msg.params.receivedBytes;
        d.total = msg.params.totalBytes;
      }
    }
  });
  try {
    await cdp.send("Browser.setDownloadBehavior", { behavior: "allowAndName", downloadPath: dir, eventsEnabled: true });
  } catch (e) {
    stop();
    throw e;
  }
  const onDisk = (d) => {
    try {
      return statSync(join(dir, d.guid)).size;
    } catch {
      return null;
    }
  };
  const said = (d) =>
    `${d.name} ${d.state}, ${String(d.received)} of ${String(d.total)} B counted, ` +
    `${onDisk(d) === null ? "no file" : `${String(onDisk(d))} B on disk`}`;
  return {
    async wait(suffix, ms = 120000) {
      let last = null;
      try {
        return await until(
          () => {
            const d = begun.find((x) => !x.taken && x.name.endsWith(suffix));
            if (!d) return null;
            last = d;
            if (d.state === "canceled") {
              d.taken = true;
              throw new Error(`a ${suffix} download: Chrome cancelled it (${said(d)})`);
            }
            // every byte Chrome counted is in the file (with no known length: what it received)
            if (d.state !== "completed" || onDisk(d) !== (d.total || d.received)) return null;
            // moved under the page's name, in its own folder
            const named = join(dir, `${d.guid}.d`, d.name || d.guid);
            try {
              mkdirSync(dirname(named), { recursive: true });
              renameSync(join(dir, d.guid), named);
            } catch {
              return null; // still held (a scanner's handle): tried again at the next poll
            }
            d.taken = true;
            return named;
          },
          ms,
          `a ${suffix} download`,
        );
      } catch (e) {
        if (!String(e.message).startsWith("timed out")) throw e;
        const all = begun.length === 0 ? "none" : begun.map((x) => x.name).join(", ");
        const why = last ? `the last seen ${said(last)}` : `none of that name waiting (begun: ${all})`;
        throw new Error(`${e.message}: ${why}`, { cause: e });
      }
    },
    stop,
  };
}
