// SPDX-License-Identifier: MPL-2.0
// The UI themes side by side, for choosing among them: montages of the key screens, motion clips, and an index page
// linking them with each theme's brief; a folder to open in a browser, kept outside the repository.
//
//   node test/compare.mjs --out DIR [--themes default] [--take] [--shots ROOT] [--from baseline|latest]
//        [--clips] [--only-clips a,b,…] [--headless] [--gpu-compositing] [--webm] [--url URL] [--briefs DIR] [--jobs N]
//        [--note TEXT]…
//
// - Montages (always, from the shot matrix's shots, `./matrix.mjs`): a sheet per key screen (`KEY`), a column per
//   theme, a row each for dark and light at 1440 under a mouse and 390 under a finger: `montages/<screen>.html` (each
//   cell links its shot) and `.png`. `--take` runs the matrix first for those screens alone (its own baseline under
//   `DIR/matrix`); else `--shots ROOT` reads a matrix root as it stands: each theme's baseline, or with `--from latest`
//   its newest run holding every shot needed. A missing shot is reported and its cell left empty; the index gives the
//   commit each theme's shots were taken at.
// - Clips (`--clips`): each animation (`CLIPS`) recorded in each theme in a headed browser (`--headless` for a try: its
//   frame clock is not the screen's) on the running app (`--url`, else Vite's dev server started here), at 1440 × 900
//   under a mouse and 390 × 844 under a finger. Chrome's screencast keeps every frame the compositor draws, timed:
//   `clips/<theme>/<clip>/` holds the frames, `frames.json` (frame times, step times, intervals while a step moves),
//   `strip.png` (each step's first 700 ms), `flipbook.html`, and with `--webm` and FFmpeg on the PATH `clip.webm`. No
//   reduced motion, no still page. Chrome composites in software (`--disable-gpu-compositing`; `--gpu-compositing`
//   keeps the GPU's), since the GPU frame clock can drop to 10 Hz while the display is off. A busy machine drops
//   frames.
// - The check (`frames.json`'s `check`, `CHECK`): every step's first 700 ms holds 7 frames or more, 3 of them distinct,
//   and ends changed; no run of identical frames over 150 ms that the motion goes on from; at least 0.9 s of frames
//   after the last step. A failing clip is reported and marked in the index: retake it with `--only-clips`.
// - The index, `index.html`, written from what the folder holds (a retake keeps the other clips): how it was made (the
//   commit, the shots' source, the clips' browser and flags, the check's findings, each `--note`, kept in `made.json`),
//   the montages, the clips with their frame counts and intervals, and each theme's brief (`--briefs DIR`:
//   `<theme>.md`).
//
// Themes are named by id (`data-ui-theme`); other themes exist only where every theme is served (`NGFXE_UI_THEMES=all`,
// set for the dev server this starts or the matrix's; `--url`'s page is yours). Nothing here asserts: it makes pictures
// for a person to compare.

import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { createServer as createHttpServer } from "node:http";
import { createServer } from "node:net";
import { hostname } from "node:os";
import { extname, join, resolve } from "node:path";

import { launch, openPage, sleep, until } from "../../../../../tools/browser/cdp.mjs";

const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : dflt;
};
const list = (name, dflt) => (opt(name) ?? dflt).split(",").filter((s) => s !== "");
const out = opt("--out");
if (!out) {
  console.error(
    "usage: node test/compare.mjs --out DIR [--themes default] [--take] [--shots ROOT] [--from baseline|latest] [--clips] [--only-clips a,b,…] [--headless] [--webm] [--url URL] [--briefs DIR] [--jobs N]",
  );
  process.exit(2);
}
const OUT = resolve(out);
const themes = ["default", ...list("--themes", "default").filter((t) => t !== "default")];
const from = opt("--from", "baseline");
const APP = join(import.meta.dirname, "..");
const LIBS = join(APP, "..", "..", "..", "shared", "libs", "ui");

// — the key screens and the rows: what a montage shows —

/** The key screens: the matrix's shot of each (its state's name), and the matrix's screens (`--only`) that reach
 *  them. A `tall` screen (the gallery, shot whole) shows more of its height in its cell. */
const KEY = [
  { id: "home", title: "Home", shot: "home" },
  { id: "model", title: "A model's page", shot: "model-images" },
  {
    id: "phone",
    title: "The running phone: its menu's panel beside the stage (a desktop), its sheet (a phone)",
    shot: "phone-section-actions",
  },
  { id: "configuration", title: "Configuration (a phone instance's)", shot: "configure" },
  { id: "dialog", title: "A dialog: a new phone instance", shot: "new-phone" },
  { id: "privacy", title: "The Privacy dialog", shot: "dialog-privacy" },
  { id: "palette", title: "The command palette, searched", shot: "palette-results" },
  { id: "gallery", title: "The kit's gallery (its top; each cell links the whole page)", shot: "kit", tall: true },
];
const JOURNEYS = ["home", "model", "new-phone", "phone", "configure", "phone-dialogs", "kit"];

/** The rows: a window and a mode each. */
const ROWS = [
  { size: "1440", pointer: "mouse", mode: "dark", label: "1440 · mouse · dark" },
  { size: "1440", pointer: "mouse", mode: "light", label: "1440 · mouse · light" },
  { size: "390", pointer: "finger", mode: "dark", label: "390 · finger · dark" },
  { size: "390", pointer: "finger", mode: "light", label: "390 · finger · light" },
];

/** A theme's name as its selector shows it (its generated facts), else its id. */
function themeName(id) {
  const meta = join(LIBS, `ngfxe-theme-${id}`, "generated", "meta.ts");
  if (!existsSync(meta)) return id;
  return /export const NAME = "([^"]*)"/.exec(readFileSync(meta, "utf8"))?.[1] ?? id;
}

