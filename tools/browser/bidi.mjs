// SPDX-License-Identifier: MPL-2.0
// A minimal WebDriver BiDi client for Firefox, the web build's tests' second engine, over a WebSocket of the drivers'
// own (`./ws-socket.mjs`, under `./ws-rpc.mjs`, which cdp.mjs shares). Firefox speaks BiDi itself
// (`--remote-debugging-port`), so a stock Firefox runs with no driver program or patched build. It launches its own
// browser with a throw-away profile, never the person's browser or profile, and removes the profile after. Its page
// answers as cdp.mjs's `openPage` does (`eval`, `state`, `click`, `key`, `setFiles`, `reload`, and the DevTools methods
// the drive helpers send: a screenshot, inserted text, mouse events, a navigation, a desktop window size), and it says
// where downloads land (`downloadsTo`), so the web app's drive helpers (src/emulator/apps/ngfxe-app-ui/test/drive.mjs)
// run over it unchanged. Tested with Firefox 128.14 ESR, 155 (Playwright's build) and 158.
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";

import { findFirefox } from "./find.mjs";
import { WsRpc } from "./ws-rpc.mjs";
import { WsSocket } from "./ws-socket.mjs";

export { findFirefox };

/// The throw-away profile's preferences: no first-run pages, updates, telemetry, remote settings or safe-browsing lists
/// (a test talks to its own server only); sound muted, but a page may start sound.
const PREFS = {
  "browser.shell.checkDefaultBrowser": false,
  "browser.startup.homepage_override.mstone": "ignore",
  "browser.startup.page": 0,
  "browser.aboutwelcome.enabled": false,
  "browser.newtabpage.enabled": false,
  "browser.tabs.warnOnClose": false,
  "browser.warnOnQuit": false,
  "datareporting.policy.dataSubmissionEnabled": false,
  "datareporting.healthreport.uploadEnabled": false,
  "toolkit.telemetry.reportingpolicy.firstRun": false,
  "toolkit.telemetry.enabled": false,
  "app.update.disabledForTesting": true,
  "app.update.auto": false,
  "app.normandy.enabled": false,
  "extensions.update.enabled": false,
  "extensions.getAddons.cache.enabled": false,
  "services.settings.server": "data:,#remote-settings-dummy/v1",
  "browser.safebrowsing.malware.enabled": false,
  "browser.safebrowsing.phishing.enabled": false,
  "browser.safebrowsing.downloads.enabled": false,
  "browser.safebrowsing.blockedURIs.enabled": false,
  "network.captive-portal-service.enabled": false,
  "network.connectivity-service.enabled": false,
  "network.dns.disablePrefetch": true,
  "network.http.speculative-parallel-limit": 0,
  "browser.ping-centre.telemetry": false,
  "media.autoplay.default": 0,
  "media.volume_scale": "0.0",
};

/// The WebDriver key value of a key as the drivers give it (cdp.mjs's `Input.dispatchKeyEvent` fields: `code`, `key`).
const SPECIAL = {
  Enter: "\uE007",
  NumpadEnter: "\uE007",
  Escape: "\uE00C",
  Backspace: "\uE003",
  Tab: "\uE004",
  Space: "\uE00D",
  Delete: "\uE017",
  Home: "\uE011",
  End: "\uE010",
  PageUp: "\uE00E",
  PageDown: "\uE00F",
  ArrowLeft: "\uE012",
  ArrowUp: "\uE013",
  ArrowRight: "\uE014",
  ArrowDown: "\uE015",
  ShiftLeft: "\uE008",
  ShiftRight: "\uE050",
  ControlLeft: "\uE009",
  ControlRight: "\uE051",
  AltLeft: "\uE00A",
  AltRight: "\uE052",
  MetaLeft: "\uE03D",
  NumpadMultiply: "\uE024",
  NumpadAdd: "\uE025",
  NumpadSubtract: "\uE027",
  NumpadDecimal: "\uE028",
  NumpadDivide: "\uE029",
};
for (let i = 0; i <= 9; i++) SPECIAL[`Numpad${i}`] = String.fromCharCode(0xe01a + i);
for (let i = 1; i <= 12; i++) SPECIAL[`F${i}`] = String.fromCharCode(0xe030 + i);

function keyValue(k) {
  if (SPECIAL[k.code]) return SPECIAL[k.code];
  if (typeof k.key === "string" && [...k.key].length === 1) return k.key;
  if (typeof k.text === "string" && [...k.text].length === 1) return k.text;
  throw new Error(`bidi.mjs: no WebDriver key for ${JSON.stringify(k)}`);
}

