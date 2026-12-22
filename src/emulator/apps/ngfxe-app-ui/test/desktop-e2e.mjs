// SPDX-License-Identifier: MPL-2.0
// The desktop app end to end: the shell (`ngfxe-desktop` with its `test-host` feature) started with WebView2's remote
// debugging, its page (the web app) driven over the DevTools Protocol with the web tier's helpers (./drive.mjs). What a
// person does outside the page is the test host's (the shell's `test_host` command, called from the page): dialogs
// answered by a script before the click that asks, *Open folder* noted, drags played as Tauri's drag-and-drop events,
// the window closed as a person closes it. Every wait is on the machine's own time or the screen's change, never the
// wall's alone: a loaded host runs the phone late.
//
//   node test/desktop-e2e.mjs --exe PATH --data DIR [--port P] [--a BUILD] [--b BUILD] [--steps N] [--shots DIR]
//        [--image FILE] [--cache DIR] [--picture FILE] [--wav FILE] [--out DIR] [--skin FILE] [--jar FILE]
//        [--jar2 FILE] [--folder DIR] [--images URL --good ID --part ID] [--installer FILE] [--d BUILD]
//        [--card-files PICTURE,TONE,APP,TEXT] TEST...
//
// `--data DIR` is the shell's (`data/`, `config/`, `dies/` and the web view's profile): a scratch folder whose `dies/`
// holds the die cache, so the person's phones are never touched. `--a` and `--b` name a family A build (an RH-20,
// default rh20-0408) and a family B build (an RM-37, default rm37-0310) among the cache's rows. One shell runs every
// TEST in turn, each printing a JSON line (with the page's "ngfxe:" warnings, `warnings`, and the drivers' notes,
// `notes`); then the window is closed and a summary printed; exit 0 when all passed. A skin picture not shown reports
// its way (`skinTrace`).
//
//   launcher Home lists the models and the cache's dies and says what the host can do; the top bar's Privacy shows the
//            desktop's own words in a small dialog, no card in the phone's view; a phone of A made, its scale changed
//            in Configure, started at that scale, stopped: Home again, its memory and configuration in its folder
//   window   (tools/browser/desktop-window.mjs) the title and the title bar's theme follow the page and are kept
//            (`window.toml`); the first size 1180 x 820, the least 640 x 560; the web view's own keys and menu kept
//            from it but for the editing keys, AltGr and a text field's menu
//   phone    (A, HLE) to the idle screen at full speed (--steps, 300 M), back to real time: keys change the screen; a
//            held key is the machine's until let go; the mouse and a finger hold their own keys; a finger 2 mm beside
//            the volume key presses it, the mouse there nothing; the host's sound; the stage and the status bar laid
//            out; the menu's sections; Save snapshot, Load the last snapshot, Screenshot (files in the phone's folder);
//            the palette; links out handed to the host's opener, the window staying on the app
//   dialogs  each host dialog through the page's own button, a script answering: the flash image picker (--image),
//            *Import phone instance…* (--cache), the camera picture (--picture) and microphone WAV (--wav), *Open
//            folder* (noted), Export phone (--out), a dialog given up, Load snapshot…
//   import-names  (--out DIR) Export phone's zip back in under any name, as in the web tier (`./import-names.mjs`)
//   export-image  (--out DIR) a model's page's Export flash image…, written where the save dialog is answered: A's
//            image one file, as kept, nothing beside it. With the 6230's die and its NAND in the cache (`--c`, default
//            rh12-v0550; a shell built with `tiku`): two files with one name, X.nor and X.nand, each as kept; both
//            picked by Choose a file… are one image with its NAND, and a phone of it starts and runs. A snapshot of
//            that phone: its flash image out and back the same way
//   skin     (--skin: the tiers' test package of four views) imported from the Skins page, chosen in the Look select, A
//            started on it (its picture a blob message from the core); the views' journeys (`viewsJourney`); the skin
//            removed, the phone back on its default skin with the notice
//   skin-editor-pen-polygon … skin-editor-frames  (--shots DIR) the skin editor's scenes (`./skin-editor-scenes.mjs`)
//            in the app's window under the mouse, each copy exported where the save dialog is answered; all but the
//            finger's and the demo core's
//   lost     (--skin) a channel message lost on its way, as Tauri's can be (the test host consumes the next picture):
//            the page's stream goes on past it, and the picture is asked for again and shown
//   fallback (--skin) the IPC's own protocol failing its first call (a script before the page's), so Tauri uses
//            postMessage and large byte messages come as arrays of numbers: the picture shown, the screen drawn and
//            changing, nothing lost or malformed
//   content  (--jar) A at the idle screen, *Install content…* with the JAR: installed over the emulated cable by the PC
//            module, run from Menu › Games
//   drag     (--jar2, --folder) files dragged over the window: the overlay says what a drop would do and goes when they
//            leave. The game installs on the running phone. On Home the folder goes to the phone instances. On a
//            model's page a package file dragged in is offered for its build, never taken as a flash image
//   images   (--images URL --good ID --part ID) a new app's registry off; a registry added from *Settings ›
//            Registries…* (kept in `registries.toml`); the banner's Enable turns ngfxe's on; an image of the
//            registry's index and one of its part fetched into the die cache by their Start; shot in both themes
//            (--shots)
//   build    (--installer: A's installer, no product file) a model's own-firmware build from the installer alone,
//            identical to the image the build pins for that (`<build>-bare`), started to the idle screen; its variants
//            listed first (`variants`)
//   dsp      both DSP modes on A and B: the choice in the configuration (kept in `dsp.toml`), the title naming no DSP,
//            the screen drawn, a key, the host's sound
//   sounds   (A in LLE, keeping its sounds) a call rung and ended: its sound listed in Status; Save… asks the save
//            dialog (its name proposed, the Downloads folder first), the copy where it was answered (the folder's
//            bytes) and the line saying the folder and the name
//   pop-port (A) the car kit plugged in by the Configuration while the phone runs (its icon), kept across a stop and a
//            start, then pulled out
//   links    (A) FBUS and IrDA ports: a PC tool's TCP client reaches FBUS (the version request ACKed), an IrDA client
//            connects
//   media    (A, camera and microphone asked for when used) nothing asked at power-up; the viewfinder shows the app's
//            own prompt (Allow, Test card); with OBS Virtual Camera (listed first: never a person's own camera), Allow
//            makes it live until a few seconds after the red key and live again with no prompt; else the test card.
//            `--shots DIR` keeps each state's page
//   card-content  (--card-files, --shots DIR; a 7610's, a 6600's or a 6230's die in the cache, `--d`, default
//            rh51-v4.0421.4; a shell built with `wd2`, or `tiku`) Phone content of a phone with a memory card, as in the
//            web tier (`./card-content.mjs`), its files picked in the host's dialog
//   close    (A, last: it ends the shell) the window's close button while the phone runs: Stop's dialog (four choices),
//            Cancel keeps it running; closed again and Stop: the phone stops, the window closes and the shell exits,
//            the clock written
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";

import { attachPage, sleep, startWebView, until } from "../../../../../tools/browser/cdp.mjs";
import { windowChecks } from "../../../../../tools/browser/desktop-window.mjs";
import { pngPixels } from "../../../../../tools/browser/png.mjs";
import { colourShare, exportCard, linkOn } from "./drive.mjs";
import { cardContentWalk } from "./card-content.mjs";
import { deletePhone } from "./import-names.mjs";
import { DEMO_SCENES, EDITOR_SCENES, TOUCH_SCENES } from "./skin-editor-scenes.mjs";
import { press, skinLibrary } from "./skin-library.mjs";
import { fbusFrame, freePort, tcpClient } from "./links.mjs";
import {
  answerStop,
  choose,
  click,
  clickImage,
  clickSettled,
  configure,
  create,
  driveNotes,
  makePhone,
  menuAway,
  mouseAndFinger,
  mouseAndFingerBeside,
  menuSection,
  modelView,
  phoneMenu,
  saveConfig,
  setOption,
  showPhone,
  stopDialog,
  stopJudged,
  toHome,
  toModel,
  toReadyMade,
  guestMs,
  guestWait,
  imported,
  isDown,
  key,
  KEYS,
  overlayWords,
  pressPhone,
  removedSkin,
  restoredIn,
  runFor,
  screen,
  settledCentre,
  state,
  stageAlone,
  stageFacts,
  stateWhen,
  transferEnd,
  uncovered,
  viewsJourney,
  withoutNetwork,
  zipNames,
} from "./drive.mjs";

const args = process.argv.slice(2);
const opt = (name, dflt = null) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 ? args[i + 1] : dflt;
};
/** The flags that take no value. */
const FLAGS = ["--trace"];
const tests = args.filter(
  (a, i) => !a.startsWith("--") && !(i > 0 && args[i - 1].startsWith("--") && !FLAGS.includes(args[i - 1])),
);
const exe = opt("exe");
const data = opt("data");
if (!exe || !data || tests.length === 0) {
  console.error("usage: node test/desktop-e2e.mjs --exe PATH --data DIR [--port P] [--a BUILD] [--b BUILD] TEST...");
  process.exit(2);
}
const port = Number(opt("port", "9444"));
const buildA = opt("a", "rh20-0408");
const buildB = opt("b", "rm37-0310");
const steps = Number(opt("steps", "300000000"));
const origin = "http://tauri.localhost";
/** `--trace`: each step on stderr as it starts (and the shell's own stderr). */
const trace = args.includes("--trace");
const t00 = Date.now();
/** A step's start, on stderr with `--trace`. */
function step(what) {
  if (trace)
    process.stderr.write(`[${((Date.now() - t00) / 1000).toFixed(1)} s] ${what}
`);
}

/** The machine time a check waits for at most (the wall's is far larger): a phone that runs this long without showing
 *  what was asked for failed; one that does not run at all is a host too busy, waited for. */
const GUEST_MS = 20000;
/** The most wall time any one wait takes, for a host that runs nothing at all. */
const WALL_MS = 600000;

// --- the shell ------------------------------------------------------------------------------------------------------

/** The shell, its WebView2 listening for DevTools on `port`; `more`: its command line after `--data DIR`. */
function startShell(more = []) {
  return startWebView(exe, ["--data", data, ...more], {
    port,
    echo: trace ? (d) => process.stderr.write(`shell: ${d}`) : null,
  });
}

/** The page's DevTools session (the shell's one window), as drive.mjs's helpers take a page. */
function attach() {
  return attachPage(port, origin);
}

/** Home, its phones and firmware images identified, no phone running. */
async function launcher(p) {
  let last = null;
  return until(
    async () => {
      const s = await state(p).catch(() => null);
      last = s;
      // Home (where a stopped phone leaves the page), or a model's page (where a phone made does)
      return s &&
        s.phase === "ready" &&
        !s.model.scanning &&
        !s.phone.open &&
        (s.route === "home" || s.route === "model")
        ? s
        : null;
    },
    180000,
    "Home, its phones and images identified",
  ).catch((e) => {
    const said = last
      ? {
          phase: last.phase,
          route: last.route,
          scanning: last.model.scanning,
          phone: last.phone.state ?? null,
          message: last.message,
        }
      : null;
    throw new Error(`${e.message} (the page: ${JSON.stringify(said)})`);
  });
}

/** The page ready for input, waited for before the first scene: shown and painted (its first contentful paint), and a
 *  pointer move seen by its document, so the DevTools' mouse events reach the page. Returns, for the summary, the first
 *  paint's time and the page's clock then, whether the page has the focus, the point moved over, the moves until one
 *  was seen, and how long it all took. */
async function inputReady(p) {
  const t0 = Date.now();
  const painted = await until(
    () =>
      p.eval(`(() => {
        const fcp = performance.getEntriesByType("paint").find((e) => e.name === "first-contentful-paint");
        return fcp && document.visibilityState === "visible"
          ? { fcp_ms: Math.round(fcp.startTime), at_ms: Math.round(performance.now()) }
          : null;
      })()`),
    60000,
    "the page shown and painted",
  );
  // a point with nothing to press under it: a move there hovers no control, opens no tooltip
  const at = await p.eval(`(() => {
    const quiet = (x, y) => {
      const e = document.elementFromPoint(x, y);
      return !!e && !e.closest("button, a, input, select, textarea, [tabindex], [role='button'], [role='menuitem'], [role='tab'], [role='switch'], [role='link']");
    };
    const points = [[innerWidth / 2, innerHeight - 4], [4, innerHeight / 2], [innerWidth - 4, innerHeight / 2]];
    const p = points.find(([x, y]) => quiet(x, y)) ?? points[0];
    return { x: Math.round(p[0]), y: Math.round(p[1]) };
  })()`);
  await p.eval(
    `window.__moves = 0; addEventListener("pointermove", () => { window.__moves++; }, { capture: true, passive: true }); true`,
  );
  let moves = 0;
  await until(
    async () => {
      moves++;
      await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x + (moves % 2), y: at.y });
      return (await p.eval("window.__moves")) > 0 || null;
    },
    60000,
    "a pointer's move seen by the page",
  );
  return { ...painted, focus: await p.eval("document.hasFocus()"), at, moves, ms: Date.now() - t0 };
}

/** A build's firmware image among the die cache's (its key holds the build's id). */
function imageOf(s, build) {
  const i = s.firmwareImages.find((x) => x.why === null && x.key.includes(build));
  if (!i) throw new Error(`no image of ${build} among ${JSON.stringify(s.firmwareImages.map((x) => x.key))}`);
  return i;
}

/** The phone of a build (named after it), made from its flash image on its model's page the first time. */
async function phoneOf(p, build) {
  const s = await launcher(p);
  const have = s.phones.find((x) => x.name === build);
  if (have) return have;
  const made = await makePhone(p, imageOf(s, build), build);
  await launcher(p);
  return made;
}

// --- waits on the machine ------------------------------------------------------------------------------------------

/** Waits until `f(state)` holds, for at most `guest` ms of machine time (a phone that ran that long without it failed),
 *  however long the wall takes while the host is too busy to run the phone (up to `WALL_MS`). */
async function untilGuest(p, f, what, guest = GUEST_MS, look = null) {
  const start = await guestMs(p);
  const t0 = Date.now();
  const end = t0 + WALL_MS;
  // with `look`: each poll that read otherwise than the one before ([wall ms, machine ms, what `look` read]), reported
  // with a failure along with the log's last lines
  const seen = [];
  const said = (s) => {
    if (!look) return "";
    const tail = (s?.log ?? []).slice(-6).map((l) => String(l).slice(0, 100));
    return ` (from the machine's ${start} ms: ${JSON.stringify(seen.slice(0, 4))}${seen.length > 8 ? ` … ${seen.length - 8} more … ` : ""}${JSON.stringify(seen.slice(Math.max(4, seen.length - 4)))}; the log's last lines: ${JSON.stringify(tail)})`;
  };
  for (;;) {
    const s = await state(p);
    if (s && f(s)) return s;
    if (look && s) {
      const now = look(s);
      const last = seen.at(-1);
      if (!last || JSON.stringify(last[2]) !== JSON.stringify(now)) seen.push([Date.now() - t0, s.phone.guest_ms, now]);
    }
    const ran = (s?.phone.guest_ms ?? start) - start;
    if (ran > guest) throw new Error(`${what}: not within ${guest} ms of the machine's time${said(s)}`);
    if (Date.now() > end)
      throw new Error(`${what}: the machine ran ${ran} ms of its time in ${WALL_MS / 1000} s${said(s)}`);
    await sleep(100);
  }
}