const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const STYLE = `<style>
:root{color-scheme:dark}body{margin:0;padding:24px;background:#171717;color:#e5e5e5;font:13px/1.5 system-ui,sans-serif}
h1{font-size:18px;font-weight:600;margin:0 0 4px}h2{font-size:15px;font-weight:600;margin:24px 0 8px}
p,.note{color:#a3a3a3;margin:0 0 12px}a{color:#d4d4d4}
table{border-collapse:separate;border-spacing:12px}th{font-weight:600;text-align:center;padding-bottom:4px}
td.label{color:#a3a3a3;white-space:nowrap;vertical-align:middle}
.cell{display:block;overflow:hidden;background:#000;outline:1px solid #333}
.wide{width:480px;height:300px}.tall{width:240px;height:519px;margin:0 auto}
.wide.more{height:900px}.tall.more{height:1040px}
.cell img{display:block;width:100%}
.missing{display:flex;align-items:center;justify-content:center;color:#737373;background:#0d0d0d}
.strip{display:flex;gap:8px;margin:0 0 16px}.strip figure{margin:0}.strip img{display:block;outline:1px solid #333}
.strip figcaption{color:#a3a3a3;font-size:11px}
</style>`;

// — the shots: the matrix's, taken here or read where it kept them —

const MATRIX = join(import.meta.dirname, "matrix.mjs");

/** The matrix run for the key screens alone, at the montages' two windows, into `DIR/matrix`: its root. */
function take() {
  const root = join(OUT, "matrix");
  const others = themes.filter((t) => t !== "default");
  for (const [widths, pointers] of [
    ["1440", "mouse"],
    ["390", "finger"],
  ]) {
    const run = spawnSync(
      process.execPath,
      [
        MATRIX,
        "--baseline",
        "--root",
        root,
        "--widths",
        widths,
        "--pointers",
        pointers,
        "--only",
        JOURNEYS.join(","),
        ...(others.length ? ["--theme", others.join(",")] : []),
        ...(opt("--url") ? ["--url", opt("--url")] : []),
        "--jobs",
        opt("--jobs", "2"),
      ],
      { stdio: "inherit" },
    );
    if (run.status !== 0) console.warn(`compare: the matrix at ${widths} under a ${pointers} ended ${run.status}`);
  }
  return root;
}

/** A matrix root's folder of one machine: the root itself where it holds the themes, else its machine's. */
function machineDir(root) {
  if (existsSync(join(root, "default"))) return root;
  const own = join(root, hostname().toLowerCase());
  if (existsSync(own)) return own;
  const dirs = readdirSync(root).filter((d) => statSync(join(root, d)).isDirectory());
  if (dirs.length === 1) return join(root, dirs[0]);
  throw new Error(`compare: ${root} holds no matrix of this machine (${hostname()}): name it with its folder`);
}

/** A theme's shots' folder: its baseline, or its newest run's. */
function shotsOf(dir, theme) {
  const home = join(dir, theme);
  if (from === "baseline") return join(home, "baseline");
  // the newest run that holds every shot a montage needs: a later run of a few screens is passed over
  const runs = join(home, "runs");
  const need = KEY.flatMap((k) => ROWS.map((r) => `${k.shot}__${r.size}__${r.pointer}__${r.mode}.png`));
  const whole = (existsSync(runs) ? readdirSync(runs).sort().reverse() : []).find((r) =>
    need.every((n) => existsSync(join(runs, r, "shots", n))),
  );
  if (whole === undefined) throw new Error(`compare: ${theme} has no run under ${runs} that holds every key screen`);
  return join(runs, whole, "shots");
}

/** The commits a theme's shots were taken at, as words: a baseline's takes (each its commit, its time, what it took),
 *  or the run's commit and time. */
function shotsTaken(dir, theme) {
  const short = (c) => (c ? String(c).slice(0, 9) : "no commit");
  const when = (t) =>
    String(t ?? "")
      .slice(0, 16)
      .replace("T", " ");
  const what = (t) =>
    t.only === null || t.only === undefined
      ? "every screen"
      : `${t.only.join(", ")}${t.widths?.length && t.widths.length < 10 ? ` at ${t.widths.join(", ")}` : ""}`;
  if (from === "baseline") {
    const file = join(dir, theme, "baseline", "baseline.json");
    if (!existsSync(file)) return "its baseline's takes unknown";
    const takes = JSON.parse(readFileSync(file, "utf8")).takes ?? [];
    return takes.map((t) => `${short(t.commit)} (${when(t.taken)}, ${what(t)})`).join(", ");
  }
  const report = join(shotsOf(dir, theme), "..", "report.json");
  if (!existsSync(report)) return "its run's commit unknown";
  const r = JSON.parse(readFileSync(report, "utf8")).run ?? {};
  return `${short(r.commit)} (${when(r.taken)}, ${what(r)})`;
}

// — the pages: written as HTML, made PNG by a headless browser over a server of this folder —

/** A small server of the output folder, on a free loopback port. */
async function folderServer() {
  const types = {
    ".html": "text/html; charset=utf-8",
    ".png": "image/png",
    ".jpg": "image/jpeg",
    ".json": "application/json",
    ".webm": "video/webm",
    ".md": "text/plain; charset=utf-8",
  };
  const server = createHttpServer((req, res) => {
    const path = decodeURIComponent((req.url ?? "/").split("?")[0] ?? "/");
    const file = join(OUT, path);
    if (!file.startsWith(OUT) || !existsSync(file) || statSync(file).isDirectory()) {
      res.statusCode = 404;
      res.end();
      return;
    }
    res.setHeader("Content-Type", types[extname(file)] ?? "application/octet-stream");
    res.end(readFileSync(file));
  });
  await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
  return { url: `http://127.0.0.1:${server.address().port}/`, close: () => server.close() };
}