/// The BiDi client over `WsRpc`: BiDi's error shape (`type: "error"`, code and message); a call waits for its answer,
/// with no deadline.
export class Bidi extends WsRpc {
  constructor(url) {
    super(url, { words: "BiDi", socket: "BiDi", Socket: WsSocket });
  }

  failure(msg) {
    return msg.type === "error" ? `${msg.error}: ${msg.message}` : null;
  }

  send(method, params = {}) {
    return this.call(method, { method, params }, 0);
  }
}

/// Starts Firefox with a fresh profile and opens a BiDi session on it. `prefs`: more of the profile's preferences.
export async function launchFirefox({ headless = true, prefs = {}, width = 1280, height = 900 } = {}) {
  const firefox = findFirefox();
  if (!firefox) {
    throw new Error("no Firefox found: set NGFXE_FIREFOX");
  }
  const dir = mkdtempSync(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), "ngfxe-bidi-"));
  // downloads land in the profile's folder without asking (Firefox 128 lacks BiDi's download command)
  const downloads = join(dir, "downloads");
  mkdirSync(downloads);
  const saved = {
    "browser.download.folderList": 2,
    "browser.download.dir": downloads,
    "browser.download.useDownloadDir": true,
    "browser.download.always_ask_before_handling_new_types": false,
    "browser.download.alwaysOpenPanel": false,
    "browser.download.start_downloads_in_tmp_dir": false,
  };
  writeFileSync(
    join(dir, "user.js"),
    Object.entries({ ...PREFS, ...saved, ...prefs })
      .map(([k, v]) => `user_pref(${JSON.stringify(k)}, ${JSON.stringify(v)});\n`)
      .join(""),
  );
  const argv = [
    ...(headless ? ["--headless"] : []),
    "--remote-debugging-port=0",
    "--no-remote",
    "--new-instance",
    "--profile",
    dir,
    "--width",
    String(width),
    "--height",
    String(height),
    "about:blank",
  ];
  const proc = spawn(firefox, argv, { stdio: ["ignore", "pipe", "pipe"] });
  let tail = "";
  const url = await new Promise((ok, fail) => {
    const timer = setTimeout(() => fail(new Error(`no WebDriver BiDi URL from ${firefox}:\n${tail}`)), 60000);
    const hear = (d) => {
      tail = (tail + d).slice(-4000);
      const m = /WebDriver BiDi listening on (ws:\/\/\S+)/.exec(tail);
      if (m) {
        clearTimeout(timer);
        ok(m[1]);
      }
    };
    proc.stdout.on("data", hear);
    proc.stderr.on("data", hear);
    proc.on("exit", (code) => fail(new Error(`browser exited (${code}):\n${tail}`)));
  });
  const bidi = await new Bidi(`${url.replace(/\/$/, "")}/session`).open();
  const { capabilities } = await bidi.send("session.new", { capabilities: { alwaysMatch: {} } });
  const product = `Firefox/${capabilities.browserVersion}`;
  let closing = false;
  proc.on("exit", (code, signal) => {
    if (!closing) {
      console.error(`bidi.mjs: the browser exited (${code ?? signal}) while in use: ${tail}`);
    }
  });
  return {
    bidi,
    product,
    firefox,
    profile: dir,
    /// Where the page's downloads land from now on: `folder` if this Firefox has BiDi's download command, else the
    /// profile's folder (removed with it). A download in progress is a `.part` file beside its target.
    async downloadsTo(folder) {
      try {
        await bidi.send("browser.setDownloadBehavior", {
          downloadBehavior: { type: "allowed", destinationFolder: folder },
        });
        return folder;
      } catch {
        return downloads;
      }
    },
    async close() {
      closing = true;
      const gone = new Promise((ok) => {
        if (proc.exitCode !== null) ok();
        proc.on("exit", ok);
      });
      try {
        await Promise.race([bidi.send("browser.close"), new Promise((ok) => setTimeout(ok, 5000))]);
      } catch {
        // the session ends as the browser goes: the answer may never come
      }
      await Promise.race([gone, new Promise((ok) => setTimeout(ok, 5000))]);
      if (proc.exitCode === null) proc.kill();
      bidi.close();
      await new Promise((ok) => setTimeout(ok, 800));
      try {
        // the browser's helpers let go of their files a little after it exits (Windows: EBUSY until then)
        rmSync(dir, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
      } catch {
        // a temporary folder: a file still locked is left for the OS
      }
    },
  };
}