/** Polls the screen until it differs from `before`, within `guest` ms of the machine's time. */
async function waitScreen(p, before, what, guest = GUEST_MS) {
  const start = await guestMs(p);
  const end = Date.now() + WALL_MS;
  for (;;) {
    const now = await screen(p);
    if (now !== before) return now;
    const ran = (await guestMs(p)) - start;
    if (ran > guest) throw new Error(`${what}: the screen did not change within ${guest} ms of the machine's time`);
    if (Date.now() > end) throw new Error(`${what}: the machine ran ${ran} ms of its time in ${WALL_MS / 1000} s`);
    await sleep(150);
  }
}

/** Ctrl+M, the window's full-speed switch. */
async function fullSpeed(p) {
  const ctrl = { code: "ControlLeft", key: "Control", windowsVirtualKeyCode: 17 };
  const m = { code: "KeyM", key: "m", windowsVirtualKeyCode: 77 };
  await key(p, ctrl, true, 2);
  await key(p, m, true, 2);
  await key(p, m, false, 2);
  await key(p, ctrl, false);
}

/** The phone at full speed to step `n`, then at real time again. */
async function runTo(p, n) {
  await fullSpeed(p);
  await stateWhen(p, (s) => s.phone.fast, 30000, "full speed");
  await stateWhen(p, (s) => s.phone.steps >= n, WALL_MS, `step ${n}`);
  await fullSpeed(p);
  return stateWhen(p, (s) => !s.phone.fast, 30000, "real time again");
}

/** Starts phone `name` with its card's Start (clicked once it stands still with no toast over it, and again if no phone
 *  opened: a click on a grid still laying itself out can miss) and waits until it runs. A toast held under a pointer
 *  left on Home's last row stays until the pointer leaves, so the pointer is moved off first. */
async function powerOnRow(p, name) {
  await showPhone(p, name);
  for (let i = 0; i < 3; i++) {
    await uncovered(p, `Start ${name}`, "the row's Start");
    await clickSettled(p, "button", `Start ${name}`);
    const opened = await stateWhen(
      p,
      (s) => s.phone.open || s.dialog === "kept" || s.waiting !== null,
      15000,
      "a phone opening",
    )
      .then(() => true)
      .catch(() => false);
    if (opened) break;
    step("Start again: no phone opened");
  }
  return until(
    async () => {
      const s = await state(p);
      if (s?.dialog === "kept") await clickSettled(p, '[role="alertdialog"] button', "Keep it and start");
      if (s?.phone.open && s.phone.state.startsWith("failed")) throw new Error(`the phone failed: ${s.phone.state}`);
      return s?.phone.open && s.phone.state === "running" && s.phone.steps > 0 ? s : null;
    },
    WALL_MS,
    "the phone running",
  );
}

/** Stops the running phone with the phone view's way Home, which asks as Stop asks (clicked once it stands still: a
 *  closing overlay may still cover it); Home again. */
async function closePhone(p) {
  await clickSettled(p, "[data-top-bar] [data-way-home]", "All phones");
  // Stop asks first: stopped at once
  await answerStop(p, "Stop").catch(() => null);
  const closing = await stateWhen(p, (s) => !s.phone.open || s.closing, 10000, "the phone stopping").catch(() => null);
  if (!closing) {
    await clickSettled(p, "[data-top-bar] [data-way-home]", "All phones");
    await answerStop(p, "Stop").catch(() => null);
  }
  return launcher(p);
}

/** How many colours the screen shows (the LCD's box as the web view composites it). */
async function colours(p) {
  const png = Buffer.from(await screen(p), "base64");
  const { px } = pngPixels(png);
  const seen = new Set();
  for (let i = 0; i < px.length && seen.size < 64; i += 4) seen.add((px[i] << 16) | (px[i + 1] << 8) | px[i + 2]);
  return seen.size;
}

/** A key held until the machine names it down, let go until it names it up — each within the machine's time. */
async function keyHeld(p, k, name) {
  await key(p, k, true);
  const down = await untilGuest(p, (s) => isDown(s, name), `the key ${name} down`).then(
    () => true,
    () => false,
  );
  await key(p, k, false);
  const up = await untilGuest(p, (s) => !isDown(s, name), `the key ${name} up`).then(
    () => true,
    () => false,
  );
  return { down, up };
}

/** The host's sound: its device's rate, and samples produced over a second of the machine's time. */
async function sound(p) {
  const a = (await state(p)).core?.stats?.driver?.audio ?? {};
  await guestWait(p, await guestMs(p), 1500);
  const b = (await state(p)).core?.stats?.driver?.audio ?? {};
  return { device_rate: b.device_rate ?? 0, produced: (b.produced ?? 0) - (a.produced ?? 0), fill: b.fill ?? 0 };
}

/** A menu's item chosen: the menu bar's `menu`, then its item holding `item`. */
async function menu(p, name, item) {
  await click(p, '[role="menuitem"]', name);
  await clickSettled(p, '[role="menuitem"]', item);
}

/** The file `to` as `act` has the app write it (a click whose save dialog is answered with `to`): what an earlier act or
 *  another run left at `to`, and at `beside`, is taken away first, and the file counts once two looks in a row find it
 *  with the same size. */
async function written(to, act, ms = 60000, beside = []) {
  for (const f of [to, ...beside]) rmSync(f, { force: true });
  await act();
  let size = 0;
  await until(
    () => {
      const now = statSync(to, { throwIfNoEntry: false })?.size ?? 0;
      const same = now > 0 && now === size;
      size = now;
      return same;
    },
    ms,
    `${basename(to)} written`,
  );
}

/** The skin editor scenes' host (`skin-editor-scenes.mjs`'s `host`): a package's export from the Skins page, and a
 *  file the editor saves, each written where the save dialog is answered, in the run's folder `folder`, and its bytes
 *  read back. */
function desktopExports(p, folder) {
  const out = join(opt("out") ?? process.env.NGFXE_TEST_TMP ?? tmpdir(), folder);
  mkdirSync(out, { recursive: true });
  return {
    exportOf: async (id) => {
      const to = join(out, `${id}.ngfxe-skin`);
      await p.host({ answer: [[to]] });
      await written(to, () => press(p, `[data-skin-package="${id}"] button`, "Export"));
      return readFileSync(to);
    },
    // a file `act` saves where the save dialog is answered, and what that dialog proposed
    savedAs: async (suffix, act) => {
      const to = join(out, `saved${suffix}`);
      await p.host({ answer: [[to]] });
      await written(to, act);
      return { bytes: readFileSync(to), to, asked: (await p.host({})).asked };
    },
  };
}

/** A phone folder's snapshots and screenshots, wherever under the folder they are kept. A file renamed between the
 *  listing and the look (its `.tmp` made the file) is passed over: the next look finds it. */
function filesUnder(dir, suffix) {
  const out = [];
  const walk = (d, depth) => {
    let names;
    try {
      names = readdirSync(d);
    } catch {
      return;
    }
    for (const n of names) {
      const f = join(d, n);
      const st = statSync(f, { throwIfNoEntry: false });
      if (st === undefined) continue;
      if (st.isDirectory()) {
        if (depth < 3) walk(f, depth + 1);
      } else if (n.endsWith(suffix)) out.push(f);
    }
  };
  walk(dir, 0);
  return out.sort();
}

// --- the tests -----------------------------------------------------------------------------------------------------

/** What the desktop's host can do (ngfxe-app-proto's `Capability::DESKTOP`, `@ngfxe/core`'s `DESKTOP_CAPABILITIES`). */
const DESKTOP = [
  "host_audio",
  "host_files",
  "export",
  "premade",
  "content",
  "host_links",
  "host_dialogs",
  "host_capture",
  "host_dsp",
  "image_server",
  "tcp_links",
  "internet",
  "relay",
  "build_images",
];

/** What the page does with its menus and the keyboard's focus (`WATCH_MENUS`), recorded from then on: a menu drawn,
 *  closing, gone; presses, clicks, keys; the focus and who moved it (`focus()`'s caller); a row's menu button replaced;
 *  the window's size and focus. A scene that loses a menu says how (`menuLog`). */
const WATCH_MENUS = `(() => {
  if (window.__menuLog) return;
  const t0 = performance.now();
  const log = (window.__menuLog = []);
  const note = (s) => { log.push(Math.round(performance.now() - t0) + " " + s); if (log.length > 150) log.shift(); };
  const name = (e) => (e && e.getAttribute ? (e.getAttribute("data-slot") ?? e.getAttribute("aria-label") ?? e.tagName) + " " + (e.textContent ?? "").trim().slice(0, 16) : String(e));
  let state = null;
  let row = document.querySelector("button[aria-label^='Actions for']");
  new MutationObserver(() => {
    const m = document.querySelector('[role="menu"]');
    const now = m ? (m.getAttribute("data-state") ?? "drawn") : null;
    if (now !== state) { state = now; note("menu " + now); }
    if (row && !row.isConnected) { note("a row's menu button replaced"); row = document.querySelector("button[aria-label^='Actions for']"); }
  }).observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ["data-state"] });
  for (const ev of ["pointerdown", "pointerup", "click", "focusin", "focusout", "keydown"]) addEventListener(ev, (e) => note(ev + " " + name(e.target)), true);
  addEventListener("resize", () => note("resize " + innerWidth + "x" + innerHeight));
  addEventListener("blur", () => note("window blur"));
  addEventListener("focus", () => note("window focus"));
  const own = HTMLElement.prototype.focus;
  HTMLElement.prototype.focus = function (...a) {
    const lines = (new Error().stack ?? "").split(String.fromCharCode(10)).slice(2, 6);
    note("focus() " + name(this) + " <- " + lines.map((l) => l.trim().replace(new RegExp("[(]?https?://[^/]+/"), "").replace(new RegExp("[?][^:]*"), "")).join(" | "));
    return own.apply(this, a);
  };
  note("watching");
})()`;

/** The page's record since `WATCH_MENUS` and how it stands for input now (its focus, visibility, first contentful
 *  paint, the pointer moves seen since `inputReady`), or "?" where it cannot be read. */
async function menuLog(p) {
  return p
    .eval(
      `JSON.stringify(window.__menuLog ?? null) + " " + JSON.stringify({ focus: document.hasFocus(), visible: document.visibilityState, fcp_ms: Math.round(performance.getEntriesByType("paint").find((e) => e.name === "first-contentful-paint")?.startTime ?? -1), moves: window.__moves ?? null })`,
    )
    .catch(() => "?");
}

async function test_launcher(p) {
  const s = await launcher(p);
  await p.eval(WATCH_MENUS);
  try {
    return await launcherFrom(p, s);
  } catch (e) {
    throw new Error(`${e instanceof Error ? e.message : String(e)} :: ${await menuLog(p)}`, { cause: e });
  }
}

/** The launcher scene from Home (`s`: the page's state there). */
async function launcherFrom(p, s) {
  imageOf(s, buildA);
  imageOf(s, buildB);
  // no privacy notice on the desktop app's Home; its top bar's Privacy (beside Guide) says its own words
  const privacy = await desktopPrivacy(p);
  const a = await phoneOf(p, buildA);
  await configure(p, a.name);
  await choose(p, "scale", "3");
  // what the sheet holds of the choice as Save is pressed: its select, and the page's draft it saves
  const chosen = await p.eval(
    `({ select: document.querySelector('select[name="scale"]')?.value ?? null, draft: window.__ngfxe.state().draft?.scale ?? null })`,
  );
  // from Save until the phone runs, at each frame that read otherwise than the one before: its ms, the draft's scale,
  // the row chosen, the running phone's scale
  await p.eval(`(() => {
    const rec = (window.__cfgRec = []);
    const tick = () => {
      const s = window.__ngfxe.state();
      const r = [Math.round(performance.now()), s.draft?.scale ?? null, s.model?.selected ?? null, s.phone?.scale ?? null];
      const last = rec.at(-1);
      if (!last || last.slice(1).join() !== r.slice(1).join()) rec.push(r);
      if (rec.length < 100 && !window.__cfgStop) requestAnimationFrame(tick);
    };
    tick();
    return true;
  })()`);
  await saveConfig(p);
  const on = await powerOnRow(p, a.name);
  chosen.went = await p.eval("(window.__cfgStop = true, window.__cfgRec)");
  // how the page's Saves ended (its diagnosis: the core's listing carried the options, or what came first)
  chosen.saves = await p.eval("window.__ngfxe.state().diag?.saves ?? null");
  const running = { scale: on.phone.scale, fit: on.phone.fit, folder: on.phone.folder };
  // … nor a card in the phone's view
  const card = await p.eval(`!!document.querySelector("[data-privacy-card]")`);
  await guestWait(p, await guestMs(p), 500);
  // the desktop keeps no moment to go on from (the Android app does)
  running.moment = existsSync(join(running.folder, "resume"));
  await closePhone(p);
  // the library listed again once the keeper wrote the phone's files: the phone with its memory
  const back = await stateWhen(
    p,
    (x) => x.phones.some((ph) => ph.key === a.key && ph.memory),
    60000,
    "the phone with its memory",
  ).catch(() => state(p));
  const kept = back.phones.find((ph) => ph.key === a.key);
  const options = join(running.folder, "options.toml");
  const text = existsSync(options) ? readFileSync(options, "utf8") : "";
  const ok =
    DESKTOP.every((c) => s.capabilities.includes(c)) &&
    !s.capabilities.includes("import") &&
    running.scale === 3 &&
    !running.fit &&
    !running.moment &&
    kept?.memory === true &&
    /scale\s*=\s*3/.test(text) &&
    privacy.ok &&
    !card;
  return {
    ok,
    privacy: { ...privacy, card },
    chosen,
    ...(ok ? {} : { menus: await menuLog(p) }),
    images: s.firmwareImages.length,
    capabilities: s.capabilities,
    running,
    phone: kept ? { name: kept.name, memory: kept.memory } : null,
    options: text.split(/\r?\n/).filter((l) => /scale/.test(l)),
  };
}

