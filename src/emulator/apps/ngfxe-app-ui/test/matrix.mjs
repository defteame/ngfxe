// SPDX-License-Identifier: MPL-2.0
// The UI's shot matrix: the app's screens and states on the demo core held still (`?core=demo&still=1`,
// `src/core/still.ts`) at a run of window sizes, in both modes, under a mouse and a finger, each a PNG kept as a
// per-machine, per-theme baseline outside the repository and compared with later runs by a perceptual difference: a
// report page of changes side by side, every shot in contact sheets.
//
//   node test/matrix.mjs --baseline|--compare [--url URL] [--root DIR] [--theme ID,…] [--density D,…]
//        [--only SCREEN,…] [--skip SCREEN,…] [--states STATE,…] [--widths W,…] [--modes dark,light]
//        [--pointers mouse,finger] [--jobs N] [--threshold T] [--pixels N] [--no-checks] [--walk]
//
// - `--url`: an app already served (`npm run dev`'s); else the matrix runs Vite's dev server on a free loopback port.
// - `--root`: where baselines and runs live (`NGFXE_UI_MATRIX`, else the temporary folder's `ngfxe-ui-matrix`):
//   `<root>/<machine>/<theme>/baseline/` and `…/runs/<when>/`.
// - `--theme`: themes by id, the default first, each its own run and baseline; the exit code is the worst. Another
//   theme needs every theme served (`NGFXE_UI_THEMES=all`, set for the matrix's own server); a run whose page never
//   wears its theme is lost.
// - `--density`: `auto` (the page's own, by its window and pointer; the default), `compact`, `comfortable`: a density
//   chosen as a development build's Density menu keeps it (`ngfxe.density`), each its own run and baseline in
//   `<theme>-<density>/`. A chosen density lays the page out as it sizes it (the rail's words, the panel's width);
//   which shell stands is still the window's and the pointer's.
// - `--only`: screens by name; `--skip`: screens left out (a density's run, without the gallery's that keep their own);
//   `--states`: states by name, the shots taken of them alone (their screens' ways still walked to reach them; a
//   baseline keeps the other states' shots as they were);
//   `--widths`: of 360, 390, 430, 600, 820, 1024, 1180, 1440, 1920 and `turned` (844 × 390);
//   `--modes`, `--pointers`: both by default; `--jobs`: windows at once (3, each its own browser).
// - `--baseline` writes the baseline (`--only`'s screens; the rest kept) and `baseline.json` (each take's time, commit,
//   uncommitted sources, windows and screens, and the states not reached with why). `--compare` writes a run and
//   `report.html` and `report.json` against the baseline; exit 1 where any shot differs.
// - Exit 1 also for a lost way (a control moved or renamed on a shell that has it) and for status bar items overlapping
//   or past its end (the `bar` detector). A state absent by design in this build's shape is reported as such, not
//   failed.
// - Both write contact sheets (`contact.html`, `sheets/<state>.html`) and the visual detectors' findings
//   (`./visual-checks.mjs`; `--no-checks` skips them) in `checks.html` and `checks.json`.
// - `--walk`: after the shot of each state `./matrix-states.mjs`'s `WALK` names, the keyboard's focus taken through its
//   dialog, menu or page and each card, row and menu item hovered: two sheets of clips, `walk-<state>-focus` and
//   `walk-<state>-hover`. The screen `kit-states` (the same module's) shoots the kit's controls in their states.
// - A pixel differs where its colour moved more than `--threshold` (YIQ, 0.1 by default, as pixelmatch's) and it is not
//   an anti-aliased edge (counted, drawn yellow); a shot differs where more than `--pixels` (16) do, after `MASKS`. 16
//   because Chrome draws some glyphs one of two ways from run to run (10 or 11 pixels); `--pixels 0` shows all.
//   `SCREEN_THRESHOLDS` gives some screens their own threshold per mode; each shot's `differsBelow` (`report.json`'s
//   `margins`) says how near it stands.
//
// The page is held still: the demo machine frozen once a phone runs, no caret, no motion (reduced motion asked too), no
// hover (the mouse parked off the page), fonts loaded (`data-fonts-ready`), text drawn alike on every machine
// (`RASTER`), and the wall clock pinned (`PINNED_AT`). `MASKS` and `SEED` list what else is masked or set, with why.

import { execFileSync, spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { hostname, tmpdir } from "node:os";
import { join, relative } from "node:path";

import { launch, sleep, until, WINDOW_ERRORS } from "../../../../../tools/browser/cdp.mjs";
import { pngEncode, pngPixels } from "../../../../../tools/browser/png.mjs";
import { differsBelow, pixelDiff } from "../../../../../tools/browser/png-diff.mjs";
import { AUDIO_SEEN, unheldCapture } from "./matrix-hold.mjs";
import { Absent, Lost, stateRunner } from "./matrix-state.mjs";
import { VISUAL_CHECKS, VISUAL_RULES } from "./visual-checks.mjs";
import { EDITOR_RULES, editorChecks } from "./editor-checks.mjs";
import { skinEditing, skinEditingPoses, skinEditingSvg, skinsPage, skinStructure } from "./matrix-editor.mjs";
import { spreadAt } from "./drive.mjs";
import { filesScreens } from "./matrix-files.mjs";
import { cardScreens } from "./matrix-card.mjs";
import { kitStates, stripFor, walkState, WALK } from "./matrix-states.mjs";

/** Every detector's rules: the page's (`./visual-checks.mjs`) and the skin editor's (`./editor-checks.mjs`). */
const RULES = { ...VISUAL_RULES, ...EDITOR_RULES };

const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : dflt;
};
const list = (name, dflt) => (opt(name) ?? dflt).split(",").filter((s) => s !== "");
const baselineMode = args.includes("--baseline");
/** The visual detectors run after each shot (`--no-checks`: none). */
const checksOn = !args.includes("--no-checks");
/** The states' walks after their shots (`--walk`: `./matrix-states.mjs`'s `WALK`). */
const walkOn = args.includes("--walk");
const compareMode = args.includes("--compare");
if (baselineMode === compareMode) {
  console.error("usage: node test/matrix.mjs --baseline|--compare [--url URL] [--root DIR] [--only SCREEN,…] …");
  process.exit(2);
}

/** The windows: a width and its height (a phone's, a tablet's, a laptop's, a desktop's), and a phone turned. */
const SIZES = {
  360: [360, 780],
  390: [390, 844],
  430: [430, 932],
  600: [600, 960],
  820: [820, 1180],
  1024: [1024, 768],
  1180: [1180, 820],
  1440: [1440, 900],
  1920: [1920, 1080],
  turned: [844, 390],
};
const MOUSE = "--blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2";
/** Drawn alike on every machine: sRGB, text with no hinting and no subpixel colour (software drawing leaves scaled
 *  layers blurred for a while after they change). */
const RASTER = ["--force-color-profile=srgb", "--font-render-hinting=none", "--disable-lcd-text"];

/** The most pixels a capture holds on a side (Chrome's: past them it draws the page's top again), less a margin. */
const CAPTURE_PX = 16000;

/** Whether the skin editor's passing words have passed, or no editor is shown: no refusal in its hint line (one stands
 *  4 s, `NOTICE_MS`), no change waiting to be kept as a draft (kept once it has rested 1 s), and its check settled:
 *  the document's as it is now (asked once a change has rested 300 ms, `CHECK_AFTER_MS`), or a press under way. */
const EDITOR_SETTLED = `(() => {
  if (document.querySelector("[data-skin-hint][data-refused]")) return null;
  if (document.querySelector('[data-save-state="unsaved"]')) return null;
  const checks = document.querySelector("[data-skin-checks]");
  return checks === null || checks.hasAttribute("data-check-settled") || null;
})()`;

/** How long a shot waits for `EDITOR_SETTLED`, ms: a refusal's 4 s and a margin. */
const EDITOR_SETTLE_MS = 6000;

/** The instant the page's wall clock stands at (`SEED`): 2026-01-15 12:00:00 UTC, a weekday at noon, so a date some
 *  days before lands mid-month, on a whole hour, in every time zone. */
const PINNED_AT = Date.UTC(2026, 0, 15, 12, 0, 0);

/** Set on every page before its scripts run: the mode chosen (under its key and the older one), the theme, the density
 *  where one is chosen (`--density`), a fixed storage estimate (the quota follows the disk, which Home shows), and the
 *  wall clock pinned at `PINNED_AT` as the scripts start and running on with `performance.now()`. What the page dates is
 *  then the same in every shot while what it times still runs (a frozen clock would hold the page's throttles and a
 *  notice's end for good). A date made from a value, the timers, the frames and `performance.now()` are untouched. */
const SEED = (mode, theme, density) => `
  try { localStorage.setItem("ngfxe.mode", ${JSON.stringify(mode)}); localStorage.setItem("ngfxe.theme", ${JSON.stringify(mode)}); } catch {}
  try { if (${JSON.stringify(theme)} !== "default") localStorage.setItem("ngfxe.ui-theme", ${JSON.stringify(theme)}); } catch {}
  try { if (${JSON.stringify(density)} !== "auto") localStorage.setItem("ngfxe.density", ${JSON.stringify(density)}); } catch {}
  try {
    if (navigator.storage) navigator.storage.estimate = () => Promise.resolve({ usage: 0, quota: 10 * 1024 ** 3 });
  } catch {}
  (() => {
    const Real = Date;
    const start = performance.now();
    const clock = () => ${PINNED_AT} + Math.floor(performance.now() - start);
    function Pinned(...a) {
      if (!new.target) return new Real(clock()).toString();
      return Reflect.construct(Real, a.length === 0 ? [clock()] : a, new.target);
    }
    Object.setPrototypeOf(Pinned, Real);
    Pinned.prototype = Real.prototype;
    Pinned.now = clock;
    Object.defineProperty(Real.prototype, "constructor", { value: Pinned, writable: true, configurable: true });
    window.Date = Pinned;
    Object.defineProperty(performance, "timeOrigin", { value: ${PINNED_AT} - start, configurable: true });
  })();
`;

/** Painted out of both shots before they are compared: none, since the still page leaves nothing live. A selector added
 *  here is reported beside every shot it covers. */
const MASKS = [];

/** The densities `--density` takes: the page's own, or one chosen for the device (`@ngfxe/ui-kit`'s `DENSITIES`). */
const DENSITIES = ["auto", "compact", "comfortable"];

/** The themes (`--theme`): the default first, then each named; the densities (`--density`), `auto` alone by default.
 *  Where there is more than one of either, each theme in each density is run by this script again with
 *  `NGFXE_MATRIX_THEME` and `NGFXE_MATRIX_DENSITY` naming them. */
const themes = ["default", ...list("--theme", "").filter((t) => t !== "default")];
const densities = list("--density", "auto");
const theme = process.env.NGFXE_MATRIX_THEME ?? "default";
const density = process.env.NGFXE_MATRIX_DENSITY ?? densities[0];
if (![...densities, density].every((x) => DENSITIES.includes(x))) {
  console.error(`matrix: --density takes ${DENSITIES.join(", ")}`);
  process.exit(2);
}
if (process.env.NGFXE_MATRIX_THEME === undefined && (themes.length > 1 || densities.length > 1)) {
  let worst = 0;
  for (const t of themes)
    for (const dn of densities) {
      const run = spawnSync(process.execPath, [import.meta.filename, ...args], {
        stdio: "inherit",
        env: { ...process.env, NGFXE_MATRIX_THEME: t, NGFXE_MATRIX_DENSITY: dn },
      });
      worst = Math.max(worst, run.status ?? 2);
    }
  process.exit(worst);
}
const root = opt("--root", process.env.NGFXE_UI_MATRIX ?? join(tmpdir(), "ngfxe-ui-matrix"));
const home = join(root, hostname().toLowerCase(), density === "auto" ? theme : `${theme}-${density}`);
const baseDir = join(home, "baseline");
const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
const runDir = compareMode ? join(home, "runs", stamp) : null;
const shotDir = compareMode ? join(runDir, "shots") : baseDir;
const only = opt("--only") ? new Set(list("--only", "")) : null;
const skip = opt("--skip") ? new Set(list("--skip", "")) : null;
const statesOnly = opt("--states") ? new Set(list("--states", "")) : null;
const widths = list("--widths", Object.keys(SIZES).join(","));
const modes = list("--modes", "dark,light");
const pointers = list("--pointers", "mouse,finger");
const jobs = Math.max(1, Number(opt("--jobs", "3")));
const threshold = Number(opt("--threshold", "0.1"));
const maxPixels = Number(opt("--pixels", "16"));
mkdirSync(shotDir, { recursive: true });

/** The page's sources in this tree: the app's, the kit's and the core client's (`--url`'s page may be another's). */
const SOURCES = ["src", "index.html", "../../../shared/libs/ui/ngfxe-ui-kit/src", "../../libs/app/ngfxe-core/src"];

/** The tree this runs in: its commit, and its page's sources changed since (`git status`'s lines). */
function tree() {
  const git = (...a) => execFileSync("git", a, { cwd: join(import.meta.dirname, ".."), encoding: "utf8" }).trim();
  try {
    const changed = git("status", "--porcelain", "--", ...SOURCES);
    return { commit: git("rev-parse", "HEAD"), changed: changed === "" ? [] : changed.split("\n") };
  } catch {
    return { commit: null, changed: [] };
  }
}

/** The app's address: `--url`, else Vite's dev server started here. */
async function serve() {
  const given = opt("--url");
  if (given) return { url: given, stop: () => {} };
  const app = join(import.meta.dirname, "..");
  const vite = join(app, "..", "..", "..", "..", "node_modules", "vite", "bin", "vite.js");
  // a free port of the system's choosing, not one of the fixed ones other local servers keep
  const port = await new Promise((ok, fail) => {
    const probe = createServer().once("error", fail);
    probe.listen(0, "127.0.0.1", () => {
      const { port: free } = probe.address();
      probe.close(() => ok(free));
    });
  });
  // the dev server serves the default theme alone unless every theme is asked for: a matrix naming another theme asks
  // for all, for each of its runs (the default's too, so its pages are the same build's)
  const every = themes.length > 1 ? { NGFXE_UI_THEMES: "all" } : {};
  const child = spawn(process.execPath, [vite, "--host", "127.0.0.1", "--port", String(port), "--strictPort"], {
    cwd: app,
    env: { ...process.env, NO_COLOR: "1", ...every },
    stdio: ["ignore", "pipe", "pipe"],
  });
  let said = "";
  let ended = false;
  child.stdout.on("data", (d) => (said += d));
  child.stderr.on("data", (d) => (said += d));
  child.on("exit", () => (ended = true));
  // its banner's "Local" (a colour code may precede the colon), waited for long: a loaded machine starts it slowly
  await until(async () => (/\bLocal\b/.test(said) || ended ? true : null), 120000, "Vite's dev server");
  if (ended) throw new Error(`Vite's dev server ended: ${said}`);
  return { url: `http://127.0.0.1:${port}/`, stop: () => child.kill() };
}

// — the screens: each a journey on a fresh page, its states shot as it goes. An unreachable state is reported and
// skipped, the journey going on where it can; a lost way (`Lost`) fails the matrix. —

/** The page's driver for one window: navigation, a pointer's or a finger's press, keys, text, a shot. */
function driver(p, ctx, base, shots, skipped, lost, absent) {
  const finger = ctx.pointer === "finger";
  // the window's states, each run and its changes undone whatever its end (`./matrix-state.mjs`)
  const states = stateRunner({
    at: `__${ctx.size}__${ctx.pointer}__${ctx.mode}`,
    lost,
    absent,
    skipped,
    escape: () => d.escape(),
  });
  const has = (sel) => p.eval(`!!document.querySelector(${JSON.stringify(sel)}) || null`);
  /** The page's expression for the first shown element of `sel` whose label or text holds `text`. */
  const first = (sel, text) => `[...document.querySelectorAll(${JSON.stringify(sel)})].find((e) => {
        const b = e.getBoundingClientRect();
        const t = ${JSON.stringify(text)};
        return b.width > 0 && b.height > 0 && (t === "" || (e.getAttribute("aria-label") || e.textContent).includes(t));
      })`;
  const centre = async (sel, text = "") => {
    const at = await p.eval(`(() => {
      const el = ${first(sel, text)};
      if (!el) return null;
      el.scrollIntoView({ block: "nearest" });
      const b = el.getBoundingClientRect();
      return { x: b.x + b.width / 2, y: b.y + b.height / 2 };
    })()`);
    if (!at) throw new Error(`nothing to press: ${sel} ${text}`.trim());
    return at;
  };
  const d = {
    finger,
    ctx,
    /** The window's pointer and scale, as `./matrix-states.mjs`'s `stripFor` takes them. */
    win: { finger, dpr: ctx.dpr },
    has,
    /** Whether what `press` would press can be (a greyed item cannot: its state is not reached), null where none is. */
    enabled(sel, text = "") {
      return p.eval(`(() => {
        const el = ${first(sel, text)};
        return el ? !el.matches('[disabled], [aria-disabled="true"], [data-disabled]') : null;
      })()`);
    },
    async go(params = {}) {
      const u = new URL(base);
      u.searchParams.set("core", "demo");
      u.searchParams.set("still", "1");
      for (const [k, v] of Object.entries(params)) u.searchParams.set(k, v);
      await p.send("Page.navigate", { url: u.href });
      try {
        await until(() => has("#root > *"), 30000, "the page");
      } catch (e) {
        // what the page was doing when it never came: the document's state, #root's contents, the page's errors so far
        // and the server's answer for the document now
        const doc = await p
          .eval(
            `({ state: document.readyState, url: location.href, root: (document.getElementById("root")?.outerHTML ?? "no #root").slice(0, 200) })`,
          )
          .catch((x) => ({ state: `no answer from the page: ${String(x?.message ?? x).split("\n")[0]}` }));
        const served = await fetch(u.href)
          .then((r) => `${String(r.status)} ${r.statusText}, ${r.headers.get("content-type") ?? "no type"}`)
          .catch((x) => `no answer: ${String(x?.message ?? x)}`);
        throw new Error(
          `${String(e.message ?? e).split("\n")[0]}; the document ${JSON.stringify(doc)}; the server's answer for it: ${served}; the page's errors so far: ${JSON.stringify(ctx.errors?.slice(-3) ?? [])}`,
          { cause: e },
        );
      }
      await until(() => has("[data-fonts-ready]"), 30000, "the page's fonts");
      // another theme's run on a page without it (a one-look build, `--url`'s) would shoot the default's look under the
      // other's name: the page must wear the run's theme, else the run fails
      if (theme !== "default")
        await until(
          () => p.eval(`document.documentElement.dataset.uiTheme === ${JSON.stringify(theme)} || null`),
          10000,
          `the theme ${theme}`,
        ).catch(() => d.lost(`the page never wore the theme ${theme}: a build of one look (NGFXE_UI_THEMES=all)`));
      // a chosen density's run likewise: the page must wear it, else it shoots the window's own under its name
      if (density !== "auto")
        await until(
          () => p.eval(`document.documentElement.dataset.density === ${JSON.stringify(density)} || null`),
          10000,
          `the density ${density}`,
        ).catch(() => d.lost(`the page never wore the density ${density}`));
    },
    async wait(sel, ms = 15000) {
      await until(() => has(sel), ms, sel);
    },
    /** The mouse moved over the first `sel` (holding `text`): its hover, and its tooltip once it shows. */
    async hover(sel, text = "") {
      const at = await centre(sel, text);
      await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
      await sleep(250);
    },
    /** A page of the app's own other than its main one (`path` from the app's address: the access page), its fonts
     *  waited for and marked as the main page marks them. */
    async goTo(path) {
      await p.send("Page.navigate", { url: new URL(path, base).href });
      await until(() => has("body > *"), 30000, path);
      await p.eval(
        "document.fonts.ready.then(() => { document.documentElement.dataset.fontsReady = ''; return true; })",
      );
    },
    async press(sel, text = "") {
      const at = await centre(sel, text);
      if (finger) {
        await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: at.x, y: at.y }] });
        await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
      } else {
        await p.click(at.x, at.y);
      }
      await sleep(350);
    },
    async drag(sel, dy) {
      const at = await centre(sel);
      const steps = 8;
      await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: at.x, y: at.y }] });
      for (let i = 1; i <= steps; i++) {
        await p.send("Input.dispatchTouchEvent", {
          type: "touchMove",
          touchPoints: [{ x: at.x, y: at.y + (dy * i) / steps }],
        });
        await sleep(16);
      }
      await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
      await sleep(500);
    },
    async key(key, code, keyCode, modifiers = 0) {
      for (const type of ["keyDown", "keyUp"])
        await p.send("Input.dispatchKeyEvent", { type, key, code, windowsVirtualKeyCode: keyCode, modifiers });
      await sleep(300);
    },
    escape: () => d.key("Escape", "Escape", 27),
    async type(text) {
      await p.send("Input.insertText", { text });
      await sleep(250);
    },
    /** The option of the list `sel` with this value, chosen as its change event says it. */
    async choose(sel, value) {
      await d.wait(sel, 5000);
      await p.eval(`(() => {
        const s = document.querySelector(${JSON.stringify(sel)});
        Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value").set.call(s, ${JSON.stringify(value)});
        s.dispatchEvent(new Event("change", { bubbles: true }));
      })()`);
      await sleep(350);
    },
    /** A picture drawn in the page, given to the file field `sel`: a hill, a house and the sun. */
    async pickPicture(sel) {
      await d.wait(sel, 5000);
      await p.eval(`(async () => {
        const c = Object.assign(document.createElement("canvas"), { width: 288, height: 112 });
        const g = c.getContext("2d");
        g.fillStyle = "#fff"; g.fillRect(0, 0, 288, 112);
        g.fillStyle = "#222"; g.beginPath(); g.ellipse(144, 130, 170, 50, 0, 0, 7); g.fill();
        g.fillRect(60, 48, 56, 44); g.beginPath(); g.moveTo(48, 50); g.lineTo(88, 18); g.lineTo(128, 50); g.fill();
        g.beginPath(); g.arc(230, 34, 18, 0, 7); g.fill();
        const blob = await new Promise((r) => c.toBlob(r, "image/png"));
        const files = new DataTransfer();
        files.items.add(new File([blob], "house.png", { type: "image/png" }));
        const input = document.querySelector(${JSON.stringify(sel)});
        input.files = files.files;
        input.dispatchEvent(new Event("change", { bubbles: true }));
        return true;
      })()`);
      await sleep(350);
    },
    /** The palette, its search `words` typed (none: as it opens). */
    async palette(words = "") {
      await d.key("k", "KeyK", 75, 2);
      if (!(await has("[cmdk-root]"))) await d.press("[data-palette-hint]");
      await d.wait("[cmdk-root]", 5000);
      if (words !== "") await d.type(words);
    },
    /** A command of the palette run by its words. */
    async command(words) {
      await d.palette(words);
      await d.press("[cmdk-item]", words);
      await sleep(400);
    },
    async shot(state, { whole = false, pointer = false, said = false } = {}) {
      // a state not asked for (`--states`): its way walked, no shot taken
      if (statesOnly !== null && !statesOnly.has(state)) return;
      const name = `${state}__${ctx.size}__${ctx.pointer}__${ctx.mode}`;
      // the skin editor's words that come and go waited out (`EDITOR_SETTLED`), so a shot shows the state's own the same
      // every run, not a refusal or a draft's or check's moment left by the state before; `said`: a state shot for the
      // refusal its hint line says, which it waits for itself
      if (!said) {
        await until(() => p.eval(EDITOR_SETTLED), EDITOR_SETTLE_MS, "the skin editor's words settled").catch(() =>
          console.log(
            `matrix: ${name}: the skin editor's words not settled in ${EDITOR_SETTLE_MS} ms, shot as they are`,
          ),
        );
      }
      // the mouse parked off the page: the page may have moved under where it was pressed (a dialog re-centred as a
      // section opens), and Chrome updates the hover at a moment of its own, so a shot shows no hover, the same every
      // run; with `pointer` (a key hovered or held) the pointer stays where the state put it
      if (!finger && !pointer) await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: -1, y: -1 });
      await p.eval("document.fonts.ready.then(() => true)");
      await until(() => has("[data-fonts-ready]"), 10000, "the page's fonts");
      const masks = MASKS.length
        ? await p.eval(`[${MASKS.map((m) => JSON.stringify(m)).join(",")}].flatMap((sel) =>
            [...document.querySelectorAll(sel)].map((e) => { const r = e.getBoundingClientRect(); return { sel, x: r.x, y: r.y, w: r.width, h: r.height }; }))`)
        : [];
      // a whole page: the window as tall as the page while shot, at a lower scale where its pixels would pass the 16384
      // a capture holds (past them Chrome draws the page's top again)
      const tall = whole ? await p.eval("Math.ceil(document.documentElement.scrollHeight)") : 0;
      const dpr = whole ? Math.min(ctx.dpr, Math.max(0.25, Math.floor((CAPTURE_PX / tall) * 100) / 100)) : ctx.dpr;
      if (whole) {
        await p.send("Emulation.setDeviceMetricsOverride", { ...ctx.metrics, height: tall, deviceScaleFactor: dpr });
        await sleep(400);
      }
      let data;
      let checks;
      try {
        // no held page sound in a shot: a hold may return after Start's wait, so it is read before and right after each
        // capture, and a capture it came into is taken again (`unheldCapture`); a hold that stays fails the state, each
        // hold reported with why (`holdSeen`)
        ({ data } = await unheldCapture(
          p,
          name,
          async () => {
            await p.eval("new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(() => ok(true))))");
            await sleep(120);
            // one capture: a capture makes Chrome draw a frame of its own, and one soon after another may show a layer
            // not yet redrawn at full scale (blurred); a whole page's capture gets longer than the client's deadline
            return p.send("Page.captureScreenshot", { format: "png" }, whole ? { deadline: 120_000 } : {});
          },
          { fail: (why) => d.lost(why) },
        ));
        // the visual detectors, after the capture (they change nothing, but a shot never depends on them), on the page
        // as shot, a whole page's window still as tall
        checks = checksOn ? JSON.parse(await p.eval(VISUAL_CHECKS)) : null;
        // the skin editor's own on its shots: its marks' contrast against the picture (a second capture, the editor's
        // drawings hidden), their casings, what covers them, the hint line
        if (checks !== null) checks.push(...(await editorChecks(p, dpr)));
      } finally {
        if (whole) await p.send("Emulation.setDeviceMetricsOverride", ctx.metrics);
      }
      writeFileSync(join(shotDir, `${name}.png`), Buffer.from(data, "base64"));
      writeFileSync(
        join(shotDir, `${name}.json`),
        JSON.stringify({
          screen: ctx.screen,
          state,
          size: ctx.size,
          pointer: ctx.pointer,
          mode: ctx.mode,
          dpr,
          masks,
          checks,
        }),
      );
      shots.push(name);
      // status bar items drawn over each other or past its end (the visual rule `bar`) fail the run, the shot kept to
      // be seen: the one visual rule that fails it, since an overlap in the bar is a defect a person sees
      for (const c of checks ?? []) {
        if (c.rule !== "bar") continue;
        console.log(`matrix: bar ${name}: ${c.detail}`);
        lost.push(`${name}: bar: ${c.detail}`);
      }
      // the state's walk, where one is asked (`--walk`), on the page as shot
      if (walkOn && WALK.has(state) && !whole)
        await walkState(d, state).catch((e) => {
          d.skip(`walk-${state}`, String(e.message ?? e).split("\n")[0]);
        });
      // the picture as shot, at its scale, for a state that measures it
      return { png: Buffer.from(data, "base64"), dpr };
    },
    /** Keeps a picture a state made itself (a strip or a sheet of clips) as a shot of `state`, with `meta` beside it:
     *  its findings (`checks`) and its width in CSS px (`width`), for the checks pages. */
    /** A control's strip (`./matrix-states.mjs`'s `stripFor`) kept as `state`'s shot. */
    keepStrip(state, s) {
      d.keep(state, s.png, {
        checks: s.checks,
        width: s.picture.w / ctx.dpr,
        control: { label: s.label },
        cells: s.cells,
        focusVisible: s.focus,
      });
    },
    keep(state, png, { checks = [], ...meta } = {}) {
      const name = `${state}__${ctx.size}__${ctx.pointer}__${ctx.mode}`;
      writeFileSync(join(shotDir, `${name}.png`), png);
      writeFileSync(
        join(shotDir, `${name}.json`),
        JSON.stringify({
          screen: ctx.screen,
          state,
          size: ctx.size,
          pointer: ctx.pointer,
          mode: ctx.mode,
          dpr: ctx.dpr,
          masks: [],
          checks: checksOn ? checks : null,
          ...meta,
        }),
      );
      shots.push(name);
    },
    skip(state, why) {
      skipped.push(`${state}__${ctx.size}__${ctx.pointer}__${ctx.mode}: ${why}`);
    },
    /** The first `sel` scrolled into its scroller's view (a sheet's row below its fold). */
    async reveal(sel) {
      await p.eval(`document.querySelector(${JSON.stringify(sel)})?.scrollIntoView({ block: "nearest" }) ?? true`);
      await sleep(300);
    },
    /** Files given to the page's picker `<input id=ID type=file>` as a person's choice answers it: made in the page,
     *  each by its name (the demo core knows a file by its name). */
    async give(id, names) {
      await p.eval(`(() => {
        const input = document.getElementById(${JSON.stringify(id)});
        if (!(input instanceof HTMLInputElement)) throw new Error("no picker #" + ${JSON.stringify(id)});
        const given = new DataTransfer();
        for (const n of ${JSON.stringify(names)}) given.items.add(new File(["a demo file"], n));
        input.files = given.files;
        input.dispatchEvent(new Event("change", { bubbles: true }));
      })()`);
    },
    /** The running phone's page's shell (`data-shell`: desktop, tablet or phone), null where there is none. */
    shell: () => p.eval(`document.querySelector("[data-shell]")?.dataset.shell ?? null`),
    /** Throws the matrix's own failure: `why` the way it no longer finds ([`Lost`]). */
    lost(why) {
      throw new Lost(why);
    },
    /** Ends the state as absent by design in this build (`why`: [`Absent`]). */
    absent(why) {
      throw new Absent(why);
    },
    /** Runs `f` (a state's steps and its shot): an unreachable state is skipped and reported; a lost way (`Lost`) fails
     *  the run; a state absent by design in this build (`Absent`) is reported so. What it changed to be shot (`undo`'s)
     *  is put back however it ends (`./matrix-state.mjs`). */
    state: (name, f) => states.state(name, f),
    /** Keeps what undoes a change the running state just made (the diagnostics mark, a bar hidden, a view switched):
     *  run when the state ends, however it ends, so a lost state leaves nothing to the states after it. */
    undo: (f) => states.undo(f),
  };
  return d;
}

