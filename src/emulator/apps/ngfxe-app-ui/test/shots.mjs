// SPDX-License-Identifier: MPL-2.0
// The web app's screenshots for design reviews (a change's before and after): headless Chrome over the DevTools
// Protocol (tools/browser/cdp.mjs), the app served from a web build by this script's own static server (with the
// build's headers: tools/browser/site-headers.mjs), each scene in the dark and light themes, a PNG each in --out.
// Nothing is asserted: a scene that cannot be reached (no die given) is skipped and reported.
//
//   node test/shots.mjs --dir DIST|--url URL --out DIR [--die FILE] [--die2 FILE] [--steps N] [--scenes a,b,...]
//
// DIST is `cargo xtask web --out DIST`'s folder (the app in its `app/`), or URL an app already served (`npm run dev`'s:
// the demo core's scenes). --die is a die (the RH-20 04.08 die: a JPEG photo), --die2 a second (a 6610i's: the build's
// PNG of its TIFF). Shots of a running phone show the emulated firmware's screen: emulator output, kept outside the
// repository. `--theme ID,…` runs the scenes again in those themes after the default, into `theme-<id>/`, on a build
// that carries them (`--themes all`, or `NGFXE_UI_THEMES=all` for the dev server).
//
// `--stage NAME` sets the stage: `minimal` or `dynamic` (Screen light) app-wide before the page loads; `lights` (Phone
// lights) as each model's own choice (the demo's models before the load, a die's model once listed), where the face has
// signalling lights (the demo's face only under `--lights ring|strobe|fade|steady`). Without it a phone shows the
// theme's default. `--headful` runs a visible window, at the display's frame clock.
//
// The scenes, many with a line of facts each:
// - `launcher-demo`, `model-demo`, `stage-demo`, `layout-demo`: Home, a model's page with the new-phone dialog, the
//   stage and the layout on the demo core;
// - `create`: the model's page, the new-phone dialog with a section changed, and a firmware build's end, on a desktop's
//   window and an iPhone's;
// - `launcher`, `phone`, `phone-drawn`, `generic`, `phone2` (--die2), `phone-mobile` (390 × 844 at 3 dppx): Home with
//   the dies and their phones at the idle screen, photo and drawn;
// - `dialog-keymap`, `palette`; `layout` (`--brief`: the default view and the rail), `statusbar` (`--widths A,B,…`);
// - `stage`, `stage2`, `stage-drawn`, `stage-light`: the stage's settings, a call ringing, the light timing out, the
//   phone switched off by its power key;
// - `lists`, `package`, `package-installer` (`--installer FILE`): a model's flash images in each state and the
//   own-firmware build;
// - `stop`: Stop's dialog in each state, and after *Stop and delete this phone instance*;
// - `developer`, `dither-kinds` (`--amounts A,B`), `dither-strip`: the dither kinds and their banding measure;
// - `pace` (`--rounds N`, `--seconds S`, `--slices N`): the two stages measured in turn;
// - `panel` (`--views V,…`), `panel2` (--die2): the View menus and views side by side;
// - `phones` (`--devices ID,…`, `--orient portrait|landscape`, `--standalone`): phone and tablet windows with touch and
//   safe areas, iOS Safari's offer, the menus by finger, a pinch-zoom, a turn, the immersive view;
// - `resize` (`--dppx`): a desktop window dragged and a phone turned, every composited frame judged;
// - `fill`, `size`, `fits` (`--generic`, `--bars ios|safari`, `--immersive`): how the phone fills its stage, the size
//   control, the phone at Fit on phone windows;
// - `bar`: the top bar at many widths with zero to two badges; `logs`: the Logs section, Developer lines off and on;
// - `drawn-quiet`: the drawn phone's edge left without colour by a click, the keyboard's focus ring shown.
import { createServer } from "node:http";
import { mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { extname, isAbsolute, join, normalize, relative, resolve, sep } from "node:path";
import { deflateSync, inflateSync } from "node:zlib";

import { launch, openPage, sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { siteHeaders } from "../../../../../tools/browser/site-headers.mjs";
import { cropOf, decodePng, encodePng, lineOf, meanOf, meanShift, runsOf } from "../src/model/screen/banding.ts";
import {
  altShift,
  answerStop,
  askStop,
  choose,
  chooseSkin,
  clickSettled,
  closeView,
  configure,
  create,
  newPhoneDialog,
  reveal,
  ensurePhone,
  imageStartTaken,
  KEYS,
  menuSection,
  modelView,
  openView,
  powerOn,
  saveConfig,
  stageFacts,
  stopDialog,
  tickView,
  toModel,
  pressTaken,
} from "./drive.mjs";

const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : dflt;
};
const dir = opt("--dir");
// an app served already (a dev server's address: `npm run dev`'s), instead of --dir's build
const served = opt("--url");
let out = opt("--out");
const die = opt("--die");
const die2 = opt("--die2");
const steps = Number(opt("--steps", "300000000"));
const only = opt("--scenes")?.split(",") ?? null;
const themes = (opt("--themes") ?? "dark,light").split(",");
// the UI themes besides the default (`--theme`), and the one a run is in: kept for the page as its menu keeps it
const uiThemes = [
  "default",
  ...(opt("--theme")
    ?.split(",")
    .filter((t) => t !== "default") ?? []),
];
let uiTheme = "default";
const stagePreset = opt("--stage");
if (stagePreset !== undefined && !["minimal", "dynamic", "lights"].includes(stagePreset))
  throw new Error(`--stage ${stagePreset}: not a stage (minimal, dynamic or lights)`);
/** The demo core's models (its Demo phone's and its Everyday phone's). */
const DEMO_PRODUCTS = ["AB-12", "CD-34"];
/** `--lights SCRIPT`: every demo page's face with signalling lights, run by the demo core's script (`?lights=`,
 *  `src/core/mockLights.ts`); without it the demo's face has only its display and keypad lights, so Phone lights is not
 *  offered on it. */
const demoLights = opt("--lights");
if (demoLights !== undefined && !["ring", "strobe", "fade", "steady"].includes(demoLights))
  throw new Error(`--lights ${demoLights}: not a script of the demo's lights (ring, strobe, fade or steady)`);
/** A page's address with `--lights` on it where it is the demo core's. */
const withLights = (at) =>
  demoLights !== undefined && at.includes("core=demo") ? `${at}&lights=${encodeURIComponent(demoLights)}` : at;
/** What a page keeps of `--stage` before it loads: `minimal` and `dynamic` app-wide; `lights` as each demo model's own
 *  choice (`ngfxe.stage.model.<product>`), the only way to Phone lights since the app-wide setting holds only Minimal
 *  and Screen light; a die's model is set once the page lists it (`seedLights`). */
const stagePrefs = () =>
  stagePreset === undefined
    ? {}
    : stagePreset === "lights"
      ? Object.fromEntries(DEMO_PRODUCTS.map((m) => [`ngfxe.stage.model.${m}`, "lights"]))
      : { "ngfxe.stage": stagePreset };

/** Under `--stage lights`, each model the page lists (its flash images' and phones') given Phone lights as its own
 *  choice before a phone of it starts; a die's model is known only once the die is imported (the app reads the choice
 *  as a phone starts). */
async function seedLights(p, s) {
  if (stagePreset !== "lights") return;
  const products = [...new Set([...s.firmwareImages, ...s.phones].map((x) => x.product).filter((x) => !!x))];
  await p.eval(
    `(() => { for (const m of ${JSON.stringify(products)}) localStorage.setItem("ngfxe.stage.model." + m, "lights"); return true; })()`,
  );
}
// a visible window: the frame clock at the display's rate (headless Chrome's unlimited one runs a compositor animation
// at thousands of frames a second, inflating the page's main-thread measures)
const headful = args.includes("--headful");
const browser = (extra) =>
  launch({
    headless: !headful,
    unthrottled: !headful,
    args: [...extra, ...(headful ? ["--window-size=1460,1000", "--window-position=0,0"] : [])],
  });
if ((!dir && !served) || !out) {
  console.error(
    "usage: node test/shots.mjs --dir DIST|--url URL --out DIR [--die FILE] [--die2 FILE] [--steps N] [--scenes ...]",
  );
  process.exit(2);
}
mkdirSync(out, { recursive: true });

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
  // the built-in skins' pictures, lossless WebP cutouts
  ".webp": "image/webp",
  ".woff2": "font/woff2",
  ".ini": "text/plain; charset=utf-8",
};

/** The build's files over HTTP on a loopback port (a secure context: OPFS and workers as under `npm run preview`, its
 *  headers too). */
async function serve(root) {
  const base = resolve(root);
  const headersFor = siteHeaders(base);
  // the environment's file a scene gives the app in place of the build's (`state.env`; null: the build's)
  const state = { env: null };
  const server = createServer((req, res) => {
    const path = decodeURIComponent(new URL(req.url, "http://x").pathname);
    if (state.env !== null && path === "/app/env.json") {
      res.writeHead(200, { ...headersFor(path), "Content-Type": "application/json", "Cache-Control": "no-store" });
      res.end(JSON.stringify(state.env));
      return;
    }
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
  return { url: `http://127.0.0.1:${server.address().port}/app/`, close: () => server.close(), state };
}

/** A window's metrics as the DevTools take them (its safe areas and display mode apart). */
function metricsOf(viewport) {
  const m = { ...viewport };
  delete m.safe;
  delete m.standalone;
  delete m.ua;
  return m;
}

/** A fresh browser with the app at `at`, the theme chosen before its scripts run (`kept`: more of what the browser
 *  keeps for the page, such as the stage's light and the developer options). */
async function page(at, theme, viewport, kept = {}) {
  const b = await browser(["--mute-audio", "--hide-scrollbars"]);
  const errors = [];
  const p = await openPage(b.cdp, "about:blank", (l) => {
    if (l.startsWith("exception") || l.startsWith("console.error")) errors.push(l);
  });
  const prefs = {
    "ngfxe.mode": theme,
    "ngfxe.ui-theme": uiTheme,
    ...stagePrefs(),
    ...kept,
  };
  await p.send("Page.addScriptToEvaluateOnNewDocument", {
    source: `try { for (const [k, v] of Object.entries(${JSON.stringify(prefs)})) localStorage.setItem(k, v); } catch {}`,
  });
  const scheme = { name: "prefers-color-scheme", value: theme };
  // a home-screen app's window (`--standalone`, the phones' scene), where this Chrome can say so
  await p
    .send("Emulation.setEmulatedMedia", {
      features: [scheme, ...(viewport.standalone ? [{ name: "display-mode", value: "standalone" }] : [])],
    })
    .catch(() => p.send("Emulation.setEmulatedMedia", { features: [scheme] }));
  const safe = viewport.safe;
  // a phone's own browser where the window says which (`ua`: the phones' scene's iOS Safari)
  if (viewport.ua) await p.send("Emulation.setUserAgentOverride", { userAgent: viewport.ua });
  await p.send("Emulation.setDeviceMetricsOverride", metricsOf(viewport));
  // the safe areas a page laid under a phone's bars gets (the notch, the home bar), where this Chrome can say them
  if (safe) await p.send("Emulation.setSafeAreaInsetsOverride", { insets: safe }).catch(() => {});
  // the page has the keyboard, as a window in front has (a headless page says it has not, so the phone's typing glow
  // would never show)
  await p.send("Emulation.setFocusEmulationEnabled", { enabled: true });
  if (viewport.mobile) await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
  await p.send("Page.navigate", { url: withLights(at) });
  await until(
    async () => {
      const s = await p.state().catch(() => null);
      return s && s.phase !== "starting" && !s.model.scanning ? s : null;
    },
    60000,
    "the launcher",
  );
  return { b, p, errors };
}

async function shot(p, name) {
  await sleep(400);
  const { data } = await p.send("Page.captureScreenshot", { format: "png", captureBeyondViewport: false });
  const file = join(out, `${name}.png`);
  writeFileSync(file, Buffer.from(data, "base64"));
  // the stage's light as it was shot: its level, and each zone's colour with its share of the level as its
  // alpha; none on Minimal
  const light = await p
    .eval(
      `(() => {
        const layer = document.querySelector("[data-stage-light]");
        if (!layer || layer.style.opacity === "") return null;
        const v = { level: Number(layer.style.opacity) };
        const halo = layer.querySelector("[data-stage-halo]");
        for (const z of ["top", "bottom", "left", "right", "centre"]) v[z] = halo.style.getPropertyValue("--c-" + z);
        return v;
      })()`,
    )
    .catch(() => null);
  console.log(JSON.stringify({ shot: file, ...(light ? { light } : {}) }));
}

/** The first element matching `selector` whose text includes `text` (or whose aria-label is it), clicked. */
async function click(p, selector, text = "") {
  const r = await p.eval(`(() => {
    const el = [...document.querySelectorAll(${JSON.stringify(selector)})]
      .find((e) => e.textContent.includes(${JSON.stringify(text)}) || e.getAttribute("aria-label") === ${JSON.stringify(text)});
    if (!el) return null;
    el.scrollIntoView({ block: "center" });
    const b = el.getBoundingClientRect();
    return { x: b.left + b.width / 2, y: b.top + b.height / 2 };
  })()`);
  if (!r) throw new Error(`no ${selector} "${text}"`);
  await p.click(r.x, r.y);
}

/** The dies taken in (`--die`, `--die2`), listed — and, under `--stage lights`, their models given Phone lights. */
async function importDies(p) {
  const files = [die, die2].filter((f) => f);
  await p.setFiles("ngfxe_open", files);
  const s = await until(
    async () => {
      const s = await p.state();
      return s && !s.model.scanning && s.firmwareImages.filter((i) => i.why === null).length >= files.length ? s : null;
    },
    180000,
    "the dies in the list",
  );
  await seedLights(p, s);
  return s;
}

/** The firmware image of a die taken in, by its file's name (its key's last part), else the first that can run. */
function imageNamed(s, file) {
  const base = file.split(/[\\/]/).pop();
  const ok = s.firmwareImages.filter((i) => i.why === null);
  return ok.find((i) => i.key.split(/[\\/]/).pop() === base) ?? null;
}

/** The first die's firmware image (--die). */
function firstDie(s) {
  return imageNamed(s, die) ?? s.firmwareImages.find((i) => i.why === null);
}

/** The second die's firmware image (--die2). */
function secondDie(s) {
  return imageNamed(s, die2);
}

/** A die imported (`which`: the first or the second), made into a phone on its model's page (its flash image's Start;
 *  `look`: the new phone's look, such as `drawn:generic`, or a kind alone, `drawn:`, for its first look of that kind,
 *  so an older build is measured beside a newer one), started and run to its idle screen. */
async function bootToIdle(p, which = "first", look = null) {
  const s = await importDies(p);
  const image = which === "second" ? secondDie(s) : firstDie(s);
  if (!image) throw new Error(`the ${which} die is not among the firmware images`);
  await toModel(p, image.product);
  const at = await until(
    () =>
      p.eval(`(() => {
        const li = [...document.querySelectorAll("li[data-image]")].find((e) => e.dataset.image === ${JSON.stringify(image.key)});
        const b = li?.querySelector("button[data-start-new]");
        if (!b) return null;
        b.scrollIntoView({ block: "center" });
        const r = b.getBoundingClientRect();
        return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
      })()`),
    30000,
    "the firmware image's Start",
  );
  await p.click(at.x, at.y);
  await newPhoneDialog(p);
  if (look !== null) {
    await reveal(p, 'select[name="look"]');
    // the look: a select of the skin packages the phone fits, the drawn phone's by its value
    await p.eval(`(() => {
      const s = document.querySelector('select[name="look"]');
      const look = ${JSON.stringify(look)};
      s.value = look.endsWith(":") ? ([...s.options].find((o) => o.value.startsWith(look))?.value ?? look) : look;
      s.dispatchEvent(new Event("change", { bubbles: true }));
    })()`);
  }
  // the idle screen with its operator's name and bars: on the operator network
  const made = await create(p, null, { network: true });
  await powerOn(p, 1, made.name);
  await until(
    async () => {
      const st = await p.state();
      return st?.phone.steps >= steps ? st : null;
    },
    900000,
    `the phone past step ${steps}`,
  );
}

/** A key of the photo pressed through its hotspot with the mouse, held `ms`; the pointer then off the phone. */
async function pressOnPhoto(p, name, ms) {
  const r = await p.eval(`(() => {
    const el = document.querySelector('[data-phone-keys] svg [data-key="${name}"]');
    if (!el) return null;
    const b = el.getBoundingClientRect();
    return { x: b.left + b.width / 2, y: b.top + b.height / 2 };
  })()`);
  if (!r) throw new Error(`no ${name} on the photo`);
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: r.x, y: r.y });
  await p.send("Input.dispatchMouseEvent", { type: "mousePressed", x: r.x, y: r.y, button: "left", clickCount: 1 });
  await sleep(ms);
  await p.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: r.x, y: r.y, button: "left", clickCount: 1 });
  return r;
}

/** The pointer off the phone, the menu and the status bar (the stage's top right corner). */
async function pointerAway(p) {
  const at = await p.eval("({ x: window.innerWidth - 24, y: 84 })");
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
}

/** The stage's settings as the scenes name them (their files' and lines' names: the kept `minimal` and `dynamic`), by
 *  the menu's words. */
const STAGE_ITEMS = { Minimal: "Minimal", Dynamic: "Screen light" };

/** An item of the top bar's Settings menu (the theme, the accent, the stage): the first whose words hold `item`, a
 *  stage's by its scenes' name (`STAGE_ITEMS`: "Dynamic" is Screen light). */
async function themeMenu(p, item) {
  const r = await p.eval(`(() => {
    const el = [...document.querySelectorAll("button")].find((e) => e.getAttribute("aria-label") === "Settings");
    if (!el) return null;
    const b = el.getBoundingClientRect();
    return { x: b.left + b.width / 2, y: b.top + b.height / 2 };
  })()`);
  if (!r) throw new Error("no Settings menu");
  await p.click(r.x, r.y);
  await until(() => p.eval(`!!document.querySelector('[role="menuitemradio"]')`), 5000, "the Settings menu");
  await click(p, '[role="menuitemradio"]', STAGE_ITEMS[item] ?? item);
  await sleep(300);
}

/** The stage's light settled: Screen light follows the screen through a low-pass, so a moment for the picture, then
 *  until the light's level and colours have held for 800 ms (`ms` at most). */
async function settled(p, ms = 8000) {
  const read = () =>
    p.eval(
      `[...document.querySelectorAll("[data-stage-light], [data-stage-halo]")].map((e) => e.getAttribute("style") ?? "").join("|")`,
    );
  const end = Date.now() + ms;
  await sleep(700);
  let last = await read();
  let since = Date.now();
  while (Date.now() < end) {
    await sleep(200);
    const now = await read();
    if (now !== last) {
      last = now;
      since = Date.now();
    } else if (Date.now() - since >= 800) break;
  }
}

/** The demo core's phone with a photo (`src/core/mock.ts`: the test package of four views). */
const DEMO_PHONE = "dies/cd34-0200/r1/final.nor";

/** The page's address that powers the demo core's phone on, with the views `--views` names shown (none: its front). */
const demoUrl = (srv) => {
  const views = opt("--views");
  return `${srv.url}?core=demo&power=${encodeURIComponent(DEMO_PHONE)}${views ? `&views=${encodeURIComponent(views)}` : ""}`;
};
/** What a shot's name says of the views shown, where `--views` names them. */
const viewsTag = opt("--views") ? `-${opt("--views").split(",").length}views` : "";

// the desktop window: 1440 × 900 at 1 dppx, or `--viewport WxH[@DPPX]` (`1280x720@1.5` is a 1920 × 1080 window at 150
// %)
const viewport = /^(\d+)x(\d+)(?:@([\d.]+))?$/.exec(opt("--viewport") ?? "");
const DESK = viewport
  ? {
      width: Number(viewport[1]),
      height: Number(viewport[2]),
      deviceScaleFactor: Number(viewport[3] ?? 1),
      mobile: false,
    }
  : { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false };
/** What a shot's name says of the window, where it is not the usual one. */
const sized = viewport ? `-${opt("--viewport").replace("@", "at")}` : "";
const MOBILE = { width: 390, height: 844, deviceScaleFactor: 3, mobile: true };