/** The desktop app's privacy on Home: no notice; the top bar's links, Guide, Privacy, Credits and *Try other
 *  projects* (each its words alone, no sign), Privacy opening the desktop's own words in a small dialog (no parts under
 *  headings, nothing of a browser or a gateway), Escape closing it. */
async function desktopPrivacy(p) {
  const notice = await p.eval(`!!document.querySelector("[data-privacy]")`);
  const links = await p.eval(
    `[...document.querySelectorAll("header [data-project-link]")].map((x) => [x.dataset.projectLink, x.textContent, !!x.querySelector("svg")])`,
  );
  await click(p, 'header [data-project-link="privacy"]', "");
  const dialog = await until(
    () =>
      p.eval(
        `(() => { const d = document.querySelector("[data-privacy-dialog]"); return d ? { place: d.dataset.privacyDialog, text: d.textContent, headings: d.querySelectorAll("h3").length } : null; })()`,
      ),
    15000,
    "Privacy's dialog",
  );
  await key(p, { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 }, true);
  await key(p, { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 }, false);
  await until(
    async () => !(await p.eval(`!!document.querySelector("[data-privacy-dialog]")`)),
    5000,
    "Privacy's dialog closed",
  );
  return {
    ok:
      !notice &&
      JSON.stringify(links) ===
        JSON.stringify([
          ["guide", "Guide", false],
          ["privacy", "Privacy", false],
          ["credits", "Credits", false],
          ["emulators", "Try other projects", false],
        ]) &&
      dialog.place === "desktop" &&
      dialog.text.includes("ngfxe runs on this computer") &&
      dialog.text.includes("the phone's internet uses your own connection") &&
      !/gateway|browser/.test(dialog.text) &&
      dialog.headings === 0,
    notice,
    links,
    dialog,
  };
}

/** The window as a program's own: the module's head's `window`. */
async function test_window(p) {
  await launcher(p);
  return windowChecks(p, { program: "ngfxe", size: [1180, 820], least: [640, 560] });
}

/** A link out of the page (`phone`'s): the credits opened (from the palette, `palette`) and a credit's page clicked are
 *  handed to the host's opener, the window staying on the app's page; the same for the page sent to a web page itself;
 *  nothing for a file. */
async function linksOut(p, palette) {
  const link = '[role="dialog"] a[target="_blank"]';
  await p.host({});
  await palette("Credits");
  await until(() => p.eval(`!!document.querySelector('${link}')`), 10000, "the credits' links");
  const href = await p.eval(`document.querySelector('${link}').href`);
  const handed = async (what) =>
    until(
      async () => {
        const o = (await p.host({})).outside;
        return o.length > 0 ? o : null;
      },
      10000,
      what,
    ).catch(() => []);
  await clickSettled(p, link, "");
  const credit = await handed("the credit's page handed to the browser");
  const here = [await p.eval(`location.origin`)];
  await key(p, { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 }, true);
  await key(p, { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 }, false);
  await until(() => p.eval(`!document.querySelector('${link}')`), 10000, "the credits closed");
  const web = "https://example.org/ngfxe-outside";
  await p.eval(`location.href = ${JSON.stringify(web)}; true`);
  const page = await handed("the page on the web handed to the browser");
  here.push(await p.eval(`location.origin`));
  await p.eval(`location.href = "file:///C:/"; true`);
  await sleep(1500);
  const file = (await p.host({})).outside;
  here.push(await p.eval(`location.origin`));
  return {
    credit: { href, handed: credit },
    page,
    file,
    here,
    ok:
      href.startsWith("http") &&
      credit.length === 1 &&
      credit[0] === href &&
      page.length === 1 &&
      page[0] === web &&
      file.length === 0 &&
      here.every((o) => o === origin),
  };
}

async function test_phone(p) {
  const a = await phoneOf(p, buildA);
  await powerOnRow(p, a.name);
  const idle = await runTo(p, steps);
  const folder = idle.phone.folder;
  await guestWait(p, await guestMs(p), 1500);
  const drawn = await colours(p);
  // the left soft key opens the menu, the red key brings the idle screen back: the screen changes each time
  const before = await screen(p);
  await pressPhone(p, "lsk");
  const menuShown = await waitScreen(p, before, "the menu after the left soft key").then(
    () => true,
    () => false,
  );
  const inMenu = await screen(p);
  await pressPhone(p, "end");
  const idleAgain = await waitScreen(p, inMenu, "the idle screen after the red key").then(
    () => true,
    () => false,
  );
  const five = await keyHeld(p, { code: "Digit5", key: "5", text: "5", windowsVirtualKeyCode: 53 }, "5");
  // two pointers at once, the mouse on the 2 and a finger on the 9: each holds its own key, let go by its own release
  const twoPointers = await mouseAndFinger(p, "2", "9");
  // a finger beside the volume key presses it (its touch area reaches out beside the phone); the mouse there, nothing
  const beside = await mouseAndFingerBeside(p, "volup");
  // a miss is said here: the next key would only wait for a phone that is not the keyboard's
  if (!twoPointers.ok || !beside.ok) return { ok: false, two_pointers: twoPointers, finger_beside: beside };
  await pressPhone(p, "end");
  const heard = await sound(p);
  // the stage and status bar as the web view lays them out: the phone alone in the stage's middle, its status on the
  // window's one-line bar; the bar's network item opens the menu's Status section, the phone's box and scale unchanged
  await keep(p, "phone");
  const stageAt = await stageFacts(p);
  await click(p, "footer [data-net]", "");
  const barOpened = await until(
    () => p.eval(`document.querySelector('[data-menu="expanded"]')?.dataset.menuOpen === "status" ? "status" : null`),
    10000,
    "the menu's Status section from the status bar",
  ).catch(() => null);
  const stageAfter = await stageFacts(p);
  await keep(p, "phone-status-section");
  await menuAway(p);
  await p.eval(`document.querySelector("[data-phone-keys]").focus({ preventScroll: true })`);
  const stageOk =
    stageAlone(stageAt) &&
    stageAlone(stageAfter) &&
    stageAt.corner === 0 &&
    stageAt.bar.speed.length > 0 &&
    stageAt.bar.lamps.length === 2 &&
    barOpened === "status" &&
    JSON.stringify([stageAfter.phone, stageAfter.scale]) === JSON.stringify([stageAt.phone, stageAt.scale]);
  // the menu's sections, each with its body, one shown at a time; then Actions again
  const sections = {};
  for (const id of ["config", "keyboard", "snapshots", "status", "logs", "actions"]) {
    await menuSection(p, id).catch(() => null);
    sections[id] = await until(
      () =>
        p.eval(`(() => {
          const open = [...document.querySelectorAll('[data-menu="expanded"] [data-section-body]')];
          if (open.length !== 1 || open[0].dataset.sectionBody !== ${JSON.stringify(id)}) return null;
          const text = open[0].innerText.trim();
          return text.length > 0 ? text.length : null;
        })()`),
      10000,
      `the menu's ${id} section`,
    ).catch(() => 0);
  }
  // the menu out of the way where it is a sheet, the keyboard back to the phone
  await menuAway(p);
  await p.eval(`document.querySelector("[data-phone-keys]").focus({ preventScroll: true })`);
  // Save snapshot: a file in the phone's folder; Load the last snapshot: the phone running on from it
  const snapsBefore = filesUnder(folder, ".snap");
  // the machine's time and step at the save and at the load, and the load's wall time, kept with the result
  const atSave = (await state(p)).phone;
  await menu(p, "Emulator", "Save snapshot");
  const snaps = await until(
    () => {
      const now = filesUnder(folder, ".snap").filter((f) => !snapsBefore.includes(f));
      return now.length > 0 ? now : null;
    },
    60000,
    "the snapshot in the phone's folder",
  );
  const beforeLoad = (await state(p)).phone;
  const atLoad = beforeLoad.steps;
  // the restore read in the phone's whole log (its folder's session.log) from its length when the load is asked: the
  // page's log keeps only its last 40 lines, which a busy trace outruns
  const whole = () => {
    try {
      return readFileSync(join(folder, "session.log"), "utf8");
    } catch {
      return "";
    }
  };
  const logFrom = whole().split(/\r?\n/).length - 1;
  const restored = () => restoredIn(whole(), logFrom);
  const loadedAt = Date.now();
  await menu(p, "Emulator", "Load the last snapshot");
  const clocks = (s) => ({
    saved: [atSave.guest_ms, atSave.steps],
    asked: [beforeLoad.guest_ms, beforeLoad.steps],
    now: [s?.phone.guest_ms ?? null, s?.phone.steps ?? null],
    wall_ms: Date.now() - loadedAt,
  });
  const loaded = await untilGuest(
    p,
    (s) => s.phone.state === "running" && restored() !== null,
    "the snapshot loaded",
    GUEST_MS,
    (s) => [s.phone.state, s.phone.steps, restored() !== null, s.log.length],
  ).then(
    (s) => ({ steps_at_load: atLoad, steps: s.phone.steps, restored: restored(), ...clocks(s) }),
    async (e) => {
      // what the whole log holds of the restore, and what the way to the core counted (given up, dropped, posted)
      const s = await state(p).catch(() => null);
      return { error: e.message, restored: restored(), transport: s?.core?.transport ?? null, ...clocks(s) };
    },
  );
  // Screenshot: a file in the folder
  const shotsBefore = filesUnder(folder, ".png");
  // on a loaded machine the menu's click may land before its item stands: with no file after a while, it is asked again
  let shot = null;
  for (let i = 0; i < 2 && shot === null; i++) {
    await menu(p, "Emulator", "Screenshot");
    shot = await until(
      () => filesUnder(folder, ".png").find((f) => !shotsBefore.includes(f)) ?? null,
      i === 0 ? 30000 : 60000,
      "the screenshot in the phone's folder",
    ).catch(() => null);
  }
  // the command palette: Ctrl+K, a command typed and run
  const palette = async (words) => {
    // a palette closing (its animation) is not one open
    await until(() => p.eval(`!document.querySelector('[cmdk-input]')`), 10000, "the palette closed");
    const ctrl = { code: "ControlLeft", key: "Control", windowsVirtualKeyCode: 17 };
    const k = { code: "KeyK", key: "k", windowsVirtualKeyCode: 75 };
    await key(p, ctrl, true, 2);
    await key(p, k, true, 2);
    await key(p, k, false, 2);
    await key(p, ctrl, false);
    await until(() => p.eval(`!!document.querySelector('[cmdk-input]')`), 10000, "the command palette");
    await p.send("Input.insertText", { text: words });
    // the command the words name, first among what the palette lists for them (Enter runs the first)
    const first = await until(
      () => p.eval(`document.querySelector('[cmdk-item]')?.textContent ?? null`),
      10000,
      `the palette's commands for "${words}"`,
    );
    if (!first.startsWith(words)) await click(p, "[cmdk-item]", words);
    else {
      await key(p, KEYS.enter, true);
      await key(p, KEYS.enter, false);
    }
    // gone (its closing animation over): the page is the phone's again
    await until(() => p.eval(`!document.querySelector('[cmdk-input]')`), 10000, "the palette closed");
    return first;
  };
  const listed = [await palette("Pause")];
  const paused = await stateWhen(p, (s) => s.phone.paused, 10000, "paused from the palette").then(
    () => true,
    () => false,
  );
  listed.push(await palette("Resume"));
  const resumed = await stateWhen(p, (s) => !s.phone.paused, 10000, "resumed from the palette").then(
    () => true,
    () => false,
  );
  const outside = await linksOut(p, palette);
  const r = {
    colours: drawn,
    menu: menuShown,
    idle_again: idleAgain,
    key5: five,
    two_pointers: twoPointers,
    finger_beside: beside,
    sound: heard,
    sections,
    snapshot: basename(snaps[0]),
    loaded,
    screenshot: shot ? basename(shot) : null,
    palette: { paused, resumed, first: listed },
    stage: { at: stageAt, window: await p.eval(`[innerWidth, innerHeight]`), opened: barOpened },
    outside,
  };
  r.ok =
    drawn > 1 &&
    menuShown &&
    idleAgain &&
    five.down &&
    five.up &&
    twoPointers.ok &&
    beside.ok &&
    heard.device_rate > 0 &&
    heard.produced > 0 &&
    Object.keys(sections).length === 6 &&
    Object.values(sections).every((n) => n > 0) &&
    loaded.error === undefined &&
    shot !== null &&
    paused &&
    resumed &&
    stageOk &&
    outside.ok;
  return r;
}