/// The page's downloads as Firefox reports them (BiDi's `browsingContext.downloadWillBegin` and `downloadEnd`), like
/// cdp.mjs's `chromeDownloads`. `wait(suffix, ms)` returns the file of the next download whose suggested name ends in
/// `suffix` once Firefox reports it complete and no `.part` file is left beside it (BiDi counts no bytes, so its end is
/// the only sign the file is whole). The file is moved under its suggested name into its own folder beside it,
/// `download-N`, and that path is returned. A cancelled download fails at once; a wait that runs out says what it last
/// saw. Each download is returned once, in the order they began; `stop()` drops the events. `null` when this Firefox
/// refuses the subscription (128 ESR).
export async function firefoxDownloads(bidi) {
  const begun = [];
  const byNav = new Map();
  let answered = 0;
  // a download's navigation, else its address (BiDi's navigation may be null)
  const key = (p) => p.navigation ?? p.url;
  const stop = bidi.on((msg) => {
    if (msg.method === "browsingContext.downloadWillBegin") {
      const d = { name: msg.params.suggestedFilename, state: "begun", path: null, taken: false };
      byNav.set(key(msg.params), d);
      begun.push(d);
    } else if (msg.method === "browsingContext.downloadEnd") {
      const d = byNav.get(key(msg.params));
      if (d) Object.assign(d, { state: msg.params.status, path: msg.params.filepath ?? null });
    }
  });
  try {
    await bidi.send("session.subscribe", {
      events: ["browsingContext.downloadWillBegin", "browsingContext.downloadEnd"],
    });
  } catch {
    stop();
    return null;
  }
  const whole = (d) => d.path !== null && existsSync(d.path) && !existsSync(`${d.path}.part`);
  const where = (d) => (d.path === null ? "no file named" : `${d.path}${whole(d) ? "" : " not in place"}`);
  const said = (d) => `${d.name} ${d.state}, ${where(d)}`;
  return {
    async wait(suffix, ms = 120000) {
      const end = Date.now() + ms;
      let last = null;
      for (;;) {
        const d = begun.find((x) => !x.taken && x.name.endsWith(suffix));
        if (d) {
          last = d;
          if (d.state === "canceled") {
            d.taken = true;
            throw new Error(`a ${suffix} download: Firefox cancelled it (${said(d)})`);
          }
          if (d.state === "complete" && whole(d)) {
            // moved under the page's name (Firefox's may be `name(1).ext`), in its own folder
            const named = join(dirname(d.path), `download-${String(++answered)}`, d.name || basename(d.path));
            try {
              mkdirSync(dirname(named), { recursive: true });
              renameSync(d.path, named);
              d.taken = true;
              return named;
            } catch {
              answered -= 1; // still held: tried again at the next poll
            }
          }
        }
        if (Date.now() > end) {
          const all = begun.length === 0 ? "none" : begun.map((x) => x.name).join(", ");
          const why = last ? `the last seen ${said(last)}` : `none of that name waiting (begun: ${all})`;
          throw new Error(`timed out waiting for a ${suffix} download: ${why}`);
        }
        await new Promise((ok) => setTimeout(ok, 200));
      }
    },
    stop,
  };
}