/** Each page `rel` (under the output folder) shot whole as `rel` with `.png`, at its own width. */
async function renderPages(rels) {
  if (rels.length === 0) return;
  const srv = await folderServer();
  const b = await launch({ args: ["--force-color-profile=srgb", "--hide-scrollbars"] });
  try {
    for (const rel of rels) {
      const p = await openPage(b.cdp, "about:blank");
      await p.send("Emulation.setDeviceMetricsOverride", {
        width: 1200,
        height: 800,
        deviceScaleFactor: 1,
        mobile: false,
      });
      await p.send("Page.navigate", { url: srv.url + rel });
      await until(() => p.eval("document.readyState === 'complete' || null"), 30000, rel);
      await p.eval("Promise.all([...document.images].map((i) => i.decode().catch(() => null))).then(() => true)");
      const w = await p.eval("Math.ceil(document.documentElement.scrollWidth)");
      const h = await p.eval("Math.ceil(document.documentElement.scrollHeight)");
      await p.send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 1, mobile: false });
      await sleep(300);
      const { data } = await p.send("Page.captureScreenshot", { format: "png" });
      writeFileSync(join(OUT, rel.replace(/\.html$/, ".png")), Buffer.from(data, "base64"));
      await b.cdp.send("Target.closeTarget", { targetId: p.targetId });
      console.log(`compare: ${rel.replace(/\.html$/, ".png")}`);
    }
  } finally {
    await b.close();
    srv.close();
  }
}

// — the montages —

function montages(dir) {
  mkdirSync(join(OUT, "montages"), { recursive: true });
  const missing = [];
  const pages = [];
  for (const k of KEY) {
    const head = themes.map((t) => `<th>${esc(themeName(t))}</th>`).join("");
    const rows = ROWS.map((r) => {
      const cells = themes.map((t) => {
        const name = `${k.shot}__${r.size}__${r.pointer}__${r.mode}.png`;
        const src = join(shotsOf(dir, t), name);
        const cls = `cell ${r.size === "390" ? "tall" : "wide"}${k.tall ? " more" : ""}`;
        if (!existsSync(src)) {
          missing.push(`${t}/${name}`);
          return `<td><span class="${cls} missing">not shot</span></td>`;
        }
        mkdirSync(join(OUT, "shots", t), { recursive: true });
        copyFileSync(src, join(OUT, "shots", t, name));
        const href = `../shots/${t}/${name}`;
        return `<td><a class="${cls}" href="${href}"><img src="${href}" alt=""></a></td>`;
      });
      return `<tr><td class="label">${esc(r.label)}</td>${cells.join("")}</tr>`;
    }).join("");
    writeFileSync(
      join(OUT, "montages", `${k.id}.html`),
      `<!doctype html><meta charset="utf-8"><title>${esc(k.title)}</title>${STYLE}<h1>${esc(k.title)}</h1>` +
        `<p>Each theme in a column: dark and light, at 1440 under a mouse and at 390 under a finger. A cell links its shot.</p>` +
        `<table><tr><th></th>${head}</tr>${rows}</table>`,
    );
    pages.push(`montages/${k.id}.html`);
  }
  for (const m of missing) console.warn(`compare: no shot ${m}`);
  return pages;
}

// — the clips —

const MOUSE = "--blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2";
/** The clips' browser flags: software compositing, whose frame clock keeps the screen's rate where the GPU's drops to
 *  10 Hz, unless `--gpu-compositing`; and a window drawn even when Windows takes it for covered (a display off or
 *  asleep covers every window, and no frame is drawn). */
const CLIP_FLAGS = [
  "--force-color-profile=srgb",
  "--mute-audio",
  ...(args.includes("--gpu-compositing") ? [] : ["--disable-gpu-compositing"]),
  "--disable-backgrounding-occluded-windows",
  "--disable-renderer-backgrounding",
  "--disable-features=CalculateNativeWinOcclusion",
];
const WINDOWS = {
  desk: { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false },
  phone: { width: 390, height: 844, deviceScaleFactor: 2, mobile: true },
};

/** The animations, each on the running Demo phone, steps one after another: a person's (a press on the first shown
 *  element of `press` whose label or words hold `text`, a key, or a palette command run by its words, the step's moment
 *  its item's press) or the page's own (`gone`: the moment the element starts to leave), each held while it moves. A
 *  strip shows `crop` of the window (CSS pixels), else the whole. */
const CLIPS = {
  panel: {
    title: "The menu's panel closed and opened (the rail's toggle)",
    window: "desk",
    crop: { x: 0, y: 0, w: 720, h: 450 },
    steps: [
      { label: "The panel closed", press: '[data-menu="rail"] [data-menu-toggle]' },
      { label: "The panel opened", press: '[data-menu="rail"] [data-menu-toggle]' },
    ],
  },
  bar: {
    title: "The phone's bar collapsed and brought back",
    window: "phone",
    crop: { x: 0, y: 604, w: 390, h: 240 },
    steps: [
      { label: "The bar collapsed", press: "[data-bar-toggle]" },
      { label: "The bar brought back", press: "[data-bar-toggle]" },
    ],
  },
  menu: {
    title: "A menu bar's menu opened and closed",
    window: "desk",
    crop: { x: 0, y: 0, w: 720, h: 450 },
    steps: [
      { label: "The Phone menu opened", press: '[role="menubar"] button', text: "Phone" },
      { label: "Closed (Escape)", key: "Escape" },
    ],
  },
  dialog: {
    title: "A dialog opened and closed (Privacy, from the top bar)",
    window: "desk",
    crop: { x: 360, y: 150, w: 720, h: 600 },
    steps: [
      { label: "Privacy opened", press: "header button, header a", text: "Privacy" },
      { label: "Closed (Escape)", key: "Escape" },
    ],
  },
  size: {
    title: "A size step up and back (the stage's size control)",
    window: "desk",
    steps: [
      { label: "A step larger", press: '[data-size-step="1"]' },
      { label: "A step smaller", press: '[data-size-step="-1"]' },
    ],
  },
  toast: {
    title: "A toast raised and gone, on a larger window (its place: the stage's top, from the right)",
    window: "desk",
    crop: { x: 720, y: 0, w: 720, h: 450 },
    steps: [
      { label: "A toast raised (the palette's Screenshot)", command: "Screenshot" },
      { label: "Gone by itself", gone: "[data-sonner-toast]" },
    ],
  },
  "toast-phone": {
    title: "A toast raised and gone, on a phone (its place: just above the bar)",
    window: "phone",
    crop: { x: 0, y: 484, w: 390, h: 360 },
    steps: [
      { label: "A toast raised (the palette's Screenshot)", command: "Screenshot" },
      { label: "Gone by itself", gone: "[data-sonner-toast]" },
    ],
  },
};
/** How long a step that waits for the page (`gone`) waits at most. */
const GONE_MS = 20000;
/** This run's stamp: each clip it records carries it, so the index tells this run's clips from an earlier one's. */
const RUN = new Date().toISOString().slice(0, 16).replace("T", " ");
/** How long each step is held while it moves and settles, and how much of it a strip shows. */
const HOLD = 1200;
const STRIP_MS = 700;
const STRIP_FRAMES = 8;

