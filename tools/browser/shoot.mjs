// SPDX-License-Identifier: MPL-2.0
// What the shot scripts of the pages the shot matrix does not drive (the firmware studio's, the landing site's) share
// with it: its windows (a width and its height), its mouse and finger, text drawn alike on every machine, motion
// reduced, the colour mode set before the page's scripts run, a picture named `<state>__<width>__<pointer>__<mode>.png`
// so `./shot-diff.mjs` compares runs as the matrix does; and a build's folder served as its host serves it.
//
//   const b = await launch({ args: windowArgs(ctx) });
//   const p = await shotPage(b, ctx, { seed });
//   await p.go(url); …; await p.keep(out, "empty");
//   const s = await stripFor(p, ctx, sel); p.keepPicture(out, "strip-x", s.png, { checks: s.checks });

import { createServer } from "node:http";
import { readFileSync, statSync, writeFileSync } from "node:fs";
import { extname, isAbsolute, join, normalize, relative, resolve, sep } from "node:path";

import { sleep, until } from "./cdp.mjs";
import { siteHeaders } from "./site-headers.mjs";

/** The windows, as the shot matrix's (`src/emulator/apps/ngfxe-app-ui/test/matrix.mjs`), and 1280 and 1400 (the
 *  catalog's and the studio's own). */
export const SIZES = {
  360: [360, 780],
  390: [390, 844],
  430: [430, 932],
  600: [600, 960],
  820: [820, 1180],
  1024: [1024, 768],
  1180: [1180, 820],
  1280: [1280, 720],
  1400: [1400, 900],
  1440: [1440, 900],
  1920: [1920, 1080],
  turned: [844, 390],
};

/** A mouse alone: a fine pointer that hovers (Chrome's own flags). */
export const MOUSE =
  "--blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2";

/** Drawn alike on every machine: sRGB, text with no hinting and no subpixel colour. */
export const RASTER = ["--force-color-profile=srgb", "--font-render-hinting=none", "--disable-lcd-text"];

/** A shot's file name, without its extension. */
export const shotName = (state, ctx) => `${state}__${ctx.size}__${ctx.pointer}__${ctx.mode}`;

/** Every window asked: each width, each pointer (no mouse on a phone turned), each mode. */
export function windowsOf(widths, pointers, modes) {
  for (const w of widths) if (!(w in SIZES)) throw new Error(`no window ${w}: of ${Object.keys(SIZES).join(", ")}`);
  const out = [];
  for (const size of widths)
    for (const pointer of size === "turned" ? pointers.filter((x) => x === "finger") : pointers)
      for (const mode of modes) {
        const [width, height] = SIZES[size];
        const finger = pointer === "finger";
        out.push({
          size,
          pointer,
          mode,
          width,
          height,
          finger,
          dpr: finger && (width <= 430 || size === "turned") ? 2 : 1,
        });
      }
  return out;
}

/** The browser's arguments for a window. */
export const windowArgs = (ctx) => [
  `--window-size=${ctx.width},${ctx.height}`,
  ...RASTER,
  ...(ctx.finger ? [] : [MOUSE]),
];

/** The colour mode chosen before a page's scripts run, as the pages keep it (`ngfxe.mode`), and what else `more`
 *  keeps (`{ key: value }`). */
export const seedOf = (mode, more = {}) =>
  `try { localStorage.setItem("ngfxe.mode", ${JSON.stringify(mode)}); ${Object.entries(more)
    .map(([k, v]) => `localStorage.setItem(${JSON.stringify(k)}, ${JSON.stringify(v)});`)
    .join(" ")} } catch {}`;

/** A page of `b` in the window `ctx`, motion reduced, `seed` run before its scripts: navigation, a press, keys, a
 *  file given to a picker, a shot kept. */