const scenes = {
  async "launcher-demo"(srv, theme) {
    const { b, p } = await page(`${srv.url}?core=demo`, theme, DESK);
    try {
      await shot(p, `launcher-demo-${theme}`);
    } finally {
      await b.close();
    }
  },
  async "launcher-empty"(srv, theme) {
    const { b, p } = await page(srv.url, theme, DESK);
    try {
      await shot(p, `launcher-empty-${theme}`);
    } finally {
      await b.close();
    }
  },
  async launcher(srv, theme) {
    if (!die) return "no --die";
    const { b, p } = await page(srv.url, theme, DESK);
    try {
      await importDies(p);
      await shot(p, `launcher-${theme}`);
    } finally {
      await b.close();
    }
  },
  async "model-demo"(srv, theme) {
    const { b, p } = await page(`${srv.url}?core=demo`, theme, DESK);
    try {
      const has = await p.eval(`!!document.querySelector("button[data-product]")`);
      if (!has) return "no models' gallery in this app";
      await toModel(p, "AB-12");
      await sleep(600);
      await shot(p, `model-${theme}`);
      // the first row's one button: a registry image not here, its Start (its download in the row, then the new-phone
      // dialog)
      const first = await p.eval(
        `document.querySelector("li[data-image] button[data-start-new]")?.closest("li").dataset.image ?? null`,
      );
      await pressTaken(p, "li[data-image] button[data-start-new]", "", {
        what: "the first row's Start",
        taken: await imageStartTaken(p, first),
      });
      await newPhoneDialog(p);
      await shot(p, `new-phone-dialog-${theme}`);
      await click(p, '[data-new-phone] [data-config-section="network"] h3 button', "Network");
      await shot(p, `new-phone-${theme}`);
    } finally {
      await b.close();
    }
    return null;
  },
  async "dialog-keymap"(srv, theme) {
    const { b, p } = await page(`${srv.url}?core=demo`, theme, DESK);
    try {
      await click(p, "button", "Edit keyboard map…");
      await until(() => p.eval(`!!document.querySelector('[role="dialog"]')`), 10000, "the editor");
      await shot(p, `dialog-keymap-${theme}`);
    } finally {
      await b.close();
    }
  },
  async phone(srv, theme) {
    if (!die) return "no --die";
    const { b, p } = await page(srv.url, theme, DESK);
    try {
      await bootToIdle(p);
      await shot(p, `phone-${theme}`);
      const palette = await p.eval(`!!document.querySelector("[data-palette-hint]")`);
      if (palette) {
        await click(p, "[data-palette-hint]");
        await until(() => p.eval(`!!document.querySelector("[cmdk-root]")`), 10000, "the palette");
        await shot(p, `palette-${theme}`);
      }
    } finally {
      await b.close();
    }
  },
  async phone2(srv, theme) {
    if (!die2) return "no --die2";
    const { b, p } = await page(srv.url, theme, DESK);
    try {
      if (!secondDie(await importDies(p))) return "the second die is not among the firmware images";
      await bootToIdle(p, "second");
      await shot(p, `phone2-${theme}`);
    } finally {
      await b.close();
    }
    return null;
  },
  async "phone-drawn"(srv, theme) {
    if (!die) return "no --die";
    const { b, p } = await page(srv.url, theme, DESK);
    try {
      await bootToIdle(p, "first", "drawn:");
      await shot(p, `phone-drawn-${theme}`);
    } finally {
      await b.close();
    }
  },
  // the Generic phone of --die's model at its idle screen, on a desktop's window and an iPhone's (390 × 844 at 3 dppx,
  // touch): a design review's before and after, the same scene run on two builds
  async generic(srv, theme) {
    if (!die) return "no --die";
    const { b, p } = await page(srv.url, theme, DESK);
    try {
      await bootToIdle(p, "first", "drawn:");
      const s = await p.state();
      const model = (firstDie(s)?.model ?? "phone").replace(/^Nokia /, "").replace(/[^A-Za-z0-9]+/g, "-");
      await pointerAway(p);
      await shot(p, `generic-${model}-desktop-${theme}`);
      await p.send("Emulation.setDeviceMetricsOverride", metricsOf(MOBILE));
      await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 }).catch(() => {});
      await sleep(1500);
      await shot(p, `generic-${model}-iphone-${theme}`);
    } finally {
      await b.close();
    }
  },
  async stage(srv, theme) {
    if (!die) return "no --die";
    const { b, p } = await page(srv.url, theme, DESK);
    try {
      await bootToIdle(p);
      if (!(await p.eval(`!!document.querySelector("[data-stage-lights]")`))) return "no stage in this app";
      // Minimal, then Screen light: the rest of the scene is on Screen light, its light following the screen
      for (const preset of ["Minimal", "Dynamic"]) {
        await themeMenu(p, preset);
        // the screen lit: a volume key pressed on the photo (its volume display shows)
        await pressOnPhoto(p, "volup", 120);
        await pointerAway(p);
        await settled(p);
        await shot(p, `stage-${preset.toLowerCase()}-${theme}`);
      }
      // the phone's menu opened with the left soft key, and walked: other pictures, other light
      await tap(p, ENTER);
      await settled(p);
      await shot(p, `stage-menu-${theme}`);
      for (let i = 0; i < 3; i++) {
        await tap(p, DOWN);
        await sleep(300);
      }
      await settled(p);
      await shot(p, `stage-menu2-${theme}`);
      await pressOnPhoto(p, "end", 150);
      await pointerAway(p);
      // the side keys' affordance: the pointer over the phone, then on the rocker's upper half (its tooltip)
      const five = await p.eval(`(() => {
        const b = document.querySelector('[data-phone-keys] svg [data-key="5"]').getBoundingClientRect();
        return { x: b.left + b.width / 2, y: b.top + b.height / 2 };
      })()`);
      await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: five.x, y: five.y });
      await sleep(400);
      const up = await p.eval(`(() => {
        const b = document.querySelector('[data-phone-keys] svg [data-key="volup"]').getBoundingClientRect();
        return { x: b.left + b.width / 2, y: b.top + b.height / 2 };
      })()`);
      await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: up.x, y: up.y });
      await sleep(1000);
      await shot(p, `stage-sidekey-${theme}`);
      await pointerAway(p);
      // a call ringing: Phone › Incoming call…
      await click(p, '[role="menubar"] button', "Phone");
      await until(() => p.eval(`!!document.querySelector('[role="menuitem"]')`), 5000, "the Phone menu");
      await click(p, '[role="menuitem"]', "Incoming call");
      await until(() => p.eval(`!!document.querySelector('[role="dialog"]')`), 5000, "the call's dialog");
      await click(p, '[role="dialog"] button', "Call the phone");
      await until(async () => (await p.state())?.phone.call === "ringing", 60000, "the call ringing");
      await pointerAway(p);
      await settled(p);
      await shot(p, `stage-ringing-${theme}`);
      await pressOnPhoto(p, "end", 150);
      await pointerAway(p);
      // the screen's light timed out: the stage's light gone with it
      await until(async () => (await p.state())?.phone.display_light === 0, 120000, "the screen's light off");
      await settled(p);
      await shot(p, `stage-unlit-${theme}`);
      // the phone switched off by its power key held on the photo
      await pressOnPhoto(p, "power", 3500);
      await pointerAway(p);
      await until(async () => (await p.state())?.phone.powered === false, 60000, "the phone off");
      await settled(p);
      await shot(p, `stage-off-${theme}`);
    } finally {
      await b.close();
    }
    return null;
  },
  async stage2(srv, theme) {
    if (!die2) return "no --die2";
    const { b, p } = await page(srv.url, theme, DESK);
    try {
      if (!secondDie(await importDies(p))) return "the second die is not among the firmware images";
      await bootToIdle(p, "second");
      if (await p.eval(`!!document.querySelector('[data-phone-keys] svg [data-key="volup"]')`)) {
        await pressOnPhoto(p, "volup", 120);
      }
      await pointerAway(p);
      await settled(p);
      await shot(p, `stage2-${theme}`);
    } finally {
      await b.close();
    }
    return null;
  },
  async "stage-drawn"(srv, theme) {
    if (!die) return "no --die";
    const { b, p } = await page(srv.url, theme, DESK);
    try {
      await bootToIdle(p, "first", "drawn:");
      // the screen lit: the drawn volume key pressed
      const r = await p.eval(`(() => {
        const el = document.querySelector('[data-phone-keys] button[data-key="volup"]');
        if (!el) return null;
        const b = el.getBoundingClientRect();
        return { x: b.left + b.width / 2, y: b.top + b.height / 2 };
      })()`);
      if (r) await p.click(r.x, r.y);
      await pointerAway(p);
      await settled(p);
      await shot(p, `stage-drawn-${theme}`);
    } finally {
      await b.close();
    }
  },
  // the demo core's phone on the stage's two settings, then switched off: no die needed
  async "stage-demo"(srv, theme) {
    const { b, p } = await page(demoUrl(srv), theme, DESK);
    try {
      await until(async () => ((await p.state())?.phone.powered ? true : null), 60000, "the demo phone on");
      if (!(await p.eval(`!!document.querySelector("[data-stage-lights]")`))) return "no stage in this app";
      for (const preset of ["Minimal", "Dynamic"]) {
        await themeMenu(p, preset);
        await pointerAway(p);
        await settled(p);
        await shot(p, `stage-demo-${preset.toLowerCase()}${viewsTag}-${theme}`);
      }
      // switched off (Phone › Switch on or off): the light fades to the plain backdrop
      await click(p, '[role="menubar"] button', "Phone");
      await until(() => p.eval(`!!document.querySelector('[role="menuitem"]')`), 5000, "the Phone menu");
      await click(p, '[role="menuitem"]', "Switch on or off");
      await pointerAway(p);
      await until(async () => ((await p.state())?.phone.powered === false ? true : null), 20000, "the demo phone off");
      await settled(p);
      await shot(p, `stage-demo-off${viewsTag}-${theme}`);
    } finally {
      await b.close();
    }
    return null;
  },
  // the drawn phone quiet while it runs: after a click on a key, its body's outline and a few pixels outside it carry
  // no colour (no ring, no glow); with the keyboard's focus, an accent ring outside it
  async "drawn-quiet"(srv, theme) {
    const url = `${srv.url}?core=demo&power=${encodeURIComponent("dies/ab12-0100/r3/final.nor")}&look=drawn&scale=2`;
    const { b, p } = await page(url, theme, DESK, { "ngfxe.stage": "minimal" });
    try {
      await until(async () => ((await p.state())?.phone.powered ? true : null), 60000, "the demo phone on");
      // the colour on the body's left edge, its outline's pixel column and the ring's room outside it, at its middle
      const edge = async (name) => {
        await sleep(600);
        const { data } = await p.send("Page.captureScreenshot", { format: "png" });
        const bytes = Buffer.from(data, "base64");
        writeFileSync(join(out, `${name}.png`), bytes);
        const pic = decodePng(bytes, (z) => inflateSync(z));
        const at = await p.eval(`(() => {
          const b = document.querySelector("[data-drawn-body]").getBoundingClientRect();
          return { x: b.left * devicePixelRatio, y: (b.top + b.height / 2) * devicePixelRatio, h: b.height * devicePixelRatio };
        })()`);
        const chroma = (x0, x1) => {
          let most = 0;
          for (let y = Math.round(at.y - at.h / 8); y <= Math.round(at.y + at.h / 8); y++)
            for (let x = x0; x <= x1; x++) {
              const i = (y * pic.width + x) * 3;
              const c = [pic.rgb[i] ?? 0, pic.rgb[i + 1] ?? 0, pic.rgb[i + 2] ?? 0];
              most = Math.max(most, Math.max(...c) - Math.min(...c));
            }
          return most;
        };
        const x = Math.floor(at.x);
        return { outline: chroma(x - 1, x + 1), ring: chroma(x - 10, x - 2) };
      };
      const key = await p.eval(`(() => {
        const b = document.querySelector('[data-key="5"]').getBoundingClientRect();
        return { x: b.left + b.width / 2, y: b.top + b.height / 2 };
      })()`);
      await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: key.x, y: key.y });
      await p.send("Input.dispatchMouseEvent", {
        type: "mousePressed",
        x: key.x,
        y: key.y,
        button: "left",
        clickCount: 1,
      });
      await sleep(120);
      await p.send("Input.dispatchMouseEvent", {
        type: "mouseReleased",
        x: key.x,
        y: key.y,
        button: "left",
        clickCount: 1,
      });
      await pointerAway(p);
      const clicked = await edge(`drawn-quiet-clicked-${theme}`);
      // the keyboard's focus: a key typed, then the stage given the focus
      await p.key({ key: "Tab", code: "Tab", windowsVirtualKeyCode: 9 }, true);
      await p.key({ key: "Tab", code: "Tab", windowsVirtualKeyCode: 9 }, false);
      await p.eval(`document.querySelector("[data-phone-keys]").closest("[tabindex]").focus()`);
      const keys = await edge(`drawn-quiet-keyboard-${theme}`);
      console.log(JSON.stringify({ scene: "drawn-quiet", theme, clicked, keyboard: keys }));
      if (clicked.outline > 2 || clicked.ring > 2)
        throw new Error(`after a click the body's edge has colour: ${JSON.stringify(clicked)}`);
      if (keys.ring <= 2) throw new Error(`the keyboard's focus shows no ring: ${JSON.stringify(keys)}`);
    } finally {
      await b.close();
    }
    return null;
  },
  async "phone-mobile"(srv, theme) {
    const { b, p } = await page(`${srv.url}?core=mock`, theme, MOBILE);
    try {
      // the mock's firmware image made into a phone on its model's page, and started
      await powerOn(p, 1, null);
      await shot(p, `phone-mobile-${theme}`);
      console.log(JSON.stringify({ layout: `phone-mobile-${theme}`, ...(await layoutFacts(p)) }));
      // the menu as a sheet on a phone-sized window (from the controls at the stage's foot, its sections as tabs)
      const toggle = await p.eval(`!!document.querySelector('[data-menu-toggle="controls"]')`);
      if (toggle) {
        await click(p, '[data-menu-toggle="controls"]');
        await until(() => p.eval(`!!document.querySelector('[data-menu="sheet"]')`), 5000, "the menu's sheet");
        await sleep(600);
        await shot(p, `phone-mobile-menu-${theme}`);
      }
    } finally {
      await b.close();
    }
  },
};

/** The menu's section `id` opened: by its icon on the rail, or by its tab in a phone's sheet (`menuSection`). */
async function openSection(p, id) {
  await menuSection(p, id);
  await sleep(300);
}

/** The keyboard given back to the phone (a click on a header moved it to the menu): the stage focused. */
async function toPhone(p) {
  await p.eval(`document.querySelector("[data-phone-keys]").focus({ preventScroll: true })`);
  await sleep(150);
}

/** The menu's sections, in its order. */
const SECTION_IDS = ["actions", "config", "keyboard", "snapshots", "status", "logs"];

/** The layout, measured in the page: the menu's shape, width and open section, the phone's scale, box and centre, what
 *  stands on the stage (the phone alone), the status bar (`./drive.mjs`'s `stageFacts`), any sideways scroll, wrapping
 *  buttons in the open section (none should), and the stage the phone is on (`stage_setting`) with the model's own
 *  choice (`stage_choice`, null for none). */
async function layoutFacts(p) {
  const stage = await stageFacts(p);
  const facts = await layoutBoxes(p);
  const s = await p.state();
  const key = s?.phone?.key;
  const product = [...(s?.phones ?? []), ...(s?.firmwareImages ?? [])].find((x) => x.key === key)?.product ?? null;
  const choice = product
    ? await p.eval(`localStorage.getItem(${JSON.stringify(`ngfxe.stage.model.${product}`)})`)
    : null;
  return {
    ...facts,
    stage_setting: s?.stage ?? null,
    stage_choice: choice,
    things: stage.things,
    on_stage: stage.on_stage,
    corner: stage.corner,
    bar: stage.bar,
  };
}

function layoutBoxes(p) {
  return p.eval(`(() => {
    const box = (el) => {
      if (!el) return null;
      const r = el.getBoundingClientRect();
      return { x: Math.round(r.left), y: Math.round(r.top), w: Math.round(r.width), h: Math.round(r.height) };
    };
    const menu = document.querySelector("[data-menu]");
    const stage = document.querySelector("[data-phone-scroll]");
    const lines = (el) => {
      const tops = new Set();
      const walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
      for (let n = walk.nextNode(); n; n = walk.nextNode()) {
        if (n.textContent.trim() === "" || n.parentElement.closest(".sr-only")) continue;
        const r = document.createRange();
        r.selectNodeContents(n);
        for (const c of r.getClientRects()) tops.add(c.top);
      }
      // words of two sizes on one line stand a pixel or two apart: a line is 10 px or more below the last
      const sorted = [...tops].sort((x, y) => x - y);
      return sorted.filter((t, i) => i === 0 || t - sorted[i - 1] >= 10).length;
    };
    return {
      window: [window.innerWidth, window.innerHeight, window.devicePixelRatio],
      menu: menu ? { shape: menu.dataset.menu, ...box(menu.closest("aside, nav") ?? menu) } : null,
      section: document.querySelector("[data-section-body]")?.dataset.sectionBody ?? null,
      scale: window.__ngfxe.state().phone?.scale ?? null,
      phone: box(document.querySelector("[data-phone-keys]")),
      phone_centre: (() => {
        const r = document.querySelector("[data-phone-keys]").getBoundingClientRect();
        return [r.left + r.width / 2, r.top + r.height / 2];
      })(),
      stage: box(stage),
      scrolls: stage ? { x: stage.scrollWidth > stage.clientWidth, y: stage.scrollHeight > stage.clientHeight } : null,
      page_scrolls_x: document.documentElement.scrollWidth > window.innerWidth,
      wrapped: [...document.querySelectorAll('[data-menu="expanded"] [role="region"] button')]
        .filter((b) => lines(b) > 1)
        .map((b) => b.textContent.trim().slice(0, 60)),
    };
  })()`);
}

/** The layout's shots of a running phone: the default view (the menu expanded at the left, Actions open, the phone
 *  alone on the stage, its status in the window's bar); the install queue in the stage's corner; each other section
 *  open; Actions scrolled; every section closed; Keyboard with a key held; the menu collapsed to its rail, with and
 *  without a marked icon; the bar paused and at full speed. `tag` names the phone (`demo`, `6220`). `--brief`: the
 *  default view and the rail only. */
async function layoutShots(p, theme, tag) {
  const name = (what) => `layout-${tag}-${what}${sized}-${theme}`;
  const brief = args.includes("--brief");
  await toPhone(p);
  await pointerAway(p);
  await settled(p);
  await shot(p, name("default"));
  console.log(JSON.stringify({ layout: name("default"), ...(await layoutFacts(p)) }));
  if (brief) {
    // the panel collapsed at the rail's toggle: the rail alone (a window under 1024 px has it so already)
    if (!(await p.eval(`!!document.querySelector('[data-menu="expanded"]')`))) return;
    await click(p, '[data-menu="rail"] [data-menu-toggle]');
    await until(() => p.eval(`!document.querySelector('[data-menu="expanded"]')`), 5000, "the rail alone");
    await toPhone(p);
    await pointerAway(p);
    await settled(p);
    await shot(p, name("rail"));
    console.log(JSON.stringify({ layout: name("rail"), ...(await layoutFacts(p)) }));
    return;
  }
  // the install queue, where this core installs: in the stage's bottom right corner, the stage's only other thing
  if (await p.eval(`!!document.querySelector('[data-menu-group="install"]')`)) {
    await click(p, '[data-menu-group="install"] button', "Install queue");
    await until(() => p.eval(`!!document.querySelector("[data-install-panel]")`), 5000, "the install queue");
    await toPhone(p);
    await pointerAway(p);
    await shot(p, name("install-queue"));
    const queue = await p.eval(`(() => {
      const r = (s) => {
        const b = document.querySelector(s).getBoundingClientRect();
        return [b.left, b.top, b.width, b.height].map(Math.round);
      };
      return { queue: r("[data-install-panel]"), phone: r("[data-phone-keys]"), stage: r("[data-stage-area]") };
    })()`);
    console.log(JSON.stringify({ layout: name("install-queue"), ...queue }));
    await click(p, "[data-install-panel] button", "Close the install queue");
    await until(() => p.eval(`!document.querySelector("[data-install-panel]")`), 5000, "the install queue closed");
  }
  // Actions scrolled: its body cut by the next header — the well's shade over what is hidden, then its firm line
  const well = await p.eval(`(() => {
    const scroll = document.querySelector('[data-menu="expanded"] [data-menu-scroll]');
    if (!scroll) return null;
    scroll.scrollTop = Math.round((scroll.scrollHeight - scroll.clientHeight) / 2);
    const el = scroll.closest("[data-menu-well]");
    return { more_above: el.hasAttribute("data-more-above"), more_below: el.hasAttribute("data-more-below"),
      hidden: scroll.scrollHeight - scroll.clientHeight };
  })()`);
  if (well && well.hidden > 0) {
    await sleep(300);
    const cut = await p.eval(`(() => {
      const el = document.querySelector('[data-menu="expanded"] [data-menu-well]');
      return { more_above: el.hasAttribute("data-more-above"), more_below: el.hasAttribute("data-more-below") };
    })()`);
    await shot(p, name("actions-scrolled"));
    console.log(JSON.stringify({ layout: name("actions-scrolled"), hidden: well.hidden, ...cut }));
    await p.eval(`document.querySelector('[data-menu="expanded"] [data-menu-scroll]').scrollTop = 0`);
  }
  for (const id of SECTION_IDS.slice(1)) {
    await openSection(p, id);
    await pointerAway(p);
    await shot(p, name(id));
    const facts = await layoutFacts(p);
    console.log(JSON.stringify({ layout: name(id), scale: facts.scale, wrapped: facts.wrapped }));
  }
  // the panel hidden: the shown section's icon on the rail again — the rail alone beside the stage
  await click(p, '[data-menu="rail"] [data-section][aria-current="true"]');
  await until(() => p.eval(`!document.querySelector('[data-menu="expanded"]')`), 5000, "the panel hidden");
  await toPhone(p);
  await pointerAway(p);
  await shot(p, name("all-closed"));
  console.log(JSON.stringify({ layout: name("all-closed"), ...(await layoutFacts(p)) }));
  // the rail from there: its section's quiet mark while the panel is hidden
  console.log(
    JSON.stringify({
      layout: name("rail-mark"),
      marked: await p.eval(`document.querySelectorAll('[data-menu="rail"] [data-rail-mark]').length`),
    }),
  );
  await click(p, '[data-menu="rail"] [data-menu-toggle]');
  await until(() => p.eval(`!!document.querySelector('[data-menu="expanded"]')`), 5000, "the panel shown");
  // Keyboard, a key held: the left soft key's caps pressed
  await openSection(p, "keyboard");
  await toPhone(p);
  await p.key(ENTER, true);
  await sleep(500);
  await shot(p, name("keyboard-held"));
  await p.key(ENTER, false);
  await sleep(300);
  await pressBack(p);
  // the rail
  await openSection(p, "actions");
  await click(p, '[data-menu="rail"] [data-menu-toggle]');
  await until(() => p.eval(`!document.querySelector('[data-menu="expanded"]')`), 5000, "the rail alone");
  await toPhone(p);
  await pointerAway(p);
  await settled(p);
  await shot(p, name("rail"));
  console.log(JSON.stringify({ layout: name("rail"), ...(await layoutFacts(p)) }));
  // an icon of the rail under the pointer: its tooltip names its section
  const icon = await p.eval(`(() => {
    const b = document.querySelector('[data-menu="rail"] [data-section="keyboard"]').getBoundingClientRect();
    return { x: b.left + b.width / 2, y: b.top + b.height / 2 };
  })()`);
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: icon.x - 4, y: icon.y });
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: icon.x, y: icon.y });
  await until(() => p.eval(`!!document.querySelector('[data-slot="tooltip-content"]')`), 5000, "the rail's tooltip");
  await shot(p, name("rail-tooltip"));
  await pointerAway(p);
  // the status bar's states: paused, then full speed
  await altShift(p, KEYS.p);
  await until(async () => (await p.state())?.phone.paused === true, 10000, "the pause");
  await sleep(400);
  await shot(p, name("paused"));
  await altShift(p, KEYS.p);
  await until(async () => (await p.state())?.phone.paused === false, 10000, "the phone running again");
  await click(p, '[data-menu="rail"] [data-section="actions"]');
  await until(() => p.eval(`!!document.querySelector('[data-menu="expanded"]')`), 5000, "the menu expanded");
  const fullSpeed = () =>
    p.eval(`document.querySelector('[data-menu-group="emulator"] [role="radio"][aria-checked="false"]').click()`);
  await fullSpeed();
  await until(async () => (await p.state())?.phone.fast === true, 10000, "full speed");
  await sleep(1500);
  await toPhone(p);
  await pointerAway(p);
  await shot(p, name("fast"));
  await fullSpeed();
  await until(async () => (await p.state())?.phone.fast === false, 10000, "real time again");
}

/** The phone's red key (the map's F4): back to the idle screen after a key was held. */
async function pressBack(p) {
  await p.key(F4, true);
  await sleep(120);
  await p.key(F4, false);
  await sleep(300);
}

/** Sets the stage's light by hand (for the dither's measure): its level, every zone's colour and lift, the stage marked
 *  lit; while the machine is paused the stage reads and writes nothing, so it stays set. */
async function forceLight(p, level, colour, lift) {
  await p.eval(`(() => {
    const stage = document.querySelector("[data-stage-lights]");
    const layer = stage.querySelector("[data-stage-light]");
    layer.style.opacity = ${JSON.stringify(String(level))};
    const halo = layer.querySelector("[data-stage-halo]");
    for (const z of ["top", "bottom", "left", "right", "centre"]) {
      halo.style.setProperty("--c-" + z, ${JSON.stringify(colour)});
      halo.style.setProperty("--k-" + z, ${JSON.stringify(String(lift))});
    }
    stage.dataset.lit = "";
  })()`);
}

/** A screenshot as a picture (its PNG decoded). */
async function grab(p) {
  await sleep(350);
  const { data } = await p.send("Page.captureScreenshot", { format: "png", captureBeyondViewport: false });
  const bytes = Buffer.from(data, "base64");
  return { bytes, pic: decodePng(bytes, (z) => inflateSync(z)) };
}

