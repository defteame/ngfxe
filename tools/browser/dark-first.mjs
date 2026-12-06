// SPDX-License-Identifier: MPL-2.0
// Dark first: every page of a web build shows dark with nothing kept, whatever the system's mode, from its first frame
// (`docs/architecture/ui.md#the-themes`), and the system's mode only where a person chose it. Headless Chrome over the
// DevTools Protocol (./cdp.mjs), each check in a fresh profile (its own browser context: no storage) with the system
// set light (`prefers-color-scheme: light`):
//
// - `first`: the page as its HTML and stylesheets draw it, scripts off: the frame before any script runs;
// - `loaded`: the page loaded with its scripts, settled; its `theme-color` too, where it has one;
// - `system`, on a page that offers the choice: the system's mode chosen (kept as the page keeps it), light under a
//   light system, then dark once the system turns dark, with no reload.
//
// A shot is judged by its ground: the colour most of the frame takes, dark under 0.05 of relative luminance (the
// theme's dark page is about 0.004), light over 0.5.
//
//   node tools/browser/dark-first.mjs --dir WEB [--catalog DIR]       a build's folder (`cargo xtask web --out WEB`),
//                                                                       served here with its own headers
//   node tools/browser/dark-first.mjs --url URL [--catalog-url URL]    a build already served (its root)
//
// Exit 1 where any check fails; the table says each surface's outcome.

import { createServer } from "node:http";
import { existsSync, readFileSync, statSync } from "node:fs";
import { extname, isAbsolute, join, normalize, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

import { launch, sleep } from "./cdp.mjs";
import { pngPixels } from "./png.mjs";
import { siteHeaders } from "./site-headers.mjs";

/** The surfaces: a path under the build's root (the catalog's under its own), and whether it reads the mode a person
 *  chose (the system's among them). The root and the try page are a step on the way to the app, the landing site a
 *  static page with no script and the core's demo a page of its own: dark, with no setting. */
export const SURFACES = [
  { name: "root", path: "/", choice: false },
  { name: "app", path: "/app/", choice: true },
  { name: "pass", path: "/app/pass/", choice: true },
  { name: "try", path: "/app/try/6220/", choice: false },
  { name: "studio", path: "/studio/", choice: true },
  { name: "site", path: "/site/", choice: false },
  { name: "core", path: "/core/", choice: false },
  { name: "catalog", path: "/", catalog: true, choice: true },
];

/** The mode a page keeps (the kit's key, `@ngfxe/ui-kit/theme-keys`'s `MODE_KEY`). */
const MODE_KEY = "ngfxe.mode";

/** WCAG's relative luminance of an sRGB colour, 0..1. */
export function luminance([r, g, b]) {
  const lin = (v) => {
    const c = v / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

/** The colour most of an RGBA frame's pixels take. */
export function groundOf({ w, h, px }) {
  const counts = new Map();
  let best = [0, 0, 0];
  let most = 0;
  for (let i = 0; i < w * h; i++) {
    const key = (px[i * 4] << 16) | (px[i * 4 + 1] << 8) | px[i * 4 + 2];
    const n = (counts.get(key) ?? 0) + 1;
    counts.set(key, n);
    if (n > most) {
      most = n;
      best = [px[i * 4], px[i * 4 + 1], px[i * 4 + 2]];
    }
  }
  return best;
}

/** A ground's mode: `dark`, `light`, or `between` (neither: a page with no ground of its own to judge). */
export function modeOf(rgb) {
  const l = luminance(rgb);
  return l < 0.05 ? "dark" : l > 0.5 ? "light" : "between";
}

/** A `#rrggbb` (or `#rgb`) colour's channels, or null. */
export function hexRgb(hex) {
  const m = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) return null;
  const s = m[1].length === 3 ? [...m[1]].map((c) => c + c).join("") : m[1];
  return [0, 2, 4].map((i) => Number.parseInt(s.slice(i, i + 2), 16));
}

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".mjs": "text/javascript",
  ".css": "text/css",
  ".json": "application/json",
  ".webmanifest": "application/manifest+json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".wasm": "application/wasm",
  ".woff2": "font/woff2",
  ".txt": "text/plain; charset=utf-8",
};

/** Serves a build's folder on a free loopback port, with its own headers; a path with no file and no extension gets
 *  its folder's page (`spa`: the folder's `index.html` up the path, as a host serves a single-page app). */
async function serve(root, { spa = false } = {}) {
  const base = resolve(root);
  const headersFor = siteHeaders(base);
  const server = createServer((req, res) => {
    const path = decodeURIComponent(new URL(req.url, "http://x").pathname);
    let file = normalize(join(base, path));
    const rel = relative(base, file);
    if (rel === ".." || rel.startsWith(`..${sep}`) || isAbsolute(rel)) {
      res.writeHead(403).end();
      return;
    }
    if (existsSync(file) && statSync(file).isDirectory()) file = join(file, "index.html");
    if (!existsSync(file) && spa && extname(path) === "") file = join(base, "index.html");
    if (!existsSync(file)) {
      res.writeHead(404, headersFor(path)).end();
      return;
    }
    res.writeHead(200, {
      ...headersFor(path),
      "Content-Type": TYPES[extname(file)] ?? "application/octet-stream",
      "Cache-Control": "no-store",
    });
    res.end(readFileSync(file));
  });
  await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
  return { url: `http://127.0.0.1:${String(server.address().port)}`, close: () => server.close() };
}

/** A page in a fresh browser context (no storage), the system set to `scheme`, scripts on or off; `seed` runs before
 *  the page's own scripts. */
async function page(b, url, { scheme, scripts = true, seed = null }) {
  const { browserContextId } = await b.cdp.send("Target.createBrowserContext");
  const { targetId } = await b.cdp.send("Target.createTarget", { url: "about:blank", browserContextId });
  const { sessionId } = await b.cdp.send("Target.attachToTarget", { targetId, flatten: true });
  const send = (m, p = {}) => b.cdp.send(m, p, sessionId);
  const media = (s) =>
    send("Emulation.setEmulatedMedia", {
      features: [
        { name: "prefers-color-scheme", value: s },
        { name: "prefers-reduced-motion", value: "reduce" },
      ],
    });
  await send("Page.enable");
  await send("Runtime.enable");
  await send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
  await media(scheme);
  if (!scripts) await send("Emulation.setScriptExecutionDisabled", { value: true });
  if (seed !== null) await send("Page.addScriptToEvaluateOnNewDocument", { source: seed });
  const loaded = new Promise((ok) => {
    const off = b.cdp.on((msg) => {
      if (msg.sessionId === sessionId && msg.method === "Page.loadEventFired") {
        off();
        ok();
      }
    });
  });
  await send("Page.navigate", { url });
  await Promise.race([loaded, sleep(15000)]);
  const evaluate = async (expression) =>
    (await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true })).result?.value;
  const shot = async () => {
    const { data } = await send("Page.captureScreenshot", { format: "png" });
    return groundOf(pngPixels(Buffer.from(data, "base64")));
  };
  return {
    media,
    evaluate,
    shot,
    close: () => b.cdp.send("Target.disposeBrowserContext", { browserContextId }).catch(() => {}),
  };
}

