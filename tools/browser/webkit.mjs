// SPDX-License-Identifier: MPL-2.0
// WebKit, Safari's engine, for the web build's tests: Playwright's build of it, installed outside the repository in the
// folder `NGFXE_PLAYWRIGHT` names (`npm i playwright && npx playwright install webkit`) and not pinned. Its page answers
// as cdp.mjs's `openPage` does (`eval`, `state`, `click`, `key`, `setFiles`, `reload`, and the DevTools methods the
// drive helpers send), so those helpers run over it unchanged.
//
// The mouse and the keyboard are the browser's own. **A finger is not**: Playwright drives no moving touch in WebKit, so
// `Input.dispatchTouchEvent` makes the pointer events of a finger in the page, as the Pointer Events specification has
// them: every event goes to the element the finger came down on, its capture ends after the lift, and a finger lifted
// within `TAP_PX` of its place clicks there. This shows what the page makes of a finger in WebKit's script, layout and
// hit testing. What an iPhone's Safari takes for itself (a scroll, a zoom, a swipe from the edge) shows on an iPhone.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

/** How far a finger may wander and still tap, CSS pixels. */
const TAP_PX = 10;

/** The page's side: one finger event, `points` the fingers it names (the DevTools' touch points). */
const FINGERS = `(type, points) => {
  const fingers = (window.__fingers ??= new Map());
  const say = (f, name, more = {}) => f.target.dispatchEvent(new PointerEvent(name, {
    pointerId: 1000 + f.id, pointerType: "touch", isPrimary: f.primary, width: 2 * f.radius, height: 2 * f.radius,
    clientX: f.x, clientY: f.y, button: name === "pointermove" ? -1 : 0, buttons: 1, bubbles: true, cancelable: true,
    composed: true, view: window, ...more }));
  if (type === "touchStart") {
    for (const p of points) {
      const id = p.id ?? 0;
      if (fingers.has(id)) continue;
      const target = document.elementFromPoint(p.x, p.y) ?? document.documentElement;
      const f = { id, target, primary: fingers.size === 0, radius: p.radiusX ?? 1, x: p.x, y: p.y, x0: p.x, y0: p.y };
      fingers.set(id, f);
      say(f, "pointerdown");
    }
  } else if (type === "touchMove") {
    for (const p of points) {
      const f = fingers.get(p.id ?? 0);
      if (!f || (f.x === p.x && f.y === p.y)) continue;
      f.x = p.x;
      f.y = p.y;
      f.moved ||= Math.hypot(f.x - f.x0, f.y - f.y0) > ${TAP_PX};
      say(f, "pointermove");
    }
  } else {
    // the fingers no longer named have lifted, or the browser took them all
    const left = new Set(points.map((p) => p.id ?? 0));
    for (const [id, f] of [...fingers]) {
      if (left.has(id)) continue;
      fingers.delete(id);
      say(f, type === "touchCancel" ? "pointercancel" : "pointerup", { buttons: 0 });
      say(f, "lostpointercapture", { buttons: 0, cancelable: false });
      if (type === "touchEnd" && !f.moved) f.target.dispatchEvent(new MouseEvent("click", {
        clientX: f.x, clientY: f.y, bubbles: true, cancelable: true, composed: true, view: window, detail: 1 }));
    }
  }
}`;

/** A key's name as Playwright spells it: its `code`, else what it types. */
const keyName = (k) => k.code ?? k.key;

/** How WebKit's console says that a request came to nothing, but for one that another site refuses (`consoleLine`). */
const NOT_LOADED =
  /^(Failed to load resource:|Refused to connect to |Origin \S+ is not allowed by Access-Control-Allow-Origin\.)/;

/** A line of WebKit's console as `log` is given it: `console.LEVEL: …`, or `network: …` for a request that came to
 *  nothing, which WebKit writes among the page's own errors and the DevTools' page keeps apart: a file the server
 *  hasn't, one that the page's policy refuses, one of another site that doesn't let this page read it. A file of the
 *  page's own site (`own`, its origin) is never refused that way: that line stays an error. The line of a file that
 *  failed to load doesn't name it, so its address (`from`, where the line is about) goes after it. */
export function consoleLine(level, text, own, from = "") {
  const refused = /^(?:Fetch API|XMLHttpRequest) cannot load (\S+) due to access control checks\.$/.exec(text);
  const network = refused === null ? NOT_LOADED.test(text) : !refused[1].startsWith(`${own}/`);
  const file = from !== "" && text.startsWith("Failed to load resource:") ? ` ${from}` : "";
  return `${network ? "network" : `console.${level}`}: ${text}${file}`;
}

/** A page of `context` at `url`: `preload` run before the page's own scripts, `log` given its exceptions and console
 *  lines. */