/** The app's address: `--url`, else Vite's dev server started here on a free port. */
async function appServer() {
  const given = opt("--url");
  if (given) return { url: given, stop: () => {} };
  const vite = join(APP, "..", "..", "..", "..", "node_modules", "vite", "bin", "vite.js");
  const port = await new Promise((ok, fail) => {
    const probe = createServer().once("error", fail);
    probe.listen(0, "127.0.0.1", () => {
      const { port: free } = probe.address();
      probe.close(() => ok(free));
    });
  });
  // the dev server serves the default theme alone unless every theme is asked for: asked where another is named
  const every = themes.length > 1 ? { NGFXE_UI_THEMES: "all" } : {};
  const child = spawn(process.execPath, [vite, "--host", "127.0.0.1", "--port", String(port), "--strictPort"], {
    cwd: APP,
    env: { ...process.env, NO_COLOR: "1", ...every },
    stdio: ["ignore", "pipe", "pipe"],
  });
  let said = "";
  let ended = false;
  child.stdout.on("data", (d) => (said += d));
  child.stderr.on("data", (d) => (said += d));
  child.on("exit", () => (ended = true));
  await until(async () => (/\bLocal\b/.test(said) || ended ? true : null), 120000, "Vite's dev server");
  if (ended) throw new Error(`Vite's dev server ended: ${said}`);
  return { url: `http://127.0.0.1:${port}/`, stop: () => child.kill() };
}

/** One clip in one theme and mode: the Demo phone started from Home, the screencast running while the steps play. */
async function recordClip(base, theme, mode, id, clip) {
  const v = WINDOWS[clip.window];
  const finger = v.mobile;
  const b = await launch({
    headless: args.includes("--headless"),
    // a headed browser's frames at the screen's rate
    unthrottled: args.includes("--headless"),
    args: [
      `--window-size=${v.width},${v.height + (args.includes("--headless") ? 0 : 120)}`,
      "--window-position=0,0",
      ...CLIP_FLAGS,
      ...(finger ? [] : [MOUSE]),
    ],
  });
  // its own folder, emptied first, so no frame of an earlier take stays
  const dir = join(OUT, "clips", theme, `${id}-${mode}`);
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(join(dir, "frames"), { recursive: true });
  const frames = [];
  const steps = [];
  try {
    const p = await openPage(b.cdp, "about:blank");
    const seed = { "ngfxe.mode": mode, ...(theme === "default" ? {} : { "ngfxe.ui-theme": theme }) };
    await p.send("Page.addScriptToEvaluateOnNewDocument", {
      source: `try { for (const [k, v] of Object.entries(${JSON.stringify(seed)})) localStorage.setItem(k, v); } catch {}`,
    });
    await p.send("Emulation.setEmulatedMedia", {
      features: [
        { name: "prefers-reduced-motion", value: "no-preference" },
        { name: "prefers-color-scheme", value: mode },
      ],
    });
    await p.send("Emulation.setDeviceMetricsOverride", v);
    await p.send("Emulation.setFocusEmulationEnabled", { enabled: true });
    // a command may save a file (Screenshot's picture): refused, so nothing lands in the person's folders
    await b.cdp.send("Browser.setDownloadBehavior", { behavior: "deny" }).catch(() => {});
    if (finger) await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
    const u = new URL(base);
    u.searchParams.set("core", "demo");
    await p.send("Page.navigate", { url: u.href });
    const has = (sel) => p.eval(`!!document.querySelector(${JSON.stringify(sel)}) || null`);
    await until(() => has('button[aria-label="Start Demo phone"]'), 60000, "Home");
    if (theme !== "default")
      await until(
        () => p.eval(`document.documentElement.dataset.uiTheme === ${JSON.stringify(theme)} || null`),
        20000,
        `the theme ${theme}`,
      );
    const centre = async (sel, text = "") => {
      const at = await p.eval(`(() => {
        const el = [...document.querySelectorAll(${JSON.stringify(sel)})].find((e) => {
          const b = e.getBoundingClientRect();
          const t = ${JSON.stringify(text)};
          return b.width > 0 && b.height > 0 && (t === "" || (e.getAttribute("aria-label") || e.textContent).includes(t));
        });
        if (!el) return null;
        el.scrollIntoView({ block: "nearest" });
        const b = el.getBoundingClientRect();
        return { x: b.x + b.width / 2, y: b.y + b.height / 2 };
      })()`);
      if (!at) throw new Error(`nothing to press: ${sel} ${text}`.trim());
      return at;
    };
    const press = async (sel, text = "") => {
      // a pressed control may come a moment after the phone runs (the bar's controls): waited for, then pressed
      const at = await until(() => centre(sel, text).catch(() => null), 10000, `${sel} ${text}`.trim());
      if (finger) {
        await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: at.x, y: at.y }] });
        await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
      } else {
        await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
        for (const type of ["mousePressed", "mouseReleased"])
          await p.send("Input.dispatchMouseEvent", { type, x: at.x, y: at.y, button: "left", clickCount: 1 });
      }
    };
    const key = async (k) => {
      const keys = {
        Escape: { key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 },
        "Ctrl+K": { key: "k", code: "KeyK", windowsVirtualKeyCode: 75, modifiers: 2 },
      };
      for (const type of ["keyDown", "keyUp"]) await p.send("Input.dispatchKeyEvent", { type, ...keys[k] });
    };
    await press('button[aria-label="Start Demo phone"]');
    await until(() => has("[data-phone-keys]"), 60000, "the Demo phone running");
    await p.eval("document.fonts.ready.then(() => true)");
    await sleep(1500);
    // every frame the compositor draws while the steps play, each acknowledged at once
    b.cdp.on((msg) => {
      if (msg.method !== "Page.screencastFrame" || msg.sessionId !== p.sessionId) return;
      frames.push({ t: msg.params.metadata.timestamp * 1000, data: msg.params.data });
      p.send("Page.screencastFrameAck", { sessionId: msg.params.sessionId }).catch(() => {});
    });
    await p.send("Page.startScreencast", {
      format: "jpeg",
      quality: 88,
      maxWidth: v.width * v.deviceScaleFactor,
      maxHeight: v.height * v.deviceScaleFactor,
      everyNthFrame: 1,
    });
    await sleep(500);
    for (const step of clip.steps) {
      if (step.command) {
        // the palette opened and searched first (its key, else its button, as the matrix does); the step is its item's
        // press
        await key("Ctrl+K");
        if (!(await until(() => has("[cmdk-root]"), 1500, "the palette").catch(() => false)))
          await press("[data-palette-hint]");
        await until(() => has("[cmdk-root]"), 5000, "the palette");
        await p.send("Input.insertText", { text: step.command });
        await sleep(400);
        steps.push(Date.now());
        await press("[cmdk-item]", step.command);
      } else if (step.gone) {
        // the page's own: the moment the element starts to leave (sonner marks a toast leaving `data-removed`)
        steps.push(
          await p.eval(`new Promise((ok) => {
            const end = Date.now() + ${GONE_MS};
            // the one the step raised: the front one (sonner's newest), followed till it leaves
            const all = [...document.querySelectorAll(${JSON.stringify(step.gone)})];
            const el = all.find((e) => e.getAttribute("data-front") === "true") ?? all[all.length - 1];
            const check = () => {
              if (!el || !el.isConnected || el.getAttribute("data-removed") === "true" || Date.now() > end) ok(Date.now());
              else requestAnimationFrame(check);
            };
            check();
          })`),
        );
      } else {
        steps.push(Date.now());
        if (step.press) await press(step.press, step.text);
        else await key(step.key);
      }
      await sleep(HOLD);
    }
    await p.send("Page.stopScreencast");
    await sleep(200);
  } finally {
    await b.close();
  }
  if (frames.length === 0) throw new Error("no frame drawn");
  // the times from the clip's first frame; each frame a file of its own
  const t0 = frames[0].t;
  const list = frames.map((f, i) => {
    const file = `frames/${String(i + 1).padStart(4, "0")}.jpg`;
    writeFileSync(join(dir, file), Buffer.from(f.data, "base64"));
    return { file, ms: Math.round(f.t - t0) };
  });
  const stepMs = steps.map((s) => Math.round(s - t0));
  // the frames' intervals while each step moves (its first 700 ms): what a person sees of its smoothness
  const moving = stepMs.map((s) => {
    const inside = list.filter((f) => f.ms >= s && f.ms <= s + STRIP_MS);
    const gaps = inside.slice(1).map((f, i) => f.ms - (inside[i]?.ms ?? f.ms));
    return {
      frames: inside.length,
      meanMs: gaps.length ? Math.round(gaps.reduce((a, g) => a + g, 0) / gaps.length) : null,
      maxMs: gaps.length ? Math.max(...gaps) : null,
    };
  });
  const check = checkClip(dir, list, stepMs);
  const recorded = {
    run: RUN,
    tree: tree().head,
    browser: b.product,
    headless: args.includes("--headless"),
    flags: CLIP_FLAGS.filter((f) => f.startsWith("--disable") || f.startsWith("--force")),
    webm: args.includes("--webm"),
    hold: HOLD,
  };
  writeFileSync(
    join(dir, "frames.json"),
    JSON.stringify(
      {
        theme,
        mode,
        clip: id,
        title: clip.title,
        window: clip.window,
        recorded,
        steps: stepMs,
        moving,
        check,
        frames: list,
      },
      null,
      1,
    ),
  );
  writeClipPages(dir, theme, mode, id, clip, list, stepMs);
  if (args.includes("--webm")) webm(dir, list);
  return { dir, frames: list.length, moving, check };
}