/** The page's `theme-color`, or null. */
const THEME_COLOR = `document.querySelector('meta[name="theme-color"]')?.getAttribute("content") ?? null`;

/** Each check of one surface: `[check, expected, seen, ok]`. */
async function checkSurface(b, s, url) {
  const out = [];
  const note = (check, want, seen) => out.push([check, want, seen, want === seen]);
  // the frame before scripts: the HTML and its stylesheets, nothing kept
  {
    const p = await page(b, url, { scheme: "light", scripts: false });
    try {
      await sleep(300);
      note("first", "dark", modeOf(await p.shot()));
    } finally {
      await p.close();
    }
  }
  // loaded, nothing kept
  {
    const p = await page(b, url, { scheme: "light" });
    try {
      await sleep(2500);
      note("loaded", "dark", modeOf(await p.shot()));
      const meta = await p.evaluate(THEME_COLOR);
      const rgb = typeof meta === "string" ? hexRgb(meta) : null;
      if (meta !== null) note("theme-color", "dark", rgb === null ? `unread ${String(meta)}` : modeOf(rgb));
    } finally {
      await p.close();
    }
  }
  // the system's mode chosen: light under a light system, dark once it turns dark, live
  if (s.choice) {
    const seed = `try { localStorage.setItem(${JSON.stringify(MODE_KEY)}, "system"); } catch {}`;
    const p = await page(b, url, { scheme: "light", seed });
    try {
      await sleep(2500);
      note("system light", "light", modeOf(await p.shot()));
      await p.media("dark");
      await sleep(800);
      note("system dark", "dark", modeOf(await p.shot()));
    } finally {
      await p.close();
    }
  }
  return out;
}

async function main() {
  const args = process.argv.slice(2);
  const opt = (n) => {
    const i = args.indexOf(n);
    return i >= 0 ? args[i + 1] : undefined;
  };
  const servers = [];
  let web = opt("--url");
  let catalog = opt("--catalog-url");
  if (web === undefined && opt("--dir") !== undefined) {
    const s = await serve(opt("--dir"));
    servers.push(s);
    web = s.url;
  }
  if (catalog === undefined && opt("--catalog") !== undefined) {
    const s = await serve(opt("--catalog"), { spa: true });
    servers.push(s);
    catalog = s.url;
  }
  if (web === undefined) {
    console.error("usage: node tools/browser/dark-first.mjs --dir WEB [--catalog DIR] | --url URL [--catalog-url URL]");
    process.exit(2);
  }
  const b = await launch();
  let failed = 0;
  try {
    for (const s of SURFACES) {
      const root = s.catalog ? catalog : web;
      if (root === undefined) {
        console.log(`${s.name}: skipped (no catalog given)`);
        continue;
      }
      const url = new URL(s.path, root.endsWith("/") ? root : `${root}/`).href;
      const rows = await checkSurface(b, s, url);
      for (const [check, want, seen, ok] of rows) {
        if (!ok) failed++;
        console.log(
          `${ok ? "ok  " : "FAIL"} ${s.name.padEnd(8)} ${check.padEnd(13)} want ${want.padEnd(6)} saw ${seen}`,
        );
      }
    }
  } finally {
    await b.close();
    for (const s of servers) s.close();
  }
  console.log(failed === 0 ? "dark-first: every surface dark first" : `dark-first: ${String(failed)} check(s) failed`);
  process.exit(failed === 0 ? 0 : 1);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) await main();