/** How long the phone's sound may take to be attached, and then stay held, after its Start, ms each (`startDemo`). */
const SOUND_SETTLES_MS = 10000;

/** How long a bare audio context on the host is given to run and its clock to move, ms (`hostAudioRuns`). */
const HOST_AUDIO_MS = 5000;

/** The page's sound (page expression): `attached` once the phone's output is on the page's context
 *  (`window.__ngfxe.state().sound.out`), set in the same turn as the store hands the context over and judges it, so
 *  from then on the item says what the context does; `held`, the context held back. */
const SOUND = `(() => {
  const s = window.__ngfxe?.state().sound ?? null;
  const item = !!document.querySelector('[data-indicator="sound"][data-sound="held"]');
  return { attached: s !== null && s.out !== null, held: item || (s !== null && s.held) };
})()`;

/** Starts the Demo phone from Home and waits for it to run and its sound to settle: Start's click makes the audio
 *  context, held until Chrome runs it (*Held*, *Tap anywhere for sound*), then *Silent*. It waits for the sound to be
 *  attached (`SOUND`; before then the item already reads *on*), then not held. Neither is masked: past
 *  `SOUND_SETTLES_MS` the screen fails in words, after checking that the host renders sound at all (`hostAudioRuns`).
 */
async function startDemo(d, which = "Demo phone") {
  await d.wait('button[data-product="AB-12"]');
  await d.press(`button[aria-label="Start ${which}"]`);
  await d.wait("[data-phone-keys]", 60000);
  // once the phone's keys are there: how long until the sound was attached and how long it stayed held (0: never seen
  // held), on the console
  const from = Date.now();
  const attached = await until(
    async () => ((await d.ctx.page.eval(SOUND)).attached ? { ms: Date.now() - from } : null),
    SOUND_SETTLES_MS,
    "the page's sound attached",
  ).catch(() => null);
  if (attached === null) {
    console.log(`matrix: ${d.ctx.size} ${d.ctx.pointer} ${d.ctx.mode}: the phone's sound never attached`);
    d.lost(`the page's sound not attached ${SOUND_SETTLES_MS / 1000} s after Start: no phone output on its context`);
  }
  let seen = false;
  const settled = await until(
    async () => {
      const s = await d.ctx.page.eval(SOUND);
      if (s.held) seen = true;
      return !s.held;
    },
    SOUND_SETTLES_MS,
    "the page's sound settled",
  ).then(
    () => true,
    () => false,
  );
  console.log(
    `matrix: ${d.ctx.size} ${d.ctx.pointer} ${d.ctx.mode}: the phone's sound held ${seen ? Date.now() - from : 0} ms after Start, attached ${attached.ms} ms after its keys${settled ? "" : " (never settled)"}`,
  );
  if (!settled) {
    const held = `the page's sound still held ${SOUND_SETTLES_MS / 1000} s after Start`;
    d.lost(
      (await hostAudioRuns(d.ctx.browser))
        ? `${held}: its AudioContext never ran`
        : `${held}; a bare context on this host also never ran (the host's audio is not rendering)`,
    );
  }
  await sleep(600);
}

/** A development build's "Diagnostics on" mark (`src/diag/mark.ts`), its module loaded from the dev server; nothing
 *  sent (the matrix's environment names no diagnostics). A build serves no source module, so the state is absent there.
 *  Returns its removal. */
async function diagMark(d) {
  const placed = await d.ctx.page.eval(
    `import("/src/diag/mark.ts").then((m) => { window.__matrixDiagOff = m.showMark(document); return true; }, () => false)`,
  );
  if (!placed) d.absent("the collector's mark module: the development server's alone, not a build's");
  await until(() => d.has("#ngfxe-diag-mark"), 5000, "the diagnostics mark");
  return () => d.ctx.page.eval("(window.__matrixDiagOff?.(), true)");
}

/** Waits for the key-map editor's map: it opens empty and fills when the core's built-in map comes (enabling Built-in
 *  map), checking 200 ms after each change, so a shot could catch *0 keys bound*. Waits for Built-in map enabled and *N
 *  keys bound* above 0, else fails in words. */
async function keymapShown(d) {
  await until(
    () =>
      d.ctx.page.eval(`(() => {
        const box = document.querySelector('[role="dialog"]');
        if (!box) return null;
        const builtin = [...box.querySelectorAll("button")].find((b) => b.textContent.trim() === "Built-in map");
        const bound = [...box.querySelectorAll("span")]
          .map((s) => /^(\\d+) keys bound$/.exec(s.textContent.trim()))
          .find((m) => m !== null);
        return (!!builtin && !builtin.disabled && !!bound && Number(bound[1]) > 0) || null;
      })()`),
    10000,
    "the key map",
  ).catch(() =>
    d.lost("the key-map editor never showed its map: its Built-in map enabled and its keys bound above 0, in 10 s"),
  );
}

/** Whether this host renders sound at all: a bare audio context on a fresh `about:blank` page of the same browser, made
 *  in a click as a person's would be, running with its clock moving within `HOST_AUDIO_MS`. */
async function hostAudioRuns(b) {
  const p = await freshPage(b);
  try {
    await p.eval(`document.addEventListener("click", () => {
      window.__bare = new AudioContext();
      void window.__bare.resume();
    }, { once: true }); true`);
    await p.click(4, 4);
    let first = null;
    const end = Date.now() + HOST_AUDIO_MS;
    while (Date.now() < end) {
      const s = await p.eval(`window.__bare ? { state: window.__bare.state, t: window.__bare.currentTime } : null`);
      if (s?.state === "running") {
        if (first === null) first = s.t;
        else if (s.t > first) return true;
      }
      await sleep(200);
    }
    return false;
  } catch {
    return false;
  } finally {
    await p.close();
  }
}

/** The sections a phone's sheet keeps under its ⋯ rather than as tabs, by the ⋯'s item. */
const UNDER_MORE = { keyboard: "Keyboard map", logs: "Logs", developer: "Developer" };

/** Shows the running phone's menu section `id`: the rail's icon, else the controls' Menu and the sheet's tab, or its
 *  ⋯'s item where the section is no tab. */
async function section(d, id) {
  const open = `[data-menu="expanded"] [data-section-body="${id}"], [data-menu="sheet"] [data-section-body="${id}"]`;
  const tab = `[data-menu="sheet"] [role="tab"][data-section="${id}"]`;
  for (let i = 0; i < 3 && !(await d.has(open)); i++) {
    if ((await d.has('[data-menu="sheet"]')) && !(await d.has(tab)) && id in UNDER_MORE) {
      await d.press("[data-sheet-more]");
      await d.press('[role="menuitem"]', UNDER_MORE[id]);
      await sleep(400);
    } else if (await d.has('[data-menu="sheet"]')) await d.press(tab);
    else if (await d.has('[data-menu-toggle="controls"]')) await d.press('[data-menu-toggle="controls"]');
    // the menu's sheet open beside its own rail (a window too narrow for the docked panel): that rail's icon, the
    // page's own under the scrim
    else if (await d.has('[role="dialog"] [data-menu="rail"]'))
      await d.press(`[role="dialog"] [data-menu="rail"] [data-section="${id}"]`);
    else if (await d.has('[data-menu="rail"]')) await d.press(`[data-menu="rail"] [data-section="${id}"]`);
    else await d.press("[data-menu-toggle]");
  }
  await d.wait(open, 5000);
}

const SECTIONS = ["actions", "files", "config", "keyboard", "snapshots", "status", "logs"];

/** A long notice, as a phone's operator settings are told (`ngfxe-app-model`'s `settings.rs`): a toast that was once
 *  cut short. */
const LONG_NOTICE =
  'The operator sends its internet and multimedia settings: on "Connection settings received", press Options, then Save.';

/** Says `words` as a notice of `kind`, with a button named `action` where one is given, through the page's own notices
 *  (the kit's `notify`, the module the page loaded from the development server, found among what it loaded); false
 *  where it loaded none (a build). */
const NOTIFY = (words, kind = "info", action = "") => `(async () => {
  const url = performance.getEntriesByType("resource").map((e) => e.name).find((n) => n.includes("/components/sonner.tsx"));
  if (!url) return false;
  const m = await import(url);
  m.notify.${kind}(${JSON.stringify(words)}, ${action ? `{ action: { label: ${JSON.stringify(action)}, onClick: () => undefined } }` : "undefined"});
  return true;
})()`;

/** Marks `data-matrix-cut` on the smallest shown element whose words start with `start` and are cut short (wider
 *  than its box); true where one is. */
const MARK_CUT = (start) => `(() => {
  const all = [...document.querySelectorAll("body *")].filter((e) => {
    const r = e.getBoundingClientRect();
    return r.width > 0 && r.height > 0 && e.textContent.trim().startsWith(${JSON.stringify(start)}) && e.scrollWidth > e.clientWidth + 1;
  });
  const el = all.at(-1);
  if (!el) return null;
  el.setAttribute("data-matrix-cut", "");
  return true;
})()`;

/** An iPhone's Safari, as the install offer tells it (`src/model/pwa/offer.ts`'s `iosShare`). */
const IOS_SAFARI =
  "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1";

/** Android's Chrome and Firefox, as it tells them (`androidKind`). */
const ANDROID_CHROME =
  "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/153.0.0.0 Mobile Safari/537.36";
const ANDROID_FIREFOX = "Mozilla/5.0 (Android 14; Mobile; rv:146.0) Gecko/146.0 Firefox/146.0";

/** The browser's install question, as Chrome hands it to a page. */
const INSTALL_QUESTION = `(() => {
  const e = new Event("beforeinstallprompt", { cancelable: true });
  e.prompt = () => Promise.resolve();
  e.userChoice = Promise.resolve({ outcome: "dismissed" });
  window.dispatchEvent(e);
  return true;
})()`;

/** The phone's dialogs the palette opens while it runs, by the command's words and the shot's name. */
const PHONE_DIALOGS = [
  ["Incoming message", "dialog-sms"],
  ["Incoming multimedia message", "dialog-mms"],
  ["Incoming e-mail", "dialog-mail"],
  ["Synchronisation", "dialog-sync"],
  ["Java app over the air", "dialog-ota"],
  ["Incoming call", "dialog-call"],
  ["About this phone", "dialog-about"],
  ["Edit keyboard map", "dialog-keymap-editor"],
  ["Credits and notices", "dialog-credits"],
  ["Diagnostics", "dialog-diagnostics"],
  ["Privacy", "dialog-privacy"],
  ["Quick guide", "dialog-guide"],
  ["Stop the phone", "dialog-stop"],
];

/** What the demo phone sent, each with the page it is asked for with (`src/core/mockReceived.ts`). */
const CAME_STATES = [
  ["coming", { came: "coming" }],
  ["picture", { came: "picture" }],
  ["card", { came: "card" }],
  ["saved", { came: "picture" }],
  ["broken", { came: "broken" }],
  ["several", { came: "several" }],
  ["desktop", { came: "several", host: "desktop" }],
  ["asks", { came: "several" }],
  ["queue", { came: "picture", queue: "sending" }],
  ["turn", { came: "picture", queue: "inbox" }],
  ["empty", { came: "empty", queue: "1" }],
];

/** The states of the demo's file on its way to the phone (`src/core/mockSend.ts`), in the order a person meets them. */
const SEND_STATES = [
  "waiting",
  "connecting",
  "step",
  "first",
  "accept",
  "code",
  "name",
  "sending",
  "saving",
  "install",
  "inbox",
  "list",
  "installed",
  "sent",
  "phone_off",
  "no_answer",
  "unnoticed",
  "no_room",
  "not_taken",
  "installer_open",
  "declined",
  "stopped",
  "broken",
  "cancelling",
  "cancelled",
  "several",
  "many",
  "mixed",
  "ways",
];

/** Send by in the install queue's head set to `via` (`""`: each file's own way), as a person's choice changes it. */
async function sendBy(d, via) {
  await d.ctx.page.eval(`(() => {
    const s = document.querySelector("[data-send-by] select");
    s.value = ${JSON.stringify(via)};
    s.dispatchEvent(new Event("change", { bubbles: true }));
  })()`);
}