/** What a clip must hold: each step's first moments, the frames' runs, its end. */
const CHECK = { frames: 7, distinct: 3, runMs: 150, tailMs: 900 };

/** Judges a clip from its frames (by bytes: two alike are one picture): each step's frames over its first 700 ms, how
 *  many differ, whether it ends changed; each step's median interval over its first 300 ms; the longest run of
 *  identical frames; the time from the last step to the last frame. */
function checkClip(dir, list, stepMs) {
  const hash = list.map((f) =>
    createHash("sha1")
      .update(readFileSync(join(dir, f.file)))
      .digest("hex"),
  );
  const steps = stepMs.map((s) => {
    const inside = list.map((f, i) => ({ ...f, h: hash[i] })).filter((f) => f.ms >= s && f.ms <= s + STRIP_MS);
    const before = hash[list.findLastIndex((f) => f.ms < s)];
    const early = inside.filter((f) => f.ms <= s + 300).map((f) => f.ms);
    const gaps = early
      .slice(1)
      .map((m, i) => m - (early[i] ?? m))
      .sort((a, b) => a - b);
    return {
      frames: inside.length,
      distinct: new Set(inside.map((f) => f.h)).size,
      changed: inside.length > 0 && before !== undefined && inside[inside.length - 1]?.h !== before,
      medianMs: gaps.length ? (gaps[Math.floor((gaps.length - 1) / 2)] ?? null) : null,
    };
  });
  // the longest run of identical frames inside a step's motion (its first 700 ms) that the motion then goes on from: a
  // frozen capture. A page at rest draws one frame until the next change (a headless browser's unthrottled clock, over
  // and over), which is no freeze
  let run = { ms: 0, frames: 1 };
  const moving = (ms) => stepMs.some((s) => ms >= s && ms <= s + STRIP_MS);
  for (let i = 0; i < list.length;) {
    let j = i;
    while (j + 1 < list.length && hash[j + 1] === hash[i] && moving(list[j + 1]?.ms ?? 0)) j++;
    const ms = (list[j]?.ms ?? 0) - (list[i]?.ms ?? 0);
    const resumed = j + 1 < list.length && moving(list[j + 1]?.ms ?? 0);
    if (j > i && moving(list[i]?.ms ?? 0) && resumed && ms > run.ms) run = { ms, frames: j - i + 1 };
    i = j + 1;
  }
  const tailMs = (list[list.length - 1]?.ms ?? 0) - (stepMs[stepMs.length - 1] ?? 0);
  const ok =
    steps.every((st) => st.frames >= CHECK.frames && st.distinct >= CHECK.distinct && st.changed) &&
    run.ms <= CHECK.runMs &&
    tailMs >= CHECK.tailMs;
  return { ok, steps, run, tailMs, lastMs: list[list.length - 1]?.ms ?? 0 };
}