// The dither, measured: the phone paused, each stage's gradients shot with the dither off and on (Screen light under a
// bright white light at 0.9 and a dim blue one at 0.22, set by hand; Minimal's floor shadow), and along lines across
// them the runs of one colour counted (`src/model/screen/banding.ts`) and the mean colours compared, off against on. A
// close crop of each, magnified with its levels stretched, is written beside the shots. `--tag NAME` names the build.
scenes.dither = async (srv, theme) => {
  const tag = `${opt("--tag", "dither")}${die ? "" : viewsTag}`;
  const { b, p } = await page(die ? srv.url : demoUrl(srv), theme, DESK);
  try {
    if (die) await bootToIdle(p);
    else await until(async () => ((await p.state())?.phone.powered ? true : null), 60000, "the demo phone on");
    // the stage's dither is laid a moment after the stage (`DITHER_AFTER_MS`): measured once it is there (the demo's
    // phone is on at once)
    await until(
      () => p.eval(`document.querySelector("[data-stage-lights]")?.hasAttribute("data-dithered") === true || null`),
      20000,
      "the stage's dither laid",
    );
    await altShift(p, KEYS.p);
    await until(async () => (await p.state())?.phone.paused === true, 10000, "the pause");
    const dpr = DESK.deviceScaleFactor;
    for (const [preset, lights] of [
      [
        "Dynamic",
        [
          ["bright", 0.9, "rgb(255 255 255 / 1)", 1],
          ["dim", 0.22, "rgb(64 96 255 / 1)", 2],
        ],
      ],
      ["Minimal", [["floor"]]],
    ]) {
      await themeMenu(p, preset);
      await pointerAway(p);
      // where the phone and the stage are, device pixels
      const at = await p.eval(`(() => {
        const r = (el) => { const b = el.getBoundingClientRect(); return { x: b.left, y: b.top, w: b.width, h: b.height }; };
        const lights = document.querySelector("[data-stage-lights]");
        return {
          phone: r(document.querySelector("[data-phone-keys]")),
          stage: r(document.querySelector("[data-phone-scroll]")),
          floor: parseFloat(lights.style.getPropertyValue("--floor")),
        };
      })()`);
      const px = (v) => Math.round(v * dpr);
      const ph = at.phone;
      const st = at.stage;
      // (the boxes, for a build's shots to be set against another's pixel by pixel: the stage, and the phone on it)
      console.log(JSON.stringify({ dither: tag, theme, dppx: dpr, stage: preset.toLowerCase(), boxes: at }));
      const lines =
        preset === "Dynamic"
          ? {
              // across the light's reach (the plain backdrop beyond it is one colour, and no band)
              above: [
                px(Math.max(st.x + 8, ph.x + ph.w / 2 - ph.w * 1.4)),
                px(Math.max(st.y + 10, ph.y - 36)),
                px(Math.min(st.x + st.w - 8, ph.x + ph.w / 2 + ph.w * 1.4)),
                px(Math.max(st.y + 10, ph.y - 36)),
              ],
              left: [
                px(ph.x - 70),
                px(Math.max(st.y + 8, ph.y - ph.h * 0.3)),
                px(ph.x - 70),
                px(Math.min(st.y + st.h - 8, ph.y + ph.h * 1.2)),
              ],
              floor: [px(ph.x - 30), px(ph.y + at.floor + 5), px(ph.x + ph.w + 30), px(ph.y + at.floor + 5)],
            }
          : {
              floor: [px(ph.x - 30), px(ph.y + at.floor + 5), px(ph.x + ph.w + 30), px(ph.y + at.floor + 5)],
              under: [px(ph.x + ph.w / 2), px(ph.y + at.floor), px(ph.x + ph.w / 2), px(ph.y + at.floor + 26)],
            };
      for (const [light, level, colour, lift] of lights) {
        if (preset === "Dynamic") await forceLight(p, level, colour, lift);
        const shots = {};
        for (const dither of ["off", "on"]) {
          await p.eval(`document.documentElement.dataset.dither = ${JSON.stringify(dither)}`);
          if (dither === "on") await p.eval(`delete document.documentElement.dataset.dither`);
          shots[dither] = await grab(p);
          const file = join(out, `dither-${tag}-${preset.toLowerCase()}-${light}-${dither}${sized}-${theme}.png`);
          writeFileSync(file, shots[dither].bytes);
        }
        for (const [name, l] of Object.entries(lines)) {
          const off = lineOf(shots.off.pic, ...l);
          const on = lineOf(shots.on.pic, ...l);
          const r1 = (v) => Math.round(v * 100) / 100;
          console.log(
            JSON.stringify({
              dither: tag,
              theme,
              dppx: dpr,
              stage: preset.toLowerCase(),
              light,
              line: name,
              off: runsOf(off),
              on: runsOf(on),
              mean_off: meanOf(off).map(r1),
              mean_on: meanOf(on).map(r1),
              mean_shift: r1(meanShift(off, on)),
            }),
          );
        }
        // a close crop where the first line's gradient is shallow (a fifth along it): 96 × 48 pixels at 5 times, its
        // levels stretched to the whole range, the same for both
        const first = Object.values(lines)[0];
        const cx = Math.round(first[0] + (first[2] - first[0]) * 0.2);
        const cy = Math.round(first[1] + (first[3] - first[1]) * 0.2);
        const [w, h] = [96, 48];
        const around = lineOf(shots.off.pic, cx - w / 2, cy, cx + w / 2, cy).flat();
        const [lo, hi] = [Math.min(...around) - 3, Math.max(...around) + 3];
        for (const dither of ["off", "on"]) {
          const crop = cropOf(shots[dither].pic, cx - w / 2, cy - h / 2, w, h, 5, lo, hi);
          writeFileSync(
            join(out, `dither-${tag}-${preset.toLowerCase()}-${light}-${dither}${sized}-${theme}-crop.png`),
            encodePng(crop, (raw) => deflateSync(raw)),
          );
        }
      }
    }
  } finally {
    await b.close();
  }
  return null;
};

/** Pictures side by side (a report's comparison), a grey gap between them. */
function beside(pics) {
  const gap = 12;
  const height = Math.max(...pics.map((p) => p.height));
  const width = pics.reduce((a, p) => a + p.width, 0) + gap * (pics.length - 1);
  const rgb = new Uint8Array(width * height * 3).fill(128);
  let x0 = 0;
  for (const p of pics) {
    for (let y = 0; y < p.height; y++) {
      rgb.set(p.rgb.subarray(y * p.width * 3, (y + 1) * p.width * 3), (y * width + x0) * 3);
    }
    x0 += p.width + gap;
  }
  return { width, height, rgb };
}

// Where typing goes: the phone with the keyboard (given by a pointer, then by Tab from the menu's foot) and without it
// (the focus on a menu header), on both stage settings, then under forced colours (the mark a real outline). The 04.08
// die's phone (`--second`: the second die's; `--look VALUE`: another look), else the demo core's. Each shot with the
// stage's mark, the glow's strength and the outline; a crop of the three states side by side at twice the size.
scenes.focus = async (srv, theme) => {
  const which = args.includes("--second") ? "second" : "first";
  const look = opt("--look") ?? null;
  const tag = die ? (which === "second" ? "phone2" : look === null ? "6220" : look.replace(/:.*/, "")) : "demo";
  if (which === "second" && !die2) return "no --die2";
  const { b, p } = await page(die ? srv.url : demoUrl(srv), theme, DESK);
  try {
    if (die) await bootToIdle(p, which, look);
    else await until(async () => ((await p.state())?.phone.powered ? true : null), 60000, "the demo phone on");
    const said = () =>
      p.eval(`(() => {
        const stage = document.querySelector("[data-phone-keys]");
        const glow = stage.querySelector('[class*="photoGlow"]');
        const body = stage.querySelector('[class*="body"]');
        const cs = getComputedStyle(stage);
        return {
          typing: stage.hasAttribute("data-typing"),
          focus_visible: stage.matches(":focus-visible"),
          glow: glow ? Number(getComputedStyle(glow).opacity) : null,
          body_shadow: body ? getComputedStyle(body).boxShadow.slice(0, 60) : null,
          outline: cs.outlineStyle === "none" ? "none" : cs.outlineWidth + " " + cs.outlineStyle + " " + cs.outlineColor,
        };
      })()`);
    const around = async () => {
      const r = await p.eval(`(() => {
        const b = document.querySelector("[data-phone-keys]").getBoundingClientRect();
        return { x: b.left - 36, y: b.top - 36, w: b.width + 72, h: b.height + 72 };
      })()`);
      const d = DESK.deviceScaleFactor;
      return [Math.round(r.x * d), Math.round(r.y * d), Math.round(r.w * d), Math.round(r.h * d)];
    };
    for (const preset of ["Minimal", "Dynamic"]) {
      await themeMenu(p, preset);
      const crops = [];
      for (const state of ["typing", "keyboard", "off"]) {
        if (state === "typing") {
          await toPhone(p);
        } else if (state === "keyboard") {
          // the keyboard's own way to the phone: from the menu's foot, Tab
          await p.eval(`document.querySelector("[data-menu] [data-menu-toggle]").focus()`);
          await p.key(TAB, true);
          await p.key(TAB, false);
        } else {
          await p.eval(`document.querySelector("[data-menu] [data-section]").focus()`);
        }
        await pointerAway(p);
        await settled(p, 4000);
        const name = `focus-${tag}-${preset.toLowerCase()}-${state}${sized}-${theme}`;
        const shot = await grab(p);
        writeFileSync(join(out, `${name}.png`), shot.bytes);
        console.log(JSON.stringify({ shot: join(out, `${name}.png`), ...(await said()) }));
        crops.push(cropOf(shot.pic, ...(await around()), 2));
      }
      writeFileSync(
        join(out, `focus-${tag}-${preset.toLowerCase()}-states${sized}-${theme}.png`),
        encodePng(beside(crops), (raw) => deflateSync(raw)),
      );
    }
    // colours forced: a real outline
    await p.send("Emulation.setEmulatedMedia", {
      features: [
        { name: "prefers-color-scheme", value: theme },
        { name: "forced-colors", value: "active" },
      ],
    });
    await toPhone(p);
    await pointerAway(p);
    await sleep(500);
    const forced = `focus-${tag}-forced-colours${sized}-${theme}`;
    writeFileSync(join(out, `${forced}.png`), (await grab(p)).bytes);
    console.log(JSON.stringify({ shot: join(out, `${forced}.png`), ...(await said()) }));
  } finally {
    await b.close();
  }
  return null;
};

/** Starts a running phone again with its configuration changed: `change` sets what changes (On restart), then Restart
 *  now, its confirmation, and the phone running. */
async function restartWith(p, change) {
  await openSection(p, "config");
  await change();
  await until(() => p.eval(`!!document.querySelector('[data-restart-bar="inline"]')`), 10000, "the restart bar");
  await click(p, '[data-restart-bar="inline"] button', "Restart now");
  await until(() => p.eval(`!!document.querySelector('[role="alertdialog"]')`), 10000, "Restart now's confirmation");
  await click(p, '[role="alertdialog"] button', "Restart now");
  await until(
    async () => {
      const s = await p.state();
      return s?.phone.state === "running" && s.phone.powered ? true : null;
    },
    60000,
    "the phone running again",
  );
  await openSection(p, "actions");
  await toPhone(p);
  await pointerAway(p);
  await sleep(1500);
}

/** Pictures stacked (a report's comparison), right edges aligned where `right` (a bar's end is what its states share),
 *  a gap of the first one's corner colour between them. */
function stacked(pics, right = false, gap = 10) {
  const width = Math.max(...pics.map((p) => p.width));
  const height = pics.reduce((a, p) => a + p.height, 0) + gap * (pics.length - 1);
  const rgb = new Uint8Array(width * height * 3);
  const ground = pics[0].rgb.subarray(0, 3);
  for (let i = 0; i < width * height; i++) rgb.set(ground, i * 3);
  let y0 = 0;
  for (const p of pics) {
    for (let y = 0; y < p.height; y++) {
      rgb.set(
        p.rgb.subarray(y * p.width * 3, (y + 1) * p.width * 3),
        ((y0 + y) * width + (right ? width - p.width : 0)) * 3,
      );
    }
    y0 += p.height + gap;
  }
  return { width, height, rgb };
}

// The window's status bar in its states on the demo core's phone: running (HLE), the keypad light out, paused, at full
// speed, LLE and paused, with no network, a call ringing (the vibra), and with this computer's camera and microphone
// (LIVE: Chrome's fake devices); each the whole view and a crop of the bar at twice the size (stacked in
// `statusbar-states`); an item's tooltip; and with `--widths A,B,…` the bar at each width (what drops, in order), LIVE
// on. With each shot, what the bar says (`stageFacts`).
scenes.statusbar = async (srv, theme) => {
  const b = await browser([
    "--mute-audio",
    "--hide-scrollbars",
    "--use-fake-device-for-media-stream",
    "--use-fake-ui-for-media-stream",
  ]);
  try {
    const p = await openPage(b.cdp, "about:blank");
    await p.send("Page.addScriptToEvaluateOnNewDocument", {
      source: `try { for (const [k, v] of Object.entries(${JSON.stringify({ "ngfxe.mode": theme, "ngfxe.ui-theme": uiTheme, ...stagePrefs() })})) localStorage.setItem(k, v); } catch {}`,
    });
    await p.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: theme }] });
    await p.send("Emulation.setDeviceMetricsOverride", DESK);
    await p.send("Emulation.setFocusEmulationEnabled", { enabled: true });
    await p.send("Page.navigate", { url: withLights(`${srv.url}?core=demo&power=${encodeURIComponent(DEMO_PHONE)}`) });
    await until(
      async () => ((await p.state().catch(() => null))?.phone.powered ? true : null),
      60000,
      "the demo phone on",
    );
    const crops = [];
    const state = async (what, { keep = true, sizedAs = sized, dppx = DESK.deviceScaleFactor, quick = false } = {}) => {
      await pointerAway(p);
      if (quick) await sleep(300);
      else await settled(p, 4000);
      const name = `statusbar-${what}${sizedAs}-${theme}`;
      const shot = await grab(p);
      writeFileSync(join(out, `${name}.png`), shot.bytes);
      // the bar's status with a little of the hint before it, and the whole bar
      const r = await p.eval(`(() => {
        const f = document.querySelector("footer").getBoundingClientRect();
        const g = document.querySelector("[data-meters]").getBoundingClientRect();
        const left = Math.max(f.left, g.left - 140);
        return { status: [left, f.top - 6, f.right - left, f.height + 6], bar: [f.left, f.top - 6, f.width, f.height + 6] };
      })()`);
      const crop = cropOf(shot.pic, ...r.status.map((v) => Math.round(v * dppx)), 2);
      writeFileSync(
        join(out, `${name}-crop.png`),
        encodePng(crop, (raw) => deflateSync(raw)),
      );
      if (keep) crops.push(crop);
      const facts = await stageFacts(p);
      const warn = await p.eval(`[...document.querySelectorAll("footer [data-warn]")].map((w) => w.dataset.warn)`);
      console.log(
        JSON.stringify({
          shot: join(out, `${name}.png`),
          window: await p.eval(`[innerWidth, innerHeight]`),
          things: facts.things,
          on_stage: facts.on_stage,
          ...facts.bar,
          warn,
        }),
      );
      return shot;
    };
    await toPhone(p);
    await until(
      () => p.eval(`document.querySelector("footer [data-net]")?.dataset.net === "registered"`),
      20000,
      "the phone on its network",
    );
    // a key pressed: the keypad's light on
    await p.key(F4, true);
    await sleep(80);
    await p.key(F4, false);
    await state("running", { quick: true });
    // the keypad's light out (the demo's: three seconds after a key)
    await until(
      () => p.eval(`!document.querySelector('footer [data-indicator="keys"]').hasAttribute("data-lit")`),
      15000,
      "the keypad's light out",
    ).catch(() => null);
    await state("keys-dark");
    // an item under the pointer: its whole state, and where its click leads
    const at = await p.eval(`(() => {
      const b = document.querySelector("footer [data-net]").getBoundingClientRect();
      return { x: b.left + b.width / 2, y: b.top + b.height / 2 };
    })()`);
    await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x - 4, y: at.y });
    await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
    await until(() => p.eval(`!!document.querySelector('[data-slot="tooltip-content"]')`), 5000, "the item's tooltip");
    await sleep(300);
    writeFileSync(join(out, `statusbar-tooltip${sized}-${theme}.png`), (await grab(p)).bytes);
    console.log(
      JSON.stringify({
        shot: join(out, `statusbar-tooltip${sized}-${theme}.png`),
        tooltip: await p.eval(`document.querySelector('[data-slot="tooltip-content"]').innerText`),
      }),
    );
    await pointerAway(p);
    await altShift(p, KEYS.p);
    await until(async () => (await p.state())?.phone.paused === true, 10000, "the pause");
    await state("paused");
    await altShift(p, KEYS.p);
    await until(async () => (await p.state())?.phone.paused === false, 10000, "running again");
    const fullSpeed = () =>
      p.eval(`document.querySelector('[data-menu-group="emulator"] [role="radio"][aria-checked="false"]').click()`);
    await openSection(p, "actions");
    await fullSpeed();
    await until(async () => (await p.state())?.phone.fast === true, 10000, "full speed");
    await toPhone(p);
    await sleep(1500);
    await state("full-speed");
    await fullSpeed();
    await until(async () => (await p.state())?.phone.fast === false, 10000, "real time");
    // a call ringing: the vibra runs
    await click(p, '[role="menubar"] button', "Phone");
    await until(() => p.eval(`!!document.querySelector('[role="menuitem"]')`), 5000, "the Phone menu");
    await click(p, '[role="menuitem"]', "Incoming call");
    await until(() => p.eval(`!!document.querySelector('[role="dialog"]')`), 5000, "the call's dialog");
    await click(p, '[role="dialog"] button', "Call the phone");
    await until(async () => (await p.state())?.phone.call === "ringing", 20000, "the call ringing");
    await toPhone(p);
    await state("ringing");
    await click(p, '[role="menubar"] button', "Phone");
    await until(() => p.eval(`!!document.querySelector('[role="menuitem"]')`), 5000, "the Phone menu");
    await click(p, '[role="menuitem"]', "The caller hangs up");
    await until(async () => (await p.state())?.phone.call !== "ringing", 20000, "the call over").catch(() => null);
    // the phone's own DSP code, and that paused
    await restartWith(p, () => p.eval(`document.querySelector('[role="radio"][value="lle"]').click()`));
    await state("emulated");
    await altShift(p, KEYS.p);
    await until(async () => (await p.state())?.phone.paused === true, 10000, "the pause");
    await state("emulated-paused");
    await altShift(p, KEYS.p);
    await until(async () => (await p.state())?.phone.paused === false, 10000, "running again");
    // no network (and the stand-in again)
    await restartWith(p, async () => {
      await p.eval(`document.querySelector('[role="radio"][value="hle"]').click()`);
      await p.eval(`document.querySelector('[data-option="network"]').click()`);
    });
    await state("no-network");
    // this computer's camera and microphone, taken at power-on (a restart keeps the phone's own): the phone stopped,
    // its sources chosen in its configuration, the browser's fake devices allowed, started again (the network back)
    await restartWith(p, () => p.eval(`document.querySelector('[data-option="network"]').click()`));
    await click(p, "[data-top-bar] [data-way-home]", "Home");
    await until(() => p.eval(`!!document.querySelector("[data-stop-dialog]")`), 10000, "Stop's dialog");
    await click(p, "[data-stop-dialog] button", "Stop");
    await until(async () => ((await p.state())?.phone.open === false ? true : null), 30000, "the phone stopped");
    const made = await ensurePhone(p);
    await configure(p, made.name);
    for (const name of ["camera", "mic"]) {
      await choose(p, name, "ask");
      await until(
        async () => {
          const st = await p.state();
          const kind = name === "camera" ? "camera" : "mic";
          return st?.live[kind].devices > 0 && st.live[kind].chosen !== null ? true : null;
        },
        30000,
        `the browser's ${name}s`,
      );
    }
    await saveConfig(p);
    await powerOn(p, 1, made.name);
    await sleep(1500);
    await until(() => p.eval(`!!document.querySelector("[data-live]")`), 20000, "LIVE");
    await toPhone(p);
    await state("live");
    writeFileSync(
      join(out, `statusbar-states${sized}-${theme}.png`),
      encodePng(stacked(crops, true), (raw) => deflateSync(raw)),
    );
    console.log(JSON.stringify({ shot: join(out, `statusbar-states${sized}-${theme}.png`), states: crops.length }));
    // the bar as narrower windows leave it, LIVE on and at full speed (its widest): what drops, in its order
    const widths = (opt("--widths") ?? "")
      .split(",")
      .filter((w) => w !== "")
      .map(Number);
    if (widths.length > 0) {
      await openSection(p, "actions");
      await fullSpeed();
      await until(async () => (await p.state())?.phone.fast === true, 10000, "full speed");
      const bars = [];
      for (const width of widths) {
        await p.send("Emulation.setDeviceMetricsOverride", { ...DESK, width });
        await sleep(600);
        await menuAside(p);
        await toPhone(p);
        const shot = await state(`at-${width}`, { keep: false, sizedAs: "" });
        const r = await p.eval(`(() => {
          const f = document.querySelector("footer").getBoundingClientRect();
          return [f.left, f.top - 6, f.width, f.height + 6];
        })()`);
        bars.push(cropOf(shot.pic, ...r.map((v) => Math.round(v * DESK.deviceScaleFactor)), 1));
      }
      writeFileSync(
        join(out, `statusbar-widths-${theme}.png`),
        encodePng(stacked(bars), (raw) => deflateSync(raw)),
      );
      console.log(JSON.stringify({ shot: join(out, `statusbar-widths-${theme}.png`), widths }));
    }
  } finally {
    await b.close();
  }
  return null;
};

/** The menu out of the phone's way where a narrowed window made it a sheet over the page: closed by its foot. */
async function menuAside(p) {
  const sheet = () => p.eval(`!!document.querySelector('[role="dialog"] [data-menu="expanded"]')`);
  if (!(await sheet())) return;
  await click(p, '[role="dialog"] [data-menu-toggle]');
  await until(async () => ((await sheet()) ? null : true), 5000, "the menu's sheet closed");
}

/** What the page shows of the phone's views: the View menu's box (the stage's menu, or a phone's sheet) and the
 *  phone's, the views shown and the scale. */
function panelFacts(p) {
  return p.eval(`(() => {
    const box = (el) => {
      if (!el) return null;
      const b = el.getBoundingClientRect();
      return { x: Math.round(b.left * 10) / 10, y: Math.round(b.top * 10) / 10, w: Math.round(b.width * 10) / 10, h: Math.round(b.height * 10) / 10 };
    };
    const s = window.__ngfxe.scene();
    return {
      menu: box(document.querySelector('[data-view-sheet], [role="menu"]')),
      phone: box(document.querySelector("[data-phone-keys]")),
      views: s ? s.scene.items.map((i) => i.view) : [],
      scale: s ? s.scene.scale : null,
      copies: document.querySelectorAll("[data-screen-copy]").length,
    };
  })()`);
}

/** The views of the skin shown that the View menu offers, by their ids (the menu closed again). */
async function viewIds(p) {
  const at = await openView(p);
  const ids = await p.eval(
    `[...document.querySelectorAll(${JSON.stringify(at + ' [data-item^="view-"]')})].map((e) => e.dataset.item.slice(5))`,
  );
  await closeView(p);
  return ids;
}

// The demo core's phone with a photo (the test package of four views) and its looks and views in the View menus: the
// stage's View menu open beside the size control (the phone's box the same open and closed); the back and the left
// ticked beside the front; a phone's window (390 × 844 at 3 dppx) with its View sheet open. With each shot, what the
// page says of it.
scenes.panel = async (srv, theme) => {
  const said = async (name, p) => {
    await shot(p, name);
    console.log(JSON.stringify({ panel: name, ...(await panelFacts(p)) }));
  };
  {
    const { b, p } = await page(demoUrl(srv), theme, DESK);
    try {
      await until(async () => ((await p.state())?.phone.powered ? true : null), 60000, "the demo phone on");
      await pointerAway(p);
      await settled(p);
      const before = (await panelFacts(p)).phone;
      await openView(p);
      await said(`panel-menu-${theme}`, p);
      const open = (await panelFacts(p)).phone;
      await closeView(p);
      console.log(
        JSON.stringify({
          panel: "the phone's box",
          closed: before,
          open,
          same: JSON.stringify(before) === JSON.stringify(open),
        }),
      );
      // the back and the left beside the front
      for (const v of ["back", "left"]) await tickView(p, v);
      await pointerAway(p);
      await settled(p);
      await said(`panel-views-${theme}`, p);
    } finally {
      await b.close();
    }
  }
  {
    const { b, p } = await page(demoUrl(srv), theme, MOBILE);
    try {
      await until(async () => ((await p.state())?.phone.powered ? true : null), 60000, "the demo phone on");
      await settled(p);
      await openView(p);
      await sleep(600);
      await said(`panel-mobile-${theme}`, p);
      await closeView(p);
    } finally {
      await b.close();
    }
  }
  return null;
};