/** The screens (`--only` names them): each a journey on a fresh page. */
const SCREENS = {
  // a phone's own files (`./matrix-files.mjs`)
  ...filesScreens({ start: startDemo, section }),
  ...cardScreens({ start: startDemo, section }),

  async home(d) {
    await d.go();
    await d.wait('button[data-product="AB-12"]');
    await d.state("home", () => d.shot("home"));
    // a development build's diagnostics mark, in Home's status bar
    await d.state("home-diag", async () => {
      d.undo(await diagMark(d));
      await d.shot("home-diag");
    });
    await d.state("home-theme-menu", async () => {
      await d.press('button[aria-label="Settings"]');
      await d.shot("home-theme-menu");
      await d.escape();
    });
    await d.state("home-instance-menu", async () => {
      await d.press('button[aria-label="Actions for Demo phone"]');
      await d.shot("home-instance-menu");
      await d.escape();
    });
    await d.state("palette-empty", async () => {
      await d.palette();
      await d.shot("palette-empty");
      await d.escape();
    });
    await d.state("palette-results", async () => {
      await d.palette("phone");
      await d.shot("palette-results");
      await d.escape();
    });
    for (const [words, name] of [
      ["Privacy", "home-dialog-privacy"],
      ["Diagnostics", "home-dialog-diagnostics"],
      ["Edit keyboard map", "home-dialog-keymap-editor"],
    ])
      await d.state(name, async () => {
        await d.command(words);
        await d.wait('[role="dialog"]', 5000);
        if (name === "home-dialog-keymap-editor") await keymapShown(d);
        await d.shot(name);
        await d.escape();
      });
    // the quick guide from the bar's Guide, at its top and scrolled to its end (its links, a phone's Close)
    for (const [name, end] of [
      ["home-dialog-guide", false],
      ["home-dialog-guide-end", true],
    ])
      await d.state(name, async () => {
        if (!(await d.has('[data-project-link="guide"]'))) d.lost("no Guide in Home's bar");
        await d.press('[data-project-link="guide"]');
        await d.wait("[data-guide-dialog]", 5000);
        if (end) {
          await d.ctx.page.eval(`(() => {
            const b = document.querySelector("[data-guide-dialog] [data-slot=dialog-body]");
            if (b) b.scrollTop = b.scrollHeight;
            return true;
          })()`);
          await sleep(300);
        }
        await d.shot(name);
        await d.escape();
      });
  },

  // Settings › Storage…: what the demo keeps with sizes and its leftover, then each question; the browser's count
  // wrong (`storage=wrong`: read back as nearly 4 GiB), never shown: the size used is still what ngfxe keeps
  async "home-storage"(d) {
    const open = async () => {
      await d.press('button[aria-label="Settings"]');
      await d.press('[role="menuitem"]', "Storage…");
      await d.wait("[data-storage-rows]", 5000);
    };
    await d.go();
    await d.wait('button[data-product="AB-12"]');
    await d.state("home-storage", async () => {
      await open();
      await d.shot("home-storage");
      await d.escape();
    });
    for (const [button, name] of [
      ["[data-storage-leftovers]", "home-storage-leftovers"],
      ["[data-storage-clear]", "home-storage-clear"],
    ])
      await d.state(name, async () => {
        await open();
        await d.press(button);
        await d.wait('[role="alertdialog"]', 5000);
        await d.shot(name);
        await d.escape();
        await d.escape();
      });
    await d.go({ storage: "wrong" });
    await d.wait('button[data-product="AB-12"]');
    await d.state("home-storage-wrong", async () => {
      await open();
      await d.shot("home-storage-wrong");
      await d.escape();
    });
  },

  async "home-empty"(d) {
    await d.go({ phones: "none" });
    await d.wait('button[data-product="AB-12"]');
    await d.state("home-empty", () => d.shot("home-empty"));
  },

  // Home as the browser deleted the phones' files: one phone named, and more than the note names
  async "home-gone"(d) {
    for (const [state, names] of [
      ["home-gone", ["Nokia 6230"]],
      ["home-gone-many", ["Nokia 6230 V 05.50", "Everyday phone", "Nokia 7610", "Nokia 6600", "Nokia 6220"]],
    ])
      await d.state(state, async () => {
        const noted = JSON.stringify({ phones: [], gone: names });
        await d.ctx.page.send("Page.addScriptToEvaluateOnNewDocument", {
          source: `try { localStorage.setItem("ngfxe.phones", ${JSON.stringify(noted)}); } catch {}`,
        });
        await d.go({ storage: "gone" });
        await d.wait("[data-gone-phones]", 5000);
        await d.shot(state);
      });
  },

  // Home's Files no phone can run, which the demo core fills only when asked (a die no demo phone takes, in a die
  // cache read in place: `unrunnable=1`): an import never keeps such a file
  async "home-unrunnable"(d) {
    await d.go({ unrunnable: "1" });
    await d.wait('button[data-product="AB-12"]');
    await d.state("home-unrunnable", () => d.shot("home-unrunnable"));
  },

  async instance(d) {
    await d.go();
    await d.wait('button[data-product="AB-12"]');
    for (const [who, words, name] of [
      ["Demo phone", "Snapshots", "instance-snapshots"],
      ["Demo phone", "Rename", "instance-rename"],
      ["Demo phone", "Duplicate", "instance-duplicate"],
      // the demo's own phone has never run, so it has no memory to reset; the demo's everyday phone has
      ["Everyday phone", "Reset to factory state", "instance-reset"],
      ["Demo phone", "Delete", "instance-delete"],
    ])
      await d.state(name, async () => {
        await d.press(`button[aria-label="Actions for ${who}"]`);
        // a greyed item leaves its menu open, and a finger's action sheet is a dialog too, so the wait below would pass
        if ((await d.enabled('[role="menuitem"]', words)) === false) throw new Error(`greyed: ${words}`);
        await d.press('[role="menuitem"]', words);
        await d.wait('[role="dialog"], [role="alertdialog"]', 5000);
        await d.shot(name);
        await d.escape();
      });
    await d.state("instance-rename-long", async () => {
      await d.press('button[aria-label="Actions for Demo phone"]');
      await d.press('[role="menuitem"]', "Rename");
      await d.wait('[role="dialog"] input', 5000);
      await d.press('[role="dialog"] input');
      await d.key("a", "KeyA", 65, 2);
      await d.type("A phone instance with a very long name that runs on past the row's end, kept for good");
      await d.shot("instance-rename-long");
      // renamed by the dialog's own button, and the list shot once the dialog has gone (the row with its long name)
      await d.press('[role="dialog"] button', "Rename");
      await until(async () => !(await d.has('[role="dialog"]')) || null, 5000, "the rename dialog closed");
      await sleep(400);
      await d.shot("home-long-name");
    });
    // the long name cut short in its row, its whole words in a tooltip under a mouse
    if (!d.finger)
      await d.state("home-long-name-tip", async () => {
        if (!(await d.ctx.page.eval(MARK_CUT("A phone instance with a very long name"))))
          d.absent("no row's name cut short here");
        await d.hover("[data-matrix-cut]");
        await d.wait('[data-slot="tooltip-content"]', 5000);
        await d.shot("home-long-name-tip", { pointer: true });
      });
  },

  // The Skins page on the demo core: empty (`skins=none`); the built-in package alone with its Preview, the Duplicate
  // dialog (its offered id refused for the built-in's own, then saved, then offering Replace), an own package's menu
  // with Rename and Delete asked, a draft (`skins=draft`); the built-in library with sentence-long titles
  // (`skins=long`) and its dialogs, then with the editor's doors (`flag.skins.editor=on`); and a person's library
  // (`skins=library`): Home's model card and model page first (`MODEL_PICTURES_FIT`), a look switched on a card, its
  // Preview, a menu, Delete… of a package this version cannot use. In every state the page and each dialog fit the
  // window (`PAGE_FITS`, `DIALOG_FITS`) and every control is in sight without hover, finger-sized under a finger
  // (`SKINS_TARGETS`).
  async skins(d) {
    await d.go({ skins: "none" });
    await skinLibrary(d);
    await d.state("skins-empty", async () => {
      await d.wait('[data-empty="skins"]', 5000);
      await d.shot("skins-empty");
      await skinsPageFits(d);
      await skinsTargets(d);
    });
    await d.go();
    await skinLibrary(d);
    await d.wait('[data-skin-package="demo-phone"]', 5000);
    await d.state("skins", async () => {
      await d.shot("skins");
      await skinsPageFits(d);
      await skinsTargets(d);
    });
    await d.state("skins-preview", async () => {
      await d.press('[data-skin-package="demo-phone"] [data-skin-open]');
      await d.wait('[role="dialog"]', 5000);
      await d.shot("skins-preview");
      await skinsDialogFits(d);
    });
    await d.state("skins-duplicate", async () => {
      await duplicateAsked(d);
      await d.shot("skins-duplicate");
      await skinsDialogFits(d);
    });
    await d.state("skins-duplicate-refused", async () => {
      await duplicateAsked(d);
      await skinIdTyped(d, "demo-phone");
      await d.press('[role="dialog"] button[type="submit"]');
      await textShown(d, '[role="dialog"]', "built-in skin's id");
      await d.shot("skins-duplicate-refused");
      await d.escape();
    });
    // one of the person's own: the built-in package duplicated with the id the dialog offers
    await d.state("skins-mine", async () => {
      await duplicateAsked(d);
      await d.press('[role="dialog"] button[type="submit"]');
      await d.wait('[data-skin-package="demo-phone-copy"]', 5000);
      await until(async () => !(await d.has('[role="dialog"]')) || null, 5000, "the duplicate's dialog closed");
      await d.shot("skins-mine");
      await skinsPageFits(d);
      await skinsTargets(d);
    });
    await d.state("skins-duplicate-replace", async () => {
      await duplicateAsked(d);
      await skinIdTyped(d, "demo-phone-copy");
      await d.press('[role="dialog"] button[type="submit"]');
      await textShown(d, '[role="dialog"] button', "Replace");
      await d.shot("skins-duplicate-replace");
      await d.escape();
    });
    for (const [item, name] of [
      ["", "skins-menu"],
      ["Rename…", "skins-rename"],
      ["Delete…", "skins-delete"],
    ])
      await d.state(name, async () => {
        await d.press('button[aria-label="More for Demo Phone copy"]');
        await d.wait('[role="menuitem"]', 5000);
        if (item !== "") {
          await d.press('[role="menuitem"]', item);
          await d.wait('[role="dialog"], [role="alertdialog"]', 5000);
        }
        await d.shot(name);
        if (item === "") await d.escape();
        else await skinsDialogFits(d);
      });
    await d.go({ skins: "draft" });
    await skinLibrary(d);
    await d.state("skins-draft", async () => {
      await d.wait("[data-skin-draft]", 5000);
      await d.shot("skins-draft");
      await skinsPageFits(d);
      await skinsTargets(d);
    });
    // the built-in packages' library: titles a sentence long, a person's own package and its draft as long; the page,
    // and each dialog its actions open over it
    await d.go({ skins: "long" });
    await skinLibrary(d);
    await d.wait('[data-skin-package="demo-phone-drawings"]', 5000);
    await d.state("skins-long", async () => {
      await d.shot("skins-long");
      await skinsPageFits(d);
    });
    for (const [open, name] of [
      [() => d.press('[data-skin-package="demo-phone-drawings"] [data-skin-open]'), "skins-long-preview"],
      [() => d.press('[data-skin-package="demo-phone-drawings"] button', "Duplicate"), "skins-long-duplicate"],
      [() => d.press("[data-skin-draft] button", "Discard"), "skins-long-discard"],
    ])
      await d.state(name, async () => {
        await open();
        await d.wait('[role="dialog"], [role="alertdialog"]', 5000);
        await d.shot(name);
        await skinsDialogFits(d);
      });
    for (const [item, name] of [
      ["Rename…", "skins-long-rename"],
      ["Delete…", "skins-long-delete"],
    ])
      await d.state(name, async () => {
        await d.press('[data-skin-package="demo-phone-mine-long"] button[aria-label^="More for"]');
        await d.wait('[role="menuitem"]', 5000);
        await d.press('[role="menuitem"]', item);
        await d.wait('[role="dialog"], [role="alertdialog"]', 5000);
        await d.shot(name);
        await skinsDialogFits(d);
      });
    // a person's library: first Home's model card and the model's page, pictured by the model's skin's look (its blue),
    // the whole phone in its tile
    await d.go({ skins: "library" });
    await d.state("home-library", async () => {
      await modelPicturesFit(d, 1);
      await d.shot("home-library");
    });
    await d.state("model-library", async () => {
      await d.press('button[data-product="AB-12"]');
      await d.wait("#ngfxe-model-h", 5000);
      await modelPicturesFit(d, 1);
      await d.shot("model-library");
    });
    await d.go({ skins: "library" });
    await skinLibrary(d);
    await d.wait('[data-skin-package="demo-plain"]', 5000);
    await d.state("skins-library", async () => {
      await d.shot("skins-library");
      await skinsPageFits(d);
      await skinsTargets(d);
    });
    // a look switched on a card: the blue Demo Phone in colour, its chip marked, its tile its picture, the card in the
    // window's middle (held there at every width)
    await d.state("skins-library-look", async () => {
      await scrolledTo(d, '[data-skin-package="demo-colours"]');
      await d.press('[data-skin-package="demo-colours"] [data-look="blue"]');
      await until(
        () =>
          d.ctx.page.eval(
            `document.querySelector('[data-skin-package="demo-colours"] [data-skin-tile]')?.dataset.skinTile === "blue" || null`,
          ),
        5000,
        "the blue look's tile",
      ).catch(() => d.lost("the look's chip changed no tile"));
      await sleep(250);
      await d.shot("skins-library-look");
      await skinsPageFits(d);
      await skinsTargets(d);
    });
    // its Preview, on the look the card shows
    await d.state("skins-library-preview", async () => {
      await d.press('[data-skin-package="demo-colours"] [data-skin-open]');
      await d.wait('[role="dialog"] [data-skin-preview-picture] img', 5000);
      if (!(await d.has('[role="dialog"] [role="radio"][data-look="blue"][aria-checked="true"]')))
        d.lost("the Preview is not on the look its card showed");
      await d.shot("skins-library-preview");
      await skinsDialogFits(d);
    });
    // a person's own package's menu (a dropdown under a mouse, an action sheet under a finger)
    await d.state("skins-library-menu", async () => {
      const open = '[data-skin-package="my-colours"] button[aria-label^="More for"]';
      await scrolledTo(d, open);
      await d.press(open);
      await d.wait('[role="menuitem"]', 5000);
      await sleep(300);
      await d.shot("skins-library-menu");
      await d.escape();
    });
    // the package this version cannot use: its one action beside Export is a button, Delete…, asked
    await d.state("skins-library-delete-old", async () => {
      const open = '[data-skin-package="old-skin"] [data-skin-delete]';
      await scrolledTo(d, open);
      await d.press(open);
      await d.wait('[role="alertdialog"]', 5000);
      await sleep(300);
      await d.shot("skins-library-delete-old");
      await skinsDialogFits(d);
    });
    // *New skin…* (behind the editor's flag): its dialog as it opens (a photo the first way to start), then with
    // colours chosen (no photo asked)
    await d.state("skins-library-new", async () => {
      await scrolledTo(d, "[data-skin-new]");
      await d.press("[data-skin-new]");
      await d.wait('[role="dialog"] [data-skin-new-form]', 5000);
      await sleep(300);
      await d.shot("skins-library-new");
      await skinsDialogFits(d);
    });
    await d.state("skins-library-new-colours", async () => {
      await scrolledTo(d, "[data-skin-new]");
      await d.press("[data-skin-new]");
      await d.wait('[role="dialog"] [data-skin-new-form]', 5000);
      await d.press('[role="dialog"] [role="radio"]', "Colours only");
      await sleep(300);
      await d.shot("skins-library-new-colours");
      await skinsDialogFits(d);
    });
  },

  // The skin editor (behind `flag.skins.editor=on`) on the demo core's built-in package, from the Skins page: the
  // core's check answered; volup placed; the first change (key 4 dragged: unsaved, the canvas unmoved); the pointer
  // over the left soft key (a mouse's hover); key 4 dragged toward 5 and held (snap guides); a key selected from the
  // checklist; the Points tool on it; zoomed past 4:1; the dark ground; the top row's menu; *Save a copy…* refused; the
  // check's findings; the left view; a draft's resume question (`skins=draft`). A phone-shaped window shows it
  // read-only: those states are absent by design.
  async skinEditor(d) {
    await d.go({ "flag.skins.editor": "on" });
    await skinLibrary(d);
    await d.wait('[data-skin-package="demo-phone"]', 5000);
    await d.press('[data-skin-package="demo-phone"] button', "Edit");
    await d.wait('[role="application"]', 10000);
    await d.wait("[data-skin-canvas] image", 5000);
    const readOnly = await d.has("[data-read-only]");
    // the core's check answered before a shot: the checklist and the top row's count as they stay
    await d.wait("section[data-skin-checklist][data-checked]", 5000);
    if (!readOnly) await d.wait("[data-skin-checks][data-checked]", 5000);
    await d.state("skin-editor", async () => {
      await d.shot("skin-editor");
      if (readOnly) return;
      // the top row's two marks of the package's state (its save state, the check's count): one line each, by the lines
      // their words are laid in (a finger's mark is 44 px tall around one line; the count's state dot is a box beside
      // its words), checked per window: a second line would make the top row grow
      const lines = await d.ctx.page.eval(`(() => {
        const es = [...document.querySelectorAll("[data-skin-top-row] [data-skin-slot], [data-skin-top-row] [data-skin-checks]")];
        return Math.max(0, ...es.filter((e) => e.getClientRects().length > 0).map((e) => {
          const tops = [];
          const words = document.createTreeWalker(e, NodeFilter.SHOW_TEXT);
          for (let n = words.nextNode(); n !== null; n = words.nextNode()) {
            const r = document.createRange();
            r.selectNodeContents(n);
            tops.push(...[...r.getClientRects()].filter((q) => q.width >= 1).map((q) => q.top));
          }
          tops.sort((a, b) => a - b);
          return tops.filter((t, i) => i === 0 || t - tops[i - 1] >= 4).length;
        }));
      })()`);
      console.log(
        `matrix: the top row's marks: ${d.ctx.size} ${d.ctx.pointer} ${d.ctx.mode}: ${String(lines)} line(s)`,
      );
      if (lines > 1) d.lost(`a mark of the top row takes ${String(lines)} lines: the top row grows under it`);
    });
    // the first change (key 4 dragged 6 px right with the mouse, snapping off, let go): the top row says unsaved, and
    // nothing it shows or hides moves the canvas or the row's own controls (the canvas's top and each button and tab
    // where they were), checked per window
    await d.state("skin-editor-changed", async () => {
      if (readOnly) d.absent("a phone-sized window shows the skin read-only: nothing changes");
      if (d.finger) d.absent("the first change is made with a mouse; a finger's drag is the guides' state's");
      const p = d.ctx.page;
      // where the canvas is, and each top row control (buttons, the breadcrumb's) by name
      const places = () =>
        p.eval(`(() => {
          const canvas = document.querySelector('[role="application"]')?.getBoundingClientRect();
          const controls = [...document.querySelectorAll('[data-skin-top-row] button, [data-skin-top-row] [role="tab"]')]
            .filter((e) => e.getClientRects().length > 0)
            .map((e) => {
              const r = e.getBoundingClientRect();
              return [e.getAttribute("aria-label") || e.textContent.trim(), Math.round(r.x), Math.round(r.y)];
            });
          return { canvas: canvas === undefined ? null : Math.round(canvas.top), controls };
        })()`);
      const at = await p.eval(`(() => {
        const r = document.querySelector('[data-shape="key:11"]')?.getBoundingClientRect();
        return r === undefined ? null : { x: r.x + r.width / 2, y: r.y + r.height / 2 };
      })()`);
      if (at === null) d.lost("no key 4 on the canvas to drag");
      const before = await places();
      // Ctrl held: snapping off, the key where the pointer leads it
      const mouse = (type, x, buttons) =>
        p.send("Input.dispatchMouseEvent", { type, x, y: at.y, button: "left", buttons, clickCount: 1, modifiers: 2 });
      await mouse("mouseMoved", at.x, 0);
      await mouse("mousePressed", at.x, 1);
      for (let i = 1; i <= 6; i++) await mouse("mouseMoved", at.x + i, 1);
      await mouse("mouseReleased", at.x + 6, 0);
      d.undo(async () => {
        await d.key("z", "KeyZ", 90, 2);
        await d.escape();
        await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: -1, y: -1 });
      });
      await d.wait("[data-skin-unsaved]", 5000);
      const after = await places();
      const moved = after.controls
        .filter(([name, x, y]) => {
          const was = before.controls.find(([n]) => n === name);
          return was !== undefined && (was[1] !== x || was[2] !== y);
        })
        .map(([name]) => name);
      console.log(
        `matrix: the first change in the top row: ${d.ctx.size} ${d.ctx.pointer} ${d.ctx.mode}: the canvas's top ${String(before.canvas)} then ${String(after.canvas)}; moved: ${moved.join(", ") || "nothing"}`,
      );
      if (before.canvas !== after.canvas)
        d.lost(`the canvas moved ${String(after.canvas - before.canvas)} px as the first change showed in the top row`);
      if (moved.length > 0) d.lost(`the top row's ${moved.join(", ")} moved as the first change showed`);
      await d.shot("skin-editor-changed");
    });
    // a key the view leaves out placed (Place on volup's row): the Pen armed, the hint saying what is placed; Escape
    // after
    await d.state("skin-editor-place", async () => {
      if (readOnly) d.absent("a phone-sized window shows the skin read-only: nothing is placed");
      await d.reveal('button[aria-label="Place volup"]');
      await d.press('button[aria-label="Place volup"]');
      d.undo(() => d.escape());
      // Place arms the Pen (the strip's P)
      await d.wait('[role="toolbar"][aria-label="Tools"] button[aria-keyshortcuts="P"][aria-pressed="true"]', 5000);
      await d.shot("skin-editor-place");
    });
    await d.state("skin-editor-hover", async () => {
      if (readOnly) d.absent("a phone-sized window shows the skin read-only: no hint line");
      if (d.finger) d.absent("a finger hovers nothing: what a press would take shows under a mouse");
      const p = d.ctx.page;
      const at = await p.eval(`(() => {
        const r = document.querySelector('[data-shape="key:0"]')?.getBoundingClientRect();
        return r === undefined ? null : { x: r.x + r.width / 2, y: r.y + r.height / 2 };
      })()`);
      if (at === null) d.lost("no left soft key on the canvas to hover");
      await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
      d.undo(() => p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: -1, y: -1 }));
      await d.wait('[data-preview="hover"][data-preview-of="key:0"]', 5000);
      // the pointer kept on the key while shot: parked off the page, it would hover nothing
      await d.shot("skin-editor-hover", { pointer: true });
    });
    await d.state("skin-editor-guides", async () => {
      if (readOnly) d.absent("a phone-sized window shows the skin read-only: nothing is dragged");
      const p = d.ctx.page;
      // key 4 pressed at its middle and led 5 px toward key 5, held while shot (snap guides and labels); Escape gives
      // the drag up. A finger goes 10 px first, past its 8 px threshold (a mouse's is 3), then back (`SLOP_PX`)
      const at = await p.eval(`(() => {
        const r = document.querySelector('[data-shape="key:11"]')?.getBoundingClientRect();
        return r === undefined ? null : { x: r.x + r.width / 2, y: r.y + r.height / 2 };
      })()`);
      if (at === null) d.lost("no key 4 on the canvas to drag");
      const to = { x: at.x + 5, y: at.y };
      if (d.finger) {
        await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [at] });
        await p.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [{ x: at.x + 10, y: at.y }] });
        await p.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [to] });
      } else {
        await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
        await p.send("Input.dispatchMouseEvent", {
          type: "mousePressed",
          x: at.x,
          y: at.y,
          button: "left",
          clickCount: 1,
        });
        await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: to.x, y: to.y, button: "left", buttons: 1 });
      }
      d.undo(async () => {
        await d.escape();
        if (d.finger) await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
        else {
          await p.send("Input.dispatchMouseEvent", {
            type: "mouseReleased",
            x: to.x,
            y: to.y,
            button: "left",
            clickCount: 1,
          });
          await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: -1, y: -1 });
        }
      });
      await d.wait("[data-guide-label]", 5000);
      await d.shot("skin-editor-guides");
    });
    await d.state("skin-editor-key", async () => {
      await d.reveal('[role="treeitem"][aria-label="5, placed"]');
      await d.press('[role="treeitem"][aria-label="5, placed"]');
      await d.wait("[data-selected]", 5000);
      await d.shot("skin-editor-key");
    });
    await d.state("skin-editor-nodes", async () => {
      if (readOnly) d.absent("a phone-sized window shows the skin read-only: no tools");
      await d.press('[role="toolbar"][aria-label="Tools"] button[aria-keyshortcuts="A"]');
      d.undo(() => d.press('button[aria-label="Select"]'));
      await d.wait("[data-handles] [data-handle]", 5000);
      await d.shot("skin-editor-nodes");
    });
    await d.state("skin-editor-zoom", async () => {
      // zoom in until past 4:1 (from the fit the window sets), at most 16 presses
      const zoom = () =>
        d.ctx.page.eval(`Number(document.querySelector('[role="application"]')?.getAttribute("data-zoom")) || 0`);
      d.undo(() => d.press("button", "Fit"));
      for (let i = 0; i < 16 && (await zoom()) <= 4; i++) await d.press('button[aria-label="Zoom in"]');
      if ((await zoom()) <= 4) d.lost(`Zoom in stopped at ${String(await zoom())}:1, not past 4:1`);
      await d.shot("skin-editor-zoom");
    });
    await d.state("skin-editor-dark", async () => {
      if (readOnly) d.absent("a phone-sized window shows the skin read-only: no View menu");
      // the ground: the view's menu's
      await d.press('button[aria-label="View"]');
      await d.wait('[role="menuitemradio"]', 5000);
      await d.press('[role="menuitemradio"]', "Stage, dark");
      d.undo(async () => {
        await d.press('button[aria-label="View"]');
        await d.wait('[role="menuitemradio"]', 5000);
        await d.press('[role="menuitemradio"]', "Checkerboard");
      });
      await d.wait('[data-ground="dark"]', 5000);
      await d.shot("skin-editor-dark");
    });
    await d.state("skin-editor-menu", async () => {
      if (readOnly) d.absent("a phone-sized window shows the skin read-only: no menu of changes");
      await d.press('button[aria-label="More for this skin"]');
      await d.wait('[role="menuitem"]', 5000);
      await d.shot("skin-editor-menu");
      await d.escape();
    });
    // *Save a copy…* (the built-in package's own button): its title and id offered; then the source's id typed, refused
    // in the core's words as the id's error
    for (const [name, refused] of [
      ["skin-editor-copy", false],
      ["skin-editor-copy-refused", true],
    ])
      await d.state(name, async () => {
        if (readOnly) d.absent("a phone-sized window shows the skin read-only: no menu of changes");
        await d.press("[data-skin-actions] button", "Save a copy…");
        await d.wait('[role="dialog"] input[id$="-id"]', 5000);
        if (refused) {
          await skinIdTyped(d, "demo-phone");
          await d.press('[role="dialog"] button[type="submit"]');
          await textShown(d, '[role="dialog"]', "a copy needs an id of its own");
        }
        await d.shot(name);
        await d.escape();
      });
    await d.state("skin-editor-findings", async () => {
      if (readOnly) d.absent("a phone-sized window shows the skin read-only: no check's count");
      await d.press("button[data-skin-checks]");
      d.undo(() => d.press("button[data-skin-checks]"));
      await d.wait('ul[aria-label="Findings"] button[data-finding]', 5000);
      await d.shot("skin-editor-findings");
    });
    // the scale tool's two points pressed 120 px apart, then a length it does not take typed: the Millimetres field's
    // error; Escape gives the question up, nothing set
    await d.state("skin-editor-scale-refused", async () => {
      if (readOnly) d.absent("a phone-sized window shows the skin read-only: no tools");
      const p = d.ctx.page;
      await d.press('[role="toolbar"][aria-label="Tools"] button[aria-label="Scale"]');
      d.undo(async () => {
        await d.escape();
        if (await d.has('button[aria-label="Select"][aria-pressed="false"]'))
          await d.press('button[aria-label="Select"]');
      });
      const c = await p.eval(`(() => {
        const r = document.querySelector('[role="application"]')?.getBoundingClientRect();
        return r === undefined ? null : { x: r.x + r.width / 2, y: r.y + r.height / 2 };
      })()`);
      if (c === null) d.lost("no canvas to measure on");
      for (const y of [c.y - 60, c.y + 60]) {
        if (d.finger) {
          await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: c.x, y }] });
          await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
        } else await p.click(c.x, y);
        // two presses, not a double click (the canvas's 500 ms)
        await sleep(600);
      }
      await d.wait('[role="dialog"] input[inputmode="decimal"]', 5000);
      await d.press('[role="dialog"] input[inputmode="decimal"]');
      await d.type("0");
      await d.wait('[role="dialog"] [data-slot="form-field-error"]', 5000);
      await d.shot("skin-editor-scale-refused");
    });
    await d.state("skin-editor-left", async () => {
      // the view from the top row's breadcrumb's menu
      await d.press('button[data-crumb="view"]');
      await d.wait('[role="menuitemradio"]', 5000);
      await d.press('[role="menuitemradio"]', "Left");
      await d.wait('[role="application"][aria-label="Left of Demo Phone"]', 5000);
      await d.shot("skin-editor-left");
    });
    await d.go({ "flag.skins.editor": "on", skins: "draft" });
    await skinLibrary(d);
    await d.wait('[data-skin-package="demo-phone-copy"]', 5000);
    await d.state("skin-editor-resume", async () => {
      await d.press('[data-skin-package="demo-phone-copy"] button', "Edit");
      // asked in the kit's dialog: its answers at its foot
      await d.wait('[role="dialog"] [data-slot="dialog-footer"] button', 10000);
      await d.shot("skin-editor-resume");
    });
  },

  // The skin editor on the curved package (`skins=curves`): the Points tool on the up key (points by kind, handles),
  // all its points selected (Ctrl+A, the mixed fields), lsk's rounded corner (its radius dot, the Radius field); the
  // mirror: key 4 and its dashed partner 6, key 0 with no partner and the panel's reason, the axis tilted by its knob.
  // Read-only on a phone-shaped window, absent by design.
  async skinCurves(d) {
    await d.go({ "flag.skins.editor": "on", skins: "curves" });
    await skinLibrary(d);
    await d.wait('[data-skin-package="demo-curves"]', 5000);
    await d.press('[data-skin-package="demo-curves"] button', "Edit");
    await d.wait('[role="application"]', 10000);
    await d.wait("[data-skin-canvas] image", 5000);
    const readOnly = await d.has("[data-read-only]");
    await d.wait("section[data-skin-checklist][data-checked]", 5000);
    await d.state("skin-editor-curve", async () => {
      if (readOnly) d.absent("a phone-sized window shows the skin read-only: no tools");
      await d.reveal('[role="treeitem"][aria-label="up, placed"]');
      await d.press('[role="treeitem"][aria-label="up, placed"]');
      await d.press('[role="toolbar"][aria-label="Tools"] button[aria-keyshortcuts="A"]');
      d.undo(() => d.press('button[aria-label="Select"]'));
      // a curve's handles, the tips of `in` and `out`: drawn for the point selected and its neighbours
      await d.wait('[data-handles] [data-handle="point:1"]', 5000);
      await d.press('[data-handles] [data-handle="point:1"]');
      await d.wait('[data-handles] [data-handle^="in:"], [data-handles] [data-handle^="out:"]', 5000);
      await d.shot("skin-editor-curve");
    });
    await d.state("skin-editor-anchors", async () => {
      if (readOnly) d.absent("a phone-sized window shows the skin read-only: no tools");
      await d.reveal('[role="treeitem"][aria-label="up, placed"]');
      await d.press('[role="treeitem"][aria-label="up, placed"]');
      await d.press('[role="toolbar"][aria-label="Tools"] button[aria-keyshortcuts="A"]');
      d.undo(() => d.press('button[aria-label="Select"]'));
      // every anchor of the key: Ctrl+A on the canvas
      await d.ctx.page.eval(`document.querySelector('[role="application"]')?.focus() ?? true`);
      await d.key("a", "KeyA", 65, 2);
      await propertiesOver(d);
      await d.wait("[data-properties]", 5000);
      await d.shot("skin-editor-anchors");
    });
    await d.state("skin-editor-corner", async () => {
      if (readOnly) d.absent("a phone-sized window shows the skin read-only: no tools");
      await d.reveal('[role="treeitem"][aria-label="lsk, placed"]');
      await d.press('[role="treeitem"][aria-label="lsk, placed"]');
      await d.press('[role="toolbar"][aria-label="Tools"] button[aria-keyshortcuts="A"]');
      d.undo(() => d.press('button[aria-label="Select"]'));
      await d.wait('[data-handles="key:0"] [data-handle="point:1"]', 5000);
      // its top right corner pressed and let go where it is: selected, nothing moved
      await d.press('[data-handles="key:0"] [data-handle="point:1"]');
      await propertiesOver(d);
      await d.wait('[data-properties] [data-field="r"]', 5000);
      await d.shot("skin-editor-corner");
    });
    await d.state("skin-editor-mirror", async () => {
      if (readOnly) d.absent("a phone-sized window shows the skin read-only: no mirror's marks");
      await d.reveal('[role="treeitem"][aria-label="4, placed"]');
      await d.press('[role="treeitem"][aria-label="4, placed"]');
      d.undo(() => d.escape());
      await d.wait('[data-mirror-mark="⇋"] [data-partner]', 5000);
      await d.shot("skin-editor-mirror");
    });
    await d.state("skin-editor-mirror-unlinked", async () => {
      if (readOnly) d.absent("a phone-sized window shows the skin read-only: no mirror's marks");
      await d.reveal('[role="treeitem"][aria-label="0, placed"]');
      await d.press('[role="treeitem"][aria-label="0, placed"]');
      d.undo(() => d.escape());
      await d.wait('[data-mirror-link="not"]', 5000);
      // the mirror's popover open: why the pair does not answer, and its fixes
      await d.press('button[aria-label="Mirror options"]');
      d.undo(() => d.escape());
      await d.wait('[data-mirror-panel] [data-mirror-link="not"]', 5000);
      await d.shot("skin-editor-mirror-unlinked");
    });
    await d.state("skin-editor-axis", async () => {
      if (readOnly) d.absent("a phone-sized window shows the skin read-only: the axis stays as it was found");
      const p = d.ctx.page;
      // the axis's knob, at the frame's top, led 40 px right: the axis tilted about the frame's middle, set by hand
      const at = await p.eval(`(() => {
        const r = document.querySelector("[data-axis-knob]")?.getBoundingClientRect();
        return r === undefined ? null : { x: r.x + r.width / 2, y: r.y + r.height / 2 };
      })()`);
      if (at === null) d.lost("no axis's knob on the canvas to tilt");
      const steps = [10, 20, 30, 40].map((dx) => ({ x: at.x + dx, y: at.y }));
      if (d.finger) {
        await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [at] });
        for (const to of steps) await p.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [to] });
        await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
      } else {
        await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
        await p.send("Input.dispatchMouseEvent", {
          type: "mousePressed",
          x: at.x,
          y: at.y,
          button: "left",
          clickCount: 1,
        });
        for (const to of steps)
          await p.send("Input.dispatchMouseEvent", {
            type: "mouseMoved",
            x: to.x,
            y: to.y,
            button: "left",
            buttons: 1,
          });
        const end = steps.at(-1) ?? at;
        await p.send("Input.dispatchMouseEvent", {
          type: "mouseReleased",
          x: end.x,
          y: end.y,
          button: "left",
          clickCount: 1,
        });
        await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: -1, y: -1 });
      }
      // put back from the mirror's popover, which offers it while the axis is set by hand; the first tap after the quick
      // drag above opens it (the canvas keeps a drag from ending in the browser's fling, whose stop takes a tap)
      d.undo(async () => {
        await d.press('button[aria-label="Mirror options"]');
        if (!(await until(() => d.has("[data-mirror-panel]"), 1500, "the mirror's popover").catch(() => false)))
          d.lost("the first tap after the axis's drag did nothing");
        await d.press("[data-mirror-panel] button", "Reset axis");
        await d.escape();
        await until(async () => ((await d.has('[data-axis="hand"]')) ? null : true), 5000, "the axis back");
      });
      await d.wait('[data-axis="hand"]', 5000);
      await d.shot("skin-editor-axis");
    });
  },

  // The skin editor's tools (`./matrix-editor.mjs`): each before, during and after its gesture, on the demo core's
  // curved package; the SVG package's view, zoom and import preview; the two-pose package's views. A phone-shaped
  // window shows the skin read-only (absent by design), a finger hovers nothing, and a build drawing its marks by the
  // older hooks has none of these states.
  skinEditing,
  skinEditingSvg,
  skinEditingPoses,
  // The skin editor's Structure panel (`./matrix-editor.mjs`'s `skinStructure`): its package tree and view part, each
  // row's menus and the dialogs they open, a delete asked first, a rename in place, a list hidden and locked, the
  // mirror partner's row, the panel folded; the properties as each row selects them.
  skinStructure,

  // The demo phone on its side (`skins=turned`: its picture 1400 × 600, its main display turned a quarter clockwise,
  // `rotate: 90`), running: the scene's first screen turned 90 and the display's canvas drawn turned (`rotate(90deg)`),
  // so the screen's words run down the display's right side, tops toward the phone's top. A demo core without that
  // package shows the phone upright: absent.
  async skinTurned(d) {
    await d.go({ skins: "turned" });
    await d.wait('button[data-product="AB-12"]');
    await d.state("phone-turned", async () => {
      await startDemo(d);
      await d.wait("[data-lcd] canvas", 10000);
      const turned = JSON.parse(
        await d.ctx.page.eval(`JSON.stringify({
          rotate: window.__ngfxe?.scene?.()?.scene?.items?.[0]?.screens?.[0]?.rotate ?? null,
          transform: document.querySelector("[data-lcd] canvas")?.style.transform ?? null,
        })`),
      );
      if (turned.rotate === null || turned.rotate === 0) d.absent("no phone on its side in this build's demo core");
      if (turned.rotate !== 90) d.lost(`the turned phone's screen turned ${String(turned.rotate)}, not 90`);
      if (!/rotate\(90deg\)/.test(turned.transform ?? ""))
        d.lost(`the display's canvas drawn unturned: its transform ${String(turned.transform)}`);
      await d.shot("phone-turned");
    });
  },

  // The phone's sensors (`?core=demo&compass=…`: the Demo phone with the 5140's compass and thermometer), running: the
  // configuration's Sensors section open (the compass heading with its turn, the field folded under the Earth's, the
  // temperature, each Live) and closed, its line giving its values; then, its compass calibrating from power-on, that
  // the phone asks to be turned, in the strip at the stage's foot with its Turn. A demo core without a compass: absent.
  async compassSensors(d) {
    await d.go({ compass: "measuring" });
    await startDemo(d);
    const sensors = '[data-section-body="config"] [data-config-section="sensors"]';
    await d.state("config-sensors", async () => {
      await section(d, "config");
      if (!(await d.has(sensors))) d.absent("no sensors in this build's demo core");
      await d.reveal(`${sensors} [data-sensor="temperature"]`);
      await d.shot("config-sensors");
    });
    await d.state("config-sensors-closed", async () => {
      await section(d, "config");
      if (!(await d.has(sensors))) d.absent("no sensors in this build's demo core");
      await d.press(`${sensors} h3 button`);
      d.undo(() => d.press(`${sensors} h3 button`));
      await d.reveal(sensors);
      await d.shot("config-sensors-closed");
    });
    await d.go({ compass: "calibrating" });
    await startDemo(d);
    await d.state("compass-ask", async () => {
      if (!(await d.has("[data-compass-ask]"))) d.absent("no compass ask in this build's demo core");
      await d.shot("compass-ask");
    });
  },

  // the captured sounds: Status's newest five and See all, and the dialog with every one (the demo's twelve)
  async capturedSounds(d) {
    await d.go({ sounds: "12" });
    await startDemo(d);
    const group = '[data-section-body="status"] [data-menu-group="sound"]';
    await d.state("sounds-newest", async () => {
      await section(d, "status");
      if (!(await d.has(`${group} [data-sounds-all]`))) d.absent("no captured sounds in this build's demo core");
      await d.reveal(`${group} [data-sounds-all]`);
      await d.shot("sounds-newest");
    });
    await d.state("sounds-all", async () => {
      await section(d, "status");
      if (!(await d.has(`${group} [data-sounds-all]`))) d.absent("no captured sounds in this build's demo core");
      await d.press(`${group} [data-sounds-all]`);
      d.undo(() => d.press('[role="dialog"] [data-slot="dialog-close"]'));
      await d.wait('[role="dialog"] [data-sounds="all"]');
      await d.shot("sounds-all");
    });
    // Keep captured sounds turned off while the phone keeps some: asked first (Cancel leaves it on); deleted, Status's
    // list says none are kept and where to turn it on
    const keep = `${RUNNING_CONFIG}[data-config-row="keep_sounds"] [role="checkbox"]`;
    const turnOff = async () => {
      await section(d, "config");
      if (!(await d.has(keep))) d.absent("no Keep captured sounds in this build's demo core");
      await d.reveal(keep);
      await d.press(keep);
      await d.wait('[role="alertdialog"][data-sounds-off-ask]', 5000);
    };
    await d.state("sounds-off-ask", async () => {
      await turnOff();
      await d.shot("sounds-off-ask");
      await d.press('[role="alertdialog"] button', "Cancel");
    });
    await d.state("sounds-off", async () => {
      await turnOff();
      await d.press('[role="alertdialog"] button', "Delete");
      await section(d, "status");
      await d.wait(`${group} [data-sounds-off]`, 5000);
      await d.reveal(`${group} [data-sounds-off]`);
      await d.shot("sounds-off");
    });
  },

  async configure(d) {
    await d.go();
    await d.wait('button[data-product="AB-12"]');
    await d.press('button[aria-label="Actions for Demo phone"]');
    await d.press('[role="menuitem"]', "Configure");
    await d.wait("[data-config-section]", 5000);
    await d.state("configure", () => d.shot("configure"));
    await configSections(d, "configure");
    // the Feel row, below the form's fold as it opens (every section open): the buzz's box and its level slider in view
    await d.state("configure-feel", async () => {
      await openSections(d);
      await feelRow(d, "configure-feel");
    });
  },

  async model(d) {
    await d.go();
    await d.wait('button[data-product="AB-12"]');
    await d.press('button[data-product="AB-12"]');
    await d.wait("[data-images]");
    await d.state("model-images", () => d.shot("model-images"));
    await d.state("model-files", async () => {
      await d.press('[data-view="package"]');
      d.undo(() => d.press('[data-view="image"]'));
      await d.shot("model-files");
    });
    // the installer given: its version's card (its files, the variant, Build); built: Start, then Rebuild…; the
    // installer taken back by its × in the list of files: the card gone, the product file left in the list
    const card = 'li[data-build="ab12-0110"]';
    await d.state("model-files-installer", async () => {
      await d.press('[data-view="package"]');
      d.undo(() => d.press('[data-view="image"]'));
      await d.give("ngfxe_firmware", ["ab12_110.exe"]);
      await d.wait(`${card} [data-chosen-variant]`);
      await d.reveal(card);
      await d.shot("model-files-installer");
    });
    await d.state("model-files-built", async () => {
      await d.press('[data-view="package"]');
      d.undo(() => d.press('[data-view="image"]'));
      await d.give("ngfxe_firmware", ["ab12_110.exe"]);
      await d.wait(`${card} [data-build-actions] button`);
      await d.press(`${card} [data-build-actions] button`, "Build");
      await d.wait(`${card} [data-build-actions] [data-start-new]`, 30000);
      await d.wait(`${card} [data-build-actions] [data-rebuilds]`);
      await d.reveal(card);
      await d.shot("model-files-built");
    });
    await d.state("model-files-installer-removed", async () => {
      await d.press('[data-view="package"]');
      d.undo(() => d.press('[data-view="image"]'));
      await d.give("ngfxe_firmware", ["ab12_110.exe", "ab12.pm"]);
      await d.wait(card);
      await d.press('[data-offered="ab12_110.exe"] button');
      await d.wait('[data-offered="ab12.pm"]');
      if (await d.has(card)) d.lost("the card stayed after its installer's ×");
      await d.shot("model-files-installer-removed");
    });
  },

  async "model-none"(d) {
    await d.go({ ready: "none", files: "none" });
    await d.wait('button[data-product="AB-12"]');
    await d.press('button[data-product="AB-12"]');
    await d.wait("[data-images]");
    await d.state("model-not-here", () => d.shot("model-not-here"));
  },

  async "model-downloading"(d) {
    await d.go({ ready: "none", fetch: "slow" });
    await d.wait('button[data-product="AB-12"]');
    await d.press('button[data-product="AB-12"]');
    await d.wait("button[data-download]");
    await d.state("model-downloading", async () => {
      await d.press("button[data-download]");
      await sleep(400);
      await d.shot("model-downloading");
    });
  },

  async "new-phone"(d) {
    await d.go();
    await d.wait('button[data-product="AB-12"]');
    await d.press('button[data-product="AB-12"]');
    await d.wait('li[data-ready="here"] button[data-start-new]');
    await d.press('li[data-ready="here"] button[data-start-new]');
    await d.wait("[data-new-phone]");
    await d.state("new-phone", () => d.shot("new-phone"));
    await configSections(d, "new-phone");
  },

  // a phone started with its battery empty: dark, and said over it, with its charger's button; the charger in, that it
  // charges, until its first picture (which the demo phone held still never draws)
  async "battery-empty"(d) {
    await d.go({ battery: "empty" });
    await startDemo(d);
    await d.state("battery-empty", async () => {
      await d.wait('[data-battery-note="empty"]', 10000);
      await d.shot("battery-empty");
    });
    await d.state("battery-empty-charger", async () => {
      await d.press("[data-battery-note] button");
      await d.wait('[data-battery-note="charging"]', 10000);
      await d.shot("battery-empty-charger");
    });
  },

  async phone(d) {
    await d.go();
    await startDemo(d);
    await d.state("phone", () => d.shot("phone"));
    // a development build's diagnostics mark, in the running phone's bar (the status bar, or the phone's bar on a
    // phone's window)
    await d.state("phone-diag", async () => {
      d.undo(await diagMark(d));
      await d.shot("phone-diag");
    });
    // the palette while a phone runs: the page's commands and the phone's under their menus' headings, then a search
    // that finds a choice of the phone's (its items ticked as the menus tick them)
    await d.state("phone-palette", async () => {
      await d.palette();
      await d.shot("phone-palette");
      await d.escape();
    });
    await d.state("phone-palette-results", async () => {
      await d.palette("speed");
      await d.shot("phone-palette-results");
      await d.escape();
    });
    for (const id of SECTIONS) {
      await d.state(`phone-section-${id}`, async () => {
        await section(d, id);
        await d.shot(`phone-section-${id}`);
      });
      // the configuration's Feel row, below its section's fold: the buzz's box and its level slider in view
      if (id === "config") {
        await d.state("phone-section-config-feel", async () => {
          await section(d, "config");
          await feelRow(d, "phone-section-config-feel", '[data-section-body="config"] ');
        });
        await runningConfig(d);
      }
    }
    await d.state("phone-sheet-full", async () => {
      if (!(await d.has('[data-slot="drawer-handle"]'))) throw new Error("no sheet in this shell");
      await d.drag('[data-slot="drawer-handle"]', -600);
      await d.shot("phone-sheet-full");
    });
    await d.escape();
    await d.state("phone-menu-collapsed", async () => {
      if (!(await d.has('[data-menu="rail"]'))) throw new Error("no rail in this shell");
      await d.press('[data-menu="rail"] [data-menu-toggle]');
      d.undo(() => d.press('[data-menu="rail"] [data-menu-toggle]'));
      await d.shot("phone-menu-collapsed");
    });
    await d.state("phone-view", async () => {
      // what earlier states left open closed first (the menu's sheet over the page at 820: a press on View would only
      // close it)
      for (let i = 0; i < 3 && (await d.has('[role="dialog"]')); i++) await d.escape();
      await d.press("[data-stage-view]");
      await sleep(300);
      await d.shot("phone-view");
      await d.escape();
    });
    // the theme's menu: Settings on desktop and tablet shells (theme, accent, density in a development build, stage);
    // on a phone's window the View sheet's Theme row. A lost way fails the matrix
    await d.state("phone-theme-menu", async () => {
      const shell = await d.shell();
      if (shell === "desktop" || shell === "tablet") {
        if (!(await d.has('button[aria-label="Settings"]'))) d.lost(`no Settings in the ${shell}'s top bar`);
        await d.press('button[aria-label="Settings"]');
      } else if (shell === "phone") {
        for (let i = 0; i < 3 && (await d.has('[role="dialog"]')); i++) await d.escape();
        if (!(await d.has("[data-stage-view]"))) d.lost("no View in the phone's controls");
        await d.press("[data-stage-view]");
        await until(() => d.has("[data-view-sheet]"), 5000, "the View sheet").catch(() => d.lost("no View sheet"));
        const row = '[data-view-sheet] [data-sheet-row="theme"]';
        if (!(await d.has(row))) d.lost("the View sheet holds no Theme row");
        await d.reveal(row);
      } else {
        d.lost(`no shell on the phone's page (data-shell: ${shell})`);
      }
      await d.shot("phone-theme-menu");
      await d.escape();
    });
    for (const menu of ["Phone", "Emulator", "View", "Help"])
      await d.state(`phone-menubar-${menu.toLowerCase()}`, async () => {
        if (!(await d.has('[data-slot="menubar-trigger"]'))) throw new Error("no menu bar in this shell");
        await d.press('[data-slot="menubar-trigger"]', menu);
        await d.shot(`phone-menubar-${menu.toLowerCase()}`);
        await d.escape();
      });
    await d.state("phone-bar-collapsed", async () => {
      // the bar a person hides is a phone's window's alone (`BarCorner`): the desktop's and the tablet's keep theirs
      const shell = await d.shell();
      if (shell !== "phone") throw new Error(`no bar to hide in this shell (${shell})`);
      if (!(await d.has('button[aria-label="Hide bar"], button[aria-label="Hide controls"]')))
        d.lost("no Hide bar nor Hide controls on a phone's window");
      await d.press('button[aria-label="Hide bar"], button[aria-label="Hide controls"]');
      d.undo(() => d.press('button[aria-label="Show bar"], button[aria-label="Show controls"]'));
      // the stage fits itself to the room the bar left, and Chrome redraws the phone at its new scale a moment after
      // (blurred until then)
      await sleep(1500);
      await d.shot("phone-bar-collapsed");
    });
    await d.state("phone-toast", async () => {
      await d.command("Screenshot");
      // it goes by itself after a few seconds: later states are shot without it, at any machine pace
      d.undo(() => until(async () => ((await d.has("[data-sonner-toast]")) ? null : true), 15000, "the toast gone"));
      await d.wait("[data-sonner-toast]", 5000);
      await d.shot("phone-toast");
    });
    await d.state("phone-keymap", async () => {
      await d.command("Keyboard map");
      await sleep(300);
      await d.shot("phone-keymap");
      await d.escape();
    });
    await d.state("phone-immersive", async () => {
      await d.command("Full screen");
      await d.wait('[data-immersive="on"]', 15000);
      await d.shot("phone-immersive");
      await d.escape();
    });
  },

  async "phone-dialogs"(d) {
    await d.go();
    await startDemo(d);
    for (const [words, name] of PHONE_DIALOGS)
      await d.state(name, async () => {
        await d.command(words);
        await d.wait('[role="dialog"], [role="alertdialog"], [data-stop-dialog]', 5000);
        if (name === "dialog-keymap-editor") await keymapShown(d);
        await d.shot(name);
        await d.escape();
        await sleep(200);
      });
    // the message's window for what a phone takes besides a text
    for (const kind of ["flash", "service", "broadcast", "position", "card", "picture", "bookmark"])
      await d.state(`dialog-sms-${kind}`, async () => {
        await d.command("Incoming message");
        await d.choose('[role="dialog"] select[name="kind"]', kind);
        // a special text's fields come with a script of their own
        await d.wait(
          '[role="dialog"] form :is([name="url"], [name="topic"], [name="from"], [name="file"], [name="picture"], [name="text"])',
          5000,
        );
        if (kind === "picture") {
          await d.pickPicture('[role="dialog"] input[type="file"]');
          await d.wait('[role="dialog"] img');
        }
        await d.shot(`dialog-sms-${kind}`);
        await d.escape();
        await sleep(200);
      });
  },

  // — what the screens above leave out: Home's banner and asks, a failure's toast, the model page's failures and asks,
  // the running phone's menus, asks, notices and tooltips, Try it's failure, the access page and the install offer —

  async "home-more"(d) {
    await d.go({ notice: "link-retired" });
    await d.wait('button[data-product="AB-12"]');
    await d.state("home-retired", () => d.shot("home-retired"));
    // a tooltip, under a mouse alone: Settings' name
    // a model's card under the pointer (a mouse's alone)
    if (!d.finger)
      await d.state("home-model-hover", async () => {
        await d.hover('button[data-product="AB-12"]');
        await sleep(200);
        await d.shot("home-model-hover", { pointer: true });
      });
    if (!d.finger)
      await d.state("home-tip", async () => {
        await d.hover('button[aria-label="Settings"]');
        await d.wait('[data-slot="tooltip-content"]', 5000);
        await d.shot("home-tip", { pointer: true });
      });
    await d.state("palette-none", async () => {
      await d.palette("zzqx");
      await d.wait("[cmdk-empty]", 5000);
      await d.shot("palette-none");
      await d.escape();
    });
    // the everyday phone's snapshots: a row's menu, its name being changed, and the question before one goes
    for (const [item, name] of [
      ["", "home-snapshot-menu"],
      ["Rename", "home-snapshot-rename"],
      ["Delete", "home-snapshot-delete"],
    ])
      await d.state(name, async () => {
        for (let i = 0; i < 3 && (await d.has('[role="dialog"], [role="menu"]')); i++) await d.escape();
        await d.press('button[aria-label="Actions for Everyday phone"]');
        await d.press('[role="menuitem"]', "Snapshots");
        await d.wait("[data-snapshot]", 5000);
        await d.press('[data-snapshot] button[aria-label^="Actions for"]');
        await d.wait('[role="menuitem"]', 5000);
        if (item !== "") {
          await d.press('[role="menuitem"]', item);
          await sleep(300);
        }
        await d.shot(name);
        for (let i = 0; i < 3 && (await d.has('[role="dialog"], [role="alertdialog"], [role="menu"]')); i++)
          await d.escape();
      });
  },

  // the notices: Recent notices with none yet (Home); then on a running phone a long notice's toast (the operator's
  // settings, in the words a phone gives them, said through the page's own notices: the development server's module),
  // and Recent notices showing it whole among the others. A build with no Recent notices has them absent.
  async notices(d) {
    /** The page drawing frames still with `what` shown: a toast whose placement never settles keeps it busy, and its
     *  shot would hide that (two frames within 5 s, else the state fails, said). */
    const answers = async (what) => {
      const drawn = await Promise.race([
        d.ctx.page.eval("new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(() => ok(true))))"),
        sleep(5000).then(() => false),
      ]);
      if (drawn !== true) throw new Error(`the page stopped answering with ${what}: no two frames in 5 s`);
    };
    await d.go();
    await d.wait('button[data-product="AB-12"]');
    const recent = async () => {
      await d.palette("Recent notices");
      await answers("the palette open");
      const there = await d.ctx.page.eval(
        `[...document.querySelectorAll("[cmdk-item]")].some((e) => e.textContent.includes("Recent notices")) || null`,
      );
      if (!there) {
        await d.escape();
        d.absent("no Recent notices in this build");
      }
      await d.press("[cmdk-item]", "Recent notices");
      await d.wait('[role="dialog"]', 5000);
      await sleep(300);
    };
    await d.state("home-notices-none", async () => {
      await recent();
      await d.shot("home-notices-none");
      await d.escape();
    });
    await startDemo(d);
    await d.state("phone-toast-long", async () => {
      if (!(await d.ctx.page.eval(NOTIFY(LONG_NOTICE)))) d.absent("no page module to say a notice through: a build");
      await d.wait("[data-sonner-toast]", 5000);
      await sleep(400);
      await d.shot("phone-toast-long");
      await answers("the long notice up");
    });
    await d.state("phone-notices-recent", async () => {
      await d.command("Screenshot");
      await recent();
      await d.shot("phone-notices-recent");
      await answers("Recent notices open over a notice");
      await d.escape();
    });
    // the notices that stay, each until its × is pressed: a warning, and one with a button of its own
    const close = async () => {
      await d.press("[data-sonner-toast][data-front=true] [data-close-button]");
      await sleep(400);
    };
    for (const [name, words, kind, action] of [
      ["phone-toast-warning", "Gateway not answering: no internet", "warning", ""],
      ["phone-toast-action", "Multimedia message 1 sent", "info", "Show"],
      ["phone-toast-action-under", "A new version of ngfxe is ready: it opens after a reload", "info", "Reload"],
    ])
      await d.state(name, async () => {
        while (await d.has("[data-sonner-toast]")) await close();
        if (!(await d.ctx.page.eval(NOTIFY(words, kind, action))))
          d.absent("no page module to say a notice through: a build");
        await d.wait("[data-sonner-toast]", 5000);
        await sleep(400);
        await d.shot(name);
        await close();
        await until(
          async () => ((await d.has("[data-sonner-toast]")) ? null : true),
          5000,
          "the notice closed by its ×",
        );
      });
  },

  // a phone instance whose deletion fails (`fail=delete`): the error's toast
  async "home-fails"(d) {
    await d.go({ fail: "delete" });
    await d.wait('button[data-product="AB-12"]');
    await d.state("home-delete-failed", async () => {
      await d.press('button[aria-label="Actions for Demo phone"]');
      await d.press('[role="menuitem"]', "Delete");
      await d.wait('[role="alertdialog"]', 5000);
      await d.press('[role="alertdialog"] button', "Delete");
      await d.wait("[data-sonner-toast]", 8000);
      await d.shot("home-delete-failed");
    });
  },

  // the install offer on a phone or tablet (a finger's page alone), after a phone has run there: Safari's hint; on
  // Android the card with the app and the Home Screen, in Firefox and Chrome on Home, then at a model's page's foot
  async "home-install"(d) {
    if (!d.finger) return;
    const as = (userAgent) => d.ctx.page.send("Emulation.setUserAgentOverride", { userAgent });
    await as(IOS_SAFARI);
    await d.ctx.page.send("Page.addScriptToEvaluateOnNewDocument", {
      // the browser's own install question, which it may give this page too, is kept from it
      source: `try { localStorage.setItem("ngfxe.install.ran", "1"); } catch {}
        addEventListener("beforeinstallprompt", (e) => { if (e.isTrusted) e.stopImmediatePropagation(); }, true);`,
    });
    await d.go();
    await d.wait('button[data-product="AB-12"]');
    await d.state("home-install-ios", async () => {
      await d.wait("[data-install-offer]", 5000);
      await d.shot("home-install-ios");
    });
    await as(ANDROID_FIREFOX);
    await d.go();
    await d.wait('button[data-product="AB-12"]');
    await d.state("home-install-firefox", async () => {
      await d.wait('[data-install-offer="android"]', 5000);
      await d.shot("home-install-firefox");
    });
    await as(ANDROID_CHROME);
    await d.go();
    await d.wait('button[data-product="AB-12"]');
    await d.ctx.page.eval(INSTALL_QUESTION);
    await d.state("home-install-android", async () => {
      await d.wait('[data-install-way="home"]', 5000);
      await d.shot("home-install-android");
    });
    await d.state("model-install-android", async () => {
      await d.press('button[data-product="AB-12"]');
      await d.wait("[data-install-offer]", 5000);
      await d.reveal("[data-install-offer]");
      await d.shot("model-install-android");
    });
  },

  // the model page's asks: a flash image's removal (its trash, or under a finger its row's menu), the menu itself, and
  // the firmware files' help open
  async "model-asks"(d) {
    await d.go();
    await d.wait('button[data-product="AB-12"]');
    await d.press('button[data-product="AB-12"]');
    await d.wait("[data-images]");
    // under a finger a row's one icon button is its menu (a mouse's has its icons)
    if (d.finger)
      await d.state("model-image-menu", async () => {
        await d.press('[data-images] button[aria-label^="Actions for"]');
        await d.wait('[role="menuitem"]', 5000);
        await d.shot("model-image-menu");
        await d.escape();
      });
    await d.state("model-image-remove", async () => {
      if (await d.has("[data-images] button[data-remove-image]"))
        await d.press("[data-images] button[data-remove-image]");
      else {
        await d.press('[data-images] button[aria-label^="Actions for"]');
        await d.press('[role="menuitem"][data-item="remove-image"]');
      }
      await d.wait('[role="alertdialog"]', 5000);
      await d.shot("model-image-remove");
      await d.escape();
    });
    await d.state("model-files-help", async () => {
      await d.press('[data-view="package"]');
      d.undo(() => d.press('[data-view="image"]'));
      await d.press("[data-what-files] summary");
      await d.reveal("[data-what-files]");
      await d.shot("model-files-help");
    });
  },

  // the running phone's further states: paused, its size's menu, a submenu of its menu bar, the phone sheet's ⋯, its
  // tooltips under a mouse, the Pop-Port with a headset in and an accessory just pulled out, the developer options and
  // their section, many log lines
  async "phone-more"(d) {
    await d.go({ checks: "1" });
    await startDemo(d);
    await d.state("phone-paused", async () => {
      await d.command("Pause");
      d.undo(() => d.command("Resume"));
      await sleep(300);
      await d.shot("phone-paused");
    });
    const shell = await d.shell();
    // the size control's menu: the desktop's and the tablet's bar (a phone's View sheet has its stepper)
    if (shell !== "phone")
      await d.state("phone-size-menu", async () => {
        await d.press("button[data-size-words]");
        await d.wait('[role="menu"]', 5000);
        await d.shot("phone-size-menu");
        await d.escape();
        await sheetClosed(d);
      });
    // a submenu of the menu bar (a desktop's, under a mouse; where room is short its items stand in the menu)
    if (shell === "desktop" && !d.finger)
      await d.state("phone-menubar-connectors", async () => {
        await d.press('[data-slot="menubar-trigger"]', "Phone");
        if (!(await d.has('[data-slot="menubar-sub-trigger"]'))) d.absent("the connectors stand in the menu here");
        await d.press('[data-slot="menubar-sub-trigger"]', "Connectors");
        await sleep(300);
        await d.shot("phone-menubar-connectors", { pointer: true });
        await d.escape();
        await d.escape();
      });
    if (shell === "phone")
      await d.state("phone-sheet-more", async () => {
        await section(d, "actions");
        await d.press("[data-sheet-more]");
        await d.wait('[role="menuitem"]', 5000);
        await d.shot("phone-sheet-more");
        for (let i = 0; i < 3 && (await d.has('[role="dialog"], [role="menu"]')); i++) await d.escape();
      });
    // tooltips, under a mouse alone: a section's name on the rail (where there is one), a meter's whole state. Where
    // the rail shows its words (820), a tooltip that would only repeat a button's word is off: Status's word is its
    // name, so Config's ("Configuration") is shown there, Status's where the rail is icons alone
    const railWords = await d.ctx.page.eval(
      `!!document.querySelector('[data-menu="rail"] [data-section="status"]')?.innerText.trim()`,
    );
    for (const [where, name] of [
      [`[data-menu="rail"] [data-section="${railWords ? "config" : "status"}"]`, "phone-tip-rail"],
      ["[data-meters] > :not([data-sep])", "phone-tip-meter"],
    ])
      if (!d.finger && (await d.has(where)))
        await d.state(name, async () => {
          // a modal menu panel (a sheet over the stage, as at 820) leaves the rail inert under its scrim: closed first
          await sheetClosed(d);
          await d.hover(where);
          await d.wait('[data-slot="tooltip-content"]', 5000);
          await d.shot(name, { pointer: true });
        });
    // the Logs section with its developer lines shown (`checks=1`: the hardware models' checks the start raised)
    await d.state("phone-logs-developer", async () => {
      await section(d, "logs");
      await d.press("[data-log-dev-switch] [role=switch], [data-log-dev-switch]");
      d.undo(() => d.press("[data-log-dev-switch] [role=switch], [data-log-dev-switch]"));
      await sleep(300);
      await d.shot("phone-logs-developer");
    });
    // the Actions section's end: the network's commands and what the phone itself can call, message and fetch, with
    // their notes (narrow: the sheet; wide: the panel)
    await d.state("phone-section-actions-end", async () => {
      await section(d, "actions");
      await d.ctx.page.eval(`(() => {
        const groups = [...document.querySelectorAll('[data-section-body="actions"] [data-menu-group]')].filter((g) => g.getBoundingClientRect().height > 0);
        groups.at(-1)?.scrollIntoView({ block: "end" });
        return true;
      })()`);
      await sleep(300);
      await d.shot("phone-section-actions-end");
    });
    // the tablet's menus under a finger: its top bar's Phone, Emulator, View and Help as action sheets
    if (shell === "tablet")
      for (const menu of ["Phone", "Emulator", "View", "Help"])
        await d.state(`phone-tablet-menu-${menu.toLowerCase()}`, async () => {
          await sheetClosed(d);
          await d.press("[data-tablet-menus] button", menu);
          // its sheet: the menu's rows, or a sheet of its own
          await d.wait('[role="menuitem"], [role="dialog"]', 5000);
          await d.shot(`phone-tablet-menu-${menu.toLowerCase()}`);
          await d.escape();
        });
    // the Pop-Port's one choice: a headset in, in Actions' Connectors (its button up)
    const popPort = async (where, value) => {
      const sel = `[data-section-body="${where}"] select[name="${where === "actions" ? "actions_pop_port" : "pop_port"}"]`;
      if (!(await d.has(sel))) d.absent("no Pop-Port on this phone");
      await d.reveal(sel);
      await d.ctx.page.eval(`(() => {
        const s = document.querySelector('${sel}');
        s.value = ${JSON.stringify(value)};
        s.dispatchEvent(new Event("change", { bubbles: true }));
      })()`);
      await until(
        () => d.ctx.page.eval(`document.querySelector('${sel}')?.value === ${JSON.stringify(value)} || null`),
        5000,
        `the Pop-Port at "${value}"`,
      );
      await sleep(300);
    };
    await d.state("phone-actions-headset", async () => {
      await section(d, "actions");
      await popPort("actions", "headset");
      d.undo(() => popPort("actions", ""));
      await d.reveal('[data-section-body="actions"] [data-menu-group="connectors"]');
      await d.shot("phone-actions-headset");
    });
    await d.state("phone-developer", async () => {
      await section(d, "config");
      const toggle = `(() => {
        const s = [...document.querySelectorAll('[role="switch"]')].find((e) =>
          (e.getAttribute("aria-label") || e.labels?.[0]?.textContent || "").includes("Show developer options"));
        if (!s) return null;
        s.setAttribute("data-matrix-developer", "");
        return true;
      })()`;
      if (!(await d.ctx.page.eval(toggle))) d.lost("no Show developer options in the running phone's Configuration");
      await d.reveal("[data-matrix-developer]");
      await d.press("[data-matrix-developer]");
      await section(d, "developer");
      await d.shot("phone-developer");
    });
  },

  // a change that waits for a restart: its question, and its card on the stage with the menu put away
  async "phone-restart"(d) {
    await d.go();
    await startDemo(d);
    const change = async () => {
      await section(d, "config");
      const sel = `${RUNNING_CONFIG}[data-config-row="keep_state"] [role="checkbox"]`;
      if (!(await d.has(sel))) d.lost("no Keep its memory in the running phone's Configuration");
      if (!(await d.has("[data-restart-bar]"))) {
        await d.reveal(sel);
        await d.press(sel);
      }
      await d.wait("[data-restart-bar]", 5000);
    };
    await d.state("phone-restart-ask", async () => {
      await change();
      await d.press("[data-restart-bar] button", "Restart now");
      await d.wait('[role="alertdialog"]', 5000);
      await d.shot("phone-restart-ask");
      await d.escape();
    });
    await d.state("phone-restart-stage", async () => {
      await change();
      const shell = await d.shell();
      if (shell === "phone") {
        for (let i = 0; i < 3 && (await d.has('[role="dialog"]')); i++) await d.escape();
      } else if (await d.has('[data-menu="rail"] [data-menu-toggle]')) {
        await d.press('[data-menu="rail"] [data-menu-toggle]');
      } else await d.escape();
      await d.wait('[data-restart-bar="stage"]', 5000);
      await d.shot("phone-restart-stage");
    });
  },

  // a phone running with its network off: the call's, the multimedia message's and the Java app's dialogs, each saying
  // what they need (`NetworkNeeded`)
  async "phone-no-network"(d) {
    await d.go();
    await d.wait('button[data-product="AB-12"]');
    await d.press('button[aria-label="Actions for Demo phone"]');
    await d.press('[role="menuitem"]', "Configure");
    const net = '[data-config-row="network"] [role="checkbox"]';
    await d.wait(net, 5000).catch(() => d.lost("no network row in Configure"));
    if (
      (await d.ctx.page.eval(`document.querySelector(${JSON.stringify(net)})?.getAttribute("aria-checked")`)) === "true"
    ) {
      await d.reveal(net);
      await d.press(net);
    }
    await d.press('[role="dialog"] button', "Save");
    await until(async () => !(await d.has('[role="dialog"]')) || null, 5000, "Configure closed");
    await startDemo(d);
    for (const [words, name] of [
      ["Incoming call", "dialog-call-no-network"],
      ["Incoming multimedia message", "dialog-mms-no-network"],
      ["Java app over the air", "dialog-ota-no-network"],
    ])
      await d.state(name, async () => {
        await d.command(words);
        await d.wait("[data-network-needed]", 5000);
        await d.shot(name);
        await d.escape();
      });
  },

  // the keyboard map's editor with a line added: one it takes (a note), then one it refuses (its error said)
  async "phone-keymap-edit"(d) {
    await d.go();
    await startDemo(d);
    for (const [line, name] of [
      ["# a note of my own", "dialog-keymap-changed"],
      ["this line names no key", "dialog-keymap-error"],
    ])
      await d.state(name, async () => {
        await d.command("Edit keyboard map");
        await keymapShown(d);
        await d.ctx.page.eval(`(() => {
          const t = document.querySelector('[role="dialog"] textarea');
          t.focus();
          t.setSelectionRange(t.value.length, t.value.length);
          return true;
        })()`);
        await d.type(`\n${line}`);
        await sleep(800);
        await d.shot(name);
        // its change dropped: Close, then the question's Discard where it asks
        await d.escape();
        if (await d.has('[role="alertdialog"]')) await d.press('[role="alertdialog"] button', "Discard");
        await sleep(300);
      });
  },

  // Stop's Switch off and stop while the phone shuts down (the still page's phone never ends its shutdown)
  async "phone-stop-off"(d) {
    await d.go();
    await startDemo(d);
    await d.state("dialog-stop-shutting-down", async () => {
      await d.command("Stop the phone");
      await d.wait("[data-stop-choice]", 5000);
      if (!(await d.has('[data-stop-choice="off"]'))) d.absent("no Switch off and stop for this phone");
      await d.press('[data-stop-choice="off"]');
      await until(
        () => d.ctx.page.eval(`document.body.innerText.includes("Shutting down") || null`),
        5000,
        "Shutting down",
      );
      await d.shot("dialog-stop-shutting-down");
    });
  },

  // the phone failed and runs on (`fail=phone`): the notice, and the capture its button leads to, with its details
  async "phone-fails"(d) {
    await d.go({ fail: "phone" });
    await startDemo(d);
    await d.state("phone-failed-notice", async () => {
      await d.wait("[data-sonner-toast]", 8000);
      await sleep(400);
      await d.shot("phone-failed-notice");
    });
    await d.state("phone-failed-snapshots", async () => {
      await d.press("[data-sonner-toast] button", "Open Snapshots");
      await d.wait('[data-menu-group="rewind"] [data-snapshot]', 5000);
      await d.shot("phone-failed-snapshots");
      await d.press("[data-failure-details] summary");
      await d.wait("[data-failure-details][open]", 5000);
      await d.shot("phone-failed-details");
    });
  },

  // Stop's choice that fails (`fail=snapshot`: the snapshot not saved), its problem said in the dialog
  async "phone-stop-fails"(d) {
    await d.go({ fail: "snapshot" });
    await startDemo(d);
    await d.state("phone-stop-problem", async () => {
      await d.command("Stop the phone");
      await d.wait("[data-stop-choice]", 5000);
      await d.press('[data-stop-choice="snapshot"]');
      await d.wait("[data-stop-problem]", 10000);
      await d.shot("phone-stop-problem");
      // where the problem's callout stands as shot: in the dialog's room and the window's, or not
      const at = await d.ctx.page.eval(`(() => {
        const r = document.querySelector("[data-stop-problem]").getBoundingClientRect();
        const box = document.querySelector("[data-stop-problem]").closest('[role="dialog"], [role="alertdialog"]')?.getBoundingClientRect();
        const inSight = r.height > 0 && r.top >= 0 && r.bottom <= innerHeight && (!box || (r.top >= box.top - 1 && r.bottom <= box.bottom + 1));
        return { top: Math.round(r.top), bottom: Math.round(r.bottom), dialog: box ? Math.round(box.top) + ".." + Math.round(box.bottom) : "none", inSight };
      })()`);
      console.log(
        `matrix: ${d.ctx.size} ${d.ctx.pointer} ${d.ctx.mode}: phone-stop-problem: its callout ${at.top}..${at.bottom}, the dialog ${at.dialog}, the window ${d.ctx.metrics.height}: ${at.inSight ? "in sight" : "NOT in sight"}`,
      );
    });
  },

  // the notices the full screen holds, shown in the menu: one said through the page's own notices
  // (a screenshot's file, a download, makes a browser with no window leave the full screen, and the view with it)
  async "phone-notices"(d) {
    await d.go();
    await startDemo(d);
    await d.state("phone-held-notices", async () => {
      await d.command("Full screen");
      await d.wait('[data-immersive="on"]', 15000);
      if (!(await d.ctx.page.eval(NOTIFY("Text message from +15550100 on its way"))))
        d.absent("no page module to say a notice through: a build");
      // a menu docked beside the stage lists it at once; else the bars' arrow counts it, and then what opens the menu
      if (!(await d.has('[data-menu="expanded"]'))) {
        await d.wait("[data-bar-corner] [data-held-notices]", 5000);
        await d.press("[data-bar-toggle]");
        await d.press("[data-menu-toggle]");
      }
      await d.wait("[data-held-list]", 5000);
      await d.shot("phone-held-notices");
    });
  },

  // the install queue (`queue=1`: content waiting to go to the phone)
  async "phone-queue"(d) {
    await d.go({ queue: "1" });
    await startDemo(d);
    // its head's Send by at its default, each file's own way
    await d.state("phone-install-queue", async () => {
      await d.command("Install queue");
      await d.wait("[data-install-panel]", 5000);
      await d.shot("phone-install-queue");
      await d.escape();
    });
    // Send by Infrared: the step on the phone said in the head before anything is sent
    await d.state("phone-install-queue-infrared", async () => {
      await d.command("Install queue");
      await d.wait("[data-install-panel] [data-send-by]", 5000);
      await sendBy(d, "infrared");
      d.undo(() => sendBy(d, ""));
      await d.wait("[data-send-first]", 5000);
      await d.shot("phone-install-queue-infrared");
      await d.escape();
    });
    // Send by Bluetooth: its step, and what goes over the cable all the same
    await d.state("phone-install-queue-bluetooth", async () => {
      await d.command("Install queue");
      await d.wait("[data-install-panel] [data-send-by]", 5000);
      await sendBy(d, "bluetooth");
      d.undo(() => sendBy(d, ""));
      await d.wait("[data-send-others]", 5000);
      await d.shot("phone-install-queue-bluetooth");
      await d.escape();
    });
    // an app on its way over the cable with Bluetooth chosen: its row says so, and no step is asked for
    await d.go({ queue: "app" });
    await startDemo(d);
    await d.state("phone-install-queue-app", async () => {
      await d.command("Install queue");
      await d.wait("[data-install-panel] [data-send-by]", 5000);
      await sendBy(d, "bluetooth");
      d.undo(() => sendBy(d, ""));
      await d.wait("[data-queue-now] [data-note]", 5000);
      await d.shot("phone-install-queue-app");
      await d.escape();
    });
    // four files sent with the phone's Bluetooth on, all there and with the last one not accepted: no step on the phone
    // is asked for any more, the one that did not go stands under Not sent, and what is still to do on the phone is said
    for (const [queue, seen] of [
      ["air", '[data-item="4"][data-says="good"]'],
      ["refused", '[data-group="Not sent"] [data-says="bad"]'],
    ]) {
      await d.go({ queue });
      await startDemo(d);
      await d.state(`phone-install-queue-${queue}`, async () => {
        await d.command("Install queue");
        await d.wait("[data-install-panel] [data-send-by]", 5000);
        await sendBy(d, "bluetooth");
        d.undo(() => sendBy(d, ""));
        await d.wait(`[data-install-panel]:not(:has([data-send-first])) ${seen}`, 5000);
        await d.shot(`phone-install-queue-${queue}`);
        await d.escape();
      });
    }
    // a card waiting whose kind infrared does not take: its row says it goes by the cable
    await d.go({ queue: "card" });
    await startDemo(d);
    await d.state("phone-install-queue-other-way", async () => {
      await d.command("Install queue");
      await d.wait("[data-install-panel] [data-send-by]", 5000);
      await sendBy(d, "infrared");
      d.undo(() => sendBy(d, ""));
      await d.wait("[data-queue-now] [data-note]", 5000);
      await d.shot("phone-install-queue-other-way");
      await d.escape();
    });
  },

  // a program on its way to a phone that takes files while it runs, in each state it can stand in (`queue=<state>`,
  // `src/core/mockSend.ts`), and queues of several
  async "phone-send"(d) {
    for (const at of SEND_STATES) {
      await d.go({ queue: at });
      await startDemo(d);
      await d.state(`phone-send-${at.replace("_", "-")}`, async () => {
        await d.wait("[data-install-panel] [data-says]", 5000);
        await d.shot(`phone-send-${at.replace("_", "-")}`);
      });
    }
    // a waiting file's row opened, with the way it takes to choose
    await d.state("phone-send-open", async () => {
      await d.press('[data-item="3"] [data-open-row]');
      await d.wait('[data-item="3"] select', 5000);
      await d.shot("phone-send-open");
    });
  },

  // files the phone sent to the PC (`came=<state>`, `src/core/mockReceived.ts`): coming, here, saved, broken off,
  // several, one asked about before it goes unsaved, beside the install queue, and the empty queue that says how one comes
  async "phone-came"(d) {
    for (const [name, query] of CAME_STATES) {
      await d.go(query);
      await startDemo(d);
      await d.state(`phone-came-${name}`, async () => {
        if (query.came === "empty") await d.command("Send and receive files");
        await d.wait(query.came === "empty" ? "[data-how-it-comes]" : "[data-came-list] [data-came]", 5000);
        if (name === "saved") {
          await d.press("[data-save-came]");
          await d.wait("[data-came][data-saved]", 5000);
        }
        if (name === "asks") {
          await d.press('[data-came="received/4"] [data-clear-came]');
          await d.wait("[data-keep-came]", 5000);
        }
        await d.shot(`phone-came-${name}`);
      });
    }
  },

  // a headset near a phone with Bluetooth (`headset=<state>`): its button in Actions, greyed until the phone took the
  // headset up, and its switch in the running phone's Configuration
  async "phone-headset"(d) {
    for (const headset of ["near", "connected", "call"]) {
      await d.go({ headset });
      await startDemo(d);
      await d.state(`phone-headset-${headset}`, async () => {
        await section(d, "actions");
        await d.wait("[data-bluetooth-headset]", 5000);
        await d.reveal("[data-bluetooth-headset]");
        await d.shot(`phone-headset-${headset}`);
      });
    }
    await d.state("phone-headset-config", async () => {
      await section(d, "config");
      await openSections(d, RUNNING_CONFIG);
      const row = `${RUNNING_CONFIG}[data-config-row="bluetooth_headset"]`;
      await d.wait(row, 5000);
      await d.reveal(row);
      await d.shot("phone-headset-config");
    });
  },

  // Try it with a phone no table names: its failure page
  async "try-failed"(d) {
    await d.go({ try: "no-such-phone" });
    await d.state("try-failed", async () => {
      await d.wait('[data-try-stage="failed"]', 20000);
      await d.shot("try-failed");
    });
  },

  // the access page (`pass/`) asked to start: on the development server, which keeps no gate, it says it cannot read
  // its settings (a gated site's own states need its environment)
  async pass(d) {
    await d.state("pass-start", async () => {
      await d.goTo("pass/?start");
      await sleep(800);
      await d.shot("pass-start");
    });
  },

  // the skin editor's keyboard shortcuts sheet and what snaps; a splitter as a strip of its states
  // (`./matrix-states.mjs`): at rest, under the pointer, with the keyboard's focus and held (its drag, `data-dragging`)
  async "skin-editor-more"(d) {
    await d.go({ "flag.skins.editor": "on" });
    await skinLibrary(d);
    await d.wait('[data-skin-package="demo-phone"]', 5000);
    await d.press('[data-skin-package="demo-phone"] button', "Edit");
    await d.wait('[role="application"]', 10000);
    await d.wait("[data-skin-canvas] image", 5000);
    if (await d.has("[data-read-only]")) return;
    await d.wait("[data-skin-checks][data-checked]", 5000);
    await d.state("skin-editor-shortcuts", async () => {
      await d.press('[role="application"]');
      await d.key("?", "Slash", 191, 8);
      await d.wait('[role="dialog"]', 5000);
      await d.shot("skin-editor-shortcuts");
      await d.escape();
    });
    await d.state("skin-editor-snaps", async () => {
      await d.press('button[aria-label="What snaps"]');
      await d.wait('[role="menu"]', 5000);
      await d.shot("skin-editor-snaps");
      await d.escape();
    });
    await d.state("skin-editor-splitter", async () => {
      const s = await stripFor(d.ctx.page, d.win, '[data-slot="splitter"]', "", { held: "data-dragging" });
      if (s === null) d.absent("no splitter in this window: the panels stand over the canvas or on its rail");
      d.keepStrip("skin-editor-splitter", s);
    });
  },

  async "phone-failed"(d) {
    await d.go();
    await d.wait('button[data-product="AB-12"]');
    await d.press('button[aria-label="Start Fails on purpose"]');
    await d.state("phone-failed", async () => {
      await d.wait('[role="dialog"]', 20000);
      await d.shot("phone-failed");
    });
  },

  // A snapshot another version of ngfxe took (`fail=older`), started from Home: why it can't be continued, and the new
  // phone on offer. A demo core without it starts the phone: absent.
  async "phone-old-snapshot"(d) {
    await d.go({ fail: "older" });
    await d.wait('button[data-product="AB-12"]');
    await d.press('button[aria-label="Actions for Everyday phone"]');
    await d.press('[role="menuitem"]', "Snapshots");
    await d.wait("[data-snapshot]", 5000);
    await d.press('button[aria-label^="Start from "]');
    await d.state("phone-old-snapshot", async () => {
      await until(() => d.has('[role="dialog"] [role="alert"], [data-phone-keys]'), 20000, "the start's end");
      // the phone's page stands behind the dialog, its keys with it
      await sleep(500);
      if (!(await d.has('[role="dialog"] [role="alert"]')))
        d.absent("no older snapshot in this build's demo core (fail=older)");
      await d.shot("phone-old-snapshot");
    });
  },

  // The same snapshot loaded into the phone while it runs: why not, and the new phone on offer, the running one behind.
  async "phone-old-snapshot-load"(d) {
    await d.go({ fail: "older" });
    await d.wait('button[data-product="AB-12"]');
    await d.press('button[aria-label="Start Everyday phone"]');
    await d.wait("[data-phone-keys]", 20000);
    await d.state("phone-old-snapshot-load", async () => {
      await d.command("Load the last snapshot");
      await d.wait('[role="dialog"] [role="alert"]', 5000);
      await d.shot("phone-old-snapshot-load");
    });
  },

  // A snapshot of an earlier run loaded into the phone (`fail=earlier`): whether it starts again from it, asked over the
  // running phone.
  async "phone-earlier-run"(d) {
    await d.go({ fail: "earlier" });
    await d.wait('button[data-product="AB-12"]');
    await d.press('button[aria-label="Start Everyday phone"]');
    await d.wait("[data-phone-keys]", 20000);
    await d.state("phone-earlier-run", async () => {
      await d.command("Load the last snapshot");
      await d.wait('[role="alertdialog"]', 5000);
      await d.shot("phone-earlier-run");
    });
  },

  // The same question of a snapshot chosen in the Snapshots section.
  async "phone-restore"(d) {
    await d.go();
    await d.wait('button[data-product="AB-12"]');
    await d.press('button[aria-label="Start Everyday phone"]');
    await d.wait("[data-phone-keys]", 20000);
    await d.state("phone-restore", async () => {
      await section(d, "snapshots");
      await d.wait("[data-snapshot]", 5000);
      await d.press("[data-snapshot] button", "Restore");
      await d.wait("[data-restore-ask]", 5000);
      await d.shot("phone-restore");
    });
  },

  // A phone that opens (`skins=communicator`), drawn: open by the bar's Open with its keyboard and wide display, and
  // closed again, as it starts, with its cover's.
  async "phone-opens"(d) {
    await d.go({ skins: "communicator" });
    await d.wait('button[data-product="AB-12"]');
    await d.press('button[aria-label="Start Communicator"]');
    await d.wait("[data-phone-keys]", 20000);
    await d.press('[data-pose-switch="open"]');
    await d.wait('[data-pose-switch="closed"]', 5000);
    await d.state("phone-open", async () => {
      await d.shot("phone-open");
    });
    // close up: on a phone's window the keyboard's letters, its other ways in View, and each of them; on a larger one
    // the first rows of View's menu
    await d.state("phone-letters", async () => {
      if (!(await d.has('[data-swap="letters"]'))) d.absent("its letters stand under the display here, or it is whole");
      await d.press('[data-swap="letters"]');
      await d.shot("phone-letters");
      await d.press('[data-swap="arrows"]');
    });
    await d.state("phone-ways", async () => {
      if (!(await d.has("[data-status-line]"))) d.absent("View's menu has them here (phone-large)");
      await d.press("[data-stage-view]");
      await d.wait('[data-item="as-large"]', 5000);
      await d.shot("phone-ways");
      await d.press('[data-item="as-whole"]');
    });
    await d.state("phone-whole", async () => {
      if (!(await d.has("[data-status-line]"))) d.absent("phone-open is the whole phone here");
      await d.shot("phone-whole");
      await d.press("[data-stage-view]");
      await d.press('[data-item="as-large"]');
    });
    await d.state("phone-large", async () => {
      if (await d.has("[data-status-line]")) d.absent("a phone's window: phone-open");
      const choose = async (way) => {
        await d.press("[data-stage-view]");
        await d.wait('[role="menuitemradio"]', 5000);
        await d.press('[role="menuitemradio"]', way);
      };
      await choose("Screen and keys");
      await d.wait("[data-close-up]", 5000);
      await d.shot("phone-large");
      await choose("Whole phone");
    });
    await d.state("phone-closed", async () => {
      await d.press('[data-pose-switch="closed"]');
      await d.wait('[data-phone-keys] [data-sub-display="cover"]', 5000);
      await d.shot("phone-closed");
    });
    // its telephone switched off alone: the bar says so, and open its row in Actions waits for the phone to be closed
    await d.state("phone-telephone-off", async () => {
      await d.command("Telephone on or off");
      await d.wait('[data-net="telephone-off"]', 5000);
      await d.shot("phone-telephone-off");
    });
  },

  // A phone held sideways whose front is one wide display (`skins=wide`), drawn.
  async "phone-wide"(d) {
    await d.go({ skins: "wide" });
    await d.wait('button[data-product="AB-12"]');
    await d.press('button[aria-label="Start Wide phone"]');
    await d.wait("[data-phone-keys]", 20000);
    await d.state("phone-wide", async () => {
      await d.wait('[data-phone-keys] [data-key="home"]', 5000);
      await d.shot("phone-wide");
    });
  },

  // One of the phone with other settings then (`fail=settings`): which, with no start from it on offer.
  async "phone-other-settings"(d) {
    await d.go({ fail: "settings" });
    await d.wait('button[data-product="AB-12"]');
    await d.press('button[aria-label="Start Everyday phone"]');
    await d.wait("[data-phone-keys]", 20000);
    await d.state("phone-other-settings", async () => {
      await d.command("Load the last snapshot");
      await d.wait('[role="dialog"] [role="alert"]', 5000);
      await d.shot("phone-other-settings");
    });
  },

  // The emulator that could not start (`fail=start`: the demo core's start refused) and the one still starting
  // (`start=held`: its start never answers), each the page's only view. A demo core without them shows Home: absent.
  async "start-failed"(d) {
    await d.go({ fail: "start" });
    await d.state("start-failed", async () => {
      await until(() => d.has('[role="alert"] h1, button[data-product]'), 20000, "the start's end");
      if (!(await d.has('[role="alert"] h1'))) d.absent("no start that fails in this build's demo core (fail=start)");
      await d.shot("start-failed");
    });
  },

  async starting(d) {
    await d.go({ start: "held" });
    await d.state("starting", async () => {
      // a start not held passes through Starting to Home, so Home a moment later is no held start
      await sleep(1500);
      if (await d.has("button[data-product]")) d.absent("no held start in this build's demo core (start=held)");
      await d.wait('[aria-busy="true"]', 5000);
      await d.shot("starting");
    });
  },

  /** The kit's gallery, whole (a long page: at 390 under a finger and 1440 under a mouse alone). */
  async kit(d) {
    const { size, pointer } = d.ctx;
    if (!((size === "390" && pointer === "finger") || (size === "1440" && pointer === "mouse"))) return;
    await d.go({ view: "kit" });
    await d.wait("[data-board]", 30000);
    await d.state("kit", () => d.shot("kit", { whole: true }));
  },

  /** The kit's controls, each in its states, and the gallery's overlays opened (`./matrix-states.mjs`). */
  "kit-states": kitStates,

  async "phone-relay"(d) {
    await d.go({ relay: "down" });
    await startDemo(d);
    await d.state("phone-relay", () => d.shot("phone-relay"));
  },

  /** A running phone with its lights lit and held (`?lights=steady`, `src/core/mockLights.ts`): the demo board stands
   *  in for a phone with signalling lights (the 3220's grips; the real one is web_app's stage-layers row). The stage is
   *  set per model before the page loads (`ngfxe.stage.model.<product>`), the only way to Phone lights for the demo's
   *  models. Shot: the photo's grips, keypad light and screen under Phone lights; the drawn phone's edge lights; and
   *  the photo under Minimal, so changes in the stage's halo and in the phone's own lights tell apart. */
  async "phone-lit"(d) {
    const lit = async (name, stage, phone) => {
      const { identifier } = await d.ctx.page.send("Page.addScriptToEvaluateOnNewDocument", {
        source: `try { for (const m of ${JSON.stringify(DEMO_PRODUCTS)}) localStorage.setItem("ngfxe.stage.model." + m, ${JSON.stringify(stage)}); } catch {}`,
      });
      try {
        await d.go({ lights: "steady" });
        await startDemo(d, phone);
        // the lights waited on, never shot unlit or rising: lit and held `LIT_HOLDS_MS`; a page whose grips (or, under
        // Phone lights, stage) never light and hold fails the run in words
        await d.state(name, async () => {
          let last = null;
          let since = 0;
          await until(
            async () => {
              const now = await d.ctx.page.eval(LIT(stage));
              if (now !== last) [last, since] = [now, Date.now()];
              return (now !== null && Date.now() - since >= LIT_HOLDS_MS) || null;
            },
            10000,
            "the lights",
          ).catch(() =>
            d.lost(
              `the phone's grips never lit and held under ?lights=steady${stage === "lights" ? ", or the stage with them" : ""}`,
            ),
          );
          await d.shot(name);
        });
      } finally {
        await d.ctx.page.send("Page.removeScriptToEvaluateOnNewDocument", { identifier }).catch(() => {});
      }
    };
    await lit("phone-lit-photo", "lights", "Everyday phone");
    await lit("phone-lit-drawn", "lights", "Demo phone");
    await lit("phone-lit-photo-minimal", "minimal", "Everyday phone");
  },

  /** A photo phone's keys under the pointer, their figures held to show through the highlight (the 6220's photo once
   *  showed a hovered or held key as a flat grey over its outline, its figures hidden, where no screen had a key under
   *  the pointer). The Everyday phone (the demo's photo) started under Minimal and under Phone lights, put before the
   *  page loads as phone-lit puts it, its keypad's light lit (`?lights=steady`), and Minimal unlit too, the plain case:
   *  the page at rest, shot once with its key 5 and the five-way key's down part both measured in it (`restShot`: a
   *  second capture of a page unchanged since the last one once showed the turned window's meters drawn at half their
   *  scale, blurred), 5 hovered (a mouse's: a finger hovers nothing, absent there by design), and both held (a mouse's
   *  button, a finger's touch, held while shot). Each hovered or held shot measured against the rest's (`keyShot`).
   *  Not Screen light: its light follows the screen by an easing that, under reduced motion, steps every half second
   *  and never comes exactly to rest, so no two shots of it are the same (none of the matrix's screens shows it); the
   *  highlight is the same under every stage, which web_app's key-highlight row and the measurements on the 6220's
   *  photo hold. */
  async "phone-keys"(d) {
    for (const [stage, lit] of [
      ["minimal", false],
      ["minimal", true],
      ["lights", true],
    ]) {
      const tag = `phone-keys-${stage}${lit ? "-lit" : ""}`;
      const { identifier } = await d.ctx.page.send("Page.addScriptToEvaluateOnNewDocument", {
        source: `try { for (const m of ${JSON.stringify(DEMO_PRODUCTS)}) localStorage.setItem("ngfxe.stage.model." + m, ${JSON.stringify(stage)}); } catch {}`,
      });
      try {
        await d.go(lit ? { lights: "steady" } : {});
        await startDemo(d, "Everyday phone");
        let rest = {};
        await d.state(`${tag}-rest`, async () => {
          // lit: the lights climb to their levels for about two seconds after the start (as phone-lit waits on them):
          // held before the first shot, never shot on their way up
          if (lit) await lightsHeld(d, stage);
          rest = await restShot(d, `${tag}-rest`, ["5", "down"]);
        });
        await d.state(`${tag}-5-hover`, async () => {
          if (d.finger) d.absent("a finger hovers nothing: its press is the held state's");
          await keyShot(d, `${tag}-5-hover`, "5", "hover", rest["5"] ?? null);
        });
        for (const key of ["5", "down"]) {
          await d.state(`${tag}-${key}-held`, async () => {
            await keyShot(d, `${tag}-${key}-held`, key, "held", rest[key] ?? null);
          });
        }
      } finally {
        await d.ctx.page.send("Page.removeScriptToEvaluateOnNewDocument", { identifier }).catch(() => {});
      }
    }
  },

  /** A running phone with its vibra motor on and held (`?vibra=on`) and its look wanted (`ngfxe.vibra.shake`): the
   *  edges' echo either side, both sides whole on the still page, nothing beside the phone, the phone unmoved
   *  (`useVibraLook.ts`); the photo and the drawn phone. Shot once the look is up and the chrome at rest
   *  (`chromeStill`), then measured against the window without it (`VIBRA_SEEN`; measuring first left the turned
   *  window's corner briefly blurred). A look that does not show on either side fails the run. */
  async "phone-vibra"(d) {
    const look = async (name, phone) => {
      const { identifier } = await d.ctx.page.send("Page.addScriptToEvaluateOnNewDocument", {
        source: `try { localStorage.setItem("ngfxe.vibra.shake", "on"); } catch {}`,
      });
      try {
        await d.go({ vibra: "on" });
        await startDemo(d, phone);
        await d.state(name, async () => {
          await until(() => d.ctx.page.eval(VIBRA_UP), 5000, "the vibra's look").catch(() =>
            d.lost("the vibra's look never came up under ?vibra=on"),
          );
          await chromeStill(d, name);
          await d.shot(name);
          const seen = await vibraSeen(d);
          console.log(
            `matrix: ${d.ctx.size} ${d.ctx.pointer} ${d.ctx.mode}: ${name}: the vibra's look at 3:1 or more against the phone without it: ${seen.left} px left, ${seen.right} px right (the most ${seen.most}:1)`,
          );
          if (seen.left < VIBRA_SEEN.pixels || seen.right < VIBRA_SEEN.pixels)
            d.lost(
              `the vibra's look not seen: ${seen.left} px left and ${seen.right} px right at ${VIBRA_SEEN.ratio}:1 or more against the phone without it (${VIBRA_SEEN.pixels} each wanted)`,
            );
        });
      } finally {
        await d.ctx.page.send("Page.removeScriptToEvaluateOnNewDocument", { identifier }).catch(() => {});
      }
    };
    await look("phone-vibra-photo", "Everyday phone");
    await look("phone-vibra-drawn", "Demo phone");
  },
};