/** A clip's strip (each step's first moments, a row each) and its flipbook (every frame at its own time). */
function writeClipPages(dir, theme, mode, id, clip, list, stepMs) {
  const v = WINDOWS[clip.window];
  const crop = clip.crop ?? { x: 0, y: 0, w: v.width, h: v.height };
  // each frame shown at this width, cropped: the whole frame scaled, offset to the crop
  const w = clip.crop ? 320 : 280;
  const k = w / crop.w;
  const frame = (f) =>
    `<span style="display:block;position:relative;overflow:hidden;width:${w}px;height:${Math.round(crop.h * k)}px;outline:1px solid #333"><img src="${f.file}" alt="" style="position:absolute;max-width:none;width:${Math.round(v.width * k)}px;left:${-Math.round(crop.x * k)}px;top:${-Math.round(crop.y * k)}px"></span>`;
  const rows = stepMs
    .map((s, n) => {
      const inside = list.filter((f) => f.ms >= s && f.ms <= s + STRIP_MS);
      const before = list.filter((f) => f.ms < s).pop();
      const pick = [];
      if (before) pick.push(before);
      for (let i = 0; i < STRIP_FRAMES - 1 && inside.length; i++)
        pick.push(inside[Math.round((i * (inside.length - 1)) / Math.max(1, STRIP_FRAMES - 2))]);
      const unique = [...new Set(pick)];
      const figs = unique
        .map((f) => `<figure>${frame(f)}<figcaption>${f.ms < s ? "before" : `+${f.ms - s} ms`}</figcaption></figure>`)
        .join("");
      return `<h2>${n + 1}. ${esc(clip.steps[n]?.label ?? "")}</h2><div class="strip">${figs}</div>`;
    })
    .join("");
  const head = `${esc(themeName(theme))}, ${esc(mode)}: ${esc(clip.title)}`;
  writeFileSync(
    join(dir, "strip.html"),
    `<!doctype html><meta charset="utf-8"><title>${head}</title>${STYLE}<h1>${head}</h1><p>Each step's frames over its first ${STRIP_MS} ms (the frame before it first), timed from the step.</p>${rows}`,
  );
  const frames = JSON.stringify(list);
  writeFileSync(
    join(dir, "flipbook.html"),
    `<!doctype html><meta charset="utf-8"><title>${head}</title>${STYLE}<h1>${head}</h1>
<p><button id="play">Pause</button> <button id="step">Next frame</button> <input id="at" type="range" min="0" value="0" style="width:480px"> <span id="info"></span></p>
<img id="frame" alt="" style="max-width:100%;outline:1px solid #333">
<script>
const FRAMES = ${frames};
const img = document.getElementById("frame"), at = document.getElementById("at"), info = document.getElementById("info");
at.max = String(FRAMES.length - 1);
for (const f of FRAMES) new Image().src = f.file;
let i = 0, playing = true, timer = 0;
function show(n) { i = n; img.src = FRAMES[i].file; at.value = String(i); info.textContent = (i + 1) + " / " + FRAMES.length + " · " + FRAMES[i].ms + " ms"; }
function next() { const n = (i + 1) % FRAMES.length; const wait = n === 0 ? 800 : FRAMES[n].ms - FRAMES[i].ms; show(n); if (playing) timer = setTimeout(next, Math.max(0, wait)); }
document.getElementById("play").onclick = (e) => { playing = !playing; e.target.textContent = playing ? "Pause" : "Play"; clearTimeout(timer); if (playing) next(); };
document.getElementById("step").onclick = () => { playing = false; clearTimeout(timer); document.getElementById("play").textContent = "Play"; show((i + 1) % FRAMES.length); };
at.oninput = () => { playing = false; clearTimeout(timer); document.getElementById("play").textContent = "Play"; show(Number(at.value)); };
show(0); timer = setTimeout(next, 400);
</script>`,
  );
}

/** The clip as WebM (VP9), each frame held for its own time, by FFmpeg where it is installed. */
function webm(dir, list) {
  const have = spawnSync("ffmpeg", ["-version"], { stdio: "ignore" });
  if (have.status !== 0) {
    console.warn("compare: no FFmpeg on the PATH: no WebM");
    return;
  }
  const lines = list.flatMap((f, i) => [
    `file '${f.file}'`,
    `duration ${(((list[i + 1]?.ms ?? f.ms + 500) - f.ms) / 1000).toFixed(3)}`,
  ]);
  lines.push(`file '${list[list.length - 1]?.file ?? ""}'`);
  writeFileSync(join(dir, "frames.txt"), lines.join("\n") + "\n");
  const r = spawnSync(
    "ffmpeg",
    [
      "-y",
      "-loglevel",
      "error",
      "-f",
      "concat",
      "-safe",
      "0",
      "-i",
      "frames.txt",
      "-fps_mode",
      "vfr",
      "-c:v",
      "libvpx-vp9",
      "-b:v",
      "0",
      "-crf",
      "34",
      "-pix_fmt",
      "yuv420p",
      "clip.webm",
    ],
    { cwd: dir, stdio: "inherit" },
  );
  if (r.status !== 0) console.warn(`compare: FFmpeg ended ${r.status} for ${dir}`);
}

// — the briefs and the index —