// A built-in phone with a look of several views (`--die2`: a 6610i's front, back and right side) at its idle screen:
// the front alone, then every other view ticked beside it from the View menu (one physical scale). With each shot, what
// the page says of it.
scenes.panel2 = async (srv, theme) => {
  if (!die2) return "no --die2";
  const { b, p } = await page(srv.url, theme, DESK);
  try {
    if (!secondDie(await importDies(p))) return "the second die is not among the firmware images";
    await bootToIdle(p, "second");
    const others = (await viewIds(p)).filter((v) => v !== "front");
    if (others.length === 0) return "no other view of this phone's skin";
    await pointerAway(p);
    await settled(p);
    await shot(p, `panel2-row-${theme}`);
    console.log(JSON.stringify({ panel2: "front", ...(await panelFacts(p)) }));
    for (const v of others) await tickView(p, v);
    await pointerAway(p);
    await settled(p);
    await shot(p, `panel2-views-${theme}`);
    console.log(JSON.stringify({ panel2: "views", ...(await panelFacts(p)) }));
  } finally {
    await b.close();
  }
  return null;
};

// the layout on the demo core's phone — no die needed — and on the 04.08 die's
scenes["layout-demo"] = async (srv, theme) => {
  const { b, p } = await page(demoUrl(srv), theme, DESK);
  try {
    await until(async () => ((await p.state())?.phone.powered ? true : null), 60000, "the demo phone on");
    await layoutShots(p, theme, `${stagePreset ? `demo-${stagePreset}` : "demo"}${viewsTag}`);
  } finally {
    await b.close();
  }
  return null;
};

scenes.layout = async (srv, theme) => {
  if (!die) return "no --die";
  const { b, p } = await page(srv.url, theme, DESK);
  try {
    await bootToIdle(p);
    await pressOnPhoto(p, "volup", 120);
    // the stage's setting in the names where one is set (`--stage`)
    await layoutShots(p, theme, stagePreset ? `6220-${stagePreset}` : "6220");
  } finally {
    await b.close();
  }
  return null;
};

/** The first load, `runs` times in a fresh browser: the navigation timings, the first contentful paint, and when the
 *  launcher was ready (the app's state polled every 10 ms). */
async function firstLoads(srv, runs) {
  const out = [];
  for (let i = 0; i < runs; i++) {
    const b = await browser(["--mute-audio"]);
    try {
      const p = await openPage(b.cdp, "about:blank");
      await p.send("Emulation.setDeviceMetricsOverride", DESK);
      await p.send("Page.navigate", { url: srv.url });
      await until(
        async () => {
          const s = await p.state().catch(() => null);
          return s && s.phase === "ready" && !s.model.scanning ? s : null;
        },
        60000,
        "the launcher",
      );
      const ready = await p.eval("performance.now()");
      const t = await p.eval(`(() => {
        const n = performance.getEntriesByType("navigation")[0];
        const fcp = performance.getEntriesByName("first-contentful-paint")[0];
        return { dcl: n.domContentLoadedEventEnd, load: n.loadEventEnd, fcp: fcp ? fcp.startTime : null,
          bytes: performance.getEntriesByType("resource").reduce((a, r) => a + (r.transferSize || 0), n.transferSize || 0) };
      })()`);
      out.push({ ...t, ready });
    } finally {
      await b.close();
    }
  }
  // the median of the runs that have the value (a headless tab may record no paint entry)
  const med = (k) => {
    const v = out
      .map((o) => o[k])
      .filter((x) => typeof x === "number")
      .sort((a, b) => a - b);
    return v.length === 0 ? null : Math.round(v[Math.floor(v.length / 2)]);
  };
  return { runs: out.length, dcl: med("dcl"), fcp: med("fcp"), load: med("load"), ready_max_ms: med("ready") };
}

/** A phone key typed as the keyboard map has it (the stage has the keyboard): down, a moment, up. */
async function tap(p, k) {
  await p.key(k, true);
  await sleep(120);
  await p.key(k, false);
}

const ENTER = { code: "Enter", key: "Enter", windowsVirtualKeyCode: 13 };
const F4 = { code: "F4", key: "F4", windowsVirtualKeyCode: 115 };
const TAB = { code: "Tab", key: "Tab", windowsVirtualKeyCode: 9 };
const DOWN = { code: "ArrowDown", key: "ArrowDown", windowsVirtualKeyCode: 40 };

/** The page's composited layers (the DevTools' layer tree): how many, their area in device pixels, and how many were
 *  repainted over `secs`: what the stage costs the compositor. */
async function layers(b, p, secs) {
  let last = null;
  const off = b.cdp.on((m) => {
    if (m.method === "LayerTree.layerTreeDidChange" && m.params.layers) last = m.params.layers;
  });
  await p.send("LayerTree.enable");
  await sleep(1500);
  const first = last ?? [];
  await sleep(secs * 1000);
  const end = last ?? [];
  await p.send("LayerTree.disable");
  off();
  const drawn = end.filter((l) => l.drawsContent);
  const paints = (ls) => Object.fromEntries(ls.map((l) => [l.layerId, l.paintCount]));
  const p0 = paints(first);
  return {
    layers: drawn.length,
    area_mpx: Math.round(drawn.reduce((a, l) => a + l.width * l.height, 0) / 1e4) / 100,
    largest: drawn
      .map((l) => ({ w: Math.round(l.width), h: Math.round(l.height), paints: l.paintCount - (p0[l.layerId] ?? 0) }))
      .sort((x, y) => y.w * y.h - x.w * x.h)
      .slice(0, 6),
    repainted: drawn.filter((l) => l.paintCount > (p0[l.layerId] ?? 0)).length,
  };
}

/** The running phone over `secs` seconds: the core's frames made and sent per second, its speed, and the page's own
 *  main-thread work per second (the DevTools' Performance metrics): what the page adds per frame. */
async function running(p, secs, keys) {
  await p.send("Performance.enable", { timeDomain: "timeTicks" });
  const metrics = async () =>
    Object.fromEntries((await p.send("Performance.getMetrics")).metrics.map((m) => [m.name, m.value]));
  const s0 = await p.state();
  const m0 = await metrics();
  const t0 = Date.now();
  if (keys) {
    // the menu opened with the left soft key, then walked: the screen changes with each press
    await tap(p, ENTER);
    while (Date.now() - t0 < secs * 1000) {
      await tap(p, DOWN);
      await sleep(180);
    }
  } else {
    await sleep(secs * 1000);
  }
  const s1 = await p.state();
  const m1 = await metrics();
  const dt = (Date.now() - t0) / 1000;
  const d = (k) => Math.round(((m1[k] - m0[k]) / dt) * 1000 * 10) / 10;
  // (the machine's own figures: none on the demo core)
  const fr = (k) =>
    s1.core.stats?.driver === undefined
      ? null
      : Math.round(((s1.core.stats.driver[k] - s0.core.stats.driver[k]) / dt) * 10) / 10;
  return {
    seconds: Math.round(dt * 10) / 10,
    frames_made_per_s: fr("frames_made"),
    frames_sent_per_s: fr("frames_sent"),
    speed_pct: s1.phone.speed_pct,
    main_thread_ms_per_s: {
      task: d("TaskDuration"),
      script: d("ScriptDuration"),
      style: d("RecalcStyleDuration"),
      layout: d("LayoutDuration"),
    },
    recalc_styles_per_s: Math.round((m1.RecalcStyleCount - m0.RecalcStyleCount) / dt),
    layouts_per_s: Math.round((m1.LayoutCount - m0.LayoutCount) / dt),
  };
}

/** One sample of the stage's light as `src/model/lights/ambient.ts` takes it (the screen's canvas drawn into a 32 × 32
 *  canvas off the GPU and read back), timed over 300 in the page. */
async function sampleCost(p) {
  return p.eval(`(() => {
    const src = document.querySelector("[data-lcd] canvas");
    if (!src) return null;
    const ctx = new OffscreenCanvas(32, 32).getContext("2d", { willReadFrequently: true });
    ctx.imageSmoothingQuality = "medium";
    const one = () => {
      const t = performance.now();
      ctx.clearRect(0, 0, 32, 32);
      ctx.drawImage(src, 0, 0, 32, 32);
      ctx.getImageData(0, 0, 32, 32);
      return performance.now() - t;
    };
    for (let i = 0; i < 20; i++) one();
    const ms = Array.from({ length: 300 }, one);
    const r = (v) => Math.round(v * 1000) / 1000;
    return { mean: r(ms.reduce((a, b) => a + b, 0) / ms.length), worst: r(Math.max(...ms)) };
  })()`);
}

scenes.measure = async (srv, theme) => {
  if (theme !== themes[0]) return "measured once";
  console.log(JSON.stringify({ first_load: await firstLoads(srv, Number(opt("--runs", "5"))) }));
  if (!die) return "no --die: the first load only";
  const { b, p } = await page(srv.url, theme, DESK);
  try {
    await bootToIdle(p);
    // the phone's picture: what was fetched, and when it was there (its load cost in the browser)
    console.log(
      JSON.stringify({
        photo: await p.eval(`performance.getEntriesByType("resource").filter((r) => r.name.includes("/skins/"))
          .map((r) => ({ name: r.name.replace(/^.*\\/skins\\//, "skins/"), bytes: r.transferSize || r.encodedBodySize,
            ms: Math.round(r.duration * 10) / 10 }))`),
      }),
    );
    console.log(JSON.stringify({ phone_idle: await running(p, 10, false) }));
    console.log(JSON.stringify({ phone_keys: await running(p, 10, true) }));
    // the compositor's side: the layers at idle, and which of them were painted again
    await sleep(2000);
    console.log(JSON.stringify({ stage: stagePreset ?? "the app's default", compositing_idle: await layers(b, p, 5) }));
    // the Screen light stage's sample (`src/model/lights/ambient.ts`): its cost to the page over 300 reads, mean and
    // worst, ms
    console.log(JSON.stringify({ stage_sample_ms: await sampleCost(p) }));
  } finally {
    await b.close();
  }
  return null;
};

/** The page's pause toggled in `n` slices, as the web tier's driver types a letter (`drive.mjs`'s `tapLetter`: the
 *  machine run 60 ms at a time between pauses, a key down or up in each), in the phone's menu with Down walking it so
 *  the screen changes. The page decides pause or resume from its last status, so a status later than the slice repeats
 *  the last toggle and the pause never comes. Measured in the page: from each Alt+Shift+P keydown to the state pill
 *  saying so (`to_paused`, `to_running`, ms: median, 90th and 99th percentiles, worst, and how many over 50 ms), and
 *  how many slices' pause was `missed` (not there 1.5 s on; such a slice is put right and not timed). */
async function slices(p, n) {
  await p.eval(`(() => {
    const pill = document.querySelector("[data-phone-state]");
    const w = (window.__slices = { down: 0, ms: { Paused: [], Running: [] } });
    if (window.__slicesOn) return;
    window.__slicesOn = true;
    window.addEventListener("keydown", (e) => {
      if (e.code === "KeyP" && e.altKey && e.shiftKey) window.__slices.down = performance.now();
    }, true);
    new MutationObserver(() => {
      const s = window.__slices;
      if (s.down === 0) return;
      (s.ms[pill.dataset.phoneState] ??= []).push(performance.now() - s.down);
      s.down = 0;
    }).observe(pill, { attributes: true, attributeFilter: ["data-phone-state"] });
  })()`);
  const says = (words) =>
    p.eval(`document.querySelector("[data-phone-state]").dataset.phoneState === ${JSON.stringify(words)}`);
  const within = async (words, ms) => {
    const end = Date.now() + ms;
    while (Date.now() < end) {
      if (await says(words)) return true;
      await sleep(10);
    }
    return false;
  };
  // paused to begin with
  await altShift(p, KEYS.p);
  if (!(await within("Paused", 5000))) throw new Error("the pause did not come before the slices");
  let missed = 0;
  for (let i = 0; i < n; i++) {
    await p.key(DOWN, i % 2 === 0);
    await altShift(p, KEYS.p);
    await sleep(60);
    await altShift(p, KEYS.p);
    if (await within("Paused", 1500)) continue;
    // the slice's second toggle repeated its first: the machine runs — paused again, and the miss counted
    missed++;
    await p.eval("window.__slices.down = 0");
    for (let k = 0; k < 5 && !(await says("Paused")); k++) {
      await sleep(400);
      if (await says("Paused")) break;
      await altShift(p, KEYS.p);
      await within("Paused", 1500);
    }
  }
  await p.key(DOWN, false);
  await altShift(p, KEYS.p);
  await within("Running", 5000);
  const ms = await p.eval("window.__slices.ms");
  const of = (v) => {
    const a = [...v].sort((x, y) => x - y);
    const at = (q) =>
      a.length === 0 ? null : Math.round(a[Math.min(a.length - 1, Math.floor(q * a.length))] * 10) / 10;
    return {
      n: a.length,
      median: at(0.5),
      p90: at(0.9),
      p99: at(0.99),
      worst: at(1),
      over_50: a.filter((x) => x > 50).length,
    };
  };
  return { slices: n, missed, to_paused: of(ms.Paused ?? []), to_running: of(ms.Running ?? []) };
}

// The stage's two settings side by side: one phone, one session, Minimal and Screen light in turn (`--rounds` of each
// order), each measured at the idle screen and with its menu walked, so a host whose load varies minute to minute
// weighs on both alike; with `--slices N`, the pause toggled in N slices (`slices`); with `--dither`, each stage with
// its dither off and on, in turn too.
scenes.pace = async (srv, theme) => {
  if (theme !== themes[0]) return "measured once";
  // without a die, the demo core's phone with a photo (the page's own cost of the views `--views` shows, each a
  // picture; the machine's is the same whatever is shown)
  const { b, p } = await page(die ? srv.url : demoUrl(srv), theme, DESK);
  try {
    if (die) await bootToIdle(p);
    else {
      await until(async () => ((await p.state())?.phone.powered ? true : null), 60000, "the demo phone on");
      const shown = await p.eval(`window.__ngfxe.scene()?.scene.items.map((i) => i.view) ?? []`);
      console.log(JSON.stringify({ pace: "demo", views: shown }));
    }
    const rounds = Number(opt("--rounds", "3"));
    for (let i = 0; i < rounds; i++) {
      for (const preset of i % 2 === 0 ? ["Minimal", "Dynamic"] : ["Dynamic", "Minimal"]) {
        await themeMenu(p, preset);
        const stage = preset.toLowerCase();
        const secs = Number(opt("--seconds", "10"));
        const dithers = !args.includes("--dither") ? [null] : i % 2 === 0 ? ["off", "on"] : ["on", "off"];
        for (const dither of dithers) {
          const said = dither === null ? {} : { dither };
          if (dither === "off") await p.eval(`document.documentElement.dataset.dither = "off"`);
          else await p.eval(`delete document.documentElement.dataset.dither`);
          // the keyboard back to the phone (the menu had it), at its idle screen
          await pressOnPhoto(p, "end", 150);
          await pointerAway(p);
          await settled(p);
          if (secs > 0) {
            console.log(JSON.stringify({ stage, ...said, round: i, phone_idle: await running(p, secs, false) }));
            console.log(JSON.stringify({ stage, ...said, round: i, phone_keys: await running(p, secs, true) }));
          }
          const n = Number(opt("--slices", "0"));
          if (n > 0) {
            // in the phone's menu (the left soft key), so that each slice's key changes the screen
            if (secs <= 0) await tap(p, ENTER);
            console.log(JSON.stringify({ stage, ...said, round: i, pause_slices: await slices(p, n) }));
          }
        }
        await p.eval(`delete document.documentElement.dataset.dither`);
      }
    }
    console.log(JSON.stringify({ stage_sample_ms: await sampleCost(p) }));
  } finally {
    await b.close();
  }
  return null;
};

// The stage's first paint on a fresh profile (the dither must not move it): the demo core's phone powered on by the
// page's address, `--runs` times in a fresh browser: when the stage is mounted (no light yet), when the light is first
// written and at what level, and when it reaches 0.4 of its full level; ms from the page's start.
scenes["first-light"] = async (srv, theme) => {
  if (theme !== themes[0]) return "measured once";
  const out = [];
  for (let i = 0; i < Number(opt("--runs", "5")); i++) {
    const b = await browser(["--mute-audio"]);
    try {
      const p = await openPage(b.cdp, "about:blank");
      await p.send("Emulation.setDeviceMetricsOverride", DESK);
      // `--pref KEY=VALUE` (any number): the profile's kept choices; `--no-dither`: the stage without its dither;
      // `--css RULES`: a style sheet of the measure's own (to see what a layer costs, hide it)
      const kept = args.flatMap((a, k) => (a === "--pref" ? [args[k + 1].split("=")] : []));
      await p.send("Page.addScriptToEvaluateOnNewDocument", {
        source: `(() => {
          try { for (const [k, v] of ${JSON.stringify(kept)}) localStorage.setItem(k, v); } catch {}
          const plain = ${JSON.stringify(args.includes("--no-dither"))};
          const css = ${JSON.stringify(opt("--css") ?? "")};
          const L = (window.__light = { stage: null, dither: null, writes: [], reads: [] });
          // each of the light's samples timed: the screen drawn into its 32 × 32 canvas, and read back
          for (const C of [globalThis.OffscreenCanvasRenderingContext2D, globalThis.CanvasRenderingContext2D]) {
            if (!C) continue;
            const draw = C.prototype.drawImage;
            const read = C.prototype.getImageData;
            let began = 0;
            C.prototype.drawImage = function (...a) {
              if (this.canvas.width === 32 && this.canvas.height === 32) began = performance.now();
              return draw.apply(this, a);
            };
            C.prototype.getImageData = function (...a) {
              const px = read.apply(this, a);
              if (this.canvas.width === 32 && this.canvas.height === 32 && began > 0) {
                L.reads.push([Math.round(began), Math.round((performance.now() - began) * 10) / 10]);
                began = 0;
              }
              return px;
            };
          }
          new MutationObserver(() => {
            if (plain && document.documentElement) document.documentElement.dataset.dither = "off";
            if (css !== "" && document.head && !document.getElementById("shots-css")) {
              const style = document.head.appendChild(document.createElement("style"));
              style.id = "shots-css";
              style.textContent = css;
            }
            if (L.stage === null && document.querySelector("[data-stage-lights]")) L.stage = performance.now();
            if (L.dither === null && document.querySelector("[data-stage-dither]")) L.dither = performance.now();
            const o = document.querySelector("[data-stage-light]")?.style.opacity ?? "";
            if (o !== "" && L.writes.at(-1)?.[1] !== o) L.writes.push([performance.now(), o]);
          }).observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ["style"] });
        })()`,
      });
      await p.send("Page.navigate", {
        url: withLights(`${srv.url}?core=demo&power=${encodeURIComponent(DEMO_PHONE)}`),
      });
      const light = await until(
        async () => {
          const l = await p.eval("window.__light ?? null").catch(() => null);
          return l && l.writes.some(([, o]) => Number(o) >= 0.4) ? l : null;
        },
        30000,
        "the stage's light at 0.4",
      );
      const r = (v) => Math.round(v);
      const first = light.writes[0];
      const half = light.writes.find(([, o]) => Number(o) >= 0.4);
      out.push({
        stage_ms: r(light.stage),
        dither: light.dither !== null,
        first_write_ms: r(first[0]),
        first_level: Number(first[1]),
        at_0_4_ms: r(half[0]),
        // the samples up to the light at 0.4: when each began, and what it cost
        reads: light.reads.filter(([t]) => t <= half[0]),
      });
    } finally {
      await b.close();
    }
  }
  const med = (k) => out.map((o) => o[k]).sort((a, b) => a - b)[Math.floor(out.length / 2)];
  console.log(
    JSON.stringify({
      first_light: {
        runs: out.length,
        stage_ms: med("stage_ms"),
        first_write_ms: med("first_write_ms"),
        at_0_4_ms: med("at_0_4_ms"),
      },
      each: out,
    }),
  );
  return null;
};

// The new-phone lists, Stop's dialog, the stage's controls, the developer options

/** A model's page of the demo core (`query`: the demo's options), its *New from image* shown. */
async function demoModel(srv, theme, query, view = DESK) {
  const { b, p } = await page(`${srv.url}?core=demo${query}`, theme, view);
  await toModel(p, "AB-12");
  await modelView(p, "image");
  // the catalogue's answer
  await until(() => p.eval(`!document.querySelector('[data-view-panel="image"] [class*="animate-spin"]')`), 15000);
  await sleep(400);
  return { b, p };
}

/** What *New from image* lists: the registry's rows (their state, their words, their buttons) and the
 *  person's own files; whether anything scrolls sideways. */
function listsFacts(p) {
  return p.eval(`(() => {
    const panel = document.querySelector('[data-view-panel="image"]');
    const row = (li) => ({
      id: li.dataset.image,
      state: li.dataset.ready ?? null,
      name: li.getAttribute("aria-label"),
      line: li.querySelector("[data-state]")?.textContent ?? null,
      buttons: [...li.querySelectorAll("button")].map((b) => b.textContent.trim()),
    });
    return {
      heads: [...panel.querySelectorAll("h3")].map((h) => h.textContent),
      ready: [...panel.querySelectorAll("li[data-ready]")].map(row),
      own: [...panel.querySelectorAll("li[data-image]:not([data-ready])")].map(row),
      sideways: document.documentElement.scrollWidth > window.innerWidth + 1,
    };
  })()`);
}

scenes.lists = async (srv, theme) => {
  for (const [name, query, then] of [
    ["nothing", "&phones=none&files=none&ready=none"],
    ["downloaded", "&phones=none&files=none"],
    [
      "downloading",
      "&phones=none&files=none&fetch=slow",
      async (p) => {
        await clickSettled(p, '[data-image="ab12-0110-r3-m4"] button[data-start-new]', "");
        await until(() => p.eval(`!!document.querySelector('[role="progressbar"]')`), 5000, "the download's progress");
      },
    ],
    ["update", "&files=none&ready=older"],
    ["replace", "&files=none&ready=own"],
    ["own", ""],
    [
      "remove",
      "",
      async (p) => {
        await clickSettled(p, '[data-image="ab12-0100-r3-m4"] button[data-remove-image]', "");
        await until(() => p.eval(`!!document.querySelector('[role="alertdialog"]')`), 5000, "the removal's question");
      },
    ],
  ]) {
    const { b, p } = await demoModel(srv, theme, query);
    try {
      if (then) await then(p);
      const facts = await listsFacts(p);
      await shot(p, `lists-${name}${sized}-${theme}`);
      console.log(JSON.stringify({ lists: name, theme, ...facts }));
    } finally {
      await b.close();
    }
  }
  return null;
};