/// The browser's first tab, navigated to `url`, answering as cdp.mjs's `openPage` does. `log` gets the page's console
/// messages and exceptions in cdp.mjs's words (`console.error: …`, `exception: …`).
export async function openFirefoxPage(bidi, url, log = () => {}) {
  const { contexts } = await bidi.send("browsingContext.getTree", { maxDepth: 0 });
  const context = contexts[0].context;
  bidi.on((msg) => {
    if (msg.method === "log.entryAdded") {
      const e = msg.params;
      if (e.type === "javascript") log(`exception: ${e.text}`);
      else log(`console.${e.method ?? e.level}: ${e.text ?? ""}`);
    } else if (msg.method === "browsingContext.userPromptOpened" && msg.params.context === context) {
      // a page that asks before it is left (the web app while a phone runs): leave, as a person would
      if (msg.params.type === "beforeunload") {
        bidi.send("browsingContext.handleUserPrompt", { context, accept: true }).catch(() => {});
      }
    }
  });
  await bidi.send("session.subscribe", { events: ["log.entryAdded", "browsingContext.userPromptOpened"] });
  await bidi.send("browsingContext.navigate", { context, url, wait: "none" });
  const target = { context };
  const actions = (list) => bidi.send("input.performActions", { context, actions: list });
  const page = {
    context,
    async eval(expression) {
      // the value as JSON, as the DevTools' `returnByValue` gives it
      const r = await bidi.send("script.evaluate", {
        expression: `(async () => JSON.stringify(await (${expression})))()`,
        target,
        awaitPromise: true,
        resultOwnership: "none",
      });
      if (r.type === "exception") {
        throw new Error(`eval ${expression}: ${r.exceptionDetails.text}`);
      }
      return r.result.type === "string" ? JSON.parse(r.result.value) : undefined;
    },
    /// The web app's state as its test hooks give it (`window.__ngfxe.state()`), or null before they are there.
    async state() {
      return page.eval("window.__ngfxe ? window.__ngfxe.state() : null");
    },
    async click(x, y) {
      await actions([
        {
          type: "pointer",
          id: "mouse",
          parameters: { pointerType: "mouse" },
          actions: [
            { type: "pointerMove", x: Math.round(x), y: Math.round(y), origin: "viewport" },
            { type: "pointerDown", button: 0 },
            { type: "pointerUp", button: 0 },
          ],
        },
      ]);
    },
    async key(k, down) {
      await actions([
        { type: "key", id: "keyboard", actions: [{ type: down ? "keyDown" : "keyUp", value: keyValue(k) }] },
      ]);
    },
    /// Sets the files of the page's `<input id=ID type=file>` (a picker the person answered).
    async setFiles(id, files) {
      const r = await bidi.send("script.evaluate", {
        expression: `document.getElementById(${JSON.stringify(id)})`,
        target,
        awaitPromise: false,
      });
      if (r.type !== "success" || r.result.type !== "node") {
        throw new Error(`no #${id} on the page`);
      }
      await bidi.send("input.setFiles", { context, element: { sharedId: r.result.sharedId }, files });
    },
    // a reload or navigation returns once the new document is `interactive`; returning sooner, a driver would read the
    // old page, whose core `pagehide` has already ended (Firefox 128)
    async reload() {
      // Firefox's BiDi takes no `ignoreCache` (158: "not supported yet"); the app's server says `no-store` anyway
      await bidi.send("browsingContext.reload", { context, wait: "interactive" });
    },
    async goto(u) {
      await bidi.send("browsingContext.navigate", { context, url: u, wait: "interactive" });
    },
    /// The DevTools methods the drive helpers send, in BiDi's terms: a screenshot's clip, inserted text, mouse events
    /// (the left button) and a navigation.
    async send(method, params = {}) {
      if (method === "Input.dispatchMouseEvent") {
        const press = {
          mouseMoved: [],
          mousePressed: [{ type: "pointerDown", button: 0 }],
          mouseReleased: [{ type: "pointerUp", button: 0 }],
        }[params.type];
        if (!press || (params.type !== "mouseMoved" && params.button !== "left")) {
          throw new Error(`Input.dispatchMouseEvent ${params.type} ${params.button}: not in bidi.mjs's page`);
        }
        const move = { type: "pointerMove", x: Math.round(params.x), y: Math.round(params.y), origin: "viewport" };
        return actions([
          { type: "pointer", id: "mouse", parameters: { pointerType: "mouse" }, actions: [move, ...press] },
        ]);
      }
      if (method === "Page.navigate") {
        return page.goto(params.url);
      }
      if (method === "Emulation.setDeviceMetricsOverride" && !params.mobile) {
        // a desktop window of that size (phone emulation, touch and `mobile`, is CDP's only)
        return bidi.send("browsingContext.setViewport", {
          context,
          viewport: { width: params.width, height: params.height },
          devicePixelRatio: params.deviceScaleFactor || 1,
        });
      }
      if (method === "Page.captureScreenshot") {
        const c = params.clip;
        return bidi.send("browsingContext.captureScreenshot", {
          context,
          origin: "viewport",
          ...(c ? { clip: { type: "box", x: c.x, y: c.y, width: c.width, height: c.height } } : {}),
        });
      }
      if (method === "Input.insertText") {
        const keys = [...params.text].flatMap((c) => [
          { type: "keyDown", value: c },
          { type: "keyUp", value: c },
        ]);
        return actions([{ type: "key", id: "keyboard", actions: keys }]);
      }
      throw new Error(`${method}: not in bidi.mjs's page`);
    },
    /// No worker sessions over BiDi: `evalIn` is cdp.mjs's only.
    workers: () => [],
  };
  return page;
}