function briefs() {
  const dir = opt("--briefs");
  const found = {};
  if (!dir) return found;
  mkdirSync(join(OUT, "briefs"), { recursive: true });
  for (const t of themes) {
    const src = join(dir, `${t}.md`);
    if (!existsSync(src)) continue;
    const text = readFileSync(src, "utf8");
    copyFileSync(src, join(OUT, "briefs", `${t}.md`));
    writeFileSync(
      join(OUT, "briefs", `${t}.html`),
      `<!doctype html><meta charset="utf-8"><title>${esc(themeName(t))}: the brief</title>${STYLE}<pre style="white-space:pre-wrap;font:13px/1.55 ui-monospace,monospace;max-width:120ch">${esc(text)}</pre>`,
    );
    found[t] = `briefs/${t}.html`;
  }
  return found;
}

/** The tree this runs in: its commit, and how many of its page's sources (the app's, the UI packages') are uncommitted. */
function tree() {
  const git = (...a) => spawnSync("git", a, { cwd: APP, encoding: "utf8" });
  const head = (git("rev-parse", "--short=9", "HEAD").stdout ?? "").trim();
  const changed = (git("status", "--porcelain", "--", ".", "../../../shared/libs/ui").stdout ?? "").trim();
  return { head: head === "" ? null : head, changed: changed === "" ? 0 : changed.split("\n").length };
}

/** The folder's record of how it was made (`made.json`, kept across runs): the tree that last wrote it, where the shots
 *  came from and at which tree, the notes. `update`'s fields replace the record's. */
function madeRecord(update = {}) {
  const file = join(OUT, "made.json");
  const was = existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : {};
  const now = { ...was, ...update };
  writeFileSync(file, JSON.stringify(now, null, 1));
  return now;
}

/** The clips the folder holds, each its `frames.json`, judged again from its frames. */
function heldClips() {
  const base = join(OUT, "clips");
  const out = [];
  if (!existsSync(base)) return out;
  for (const t of readdirSync(base))
    for (const c of readdirSync(join(base, t))) {
      const file = join(base, t, c, "frames.json");
      if (!existsSync(file)) continue;
      const d = JSON.parse(readFileSync(file, "utf8"));
      // judged again from its frames, by this check as it is now
      d.check = checkClip(join(base, t, c), d.frames, d.steps);
      d.rel = `clips/${t}/${c}`;
      out.push(d);
    }
  return out;
}

/** The least and the most of some numbers, as words ("12–31", "12"), or a dash where there are none. */
function range(xs) {
  const v = xs.filter((x) => typeof x === "number");
  if (v.length === 0) return "–";
  const lo = Math.min(...v);
  const hi = Math.max(...v);
  return lo === hi ? `${lo}` : `${lo}–${hi}`;
}

/** How the set was made, a line each: the tree, the shots' source, the clips' browser and its flags, what the check
 *  found, and the notes. */
function method(made, clips) {
  const lines = [
    `The index: written at ${made.tree ? `<code>${esc(made.tree.head ?? "no commit")}</code>${made.tree.changed ? `, with ${made.tree.changed} uncommitted file(s) in the app and the UI packages` : ""}` : "not said"}.`,
  ];
  if (made.shots)
    lines.push(
      `The shots: the shot matrix's, the page held still (the demo core's <code>still=1</code>, reduced motion) — ${esc(made.shots.from)}${made.shots.tree ? `, taken at ${esc(made.shots.tree)}` : ""}; montages made ${esc(made.shots.at)} UTC.`,
    );
  // the clips, by how they were recorded
  const setups = new Map();
  for (const c of clips) {
    const key = JSON.stringify(c.recorded ?? null);
    setups.set(key, [...(setups.get(key) ?? []), c]);
  }
  for (const [key, group] of setups) {
    const r = JSON.parse(key);
    if (r === null) {
      lines.push(`${group.length} clip(s) recorded before the clips said how.`);
      continue;
    }
    const soft = r.flags.includes("--disable-gpu-compositing");
    const awake = r.flags.includes("--disable-backgrounding-occluded-windows");
    lines.push(
      `The clips (${group.length}, ${esc(r.run)} UTC${r.tree ? `, at <code>${esc(r.tree)}</code>` : ""}): ${r.headless ? "a headless" : "a headed"} Chrome${r.browser ? ` (${esc(r.browser)})` : ""} with <code>${r.flags.map(esc).join(" ")}</code>${soft ? " — composited in software: the GPU's frame clock falls to 10 Hz where the display is off, which would time every clip wrong" : ""}${awake ? `${soft ? "," : " —"} and drawn though Windows takes the window for covered (with the display off it draws no frame at all)` : ""}; every frame its screencast drew, timed; no reduced motion, no still page; each step held ${r.hold} ms${r.webm ? "; WebM by FFmpeg, run as a program of its own" : ""}.`,
    );
  }
  if (clips.length) {
    const failed = clips.filter((c) => !c.check.ok);
    const longest = clips.reduce((a, c) => (c.check.run.ms > a.check.run.ms ? c : a));
    const steps = clips.flatMap((c) => c.check.steps.map((st, i) => ({ c, st, i })));
    // a step whose first 300 ms holds frames far apart changed in a frame or two (an instant change): reported, not
    // taken for a rate
    const moving = steps.filter((x) => x.st.medianMs !== null && x.st.medianMs < 60);
    const instant = steps.filter((x) => !moving.includes(x));
    const byStep = new Map();
    for (const x of instant) {
      const label = `${CLIPS[x.c.clip]?.title ?? x.c.clip}: ${CLIPS[x.c.clip]?.steps[x.i]?.label ?? `step ${x.i + 1}`}`;
      byStep.set(label, (byStep.get(label) ?? 0) + 1);
    }
    const desk = moving.filter((x) => x.c.window === "desk").map((x) => Math.round(x.st.medianMs));
    const phone = moving.filter((x) => x.c.window === "phone").map((x) => Math.round(x.st.medianMs));
    lines.push(
      `The clips, checked from their frames: ${clips.length - failed.length} of ${clips.length} pass${failed.length ? ` (${failed.map((c) => esc(`${c.theme} ${c.clip} ${c.mode}`)).join(", ")} fail: retake them)` : ""} — every step's first ${STRIP_MS} ms holds ${CHECK.frames} frames or more and ${CHECK.distinct} different ones or more, and ends changed from the frame before it; no run of identical frames over ${CHECK.runMs} ms that a step's motion goes on from (the longest ${longest.check.run.ms} ms, ${longest.check.run.frames} frames); every clip to its end (its last frame at ${range(clips.map((c) => Math.round(c.check.lastMs / 10) / 100))} s, ${Math.min(...clips.map((c) => c.check.tailMs))} ms or more after its last step). While a step moves its frames come every ${range(desk)} ms on a desktop and ${range(phone)} ms on a phone (each step's median over its first 300 ms).${byStep.size ? ` Moved in a frame or two, with no motion of its own to see: ${[...byStep].map(([l, n]) => `${esc(l)} (${n} of its clips)`).join("; ")}.` : ""}`,
    );
  }
  for (const n of made.notes ?? []) lines.push(esc(n));
  return `<h2>How it was made</h2><ul>${lines.map((l) => `<li>${l}</li>`).join("")}</ul>`;
}