// The own-firmware build's tab (a build takes the installer by its content): the demo's tab before any file (*Accepted
// files*, what this machine can build), then with the installer alone (its product file's row: needed, where it comes
// from, Add a product file…), an archive (its row says what it is and what to do instead), the product file alone (no
// card: it waits for its installer), and both.
// With each, what the tab says: the forms, each build's rows and its button's note.
scenes.package = async (srv, theme) => {
  const files = {
    installer: join(out, "ab12_100.exe"),
    product: join(out, "ab12.pm"),
    archive: join(out, "ab12_100.zip"),
  };
  writeFileSync(files.installer, "a demo file\n");
  writeFileSync(files.product, "a demo file\n");
  // an empty zip's own bytes begin as every zip's do
  writeFileSync(files.archive, Buffer.from([0x50, 0x4b, 0x03, 0x04, 0x14, 0, 0, 0, 0, 0, 0, 0]));
  for (const [name, given] of [
    ["empty", []],
    ["installer", [files.installer]],
    ["archive", [files.archive]],
    ["product", [files.product]],
    ["both", [files.installer, files.product]],
  ]) {
    const { b, p } = await page(`${srv.url}?core=demo`, theme, DESK);
    try {
      await toModel(p, "AB-12");
      await modelView(p, "package");
      if (given.length > 0) {
        await p.setFiles("ngfxe_firmware", given);
        await until(() => p.eval(`!!document.querySelector("li[data-offered]")`), 10000, "the file's row");
        await sleep(300);
      }
      // the first screen, as the tab opens and once files are given: where the files' zone and the tab's two headings
      // stand against the window's height (the zone must be reachable without scrolling)
      const first = await p.eval(`(() => {
        const box = (el) => {
          if (!el) return null;
          const r = el.getBoundingClientRect();
          return { top: Math.round(r.top), bottom: Math.round(r.bottom) };
        };
        const zone = box(document.querySelector("[data-firmware-drop]"));
        return {
          window: [window.innerWidth, window.innerHeight],
          add_heading: box(document.getElementById("ngfxe-forms-h")),
          zone,
          builds_heading: box(document.getElementById("ngfxe-builds-h")),
          zone_on_first_screen: zone !== null && zone.top >= 0 && zone.bottom <= window.innerHeight,
        };
      })()`);
      if (given.length > 0) {
        await shot(p, `package-${name}-top${sized}-${theme}`);
        // what the files gave, in view: their rows and the build's card
        await p.eval(
          `(document.querySelector("li[data-build]") ?? document.querySelector("li[data-offered]")).scrollIntoView({ block: "center" })`,
        );
      }
      await sleep(400);
      const facts = await p.eval(`(() => {
        const text = (el) => (el ? el.textContent.replace(/\\s+/g, " ").trim() : null);
        return {
          forms: {
            taken: [...document.querySelectorAll("[data-package-forms] li[data-taken], [data-package-forms] li[data-need]")].map(text),
            not_taken: [...document.querySelectorAll("[data-forms-not-taken] li")].map(text),
          },
          supported: [...document.querySelectorAll("li[data-supported]")].map(text),
          offered: [...document.querySelectorAll("li[data-offered]")].map((li) => ({
            name: li.dataset.offered,
            form: li.dataset.form ?? null,
            says: text(li.querySelector("span.text-xs")),
          })),
          builds: [...document.querySelectorAll("li[data-build]")].map((li) => ({
            build: li.dataset.build,
            files: [...li.querySelectorAll("li[data-file]")].map((f) => ({
              name: f.getAttribute("aria-label"),
              state: f.dataset.fileState,
              says: text(f.querySelector("[data-origin]")),
              add: text(f.querySelector("button")),
            })),
            note: text(li.querySelector('[role="note"]')),
            build_disabled: [...li.querySelectorAll("button")].find((x) => x.textContent.includes("Build"))?.disabled ?? null,
          })),
          sideways: document.documentElement.scrollWidth > window.innerWidth + 1,
        };
      })()`);
      await shot(p, `package-${name}${sized}-${theme}`);
      console.log(JSON.stringify({ package: name, theme, first, ...facts }));
    } finally {
      await b.close();
    }
  }
  return null;
};

// A phone built from the installer alone (`--installer FILE`: any installer the table lists) on the machine's core in
// the browser: its model's own-firmware build with the installer alone (the product file's row optional, *Build*
// enabled at once); the build under way; its end (the image kept and what it is said to be) and the model's list of
// built images. Each theme builds anew.
scenes["package-installer"] = async (srv, theme) => {
  const installer = opt("--installer");
  if (!installer) return "no --installer";
  const { b, p, errors } = await page(srv.url, theme, DESK);
  try {
    const support = await until(async () => (await p.state())?.support ?? null, 60000, "the firmware table");
    // the model whose build the installer is of: the first that lists a build (its identification says which)
    await toModel(p, support[0].product);
    await modelView(p, "package");
    await p.setFiles("ngfxe_firmware", [installer]);
    const s = await until(
      async () => {
        const x = await p.state();
        return x?.offered.length === 1 && x.offered[0].role !== null ? x : null;
      },
      300000,
      "the installer identified",
    );
    const build = s.offered[0].builds[0];
    const model = support.find((m) => m.builds.some((x) => x.build === build))?.product;
    if (model && model !== support[0].product) {
      await toModel(p, model);
      await modelView(p, "package");
    }
    const card = `li[data-build="${build}"]`;
    await until(() => p.eval(`!!document.querySelector('${card}')`), 30000, "the build's card");
    await shot(p, `pv2b-installer-alone-top${sized}-${theme}`);
    await p.eval(`document.querySelector('${card}').scrollIntoView({ block: "center" })`);
    const facts = await p.eval(`(() => {
      const li = document.querySelector('${card}');
      const text = (el) => (el ? el.textContent.replace(/\\s+/g, " ").trim() : null);
      const go = [...li.querySelectorAll("button")].find((x) => x.textContent.includes("Build"));
      return {
        files: [...li.querySelectorAll("li[data-file]")].map((f) => ({
          name: f.getAttribute("aria-label"),
          state: f.dataset.fileState,
          says: text(f.querySelector("[data-origin]")),
          add: text(f.querySelector("button")),
        })),
        build_enabled: go ? !go.disabled : null,
        note: text(li.querySelector('[role="note"]')),
        taken: [...document.querySelectorAll("[data-package-forms] li[data-taken], [data-package-forms] li[data-need]")].map(text),
        not_taken: [...document.querySelectorAll("[data-forms-not-taken] li")].map(text),
      };
    })()`);
    await shot(p, `pv2b-installer-alone${sized}-${theme}`);
    await clickSettled(p, `${card} button`, "Build");
    // a stage past the first: the build under way
    await until(
      async () => {
        const g = (await p.state())?.builds[build];
        if (g?.kind === "failed") throw new Error(`the build failed: ${g.why}`);
        return g?.kind === "running" && g.done >= 1 ? g : null;
      },
      1800000,
      "the build under way",
    );
    await p.eval(`document.querySelector('${card}').scrollIntoView({ block: "center" })`);
    await shot(p, `pv2b-building${sized}-${theme}`);
    const t0 = Date.now();
    const end = await until(
      async () => {
        const g = (await p.state())?.builds[build];
        if (g?.kind === "failed") throw new Error(`the build failed: ${g.why}`);
        return g && g.kind !== "running" ? g : null;
      },
      3600000,
      "the build's end",
    );
    await p.eval(`document.querySelector('${card}').scrollIntoView({ block: "center" })`);
    const kept = await p.eval(
      `document.querySelector('${card} [role="status"]')?.textContent.replace(/\\s+/g, " ").trim() ?? null`,
    );
    await shot(p, `pv2b-kept${sized}-${theme}`);
    // the model's images built, the new one among them
    const listed = await until(
      () =>
        p.eval(`(() => {
          const li = [...document.querySelectorAll("li[data-image]")].find((e) => e.dataset.image === ${JSON.stringify(end.key)});
          if (!li) return null;
          li.scrollIntoView({ block: "center" });
          return li.textContent.replace(/\\s+/g, " ").trim();
        })()`),
      60000,
      "the image among the model's",
    ).catch(() => null);
    await shot(p, `pv2b-kept-list${sized}-${theme}`);
    console.log(
      JSON.stringify({
        scene: "package-installer",
        theme,
        build,
        facts,
        end,
        kept,
        listed,
        secs: (Date.now() - t0) / 1000,
        errors,
      }),
    );
  } finally {
    await b.close();
  }
  return null;
};

/** The demo's phone `key` powered on by the address (`query`: the demo's options), on. */
async function demoPhone(srv, theme, key, query = "", view = DESK, kept = {}) {
  const { b, p } = await page(`${srv.url}?core=demo${query}&power=${encodeURIComponent(key)}`, theme, view, kept);
  await until(async () => ((await p.state())?.phone.powered ? true : null), 60000, "the demo phone on");
  return { b, p };
}

/** Stop's dialog asked for and standing still. */
async function stopAsked(p) {
  await askStop(p);
  await until(() => p.eval(`!!document.querySelector("[data-stop-dialog]")`), 10000, "Stop's dialog");
  await sleep(450);
}

// Stop's dialog on the demo's instance while it runs (the focus on each row, Tab by Tab), once it has switched itself
// off, on a flash image run as it is (no instance to delete), in a phone's window; a snapshot that could not be saved;
// and *Stop and delete this phone instance*, done (the instance gone, its image there) and refused by the core.
scenes.stop = async (srv, theme) => {
  const say = async (p, name) => {
    await shot(p, `stop-${name}${sized}-${theme}`);
    console.log(JSON.stringify({ stop: name, theme, ...(await stopDialog(p)) }));
  };
  {
    const { b, p } = await demoPhone(srv, theme, "phone:everyday");
    try {
      await stopAsked(p);
      await say(p, "running");
      // the keyboard's order: the default first, then each row, the one that keeps nothing, Cancel
      const rows = (await stopDialog(p)).rows.length;
      for (let i = 1; i <= rows; i++) {
        await p.key(TAB, true);
        await p.key(TAB, false);
        await sleep(150);
        const d = await stopDialog(p);
        await say(p, `focus-${i}-${String(d.focus).replace(/\W+/g, "-").toLowerCase()}`);
      }
      // given up; the phone switched off by its own key; asked again
      await p.key({ code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 }, true);
      await p.key({ code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 }, false);
      await until(() => p.eval(`!document.querySelector("[data-stop-dialog]")`), 5000, "the dialog given up");
      await openSection(p, "actions");
      await click(p, "[data-menu] button", "Switch on or off");
      await until(async () => ((await p.state())?.phone.powered === false ? true : null), 30000, "the phone off");
      await stopAsked(p);
      await say(p, "off");
    } finally {
      await b.close();
    }
  }
  {
    // no instance: a firmware image run as it is has nothing to delete
    const { b, p } = await demoPhone(srv, theme, "dies/ab12-0100/r3/final.nor");
    try {
      await stopAsked(p);
      await say(p, "image");
    } finally {
      await b.close();
    }
  }
  {
    const { b, p } = await demoPhone(srv, theme, "phone:everyday", "", MOBILE);
    try {
      await stopAsked(p);
      await say(p, "narrow");
    } finally {
      await b.close();
    }
  }
  {
    const { b, p } = await demoPhone(srv, theme, "phone:everyday", "&fail=snapshot");
    try {
      await stopAsked(p);
      await answerStop(p, "Save snapshot and stop");
      await until(async () => (await stopDialog(p))?.problem ?? null, 10000, "the dialog saying the snapshot failed");
      await sleep(400);
      await say(p, "snapshot-failed");
      console.log(JSON.stringify({ stop: "snapshot-failed", running: (await p.state()).phone.open }));
    } finally {
      await b.close();
    }
  }
  for (const [name, query] of [
    ["deleted", ""],
    ["delete-failed", "&fail=delete"],
  ]) {
    const { b, p } = await demoPhone(srv, theme, "phone:everyday", query);
    try {
      await stopAsked(p);
      await answerStop(p, "Stop and delete this phone instance");
      const s = await until(
        async () => {
          const st = await p.state();
          // (its deleting answered: the core's own notice comes first, then what the page says of it)
          return st &&
            !st.phone.open &&
            !st.closing &&
            st.removing === null &&
            /^Everyday phone is stopped/.test(st.message?.text ?? "")
            ? st
            : null;
        },
        30000,
        "what the page says of the deleting",
      );
      await sleep(400);
      await shot(p, `stop-${name}${sized}-${theme}`);
      console.log(
        JSON.stringify({
          stop: name,
          theme,
          message: s.message,
          listed: s.phones.some((ph) => ph.key === "phone:everyday"),
          image_here: s.firmwareImages.some((i) => i.key === "dies/cd34-0200/r1/final.nor"),
          route: s.route,
        }),
      );
    } finally {
      await b.close();
    }
  }
  return null;
};

// Three views every build shows, for a before and an after (`--dir` a build, `--out` its folder): the demo's model page
// on its two tabs, and Stop's dialog over the demo's running instance, using only the page's own controls.
scenes.compare = async (srv, theme) => {
  {
    const { b, p } = await page(`${srv.url}?core=demo`, theme, DESK);
    try {
      await toModel(p, "AB-12");
      await modelView(p, "image");
      await sleep(900);
      await shot(p, `compare-lists${sized}-${theme}`);
      await modelView(p, "package");
      await sleep(500);
      await shot(p, `compare-package${sized}-${theme}`);
      writeFileSync(join(out, "ab12_100.exe"), "a demo file\n");
      await p.setFiles("ngfxe_firmware", [join(out, "ab12_100.exe")]);
      await until(() => p.eval(`!!document.querySelector("li[data-build]")`), 10000, "the build's card");
      await p.eval(`document.querySelector("li[data-build]").scrollIntoView({ block: "center" })`);
      await sleep(500);
      await shot(p, `compare-package-installer${sized}-${theme}`);
    } finally {
      await b.close();
    }
  }
  {
    const { b, p } = await demoPhone(srv, theme, "phone:everyday");
    try {
      await stopAsked(p);
      await shot(p, `compare-stop${sized}-${theme}`);
    } finally {
      await b.close();
    }
  }
  return null;
};

/** The Configuration section's stage row in view (the menu's Configuration opened, the row scrolled to). */
async function stageRow(p) {
  await openSection(p, "config");
  await p.eval(`document.querySelector('[data-menu] [data-config-row="stage"]').scrollIntoView({ block: "center" })`);
  await sleep(250);
}

/** Sets a Configuration slider as the keyboard or pointer settles it: its value written, `input` and `change` sent
 *  (`which`: the end of its id: `strength`, `saturation`, `amount`). */
async function slide(p, which, percent) {
  const ok = await p.eval(`(() => {
    const el = document.querySelector('[data-menu] input[type="range"][id$="-${which}"]');
    if (!el || el.disabled) return false;
    el.value = ${JSON.stringify(String(percent))};
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
    return true;
  })()`);
  if (!ok) throw new Error(`no ${which} slider to set`);
  await sleep(250);
}

/** The stage's box and a little round it, device pixels: the phone and its light's reach. */
async function stageCrop(p, reach = 1.1) {
  const r = await p.eval(`(() => {
    const ph = document.querySelector("[data-phone-keys]").getBoundingClientRect();
    const st = document.querySelector("[data-phone-scroll]").getBoundingClientRect();
    const x0 = Math.max(st.left, ph.left - ph.width * ${reach});
    const x1 = Math.min(st.right, ph.right + ph.width * ${reach});
    const y0 = Math.max(st.top, ph.top - ph.width * ${reach});
    const y1 = Math.min(st.bottom, ph.bottom + ph.width * ${reach});
    return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
  })()`);
  const d = DESK.deviceScaleFactor;
  return [Math.round(r.x * d), Math.round(r.y * d), Math.round(r.w * d), Math.round(r.h * d)];
}

/** Sets the stage's light by hand, a colour per zone (the machine paused: the stage reads nothing and stays set): its
 *  level, and each zone's colour and lift. */
async function forceZones(p, level, zones) {
  await p.eval(`(() => {
    const stage = document.querySelector("[data-stage-lights]");
    const layer = stage.querySelector("[data-stage-light]");
    layer.style.opacity = ${JSON.stringify(String(level))};
    const halo = layer.querySelector("[data-stage-halo]");
    for (const [z, [colour, lift]] of Object.entries(${JSON.stringify(zones)})) {
      halo.style.setProperty("--c-" + z, colour);
      halo.style.setProperty("--k-" + z, String(lift));
    }
    stage.dataset.lit = "";
  })()`);
}

/** A light of several colours, to show what the saturation does: orange above, magenta right, blue below, green left.
 */
const VIVID = {
  top: ["rgb(255 150 40 / 1)", 1.35],
  right: ["rgb(255 70 170 / 1)", 1.55],
  bottom: ["rgb(70 120 255 / 1)", 1.8],
  left: ["rgb(60 215 140 / 1)", 1.25],
  centre: ["rgb(215 160 225 / 1)", 1.3],
};

// The stage's light at its sliders' ends and defaults: the 04.08 die's phone with its menu open, else the demo core's,
// the machine paused (no backlight times out), the Configuration section's stage row beside it. Strength and saturation
// each at 0 %, 100 % and 200 % with the other at 100 %, both at 200 %, and Minimal: the whole window and a crop of the
// stage (side by side in `stage-light-ends`), first with the screen's own light, then (`stage-light-hand-*`) with a
// light of several colours set by hand. With each, the stage's two properties, its marks and the halo's computed top
// colour.
scenes["stage-light"] = async (srv, theme) => {
  const { b, p } = die ? await page(srv.url, theme, DESK) : await demoPhone(srv, theme, DEMO_PHONE);
  try {
    if (die) {
      await bootToIdle(p);
      await tap(p, ENTER);
      for (let i = 0; i < 3; i++) {
        await tap(p, DOWN);
        await sleep(300);
      }
    }
    await settled(p, 6000);
    await altShift(p, KEYS.p);
    await until(async () => (await p.state())?.phone.paused === true, 10000, "the pause");
    await stageRow(p);
    const said = () =>
      p.eval(`(() => {
        const stage = document.querySelector("[data-stage-lights]");
        const halo = stage.querySelector("[data-stage-halo]");
        const cs = getComputedStyle(halo);
        return {
          strength: stage.style.getPropertyValue("--stage-light-strength") || null,
          saturation: stage.style.getPropertyValue("--stage-light-saturation") || null,
          off: stage.hasAttribute("data-light-off"),
          recoloured: stage.getAttribute("data-light-recoloured"),
          lit: stage.hasAttribute("data-lit"),
          ambient_shown: getComputedStyle(stage.querySelector("[data-stage-light]")).display !== "none",
          top: cs.getPropertyValue("--t").trim().slice(0, 90),
          kept: [localStorage.getItem("ngfxe.stage.strength"), localStorage.getItem("ngfxe.stage.saturation")],
          values: [...document.querySelectorAll('[data-menu] [data-stage-light-controls] output')].map((o) => o.textContent),
        };
      })()`);
    const ENDS = [
      [100, 100],
      [0, 100],
      [200, 100],
      [100, 0],
      [100, 200],
      [200, 200],
    ];
    /** The stage at each of the sliders' ends: the windows, and the stage's crops. */
    const ends = async (tag) => {
      const got = [];
      for (const [strength, saturation] of ENDS) {
        await slide(p, "strength", strength);
        await slide(p, "saturation", saturation);
        await pointerAway(p);
        await sleep(300);
        const name = `stage-light-${tag}s${strength}-c${saturation}${sized}-${theme}`;
        const shot = await grab(p);
        writeFileSync(join(out, `${name}.png`), shot.bytes);
        console.log(JSON.stringify({ shot: join(out, `${name}.png`), ...(await said()) }));
        got.push(cropOf(shot.pic, ...(await stageCrop(p)), 1));
      }
      return got;
    };
    // a light of several colours first, set by hand; then the screen's own again (the machine a moment running)
    const screens = await p.eval(`(() => {
      const stage = document.querySelector("[data-stage-lights]");
      const layer = stage.querySelector("[data-stage-light]");
      const halo = layer.querySelector("[data-stage-halo]");
      const zones = {};
      for (const z of ["top", "right", "bottom", "left", "centre"])
        zones[z] = [halo.style.getPropertyValue("--c-" + z), Number(halo.style.getPropertyValue("--k-" + z) || 1)];
      return { level: Number(layer.style.opacity || 0), zones };
    })()`);
    await forceZones(p, 0.9, VIVID);
    const vivid = await ends("hand-");
    writeFileSync(
      join(out, `stage-light-hand-ends${sized}-${theme}.png`),
      encodePng(beside(vivid), (raw) => deflateSync(raw)),
    );
    await forceZones(p, screens.level, screens.zones);
    const crops = await ends("");
    // Minimal: no sliders, and no line in their place; the stage is the one a light of no strength leaves
    await slide(p, "strength", 100);
    await slide(p, "saturation", 100);
    await themeMenu(p, "Minimal");
    await stageRow(p);
    await pointerAway(p);
    await sleep(500);
    const minimal = await grab(p);
    writeFileSync(join(out, `stage-light-minimal${sized}-${theme}.png`), minimal.bytes);
    console.log(JSON.stringify({ shot: join(out, `stage-light-minimal${sized}-${theme}.png`), ...(await said()) }));
    crops.push(cropOf(minimal.pic, ...(await stageCrop(p)), 1));
    writeFileSync(
      join(out, `stage-light-ends${sized}-${theme}.png`),
      encodePng(beside(crops), (raw) => deflateSync(raw)),
    );
    // a light of no strength against Minimal: the pixels of the stage's crop that differ outside the phone's own box
    // (none should)
    const [zero, min] = [crops[1], crops[crops.length - 1]];
    const [cx, cy] = await stageCrop(p);
    const box = await p.eval(`(() => {
      const b = document.querySelector("[data-phone-keys]").getBoundingClientRect();
      return { x: b.left, y: b.top, w: b.width, h: b.height };
    })()`);
    const d = DESK.deviceScaleFactor;
    const phone = {
      x0: box.x * d - cx - 2,
      x1: (box.x + box.w) * d - cx + 2,
      y0: box.y * d - cy - 2,
      y1: (box.y + box.h) * d - cy + 2,
    };
    let differ = 0;
    let pixels = 0;
    if (zero.width === min.width && zero.height === min.height) {
      for (let y = 0; y < zero.height; y++) {
        for (let x = 0; x < zero.width; x++) {
          if (x >= phone.x0 && x < phone.x1 && y >= phone.y0 && y < phone.y1) continue;
          pixels++;
          const i = (y * zero.width + x) * 3;
          if (zero.rgb[i] !== min.rgb[i] || zero.rgb[i + 1] !== min.rgb[i + 1] || zero.rgb[i + 2] !== min.rgb[i + 2])
            differ++;
        }
      }
    } else differ = -1;
    console.log(JSON.stringify({ stage_light: "strength 0 against Minimal", theme, pixels, differ }));
    await themeMenu(p, "Dynamic");
  } finally {
    await b.close();
  }
  return null;
};

/** The dither's kinds (`src/model/screen/ditherSettings.ts`), today's first. */
const DITHER_KINDS = ["blue", "white", "ordered", "coarse", "none"];

/** The dither's kind chosen in the developer options (the menu's Developer section, open), and on the stage. */
async function ditherKind(p, kind, amount = 100) {
  await p.eval(`(() => {
    const s = document.querySelector('[data-menu] select[name="dither_kind"]');
    s.value = ${JSON.stringify(kind)};
    s.dispatchEvent(new Event("change", { bubbles: true }));
  })()`);
  if (kind !== "none") await slide(p, "amount", amount);
  const want = kind === "blue" && amount === 100 ? null : amount === 0 ? "none" : kind;
  await until(
    () =>
      p.eval(
        `(document.querySelector("[data-stage-lights]").dataset.dither ?? null) === ${JSON.stringify(want)} && "dithered" in document.querySelector("[data-stage-lights]").dataset`,
      ),
    15000,
    `the ${kind} dither on the stage`,
  );
  await sleep(350);
}