export async function shotPage(b, ctx, { seed = "" } = {}) {
  const { targetId } = await b.cdp.send("Target.createTarget", { url: "about:blank" });
  const { sessionId } = await b.cdp.send("Target.attachToTarget", { targetId, flatten: true });
  const send = (method, params = {}, opts = {}) => b.cdp.send(method, params, sessionId, opts);
  await send("Page.enable");
  await send("Runtime.enable");
  if (seed !== "") await send("Page.addScriptToEvaluateOnNewDocument", { source: seed });
  await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] });
  const metrics = { width: ctx.width, height: ctx.height, deviceScaleFactor: ctx.dpr, mobile: ctx.finger };
  await send("Emulation.setDeviceMetricsOverride", metrics);
  if (ctx.finger) await send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
  const p = {
    send,
    async eval(expression) {
      const r = await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
      if (r.exceptionDetails)
        throw new Error(`eval: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
      return r.result.value;
    },
    has: (sel) => p.eval(`!!document.querySelector(${JSON.stringify(sel)}) || null`),
    async go(url, ready = "body > *") {
      await send("Page.navigate", { url });
      await until(() => p.has(ready), 30000, ready);
      await p.eval("document.fonts.ready.then(() => true)");
    },
    /** The first shown `sel` whose label or words hold `text` pressed, by the mouse or a finger. */
    async press(sel, text = "") {
      const at = await p.eval(`(() => {
        const el = [...document.querySelectorAll(${JSON.stringify(sel)})].find((e) => {
          const r = e.getBoundingClientRect();
          return r.width > 0 && r.height > 0 && (e.getAttribute("aria-label") || e.textContent).includes(${JSON.stringify(text)});
        });
        if (!el) return null;
        el.scrollIntoView({ block: "nearest" });
        const r = el.getBoundingClientRect();
        return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
      })()`);
      if (!at) throw new Error(`nothing to press: ${sel} ${text}`.trim());
      if (ctx.finger) {
        await send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: at.x, y: at.y }] });
        await send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
      } else
        for (const type of ["mousePressed", "mouseReleased"])
          await send("Input.dispatchMouseEvent", { type, x: at.x, y: at.y, button: "left", clickCount: 1 });
      await sleep(350);
    },
    /** A mouse's click at a point of the window. */
    async click(x, y) {
      for (const type of ["mousePressed", "mouseReleased"])
        await send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
    },
    async key(key, code, keyCode, modifiers = 0) {
      for (const type of ["keyDown", "keyUp"])
        await send("Input.dispatchKeyEvent", { type, key, code, windowsVirtualKeyCode: keyCode, modifiers });
      await sleep(300);
    },
    escape: () => p.key("Escape", "Escape", 27),
    /** Files given to the file input `#id` (a picker's answer). */
    async setFiles(id, files) {
      const { root } = await send("DOM.getDocument", { depth: 0 });
      const { nodeId } = await send("DOM.querySelector", { nodeId: root.nodeId, selector: `#${id}` });
      if (!nodeId) throw new Error(`no file input #${id}`);
      await send("DOM.setFileInputFiles", { nodeId, files });
    },
    /** The window as it stands, kept in `out` as `state`'s shot (the mouse parked off the page first); `whole`: the
     *  whole page, drawn past the window's foot as laid out in the window. Never laid out in a window as tall as the
     *  page: a height in `svh` would grow with it and push the page's end out of the picture. */
    async keep(out, state, { whole = false } = {}) {
      if (!ctx.finger) await send("Input.dispatchMouseEvent", { type: "mouseMoved", x: -1, y: -1 });
      await p.eval("new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(() => ok(true))))");
      await sleep(whole ? 400 : 150);
      const tall = whole ? Math.ceil((await send("Page.getLayoutMetrics")).cssContentSize.height) : 0;
      const { data } = await send(
        "Page.captureScreenshot",
        whole
          ? {
              format: "png",
              captureBeyondViewport: true,
              clip: { x: 0, y: 0, width: ctx.width, height: Math.max(tall, ctx.height), scale: 1 },
            }
          : { format: "png" },
      );
      return p.keepPicture(out, state, Buffer.from(data, "base64"), { whole });
    },
    /** A picture made of the page (a control's strip), kept in `out` as `state`'s shot with `said` beside it. */
    keepPicture(out, state, png, said = {}) {
      const name = shotName(state, ctx);
      writeFileSync(join(out, `${name}.png`), png);
      writeFileSync(
        join(out, `${name}.json`),
        JSON.stringify({ state, size: ctx.size, pointer: ctx.pointer, mode: ctx.mode, dpr: ctx.dpr, ...said }),
      );
      return name;
    },
    close: () => b.cdp.send("Target.closeTarget", { targetId }).catch(() => {}),
  };
  return p;
}

/** The types a build's files are served as. */
const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".mjs": "text/javascript",
  ".css": "text/css",
  ".wasm": "application/wasm",
  ".json": "application/json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".webp": "image/webp",
  ".woff2": "font/woff2",
  ".txt": "text/plain; charset=utf-8",
};

/** A build's folder over HTTP on a free loopback port, with its own headers (`_headers`, as its host applies them):
 *  `url` its root. */
export async function serveDir(root) {
  const base = resolve(root);
  const headersFor = siteHeaders(base);
  const server = createServer((req, res) => {
    const path = decodeURIComponent(new URL(req.url, "http://x").pathname);
    let file = normalize(join(base, path));
    const rel = relative(base, file);
    if (rel === ".." || rel.startsWith(`..${sep}`) || isAbsolute(rel)) {
      res.writeHead(403, headersFor(path)).end();
      return;
    }
    try {
      if (statSync(file).isDirectory()) file = join(file, "index.html");
      const body = readFileSync(file);
      res.writeHead(200, {
        "Content-Type": TYPES[extname(file)] ?? "application/octet-stream",
        ...headersFor(path),
        "Cache-Control": "no-store",
      });
      res.end(body);
    } catch {
      res.writeHead(404, headersFor(path)).end();
    }
  });
  await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
  return { url: `http://127.0.0.1:${server.address().port}/`, close: () => new Promise((ok) => server.close(ok)) };
}