/** The index, from what the folder holds: the montages there, every clip there, the briefs there. */
function index(made) {
  const clips = heldClips();
  const mont = KEY.filter((k) => existsSync(join(OUT, "montages", `${k.id}.html`)))
    .map((k) => `<li><a href="montages/${k.id}.html">${esc(k.title)}</a> · <a href="montages/${k.id}.png">PNG</a></li>`)
    .join("");
  const clipRows = Object.entries(CLIPS)
    .map(([id, c]) => {
      const cells = themes
        .map((t) => {
          const mine = clips.filter((r) => r.theme === t && r.clip === id).sort((a, b) => a.mode.localeCompare(b.mode));
          if (mine.length === 0) return "<td class=note>not recorded</td>";
          return `<td>${mine
            .map((r) => {
              const stats = r.moving
                .map((m) => (m.meanMs === null ? "–" : `${m.frames} frames, ${m.meanMs}/${m.maxMs} ms`))
                .join("; ");
              const hasWebm = existsSync(join(OUT, r.rel, "clip.webm"));
              return `${esc(r.mode)}: <a href="${r.rel}/strip.png">strip</a> · <a href="${r.rel}/flipbook.html">flipbook</a>${hasWebm ? ` · <a href="${r.rel}/clip.webm">WebM</a>` : ""}${r.check.ok ? "" : " · <strong>its check failed</strong>"}<br><span class=note>${esc(stats)}</span>`;
            })
            .join("<br>")}</td>`;
        })
        .join("");
      return `<tr><td>${esc(c.title)}</td>${cells}</tr>`;
    })
    .join("");
  const themeHead = themes.map((t) => `<th>${esc(themeName(t))}</th>`).join("");
  const briefList = themes
    .filter((t) => existsSync(join(OUT, "briefs", `${t}.html`)))
    .map((t) => `<li><a href="briefs/${t}.html">${esc(themeName(t))}</a></li>`)
    .join("");
  writeFileSync(
    join(OUT, "index.html"),
    `<!doctype html><meta charset="utf-8"><title>The themes compared</title>${STYLE}<h1>The themes compared</h1>` +
      `<p>${themes.map((t) => esc(themeName(t))).join(", ")}: the index written ${esc(RUN)} UTC.</p>` +
      method(made, clips) +
      `<h2>The key screens</h2>${mont ? `<ul>${mont}</ul>` : "<p>No montages.</p>"}` +
      `<h2>Motion</h2>${clips.length ? `<p>Each step's frames: their count over its first ${STRIP_MS} ms, then their mean and longest interval.</p><table><tr><th></th>${themeHead}</tr>${clipRows}</table>` : "<p>No clips recorded (<code>--clips</code>).</p>"}` +
      `<h2>The briefs</h2>${briefList ? `<ul>${briefList}</ul>` : "<p>No briefs given (<code>--briefs DIR</code>).</p>"}`,
  );
  console.log(`compare: ${join(OUT, "index.html")}`);
}

// — the run —
//
// With none of `--take`, `--shots` or `--clips`, the index is rewritten from what the folder holds (after a note, or a
// retake elsewhere).

mkdirSync(OUT, { recursive: true });
const pages = [];
const root = args.includes("--take") ? take() : opt("--shots");
const notes = args.flatMap((a, i) => (a === "--note" && args[i + 1] !== undefined ? [args[i + 1]] : []));
let made = madeRecord({ tree: tree(), ...(notes.length ? { notes } : {}) });
if (root) {
  const dir = machineDir(resolve(root));
  pages.push(...montages(dir));
  // where the shots came from, and the commits they were taken at (a theme each where they differ)
  const taken = themes.map((t) => [t, shotsTaken(dir, t)]);
  const one = taken.every(([, w]) => w === taken[0]?.[1]);
  made = madeRecord({
    shots: {
      from: args.includes("--take")
        ? "taken here for these screens at 1440 under a mouse and 390 under a finger, a baseline of its own (matrix/)"
        : `read from ${resolve(root)}, each theme's ${from === "baseline" ? "baseline" : "newest run holding every key screen"}`,
      tree: args.includes("--take")
        ? tree().head
        : one
          ? (taken[0]?.[1] ?? "")
          : taken.map(([t, w]) => `${themeName(t)}: ${w}`).join("; "),
      at: RUN,
    },
  });
}
if (args.includes("--clips")) {
  const only = opt("--only-clips") ? new Set(list("--only-clips", "")) : null;
  const app = await appServer();
  try {
    for (const t of themes)
      for (const [id, clip] of Object.entries(CLIPS)) {
        if (only && !only.has(id)) continue;
        for (const mode of ["dark", "light"]) {
          try {
            const r = await recordClip(app.url, t, mode, id, clip);
            pages.push(`clips/${t}/${id}-${mode}/strip.html`);
            console.log(
              `compare: ${t} ${id} ${mode}: ${r.frames} frames${r.check.ok ? "" : ": its check failed (retake it)"}`,
            );
          } catch (e) {
            console.warn(`compare: ${t} ${id} ${mode}: ${String(e.message ?? e).split("\n")[0]}`);
          }
        }
      }
  } finally {
    app.stop();
  }
}
await renderPages(pages);
briefs();
index(made);