async function test_dialogs(p) {
  // the phone `phone` left running is closed first: the launcher's dialogs
  if ((await state(p)).phone.open) await closePhone(p);
  await launcher(p);
  const r = {};
  const asked = [];
  const opened = [];
  /** The host's dialog `title` asked by `act` (a click) and answered with `answer`; the test host confirms it was
   *  asked. */
  const dialog = async (answer, title, act) => {
    const k = asked.length;
    await p.host({ answer: [answer] });
    await act();
    return until(
      async () => {
        const x = await p.host({});
        asked.push(...x.asked);
        opened.push(...x.opened);
        return asked.slice(k).some((a) => a.title.startsWith(title)) ? true : null;
      },
      30000,
      `the dialog "${title}"`,
    );
  };
  // a model page's Choose a file… opens Import flash images: the image listed by its path
  const image = opt("image");
  if (image) {
    step("dialogs: Import flash images…");
    await toModel(p, imageOf(await launcher(p), buildA).product);
    // New from image's uploader
    await modelView(p, "image");
    await dialog([image], "Import flash images", () => clickSettled(p, "button", "Choose a file…"));
    r.image = await stateWhen(p, (x) => x.firmwareImages.some((i) => i.key === image), 60000, "the image listed").then(
      () => true,
      () => false,
    );
  }
  // Home's Import an instance…: a die cache's die listed
  const cache = opt("cache");
  if (cache) {
    step("dialogs: Import phone instance…");
    await toHome(p);
    // the import before shows its toast over Home's corner for a few seconds: *Import phone instance…* is clicked once
    // it has gone
    await until(
      async () => ((await p.eval(`!document.querySelector("[data-sonner-toast]")`)) ? true : null),
      15000,
      "the toasts gone",
    );
    await dialog([cache], "Import phone instance", () =>
      clickSettled(p, "button[data-import]", "Import phone instance…"),
    );
    const x = await stateWhen(
      p,
      (y) => !y.model.scanning && y.firmwareImages.some((i) => i.key.startsWith(cache)),
      120000,
      "the die cache's die listed",
    ).catch(() => null);
    r.cache = x
      ? { listed: x.firmwareImages.filter((i) => i.key.startsWith(cache)).map((i) => i.key), report: x.report }
      : null;
  }
  // A's phone with its memory (a phone folder to open and export: started a moment first, if need be)
  step("dialogs: the camera's picture, the microphone's WAV");
  const a = await phoneOf(p, buildA);
  if (!a.memory) {
    await powerOnRow(p, a.name);
    await guestWait(p, await guestMs(p), 500);
    await closePhone(p);
    await stateWhen(p, (x) => x.phones.some((ph) => ph.key === a.key && ph.memory), 60000, "A with its memory");
  }
  // the Configure sheet's camera picture and microphone WAV, taken by their paths (then the sheet left unsaved)
  await configure(p, a.name);
  const picture = opt("picture");
  if (picture) {
    // "Picture file" chosen with no picture yet asks the host's dialog at once; with one, its Choose… picks another
    const none = ((await state(p)).draft?.camera_file ?? "") === "";
    await dialog([picture], "Camera input: a picture file", async () => {
      await choose(p, "camera", "file");
      if (!none) await click(p, "button", "Choose…");
    });
    r.picture = await stateWhen(p, (x) => x.draft?.camera_file === picture, 30000, "the picture taken").then(
      () => true,
      () => state(p).then((x) => x.draft?.camera_file ?? null),
    );
    await choose(p, "camera", "pattern");
  }
  const wav = opt("wav");
  if (wav) {
    // "A WAV file" chosen asks the host's dialog at once
    await dialog([wav], "Microphone input: a WAV file", () => choose(p, "mic", "file"));
    r.wav = await stateWhen(p, (x) => x.draft?.mic_file === wav, 30000, "the WAV taken").then(
      () => true,
      () => state(p).then((x) => x.draft?.mic_file ?? null),
    );
    await choose(p, "mic", "silence");
  }
  await clickSettled(p, '[role="dialog"] button', "Cancel");
  await until(async () => !(await p.eval(`!!document.querySelector('[role="dialog"]')`)), 10000, "the sheet closed");
  // Open folder: noted by the tier's host, not opened
  step("dialogs: Open folder");
  await phoneMenu(p, a.name, "Open folder");
  await until(
    async () => {
      opened.push(...(await p.host({})).opened);
      return opened.length > 0 ? true : null;
    },
    30000,
    "the folder opened",
  ).catch(() => null);
  r.opened = opened.map((o) => basename(o));
  // Export phone: its zip where the save dialog said; then a save dialog given up: nothing written
  const out = opt("out");
  if (out) {
    step("dialogs: Export phone instance");
    mkdirSync(out, { recursive: true });
    const zip = join(out, "export.zip");
    const export_ = () => dialog([zip], "Export phone instance", () => exportCard(p, a.name));
    const saved = await written(zip, export_, 120000).then(
      () => true,
      () => false,
    );
    r.export = saved ? (zipNames(readFileSync(zip))?.map((e) => e.name) ?? null) : null;
    await dialog([], "Export phone instance", () => exportCard(p, a.name));
    await sleep(1500);
    r.given_up = readdirSync(out).length === 1;
  }
  // Load snapshot…: on the running phone, a snapshot of its own session (a snapshot loads into the session that took
  // it): saved, the phone run on, then the file picked, the phone back at the snapshot's step
  step("dialogs: Load snapshot…");
  const on = await powerOnRow(p, a.name);
  const folder = on.phone.folder;
  const snapsBefore = filesUnder(folder, ".snap");
  await guestWait(p, await guestMs(p), 1000);
  const savedAt = (await state(p)).phone;
  const at = savedAt.steps;
  await menu(p, "Emulator", "Save snapshot");
  const snap = await until(
    () => filesUnder(folder, ".snap").find((f) => !snapsBefore.includes(f)) ?? null,
    60000,
    "the snapshot in the phone's folder",
  );
  await guestWait(p, await guestMs(p), 3000);
  const aheadAt = (await state(p)).phone;
  const ahead = aheadAt.steps;
  const loadAskedAt = Date.now();
  await dialog([snap], "Load a snapshot", () => menu(p, "Emulator", "Load snapshot file…"));
  // the machine's time and step at the save, as the load was asked and now, and the load's wall time
  const fileClocks = (x) => ({
    saved: [savedAt.guest_ms, savedAt.steps],
    asked: [aheadAt.guest_ms, aheadAt.steps],
    now: [x?.phone.guest_ms ?? null, x?.phone.steps ?? null],
    wall_ms: Date.now() - loadAskedAt,
  });
  r.load = await untilGuest(
    p,
    (x) => x.phone.state === "running" && x.phone.steps < ahead,
    "the snapshot loaded",
    GUEST_MS,
    (x) => [x.phone.state, x.phone.steps < ahead, x.log.length],
  ).then(
    (x) => ({ saved_at: at, ahead, now: x.phone.steps, ...fileClocks(x) }),
    async (e) => ({ error: e.message, ...fileClocks(await state(p).catch(() => null)) }),
  );
  await closePhone(p);
  r.asked = asked.map((x) => `${x.title.split(":")[0]} (${x.pick})`);
  r.ok =
    (image ? r.image === true : true) &&
    (cache ? r.cache !== null && r.cache.listed.length > 0 : true) &&
    (picture ? r.picture === true : true) &&
    (wav ? r.wav === true : true) &&
    r.opened.length === 1 &&
    (out ? r.export !== null && r.export.some((n) => n.endsWith(".nor")) && r.given_up === true : true) &&
    r.load.error === undefined;
  return r;
}

/** A skin package imported from the Skins page (from Home's bar, or with `fromSheet` from the Configure sheet's Look
 *  row), the host's dialog answered with it; back to Home after. */
async function importSkin(p, skin, fromSheet = false) {
  await click(p, "button", fromSheet ? "Manage skins…" : "Skin editor");
  await p.host({ answer: [[skin]] });
  await click(p, "button", "Import…");
  await until(
    () => p.eval(`!!document.querySelector('[data-skin-package="e2e-skin"]')`),
    60000,
    "the package in the library",
  );
  await click(p, "button", "All phones");
}

async function test_skin(p) {
  const skin = opt("skin");
  if (!skin) return { ok: false, error: "skin needs --skin FILE (a .ngfxe-skin)" };
  const a = await phoneOf(p, buildA);
  await importSkin(p, skin);
  await configure(p, a.name);
  const listed = await until(
    () =>
      p.eval(`(() => {
        const o = [...document.querySelectorAll('select[name="look"] option')].map((o) => o.value);
        return o.includes("photo:e2e-skin/main") ? o : null;
      })()`),
    60000,
    "the installed skin in the Look select",
  );
  await choose(p, "look", "photo:e2e-skin/main");
  await saveConfig(p);
  const s = await powerOnRow(p, a.name);
  const img = await until(
    () =>
      p.eval(`(() => {
        const i = document.querySelector("[data-phone-keys] img");
        return i && i.complete && i.naturalWidth > 0
          ? { src: i.getAttribute("src").slice(0, 5), w: i.naturalWidth, h: i.naturalHeight }
          : null;
      })()`),
    60000,
    "the installed skin's picture loaded",
  ).catch(async (e) => {
    // what the page showed instead: the phone's pictures, the look and the skin its state names, what it said
    const seen = await p
      .eval(
        `JSON.stringify((() => {
          const box = document.querySelector("[data-phone-keys]");
          const imgs = [...(box?.querySelectorAll("img") ?? [])].map((i) => ({ src: (i.getAttribute("src") ?? "").slice(0, 40), complete: i.complete, w: i.naturalWidth }));
          const st = window.__ngfxe.state();
          return { imgs, keys: !!box, photo: st.phone?.photo ?? null, skin: st.phone?.skin ?? null, look: st.phone?.look ?? null, state: st.phone?.state ?? null, message: st.message };
        })())`,
      )
      .catch(() => "?");
    // and whether the page still hears the core: its machine time over 2 s, and the host's sending meanwhile
    const flow = JSON.stringify(await streamFlows(p).catch(() => "?"));
    // and the picture's way: asked by the page, received and answered by the core, arrived and shown
    const trace = JSON.stringify(await skinTrace(p).catch(() => "?"));
    throw new Error(`${e instanceof Error ? e.message : String(e)}: ${seen} ${flow} ${trace}`, { cause: e });
  });
  const keys = await p.eval(
    `[...document.querySelectorAll("[data-phone-keys] svg [data-key]")].map((k) => k.dataset.key)`,
  );
  // The views side by side, the View menu, the choice kept through a stop and a start
  const views = await viewsJourney(p, async () => {
    await closePhone(p);
    return powerOnRow(p, a.name);
  });
  await closePhone(p);
  await configure(p, a.name);
  await click(p, "button", "Delete skin");
  await clickSettled(p, '[role="alertdialog"] button', "Delete it");
  const gone = await until(
    () =>
      p.eval(
        `[...document.querySelectorAll('select[name="look"] option')].some((o) => o.value.startsWith("photo:e2e-skin/")) ? null : true`,
      ),
    60000,
    "the skin removed from the Look select",
  ).catch(() => false);
  await clickSettled(p, '[role="dialog"] button', "Cancel");
  // started again: its default skin, and the notice
  const removed = await removedSkin(p, () => powerOnRow(p, a.name));
  await closePhone(p);
  return {
    ok:
      s.phone.photo === true &&
      s.phone.skin === "e2e-skin/main" &&
      img.src === "blob:" &&
      img.w === 256 &&
      img.h === 512 &&
      keys.includes("5") &&
      views.ok &&
      gone === true &&
      removed.ok,
    listed: listed.length,
    photo: img,
    keys,
    views,
    removed,
  };
}

/** The --shots folder: the screen at each step of `content` and `drag` (the evidence of a failure), and the running
 *  phone's stage in `phone` (the phone alone, the status bar under it). */
const shots = opt("shots");
let shotN = 0;
async function keep(p, what) {
  if (!shots) return;
  mkdirSync(shots, { recursive: true });
  // the phone's screen where a phone is shown, else the whole window (a model's page, a dialog)
  const lcd = await p.eval(`!!document.querySelector("[data-lcd]")`);
  const b64 = lcd ? await screen(p) : (await p.send("Page.captureScreenshot", { format: "png" })).data;
  writeFileSync(join(shots, `${String(++shotN).padStart(2, "0")}-${what}.png`), Buffer.from(b64, "base64"));
}

/** A game's install to its end: its queue item installed (or refused: thrown). */
async function installed(p, name, also = () => true) {
  return until(
    async () => {
      const s = await state(p);
      const item = s?.content.items.find((i) => i.title.includes(name) || i.words.includes(name));
      if (item?.stage === "refused") throw new Error(`refused: ${item.words}\n${s.log.join("\n")}`);
      return item?.stage === "installed" && also(s) ? { s, item } : null;
    },
    900000,
    `${name} installed`,
  );
}

/** Menu › Games › the first game, Options › Open (the native test's keys on 04.08), from the idle screen: its canvas's
 *  colour on the screen, within machine time. */
async function runGame(p, colour) {
  await guestWait(p, await guestMs(p), 2000);
  const seen = [];
  for (const k of ["end", "end", "lsk", ...Array(7).fill("down"), "lsk", "lsk", "rest", "lsk", "lsk"]) {
    if (k === "rest") {
      await guestWait(p, await guestMs(p), 4000);
      continue;
    }
    await pressPhone(p, k);
    await keep(p, k);
    seen.push((await colourShare(p, colour)).hit);
  }
  // the canvas over most of the screen, within machine time (its light goes out after a while: look now)
  const start = await guestMs(p);
  const end = Date.now() + WALL_MS;
  let share = await colourShare(p, colour);
  while (share.hit * 2 <= share.all && (await guestMs(p)) - start < GUEST_MS && Date.now() < end) {
    await sleep(200);
    share = await colourShare(p, colour);
  }
  return { share, seen };
}

async function test_content(p) {
  const jar = opt("jar");
  if (!jar) return { ok: false, error: "content needs --jar FILE" };
  const a = await phoneOf(p, buildA);
  await withoutNetwork(p, a.name);
  await powerOnRow(p, a.name);
  await runTo(p, steps);
  await keep(p, "idle");
  await p.host({ answer: [[jar]] });
  await menu(p, "Phone", "Install content…");
  const { s, item } = await installed(p, basename(jar, ".jar"));
  await keep(p, "installed");
  const cable = item.route?.endsWith(" (cable)") === true && s.links.some((l) => l.startsWith("FBUS client"));
  // the game run: its magenta canvas; wait until it covers most of the screen
  const game = await runGame(p, "magenta");
  const share = game.share;
  await keep(p, "canvas");
  return { ok: cable && share.hit * 2 > share.all, installed: item.words, cable, canvas: share, seen: game.seen };
}

async function test_drag(p) {
  const jar2 = opt("jar2");
  const folder = opt("folder");
  if (!jar2 || !folder) return { ok: false, error: "drag needs --jar2 FILE and --folder DIR" };
  let s = await state(p);
  if (!s.phone.open) {
    await powerOnRow(p, (await phoneOf(p, buildA)).name);
    await runTo(p, steps);
  }
  // over the window and away: the overlay while the files are over it
  await p.host({ drag: { enter: [jar2] } });
  const over = await until(
    async () => {
      const w = await overlayWords(p);
      return w.trim() !== "" ? w : null;
    },
    10000,
    "the drop overlay",
  ).catch(() => "");
  await p.host({ drag: "leave" });
  const gone = await until(
    async () => ((await overlayWords(p)).trim() === "" ? true : null),
    10000,
    "the overlay gone",
  ).catch(() => false);
  await p.host({ drag: { enter: [jar2] } });
  await p.host({ drag: { drop: [jar2] } });
  const after = await until(
    async () => ((await overlayWords(p)).trim() === "" ? true : null),
    10000,
    "the overlay gone after the drop",
  ).catch(() => false);
  const { item } = await installed(p, basename(jar2, ".jar"));
  // The same window accepts a phone folder on Home once the phone has closed.
  await closePhone(p);
  await p.host({ drag: { enter: [folder] } });
  const overFolder = await until(
    async () => {
      const w = await overlayWords(p);
      return w.trim() !== "" ? w : null;
    },
    10000,
    "the drop overlay for a phone folder",
  );
  await p.host({ drag: { drop: [folder] } });
  s = await stateWhen(p, (x) => x.phones.some(imported), 60000, "the folder among your phones");
  // a firmware package's file dropped onto the window on a model's page: the build's
  const product = imageOf(await state(p), buildA).product;
  await toModel(p, product);
  const pkg = join(folder, "..", "rh20_408.exe");
  writeFileSync(pkg, Buffer.from("not an installer: a stand-in's bytes"));
  await p.host({ drag: { enter: [pkg] } });
  const overPkg = await until(
    async () => {
      const w = await overlayWords(p);
      return w.trim() !== "" ? w : null;
    },
    10000,
    "the drop overlay (a package's file)",
  ).catch(() => "");
  await p.host({ drag: { drop: [pkg] } });
  const offered = await until(
    async () => (await state(p))?.offered.find((f) => f.name === "rh20_408.exe") ?? null,
    30000,
    "the package's file offered for the build",
  ).catch(() => null);
  const afterPkg = await state(p);
  const taken = afterPkg.firmwareImages.some((i) => i.key.includes("rh20_408"));
  return {
    ok:
      /Drop to put on the phone/i.test(over) &&
      gone === true &&
      /phone instances/i.test(overFolder) &&
      after === true &&
      item.stage === "installed" &&
      s.phones.some(imported) &&
      /Firmware files \(\.exe, \.pm\): to the build/.test(overPkg) &&
      offered !== null &&
      afterPkg.route === "model" &&
      !taken,
    overlay: over,
    overlay_folder: overFolder,
    overlay_package: overPkg,
    offered,
    taken_as_image: taken,
    installed: item.words,
    library: s.phones.filter(imported).map((ph) => ph.name),
  };
}