// The developer options (the menu's last section, after Logs): off (`developer-off`, `developer-off-rail`: the
// Configuration switch, six sections, six rail icons); on (`developer-on-config`, `developer-on`, `developer-on-rail`:
// a seventh section, Developer, with the dither's controls), with what the menu holds beside each; then each dither
// kind on the Screen light stage under a dim light set by hand (the phone paused): the whole window and a close crop
// above the phone at twice the size with its levels stretched, stacked in `developer-kinds`.
scenes.developer = async (srv, theme) => {
  const { b, p } = die ? await page(srv.url, theme, DESK) : await demoPhone(srv, theme, DEMO_PHONE);
  try {
    if (die) await bootToIdle(p);
    /** What the menu holds: its headers (or its rail's icons), the open one, the switch, the developer's controls. */
    const menu = () =>
      p.eval(`(() => {
        const m = document.querySelector("[data-menu]");
        const sw = document.querySelector('[data-developer-switch] [role="switch"]');
        return {
          shape: m.dataset.menu,
          sections: [...m.querySelectorAll("[data-section]")].map((b) => b.dataset.section),
          open: m.dataset.menuOpen ?? m.querySelector('[aria-current="true"]')?.dataset.section ?? "none",
          switch_on: sw ? sw.getAttribute("aria-checked") === "true" : null,
          line: document.querySelector("[data-developer-line]")?.textContent ?? null,
          developer_controls: !!document.querySelector("[data-menu] [data-dither-controls]"),
          kept: [localStorage.getItem("ngfxe.developer"), localStorage.getItem("ngfxe.menu.section")],
        };
      })()`);
    const say = async (name) => {
      await pointerAway(p);
      await sleep(250);
      await shot(p, `developer-${name}${sized}-${theme}`);
      console.log(JSON.stringify({ developer: name, theme, ...(await menu()) }));
    };
    const rail = async (name) => {
      await click(p, '[data-menu="rail"] [data-menu-toggle]');
      await until(() => p.eval(`!document.querySelector('[data-menu="expanded"]')`), 5000, "the rail alone");
      // (the rail's foot has the keyboard, and so its tooltip: not this picture's subject)
      await p.eval(`document.activeElement?.blur()`);
      await say(name);
      await click(p, '[data-menu="rail"] [data-menu-toggle]');
      await until(() => p.eval(`!!document.querySelector('[data-menu="expanded"]')`), 5000, "the menu");
    };
    // (the section's end: the switch is its last thing)
    const toSwitch = () => p.eval(`document.querySelector("[data-menu] [data-menu-scroll]").scrollTop = 1e6`);
    await openSection(p, "config");
    await toSwitch();
    await say("off");
    await rail("off-rail");
    // on: the eighth header comes, the menu stays where it was
    await toSwitch();
    await click(p, '[data-menu] [data-developer-switch] [role="switch"]');
    await until(
      () => p.eval(`!!document.querySelector('[data-menu="expanded"] [data-section="developer"]')`),
      5000,
      "the Developer section's header",
    );
    await toSwitch();
    await say("on-config");
    await openSection(p, "developer");
    await until(() => p.eval(`!!document.querySelector("[data-menu] [data-dither-controls]")`), 5000, "its controls");
    await say("on");
    await rail("on-rail");
    await altShift(p, KEYS.p);
    await until(async () => (await p.state())?.phone.paused === true, 10000, "the pause");
    await forceLight(p, 0.22, "rgb(64 96 255 / 1)", 2);
    const at = await p.eval(`(() => {
      const r = (el) => { const b = el.getBoundingClientRect(); return { x: b.left, y: b.top, w: b.width, h: b.height }; };
      return { phone: r(document.querySelector("[data-phone-keys]")), stage: r(document.querySelector("[data-phone-scroll]")) };
    })()`);
    const d = DESK.deviceScaleFactor;
    const cx = Math.round((at.phone.x + at.phone.w / 2 - at.phone.w * 0.8) * d);
    const cy = Math.round(Math.max(at.stage.y + 40, at.phone.y - 36) * d);
    const [w, h] = [160, 80];
    const crops = [];
    let levels = null;
    for (const kind of DITHER_KINDS) {
      await ditherKind(p, kind);
      await pointerAway(p);
      const got = await grab(p);
      writeFileSync(join(out, `developer-${kind}${sized}-${theme}.png`), got.bytes);
      if (levels === null) {
        const around = lineOf(got.pic, cx - w / 2, cy, cx + w / 2, cy).flat();
        levels = [Math.min(...around) - 4, Math.max(...around) + 4];
      }
      const crop = cropOf(got.pic, cx - w / 2, cy - h / 2, w, h, 2, ...levels);
      writeFileSync(
        join(out, `developer-${kind}${sized}-${theme}-crop.png`),
        encodePng(crop, (raw) => deflateSync(raw)),
      );
      crops.push(crop);
      console.log(
        JSON.stringify({
          developer: kind,
          theme,
          line: await p.eval(`document.querySelector("[data-menu] [data-dither-line]")?.textContent ?? null`),
          on_stage: await p.eval(`document.querySelector("[data-stage-lights]").dataset.dither ?? null`),
        }),
      );
    }
    writeFileSync(
      join(out, `developer-kinds${sized}-${theme}.png`),
      encodePng(stacked(crops), (raw) => deflateSync(raw)),
    );
    await ditherKind(p, "blue");
  } finally {
    await b.close();
  }
  return null;
};

// The dither kinds, measured as `scenes.dither` measures: the phone paused, Screen light under the dim and the bright
// light set by hand, Minimal's floor; along the same lines, for each kind (and each of `--amounts`, percentages, 100 by
// default) the runs of one colour (the longest, and the one a random pixel lies in) and how far the line's mean stands
// from the undithered stage's.
scenes["dither-kinds"] = async (srv, theme) => {
  const amounts = (opt("--amounts") ?? "100").split(",").map(Number);
  const { b, p } = die
    ? await page(srv.url, theme, DESK, { "ngfxe.developer": "on" })
    : await demoPhone(srv, theme, DEMO_PHONE, "", DESK, { "ngfxe.developer": "on" });
  try {
    if (die) await bootToIdle(p);
    await openSection(p, "developer");
    await altShift(p, KEYS.p);
    await until(async () => (await p.state())?.phone.paused === true, 10000, "the pause");
    const dpr = DESK.deviceScaleFactor;
    for (const [preset, lights] of [
      [
        "Dynamic",
        [
          ["bright", 0.9, "rgb(255 255 255 / 1)", 1],
          ["dim", 0.22, "rgb(64 96 255 / 1)", 2],
        ],
      ],
      ["Minimal", [["floor"]]],
    ]) {
      await themeMenu(p, preset);
      await pointerAway(p);
      const at = await p.eval(`(() => {
        const r = (el) => { const b = el.getBoundingClientRect(); return { x: b.left, y: b.top, w: b.width, h: b.height }; };
        const lights = document.querySelector("[data-stage-lights]");
        return {
          phone: r(document.querySelector("[data-phone-keys]")),
          stage: r(document.querySelector("[data-phone-scroll]")),
          floor: parseFloat(lights.style.getPropertyValue("--floor")),
        };
      })()`);
      const px = (v) => Math.round(v * dpr);
      const ph = at.phone;
      const st = at.stage;
      const lines =
        preset === "Dynamic"
          ? {
              above: [
                px(Math.max(st.x + 8, ph.x + ph.w / 2 - ph.w * 1.4)),
                px(Math.max(st.y + 10, ph.y - 36)),
                px(Math.min(st.x + st.w - 8, ph.x + ph.w / 2 + ph.w * 1.4)),
                px(Math.max(st.y + 10, ph.y - 36)),
              ],
              left: [
                px(ph.x - 70),
                px(Math.max(st.y + 8, ph.y - ph.h * 0.3)),
                px(ph.x - 70),
                px(Math.min(st.y + st.h - 8, ph.y + ph.h * 1.2)),
              ],
            }
          : { floor: [px(ph.x - 30), px(ph.y + at.floor + 5), px(ph.x + ph.w + 30), px(ph.y + at.floor + 5)] };
      for (const [light, level, colour, lift] of lights) {
        if (preset === "Dynamic") await forceLight(p, level, colour, lift);
        let bare = null;
        for (const kind of ["none", ...DITHER_KINDS.filter((k) => k !== "none")]) {
          for (const amount of kind === "none" ? [100] : amounts) {
            await ditherKind(p, kind, amount);
            if (preset === "Dynamic") await forceLight(p, level, colour, lift);
            await pointerAway(p);
            const got = await grab(p);
            if (kind === "none") bare = got;
            for (const [name, l] of Object.entries(lines)) {
              const line = lineOf(got.pic, ...l);
              const r1 = (v) => Math.round(v * 100) / 100;
              console.log(
                JSON.stringify({
                  dither_kind: kind,
                  amount,
                  theme,
                  dppx: dpr,
                  stage: preset.toLowerCase(),
                  light,
                  line: name,
                  runs: runsOf(line),
                  mean_shift: r1(meanShift(lineOf(bare.pic, ...l), line)),
                }),
              );
            }
          }
        }
      }
    }
    await themeMenu(p, "Dynamic");
    await ditherKind(p, "blue");
  } finally {
    await b.close();
  }
  return null;
};

// The banding test strip and the dither exaggerated (its steps of one to five levels are too small to judge by eye):
// the developer options on, *Banding test strip* on, the phone paused; each dither kind at 100 %, as it is and with
// *Exaggerate ×20*: the whole window (`strip-<kind>[-x20]`) and the strip alone at twice the size on a 1-dppx window
// (`…-crop`), the crops in a board (`strip-board`); with each, the runs of one colour along the strip's middle either
// side of the phone (`src/model/screen/banding.ts`): the bands the eye sees.
scenes["dither-strip"] = async (srv, theme) => {
  const { b, p } = die
    ? await page(srv.url, theme, DESK, { "ngfxe.developer": "on" })
    : await demoPhone(srv, theme, DEMO_PHONE, "", DESK, { "ngfxe.developer": "on" });
  try {
    if (die) await bootToIdle(p);
    await openSection(p, "developer");
    await altShift(p, KEYS.p);
    await until(async () => (await p.state())?.phone.paused === true, 10000, "the pause");
    /** A switch of the dither's group (`data-dither-look`) set on or off. */
    const toggle = async (name, on) => {
      const sel = JSON.stringify(`[data-menu] [data-dither-look="${name}"] [role="switch"]`);
      const is = () => p.eval(`document.querySelector(${sel})?.getAttribute("aria-checked") === "true"`);
      if ((await is()) !== on) {
        await p.eval(`document.querySelector(${sel}).click()`);
      }
      await until(async () => ((await is()) === on ? true : null), 5000, `${name} ${on ? "on" : "off"}`);
    };
    await toggle("strip", true);
    await until(() => p.eval(`!!document.querySelector("[data-stage-strip]")`), 5000, "the strip on the stage");
    const dpr = DESK.deviceScaleFactor;
    const zoom = dpr < 2 ? 2 : 1;
    const board = [];
    for (const kind of DITHER_KINDS) {
      const row = [];
      for (const x20 of kind === "none" ? [false] : [false, true]) {
        if (!x20) {
          await toggle("exaggerate", false);
          await p.eval(`(() => {
            const s = document.querySelector('[data-menu] select[name="dither_kind"]');
            s.value = ${JSON.stringify(kind)};
            s.dispatchEvent(new Event("change", { bubbles: true }));
          })()`);
        } else await toggle("exaggerate", true);
        const want = kind === "blue" && !x20 ? null : kind;
        await until(
          () =>
            p.eval(`(() => {
              const s = document.querySelector("[data-stage-lights]");
              return (s.dataset.dither ?? null) === ${JSON.stringify(want)} &&
                (s.dataset.ditherGain ?? null) === ${JSON.stringify(x20 ? "20" : null)} && "dithered" in s.dataset;
            })()`),
          15000,
          `the ${kind} dither${x20 ? " ×20" : ""} on the stage`,
        );
        await pointerAway(p);
        const got = await grab(p);
        const name = `strip-${kind}${x20 ? "-x20" : ""}${sized}-${theme}`;
        writeFileSync(join(out, `${name}.png`), got.bytes);
        const at = await p.eval(`(() => {
          const r = (el) => { const b = el.getBoundingClientRect(); return { x: b.left, y: b.top, w: b.width, h: b.height }; };
          return {
            strip: r(document.querySelector("[data-stage-strip]")),
            phone: r(document.querySelector("[data-phone-keys]")),
            stage: r(document.querySelector("[data-phone-scroll]")),
          };
        })()`);
        const px = (v) => Math.round(v * dpr);
        const x0 = px(Math.max(at.strip.x, at.stage.x));
        const x1 = px(Math.min(at.strip.x + at.strip.w, at.stage.x + at.stage.w));
        const y0 = px(at.strip.y);
        const h = px(at.strip.h);
        const crop = cropOf(got.pic, x0, y0, x1 - x0, h, zoom);
        writeFileSync(
          join(out, `${name}-crop.png`),
          encodePng(crop, (raw) => deflateSync(raw)),
        );
        row.push(crop);
        const mid = y0 + Math.floor(h / 2);
        const sides = {
          left: lineOf(got.pic, x0, mid, px(at.phone.x) - 1, mid),
          right: lineOf(got.pic, px(at.phone.x + at.phone.w) + 1, mid, x1 - 1, mid),
        };
        for (const [side, line] of Object.entries(sides)) {
          console.log(
            JSON.stringify({ strip: kind, x20, theme, dppx: dpr, side, runs: runsOf(line), mean: meanOf(line) }),
          );
        }
      }
      board.push(row.length === 1 ? row[0] : beside(row));
    }
    writeFileSync(
      join(out, `strip-board${sized}-${theme}.png`),
      encodePng(stacked(board), (raw) => deflateSync(raw)),
    );
    await toggle("exaggerate", false);
    await toggle("strip", false);
  } finally {
    await b.close();
  }
  return null;
};

/** The phones and the tablet people open the app on (CSS pixels, device pixels per CSS pixel) and the safe areas a page
 *  laid under their bars gets (a home-screen app's: the status bar or notch, the home bar), portrait and landscape,
 *  `[top, right, bottom, left]`. */
const DEVICES = [
  { id: "iphone-se", w: 375, h: 667, dpr: 2, portrait: [20, 0, 0, 0], landscape: [0, 0, 0, 0] },
  { id: "iphone-15", w: 390, h: 844, dpr: 3, portrait: [47, 0, 34, 0], landscape: [0, 47, 21, 47] },
  { id: "iphone-pro-max", w: 430, h: 932, dpr: 3, portrait: [59, 0, 34, 0], landscape: [0, 59, 21, 59] },
  { id: "android", w: 412, h: 915, dpr: 2.625, portrait: [24, 0, 0, 0], landscape: [0, 0, 0, 0] },
  { id: "ipad", w: 820, h: 1180, dpr: 2, portrait: [24, 0, 20, 0], landscape: [24, 0, 20, 0] },
];

/** iOS's Safari, as a phone's window's browser (the offer to add the app to the home screen is its own). */
const IOS_SAFARI =
  "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";

/** A device's window in an orientation: its metrics, touch, and its safe areas. */
function deviceView(d, orient) {
  const land = orient === "landscape";
  const [top, right, bottom, left] = d[orient];
  return {
    width: land ? d.h : d.w,
    height: land ? d.w : d.h,
    deviceScaleFactor: d.dpr,
    mobile: true,
    screenOrientation: { type: land ? "landscapePrimary" : "portraitPrimary", angle: land ? 90 : 0 },
    safe: { top, right, bottom, left },
    standalone: args.includes("--standalone"),
  };
}

/** A finger's tap at a point. */
async function touch(p, x, y, hold = 60) {
  await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
  await sleep(hold);
  await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
}

/** A finger's tap on the first element shown that matches `selector` and whose words start with `text` (or whose
 *  aria-label is it). */
async function touchOn(p, selector, text = "") {
  const r = await p.eval(`(() => {
    const el = [...document.querySelectorAll(${JSON.stringify(selector)})].find(
      (e) =>
        e.getClientRects().length > 0 &&
        (e.textContent.trim().startsWith(${JSON.stringify(text)}) || e.getAttribute("aria-label") === ${JSON.stringify(text)}),
    );
    if (!el) return null;
    const b = el.getBoundingClientRect();
    return { x: b.left + b.width / 2, y: b.top + b.height / 2 };
  })()`);
  if (!r) throw new Error(`no ${selector} "${text}" to touch`);
  await touch(p, r.x, r.y);
}

const ESCAPE = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };

/** Escape pressed until no menu, sheet or dialog stands over the page (three times at most). */
async function closeAll(p) {
  for (let i = 0; i < 3; i++) {
    const open = await p.eval(`!!document.querySelector('[role="menu"], [role="dialog"], [role="alertdialog"]')`);
    if (!open) return;
    await p.key(ESCAPE, true);
    await p.key(ESCAPE, false);
    await sleep(350);
  }
}

/** What a phone's window shows, measured in the page: the window (layout viewport and `innerWidth`), its safe areas,
 *  the phone's scale, box and share of the stage, any sideways scroll, the controls a finger finds small (under 44 px,
 *  the phone's keys apart), every menu, sheet and dialog shown and whether it fits the window, whether the bars' and
 *  rail's controls stand clear of the safe areas, and text fields under 16 px (iOS zooms into those). */
function phoneFacts(p) {
  return p.eval(`(() => {
    const vw = document.documentElement.clientWidth;
    const vh = document.documentElement.clientHeight;
    const probe = document.createElement("div");
    probe.style.cssText =
      "position:fixed;padding:env(safe-area-inset-top) env(safe-area-inset-right) env(safe-area-inset-bottom) env(safe-area-inset-left)";
    document.body.append(probe);
    const cs = getComputedStyle(probe);
    const safe = [cs.paddingTop, cs.paddingRight, cs.paddingBottom, cs.paddingLeft].map(parseFloat);
    probe.remove();
    // shown: a box larger than a pixel (what is left to assistive technology alone is one), not hidden
    const seen = (el) => {
      const r = el.getBoundingClientRect();
      return r.width > 1 && r.height > 1 && !el.closest(".sr-only, [aria-hidden='true'], [inert]");
    };
    const name = (el) => (el.getAttribute("aria-label") ?? el.textContent ?? "").trim().replace(/\\s+/g, " ").slice(0, 40);
    const box = (el) => {
      if (!el) return null;
      const r = el.getBoundingClientRect();
      return [r.left, r.top, r.width, r.height].map((v) => Math.round(v));
    };
    const targets = [
      ...document.querySelectorAll(
        'button, a[href], input:not([type="hidden"]), select, textarea, [role^="menuitem"], [role="tab"], [role="switch"]',
      ),
    ].filter((el) => seen(el) && !el.closest("[data-phone-keys]"));
    const small = targets
      .map((el) => [el, el.getBoundingClientRect()])
      .filter(([, b]) => Math.min(b.width, b.height) < 43.5)
      .map(([el, b]) => name(el) + " " + Math.round(b.width) + "x" + Math.round(b.height));
    const outside = (b) => b.left < -0.5 || b.top < -0.5 || b.right > vw + 0.5 || b.bottom > vh + 0.5;
    const pops = [...document.querySelectorAll('[role="menu"], [role="dialog"], [role="alertdialog"]')]
      .filter(seen)
      .map((el) => ({ what: el.getAttribute("role") + " " + name(el).slice(0, 20), box: box(el), outside: outside(el.getBoundingClientRect()) }));
    // whether a bar's controls stand clear of the safe areas (and within its own box: none cut by a scroll): true, or
    // the names of those that do not; null where it has none
    const clear = (el) => {
      if (!el) return null;
      const own = el.getBoundingClientRect();
      const kids = [...el.querySelectorAll("button, h1, a[href], [data-hint]")].filter(seen);
      if (kids.length === 0) return null;
      const out = kids.filter((k) => {
        const b = k.getBoundingClientRect();
        return !(
          b.top >= Math.max(safe[0], own.top) - 0.5 &&
          b.right <= Math.min(vw - safe[1], own.right) + 0.5 &&
          b.bottom <= Math.min(vh - safe[2], own.bottom) + 0.5 &&
          b.left >= Math.max(safe[3], own.left) - 0.5
        );
      });
      return out.length === 0 ? true : out.map(name);
    };
    const stage = document.querySelector("[data-phone-scroll]");
    const phone = document.querySelector("[data-phone-keys]");
    const sb = stage?.getBoundingClientRect();
    const pb = phone?.getBoundingClientRect();
    const zooms = [...document.querySelectorAll("input, select, textarea")]
      .filter((el) => seen(el) && !["checkbox", "radio", "range", "file", "hidden"].includes(el.type))
      .filter((el) => parseFloat(getComputedStyle(el).fontSize) < 16)
      .map((el) => (el.name || el.type || el.tagName) + " " + getComputedStyle(el).fontSize);
    return {
      window: [vw, vh, devicePixelRatio],
      standalone: matchMedia("(display-mode: standalone)").matches,
      immersive: document.querySelector("[data-immersive]")?.dataset.immersive ?? "off",
      // the stage's corner clear of the status bar where it shows (the immersive view's bars back over the stage):
      // true, or the names of those it stands over
      corners_clear: (() => {
        const f = document.querySelector("footer");
        if (!f || f.closest("[inert]")) return null;
        const top = f.getBoundingClientRect().top;
        const under = [...document.querySelectorAll("[data-stage-corner] button")]
          .filter((el) => seen(el) && el.getBoundingClientRect().bottom > top + 0.5)
          .map(name);
        return under.length === 0 ? true : under;
      })(),
      inner: [innerWidth, innerHeight],
      safe,
      scale: window.__ngfxe?.state()?.phone?.scale ?? null,
      phone: box(phone),
      stage: box(stage),
      fill: sb && pb ? Math.round(100 * Math.max(pb.width / sb.width, pb.height / sb.height)) : null,
      page_scrolls_x: document.documentElement.scrollWidth > vw,
      small_targets: small.length,
      small: small.slice(0, 16),
      pops,
      header_clear: clear(document.querySelector("header")),
      footer_clear: clear(document.querySelector("footer")),
      rail_clear: clear(document.querySelector('[data-menu="rail"]')),
      zooms,
    };
  })()`);
}

/** The app on the phones' and the tablet's windows (`DEVICES`; `--devices ID,…`, `--orient portrait|landscape`), each
 *  with touch and its safe areas: Home; the demo core's phone running; its Phone and View menus by a finger, with a
 *  submenu of each; the side menu; a dialog that takes text; the page pinch-zoomed to twice; turned and back; then the
 *  immersive view (the device's default, turned on where off, the bars back at the handle). With --die, the die's phone
 *  at its idle screen and its View menu. A shot and a line of `phoneFacts` each. */