/** How much of a key's figures its highlight lets through, at least: the luminance's spread inside its outline hovered
 *  (`HOVER_FLOOR`) and held (`HELD_FLOOR`), of its spread at rest -- a translucent tint keeps (1 - its opacity) of
 *  them (the theme's hover tint 16 %: 0.84; its held one 42 %: 0.58), an opaque fill none. */
const HOVER_FLOOR = 0.6;
const HELD_FLOOR = 0.4;
/** A key's spread at rest below this (luminance, 0-255) has too little in it to measure a highlight against: said, and
 *  not measured (a key of one flat colour, as the demo photo's five-way key is; the measure of a real photo's keys is
 *  web_app's key-highlight row's, on the 6220's). */
const TEXTURE_MIN = 4;

/** A photo's key `name` as page pixels, the page's expression: its middle and the points of its face -- inside its
 *  outline (a grid of the hotspot's own path, kept where the path holds them) and 3 px in from it, so that the edge's
 *  stroke and anti-aliasing are no part of what is measured; null where the photo has no such key. */
const KEY_OUTLINE = (name) => `(() => {
  const g = document.querySelector('g[data-key=${JSON.stringify(name)}]');
  const hit = g && [...g.children].find((e) => /hit/.test(e.getAttribute("class") || ""));
  if (!hit) return null;
  const r = hit.getBoundingClientRect();
  if (r.width < 2 || r.height < 2) return null;
  const m = hit.getScreenCTM().inverse();
  const svg = hit.ownerSVGElement;
  const pts = [];
  for (let y = Math.ceil(r.top); y < r.bottom; y++)
    for (let x = Math.ceil(r.left); x < r.right; x++) {
      const q = svg.createSVGPoint();
      q.x = x + 0.5;
      q.y = y + 0.5;
      if (hit.isPointInFill(q.matrixTransform(m))) pts.push([x, y]);
    }
  // the key's own face: 3 px in from its outline (its edge's stroke, halo and anti-aliasing measured apart from it)
  const inside = new Set(pts.map(([x, y]) => x + "," + y));
  const near = [[3, 0], [-3, 0], [0, 3], [0, -3], [2, 2], [-2, 2], [2, -2], [-2, -2]];
  const core = pts.filter(([x, y]) => near.every(([dx, dy]) => inside.has(x + dx + "," + (y + dy))));
  return { cx: r.left + r.width / 2, cy: r.top + r.height / 2, pts: core };
})()`;