/** The theme chosen in the Settings menu (it closes with the choice). */
async function chooseTheme(p, name) {
  await click(p, 'button[aria-label="Settings"]', "");
  await until(
    () =>
      p.eval(
        `[...document.querySelectorAll('[role="menuitemradio"]')].some((e) => e.textContent.trim() === ${JSON.stringify(name)})`,
      ),
    10000,
    "the Settings menu",
  );
  await click(p, '[role="menuitemradio"]', name);
  await sleep(500);
}

/** The settings' Registries… dialog, open. */
async function openImageSource(p) {
  await click(p, 'button[aria-label="Settings"]', "");
  await until(() => p.eval(`!!document.querySelector('[data-setting="images"]')`), 10000, "the settings' Registries…");
  await click(p, '[data-setting="images"]', "");
  await until(() => p.eval(`!!document.querySelector("[data-image-source]")`), 10000, "the Registries dialog");
  await sleep(400);
}

async function test_images(p) {
  const server = opt("images");
  const good = opt("good");
  const part = opt("part");
  if (!server || !good || !part) return { ok: false, error: "images needs --images URL --good ID --part ID" };
  if ((await state(p)).phone.open) await closePhone(p);
  await launcher(p);
  await toHome(p);
  // a new app: the registry off and nothing listed (nothing asked), the banner offered
  const fresh = await stateWhen(p, (s) => s.images.banner, 60000, "the registry's banner offered").catch(() => null);
  if (!fresh || !fresh.images.off || fresh.images.rows.length > 0) {
    return { ok: false, error: "a new app's registry was not off with its banner", images: (await state(p)).images };
  }
  // a model's page: the banner at the top of its list of flash images, in both themes
  await toModel(p, "RH-20");
  await modelView(p, "image");
  await until(() => p.eval(`!!document.querySelector("[data-registry-banner]")`), 30000, "the banner on the page");
  const words = await p.eval(`document.querySelector("[data-registry-banner]")?.textContent ?? ""`);
  await keep(p, "registry-banner-dark");
  await chooseTheme(p, "Light");
  await keep(p, "registry-banner-light");
  await chooseTheme(p, "Dark");
  // a registry added in Settings (ngfxe's own off, as a new app has it): kept and on, ngfxe's banner still offered
  await openImageSource(p);
  const offShown = await p.eval(
    `document.querySelector('[data-registry-switch="ngfxe"]')?.getAttribute("aria-checked")`,
  );
  await click(p, "[data-source-server]", "");
  await p.send("Input.insertText", { text: server });
  await keep(p, "images-settings-dark");
  await clickSettled(p, "[data-source-add]", "Add");
  const added = await until(
    () => p.eval(`!!document.querySelector('[data-registry-row=${JSON.stringify(server)}]')`),
    60000,
    "the registry's row",
  ).catch(() => false);
  if (!added) {
    const said = await p.eval(`document.querySelector("[data-source-said]")?.textContent ?? null`);
    return { ok: false, error: "the settings' Add did not take the registry", said };
  }
  await clickSettled(p, "[data-source-done]", "Done");
  await until(() => p.eval(`!document.querySelector("[data-image-source]")`), 10000, "the dialog closed");
  const named = await stateWhen(p, (s) => !s.images.off && s.images.banner, 30000, "on, the banner still").catch(
    () => null,
  );
  if (!named)
    return { ok: false, error: "the added registry was not on beside the banner", images: (await state(p)).images };
  // the banner's Enable: ngfxe's on, and the suite's registry listed
  await clickSettled(p, "[data-registry-enable]", "Enable");
  const listed = await stateWhen(
    p,
    (s) => [good, part].every((id) => s.images.rows.some((r) => r.id === id)),
    120000,
    "the server's images listed, the index's and its part's",
  ).catch(() => null);
  if (!listed) return { ok: false, error: "the server's images were not listed", images: (await state(p)).images };
  await toReadyMade(p, good);
  await keep(p, "images-section-dark");
  // the same in the light theme: the section, then the dialog
  await chooseTheme(p, "Light");
  await keep(p, "images-section-light");
  await openImageSource(p);
  await keep(p, "images-settings-light");
  await key(p, { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 }, true);
  await key(p, { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 }, false);
  await until(() => p.eval(`!document.querySelector("[data-image-source]")`), 10000, "the dialog closed");
  await chooseTheme(p, "Dark");
  // its Start: the image fetched first, in its row, then the new-phone dialog made from it
  await clickImage(p, good, "Start");
  const { end } = await transferEnd(p, good, "the image fetched");
  await stateWhen(p, (x) => x.images.rows.some((r) => r.id === good && r.key), 60000, "the fetched image's row").catch(
    () => null,
  );
  const s = await stateWhen(
    p,
    (x) => x.flow.configuring && x.flow.image !== null,
    30000,
    "the new phone's dialog",
  ).catch(() => null);
  const row = s?.images.rows.find((r) => r.id === good);
  const toml = join(data, "config", "registries.toml");
  const kept = existsSync(toml) ? readFileSync(toml, "utf8") : "";
  // back Home (the die is synthetic: not made, not run)
  await toHome(p);
  // the part's image the same way, its two files (the trial reads them in the cache)
  await toReadyMade(p, part);
  await clickImage(p, part, "Start");
  const ofPart = await transferEnd(p, part, "the part's image fetched");
  await toHome(p);
  await launcher(p);
  const banner =
    "Enable pre-built flash images from ngfxe's registry (files.ngfxe.com)? Change this later in Settings › Registries…";
  return {
    ok:
      words.includes(banner) &&
      offShown === "false" &&
      end.kind === "done" &&
      ofPart.end.kind === "done" &&
      row?.key != null &&
      kept.includes(server) &&
      kept.includes("enabled = true") &&
      s?.flow.image === row.key,
    banner: words,
    offShown,
    transfer: end.kind,
    part: ofPart.end,
    ...(row ? {} : { images: (await state(p)).images }),
    row: row ?? null,
    kept: kept.trim(),
    chosen: s?.flow.image ?? null,
  };
}

/** `build`: a phone built from the installer alone by the desktop's core, started to the idle screen. */
async function test_build(p) {
  const installer = opt("installer");
  if (!installer) return { ok: false, error: "build needs --installer FILE (a package's installer)" };
  if ((await state(p)).phone.open) await closePhone(p);
  const product = imageOf(await launcher(p), buildA).product;
  await toModel(p, product);
  await modelView(p, "package");
  // the host's own dialog (Choose files…), answered with the installer alone, identified by the core
  await p.host({ answer: [[installer]] });
  await clickSettled(p, "button", "Choose files…");
  const s = await stateWhen(
    p,
    (x) => x.offered.length === 1 && x.offered[0].role === "installer",
    300000,
    "the installer identified",
  );
  const build = s.offered[0].builds[0];
  const card = await until(
    () =>
      p.eval(`(() => {
        const li = document.querySelector('li[data-build="${build}"]');
        const pm = li?.querySelector('li[data-file="product_file"]');
        const go = li ? [...li.querySelectorAll("button")].find((x) => x.textContent.includes("Build")) : null;
        return pm && go ? { product_file: pm.dataset.fileState, build_enabled: !go.disabled } : null;
      })()`),
    30000,
    "the build's card",
  );
  // its variants: the core's listing of the installer, one the reference variant (the one the card builds); none, and
  // no line on the card, for a package whose variants nothing lists
  const variants = await stateWhen(p, (x) => Array.isArray(x.variants?.[build]), 300000, "the build's variants").then(
    (x) => x.variants[build],
  );
  const line = await p.eval(
    `document.querySelector('li[data-build="${build}"] [data-chosen-variant]')?.dataset.chosenReference ?? null`,
  );
  const variantsOk =
    variants.length === 0
      ? line === null
      : variants.filter((v) => v.reference).length === 1 &&
        variants.every((v) => ["standard", "country", "operator"].includes(v.kind)) &&
        line === "true";
  await keep(p, "build-installer-alone");
  await clickSettled(p, `[data-build="${build}"] button`, "Build");
  const t0 = Date.now();
  const end = await until(
    async () => {
      const g = (await state(p))?.builds[build];
      if (g?.kind === "failed") throw new Error(`the build failed: ${g.why}`);
      return g && g.kind !== "running" ? g : null;
    },
    3600000,
    "the build's end",
  );
  const secs = (Date.now() - t0) / 1000;
  const kept = await p.eval(
    `document.querySelector('li[data-build="${build}"] [role="status"]')?.textContent.replace(/\\s+/g, " ").trim() ?? null`,
  );
  await keep(p, "build-kept");
  const from = (await state(p)).builtFrom?.[build] ?? null;
  // the library lists the image a moment after the build ends (read at once, it can be missed under load)
  const image =
    (
      await stateWhen(p, (x) => x.firmwareImages.some((i) => i.key === end.key), 30000, "the built image listed").catch(
        () => null,
      )
    )?.firmwareImages.find((i) => i.key === end.key) ?? null;
  await clickSettled(p, `[data-build="${build}"] button[data-start-new]`, "");
  const made = await create(p, `${build} from its installer`);
  // made and started by the dialog's Start: running
  await until(
    async () => {
      const s = await state(p);
      if (s?.phone.open && s.phone.state.startsWith("failed")) throw new Error(`the phone failed: ${s.phone.state}`);
      return s?.phone.open && s.phone.state === "running" && s.phone.steps > 0 ? s : null;
    },
    WALL_MS,
    "the phone running",
  );
  const idle = await runTo(p, steps);
  await guestWait(p, await guestMs(p), 1500);
  const before = await screen(p);
  await pressPhone(p, "lsk");
  const changed = await waitScreen(p, before, "the screen after the left soft key").then(
    () => true,
    () => false,
  );
  await keep(p, "build-phone");
  await closePhone(p);
  return {
    ok:
      card.product_file === "optional" &&
      card.build_enabled &&
      variantsOk &&
      end.kind === "done" &&
      end.reference === true &&
      /-bare[\\/]/.test(end.key) &&
      from === "installer" &&
      // its words alone: no line on a permanent memory the factory made
      kept === "Built: identical to the tested image." &&
      image?.source === "built" &&
      made.image === end.key &&
      changed,
    build,
    card,
    variants: { count: variants.length, reference: variants.find((v) => v.reference)?.slug ?? null, line },
    end,
    secs,
    from,
    kept,
    image,
    steps: idle.phone.steps,
    changed,
  };
}

async function test_dsp(p) {
  const out = [];
  if ((await state(p)).phone.open) await closePhone(p);
  for (const build of [buildA, buildB]) {
    for (const mode of ["hle", "lle"]) {
      const r = { build, mode };
      try {
        const s = await launcher(p);
        // the phone's DSP, in its configuration (On restart)
        const ph = await phoneOf(p, build);
        await configure(p, ph.name);
        await clickSettled(p, `button[role="radio"][value="${mode}"]`, "");
        await saveConfig(p);
        await stateWhen(
          p,
          (x) => x.phones.some((y) => y.key === ph.key && y.lle === (mode === "lle")),
          60000,
          `the phone's DSP ${mode}`,
        );
        const on = await powerOnRow(p, ph.name);
        await stateWhen(p, (x) => x.dsp === mode && !x.dspBusy, 120000, `the DSP ${mode}`);
        // the host keeps the DSP the page last ran with (`dsp.toml`: the HLE this script kept at its start, or none for
        // the default, the phone's own DSP code)
        const toml = join(data, "config", "dsp.toml");
        r.dsp_toml = existsSync(toml) ? (/dsp\s*=\s*"(\w+)"/.exec(readFileSync(toml, "utf8"))?.[1] ?? "?") : null;
        r.title = on.title;
        r.dsp = on.dsp;
        await guestWait(p, await guestMs(p), 3000);
        r.colours = await colours(p);
        r.key = await keyHeld(p, { code: "Digit5", key: "5", text: "5", windowsVirtualKeyCode: 53 }, "5");
        r.sound = await sound(p);
        await closePhone(p);
        r.ok =
          on.dsp === mode &&
          (r.dsp_toml === mode || (r.dsp_toml === null && mode === "lle")) &&
          // the window's title names the phone and its speed, never the DSP (the status bar's DSP item does)
          on.title !== "" &&
          !/DSP|LLE|HLE/.test(on.title) &&
          r.colours > 1 &&
          r.key.down &&
          r.key.up &&
          r.sound.device_rate > 0 &&
          r.sound.produced > 0 &&
          s.phase === "ready";
      } catch (e) {
        r.ok = false;
        r.error = e instanceof Error ? e.message : String(e);
        if ((await state(p).catch(() => null))?.phone.open) await closePhone(p).catch(() => null);
      }
      out.push(r);
    }
  }
  // the stand-in again for what follows
  for (const build of [buildA, buildB]) {
    const ph = await phoneOf(p, build);
    await configure(p, ph.name);
    await chooseDsp(p, "hle");
    await saveConfig(p);
  }
  return { ok: out.every((r) => r.ok), runs: out };
}

/** What the screen `png` (base64) shows at any display light: each pixel dark or light against the middle of the
 *  picture's own darkest and lightest. */
function shapeOf(png) {
  const { px } = pngPixels(Buffer.from(png, "base64"));
  const lum = [];
  for (let i = 0; i < px.length; i += 4) lum.push(px[i] * 3 + px[i + 1] * 6 + px[i + 2]);
  const mid = (lum.reduce((a, b) => Math.min(a, b), Infinity) + lum.reduce((a, b) => Math.max(a, b), 0)) / 2;
  return lum.map((l) => (l > mid ? "1" : "0")).join("");
}

/** The Configure sheet's DSP set to `dsp` (`lle`, `hle`), or the one it says where the phone has no choice (LLE alone for
 *  a program the stand-in does not admit, as the Nokia 1100's); returns the one it runs. */