async function opened(context, url, { preload = null, log = () => {} } = {}) {
  const tab = await context.newPage();
  if (preload !== null) await tab.addInitScript(preload);
  tab.on("pageerror", (e) => log(`exception: ${e.message}`));
  tab.on("console", (m) => {
    // its word on a viewport key only other browsers have: an error by its level alone
    if (/^Viewport argument key ".*" not recognized and ignored\.$/.test(m.text())) return;
    log(consoleLine(m.type(), m.text(), new URL(tab.url()).origin, m.location().url));
  });
  // a page that asks before it is left (the web app while a phone runs): leave, as a person would
  tab.on("dialog", (d) => void d.accept().catch(() => {}));
  // not until all is loaded: the caller waits for the app itself, as over the DevTools
  const go = (u) => tab.goto(u, { waitUntil: "commit" });
  await go(url);
  return {
    eval: (e) => tab.evaluate(e),
    state: () => tab.evaluate("window.__ngfxe ? window.__ngfxe.state() : null").catch(() => null),
    click: (x, y) => tab.mouse.click(x, y),
    // the keys held with it are named in `k` or in `extra`, as cdp.mjs's page takes them
    async key(k, down, extra = {}) {
      const { modifiers = 0 } = { ...k, ...extra };
      const held = ["Alt", "Control", "Meta", "Shift"].filter((_, i) => modifiers & (1 << i));
      for (const m of held) await tab.keyboard.down(m);
      await (down ? tab.keyboard.down(keyName(k)) : tab.keyboard.up(keyName(k)));
      for (const m of held) await tab.keyboard.up(m);
    },
    setFiles: (id, files) => tab.setInputFiles(`#${id}`, files),
    reload: () => tab.reload(),
    goto: go,
    async send(method, params = {}) {
      if (method === "Input.dispatchMouseEvent") {
        await tab.mouse.move(params.x, params.y);
        if (params.type === "mousePressed") await tab.mouse.down();
        else if (params.type === "mouseReleased") await tab.mouse.up();
        return {};
      }
      if (method === "Input.dispatchTouchEvent") {
        return tab.evaluate(`(${FINGERS})(${JSON.stringify(params.type)}, ${JSON.stringify(params.touchPoints)})`);
      }
      if (method === "Input.insertText") return tab.keyboard.insertText(params.text);
      if (method === "Page.navigate") return go(params.url);
      if (method === "Page.bringToFront") return tab.bringToFront();
      if (method === "HeapProfiler.collectGarbage") return tab.requestGC();
      // the window's size alone: its pixels and its touch are the context's
      if (method === "Emulation.setDeviceMetricsOverride")
        return tab.setViewportSize({ width: params.width, height: params.height });
      if (method === "Page.captureScreenshot") {
        const clip = params.clip && {
          x: params.clip.x,
          y: params.clip.y,
          width: params.clip.width,
          height: params.clip.height,
        };
        return { data: (await tab.screenshot(clip ? { clip } : {})).toString("base64") };
      }
      throw new Error(`${method}: not in webkit.mjs's page`);
    },
    /// The page's workers now, each one its own `session`, and an expression's value in one: as cdp.mjs's.
    workers: () => tab.workers().map((session) => ({ session, url: session.url() })),
    evalIn: (session, expression) => session.evaluate(expression),
  };
}

/** WebKit, headless, with one page in it: at `viewport` (the DevTools' device metrics: `mobile` makes it a touch
 *  screen), `preload` and `log` as `opened` has them. `b.open(url, { preload, log })`: another page beside it, of the
 *  same storage. Its profile is a folder of its own, new and removed at the end: in one kept in memory alone, as a
 *  private window's, the origin's files (OPFS) can't be opened. */
export async function openWebkit(url, { viewport = null, preload = null, log = () => {} } = {}) {
  const home = process.env.NGFXE_PLAYWRIGHT;
  if (!home) throw new Error("WebKit needs NGFXE_PLAYWRIGHT (a folder with node_modules/playwright)");
  const { webkit } = await import(pathToFileURL(join(home, "node_modules", "playwright", "index.mjs")).href);
  const { width, height, deviceScaleFactor = 1, mobile = false } = viewport ?? { width: 1440, height: 900 };
  const profile = mkdtempSync(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), "ngfxe-webkit-"));
  const gone = () => rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  let context = null;
  const close = async () => {
    await context?.close();
    gone();
  };
  try {
    context = await webkit.launchPersistentContext(profile, {
      headless: true,
      viewport: { width, height },
      deviceScaleFactor,
      isMobile: mobile,
      hasTouch: mobile,
    });
    const p = await opened(context, url, { preload, log });
    // the empty page such a profile opens with
    for (const tab of context.pages().filter((t) => t.url() === "about:blank")) await tab.close();
    const open = (at, how) => opened(context, at, how);
    return { b: { product: `WebKit ${context.browser()?.version() ?? ""}`.trim(), open, close }, p };
  } catch (e) {
    await close();
    throw e;
  }
}