scenes.phones = async (srv, theme) => {
  const ids = opt("--devices")?.split(",") ?? null;
  const orients = (opt("--orient") ?? "portrait,landscape").split(",");
  for (const d of DEVICES) {
    if (ids && !ids.includes(d.id)) continue;
    for (const o of orients) {
      const view = deviceView(d, o);
      const tag = `phones-${d.id}-${o}`;
      const log = async (p, what) => {
        await shot(p, `${tag}-${what}-${theme}`);
        console.log(JSON.stringify({ phones: `${tag}-${what}-${theme}`, ...(await phoneFacts(p)) }));
      };
      {
        const { b, p } = await page(`${srv.url}?core=demo`, theme, view);
        try {
          await log(p, "home");
        } finally {
          await b.close();
        }
      }
      // Home once a phone has run here, in iOS Safari: the offer to add the app to the home screen, above the status
      // bar
      if (d.id.startsWith("iphone") || d.id === "ipad") {
        const ios = { ...view, ua: IOS_SAFARI };
        const { b, p } = await page(`${srv.url}?core=demo`, theme, ios, { "ngfxe.install.ran": "1" });
        try {
          await sleep(500);
          await log(p, "home-offer");
          console.log(
            JSON.stringify({
              phones: `${tag}-home-offer-place-${theme}`,
              offer: await p.eval(`(() => {
                const o = document.querySelector("[data-install-offer]");
                const f = document.querySelector("footer");
                if (!o) return null;
                const ob = o.getBoundingClientRect();
                return { box: [ob.left, ob.top, ob.width, ob.height].map(Math.round), above_bar: !f || ob.bottom <= f.getBoundingClientRect().top + 0.5 };
              })()`),
            }),
          );
        } finally {
          await b.close();
        }
      }
      // (the app's usual view: its bars shown, whatever the device's default — the immersive view's turn is below)
      const { b, p } = await page(demoUrl(srv), theme, view, { "ngfxe.immersive": "off" });
      try {
        await until(async () => ((await p.state())?.phone.powered ? true : null), 60000, "the demo phone on");
        await log(p, "phone");
        // the shell's menus: a phone's View sheet and menu sheet at the stage's foot; a tablet's top bar's menus as
        // sheets; a desktop's menu bar
        const shell = await p.eval(`document.querySelector("[data-shell]")?.dataset.shell ?? null`);
        if (shell === "phone") {
          await touchOn(p, "[data-phone-controls] [data-stage-view]");
          await until(() => p.eval(`!!document.querySelector("[data-view-sheet]")`), 5000, "the View sheet");
          await sleep(500);
          await log(p, "menu-view");
          await closeAll(p);
          await touchOn(p, '[data-menu-toggle="controls"]');
          await until(() => p.eval(`!!document.querySelector('[data-menu="sheet"]')`), 5000, "the menu's sheet");
          await sleep(500);
          await log(p, "menu-side");
          await touchOn(p, '[data-menu="sheet"] button', "Incoming text message");
        } else {
          const titles = shell === "tablet" ? "[data-tablet-menus] button" : '[role="menubar"] [role="menuitem"]';
          for (const title of ["Phone", "View"]) {
            await touchOn(p, titles, title);
            await until(() => p.eval(`!!document.querySelector('[role="menu"]')`), 5000, `the ${title} menu`);
            await log(p, `menu-${title.toLowerCase()}`);
            const sub = await p.eval(`!!document.querySelector('[role="menu"] [aria-haspopup="menu"]')`);
            if (sub) {
              await touchOn(p, '[role="menu"] [aria-haspopup="menu"]');
              await sleep(300);
              await log(p, `menu-${title.toLowerCase()}-sub`);
            }
            await closeAll(p);
          }
          await touchOn(p, titles, "Phone");
          await until(() => p.eval(`!!document.querySelector('[role="menu"]')`), 5000, "the Phone menu");
          await touchOn(p, '[role="menu"] [role="menuitem"]', "Incoming text message");
        }
        await until(() => p.eval(`!!document.querySelector('[role="dialog"] input')`), 5000, "the message's dialog");
        await log(p, "sms");
        await closeAll(p);
        // a pinch to twice the size: the phone's scale and the window as the page reads them, then as it was
        const before = await phoneFacts(p);
        await p.send("Emulation.setPageScaleFactor", { pageScaleFactor: 2 });
        await sleep(800);
        const zoomed = await phoneFacts(p);
        await p.send("Emulation.setPageScaleFactor", { pageScaleFactor: 1 });
        await sleep(800);
        // … and as iOS Safari reports one: its `innerWidth` and `innerHeight` are the visual viewport's, which the
        // pinch halves, with a resize (Chrome's stay the layout viewport's)
        await p.eval(`(() => {
          const [w, h] = [innerWidth, innerHeight];
          window.__keptViewport = ["innerWidth", "innerHeight"].map((k) => [k, Object.getOwnPropertyDescriptor(window, k)]);
          Object.defineProperty(window, "innerWidth", { configurable: true, get: () => w / 2 });
          Object.defineProperty(window, "innerHeight", { configurable: true, get: () => h / 2 });
          dispatchEvent(new Event("resize"));
        })()`);
        await sleep(800);
        const ios = await phoneFacts(p);
        await p.eval(`(() => {
          for (const [k, d] of window.__keptViewport) {
            if (d) Object.defineProperty(window, k, d);
            else delete window[k];
          }
          dispatchEvent(new Event("resize"));
        })()`);
        await sleep(800);
        console.log(
          JSON.stringify({
            phones: `${tag}-pinch-${theme}`,
            scale: [before.scale, zoomed.scale, ios.scale],
            inner: [before.inner, zoomed.inner, ios.inner],
            window: [before.window, zoomed.window, ios.window],
          }),
        );
        // turned to the other orientation, and back
        const other = deviceView(d, o === "portrait" ? "landscape" : "portrait");
        await p.send("Emulation.setDeviceMetricsOverride", metricsOf(other));
        await p.send("Emulation.setSafeAreaInsetsOverride", { insets: other.safe }).catch(() => {});
        await sleep(1000);
        await log(p, "turned");
        await p.send("Emulation.setDeviceMetricsOverride", metricsOf(view));
        await p.send("Emulation.setSafeAreaInsetsOverride", { insets: view.safe }).catch(() => {});
        await sleep(1000);
        const again = await phoneFacts(p);
        console.log(JSON.stringify({ phones: `${tag}-turned-back-${theme}`, scale: [before.scale, again.scale] }));
      } finally {
        await b.close();
      }
      // the immersive view: the device's default, turned on from the View menu where off (the bars away, the stage the
      // whole window), and the bars back over the stage at the handle
      {
        const { b, p } = await page(demoUrl(srv), theme, view);
        try {
          await until(async () => ((await p.state())?.phone.powered ? true : null), 60000, "the demo phone on");
          await sleep(600);
          const first = await p.eval(`document.querySelector("[data-immersive]")?.dataset.immersive ?? "off"`);
          console.log(JSON.stringify({ phones: `${tag}-immersive-default-${theme}`, immersive: first }));
          if (first === "off") {
            await touchOn(p, '[role="menubar"] [role="menuitem"]', "View");
            await until(() => p.eval(`!!document.querySelector('[role="menu"]')`), 5000, "the View menu");
            await touchOn(p, '[role="menu"] [role="menuitemcheckbox"]', "Immersive view");
            await until(
              () => p.eval(`document.querySelector("[data-immersive]")?.dataset.immersive === "on"`),
              5000,
              "the immersive view",
            );
            await sleep(800);
          }
          await log(p, "immersive");
          await touchOn(p, "[data-bars-handle]", "Show bars");
          await sleep(500);
          await log(p, "immersive-peek");
        } finally {
          await b.close();
        }
      }
      // --die: the die's phone run to its idle screen with its photo, and its View menu opened with a finger
      if (die) {
        // (the stand-in DSP: the phone at its idle screen sooner, the same face)
        const { b: b2, p: p2 } = await page(`${srv.url}?dsp=hle`, theme, view);
        try {
          await bootToIdle(p2);
          await log(p2, "die");
          await touchOn(p2, '[role="menubar"] [role="menuitem"]', "View");
          await until(() => p2.eval(`!!document.querySelector('[role="menu"]')`), 5000, "the View menu");
          await log(p2, "die-menu-view");
          await closeAll(p2);
        } finally {
          await b2.close();
        }
      }
    }
  }
  return null;
};

/** Every frame the compositor showed while `run` ran (the DevTools' screencast), as PNGs in `into`, with each frame's
 *  time and window size (`frames.json`); returns their count. */
async function framesOf(b, p, into, run) {
  mkdirSync(into, { recursive: true });
  const kept = [];
  const off = b.cdp.on((m) => {
    if (m.method !== "Page.screencastFrame" || m.sessionId !== p.sessionId) return;
    const i = kept.length;
    const md = m.params.metadata;
    kept.push({ i, t: md.timestamp, w: md.deviceWidth, h: md.deviceHeight });
    writeFileSync(join(into, `${String(i).padStart(4, "0")}.png`), Buffer.from(m.params.data, "base64"));
    p.send("Page.screencastFrameAck", { sessionId: m.params.sessionId }).catch(() => {});
  });
  await p.send("Page.startScreencast", { format: "png", everyNthFrame: 1 });
  try {
    await run();
  } finally {
    await p.send("Page.stopScreencast").catch(() => {});
    off();
  }
  writeFileSync(join(into, "frames.json"), JSON.stringify(kept));
  return kept.length;
}

/** The window dragged from one size to another (the DevTools' window metrics, `view`'s others kept), a step every
 *  `ms`, then held still `hold` ms. */
async function drag(p, view, from, to, steps, ms, hold) {
  for (let i = 0; i <= steps; i++) {
    const k = i / steps;
    const width = Math.round(from[0] + (to[0] - from[0]) * k);
    const height = Math.round(from[1] + (to[1] - from[1]) * k);
    await p.send("Emulation.setDeviceMetricsOverride", { ...metricsOf(view), width, height });
    await sleep(ms);
  }
  await sleep(hold);
}

/** The stage's colour while frames are judged (`judgeFrames`): no photo, display or control has it, so an undrawn part
 *  of the phone shows it. */
const STAGE_MARK = [255, 0, 255];

/** The page made to be judged frame by frame: the stage one colour (`STAGE_MARK`: no floor, shadow, glow or dither) and
 *  the phone paused, so a frame's phone is all phone and none of the stage. */
async function judgeable(p) {
  await markStage(p);
  if (!(await p.state())?.phone.paused) await altShift(p, KEYS.p);
  await until(async () => ((await p.state())?.phone.paused ? true : null), 10000, "the phone paused");
  await sleep(800);
}

/** The stage one colour (`STAGE_MARK`): no floor, no shadow, no glow, no dither. */
async function markStage(p) {
  await p.eval(`(() => {
    const s = document.createElement("style");
    s.textContent = ":root, :root[data-mode] { --stage: rgb(${STAGE_MARK.join(" ")}) !important; --stage-floor: transparent !important; --shadow-photo-opacity: 0 !important; --focus-glow-level: 0 !important; --focus-glow-level-keys: 0 !important; }";
    document.head.append(s);
    document.documentElement.dataset.dither = "off";
  })()`);
}

/** Where the stage is in a window (CSS pixels, from the menu's shape at that size and the bars):
 *  `[left, top, right, bottom]`. */
function stageRect(w, h) {
  const left = w >= 1024 ? 352 : w >= 640 && h >= 480 ? 48 : 0;
  return [left, 48, w, h - 32];
}

/** A frame judged: the phone found as the run of drawn pixels from the stage's middle, its box, and its holes (pixels
 *  of the stage's colour inside the phone, with drawn pixels on both sides along their row and column). An undrawn part
 *  of the photo, or a screen out of place, leaves some; a wholly drawn phone none (its anti-aliased edge a few). */
function judged(pic, cssW, cssH) {
  const k = pic.width / cssW;
  const [l, t, r, bt] = stageRect(cssW, cssH).map((v) => Math.round(v * k));
  const W = pic.width;
  const stage = (x, y) => {
    const i = (y * W + x) * 3;
    return pic.rgb[i] > 230 && pic.rgb[i + 1] < 40 && pic.rgb[i + 2] > 230;
  };
  const cx = Math.round((l + r) / 2);
  const cy = Math.round((t + bt) / 2);
  const seen = new Uint8Array(W * pic.height);
  const todo = [];
  // the phone's middle: the first drawn pixel along the stage's middle row from its centre
  for (let d = 0; d < (r - l) / 2 && todo.length === 0; d++) {
    for (const x of [cx - d, cx + d]) if (x >= l && x < r && !stage(x, cy)) todo.push([x, cy]);
  }
  let x0 = Infinity,
    y0 = Infinity,
    x1 = -1,
    y1 = -1,
    area = 0;
  while (todo.length > 0) {
    const [x, y] = todo.pop();
    if (x < l || x >= r || y < t || y >= bt) continue;
    const i = y * W + x;
    if (seen[i] || stage(x, y)) continue;
    seen[i] = 1;
    area++;
    x0 = Math.min(x0, x);
    y0 = Math.min(y0, y);
    x1 = Math.max(x1, x);
    y1 = Math.max(y1, y);
    todo.push([x + 1, y], [x - 1, y], [x, y + 1], [x, y - 1]);
  }
  if (area === 0) return { phone: null, holes: 0, share: 0, overflow: false };
  // a phone larger than the stage (the stage scrolls): not judged
  const overflow = x0 <= l || y0 <= t || x1 >= r - 1 || y1 >= bt - 1;
  // a hole: the stage's colour inside the phone along its row and its column
  const rowIn = (y, x) => {
    let a = false,
      b = false;
    for (let i = x0; i < x; i++)
      if (seen[y * W + i]) {
        a = true;
        break;
      }
    for (let i = x1; i > x; i--)
      if (seen[y * W + i]) {
        b = true;
        break;
      }
    return a && b;
  };
  const colIn = (y, x) => {
    let a = false,
      b = false;
    for (let j = y0; j < y; j++)
      if (seen[j * W + x]) {
        a = true;
        break;
      }
    for (let j = y1; j > y; j--)
      if (seen[j * W + x]) {
        b = true;
        break;
      }
    return a && b;
  };
  let holes = 0;
  for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1; x++) if (stage(x, y) && rowIn(y, x) && colIn(y, x)) holes++;
  const box = [x0, y0, x1 - x0 + 1, y1 - y0 + 1].map((v) => Math.round(v / k));
  return { phone: box, holes, share: holes / area, overflow };
}

/** The frames of a run judged (`framesOf`'s folder): how many, how many show a phone with holes (a share of its area
 *  over `limit`), the worst, and the phone's boxes seen. */
function judgeFrames(into, limit = 0.01) {
  const frames = JSON.parse(readFileSync(join(into, "frames.json"), "utf8"));
  const bad = [];
  let worst = { share: 0, i: -1 };
  const sizes = new Set();
  let overflowed = 0;
  for (const f of frames) {
    const pic = decodePng(readFileSync(join(into, `${String(f.i).padStart(4, "0")}.png`)), (z) => inflateSync(z));
    const j = judged(pic, f.w, f.h);
    if (j.overflow) {
      overflowed++;
      continue;
    }
    if (j.phone) sizes.add(`${j.phone[2]}x${j.phone[3]}`);
    if (j.share > worst.share) worst = { share: j.share, i: f.i };
    if (j.phone === null || j.share > limit) bad.push({ i: f.i, window: [f.w, f.h], ...j });
  }
  return { frames: frames.length, bad: bad.length, overflowed, worst, first_bad: bad.slice(0, 8), sizes: [...sizes] };
}

/** The die's phone with its photo while its window is resized (`--die`): a desktop window dragged narrower and wider,
 *  quickly, slowly and across a corner, and a phone's window turned and back; every composited frame kept
 *  (`resize-<drag>-<theme>/`) and judged (`judgeFrames`) on a one-colour stage with the phone paused (`judgeable`). */
scenes.resize = async (srv, theme) => {
  if (!die) return "no --die";
  // a high-density desktop's window (`--dppx`, 2 by default): the phone's sizes a step apart in it
  const desk = { width: 1600, height: 1000, deviceScaleFactor: Number(opt("--dppx", "2")), mobile: false };
  const { b, p } = await page(`${srv.url}?dsp=hle`, theme, desk, { "ngfxe.stage": "minimal" });
  try {
    await bootToIdle(p);
    await judgeable(p);
    const runs = [
      ["fast", [1600, 1000], [760, 1000], 60, 8],
      ["fast-back", [760, 1000], [1600, 1000], 60, 8],
      ["slow", [1600, 1000], [760, 1000], 140, 40],
      ["slow-back", [760, 1000], [1600, 1000], 140, 40],
      ["corner", [1600, 1000], [900, 560], 80, 16],
      ["corner-back", [900, 560], [1600, 1000], 80, 16],
    ];
    for (const [name, from, to, steps, ms] of runs) {
      const into = join(out, `resize-${name}-${theme}`);
      await framesOf(b, p, into, () => drag(p, desk, from, to, steps, ms, 900));
      console.log(JSON.stringify({ resize: name, theme, ...judgeFrames(into), scale: (await p.state())?.phone.scale }));
    }
    // a phone's window, turned and back
    const upright = deviceView(DEVICES[1], "portrait");
    const turned = deviceView(DEVICES[1], "landscape");
    await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
    await p.send("Emulation.setDeviceMetricsOverride", metricsOf(upright));
    await sleep(1500);
    const into = join(out, `resize-turn-${theme}`);
    await framesOf(b, p, into, async () => {
      for (const v of [turned, upright, turned, upright]) {
        await p.send("Emulation.setDeviceMetricsOverride", metricsOf(v));
        await sleep(1000);
      }
    });
    console.log(JSON.stringify({ resize: "turn", theme, ...judgeFrames(into), scale: (await p.state())?.phone.scale }));
  } finally {
    await b.close();
  }
  return null;
};

/** How much of its stage the phone fills: its box against the stage's, the share of the bounding dimension, its scale.
 */
function fillOf(p) {
  return p.eval(`(() => {
    const st = document.querySelector("[data-phone-scroll]").getBoundingClientRect();
    const ph = document.querySelector("[data-phone-keys]").getBoundingClientRect();
    return {
      scale: window.__ngfxe.state().phone.scale,
      dpr: devicePixelRatio,
      phone: [ph.width, ph.height].map(Math.round),
      stage: [st.width, st.height].map(Math.round),
      fill: Math.round(100 * Math.max(ph.width / st.width, ph.height / st.height)),
    };
  })()`);
}

/** The phone's size on the phones' and the tablet's windows (`--die` and `--die2`, each with its photo then Generic;
 *  `--standalone`: a home-screen app's safe areas): a line each (device, orientation, look, scale, share of the stage
 *  filled); and the first die's first frames on an iPhone's window: its first frame at its fit, never a smaller one
 *  first. */
scenes.fill = async (srv, theme) => {
  if (!die) return "no --die";
  const standalone = args.includes("--standalone");
  for (const file of [die, die2].filter((f) => f)) {
    const view0 = deviceView(DEVICES[1], "portrait");
    const first = { ...view0, safe: standalone ? view0.safe : { top: 0, right: 0, bottom: 0, left: 0 } };
    const { b, p } = await page(`${srv.url}?dsp=hle`, theme, first, { "ngfxe.stage": "minimal" });
    try {
      const into = join(out, `fill-start-${file.split(/[\\/]/).at(-3) ?? "die"}-${theme}`);
      await markStage(p);
      await framesOf(b, p, into, async () => {
        await bootToIdle(p, file === die ? "first" : "second");
      });
      const frames = JSON.parse(readFileSync(join(into, "frames.json"), "utf8"));
      const sizes = [];
      for (const f of frames) {
        const pic = decodePng(readFileSync(join(into, `${String(f.i).padStart(4, "0")}.png`)), (z) => inflateSync(z));
        // the phone's box: the frame's non-stage pixels around the stage's middle (the stage plain: Minimal, its floor)
        const j = judged(pic, f.w, f.h);
        if (j.phone) sizes.push(`${j.phone[2]}x${j.phone[3]}`);
      }
      console.log(JSON.stringify({ fill: "start", file, first_sizes: [...new Set(sizes)].slice(0, 6) }));
      for (const look of ["photo", "drawn"]) {
        if (look === "drawn") {
          // the View menu's look (the stage's View, or a phone's View sheet)
          await chooseSkin(p, "Generic");
          await sleep(1500);
        }
        for (const d of DEVICES) {
          for (const o of ["portrait", "landscape"]) {
            const v = deviceView(d, o);
            await p.send("Emulation.setDeviceMetricsOverride", metricsOf(v));
            await p
              .send("Emulation.setSafeAreaInsetsOverride", {
                insets: standalone ? v.safe : { top: 0, right: 0, bottom: 0, left: 0 },
              })
              .catch(() => {});
            await sleep(700);
            console.log(JSON.stringify({ device: d.id, orient: o, look, file, ...(await fillOf(p)) }));
          }
        }
      }
    } finally {
      await b.close();
    }
  }
  return null;
};

/** The size control as a window shows it: its box and parts, whether and by how much it stands over the phone's body
 *  (the anchor item's, as laid out), the size chosen, the scale, the real size's step. */
function sizeFacts(p) {
  return p.eval(`(() => {
    const g = document.querySelector("[data-size-control]");
    const s = window.__ngfxe.state().phone;
    const sc = window.__ngfxe.scene();
    if (!g || !sc) return null;
    const c = g.getBoundingClientRect();
    const a = sc.scene.items[sc.scene.anchor];
    // the body and the keys' outlines are the scene's own pixels, from its corner (the stage's phone box)
    const body = {
      left: sc.origin[0] + a.body.x,
      top: sc.origin[1] + a.body.y,
      right: sc.origin[0] + a.body.x + a.body.w,
      bottom: sc.origin[1] + a.body.y + a.body.h,
    };
    // the keys whose outline's box the control or the panel's corner button covers
    const boxOf = (sh) => {
      if (sh.rect) return sh.rect;
      if (sh.ellipse) return sh.ellipse;
      const xs = sh.polygon.map((q) => q[0]);
      const ys = sh.polygon.map((q) => q[1]);
      return { x: Math.min(...xs), y: Math.min(...ys), w: Math.max(...xs) - Math.min(...xs), h: Math.max(...ys) - Math.min(...ys) };
    };
    const under = (r) =>
      a.places
        .filter((pl) => "key" in pl)
        .filter((pl) => {
          const k = boxOf(pl.shape);
          const x = sc.origin[0] + k.x;
          const y = sc.origin[1] + k.y;
          return x < r.right && x + k.w > r.left && y < r.bottom && y + k.h > r.top;
        }).length;
    const ow = Math.max(0, Math.min(c.right, body.right) - Math.max(c.left, body.left));
    const oh = Math.max(0, Math.min(c.bottom, body.bottom) - Math.max(c.top, body.top));
    return {
      size: s.size,
      scale: s.scale,
      fit: s.measure?.fit ?? null,
      real: s.measure?.real ?? null,
      words: g.querySelector("[data-size-words]")?.dataset.sizeWords ?? null,
      control: [c.left, c.top, c.width, c.height].map(Math.round),
      parts: [...g.querySelectorAll("button")].map((x) => Math.round(x.getBoundingClientRect().height)),
      over_body: [Math.round(ow), Math.round(oh)],
      keys_under: under(c),
    };
  })()`);
}

/** The size control (--die): on each phone's and the tablet's window, portrait and landscape, the control in the
 *  stage's corner and whether it stands over the phone; its menu by a finger; the real size; and on a desktop's window
 *  at 1 and 2 dppx. A line of facts each. */