async function chooseDsp(p, dsp) {
  const has = await until(
    () =>
      p.eval(`(() => {
        const row = document.querySelector('[role="dialog"] [data-config-row="dsp"]');
        const alone = row?.querySelector("[data-dsp-alone]")?.dataset.dspAlone;
        return alone ? { alone } : row?.querySelector('[role="radio"]') ? {} : null;
      })()`),
    10000,
    "the DSPs the phone has",
  );
  if (has.alone) return has.alone;
  await clickSettled(p, `[data-config-row="dsp"] [role="radio"][value="${dsp}"]`, "");
  return dsp;
}

/** A captured sound saved where the host's save dialog says: A in LLE mode keeping its sounds, a call rung and ended,
 *  the sound listed in Status; Save… asks the save dialog (its own name proposed, the Downloads folder first), the copy
 *  written where the dialog was answered (the same bytes as the phone's folder's) and the line saying the folder and
 *  the name. A in the stand-in again (where it offers that), keeping none, after. */
async function test_sounds(p) {
  if ((await state(p)).phone.open) await closePhone(p);
  const r = {};
  const a = await phoneOf(p, buildA);
  const setUp = async (lle) => {
    await configure(p, a.name);
    const runs = await chooseDsp(p, lle ? "lle" : "hle");
    await setOption(p, "keep_sounds", lle);
    await saveConfig(p);
    const kept = (y) => y.key === a.key && y.lle === (runs === "lle");
    await stateWhen(p, (x) => x.phones.some(kept), 60000, "the phone's DSP");
  };
  try {
    step("sounds: A in LLE mode, keeping its sounds");
    await setUp(true);
    const on = await powerOnRow(p, a.name);
    await stateWhen(p, (x) => x.dsp === "lle" && !x.dspBusy, 120000, "the DSP lle");
    await guestWait(p, await guestMs(p), 12000);
    step("sounds: a call rung and ended");
    await menuSection(p, "actions");
    await clickSettled(p, "button", "Incoming call…");
    await clickSettled(p, '[role="dialog"] button', "Call");
    await untilGuest(p, (x) => x.phone.call === "ringing", "the phone ringing");
    await guestWait(p, await guestMs(p), 4000);
    await clickSettled(p, "button", "hangs up");
    await untilGuest(p, (x) => x.phone.call === "none", "the call over");
    // the sound closes after two seconds of the machine's quiet
    await guestWait(p, await guestMs(p), 3000);
    await menuSection(p, "status");
    const name = await until(
      () => p.eval(`document.querySelector("[data-sound-take]")?.getAttribute("data-sound-take") ?? null`),
      60000,
      "a captured sound listed",
    );
    r.listed = name;
    step("sounds: Save…");
    const out = join(opt("out") ?? process.env.NGFXE_TEST_TMP ?? tmpdir(), "sounds-saved");
    mkdirSync(out, { recursive: true });
    const to = join(out, name);
    await p.host({ answer: [[to]] });
    await written(to, () => click(p, `[data-sound-take="${name}"] button[aria-label^="Save…"]`, ""));
    const kept = join(on.phone.folder, "sounds", name);
    r.same_bytes = existsSync(kept) && Buffer.compare(readFileSync(to), readFileSync(kept)) === 0;
    const asked = (await p.host({})).asked.find((x) => String(x.pick).startsWith("save "));
    r.asked = asked ?? null;
    r.line = await until(
      () => p.eval(`document.querySelector('[data-sound-take="${name}"] [data-saved-as]')?.textContent ?? null`),
      30000,
      "the line saying where",
    ).catch(() => null);
    // the window as the line stands (`--shots`)
    if (shots) {
      mkdirSync(shots, { recursive: true });
      const { data: shot } = await p.send("Page.captureScreenshot", { format: "png" });
      writeFileSync(join(shots, "sounds-saved.png"), Buffer.from(shot, "base64"));
    }
    await closePhone(p);
    r.ok =
      r.same_bytes &&
      asked?.pick === `save ${name}` &&
      /[\\/]Downloads$/i.test(asked?.dir ?? "") &&
      r.line === `Saved to ${dirname(to)} as ${basename(to)}`;
  } catch (e) {
    r.ok = false;
    r.error = e instanceof Error ? e.message : String(e);
    if ((await state(p).catch(() => null))?.phone.open) await closePhone(p).catch(() => null);
  }
  // the stand-in again, keeping none, for what follows; not put back, the Configure sheet may still cover Home
  await setUp(false).catch((e) => {
    r.ok = false;
    r.put_back = e instanceof Error ? e.message : String(e);
  });
  return r;
}

async function test_pop_port(p) {
  if ((await state(p)).phone.open) await closePhone(p);
  const a = await phoneOf(p, buildA);
  // the screen with the car kit's icon would be told from the one after the start again by the network's note
  await withoutNetwork(p, a.name);
  const set = async (value) => {
    await menuSection(p, "config");
    // the select chosen by the keyboard (`choose`): a click would open the system's own list, which takes the window's
    // focus
    await until(
      () => p.eval(`document.querySelector('[data-config-row="pop_port"] select[name="pop_port"]') ? true : null`),
      10000,
      "the Pop-Port's row",
    );
    await choose(p, "pop_port", value);
    await menuAway(p);
    // the keyboard back to the phone (`choose` focused the select)
    await p.eval(`document.querySelector("[data-phone-keys]").focus({ preventScroll: true })`);
    await stateWhen(p, (s) => s.phone.pop_port === value, 30000, `the phone's options keeping "${value}"`);
  };
  await powerOnRow(p, a.name);
  await runTo(p, steps);
  await guestWait(p, await guestMs(p), 1500);
  const idle = await screen(p);
  await set("car-kit");
  // what the phone's folder keeps of it at each step (the options' file, written a moment after the page saw the plug),
  // and what the page started it again with
  const folder = (await state(p)).phone.folder;
  const keptOn = () => {
    const f = join(folder, "options.toml");
    const t = existsSync(f) ? readFileSync(f, "utf8") : "";
    return /pop_port\s*=\s*"([^"]*)"/.exec(t)?.[1] ?? null;
  };
  const kept = { after_set: keptOn() };
  const car = await waitScreen(p, idle, "the car kit's icon on the idle screen").catch(() => null);
  await guestWait(p, await guestMs(p), 1500);
  const carShown = await screen(p);
  await keep(p, "pop-port-car-kit");
  // stopped and started again from its memory: the car kit back at its first step
  kept.before_stop = keptOn();
  await closePhone(p);
  kept.after_stop = keptOn();
  await powerOnRow(p, a.name);
  kept.after_start = keptOn();
  kept.started_with = (await state(p)).phone.pop_port;
  await runTo(p, steps);
  await guestWait(p, await guestMs(p), 1500);
  const back = await stateWhen(
    p,
    (s) => (s.phone.attached ?? []).includes("car-kit"),
    60000,
    "the car kit back on the line",
  ).catch(() => null);
  // the idle screen with the car kit's icon again once the phone has come up as far as before (its own time), judged by
  // its shape at any display light
  let again = await screen(p);
  const from = await guestMs(p);
  while (shapeOf(again) !== shapeOf(carShown) && (await guestMs(p)) - from < GUEST_MS) {
    await sleep(250);
    again = await screen(p);
  }
  await keep(p, "pop-port-started-again");
  // pulled out, which the phone notices by itself
  await set("");
  const out = await waitScreen(p, again, "the idle screen without the car kit").catch(() => null);
  await closePhone(p);
  return {
    ok: car !== null && back !== null && shapeOf(again) === shapeOf(carShown) && out !== null,
    car_icon: car !== null,
    kept,
    back: back !== null,
    same_after_start: shapeOf(again) === shapeOf(carShown),
    out: out !== null,
  };
}

async function test_links(p) {
  if ((await state(p)).phone.open) await closePhone(p);
  const a = await phoneOf(p, buildA);
  await configure(p, a.name);
  const [fbus, ir] = [await freePort(), await freePort()];
  await linkOn(p, "fbus", fbus);
  await linkOn(p, "ir", ir);
  await saveConfig(p);
  await powerOnRow(p, a.name);
  await runTo(p, 100000000);
  // the PC tool: the FBUS version request, its ACK and answer
  const c = await tcpClient(fbus, 60000);
  const got = [];
  c.on("data", (d) => got.push(...d));
  c.write(Buffer.from([0x55, 0x55, 0x55, 0x55]));
  c.write(fbusFrame(0xd1, [0x00, 0x03, 0x00], 0x40));
  const acked = await untilGuest(p, () => got.includes(0x7f) || got.length > 8, "the phone's answer over FBUS").then(
    () => true,
    () => false,
  );
  const irc = await tcpClient(ir, 60000).then(
    (x) => x,
    () => null,
  );
  await guestWait(p, await guestMs(p), 1000);
  const s = await state(p);
  c.destroy();
  irc?.destroy();
  await guestWait(p, await guestMs(p), 1000);
  const lines = (await state(p)).links;
  await closePhone(p);
  return {
    ok:
      acked && irc !== null && lines.some((l) => l.startsWith("FBUS client")) && lines.some((l) => l.startsWith("IR")),
    answer: got.length,
    links: lines,
    running: s.phone.state,
  };
}

/** The shell this run started (the close test waits on its exit). */
let shellNow = null;

/** The window's close button while a phone runs: the close held and Stop's dialog asked (the phone view's own Stop
 *  dialog); Cancel keeps both; closed again and answered Stop, the phone stops, the window closes and the shell exits,
 *  its phone's state written. The run's last test: it ends the shell. */
async function test_close(p) {
  const dialog = () => p.eval(`!!document.querySelector("[data-stop-dialog]")`);
  const a = await phoneOf(p, buildA);
  const on = await powerOnRow(p, a.name);
  const folder = on.phone.folder;
  await guestWait(p, await guestMs(p), 500);
  // (switched on: the dialog's rows are fixed as it opens, and Switch off is offered only for a phone that is on)
  await until(async () => (await state(p))?.phone.powered === true, 120000, "the phone switched on");
  await p.host({ close: true });
  await until(dialog, 20000, "Stop's dialog, the window's close asking");
  await sleep(500);
  const asked = await stopDialog(p);
  const judged = stopJudged(asked);
  const sameDialog = Object.values(judged).every(Boolean);
  await answerStop(p, "Cancel");
  await until(async () => !(await dialog()), 10000, "the dialog gone");
  await sleep(1000);
  const kept = await state(p);
  const exitedEarly = await Promise.race([shellNow.exited.then(() => true), sleep(0).then(() => false)]);
  const cancelled = kept.phone.open && kept.phone.state === "running" && !exitedEarly;
  await p.host({ close: true });
  await until(dialog, 20000, "Stop's dialog again");
  const t = Date.now();
  // the window goes with the answer, the page with it, before the click's own events could answer
  await answerStop(p, "Stop").catch((e) => step(`answer: ${e.message}`));
  const exited = await Promise.race([shellNow.exited.then(() => true), sleep(60000).then(() => false)]);
  const rtc = join(folder, "rtc.txt");
  const written = existsSync(rtc) && statSync(rtc).mtimeMs >= t - 2000;
  return {
    ok: sameDialog && cancelled && exited && written,
    same_dialog: sameDialog,
    judged,
    dialog: asked,
    cancelled,
    exited,
    written,
    folder,
  };
}

/** The page and its phone's screen kept (`--shots`): `media-<what>.png` and `media-<what>-lcd.png`. */
async function keepPage(p, what) {
  if (!shots) return;
  mkdirSync(shots, { recursive: true });
  const { data: png } = await p.send("Page.captureScreenshot", { format: "png" });
  writeFileSync(join(shots, `media-${what}.png`), Buffer.from(png, "base64"));
  writeFileSync(join(shots, `media-${what}-lcd.png`), Buffer.from(await screen(p), "base64"));
}

/** The keys from the 6220's idle screen to its camera's viewfinder (Menu › Media › Camera › Standard photo). */
const TO_VIEWFINDER = ["lsk", "down", "down", "down", "down", "down", "lsk", "lsk", "lsk"];

/** The app's own question for this computer's camera or microphone, a selector: its dialog, `kind`'s alone where
 *  given. */
const question = (kind) => `[role="alertdialog"][data-media-question${kind ? `="${kind}"` : ""}]`;

/** Runs the machine again after the app's own question is answered (`runFor` left it stopped): the page's own hook, the
 *  dialog gone (a key would go to the focus: a modal dialog's, or a select's). */
async function resumeAfterQuestion(p) {
  await until(
    () => p.eval(`!document.querySelector(${JSON.stringify(question())}) || null`),
    10000,
    "the question answered",
  );
  if ((await state(p)).phone.paused) await p.eval("window.__ngfxe.resume()");
  await until(async () => ((await state(p)).phone.paused ? null : true), 10000, "the machine running again");
}