/** The luminance's spread (`spreadAt`) of a shot's pixels at `pts` (page pixels; the shot at `dpr`); 0 where none is
 *  read. */
function keySpread(png, dpr, pts) {
  const at = ([x, y]) => [Math.round((x + 0.5) * dpr - 0.5), Math.round((y + 0.5) * dpr - 0.5)];
  return spreadAt(pngPixels(png), pts, at) ?? 0;
}

/** A hold of the page's sound showing on the page, the page's expression: the status's sound item held
 *  (`[data-indicator="sound"][data-sound="held"]`), or the note of it (*Click for sound*, *Tap anywhere for sound*:
 *  `src/model/status/heldWords.ts`). The signs any screen's shot would wait to be gone, waited on
 *  here for this screen's shots alone (`keysShot`) until `d.shot` waits on them for every screen. */
const HOLD_SHOWS = `(() => {
  if (document.querySelector('[data-indicator="sound"][data-sound="held"]')) return true;
  const text = document.body.innerText;
  return text.includes("Click for sound") || text.includes("Tap anywhere for sound");
})()`;

/** The phone's lights held at their levels (`LIT`) for `LIT_HOLDS_MS`, under `stage`; never, the state fails in words. */
async function lightsHeld(d, stage) {
  let last = null;
  let since = 0;
  await until(
    async () => {
      const now = await d.ctx.page.eval(LIT(stage));
      if (now !== last) [last, since] = [now, Date.now()];
      return (now !== null && Date.now() - since >= LIT_HOLDS_MS) || null;
    },
    10000,
    "the lights",
  ).catch(() => d.lost(`the phone's grips never lit and held under ?lights=steady`));
}