scenes.size = async (srv, theme) => {
  if (!die) return "no --die";
  const log = async (p, name) => {
    await shot(p, `size-${name}-${theme}`);
    // (the facts' own `size` is the size chosen: the shot's name under its own key)
    console.log(JSON.stringify({ at: `size-${name}-${theme}`, ...(await sizeFacts(p)) }));
  };
  const menu = async (p, finger) => {
    const sel = "[data-size-control] button[aria-haspopup]";
    if (finger) await touchOn(p, sel);
    else {
      const r = await p.eval(`(() => { const b = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect();
        return { x: b.left + b.width / 2, y: b.top + b.height / 2 }; })()`);
      await p.click(r.x, r.y);
    }
    await until(() => p.eval(`!!document.querySelector('[role="menu"]')`), 5000, "the size's menu");
    await sleep(300);
  };
  const real = async (p, finger) => {
    await menu(p, finger);
    if (finger) await touchOn(p, '[role="menu"] [role="menuitemradio"]', "Real size");
    else {
      const r = await p.eval(`(() => { const b = [...document.querySelectorAll('[role="menu"] [role="menuitemradio"]')]
        .find((e) => e.textContent.startsWith("Real size")).getBoundingClientRect();
        return { x: b.left + b.width / 2, y: b.top + b.height / 2 }; })()`);
      await p.click(r.x, r.y);
    }
    await sleep(700);
  };
  {
    const view0 = { ...deviceView(DEVICES[1], "portrait"), ua: IOS_SAFARI };
    const { b, p } = await page(`${srv.url}?dsp=hle`, theme, view0);
    try {
      await bootToIdle(p);
      for (const d of DEVICES) {
        for (const o of ["portrait", "landscape"]) {
          const v = deviceView(d, o);
          await p.send("Emulation.setDeviceMetricsOverride", metricsOf(v));
          await p.send("Emulation.setSafeAreaInsetsOverride", { insets: v.safe }).catch(() => {});
          await sleep(900);
          await log(p, `${d.id}-${o}`);
        }
      }
      // on an iPhone 15's window: the menu, then the real size (iOS's table: about it), then Fit again
      const v = deviceView(DEVICES[1], "portrait");
      await p.send("Emulation.setDeviceMetricsOverride", metricsOf(v));
      await p.send("Emulation.setSafeAreaInsetsOverride", { insets: v.safe }).catch(() => {});
      await sleep(900);
      await menu(p, true);
      await log(p, "iphone-15-menu");
      await closeAll(p);
      await real(p, true);
      await log(p, "iphone-15-real");
      await menu(p, true);
      await touchOn(p, '[role="menu"] [role="menuitemradio"]', "Fit");
      await sleep(500);
    } finally {
      await b.close();
    }
  }
  for (const dppx of [1, 2]) {
    const view = { width: 1440, height: 900, deviceScaleFactor: dppx, mobile: false };
    const { b, p } = await page(`${srv.url}?dsp=hle`, theme, view);
    try {
      await bootToIdle(p);
      await log(p, `desk-${dppx}x`);
      await menu(p, false);
      await log(p, `desk-${dppx}x-menu`);
      await closeAll(p);
      await real(p, false);
      await log(p, `desk-${dppx}x-real`);
    } finally {
      await b.close();
    }
  }
  return null;
};

// Making a phone: a firmware image's Start, and the new phone's dialog with every setting

/** What the model's page and the new-phone dialog show: the dialog's title and buttons, whether it fits the window and
 *  scrolls inside it; its sections (open, changed, their lines) and help; the registry's rows, the person's own files'
 *  rows and a build's end, each with its buttons and their heights; any sideways scroll. */
function createFacts(p) {
  return p.eval(`(() => {
    const vw = document.documentElement.clientWidth;
    const dialog = document.querySelector("[data-new-phone]");
    const box = dialog?.getBoundingClientRect();
    const body = dialog?.querySelector("[data-new-phone-body]");
    const buttons = (el) =>
      [...el.querySelectorAll("button")].map((b) => ({
        words: b.textContent.trim(),
        variant: b.dataset.variant ?? null,
        height: Math.round(b.getBoundingClientRect().height),
      }));
    return {
      dialog: dialog
        ? {
            title: dialog.querySelector("h2")?.textContent ?? null,
            buttons: [...dialog.querySelectorAll("button")].map((b) => b.textContent.trim()).filter((t) => t !== ""),
            within: box.left >= 0 && box.right <= vw + 0.5 && box.top >= 0 && box.bottom <= innerHeight + 0.5,
            scrolls: body ? body.scrollHeight > body.clientHeight + 1 : false,
            focused: document.activeElement?.getAttribute("name") ?? document.activeElement?.textContent?.trim() ?? null,
          }
        : null,
      sections: [...document.querySelectorAll("[data-config-section]")].map((s) => ({
        id: s.dataset.configSection,
        open: s.dataset.open !== undefined,
        changed: s.dataset.changed !== undefined,
        summary: s.querySelector("[data-summary]")?.textContent ?? null,
      })),
      notes: [...document.querySelectorAll("[data-config-section] [data-note]")]
        .filter((n) => n.getClientRects().length > 0)
        .map((n) => n.dataset.note),
      rows: [...document.querySelectorAll("li[data-image]")].map((li) => ({
        name: li.getAttribute("aria-label"),
        state: li.dataset.ready ?? "own",
        buttons: buttons(li),
      })),
      built: [...document.querySelectorAll("[data-build-actions]")].map((e) => buttons(e)),
      sideways: document.documentElement.scrollWidth > window.innerWidth + 1,
    };
  })()`);
}

/** The element of `selector` whose text starts with `text`, tapped by a finger (a phone's window) or clicked. */
async function press(p, mobile, selector, text) {
  if (!mobile) {
    await click(p, selector, text);
    return;
  }
  // in sight first: a finger touches what the window shows
  await p.eval(`[...document.querySelectorAll(${JSON.stringify(selector)})]
    .find((e) => e.getClientRects().length > 0 && e.textContent.trim().startsWith(${JSON.stringify(text)}))
    ?.scrollIntoView({ block: "center" })`);
  await sleep(250);
  await touchOn(p, selector, text);
}

/** The model's page with a registry row and the person's own files' rows (each with its Start), the new-phone dialog
 *  (sections closed, then one open after a change, the network's with its help) and a firmware build at its end, on the
 *  desktop's window and an iPhone's, in each theme. */
scenes.create = async (srv, theme) => {
  const windows = [
    { tag: "desk", view: DESK, mobile: false },
    { tag: "iphone", view: deviceView(DEVICES[1], "portrait"), mobile: true },
  ];
  for (const w of windows) {
    const { b, p } = await page(`${srv.url}?core=demo`, theme, w.view);
    const log = async (what) => {
      await shot(p, `create-${w.tag}-${what}-${theme}`);
      console.log(JSON.stringify({ create: `${w.tag}-${what}-${theme}`, ...(await createFacts(p)) }));
    };
    try {
      await toModel(p, "AB-12");
      await modelView(p, "image");
      await until(() => p.eval(`!!document.querySelector('li[data-ready="here"]')`), 15000, "the registry's row here");
      await sleep(400);
      await log("model");
      // the person's own image files: the same Start
      await p.eval(`document.querySelector('[data-section="ngfxe-kept-h"]')?.scrollIntoView({ block: "start" })`);
      await sleep(300);
      await log("own");
      // the held row's Start: the new phone's dialog, its sections closed
      await press(p, w.mobile, 'li[data-ready="here"] button[data-start-new]', "Start");
      await newPhoneDialog(p);
      await sleep(500);
      await log("dialog");
      // a change (the sound off), its section closed again, then the network's open with its row's help
      await press(p, w.mobile, '[data-new-phone] [data-config-section="media"] h3 button', "Sound");
      await press(p, w.mobile, '[data-new-phone] [data-config-section="media"] [data-option="sound"]', "");
      await press(p, w.mobile, '[data-new-phone] [data-config-section="media"] h3 button', "Sound");
      await press(p, w.mobile, '[data-new-phone] [data-config-section="network"] h3 button', "Network");
      await press(p, w.mobile, '[data-new-phone] [data-config-row="internet_host"] [data-slot="info-toggle"]', "");
      await sleep(300);
      await p.eval(
        `document.querySelector('[data-new-phone] [data-config-section="network"]').scrollIntoView({ block: "start" })`,
      );
      await log("dialog-open");
      await press(p, w.mobile, "[data-new-phone] button", "Cancel");
      await until(() => p.eval(`!document.querySelector("[data-new-phone]")`), 10000, "the dialog closed");
      // a firmware package's build at its end: the same Start, first, then Rebuild…
      await modelView(p, "package");
      writeFileSync(join(out, "ab12_110.exe"), "a demo file\n");
      await p.setFiles("ngfxe_firmware", [join(out, "ab12_110.exe")]);
      await until(() => p.eval(`!!document.querySelector("li[data-build]")`), 10000, "the build's card");
      await click(p, "li[data-build] button", "Build");
      await until(
        () => p.eval(`!!document.querySelector("[data-build-actions] [data-start-new]")`),
        30000,
        "the build's end",
      );
      await p.eval(`document.querySelector("[data-build-actions]").scrollIntoView({ block: "center" })`);
      await sleep(400);
      await log("package-end");
    } finally {
      await b.close();
    }
  }
  // the running phone's Configuration: its sections open, as before; one closed by its heading says its line
  const { b, p } = await demoPhone(srv, theme, DEMO_PHONE);
  try {
    await openSection(p, "config");
    await shot(p, `create-desk-running-config-${theme}`);
    await click(p, '[data-menu] [data-config-section="phone"] h3 button', "Phone");
    await click(p, '[data-menu] [data-config-section="network"] h3 button', "Network");
    await p.eval(
      `document.querySelector('[data-menu] [data-config-section="phone"]').scrollIntoView({ block: "start" })`,
    );
    await shot(p, `create-desk-running-config-closed-${theme}`);
    // Look and feel's screen size: the size control's choices, the size it shows
    await p.eval(`document.querySelector('[data-menu] [data-config-row="scale"]').scrollIntoView({ block: "center" })`);
    await shot(p, `create-desk-running-size-${theme}`);
    console.log(
      JSON.stringify({
        create: `desk-running-size-${theme}`,
        size: await p.eval(`(() => {
          const s = document.querySelector('[data-menu] select[name="scale"]');
          return { value: s.value, options: [...s.options].map((o) => (o.disabled ? "(off) " : "") + o.textContent) };
        })()`),
        control: await p.eval(`document.querySelector("[data-size-words]")?.dataset.sizeWords ?? null`),
      }),
    );
  } finally {
    await b.close();
  }
  return null;
};

/** The phone at Fit as a window shows it (`sizeFacts`), how much of its stage the phone's body fills each way, whether
 *  the stage scrolls, and the real size's step. */
async function fitsFacts(p) {
  const size = await sizeFacts(p);
  const more = await p.eval(`(() => {
    const st = document.querySelector("[data-phone-scroll]");
    const r = st.getBoundingClientRect();
    const sc = window.__ngfxe.scene();
    const xs = [], ys = [];
    for (const i of sc.scene.items) {
      xs.push(sc.origin[0] + i.body.x, sc.origin[0] + i.body.x + i.body.w);
      ys.push(sc.origin[1] + i.body.y, sc.origin[1] + i.body.y + i.body.h);
    }
    const w = Math.max(...xs) - Math.min(...xs);
    const h = Math.max(...ys) - Math.min(...ys);
    return {
      stage: [r.width, r.height].map(Math.round),
      body: [w, h].map(Math.round),
      share: [Math.round((100 * w) / r.width), Math.round((100 * h) / r.height)],
      inside: Math.min(...xs) >= r.left - 0.5 && Math.max(...xs) <= r.right + 0.5 && Math.min(...ys) >= r.top - 0.5 && Math.max(...ys) <= r.bottom + 0.5,
      scrolls: st.scrollHeight > st.clientHeight + 1 || st.scrollWidth > st.clientWidth + 1,
    };
  })()`);
  return { ...size, ...more };
}

/** Safari's own window on an iPhone, portrait, its bars shown (the page above its toolbar, no safe area of its own):
 *  the layout viewport heights Safari reports with its bottom bar. */
const SAFARI = { "iphone-se": 548, "iphone-15": 664, "iphone-pro-max": 746 };

/** A phone's own browser's window, its bars shown (`--bars safari`): Safari's on an iPhone (upright `SAFARI`; turned,
 *  the short side less its compact top bar, about 50 px, inferred, the page still under the notch at the sides),
 *  Chrome's on Android (less the status bar's 24 px and the toolbar's 56, and upright the gesture bar's 24: Material's
 *  sizes, inferred). */
function browserView(v, id, orient) {
  const land = orient === "landscape";
  const height = id.startsWith("iphone") ? (land ? v.height - 50 : SAFARI[id]) : v.height - 24 - 56 - (land ? 0 : 24);
  return { ...v, height, safe: { top: 0, right: land ? v.safe.right : 0, bottom: 0, left: land ? v.safe.left : 0 } };
}

/** The phone at Fit on the phones' windows (--die; `--generic`: drawn too; `--bars ios|safari`: under the phone's own
 *  bars with their safe areas, or within the browser's bars, `browserView`; `--immersive`: the app's bars away;
 *  `--devices ID,…`: the iPhone SE, 15 and Pro Max by default; `--orient`: portrait by default): a shot and a line of
 *  facts each (scale, fit, the real size's step, the share of the stage the body fills, a key under a control, the
 *  stage scrolling). */
scenes.fits = async (srv, theme) => {
  if (!die) return "no --die";
  const bars = opt("--bars", "ios");
  // `--immersive`: the immersive view on (the bars away), as an installed app on a phone has it
  const immersive = args.includes("--immersive");
  const tag = (die.split(/[\\/]/).at(-1) ?? "die").replace(/\.nor$/, "");
  const looks = args.includes("--generic") ? ["photo", "drawn"] : ["photo"];
  const ids = opt("--devices", "iphone-se,iphone-15,iphone-pro-max").split(",");
  const orient = opt("--orient", "portrait");
  const viewOf = (id) => {
    const v = deviceView(
      DEVICES.find((d) => d.id === id),
      orient,
    );
    return bars === "safari" ? browserView(v, id, orient) : v;
  };
  // the phone made and started in an upright iPhone 15's window (a short or turned window leaves the dialog's steps
  // below its fold), then each window in turn
  const { b, p } = await page(
    `${srv.url}?dsp=hle`,
    theme,
    {
      ...deviceView(
        DEVICES.find((d) => d.id === "iphone-15"),
        "portrait",
      ),
      ua: IOS_SAFARI,
    },
    { "ngfxe.immersive": immersive ? "on" : "off" },
  );
  try {
    await bootToIdle(p);
    for (const look of looks) {
      if (look === "drawn") {
        // (the immersive view: its bars back at the handle first, and away again before the shots)
        if (immersive) {
          await touchOn(p, "[data-bars-handle]", "Show bars");
          await until(
            () => p.eval(`document.querySelector("header").getBoundingClientRect().top >= -0.5 || null`),
            5000,
            "the bars back",
          );
          await sleep(300);
        }
        await chooseSkin(p, "Generic");
        await sleep(1500);
        if (immersive) {
          await until(
            () => p.eval(`document.querySelector("[data-immersive]")?.dataset.immersive === "on"`),
            10000,
            "the bars away again",
          );
        }
      }
      for (const id of ids) {
        const v = viewOf(id);
        await p.send("Emulation.setDeviceMetricsOverride", metricsOf(v));
        await p.send("Emulation.setSafeAreaInsetsOverride", { insets: v.safe }).catch(() => {});
        await sleep(900);
        const turned = orient === "portrait" ? "" : `-${orient}`;
        const name = `fits-${tag}-${look}-${id}${turned}-${bars}${immersive ? "-immersive" : ""}-${theme}`;
        await shot(p, name);
        console.log(JSON.stringify({ at: name, ...(await fitsFacts(p)) }));
      }
    }
  } finally {
    await b.close();
  }
  return null;
};

/** The top bar as a window shows it: its width, the badges beside the name, whether the wordmark shows whole, and what
 *  overlaps or stands out of the bar (the wordmark, badges, buttons, menu titles, the phone's name). */
function barFacts(p) {
  return p.eval(`(() => {
    const bar = document.querySelector("header");
    const hb = bar.getBoundingClientRect();
    const shown = (e) => { const r = e.getBoundingClientRect(); return r.width > 1 && r.height > 1 && getComputedStyle(e).visibility !== "hidden"; };
    const name = (e) => e.getAttribute("aria-label") || e.dataset.envBadge || (e.matches("[data-wordmark]") ? "wordmark" : e.textContent.trim().slice(0, 16));
    const els = [
      ...bar.querySelectorAll("svg[data-wordmark], svg[data-mark], [data-env-badge] > span, button, [role=menuitem], h1"),
    ].filter((e) => shown(e) && !e.closest(".sr-only"));
    const leaves = els.filter((e) => !els.some((o) => o !== e && e.contains(o)));
    const boxes = leaves.map((e) => ({ e: name(e), r: e.getBoundingClientRect() }));
    const overlaps = [];
    for (let i = 0; i < boxes.length; i++)
      for (let j = i + 1; j < boxes.length; j++) {
        const a = boxes[i].r, b = boxes[j].r;
        const w = Math.min(a.right, b.right) - Math.max(a.left, b.left);
        const h = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
        if (w > 0.5 && h > 0.5) overlaps.push(boxes[i].e + " / " + boxes[j].e);
      }
    const wm = bar.querySelector("svg[data-wordmark]");
    const wr = wm && shown(wm) ? wm.getBoundingClientRect() : null;
    return {
      width: innerWidth,
      badges: [...bar.querySelectorAll("[data-env-badge] > span")].filter(shown).map((e) => e.textContent.trim() || e.getAttribute("aria-label")),
      mark: !!bar.querySelector("svg[data-mark]"),
      wordmark: wr ? [Math.round(wr.width), Math.round(wr.height)] : null,
      outside: boxes.filter((b) => b.r.left < hb.left - 0.5 || b.r.right > hb.right + 0.5).map((b) => b.e),
      overlaps,
      sideways: document.documentElement.scrollWidth > innerWidth,
    };
  })()`);
}

/** The top bar (the app's name, the environment's badges): Home and the running phone's view (the demo core's: an
 *  override, so its badge always) at every 8 px from 320 to 520 and from 640 to 776, every 16 px to 1024 and 32 to
 *  1408, at 375, 414 and 1440, with zero, one and two badges: a line of facts each; shots at 320, 375, 414 and 1440. */
scenes.bar = async (srv, theme) => {
  const envs = [
    { badges: "prod", env: { schema: "ngfxe.env/1", env: "prod", public: false, overrides: "any" } },
    { badges: "dev", env: { schema: "ngfxe.env/1", env: "dev", public: false, overrides: "any" } },
  ];
  // a phone's widths, and the running bar's narrowest beside the expanded menus (640 to 776)
  const widths = [
    ...new Set([
      ...Array.from({ length: 26 }, (_, i) => 320 + 8 * i),
      ...Array.from({ length: 18 }, (_, i) => 640 + 8 * i),
      ...Array.from({ length: 16 }, (_, i) => 784 + 16 * i),
      ...Array.from({ length: 12 }, (_, i) => 1056 + 32 * i),
      375,
      414,
      1440,
    ]),
  ].sort((a, b) => a - b);
  const shots = new Set([320, 375, 414, 1440]);
  for (const { badges, env } of envs) {
    srv.state.env = env;
    for (const [view, at] of [
      ["home", srv.url],
      ["home-override", `${srv.url}?core=demo`],
      ["running", demoUrl(srv)],
    ]) {
      const { b, p } = await page(at, theme, { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
      try {
        if (view === "running") await until(() => p.eval("!!window.__ngfxe.state().phone"), 30000, "the demo phone");
        for (const w of widths) {
          const mobile = w < 640;
          await p.send("Emulation.setDeviceMetricsOverride", {
            width: w,
            height: mobile ? 800 : 900,
            deviceScaleFactor: mobile ? 3 : 1,
            mobile,
          });
          await p.send("Emulation.setTouchEmulationEnabled", { enabled: mobile, maxTouchPoints: 5 });
          await sleep(250);
          const f = await barFacts(p);
          const name = `bar-${view}-${badges}-${w}-${theme}`;
          if (shots.has(w)) {
            const { data } = await p.send("Page.captureScreenshot", {
              format: "png",
              clip: { x: 0, y: 0, width: w, height: 64, scale: 1 },
            });
            writeFileSync(join(out, `${name}.png`), Buffer.from(data, "base64"));
          }
          console.log(JSON.stringify({ at: name, ...f }));
        }
      } finally {
        await b.close();
      }
    }
  }
  srv.state.env = null;
  return null;
};

/** The running phone's Logs section (--die: its phone at the idle screen and a while after; else the demo core printing
 *  the hardware models' checks, `checks=1`), on the desktop's window and a phone's: *Developer lines* off as a fresh
 *  profile has it (the hidden lines counted under the switch), then on, the first group of near-identical lines' values
 *  listed. A line of facts each. */
scenes.logs = async (srv, theme) => {
  for (const [vp, tag] of [
    [DESK, String(DESK.width)],
    [MOBILE, String(MOBILE.width)],
  ]) {
    const at = die ? srv.url : `${srv.url}?core=demo&checks=1&power=${encodeURIComponent(DEMO_PHONE)}`;
    const { b, p } = await page(at, theme, vp);
    try {
      if (die) await bootToIdle(p);
      else await until(async () => ((await p.state())?.phone.powered ? true : null), 60000, "the demo phone on");
      await menuSection(p, "logs");
      const facts = () =>
        p.eval(`(() => {
          const rows = [...document.querySelectorAll("[data-log] [data-log-line]")];
          return {
            rows: rows.length,
            dev: rows.filter((r) => r.hasAttribute("data-dev")).length,
            hidden: document.querySelector("[data-log-hidden]")?.textContent ?? null,
            more: document.querySelector("[data-log-more]")?.textContent ?? null,
          };
        })()`);
      // the phone's wake-ups a while: their checks counted under the log
      const counted = (f) => Number((/^([\d,]+) developer/.exec(f.hidden ?? "")?.[1] ?? "0").replace(/,/g, ""));
      await until(
        async () => {
          const f = await facts();
          return counted(f) >= (die ? 400 : 9) ? f : null;
        },
        die ? 600000 : 30000,
        "developer lines to hide",
      ).catch(() => null);
      await shot(p, `logs-off-${tag}-${theme}`);
      console.log(JSON.stringify({ at: `logs-off-${tag}-${theme}`, ...(await facts()) }));
      await click(p, "[data-log-dev-switch]");
      await until(async () => ((await facts()).hidden === null ? true : null), 5000, "the developer lines shown");
      // the first group's values listed, its line at the log's top, the section's switch in view
      await p.eval(`(() => {
        const more = document.querySelector("[data-log-more]");
        if (!more) return;
        more.click();
        const box = document.querySelector("[data-log]");
        const row = more.closest("[data-log-line]");
        box.scrollTop += row.getBoundingClientRect().top - box.getBoundingClientRect().top - 8;
        document.querySelector("[data-log-controls]").scrollIntoView({ block: "nearest" });
      })()`);
      await shot(p, `logs-on-${tag}-${theme}`);
      console.log(JSON.stringify({ at: `logs-on-${tag}-${theme}`, ...(await facts()) }));
    } finally {
      await b.close();
    }
  }
  return null;
};

const srv = served ? { url: served, close: () => {}, state: { env: null } } : await serve(dir);
const base = out;
try {
  for (const ui of uiThemes) {
    if (ui !== "default") {
      // a build of one look (a release's, or the dev server unasked) carries no other theme: its page has no loader
      const page = await fetch(srv.url).then(
        (r) => r.text(),
        () => "",
      );
      if (!page.includes("themes/loader.")) {
        console.log(JSON.stringify({ ui_theme: ui, skipped: "a build of one look: no other theme (--themes all)" }));
        continue;
      }
      out = join(base, `theme-${ui}`);
      mkdirSync(out, { recursive: true });
    }
    uiTheme = ui;
    for (const [name, run] of Object.entries(scenes)) {
      if (only && !only.includes(name)) continue;
      for (const theme of themes) {
        const t = Date.now();
        const tag = ui === "default" ? {} : { ui_theme: ui };
        try {
          const why = await run(srv, theme);
          console.log(JSON.stringify({ scene: name, theme, ...tag, skipped: why ?? null, ms: Date.now() - t }));
        } catch (e) {
          console.log(JSON.stringify({ scene: name, theme, ...tag, error: String(e), ms: Date.now() - t }));
        }
      }
    }
  }
} finally {
  srv.close();
}