async function test_media(p) {
  if ((await state(p)).phone.open) await closePhone(p);
  const a = await phoneOf(p, buildA);
  await withoutNetwork(p, a.name);
  await powerOnRow(p, a.name);
  await runTo(p, steps);
  await guestWait(p, await guestMs(p), 5000);
  const at = await state(p);
  const options = { camera: at.draft.camera, mic_file: at.draft.mic_file };
  const atIdle = at.live.asks;
  // this computer's camera named before the phone wants it, where the host has a virtual one (never a person's own
  // camera in a test): Status's camera and microphone, its switch there and back
  const hostCapture = at.capabilities.includes("host_capture");
  await menuSection(p, "status");
  await p.eval(`document.querySelector('select[name="live-camera"]')?.focus()`);
  const obs = await until(
    () =>
      p.eval(`(() => {
        const s = document.querySelector('select[name="live-camera"]');
        if (!s || window.__ngfxe.state().live.camera.asking) return null;
        return [...s.options].find((x) => x.value === "OBS Virtual Camera")?.value ?? "";
      })()`),
    15000,
    "the host's cameras listed",
  ).catch(() => "");
  if (obs) {
    await choose(p, "live-camera", obs);
    await sleep(1000);
    await choose(p, "live-camera", "");
  }
  await menuAway(p);
  await p.eval(`document.querySelector("[data-phone-keys]").focus({ preventScroll: true })`);
  for (const k of TO_VIEWFINDER) await pressPhone(p, k);
  // the app's own question, the first time: its dialog (no bar on the stage), Allow or Don't allow
  const asking = await untilGuest(
    p,
    (s) => s.live.in_use?.camera && s.live.asks.camera.state === "asking" && s.live.asks.camera.prompt,
    "the app's own question for the camera",
    30000,
  );
  // the question is a modal dialog that keeps the keyboard (the pause's shortcut) from the app, so the page's own hook
  // runs the machine, resumed once the question is answered
  await runFor(p, 1500);
  const card = (await state(p)).core?.stats?.camera_card ?? null;
  const bar = await p.eval(`(() => {
    const b = document.querySelector('[data-media-ask="camera"]');
    return b ? { state: b.dataset.askState, buttons: [...b.querySelectorAll("button")].map((x) => x.textContent) } : null;
  })()`);
  const dialog = await until(
    () =>
      p.eval(`(() => {
        const d = document.querySelector(${JSON.stringify(question("camera"))});
        return d
          ? { title: d.querySelector("h2")?.textContent ?? "", buttons: [...d.querySelectorAll("button")].map((x) => x.textContent) }
          : null;
      })()`),
    10000,
    "the app's own question",
  ).catch(() => null);
  await keepPage(p, "asking");
  let live = null;
  let released;
  let again = null;
  let stopped = null;
  let kept;
  if (obs) {
    await clickSettled(p, `${question("camera")} button`, "Allow");
    await resumeAfterQuestion(p);
    live = await untilGuest(
      p,
      (s) => s.live.asks.camera.state === "live" && s.live.status?.camera === obs,
      "this computer's camera live",
      30000,
    ).then(
      (s) => ({ camera: s.live.status.camera }),
      (e) => ({ error: e.message }),
    );
    kept = (await state(p)).live.media?.camera_access ?? null;
    await guestWait(p, await guestMs(p), 2000);
    await keepPage(p, "live");
    await pressPhone(p, "end");
    released = await untilGuest(
      p,
      (s) => !s.live.in_use?.camera && s.live.asks.camera.state === "idle" && s.live.status?.camera == null,
      "the camera let go",
      30000,
    ).then(
      () => true,
      () => false,
    );
    await keepPage(p, "released");
    // used again: allowed and kept with the phone, so it opens with no question; then the LIVE sign's stop keeps the
    // test card
    for (const k of TO_VIEWFINDER) await pressPhone(p, k);
    again = await untilGuest(
      p,
      (s) => s.live.asks.camera.state === "live" && s.live.status?.camera === obs,
      "the camera live again, with no prompt",
      30000,
    ).then(
      () => true,
      () => false,
    );
    await clickSettled(p, "[data-live-stop]", "");
    stopped = await untilGuest(
      p,
      (s) => s.live.asks.camera.state === "declined" && s.live.status?.camera == null,
      "the camera stopped by the LIVE sign",
      15000,
    ).then(
      () => true,
      () => false,
    );
    await guestWait(p, await guestMs(p), 1500);
    await keepPage(p, "declined");
    await pressPhone(p, "end");
  } else {
    // no virtual camera: the person does not allow it — the test card, the answer kept
    await clickSettled(p, `${question("camera")} button`, "Don't allow");
    await resumeAfterQuestion(p);
    released = await untilGuest(p, (s) => s.live.asks.camera.state === "declined", "the test card kept", 10000).then(
      () => true,
      () => false,
    );
    kept = (await state(p)).live.media?.camera_access ?? null;
    await keepPage(p, "declined");
    await pressPhone(p, "end");
  }
  // the answer changed in Status's camera and microphone: back to asking the first time (as the next run starts)
  await menuSection(p, "status");
  await choose(p, "camera-access", "");
  const reset = await until(
    async () => ((await state(p)).live.media?.camera_access === "" ? true : null),
    5000,
    "the answer changed back",
  ).catch(() => false);
  await menuAway(p);
  await closePhone(p);
  return {
    ok:
      hostCapture &&
      options.camera === "ask" &&
      options.mic_file === "ask" &&
      atIdle.camera.state === "idle" &&
      atIdle.mic.state === "idle" &&
      !!asking &&
      bar === null &&
      /^Let .+ use your camera\?$/.test(dialog?.title ?? "") &&
      dialog?.buttons.includes("Allow") === true &&
      dialog.buttons.includes("Don't allow") &&
      JSON.stringify(card) === JSON.stringify(["CAMERA", "WAITING FOR", "PERMISSION"]) &&
      (obs ? live?.camera === obs && again === true && stopped === true && kept === "allow" : kept === "deny") &&
      released === true &&
      reset === true,
    host_capture: hostCapture,
    virtual: obs,
    options,
    bar,
    dialog,
    kept,
    reset,
    card,
    live,
    released,
    again,
    stopped,
  };
}

/** An installed skin's picture on its way, as each side kept it: the page's asks and what came of each, the photo
 *  loaded or given up, the notices (`window.__ngfxe.state().diag`), the desktop transport's counts (messages given up
 *  or dropped, the post on its way, the queue behind it); and the test host's count of `skin_file` commands and its
 *  answers (blobs sent, refusals). Asked, received, answered, arrived, shown: which did not happen. */
async function skinTrace(p) {
  const s = await state(p).catch(() => null);
  const host = (await p.host({}).catch(() => null))?.channel ?? null;
  return {
    page: s?.diag
      ? {
          now: s.diag.now,
          asks: s.diag.skin_asks,
          photo: s.diag.photo,
          notices: s.diag.notices,
          transport: s.core?.transport ?? null,
        }
      : null,
    host: host ? { posted: host.posted ?? null, skin: host.skin ?? null } : null,
  };
}

/** Whether the page still hears the core, read twice 2 s apart: the running phone's machine time, steps and state as
 *  the page has them, as the host last told the page, and the channel messages the test host has sent. The host's
 *  time moving and its sending going on while the page's stand still is a stream held on its way. */
async function streamFlows(p) {
  const read = async () => {
    const page = (await state(p).catch(() => null))?.phone ?? null;
    const channel = (await p.host({}).catch(() => null))?.channel ?? null;
    return {
      page: page === null ? null : { guest_ms: page.guest_ms, steps: page.steps, state: page.state },
      host: channel?.phone ?? null,
      sent: channel === null ? null : channel.json + channel.raw,
    };
  };
  const a = await read();
  await sleep(2000);
  const b = await read();
  const on = (x, y) => typeof x === "number" && typeof y === "number" && y > x;
  return {
    page: [a.page, b.page],
    host: [a.host, b.host],
    host_sent: [a.sent, b.sent],
    page_moving: on(a.page?.guest_ms, b.page?.guest_ms),
    host_moving: on(a.host?.guest_ms, b.host?.guest_ms),
    host_sending: on(a.sent, b.sent),
  };
}

/** A message the channel loses on its way (`lost`): the test host consumes the next skin picture, as Tauri's channel
 *  can lose one, and A starts with the skin's photo. The page goes on hearing the core past it, and the picture,
 *  asked again, is shown. The loss is set before the look is chosen: Home's card shows the look a phone chose, and
 *  asks for its picture as soon as it is saved, so the page already has it when A starts. */
async function test_lost(p) {
  const skin = opt("skin");
  if (!skin) return { ok: false, error: "lost needs --skin FILE (a .ngfxe-skin)" };
  const a = await phoneOf(p, buildA);
  await importSkin(p, skin);
  await configure(p, a.name);
  await until(
    () =>
      p.eval(
        `[...document.querySelectorAll('select[name="look"] option')].some((o) => o.value === "photo:e2e-skin/main") || null`,
      ),
    60000,
    "the installed skin in the Look select",
  );
  // the picture's first ask lost: Home's card's, once the look is saved (or A's own, if it asks first)
  const before = (await p.host({})).channel;
  await p.host({ lose: "blob" });
  await choose(p, "look", "photo:e2e-skin/main");
  await saveConfig(p);
  // started: the page may not hear it start (the picture lost ahead of the state's word)
  const started = await powerOnRow(p, a.name).then(
    () => true,
    () => false,
  );
  const img = await until(
    () =>
      p.eval(`(() => {
        const i = document.querySelector("[data-phone-keys] img");
        return i && i.complete && i.naturalWidth > 0 ? { src: i.getAttribute("src").slice(0, 5), w: i.naturalWidth } : null;
      })()`),
    60000,
    "the installed skin's picture loaded",
  ).catch(() => null);
  const flow = await streamFlows(p);
  const after = (await p.host({})).channel;
  const seen = await p
    .eval(
      `JSON.stringify((() => { const st = window.__ngfxe.state(); return { photo: st.phone?.photo ?? null, look: st.phone?.look ?? null, state: st.phone?.state ?? null, imgs: document.querySelectorAll("[data-phone-keys] img").length }; })())`,
    )
    .then((t) => JSON.parse(t))
    .catch(() => null);
  if (img !== null && flow.page_moving) await closePhone(p).catch(() => null);
  const lost = after.lost - before.lost;
  return {
    ok: lost === 1 && started && img !== null && flow.page_moving && flow.host_sending,
    // none lost: the page had the picture already (nothing asked after the loss was set), so the scene tried nothing
    ...(lost === 0 ? { error: "no skin's picture went to the page after the loss was set: nothing lost" } : {}),
    lost,
    started,
    photo: img,
    shown: seen,
    ...flow,
    // the messages Tauri sent by a fetch of their own (the way that can lose one): by kind, how many, the largest
    large: after.large ?? null,
  };
}

/** The scene's own script before the page's (`fallback`), never the shipped app's: the first call over the IPC's own
 *  protocol (its `fetch` to `ipc://`, `http://ipc.localhost/` in WebView2) fails once, as one may on a loaded machine,
 *  and Tauri uses `postMessage` for every call after, for the page's life (its `scripts/ipc-protocol.js`). Counted in
 *  `window.__ipcFallback`: the failed call, and any fetch to the protocol after it (none). */
const IPC_FAILS_ONCE = `(() => {
  const real = window.fetch.bind(window);
  const record = (window.__ipcFallback = { failed: 0, fetchedAfter: 0 });
  window.fetch = function (input, init) {
    const url = typeof input === "string" ? input : (input && input.url) || "";
    if (/^(ipc:|https?:\\/\\/ipc\\.localhost\\/)/.test(url)) {
      if (record.failed === 0) {
        record.failed = 1;
        return Promise.reject(new TypeError("the IPC's own protocol failed once (a test's)"));
      }
      record.fetchedAfter++;
    }
    return real(input, init);
  };
})();`;

/** `fallback`: the page loaded again with the IPC's own protocol failing its first call, so Tauri hands the core's
 *  large byte messages to the page as arrays of numbers (`postMessage`) for the rest of its life; then the test skin's
 *  photo on A: its picture (a blob message) and the screen (frame messages) come so and are read as bytes (the picture
 *  shown, the screen drawn and changing), the transport counting them (`arrays`) with nothing strange, malformed or
 *  lost. The page is loaded once more without the script after. */
async function test_fallback(p) {
  const skin = opt("skin");
  if (!skin) return { ok: false, error: "fallback needs --skin FILE (a .ngfxe-skin)" };
  if ((await state(p)).phone.open) await closePhone(p);
  const { identifier } = await p.send("Page.addScriptToEvaluateOnNewDocument", { source: IPC_FAILS_ONCE });
  let result;
  try {
    await p.send("Page.reload", {});
    await sleep(1000);
    await launcher(p);
    const a = await phoneOf(p, buildA);
    await configure(p, a.name);
    const installed = await p.eval(
      `[...document.querySelectorAll('select[name="look"] option')].some((o) => o.value === "photo:e2e-skin/main")`,
    );
    if (!installed) {
      await importSkin(p, skin, true);
      await configure(p, a.name);
      await until(
        () =>
          p.eval(
            `[...document.querySelectorAll('select[name="look"] option')].some((o) => o.value === "photo:e2e-skin/main") || null`,
          ),
        60000,
        "the installed skin in the Look select",
      );
    }
    await choose(p, "look", "photo:e2e-skin/main");
    await saveConfig(p);
    await powerOnRow(p, a.name);
    const img = await until(
      () =>
        p.eval(`(() => {
          const i = document.querySelector("[data-phone-keys] img");
          return i && i.complete && i.naturalWidth > 0 ? { src: i.getAttribute("src").slice(0, 5), w: i.naturalWidth, h: i.naturalHeight } : null;
        })()`),
      60000,
      "the installed skin's picture loaded",
    ).catch(() => null);
    // the screen drawn from the frames that came as arrays: it changes while the machine runs
    const first = await screen(p);
    const changed = await waitScreen(p, first, "the screen on Tauri's postMessage way").then(
      () => true,
      () => false,
    );
    const ipc = await p.eval("window.__ipcFallback ?? null");
    const transport = (await state(p))?.core?.transport ?? null;
    const notices = ((await state(p))?.diag?.notices ?? []).map((n) => n.text).filter((t) => /protocol/.test(t));
    await closePhone(p).catch(() => null);
    result = {
      ok:
        ipc?.failed === 1 &&
        ipc.fetchedAfter === 0 &&
        img !== null &&
        img.src === "blob:" &&
        changed &&
        (transport?.arrays ?? 0) > 0 &&
        transport?.strange === 0 &&
        transport.malformed === 0 &&
        transport.lost === 0 &&
        notices.length === 0,
      ipc,
      photo: img,
      screen_changed: changed,
      transport: transport && {
        arrays: transport.arrays,
        strange: transport.strange,
        malformed: transport.malformed,
        lost: transport.lost,
        shapes: transport.shapes,
      },
      notices,
    };
  } finally {
    // the page as it was: its own protocol back for the scenes after this one
    await p.send("Page.removeScriptToEvaluateOnNewDocument", { identifier }).catch(() => null);
    await p.send("Page.reload", {}).catch(() => null);
    await sleep(1000);
    await launcher(p).catch(() => null);
  }
  return result;
}

/** `import-names`: Export phone's zip imported under three names by three ways (the desktop's; `./import-names.mjs` has
 *  the web's): each time the phone back with its memory, never a flash image. */