/** `state` shot (`d.shot`; `pointer`: the pointer left where the state put it) once the page's sound is let through as
 *  startDemo left it and no sign of a hold shows on the page (`HOLD_SHOWS`): no shot of a moment it is held. A hold
 *  waited out is said on the console, with how long it was waited on; a hold come back between the wait and the shot
 *  (the shot may hold it) fails the state in words. */
async function keysShot(d, state, pointer) {
  const p = d.ctx.page;
  const from = Date.now();
  let waited = false;
  await until(
    async () => {
      const s = await p.eval(SOUND);
      const shows = await p.eval(HOLD_SHOWS);
      if (s.held || shows) waited = true;
      return (s.attached && !s.held && !shows) || null;
    },
    SOUND_SETTLES_MS,
    "the page's sound let through",
  ).catch(() => d.lost(`the page's sound held at ${state}'s shot, ${SOUND_SETTLES_MS / 1000} s on`));
  if (waited) {
    console.log(
      `matrix: ${d.ctx.size} ${d.ctx.pointer} ${d.ctx.mode}: ${state}: the page's sound held before its shot, let through ${Date.now() - from} ms on`,
    );
  }
  const shot = await d.shot(state, { pointer });
  if (await p.eval(HOLD_SHOWS)) d.lost(`the page's sound held again as ${state} was shot`);
  return shot;
}

/** The page at rest shot once (`state`), and the spread (`keySpread`) of each of the photo's keys `names` in it, by
 *  name: one shot for them all, as nothing on the page differs between them. */
async function restShot(d, state, names) {
  const outlines = {};
  for (const name of names) {
    outlines[name] = await d.ctx.page.eval(KEY_OUTLINE(name));
    if (!outlines[name]) d.absent(`no key ${name} on the photo's front`);
  }
  const { png, dpr } = await keysShot(d, state, false);
  return Object.fromEntries(names.map((name) => [name, keySpread(png, dpr, outlines[name].pts)]));
}

/** A photo's key `name` shot (`state`) hovered or held (`how`) -- the pointer over it, or its button held, or a finger
 *  on it, while shot, let go after --, its spread (`keySpread`) held to its `rest` spread's floor (`HOVER_FLOOR`,
 *  `HELD_FLOOR`), the state failing in words below it. */
async function keyShot(d, state, name, how, rest) {
  const p = d.ctx.page;
  const outline = await p.eval(KEY_OUTLINE(name));
  if (!outline) d.absent(`no key ${name} on the photo's front`);
  const at = { x: outline.cx, y: outline.cy };
  if (how === "hover") await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
  if (how === "held") {
    if (d.finger) await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [at] });
    else {
      await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
      await p.send("Input.dispatchMouseEvent", {
        type: "mousePressed",
        x: at.x,
        y: at.y,
        button: "left",
        clickCount: 1,
      });
    }
  }
  try {
    // the highlight's fade (120 ms; held, 40 ms) over
    await sleep(350);
    const { png, dpr } = await keysShot(d, state, true);
    const spread = keySpread(png, dpr, outline.pts);
    if (rest === null) return;
    if (rest < TEXTURE_MIN) {
      console.log(
        `matrix: ${d.ctx.size} ${d.ctx.pointer} ${d.ctx.mode}: ${state}: the key's spread at rest ${rest}, too little to measure its highlight against`,
      );
      return;
    }
    const floor = how === "hover" ? HOVER_FLOOR : HELD_FLOOR;
    if (spread < floor * rest) {
      d.lost(
        `the key's figures hidden under its ${how} highlight: its spread ${spread} against ${rest} at rest, below the floor ${floor} of it`,
      );
    }
  } finally {
    if (how === "held") {
      if (d.finger) await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
      else
        await p.send("Input.dispatchMouseEvent", {
          type: "mouseReleased",
          x: at.x,
          y: at.y,
          button: "left",
          clickCount: 1,
        });
    }
    if (!d.finger) await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: -1, y: -1 });
    await sleep(200);
  }
}

/** Whether the vibra's look is up (page expression): the face marked, its box beneath the phone at full strength
 *  (`--vibra-alpha`, `src/features/phone/face/Face.module.css`), and its strips laid out (in that box, or on the rim
 *  where the window leaves no room outside). */
const VIBRA_UP = `(() => {
  const box = document.querySelector("[data-phone-keys] [data-vibra] > [data-vibra-echo]");
  const rim = box?.parentElement?.querySelector("[data-vibra-rim]");
  const laid = (box?.childElementCount ?? 0) + (rim?.childElementCount ?? 0) > 0;
  return (!!box && laid && Number(getComputedStyle(box).getPropertyValue("--vibra-alpha")) === 1) || null;
})()`;

/** The phone's chrome round its stage: on a window turned on its side the stage's bottom right corner (the status over
 *  the controls, the bar's toggle beside them: `src/features/phone/stage/StageArea.tsx`), else the bar under the stage
 *  (`src/features/phone/shell/PhoneStatusLine.tsx`, its controls `../registry/stage.tsx`); never the face, whose look moves
 *  by design. */
const CHROME = "[data-stage-controls], [data-status-line], [data-phone-controls]";

/** The phone's chrome at rest (page expression): no transition or finite animation running, and opacity, transforms and
 *  colours alike over two frames; null while anything moves. */