async function test_import_names(p) {
  const out = opt("out");
  if (!out) return { ok: false, error: "import-names needs --out DIR" };
  if ((await state(p)).phone.open) await closePhone(p);
  await launcher(p);
  // A's phone, with its memory (started a moment first, if need be)
  const a = await phoneOf(p, buildA);
  if (!a.memory) {
    await powerOnRow(p, a.name);
    await guestWait(p, await guestMs(p), 500);
    await closePhone(p);
    await stateWhen(p, (x) => x.phones.some((ph) => ph.key === a.key && ph.memory), 60000, "A with its memory");
  }
  // exported where the save dialog said: the name it proposed is the phone's (`Asked::Export`)
  const dir = join(out, "import-names");
  mkdirSync(dir, { recursive: true });
  const proposed = `${a.name}.zip`;
  const zip = join(dir, "export.zip");
  await p.host({ answer: [[zip]] });
  await written(zip, () => exportCard(p, a.name), 120000);
  const bytes = readFileSync(zip);
  await deletePhone(p, a.key, a.name);
  const images = (await state(p)).firmwareImages.map((i) => i.key);
  const ways = [
    { name: "3f2b8c1e-9d4a-4c6b-8e2f-7a1d5b9c0e34", how: "images" },
    { name: "my phone backup.zip", how: "instance" },
    { name: proposed, how: "drop" },
    { name: "3f2b8c1e-9d4a-4c6b-8e2f-7a1d5b9c0e34", how: "drop" },
  ];
  const taken = [];
  for (const [i, w] of ways.entries()) {
    const at = join(dir, String(i));
    mkdirSync(at, { recursive: true });
    const named = join(at, w.name);
    writeFileSync(named, bytes);
    step(`import-names: ${w.how}, as ${w.name}`);
    if (w.how === "drop") {
      await p.host({ drag: { enter: [named] } });
      await p.host({ drag: { drop: [named] } });
    } else if (w.how === "instance") {
      await toHome(p);
      await p.host({ answer: [[named]] });
      await clickSettled(p, "button[data-import]", "Import phone instance…");
    } else {
      await toModel(p, imageOf(await launcher(p), buildA).product);
      await modelView(p, "image");
      await p.host({ answer: [[named]] });
      await clickSettled(p, "button", "Choose a file…");
    }
    const s = await until(
      async () => {
        const x = await state(p);
        if (!x || x.model.scanning) return null;
        const back = x.phones.find((ph) => ph.key === a.key);
        const other = x.firmwareImages.filter((im) => !images.includes(im.key));
        return (back?.memory && back.why === null) || other.length > 0 ? x : null;
      },
      120000,
      `the zip taken in as ${w.name} (${w.how})`,
    ).catch(() => null);
    const row = s?.phones.find((ph) => ph.key === a.key) ?? null;
    taken.push({
      how: w.how,
      name: w.name,
      back: row !== null && row.memory === true && row.why === null,
      as_image: (s?.firmwareImages ?? []).filter((im) => !images.includes(im.key)).map((im) => im.key),
      report: s?.report ?? null,
    });
    if (row !== null) {
      await launcher(p);
      await deletePhone(p, a.key, row.name);
    }
  }
  const checks = {
    exported: bytes.length > 0,
    each_back_with_its_memory: taken.every((t) => t.back),
    never_a_flash_image: taken.every((t) => t.as_image.length === 0),
  };
  return { ok: Object.values(checks).every(Boolean), checks, proposed, taken };
}

async function test_export_image(p) {
  const out = opt("out");
  if (!out) return { ok: false, error: "export-image needs --out DIR" };
  if ((await state(p)).phone.open) await closePhone(p);
  const dir = join(out, "export-image");
  mkdirSync(dir, { recursive: true });
  const sha = (f) => createHash("sha256").update(readFileSync(f)).digest("hex");
  const nandOf = (f) => f.replace(/\.[^.\\/]*$/, ".nand");
  /** `act` (a click that asks the save dialog) answered with `to`: once `to` is written (any NAND beside it first). */
  const savedAt = async (to, act) => {
    await p.host({ answer: [[to]] });
    await written(to, act, 120000, [nandOf(to)]);
  };
  /** What the image `key`'s row on its model's page says of its flash memories ("NOR and NAND", "NOR only"). */
  const memories = (key) =>
    until(
      () =>
        p.eval(`(() => {
          const li = document.querySelector(${JSON.stringify(`li[data-image][data-key=${JSON.stringify(key)}]`)});
          const said = li ? /NOR and NAND|NOR only/.exec(li.textContent ?? "") : null;
          return said ? said[0] : null;
        })()`),
      15000,
      "the row's flash memories",
    ).catch(() => null);
  /** The image `image`'s Export flash image… on its model's page, saved as `to`. */
  const exportRow = async (image, to) => {
    await toModel(p, image.product);
    await modelView(p, "image");
    const button = `li[data-image][data-key=${JSON.stringify(image.key)}] button[data-export-image]`;
    await savedAt(to, async () => {
      const at = await settledCentre(p, button, "");
      await p.click(at.x, at.y);
    });
  };
  /** `files` picked by Choose a file… on the page of `product`: the image they make (by its key, the first file), the
   *  import's report, and a phone of it made, started and run a little. */
  const takenBack = async (product, files, name) => {
    await toModel(p, product);
    await modelView(p, "image");
    await p.host({ answer: [files] });
    await clickSettled(p, "button", "Choose a file…");
    const s = await stateWhen(
      p,
      (x) => !x.model.scanning && x.firmwareImages.some((i) => i.key === files[0]),
      120000,
      `${basename(files[0])} listed`,
    );
    const image = s.firmwareImages.find((i) => i.key === files[0]);
    const said = await memories(image.key);
    const made = await makePhone(p, image, name);
    await powerOnRow(p, made.name);
    const ran = await runTo(p, 2_000_000);
    return { image, said, report: s.report, made, running: ran.phone.state === "running", steps: ran.phone.steps };
  };
  const s0 = await launcher(p);
  // A's image: one file, as kept, nothing beside it
  step("export-image: A's image");
  const a = imageOf(s0, buildA);
  const aTo = join(dir, "A.nor");
  await exportRow(a, aTo);
  const one = { file: basename(aTo), as_kept: sha(aTo) === sha(a.key), nothing_beside: !existsSync(nandOf(aTo)) };
  // the 6230's, where this shell runs it and its NAND is in the cache beside its die
  const tikuBuild = opt("c", "rh12-v0550");
  const tiku = s0.firmwareImages.find((i) => i.why === null && i.key.includes(tikuBuild)) ?? null;
  let two = null;
  if (tiku !== null) {
    step("export-image: the 6230's image");
    const nor = join(dir, "RH-12 V 05.50.nor");
    await exportRow(tiku, nor);
    const listed = await memories(tiku.key);
    const back = await takenBack(tiku.product, [nor, nandOf(nor)], "Exported 6230");
    // a snapshot of that phone, its flash image from the snapshot's menu in its Snapshots
    step("export-image: a snapshot's flash image");
    const folder = (await state(p)).phone.folder;
    const before = filesUnder(folder, ".snap");
    await menu(p, "Emulator", "Save snapshot");
    await until(() => filesUnder(folder, ".snap").find((f) => !before.includes(f)) ?? null, 60000, "the snapshot");
    await closePhone(p);
    await phoneMenu(p, back.made.name, "Snapshots");
    const opener = '[role="dialog"] button[aria-label^="Actions for "]';
    const at = await settledCentre(p, opener, "");
    await p.click(at.x, at.y);
    const snapNor = join(dir, "Snapshot.nor");
    await savedAt(snapNor, async () => {
      const item = await settledCentre(p, '[role="menu"] [data-item="export-image"]', "");
      await p.click(item.x, item.y);
    });
    // the Snapshots sheet closed as a person closes it
    const esc = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };
    await until(
      async () => {
        if (!(await p.eval(`!!document.querySelector('[role="dialog"], [role="menu"]')`))) return true;
        await p.send("Input.dispatchKeyEvent", { type: "keyDown", ...esc });
        await p.send("Input.dispatchKeyEvent", { type: "keyUp", ...esc });
        return null;
      },
      10000,
      "the Snapshots sheet closed",
    );
    const snapBack = await takenBack(tiku.product, [snapNor, nandOf(snapNor)], "Snapshot 6230");
    await closePhone(p);
    two = {
      files: [basename(nor), basename(nandOf(nor))],
      listed_with_its_nand: listed === "NOR and NAND",
      nor_as_kept: sha(nor) === sha(tiku.key),
      nand_as_kept: sha(nandOf(nor)) === sha(nandOf(tiku.key)),
      one_image_with_its_nand: back.report?.images === 1 && back.report?.media === 1 && back.said === "NOR and NAND",
      starts_and_runs: back.running,
      snapshot_files: existsSync(nandOf(snapNor)) && statSync(snapNor).size === statSync(nor).size,
      snapshot_back_with_its_nand:
        snapBack.report?.images === 1 && snapBack.report?.media === 1 && snapBack.said === "NOR and NAND",
      snapshot_starts_and_runs: snapBack.running,
      reports: [back.report, snapBack.report],
    };
  }
  const checks = {
    one_file_as_kept: one.as_kept && one.nothing_beside,
    ...(two === null ? {} : Object.fromEntries(Object.entries(two).filter(([k]) => k !== "files" && k !== "reports"))),
  };
  return {
    ok: Object.values(checks).every(Boolean),
    checks,
    one,
    two: two ?? `no image of ${tikuBuild} in the cache that this shell runs (one built without tiku)`,
  };
}

/** *Phone content* of a phone with a memory card, its die in the cache as `--d BUILD` (a shell built with `wd2`, a 6230's
 *  with `tiku`): the walk of `card-content.mjs`, *Add files…* answered with `--card-files` by the host's dialog. */
async function test_card_content(p) {
  const build = opt("d", "rh51-v4.0421.4");
  if (shots) mkdirSync(shots, { recursive: true });
  const files = opt("card-files")?.split(",");
  return cardContentWalk(p, {
    device: "app",
    length: statSync(imageOf(await launcher(p), build).key).size,
    files,
    shots,
    start: async () => powerOnRow(p, (await phoneOf(p, build)).name),
    add: async (some = files) => {
      await p.host({ answer: [some] });
      await clickSettled(p, "[data-files-head] [data-add-files]", "");
    },
  });
}

const TESTS = {
  launcher: test_launcher,
  window: test_window,
  phone: test_phone,
  dialogs: test_dialogs,
  "import-names": test_import_names,
  "export-image": test_export_image,
  skin: test_skin,
  // The Skins page (`skin-library.mjs`): its files in and out by the host's dialogs, answered here
  "skin-library": async (p) => {
    const skin = opt("skin");
    if (!skin) return { ok: false, error: "skin-library needs --skin FILE (a .ngfxe-skin)" };
    const out = join(opt("out") ?? process.env.NGFXE_TEST_TMP ?? tmpdir(), "skin-library-exports");
    mkdirSync(out, { recursive: true });
    let n = 0;
    return skinLibrary(p, skin, {
      importFrom: async (path) => {
        await p.host({ answer: [[path]] });
        await press(p, "button", "Import…");
      },
      exportOf: async (id) => {
        const to = join(out, `${String(++n)}-${id}.ngfxe-skin`);
        await p.host({ answer: [[to]] });
        await written(to, () => press(p, `[data-skin-package="${id}"] button`, "Export"));
        return readFileSync(to);
      },
    });
  },
  // the editor's scenes (`skin-editor-scenes.mjs`) but the demo core's and the finger's: each copy exported where the
  // save dialog is answered, a package imported with the dialog answered; `--shots DIR` keeps their screens
  ...Object.fromEntries(
    Object.entries(EDITOR_SCENES)
      .filter(([name]) => !DEMO_SCENES.has(name) && !TOUCH_SCENES.has(name))
      .map(([name, run]) => [
        name,
        async (p) =>
          run(
            p,
            {
              ...desktopExports(p, `${name}-exports`),
              importFrom: async (path) => {
                await p.host({ answer: [[path]] });
                await press(p, "button", "Import…");
              },
            },
            { kind: "mouse", shots: opt("shots") },
          ),
      ]),
  ),
  lost: test_lost,
  fallback: test_fallback,
  content: test_content,
  drag: test_drag,
  images: test_images,
  build: test_build,
  dsp: test_dsp,
  links: test_links,
  media: test_media,
  sounds: test_sounds,
  "pop-port": test_pop_port,
  "card-content": test_card_content,
  close: test_close,
};

async function main() {
  for (const t of tests) {
    if (!TESTS[t]) {
      console.error(`no test ${t} (${Object.keys(TESTS).join(", ")})`);
      process.exit(2);
    }
  }
  const t0 = Date.now();
  // the journeys' checks were written on HLE: they start as a person who kept it does (`dsp.toml`'s `hle`; the phone's
  // own DSP code is the launcher's default where nothing is kept, and the only one of `card-content`'s phones)
  if (data && !existsSync(join(data, "config", "dsp.toml"))) {
    mkdirSync(join(data, "config"), { recursive: true });
    writeFileSync(join(data, "config", "dsp.toml"), `dsp = "${tests.includes("card-content") ? "lle" : "hle"}"\n`);
  }
  const shell = startShell();
  shellNow = shell;
  let exitedEarly = false;
  void shell.exited.then(() => {
    exitedEarly = true;
  });
  let failed = 0;
  let p = null;
  let ready = null;
  /** The page's "ngfxe:" warnings since the last scene's result. */
  const warnings = [];
  try {
    p = await attach();
    // the page's own warnings (its core's: "ngfxe: …", a message lost on its way), kept with each scene's result
    p.cdp.on((msg) => {
      if (msg.method !== "Runtime.consoleAPICalled" || msg.params?.type !== "warning") return;
      const text = (msg.params.args ?? []).map((a) => a.value ?? a.description).join(" ");
      if (text.startsWith("ngfxe:")) warnings.push(text);
    });
    // the app started: its test hooks there, the launcher's images identified, the page ready for input
    await launcher(p);
    ready = await inputReady(p);
    for (const t of tests) {
      const t1 = Date.now();
      step(t);
      let r;
      try {
        r = await TESTS[t](p);
      } catch (e) {
        r = { ok: false, error: e instanceof Error ? e.message : String(e) };
        await keep(p, `${t}-failed`).catch(() => null);
      }
      r.errors = p.errors.splice(0);
      if (r.errors.length > 0) r.ok = false;
      // warnings are no failure: kept for the reading
      if (warnings.length > 0) r.warnings = warnings.splice(0);
      // what the drivers did that no check asks of them (a menu opened again after the window lost focus)
      if (driveNotes.length > 0) r.notes = driveNotes.splice(0);
      if (!r.ok) failed++;
      console.log(JSON.stringify({ test: t, seconds: Math.round((Date.now() - t1) / 100) / 10, ...r }));
    }
  } catch (e) {
    failed++;
    console.log(
      JSON.stringify({
        test: "shell",
        ok: false,
        error: e instanceof Error ? e.message : String(e),
        shell: shell.tail(),
      }),
    );
  }
  // the window closed as a person closes it: the core ended, its phone's state written (by the close test itself where
  // it ran: the shell has exited)
  let closed = exitedEarly;
  if (p && !exitedEarly) {
    // not awaited: the page goes with the window, before the command could answer
    await p
      .eval(`window.__TAURI_INTERNALS__.invoke("test_host", { request: { quit: true } }); true`)
      .catch((e) => step(`quit: ${e.message}`));
    closed = await Promise.race([shell.exited.then(() => true), sleep(60000).then(() => false)]);
  }
  // the page let go: its web view's hang watch ended (a capture under way finished), its connection closed
  if (p) await p.close();
  if (!closed) shell.proc.kill();
  console.log(
    JSON.stringify({
      summary: { tests: tests.length, failed, closed, seconds: Math.round((Date.now() - t0) / 100) / 10, ready },
      webview: p?.product ?? null,
    }),
  );
  process.exit(failed === 0 ? 0 : 1);
}

await main();