const CHROME_STILL = `new Promise((done) => {
  const roots = [...document.querySelectorAll(${JSON.stringify(CHROME)})];
  const running = roots
    .flatMap((r) => r.getAnimations({ subtree: true }))
    .some((a) => a.playState === "running" && a.effect?.getComputedTiming().endTime !== Infinity);
  if (running) return done(null);
  const look = () =>
    roots
      .flatMap((r) => [r, ...r.querySelectorAll("*")])
      .map((e) => {
        const s = getComputedStyle(e);
        return [s.opacity, s.transform, s.translate, s.rotate, s.scale, s.color, s.backgroundColor].join(" ");
      })
      .join("|");
  const before = look();
  requestAnimationFrame(() => requestAnimationFrame(() => done(look() === before || null)));
})`;

/** What of the phone's chrome still moves, the page's expression: each running animation's element and property. */
const CHROME_MOVING = `[...document.querySelectorAll(${JSON.stringify(CHROME)})]
  .flatMap((r) => r.getAnimations({ subtree: true }))
  .filter((a) => a.playState === "running")
  .map((a) => {
    const e = a.effect?.target;
    const at = e ? e.tagName.toLowerCase() + [...e.attributes].filter((x) => x.name.startsWith("data-")).map((x) => "[" + x.name + "]").join("") : "?";
    return at + " " + (a.transitionProperty ?? a.animationName ?? "?");
  })
  .join(", ") || "nothing running, its look still changing frame to frame"`;

/** How long the chrome may move before a shot until the state fails, ms (`chromeStill`). */
const CHROME_STILL_MS = 5000;

/** Waits for the chrome round the stage to rest before a shot (`CHROME_STILL`), logging how long it took; still moving
 *  after `CHROME_STILL_MS`, the state fails in words with what moves. */
async function chromeStill(d, name) {
  const from = Date.now();
  const still = await until(() => d.ctx.page.eval(CHROME_STILL), CHROME_STILL_MS, "the phone's chrome at rest").then(
    () => true,
    () => false,
  );
  console.log(
    `matrix: ${d.ctx.size} ${d.ctx.pointer} ${d.ctx.mode}: ${name}: the phone's chrome at rest ${still ? `after ${Date.now() - from} ms` : "never"}`,
  );
  if (!still)
    d.lost(`the phone's chrome still moving ${CHROME_STILL_MS / 1000} s on: ${await d.ctx.page.eval(CHROME_MOVING)}`);
}

/** How the vibra's look must show in every window of either mode: at least `pixels` pixels on each side of the phone at
 *  `ratio`:1 contrast or more against the same pixel without the look (WCAG's non-text contrast), counted within the
 *  face's box and `band` CSS pixels either side. */
const VIBRA_SEEN = { ratio: 3, pixels: 50, band: 8 };

/** A pixel's relative luminance (WCAG: sRGB to linear light). */
function luminance(px, i) {
  const lin = (c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
  return 0.2126 * lin(px[i] / 255) + 0.7152 * lin(px[i + 1] / 255) + 0.0722 * lin(px[i + 2] / 255);
}

/** The vibra's look against the same window without it: two captures, the face marked and unmarked (the mark put back
 *  after), counting the pixels between them at `VIBRA_SEEN.ratio`:1 or more within the face's box and band
 *  (`VIBRA_SEEN.band`), each side of the face's middle; with the largest contrast found. */
async function vibraSeen(d) {
  const p = d.ctx.page;
  const capture = async () =>
    pngPixels(Buffer.from((await p.send("Page.captureScreenshot", { format: "png" })).data, "base64"));
  const mark = (on) =>
    p.eval(`(() => {
      const root = document.querySelector("[data-phone-keys] [data-vibra-look]")?.parentElement;
      if (!root) return null;
      ${on ? 'root.setAttribute("data-vibra", "")' : 'root.removeAttribute("data-vibra")'};
      const b = root.getBoundingClientRect();
      const k = devicePixelRatio;
      return {
        left: (b.left - ${VIBRA_SEEN.band}) * k,
        right: (b.right + ${VIBRA_SEEN.band}) * k,
        top: b.top * k,
        bottom: b.bottom * k,
        mid: (b.left + b.width / 2) * k,
      };
    })()`);
  const level = (want) =>
    until(
      () =>
        p.eval(`(() => {
          const box = document.querySelector("[data-phone-keys] [data-vibra-echo]");
          return (!!box && Number(getComputedStyle(box).getPropertyValue("--vibra-alpha")) === ${want}) || null;
        })()`),
      2000,
      "the vibra's look's level",
    );
  const on = await capture();
  const face = await mark(false);
  await level(0);
  await p.eval("new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(() => ok(true))))");
  const off = await capture();
  await mark(true);
  await level(1);
  const seen = { left: 0, right: 0, most: 1 };
  if (face === null || on.w !== off.w || on.h !== off.h) return seen;
  // the face's box and the band either side: changes elsewhere are not the phone's look
  const [x0, x1] = [Math.max(0, Math.floor(face.left)), Math.min(on.w, Math.ceil(face.right))];
  const [y0, y1] = [Math.max(0, Math.floor(face.top)), Math.min(on.h, Math.ceil(face.bottom))];
  for (let y = y0; y < y1; y++)
    for (let x = x0; x < x1; x++) {
      const i = (y * on.w + x) * 4;
      if (on.px[i] === off.px[i] && on.px[i + 1] === off.px[i + 1] && on.px[i + 2] === off.px[i + 2]) continue;
      const [a, b] = [luminance(on.px, i), luminance(off.px, i)];
      const ratio = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
      seen.most = Math.max(seen.most, Math.round(ratio * 10) / 10);
      if (ratio < VIBRA_SEEN.ratio) continue;
      if (x < face.mid) seen.left++;
      else seen.right++;
    }
  return seen;
}

/** The demo core's models, whose phones the lit screen starts (the Everyday phone's and the Demo phone's). */
const DEMO_PRODUCTS = ["AB-12", "CD-34"];

/** The phone's lights as shown (page expression): null until its grips are lit (the photo's glows, the drawn phone's
 *  edge lights) and, under Phone lights (`stage`), the stage lit by them; then their levels as one string (each grip's
 *  opacity, the stage light's) to see them hold. */
const LIT = (stage) => `(() => {
  const levels = [...document.querySelectorAll('[data-light^="side."]')].map((e) => getComputedStyle(e).opacity);
  if (!levels.some((o) => Number(o) > 0)) return null;
  if (${JSON.stringify(stage)} === "lights" && !document.querySelector(".stage[data-lit]")) return null;
  const light = [...document.querySelectorAll("[data-stage-light], [data-stage-halo]")].map((e) => e.getAttribute("style"));
  return [...levels, ...light].join("|");
})()`;

/** How long the lit phone's lights must hold their levels before its shot, ms: under reduced motion the glows step
 *  every half second to the lights' means over two seconds (`useGlows`, `STEADY_STEP_MS`), so a just-started phone's
 *  grips climb from dark for about two seconds; two steps unchanged. */
const LIT_HOLDS_MS = 1000;

/** A configuration's sections (the new-phone dialog's, Configure's, the running phone's), each opened alone and shot,
 *  whether the form starts with them closed (a new phone's) or open (Configure's). `within`: the selector of what holds
 *  the configuration, with a trailing space, or none. */
async function configSections(d, prefix, within = "") {
  const ids = await d.ctx.page.eval(
    `[...document.querySelectorAll(${JSON.stringify(`${within}[data-config-section]`)})].map((s) => s.getAttribute("data-config-section"))`,
  );
  const alone = async (id) => {
    for (const other of ids) {
      const open = (await d.has(`${within}[data-config-section="${other}"][data-open]`)) === true;
      if (open !== (other === id)) {
        await d.press(`${within}[data-config-section="${other}"] h3 button`);
        await sleep(150);
      }
    }
  };
  for (const id of ids)
    await d.state(`${prefix}-${id}`, async () => {
      await alone(id);
      await sleep(250);
      // the section's heading at the top of what scrolls: the shot shows it open
      await d.ctx.page.eval(
        `document.querySelector(${JSON.stringify(`${within}[data-config-section="${id}"]`)})?.scrollIntoView({ block: "start" }) ?? true`,
      );
      await sleep(150);
      await d.shot(`${prefix}-${id}`);
    });
}

/** The running phone's Configuration shown, as its menu holds it (the docked panel, the drawer, the sheet). */
const RUNNING_CONFIG = '[data-section-body="config"]:is([data-menu="expanded"] *, [data-menu="sheet"] *) ';

/** The running phone's Configuration: three changes that wait for a restart (DSP, memory, network), the restart card at
 *  the panel's top, undone by its Discard; each section alone, its head at the panel's top; then every section open and
 *  the panel scrolled to its end. */
async function runningConfig(d) {
  await d.state("phone-section-config-waiting", async () => {
    await section(d, "config");
    d.undo(async () => {
      if (await d.has("[data-restart-bar] button")) await d.press("[data-restart-bar] button", "Discard");
    });
    for (const sel of [
      '[data-config-row="dsp"] [role="radio"][aria-checked="false"]',
      '[data-config-row="keep_state"] [role="checkbox"]',
      '[data-config-row="network"] [role="checkbox"]',
    ]) {
      if (!(await d.has(`${RUNNING_CONFIG}${sel}`))) d.lost(`no ${sel} in the running phone's Configuration`);
      await d.reveal(`${RUNNING_CONFIG}${sel}`);
      await d.press(`${RUNNING_CONFIG}${sel}`);
    }
    await d.wait("[data-restart-bar]", 5000);
    // the Configuration at its top, where its restart card stands
    await d.ctx.page.eval(`(() => {
      let s = document.querySelector(${JSON.stringify(`${RUNNING_CONFIG}[data-config-mode]`)});
      while (s && !(/auto|scroll/.test(getComputedStyle(s).overflowY) && s.scrollHeight > s.clientHeight)) s = s.parentElement;
      if (s) s.scrollTop = 0;
      return true;
    })()`);
    await sleep(300);
    await d.shot("phone-section-config-waiting");
  });
  try {
    await section(d, "config");
  } catch {
    // no Configuration to read its sections from: none of their states is reached, and the last says why
  }
  await configSections(d, "phone-config", RUNNING_CONFIG);
  await d.state("phone-config-end", async () => {
    await section(d, "config");
    await openSections(d, RUNNING_CONFIG);
    await d.ctx.page.eval(
      `document.querySelector(${JSON.stringify(`${RUNNING_CONFIG}[data-config-mode]`)})?.lastElementChild?.scrollIntoView({ block: "end" }) ?? true`,
    );
    await sleep(300);
    await d.shot("phone-config-end");
  });
}

/** The skin editor's properties: where a window too narrow folds them to their rail, shown over the canvas from it
 *  (closed after); elsewhere as they stand. */
async function propertiesOver(d) {
  if (!(await d.has('button[aria-label="Show the properties"]'))) return;
  await d.press('button[aria-label="Show the properties"]');
  await d.wait('[data-panel-over="right"] button[aria-label="Close the properties"]', 5000);
  d.undo(() => d.press('[data-panel-over="right"] button[aria-label="Close the properties"]'));
}

/** A sheet left open (a finger's menu as an action sheet, a modal menu panel) closed as a person closes it: its
 *  Cancel, else a press on its scrim beside it, else Escape. A state's shot runs the page's checks, which may move the
 *  focus out of the sheet, so an Escape after it can miss the sheet, and the next press lands on its scrim. */
async function sheetClosed(d) {
  for (let i = 0; i < 3 && (await d.has('[data-slot="sheet-content"]')); i++) {
    if ((await d.enabled('[data-slot="sheet-content"] button', "Cancel")) !== null)
      await d.press('[data-slot="sheet-content"] button', "Cancel");
    else {
      const at = await d.ctx.page.eval(`(() => {
        const o = document.querySelector('[data-slot="sheet-overlay"]');
        const c = document.querySelector('[data-slot="sheet-content"]')?.getBoundingClientRect();
        if (!o) return null;
        const r = o.getBoundingClientRect();
        for (const [x, y] of [[r.left + 4, r.top + 4], [r.right - 4, r.top + 4], [r.left + 4, r.bottom - 4], [r.right - 4, r.bottom - 4]])
          if (!c || x < c.left || x > c.right || y < c.top || y > c.bottom) return { x, y };
        return null;
      })()`);
      if (at === null) await d.escape();
      else if (d.finger) {
        await d.ctx.page.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [at] });
        await d.ctx.page.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
      } else await d.ctx.page.click(at.x, at.y);
    }
    await sleep(300);
  }
}

/** The Skins page from Home's bar (`./matrix-editor.mjs`'s `skinsPage`: the palette where the bar's button is
 *  missing, said as an error). */
const skinLibrary = skinsPage;

/** The Skins page's layout at every window: no wider than the window, no sideways scroller, one scroller at most (the
 *  page's own); dialogs are `DIALOG_FITS`'s. Elements named by tag and id or label. What is wrong, else null. */
const PAGE_FITS = `(() => {
  const name = (el) => el.tagName.toLowerCase() + (el.id ? "#" + el.id : "") +
    (el.getAttribute("aria-labelledby") ? "[" + el.getAttribute("aria-labelledby") + "]" : "");
  const wrong = [];
  const doc = document.scrollingElement;
  if (doc.scrollWidth > doc.clientWidth + 1) wrong.push("the page scrolls sideways by " + (doc.scrollWidth - doc.clientWidth) + " px");
  const scrollers = doc.scrollHeight > doc.clientHeight + 1 ? ["the document"] : [];
  for (const el of document.querySelectorAll("body *")) {
    if (el.closest('[role="dialog"], [role="alertdialog"], [role="menu"]')) continue;
    const s = getComputedStyle(el);
    const x = /auto|scroll/.test(s.overflowX) && el.scrollWidth > el.clientWidth + 1;
    const y = /auto|scroll/.test(s.overflowY) && el.scrollHeight > el.clientHeight + 1;
    if (x) wrong.push(name(el) + " scrolls sideways by " + (el.scrollWidth - el.clientWidth) + " px");
    if (x || y) scrollers.push(name(el));
  }
  if (scrollers.length > 1) wrong.push(scrollers.length + " scrollers: " + scrollers.join(", "));
  return wrong.length === 0 ? null : wrong.join("; ");
})()`;

/** A dialog over the Skins page: inside the window, nothing in it scrolling sideways. What is wrong, else null. */
const DIALOG_FITS = `(() => {
  const dlg = document.querySelector('[role="dialog"], [role="alertdialog"]');
  if (dlg === null) return "no dialog";
  const wrong = [];
  const r = dlg.getBoundingClientRect();
  if (r.left < -1 || r.right > innerWidth + 1) wrong.push("the dialog runs past the window: " + Math.round(r.left) + " to " + Math.round(r.right) + " of " + innerWidth + " px");
  for (const el of [dlg, ...dlg.querySelectorAll("*")]) {
    const s = getComputedStyle(el);
    if (/auto|scroll/.test(s.overflowX) && el.scrollWidth > el.clientWidth + 1)
      wrong.push(el.tagName.toLowerCase() + " in the dialog scrolls sideways by " + (el.scrollWidth - el.clientWidth) + " px");
  }
  return wrong.length === 0 ? null : wrong.join("; ");
})()`;

/** The Skins page fits its window (`PAGE_FITS`), else the state's way is lost. */
async function skinsPageFits(d) {
  const wrong = await d.ctx.page.eval(PAGE_FITS);
  if (wrong !== null) d.lost(`Home › Skins does not fit its window: ${wrong}`);
}

/** The dialog over the Skins page measured against its window (`DIALOG_FITS`), then closed; the state's way is lost
 *  where it does not fit. */
async function skinsDialogFits(d) {
  const wrong = await d.ctx.page.eval(DIALOG_FITS);
  await d.escape();
  if (wrong !== null) d.lost(`Home › Skins's dialog does not fit its window: ${wrong}`);
}

/** The Skins page's controls as a person meets them: each in sight without hover (no card control hidden, or shown only
 *  under a pointer), and under a finger (`finger`) each 44 px both ways by its box or hit area (the kit's `after:`
 *  round a small control). What is wrong, else null. */
const SKINS_TARGETS = (finger) => `(() => {
  const wrong = [];
  for (const el of document.querySelectorAll("main button, main [role=radio], main a[href]")) {
    const r = el.getBoundingClientRect();
    if (r.width === 0 && r.height === 0) continue;
    const s = getComputedStyle(el);
    const name = (el.getAttribute("aria-label") || el.textContent || "").trim().slice(0, 40);
    if (s.visibility === "hidden" || Number(s.opacity) < 0.5) wrong.push(name + " hidden until hovered");
    if (!${String(finger)}) continue;
    const a = getComputedStyle(el, "::after");
    const out = a.position === "absolute" ? Math.max(0, -(parseFloat(a.top) || 0)) : 0;
    const w = r.width + 2 * out;
    const h = r.height + 2 * out;
    if (w < 43.5 || h < 43.5) wrong.push(name + " " + Math.round(w) + "x" + Math.round(h) + " px");
  }
  return wrong.length === 0 ? null : wrong.join("; ");
})()`;

/** The Skins page's controls in sight and finger-sized (`SKINS_TARGETS`), else the state's way is lost. */
async function skinsTargets(d) {
  const wrong = await d.ctx.page.eval(SKINS_TARGETS(d.finger));
  if (wrong !== null) d.lost(`Home › Skins' controls: ${wrong}`);
}

/** Each model picture of the page (Home's cards, a model page's head) drawn, framed by the phone's frame, that frame
 *  inside its tile (half a pixel's slack) and filling it one way (the tile less its 3 px inset, to a pixel): what is
 *  wrong, else null. `count`: the least number of pictures. */
const MODEL_PICTURES_FIT = (count) => `(() => {
  const wrong = [];
  const tiles = [...document.querySelectorAll("[data-model-picture]")];
  if (tiles.length < ${String(count)}) wrong.push(tiles.length + " model picture(s), not ${String(count)}");
  for (const tile of tiles) {
    const img = tile.querySelector("img");
    const name = tile.closest("[data-product]")?.dataset.product ?? "the page's";
    if (!img || !img.complete || img.naturalWidth === 0 || img.classList.contains("invisible")) {
      wrong.push(name + ": not drawn");
      continue;
    }
    const f = img.dataset.frame ? img.dataset.frame.split(",").map(Number) : null;
    if (!f) {
      wrong.push(name + ": no frame");
      continue;
    }
    const t = tile.getBoundingClientRect(), r = img.getBoundingClientRect(), k = r.width / img.naturalWidth;
    const b = {
      left: r.left + f[0] * k,
      top: r.top + f[1] * k,
      right: r.left + (f[0] + f[2]) * k,
      bottom: r.top + (f[1] + f[3]) * k,
    };
    const past = Math.max(t.left - b.left, t.top - b.top, b.right - t.right, b.bottom - t.bottom);
    const fit = Math.max((b.right - b.left) / (t.width - 6), (b.bottom - b.top) / (t.height - 6));
    if (past > 0.5) wrong.push(name + ": the phone " + past.toFixed(1) + " px past its tile");
    if (fit < 0.98 || fit > 1.01) wrong.push(name + ": the phone " + Math.round(fit * 100) + " % of its tile");
  }
  return wrong.length === 0 ? null : wrong.join("; ");
})()`;

/** The model pictures drawn and fitted (`MODEL_PICTURES_FIT`), waited for, else the state's way is lost. */
async function modelPicturesFit(d, count) {
  const wrong = await until(
    async () => ((await d.ctx.page.eval(MODEL_PICTURES_FIT(count))) === null ? true : null),
    10000,
    "the model pictures",
  ).then(
    () => null,
    () => d.ctx.page.eval(MODEL_PICTURES_FIT(count)),
  );
  if (wrong !== null) d.lost(`a model's picture: ${wrong}`);
}

/** The page scrolled to hold `sel` in the window's middle (its shot the same at every width). */
async function scrolledTo(d, sel) {
  await d.ctx.page.eval(`document.querySelector(${JSON.stringify(sel)})?.scrollIntoView({ block: "center" }) ?? true`);
  await sleep(150);
}

/** The built-in package's Duplicate pressed: its dialog, the id it offers in its field. */
async function duplicateAsked(d) {
  await d.press('[data-skin-package="demo-phone"] button', "Duplicate");
  await d.wait('[role="dialog"] input[id$="-id"]', 5000);
}

/** The duplicate's id field given `id` in place of the one offered, as a person types it. */
async function skinIdTyped(d, id) {
  await d.press('[role="dialog"] input[id$="-id"]');
  await d.key("a", "KeyA", 65, 2);
  await d.type(id);
}

/** Waits until an element of `sel` shows `text` (the core's answer drawn). */
async function textShown(d, sel, text) {
  await until(
    () =>
      d.ctx.page.eval(
        `[...document.querySelectorAll(${JSON.stringify(sel)})].some((e) => e.textContent.includes(${JSON.stringify(text)})) || null`,
      ),
    5000,
    `${text} in ${sel}`,
  );
}

/** Every section of the configuration on the page open, as Configure's form opens (`within`: as `configSections`). */
async function openSections(d, within = "") {
  const closed = await d.ctx.page
    .eval(`[...document.querySelectorAll(${JSON.stringify(`${within}[data-config-section]:not([data-open])`)})]
    .map((s) => s.getAttribute("data-config-section"))`);
  for (const id of closed) {
    await d.press(`${within}[data-config-section="${id}"] h3 button`);
    await sleep(150);
  }
}

/** A configuration's Feel row (`data-config-row="haptics"`: the keys' feel, the vibra's, the buzz's box and level
 *  slider; `within` as in `configSections`) brought to the middle of its scroller and shot as `name`, every scroller it
 *  moved put back after for the states that follow. A configuration without the row is a lost way. */
async function feelRow(d, name, within = "") {
  const row = `${within}[data-config-row="haptics"]`;
  if (!(await d.has(row))) d.lost(`no Feel row (data-config-row=haptics) in the configuration (${name})`);
  await d.ctx.page.eval(`(() => {
    const row = document.querySelector(${JSON.stringify(row)});
    const kept = [];
    for (let e = row.parentElement; e !== null; e = e.parentElement)
      if (e.scrollHeight > e.clientHeight) kept.push([e, e.scrollTop]);
    globalThis.__matrixFeelKept = kept;
    row.scrollIntoView({ block: "center" });
    return true;
  })()`);
  await sleep(300);
  try {
    await d.shot(name);
  } finally {
    await d.ctx.page.eval(`(() => {
      for (const [e, top] of globalThis.__matrixFeelKept ?? []) e.scrollTop = top;
      delete globalThis.__matrixFeelKept;
      return true;
    })()`);
    await sleep(150);
  }
}

// — the windows: each a browser of its own, its screens one after another —

/** A page in a browser context of its own (a profile of its own: what one screen leaves in storage, another never
 *  sees), with the CDP helpers the driver uses. */
async function freshPage(b) {
  const { browserContextId } = await b.cdp.send("Target.createBrowserContext");
  const { targetId } = await b.cdp.send("Target.createTarget", { url: "about:blank", browserContextId });
  const { sessionId } = await b.cdp.send("Target.attachToTarget", { targetId, flatten: true });
  const send = (method, params = {}, opts = {}) => b.cdp.send(method, params, sessionId, opts);
  b.cdp.on((msg) => {
    if (msg.method === "Page.javascriptDialogOpening" && msg.sessionId === sessionId)
      send("Page.handleJavaScriptDialog", { accept: true }).catch(() => {});
  });
  await send("Page.enable");
  await send("Runtime.enable");
  const page = {
    sessionId,
    send,
    async eval(expression) {
      const r = await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
      if (r.exceptionDetails)
        throw new Error(`eval: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
      return r.result.value;
    },
    async click(x, y) {
      for (const type of ["mousePressed", "mouseReleased"])
        await send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
    },
    close: () => b.cdp.send("Target.disposeBrowserContext", { browserContextId }).catch(() => {}),
  };
  return page;
}

async function runWindow(base, ctx) {
  const [w, h] = SIZES[ctx.size];
  const finger = ctx.pointer === "finger";
  const dpr = finger && (w <= 430 || ctx.size === "turned") ? 2 : 1;
  const b = await launch({ args: [`--window-size=${w},${h}`, ...RASTER, ...(finger ? [] : [MOUSE])] });
  const shots = [];
  const skipped = [];
  const errors = [];
  const lost = [];
  const absent = [];
  const metrics = { width: w, height: h, deviceScaleFactor: dpr, mobile: finger };
  try {
    // each screen on its own page and profile: a screen shot alone is the same as among the others
    for (const [name, journey] of Object.entries(SCREENS)) {
      if ((only && !only.has(name)) || skip?.has(name)) continue;
      const p = await freshPage(b);
      // the page's errors as the suites read them: exceptions, console errors and the window's own (a ResizeObserver
      // loop: `WINDOW_ERRORS`), each with its screen and window
      const where = `${name}__${ctx.size}__${ctx.pointer}__${ctx.mode}`;
      const off = b.cdp.on((msg) => {
        if (msg.sessionId !== p.sessionId) return;
        if (msg.method === "Runtime.exceptionThrown") {
          const x = msg.params.exceptionDetails;
          errors.push(`${where}: exception: ${(x.exception?.description ?? x.text).split("\n")[0]}`);
        } else if (msg.method === "Runtime.consoleAPICalled" && msg.params.type === "error") {
          errors.push(`${where}: console.error: ${msg.params.args.map((a) => a.value ?? a.description).join(" ")}`);
        }
      });
      try {
        await p.send("Page.addScriptToEvaluateOnNewDocument", { source: WINDOW_ERRORS });
        // the page's audio contexts seen by the harness, for a hold met at a shot (`holdSeen`)
        await p.send("Page.addScriptToEvaluateOnNewDocument", { source: AUDIO_SEEN });
        await p.send("Page.addScriptToEvaluateOnNewDocument", { source: SEED(ctx.mode, theme, density) });
        // everything the page loads listed, not a browser's first 250: `NOTIFY` finds its module there
        await p.send("Page.addScriptToEvaluateOnNewDocument", {
          source: "try { performance.setResourceTimingBufferSize(20000); } catch {}",
        });
        await p.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] });
        await p.send("Emulation.setDeviceMetricsOverride", metrics);
        if (finger) await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
        const d = driver(
          p,
          {
            screen: name,
            size: ctx.size,
            pointer: ctx.pointer,
            mode: ctx.mode,
            dpr,
            page: p,
            metrics,
            browser: b,
            errors,
          },
          base,
          shots,
          skipped,
          lost,
          absent,
        );
        await journey(d);
      } catch (e) {
        // a screen's journey ended before its states: a lost or absent way as a state's (`d.state`), else not reached
        const why = `${name}__${ctx.size}__${ctx.pointer}__${ctx.mode}: ${String(e.message ?? e).split("\n")[0]}`;
        if (e instanceof Lost) lost.push(why);
        else if (e instanceof Absent) absent.push(why);
        else skipped.push(why);
      } finally {
        off();
        await p.close();
      }
    }
  } finally {
    await b.close();
  }
  return { shots, skipped, errors, lost, absent };
}

// — the difference —

/** Screens compared at their own colour thresholds per mode (`--threshold` for the rest). */
const SCREEN_THRESHOLDS = {
  // the lit phone's lights are levels of colour over the ground, and the modes differ. Measured (`differsBelow`) on
  // unchanged lit shots against the grips at 30 of 100: dark up to 0.0492 against at least 0.1953; light up to 0.0271
  // against at least 0.0669
  "phone-lit": { dark: 0.1, light: 0.042 },
};

/** One shot against its baseline at its screen's threshold (`SCREEN_THRESHOLDS`, else `--threshold`): the differing
 *  pixels (after the masks), a picture of them, and `differsBelow`, the threshold below which it would differ (null
 *  where no more than `--pixels` moved). */
function compare(name) {
  const bp = join(baseDir, `${name}.png`);
  const cp = join(shotDir, `${name}.png`);
  const meta = JSON.parse(readFileSync(join(shotDir, `${name}.json`), "utf8"));
  const own = SCREEN_THRESHOLDS[meta.screen]?.[meta.mode];
  const at = { screen: meta.screen ?? null, ...(own === undefined ? {} : { threshold: own }) };
  if (!existsSync(bp)) return { name, ...at, status: "new" };
  const a = pngPixels(readFileSync(bp));
  const c = pngPixels(readFileSync(cp));
  if (a.w !== c.w || a.h !== c.h)
    return { name, ...at, status: "differs", pixels: a.w * a.h, why: `${a.w}×${a.h} → ${c.w}×${c.h}` };
  const masks = [
    ...(JSON.parse(readFileSync(join(baseDir, `${name}.json`), "utf8")).masks ?? []),
    ...(meta.masks ?? []),
  ];
  const dpr = meta.dpr ?? 1;
  const masked = (x, y) =>
    masks.some((m) => x >= m.x * dpr && x < (m.x + m.w) * dpr && y >= m.y * dpr && y < (m.y + m.h) * dpr);
  const { n, aa, out, moves } = pixelDiff(a, c, { threshold: own ?? threshold, masked });
  if (n + aa > 0) {
    mkdirSync(join(runDir, "diff"), { recursive: true });
    writeFileSync(join(runDir, "diff", `${name}.png`), pngEncode(a.w, a.h, out));
  }
  // the one past the pixels allowed, of the largest first (floored: below it the shot differs)
  const below = differsBelow(moves, maxPixels);
  return {
    name,
    ...at,
    status: n > maxPixels ? "differs" : "same",
    pixels: n,
    aa,
    masks: masks.length,
    differsBelow: below,
  };
}

// — the report pages —

const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const STYLE = `<style>body{font:13px system-ui,sans-serif;margin:16px;background:#111;color:#ddd}h1,h2{font-weight:600}
table{border-collapse:collapse}td{padding:4px 8px;border-bottom:1px solid #333;vertical-align:top}img{max-width:100%;
border:1px solid #444}.row{display:grid;grid-template-columns:repeat(3,1fr);gap:8px;margin:8px 0 24px}.differs{color:#f66}
.same{color:#6c6}.new,.missing{color:#fc6}.sheet{display:grid;grid-template-columns:repeat(auto-fill,minmax(220px,1fr));
gap:10px}.sheet figure{margin:0}.sheet figcaption{font-size:11px;color:#aaa;word-break:break-all}
table.grid td,table.grid th{border:none;padding:4px;vertical-align:top;text-align:left}table.grid img{width:100%;
max-width:420px}table.grid td{width:25%}.cap{font-size:11px;color:#aaa}.none{color:#555}a{color:#8cf}.found{color:#fc6}
.group{display:flex;gap:16px;margin:12px 0 20px;align-items:flex-start}.shot{position:relative;flex:none}
.shot img{display:block;border:1px solid #444}.box{position:absolute;outline:2px solid #f0f;pointer-events:none}
.el{font-family:ui-monospace,monospace;color:#fff}.shots{font-size:11px;color:#aaa}.detail{color:#777}</style>`;

/** The shots a folder holds (`at`: their folder under it, "" or `shots/`), each with its JSON beside it. */
function shotsIn(dir, at) {
  const folder = join(dir, at);
  if (!existsSync(folder)) return [];
  return readdirSync(folder)
    .filter((f) => f.endsWith(".png"))
    .map((f) => {
      const name = f.slice(0, -4);
      const [state, size, pointer, mode] = name.split("__");
      const side = join(folder, `${name}.json`);
      const meta = existsSync(side) ? JSON.parse(readFileSync(side, "utf8")) : {};
      return {
        name,
        state,
        size,
        pointer,
        mode,
        href: `${at}${name}.png`,
        dpr: meta.dpr ?? 1,
        width: meta.width ?? null,
        checks: meta.checks ?? null,
      };
    });
}

/** The windows' order on a sheet: down, each width; across, a mouse and a finger in each mode. */
const COLUMNS = [
  ["mouse", "dark"],
  ["mouse", "light"],
  ["finger", "dark"],
  ["finger", "light"],
];

/** The contact sheets: `contact.html`, every state; a page per state, every window of it. */
function contactSheets(dir, at) {
  const shots = shotsIn(dir, at);
  const by = {};
  for (const sh of shots) (by[sh.state] ??= []).push(sh);
  mkdirSync(join(dir, "sheets"), { recursive: true });
  const states = Object.keys(by).sort();
  for (const [k, state] of states.entries()) {
    const of = new Map(by[state].map((sh) => [`${sh.size}__${sh.pointer}__${sh.mode}`, sh]));
    const rows = Object.keys(SIZES)
      .filter((size) => COLUMNS.some(([pt, md]) => of.has(`${size}__${pt}__${md}`)))
      .map((size) => {
        const cells = COLUMNS.map(([pt, md]) => {
          const sh = of.get(`${size}__${pt}__${md}`);
          if (!sh) return `<td class="none">—</td>`;
          const n = sh.checks?.length ?? 0;
          const found = n > 0 ? ` <a class="found" href="../checks.html#${esc(sh.name)}">${n} found</a>` : "";
          return `<td><a href="../${sh.href}"><img loading="lazy" src="../${sh.href}"></a><div class="cap">${esc(`${size} ${pt} ${md}`)}${found}</div></td>`;
        }).join("");
        return `<tr><th>${esc(size)}</th>${cells}</tr>`;
      })
      .join("");
    const nav = `<p><a href="../contact.html">every state</a>${k > 0 ? ` · <a href="${esc(states[k - 1])}.html">← ${esc(states[k - 1])}</a>` : ""}${k + 1 < states.length ? ` · <a href="${esc(states[k + 1])}.html">${esc(states[k + 1])} →</a>` : ""}</p>`;
    writeFileSync(
      join(dir, "sheets", `${state}.html`),
      `<!doctype html><meta charset="utf-8"><title>${esc(state)}</title>${STYLE}<h1>${esc(state)}</h1>${nav}<table class="grid"><tr><th></th>${COLUMNS.map(([pt, md]) => `<th>${pt}, ${md}</th>`).join("")}</tr>${rows}</table>${nav}`,
    );
  }
  const index = states
    .map((state) => {
      const first = by[state].find((sh) => sh.pointer === "mouse" && sh.mode === "dark") ?? by[state][0];
      const n = by[state].reduce((t, sh) => t + (sh.checks?.length ?? 0), 0);
      return `<figure><a href="sheets/${esc(state)}.html"><img loading="lazy" src="${first.href}"></a><figcaption>${esc(state)}: ${by[state].length} shots${n > 0 ? `, ${n} found` : ""}</figcaption></figure>`;
    })
    .join("");
  writeFileSync(
    join(dir, "contact.html"),
    `<!doctype html><meta charset="utf-8"><title>Shots</title>${STYLE}<h1>Every state (${states.length}), a page each</h1><p>${shots.length} shots. <a href="checks.html">The detectors' findings</a>.</p><div class="sheet">${index}</div>`,
  );
}

/** The detectors' findings in a folder's shots (`checksPages`'s): by rule, then by element, each with its shots. */
function findingsIn(dir, at) {
  const groups = new Map();
  const perShot = [];
  for (const sh of shotsIn(dir, at)) {
    if (!sh.checks) continue;
    perShot.push({ name: sh.name, found: sh.checks.length });
    for (const f of sh.checks) {
      const key = `${f.rule}|${f.el}`;
      if (!groups.has(key)) groups.set(key, { rule: f.rule, el: f.el, details: new Set(), shots: [] });
      const g = groups.get(key);
      g.details.add(f.detail.replace(/-?\d+(?:\.\d+)?/g, "N"));
      g.shots.push({
        name: sh.name,
        href: sh.href,
        size: sh.size,
        dpr: sh.dpr,
        width: sh.width,
        box: f.box,
        detail: f.detail,
      });
    }
  }
  return { groups: [...groups.values()], perShot };
}

/** The detectors' pages (module head): `checks.html` and `checks.json`. */
function checksPages(dir, at) {
  const { groups, perShot } = findingsIn(dir, at);
  if (perShot.length === 0) return;
  const rules = Object.keys(RULES);
  const counts = Object.fromEntries(rules.map((r) => [r, groups.filter((g) => g.rule === r).length]));
  writeFileSync(
    join(dir, "checks.json"),
    JSON.stringify(
      {
        rules: RULES,
        elements: counts,
        findings: Object.fromEntries(
          rules.map((r) => [r, groups.filter((g) => g.rule === r).reduce((t, g) => t + g.shots.length, 0)]),
        ),
        groups: groups.map((g) => ({ rule: g.rule, el: g.el, details: [...g.details], shots: g.shots })),
      },
      null,
      2,
    ) + "\n",
  );
  // the first shot of a group with its box drawn: the shot's width, the box scaled to the thumbnail's
  const THUMB = 360;
  const drawn = (sh) => {
    // a strip or a sheet is as wide as itself, a shot as its window
    const width = (sh.width ?? SIZES[sh.size]?.[0] ?? 1440) * sh.dpr;
    const k = THUMB / width;
    const [x, y, w, h] = sh.box.map((v) => v * sh.dpr * k);
    return `<div class="shot" style="width:${THUMB}px"><a href="${sh.href}"><img loading="lazy" src="${sh.href}" style="width:${THUMB}px"></a><div class="box" style="left:${x}px;top:${y}px;width:${Math.max(w, 2)}px;height:${Math.max(h, 2)}px"></div></div>`;
  };
  const sections = rules
    .map((r) => {
      const gs = groups.filter((g) => g.rule === r).sort((a, b) => b.shots.length - a.shots.length);
      if (gs.length === 0) return `<h2>${esc(r)}: ${esc(RULES[r])} — none</h2>`;
      return `<h2 id="rule-${r}">${esc(r)}: ${esc(RULES[r])} — ${gs.length} element(s)</h2>${gs
        .map(
          (g) =>
            `<div class="group">${drawn(g.shots[0])}<div><p class="el">${esc(g.el)}</p><p>${[...g.details].map(esc).join("<br>")}</p><p class="shots">${g.shots.length} shot(s): ${g.shots
              .map(
                (sh) =>
                  `<a id="${esc(sh.name)}" href="${sh.href}">${esc(sh.name)}</a> <span class="detail">${esc(sh.detail)}</span>`,
              )
              .join("<br>")}</p></div></div>`,
        )
        .join("")}`;
    })
    .join("");
  const total = groups.reduce((t, g) => t + g.shots.length, 0);
  writeFileSync(
    join(dir, "checks.html"),
    `<!doctype html><meta charset="utf-8"><title>The detectors' findings</title>${STYLE}<h1>The detectors' findings: ${total} in ${perShot.filter((x) => x.found > 0).length} of ${perShot.length} shots</h1><p><a href="contact.html">The contact sheets</a>. Each element once, with every shot it is in; its box drawn on the first.</p><table>${rules.map((r) => `<tr><td><a href="#rule-${r}">${esc(r)}</a></td><td>${esc(RULES[r])}</td><td>${counts[r]} element(s)</td></tr>`).join("")}</table>${sections}`,
  );
}

/** A take in a line: when, the commit, its uncommitted files' count, the page. */
const takeLine = (t) =>
  `${t.taken}, ${t.commit ? t.commit.slice(0, 9) : "no commit"}${t.changed.length ? ` with ${t.changed.length} source file(s) uncommitted` : ""}, ${t.page}${t.only ? ` (only ${t.only.join(", ")})` : ""}`;

function report(results, skipped, seconds, run, takes) {
  const rel = (p) => relative(runDir, p).replaceAll("\\", "/");
  const differs = results.filter((r) => r.status === "differs");
  // shots the same but for anti-aliased edges or the pixels allowed are shown too (edges yellow, pixels red), so what
  // was set aside can be seen
  const edges = results.filter((r) => r.status === "same" && (r.aa > 0 || r.pixels > 0));
  const rows = [...results.filter((r) => r.status !== "same"), ...edges]
    .map((r) => {
      const b = rel(join(baseDir, `${r.name}.png`));
      const c = `shots/${r.name}.png`;
      const pics =
        r.status === "new"
          ? `<div class="row"><div></div><img src="${c}"><div></div></div>`
          : `<div class="row"><img src="${b}"><img src="${c}">${r.pixels + (r.aa ?? 0) > 0 ? `<img src="diff/${r.name}.png">` : "<div></div>"}</div>`;
      return `<h2 class="${r.status}">${esc(r.name)}: ${r.status}${r.pixels !== undefined ? `, ${r.pixels} px` : ""}${r.aa ? `, ${r.aa} px of anti-aliased edges set aside` : ""}${r.threshold !== undefined ? `, at its screen's threshold in its mode, ${r.threshold}` : ""}${r.differsBelow != null ? `; differs below ${r.differsBelow}` : ""}${r.why ? ` (${esc(r.why)})` : ""}</h2>${pics}`;
    })
    .join("");
  const tally = results.reduce((o, r) => ({ ...o, [r.status]: (o[r.status] ?? 0) + 1 }), {});
  const counts = Object.entries(tally)
    .map(([k, v]) => `${v} ${k}`)
    .join(", ");
  // the screens of this run compared at a threshold of their own
  const own = Object.fromEntries(
    Object.entries(SCREEN_THRESHOLDS).filter(([screen]) => results.some((r) => r.screen === screen)),
  );
  const ownWords = Object.entries(own)
    .map(
      ([screen, byMode]) =>
        `${screen}'s ${Object.entries(byMode)
          .map(([mode, t]) => `${t} ${mode}`)
          .join(", ")}`,
    )
    .join("; ");
  const html = `<!doctype html><meta charset="utf-8"><title>Shot matrix: ${esc(stamp)}</title>${STYLE}
<h1>Shot matrix, ${esc(density === "auto" ? theme : `${theme}, ${density}`)}: ${esc(counts)}</h1>
<p>${results.length} shots against ${esc(baseDir)}; threshold ${threshold}${ownWords ? ` (${esc(ownWords)})` : ""}, ${maxPixels} px allowed; masks: ${
    MASKS.length ? esc(MASKS.join(", ")) : "none"
  }; anti-aliased edges set aside in ${results.filter((r) => r.aa > 0).length} shots (${results.reduce((t, r) => t + (r.aa ?? 0), 0)} px); within the ${maxPixels} px allowed: ${results.filter((r) => r.status === "same" && r.pixels > 0).length} shots; ${Math.round(seconds)} s. Every shot: <a href="contact.html">contact sheets</a>. Columns: baseline, this run, the difference.</p>
<table><tr><td>The baseline</td><td>${takes.length ? takes.map((t) => esc(takeLine(t))).join("<br>") : "taken before its takes were kept"}</td></tr>
<tr><td>This run</td><td>${esc(takeLine(run))}</td></tr></table>
${differs.length === 0 ? "<p class='same'>No shot differs.</p>" : ""}${rows}
<h2>Ways lost (${lostWays.length})</h2><table>${lostWays.map((s) => `<tr><td>${esc(s)}</td></tr>`).join("")}</table>
<h2>Absent as expected (${absentWays.length})</h2><table>${absentWays.map((s) => `<tr><td>${esc(s)}</td></tr>`).join("")}</table>
<h2>Not reached (${skipped.length})</h2><table>${skipped.map((s) => `<tr><td>${esc(s)}</td></tr>`).join("")}</table>
<h2>The pages' errors (${pageErrors.length})</h2><table>${pageErrors.map((s) => `<tr><td>${esc(s)}</td></tr>`).join("")}</table>`;
  writeFileSync(join(runDir, "report.html"), html);
  const json = {
    theme,
    density,
    baseline: { dir: baseDir, takes },
    run,
    threshold,
    // the screens compared at a threshold of their own, where this run took any
    screenThresholds: own,
    pixelsAllowed: maxPixels,
    masks: MASKS,
    shots: results.length,
    counts: tally,
    differ: results
      .filter((r) => r.status !== "same")
      .map(({ name, status, pixels, aa, why, threshold: t }) => ({ name, status, pixels, aa, why, threshold: t })),
    // each shot that would differ at some threshold: below which, and its own threshold where it has one
    margins: results
      .filter((r) => r.differsBelow != null)
      .map(({ name, status, differsBelow, threshold: t }) => ({ name, status, differsBelow, threshold: t })),
    antialiased: results.filter((r) => r.aa > 0).map(({ name, status, aa }) => ({ name, status, aa })),
    allowed: results.filter((r) => r.status === "same" && r.pixels > 0).map(({ name, pixels }) => ({ name, pixels })),
    notReached: skipped,
    lost: lostWays,
    absentAsExpected: absentWays,
    pageErrors,
  };
  writeFileSync(join(runDir, "report.json"), JSON.stringify(json, null, 2) + "\n");
}

// — the run —

const started = Date.now();
const server = await serve();
const windows = [];
for (const size of widths)
  for (const pointer of size === "turned" ? pointers.filter((x) => x === "finger") : pointers)
    for (const mode of modes) windows.push({ size, pointer, mode });
if (!widths.every((w) => w in SIZES)) {
  console.error(`matrix: --widths takes ${Object.keys(SIZES).join(", ")}`);
  process.exit(2);
}
const all = [];
const skipped = [];
const pageErrors = [];
/** The states whose way the matrix lost (`Lost`): each a failure of the run. */
const lostWays = [];
/** The states absent by design in this build (`Absent`): reported, no failure. */
const absentWays = [];
let next = 0;
async function worker() {
  for (let i = next++; i < windows.length; i = next++) {
    const ctx = windows[i];
    const t = Date.now();
    try {
      const r = await runWindow(server.url, ctx);
      all.push(...r.shots);
      skipped.push(...r.skipped);
      pageErrors.push(...r.errors);
      lostWays.push(...r.lost);
      absentWays.push(...r.absent);
      console.log(
        `matrix: ${ctx.size} ${ctx.pointer} ${ctx.mode}: ${r.shots.length} shots, ${r.skipped.length} not reached, ${r.absent.length} absent as expected, ${r.errors.length} page errors, ${Math.round((Date.now() - t) / 1000)} s`,
      );
      for (const l of r.lost) console.log(`matrix: LOST ${l}`);
      for (const l of r.absent) console.log(`matrix: absent as expected: ${l}`);
    } catch (e) {
      skipped.push(`${ctx.size}__${ctx.pointer}__${ctx.mode}: ${String(e.message ?? e).split("\n")[0]}`);
      console.log(`matrix: ${ctx.size} ${ctx.pointer} ${ctx.mode}: failed: ${e.message}`);
    }
  }
}
try {
  await Promise.all(Array.from({ length: Math.min(jobs, windows.length) }, worker));
} finally {
  server.stop();
}
all.sort();
const seconds = (Date.now() - started) / 1000;
/** This run as a baseline's take or a report's run: when, of what tree and page, which windows and screens. */
const take = {
  taken: new Date(started).toISOString(),
  ...tree(),
  page: opt("--url") ?? "the dev server of this tree",
  widths,
  modes,
  pointers,
  density,
  only: only ? [...only] : null,
  states: statesOnly ? [...statesOnly] : null,
  shots: all.length,
  notReached: skipped.length,
  absentAsExpected: absentWays.length,
  pageErrors: pageErrors.length,
  lost: lostWays,
  seconds: Math.round(seconds),
};
const TAKES = join(baseDir, "baseline.json");
if (baselineMode) {
  // a baseline of every screen in every window keeps no shot from an earlier take
  const whole =
    !only &&
    !skip &&
    !statesOnly &&
    widths.length === Object.keys(SIZES).length &&
    modes.length === 2 &&
    pointers.length === 2;
  if (whole) {
    const keep = new Set(all.flatMap((n) => [`${n}.png`, `${n}.json`]));
    keep.add("baseline.json");
    for (const f of readdirSync(baseDir)) if (!keep.has(f) && /\.(png|json)$/.test(f)) rmSync(join(baseDir, f));
  }
  const takes = !whole && existsSync(TAKES) ? JSON.parse(readFileSync(TAKES, "utf8")).takes : [];
  // the take with each state it did not reach and why, as a compare's report says them: a state a baseline missed
  // names itself and its window there, not a count alone
  writeFileSync(TAKES, JSON.stringify({ takes: [...takes, { ...take, notReached: skipped }] }, null, 2) + "\n");
  contactSheets(baseDir, "");
  checksPages(baseDir, "");
  writeFileSync(join(baseDir, "skipped.txt"), skipped.join("\n") + "\n");
  writeFileSync(join(baseDir, "absent.txt"), absentWays.join("\n") + "\n");
  writeFileSync(join(baseDir, "errors.txt"), pageErrors.join("\n") + "\n");
  console.log(
    `matrix: the baseline: ${all.length} shots in ${baseDir}, ${skipped.length} not reached, ${absentWays.length} absent as expected, ${pageErrors.length} page errors, ${lostWays.length} ways lost, ${Math.round(seconds)} s`,
  );
  process.exit(lostWays.length > 0 ? 1 : 0);
}
const results = all.map(compare);
// a baseline shot of these windows that this run did not take (a state no longer reached) is a difference too, where
// the run took every screen and state
if (!only && !skip && !statesOnly) {
  for (const f of readdirSync(baseDir)) {
    if (!f.endsWith(".png")) continue;
    const n = f.slice(0, -4);
    const [, size, pointer, mode] = n.split("__");
    const inRun = widths.includes(size) && pointers.includes(pointer) && modes.includes(mode);
    if (inRun && !all.includes(n)) results.push({ name: n, status: "missing" });
  }
}
report(results, skipped, seconds, take, existsSync(TAKES) ? JSON.parse(readFileSync(TAKES, "utf8")).takes : []);
contactSheets(runDir, "shots/");
checksPages(runDir, "shots/");
writeFileSync(join(runDir, "errors.txt"), pageErrors.join("\n") + "\n");
const differs = results.filter((r) => r.status !== "same");
console.log(
  `matrix: ${results.length} shots, ${differs.length} differ (${differs
    .slice(0, 12)
    .map((r) => `${r.name} ${r.status}${r.pixels ? ` ${r.pixels} px` : ""}`)
    .join(
      "; ",
    )}${differs.length > 12 ? "; …" : ""}); ${skipped.length} not reached; ${absentWays.length} absent as expected; ${pageErrors.length} page errors; ${lostWays.length} ways lost; ${Math.round(seconds)} s; ${join(runDir, "report.html")}`,
);
process.exit(differs.length > 0 || lostWays.length > 0 ? 1 : 0);
