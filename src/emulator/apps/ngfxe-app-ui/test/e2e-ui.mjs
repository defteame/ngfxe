// SPDX-License-Identifier: MPL-2.0
// The design system's browser scenes, run by `./e2e.mjs` on its page and options, on the demo core (`?core=demo`: every
// page state with no die), at a desktop's width under a mouse and a phone's under a finger (`docs/architecture/ui.md`):
// - `kit`: the gallery (`?view=kit`), every component in both densities, audited; `--shots DIR` keeps it in both themes
//   with its overlays open;
// - `audit`: every page (Home, a phone instance's menu, a model's page and its tabs, the new-phone dialog, the Skins
//   page, the skin editor at its flag, the running phone in each shell, Stop) audited by `./ui-audit.mjs` on a desktop
//   and a phone: nothing found;
// - `touch-ui`: what a finger meets: action sheets with 44 px rows, tabs taken by a tap, the new-phone dialog docked at
//   the bottom, the running phone's sheet with five tabs and the key map under its head's ⋯;
// - `jank`: the phone's window under a 4× slower CPU (Home scrolled, a model's page, the menu's sheet, a dialog): no
//   layout shift, frames over 20 ms counted;
// - `toasts`: a toast over the running phone at Fit, on desktop and phone windows, never over a key or a screen; in the
//   full screen, and beside a phone on its side, a notice is held (the bars' arrow counts it) and only an error is
//   drawn, the bars away still and their arrow free; a toast that stays, with *Settings* opened over it, steps aside
//   once and stands over none of its rows;
// - `motion`: what moves keeps its continuity at every frame: the phone's bar hidden and shown (its arrow and the tab
//   at one place, the stage taking the bar's room, the phone easing, never jumping), the desktop's panel (the dock's
//   room changed at the first frame, the panel moving in one piece within two frames of the press), the Privacy
//   dialog's open and close, the full screen and the size steps, on a drawn phone and on one whose lid has a button
//   beside it: display, case, keys, signs and that button each from where it stood;
// - `rings`: the keyboard's focus ring in each theme and mode (2 px at least, at 3:1 on its ground) on Home's top bar,
//   a dialog's buttons, a menu's items, the rail and the sheet's tabs;
// - `ring-room`, `offer-room`, `offer-android`, `line-room`, `narrower`, `scheme`, `press-fill`: see their functions.

import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { pngPixels } from "../../../../../tools/browser/png.mjs";
import { barBack, centre, closeView, LIST, LIST_ITEM, openView, settledCentre, state } from "./drive.mjs";
import { auditProblems, UI_AUDIT } from "./ui-audit.mjs";

/** A desktop's window (a mouse) and a phone's (a finger). Headless Chrome reports no pointer and no hover of its own:
 *  a desktop's page is given a mouse's (`MOUSE`, Blink's settings: a fine pointer that hovers). */
const DESK = { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false };
const MOUSE = "--blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2";
const PHONE = { width: 390, height: 844, deviceScaleFactor: Number(process.env.NGFXE_DSF ?? 3), mobile: true };

/** The skin editor's known audit findings, set aside on its page alone (none, on a desktop or under a finger). Any
 *  other finding there fails, and so does a listed one no longer found, until it is taken off the list. */
const EDITOR_AS_IT_IS = {
  desktop: [],
  phone: [],
};

/** Home's phone rows, a selector. */
const PHONE_ROWS = `${LIST}[aria-label="Phone instances"] > ${LIST_ITEM}`;

/** A page's findings (`auditProblems`) less those `listed`, each listed one no longer found reported, and how many were
 *  set aside. */
function besides(found, listed) {
  const left = found.filter((f) => !listed.includes(f));
  const gone = listed.filter((f) => !found.includes(f)).map((f) => `listed, no longer found (take it off): ${f}`);
  return { problems: [...left, ...gone], aside: found.length - left.length };
}

/** The scenes, on `page` (a fresh profile's page, `./e2e.mjs`'s), `opt` (its options) and the app's address. */
export function uiScenes({ page, opt, url, withQuery }) {
  const demo = (more = {}) => {
    let at = withQuery(url, "core", "demo");
    for (const [k, v] of Object.entries(more)) at = withQuery(at, k, v);
    return at;
  };
  const shotsDir = () => {
    const d = opt("--shots");
    if (d) mkdirSync(d, { recursive: true });
    return d;
  };
  const keep = async (p, name) => {
    const d = shotsDir();
    if (!d) return;
    const { data } = await p.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(join(d, `${name}.png`), Buffer.from(data, "base64"));
  };
  /** A page on the demo core: a desktop's (a mouse, the window's own size) or a phone's (a finger). */
  const open = (phone, more = {}) =>
    page({
      at: demo(more),
      ...(phone ? { viewport: PHONE } : { extra: [`--window-size=${DESK.width},${DESK.height}`, MOUSE] }),
    });
  const tap = async (p, at) => {
    await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: at.x, y: at.y }] });
    await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  };
  const press = async (p, phone, selector, text = "") => {
    const at = await centre(p, selector, text);
    if (phone) await tap(p, at);
    else await p.click(at.x, at.y);
    await sleep(450);
  };
  const audit = async (p) => JSON.parse(await p.eval(UI_AUDIT));
  const escape = async (p) => {
    await p.send("Input.dispatchKeyEvent", {
      type: "keyDown",
      key: "Escape",
      code: "Escape",
      windowsVirtualKeyCode: 27,
    });
    await p.send("Input.dispatchKeyEvent", { type: "keyUp", key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 });
    await sleep(400);
  };
  const has = (p, sel) => p.eval(`!!document.querySelector(${JSON.stringify(sel)}) || null`);
  /** The running phone's view, in either shell. */
  const running = (p) => has(p, "[data-phone-keys]");
  /** Asks for Stop by the way Home (it asks as Stop asks): the desktop's top bar's, or on a phone's window the menu
   *  sheet's (opened first). */
  const stopPhone = async (p, finger) => {
    await barBack(p);
    const shown = await p.eval(`(() => {
      const b = document.querySelector('[data-top-bar] [data-way-home]');
      return !!b && b.getBoundingClientRect().width > 0;
    })()`);
    if (!shown) {
      await press(p, finger, '[data-menu-toggle="controls"]');
      // the sheet risen to its detent: its Home where a finger's tap lands on it
      const at = await settledCentre(p, '[data-menu="sheet"] [data-way-home]');
      await tap(p, at);
      await sleep(450);
      return;
    }
    await press(p, finger, "[data-top-bar] [data-way-home]");
  };

  async function kit() {
    const out = { boards: {}, shots: [] };
    for (const theme of ["dark", "light"]) {
      const { b, p, errors } = await page({ at: demo({ view: "kit" }), extra: ["--window-size=1600,1000", MOUSE] });
      try {
        await p.eval(`(() => { document.documentElement.dataset.mode = ${JSON.stringify(theme)}; })()`);
        await until(() => has(p, "[data-board='comfortable']"), 20000, "the gallery");
        await sleep(500);
        const a = await audit(p);
        out.boards[theme] = auditProblems(a);
        if (shotsDir()) {
          const h = await p.eval("document.documentElement.scrollHeight");
          await p.send("Emulation.setDeviceMetricsOverride", {
            width: 1600,
            height: h,
            deviceScaleFactor: 1,
            mobile: false,
          });
          await sleep(600);
          await keep(p, `kit-${theme}`);
          await p.send("Emulation.clearDeviceMetricsOverride");
          await sleep(400);
          for (const [board, what] of [
            ["compact", "menu"],
            ["comfortable", "menu"],
            ["compact", "dialog"],
            ["comfortable", "alert"],
          ]) {
            await press(p, false, `[data-density="${board}"] [data-gallery-open="${what}"]`);
            await keep(p, `kit-${board}-${what}-${theme}`);
            out.shots.push(`kit-${board}-${what}-${theme}`);
            await escape(p);
          }
        }
        out.errors = [...(out.errors ?? []), ...errors];
      } finally {
        await b.close();
      }
    }
    return { ok: Object.values(out.boards).every((x) => x.length === 0) && (out.errors ?? []).length === 0, ...out };
  }

  async function auditPages() {
    const out = {};
    // what was set aside on each page (`EDITOR_AS_IT_IS`)
    const aside = {};
    for (const phone of [false, true]) {
      const tag = phone ? "phone" : "desktop";
      // the skin editor's flag on, so its page is audited too (it changes no other page)
      const { b, p, errors } = await open(phone, { "flag.skins.editor": "on" });
      const look = async (name, listed = []) => {
        await sleep(400);
        const a = await audit(p);
        const r = besides(auditProblems(a), listed);
        out[`${tag} ${name}`] = r.problems;
        aside[`${tag} ${name}`] = r.aside;
        await keep(p, `audit-${tag}-${name}`);
      };
      try {
        await look("home");
        await press(p, phone, 'button[aria-label^="Actions for"]');
        await look("instance-menu");
        await escape(p);
        await press(p, phone, 'button[data-product="AB-12"]');
        await until(() => has(p, "[data-images]"), 15000, "the model's images");
        await look("model-images");
        await press(p, phone, 'li[data-ready="here"] button[data-start-new]');
        await until(() => has(p, "[data-new-phone]"), 10000, "the new phone's dialog");
        await look("configure-and-start");
        await escape(p);
        await press(p, phone, '[data-view="package"]');
        await look("model-files");
        await press(p, phone, "header button", "All phones");
        await until(async () => ((await state(p))?.route === "home" ? true : null), 10000, "Home");
        // the skin editor on the demo core's built-in package (the Skins page's Edit), the core's check answered:
        // editable on the desktop's window, read-only on the phone's
        await press(p, phone, 'button[aria-label="Skin editor"]');
        await until(() => has(p, "#ngfxe-skins-h"), 15000, "the skin library");
        await until(() => has(p, '[data-skin-package="demo-phone"] [data-skin-tile] img'), 15000, "a skin's tile");
        await look("skins");
        await press(p, phone, '[data-skin-package="demo-phone"] button', "Edit");
        await until(() => has(p, "[data-skin-canvas] image"), 15000, "the skin editor's picture");
        await until(() => has(p, "section[data-skin-checklist][data-checked]"), 15000, "the skin editor's check");
        await look("skin-editor", EDITOR_AS_IT_IS[tag]);
        await press(p, phone, 'button[aria-label="Back to Skin editor"]');
        await until(() => has(p, "#ngfxe-skins-h"), 15000, "the skin library again");
        await press(p, phone, "header button", "All phones");
        await until(async () => ((await state(p))?.route === "home" ? true : null), 10000, "Home again");
        await press(p, phone, 'button[aria-label="Start Demo phone"]');
        await until(() => running(p), 30000, "the running phone");
        await sleep(1500);
        await look("phone");
        if (phone) {
          // the phone's shell: its menu's sheet, its head and its sections
          await press(p, true, '[data-menu-toggle="controls"]');
          await until(() => has(p, '[data-menu="sheet"]'), 10000, "the menu's sheet");
          await sleep(500);
          await look("phone-menu");
        }
        await stopPhone(p, phone);
        await until(() => has(p, "[data-stop-dialog]"), 10000, "Stop's dialog");
        await look("stop");
        out[`${tag} errors`] = errors;
      } finally {
        await b.close();
      }
    }
    const problems = Object.entries(out).flatMap(([k, v]) => v.map((x) => `${k}: ${x}`));
    return { ok: problems.length === 0, problems: problems.slice(0, 40), found: problems.length, aside };
  }

  async function touchUi() {
    const { b, p, errors } = await open(true);
    const r = {};
    try {
      // a phone instance's menu: an action sheet from the bottom, 44 px rows, Cancel apart and closing it
      await press(p, true, 'button[aria-label^="Actions for"]');
      r.sheet = await p.eval(`(() => {
        const s = document.querySelector('[data-slot="menu-sheet"]');
        if (!s) return null;
        const b = s.getBoundingClientRect();
        const rows = [...s.querySelectorAll('[role="menuitem"]')].map((x) => Math.round(x.getBoundingClientRect().height));
        return { bottom: Math.round(innerHeight - b.bottom), width: Math.round(b.width), rows, dropdown: !!document.querySelector('[data-slot="dropdown-menu-content"]') };
      })()`);
      await press(p, true, '[data-slot="menu-sheet-cancel"]');
      // gone once its motion out is done (a loaded host draws it later)
      r.closed = await until(
        async () => !(await p.eval(`!!document.querySelector('[data-slot="menu-sheet"]')`)) || null,
        2000,
        "the action sheet closed",
      ).then(
        () => true,
        () => false,
      );
      // a model's card and its page's tabs, by a tap once the sheet and its scrim are gone (a tap on a closing sheet's
      // scrim is the sheet's), retried where the first did not land
      await until(
        async () =>
          !(await p.eval(`!!document.querySelector('[data-slot="menu-sheet"], [data-slot="menu-sheet-overlay"]')`)),
        5000,
        "the action sheet gone",
      );
      for (let i = 0; i < 2 && (await state(p))?.route !== "model"; i++) {
        await press(p, true, 'button[data-product="AB-12"]');
        await until(async () => ((await state(p))?.route === "model" ? true : null), 5000, "the model's page").catch(
          () => null,
        );
      }
      r.model = (await state(p))?.route === "model";
      // its tabs once the page has come (a production build loads the model's page as it opens)
      await until(() => has(p, '[data-view="package"]'), 15000, "the model page's tabs");
      await press(p, true, '[data-view="package"]');
      r.files = await p.eval(
        `document.querySelector('[data-view="package"]')?.getAttribute("data-state") === "active"`,
      );
      await press(p, true, '[data-view="image"]');
      // a flash image's Start: the new-phone dialog, a sheet docked at the bottom, full width
      await until(() => has(p, 'li[data-ready="here"] button[data-start-new]'), 15000, "an image here");
      await press(p, true, 'li[data-ready="here"] button[data-start-new]');
      await until(() => has(p, "[data-new-phone]"), 10000, "the new phone's dialog");
      await sleep(500);
      r.dialog = await p.eval(`(() => {
        const d = document.querySelector('[data-new-phone]').getBoundingClientRect();
        return { bottom: Math.round(innerHeight - d.bottom), width: Math.round(d.width), window: innerWidth };
      })()`);
      await keep(p, "touch-configure-and-start");
      r.errors = errors;
    } finally {
      await b.close();
    }
    // the running phone's sheet under a finger: five tabs, its head's ← All phones and ⋯ one height on one row, the key
    // map the ⋯'s Keyboard map — the Keyboard section in the sheet
    {
      const { b: b2, p: q, errors: errors2 } = await open(true);
      try {
        await until(() => has(q, 'button[aria-label="Start Demo phone"]'), 15000, "Home");
        await press(q, true, 'button[aria-label="Start Demo phone"]');
        await until(() => running(q), 30000, "the running phone");
        await sleep(800);
        await press(q, true, '[data-menu-toggle="controls"]');
        await until(() => has(q, '[data-menu="sheet"]'), 10000, "the menu's sheet");
        await settledCentre(q, '[data-menu="sheet"] [data-sheet-more]');
        r.sheetHead = await q.eval(`(() => {
          const s = document.querySelector('[data-menu="sheet"]');
          const box = (e) => { const b = e.getBoundingClientRect(); return { l: b.left, r: b.right, t: b.top, h: b.height, mid: b.top + b.height / 2 }; };
          const head = box(s.querySelector('[data-slot="panel-header"]'));
          const home = box(s.querySelector('[data-way-home]'));
          const more = box(s.querySelector('[data-sheet-more]'));
          return {
            tabs: [...s.querySelectorAll('[role=tab]')].map((t) => t.dataset.section),
            heights: [Math.round(home.h), Math.round(more.h)],
            centred: Math.abs(home.mid - more.mid) < 1 && Math.abs(home.mid - head.mid) < 1.5,
            gap: Math.round(more.l - home.r),
          };
        })()`);
        await press(q, true, '[data-menu="sheet"] [data-sheet-more]');
        await until(() => has(q, '[role="menuitem"]'), 5000, "the ⋯'s items");
        await sleep(400);
        // the sections that are no tab are the ⋯'s
        r.logs = await q.eval(
          `[...document.querySelectorAll('[role="menuitem"]')].some((i) => i.textContent.trim() === "Logs")`,
        );
        await press(q, true, '[role="menuitem"]', "Keyboard map");
        r.keymap = await until(
          () => has(q, '[data-menu="sheet"] [data-section-body="keyboard"]'),
          5000,
          "the Keyboard section in the sheet",
        ).then(
          () => true,
          () => false,
        );
        await keep(q, "touch-sheet-keyboard-map");
        r.errors2 = errors2;
      } finally {
        await b2.close();
      }
    }
    const ok =
      r.sheet !== null &&
      r.sheet.dropdown === false &&
      r.sheet.bottom <= 8 &&
      r.sheet.rows.length > 0 &&
      r.sheet.rows.every((h) => h >= 44) &&
      r.closed &&
      r.model &&
      r.files &&
      r.dialog.bottom === 0 &&
      r.dialog.width === r.dialog.window &&
      r.errors.length === 0 &&
      r.sheetHead?.tabs.join() === "actions,files,config,snapshots,status" &&
      r.sheetHead.heights[0] === r.sheetHead.heights[1] &&
      r.sheetHead.centred &&
      r.sheetHead.gap >= 4 &&
      r.keymap === true &&
      r.logs === true &&
      r.errors2.length === 0;
    return { ok, ...r };
  }

  async function jank() {
    // the shifts and the frames, watched from the page's first moment
    const preload = `
      window.__ui = { shift: 0, shifts: [], frames: [], long: [], recording: false, since: 0 };
      try {
        new PerformanceObserver((l) => {
          // a frame that began in the segment (an entry comes after its frame: one of the start's work, said late, is
          // not the segment's)
          for (const e of l.getEntries())
            if (window.__ui.recording && e.startTime >= window.__ui.since) window.__ui.long.push(Math.round(e.duration));
        }).observe({ type: "long-animation-frame", buffered: false });
      } catch {}
      try {
        new PerformanceObserver((l) => {
          for (const e of l.getEntries()) if (!e.hadRecentInput) {
            window.__ui.shift += e.value;
            window.__ui.shifts.push(e.value);
          }
        }).observe({ type: "layout-shift", buffered: true });
      } catch {}
      (function tick(last) {
        requestAnimationFrame((t) => {
          if (window.__ui.recording && last !== null) window.__ui.frames.push(t - last);
          tick(window.__ui.recording ? t : null);
        });
      })(null);`;
    const { b, p, errors } = await page({ at: demo(), viewport: PHONE, preload });
    const r = { segments: {} };
    try {
      await p.send("Emulation.setCPUThrottlingRate", { rate: Number(process.env.NGFXE_JANK_RATE ?? 4) });
      await sleep(1500);
      /** The frames of what `act` does, as one segment. */
      const segment = async (name, act) => {
        await p.eval(
          "window.__ui.frames = []; window.__ui.long = []; window.__ui.since = performance.now(); window.__ui.recording = true",
        );
        await act();
        await sleep(200);
        await p.eval("window.__ui.recording = false");
        const frames = (await p.eval("window.__ui.frames")).slice().sort((x, y) => x - y);
        const long = await p.eval("window.__ui.long");
        // the main thread's long frames (over 50 ms of work: the browser's own measure, whatever the headless clock's
        // pace) and the frame intervals as drawn
        r.segments[name] = {
          long: long.length,
          longest: Math.max(0, ...long),
          frames: frames.length,
          p95: Math.round(frames[Math.floor(frames.length * 0.95)] ?? 0),
          over20: frames.filter((f) => f > 20).length,
        };
      };
      // Home scrolled down and up, as a thumb does
      await segment("scroll", async () => {
        for (let i = 0; i < 2; i++) {
          await p.send("Input.synthesizeScrollGesture", {
            x: 195,
            y: 600,
            yDistance: -500,
            speed: 1200,
            gestureSourceType: "touch",
          });
          await p.send("Input.synthesizeScrollGesture", {
            x: 195,
            y: 300,
            yDistance: 500,
            speed: 1200,
            gestureSourceType: "touch",
          });
        }
      });
      // the menu's sheet, in and out
      await segment("sheet", async () => {
        await press(p, true, 'button[aria-label^="Actions for"]');
        await sleep(400);
        await press(p, true, '[data-slot="menu-sheet-cancel"]');
      });
      // a model's page and its tabs (a page drawn: its frames said, not held to the budget)
      await segment("page", async () => {
        await press(p, true, 'button[data-product="AB-12"]');
        await sleep(600);
        await press(p, true, '[data-view="package"]');
        await press(p, true, '[data-view="image"]');
      });
      await until(() => has(p, 'li[data-ready="here"] button[data-start-new]'), 15000, "an image here");
      // a dialog, docked as a sheet
      await segment("dialog", async () => {
        await press(p, true, 'li[data-ready="here"] button[data-start-new]');
        await sleep(800);
      });
      const ui = await p.eval("window.__ui");
      r.cls = Math.round(ui.shift * 10000) / 10000;
      r.shifts = ui.shifts.length;
      r.errors = errors;
    } finally {
      await b.close();
    }
    // held: no shift at all and no long frame while a thumb scrolls; the rest reported
    return { ok: r.cls === 0 && r.segments.scroll?.long === 0 && r.errors.length === 0, ...r };
  }

  /** Where a toast stands over the running phone as laid out: the toasts shown, the boxes of the phone's keys and
   *  screens under any of them (from the presenter's scene), the top bar's band, whether a press at the phone's bar's
   *  View button reaches it (`view_reached`, null with no such button), the full screen's state, the size. */
  const toastFacts = (p) =>
    p.eval(`(() => {
      const sc = window.__ngfxe.scene();
      const ph = window.__ngfxe.state().phone;
      if (!sc || !ph) return null;
      const boxOf = (sh) => {
        if (sh.rect) return sh.rect;
        if (sh.ellipse) return sh.ellipse;
        const xs = sh.polygon.map((q) => q[0]);
        const ys = sh.polygon.map((q) => q[1]);
        return { x: Math.min(...xs), y: Math.min(...ys), w: Math.max(...xs) - Math.min(...xs), h: Math.max(...ys) - Math.min(...ys) };
      };
      const [ox, oy] = sc.origin;
      const marks = [];
      for (const it of sc.scene.items) {
        for (const pl of it.places) if ("key" in pl) marks.push(["key " + pl.key, boxOf(pl.shape)]);
        for (const d of it.screens) marks.push(["screen", d.box]);
      }
      const toasts = [...document.querySelectorAll("[data-sonner-toast]")]
        .filter((t) => t.dataset.visible !== "false")
        .map((t) => t.getBoundingClientRect());
      const over = (t) =>
        marks.filter(([, k]) => ox + k.x < t.right && t.left < ox + k.x + k.w && oy + k.y < t.bottom && t.top < oy + k.y + k.h);
      const under = toasts.flatMap((t) => over(t).map(([what]) => what));
      const bar = (document.querySelector("[data-toast-band]") ?? document.querySelector("header"))?.getBoundingClientRect();
      // the first toast's own box in a phone's two lanes (just above the bar, along the stage's top), whether each
      // would keep clear of every key and screen
      const t0 = toasts[0];
      const clearAt = (top) =>
        over({ left: t0.left, right: t0.left + t0.width, top, bottom: top + t0.height }).length === 0;
      const lanes = t0 && bar ? { foot: clearAt(bar.top - 4 - t0.height), top: clearAt(8) } : null;
      // the page's own place at the top (a finger's page: under its top bar's height)
      const probe = document.createElement("div");
      probe.style.cssText = "position:fixed;left:0;width:1px;height:1px;visibility:hidden;top:calc(env(safe-area-inset-top, 0px) + var(--toast-under-bar))";
      document.body.append(probe);
      const pageTop = Math.round(probe.getBoundingClientRect().top);
      probe.remove();
      // a press at the phone's bar's View button: the button's, even under a toast across the bar (a press there
      // outside the toast's own buttons is the bar's)
      const view = document.querySelector("[data-phone-controls] [data-stage-view]");
      const vr = view?.getBoundingClientRect();
      const shown = vr && vr.width > 0;
      const viewAt = shown ? document.elementFromPoint(vr.left + vr.width / 2, vr.top + vr.height / 2) : null;
      const viewReached = shown ? view.contains(viewAt) : null;
      return {
        toasts: toasts.map((r) => [r.left, r.top, r.width, r.height].map(Math.round)),
        marks: marks.length,
        under,
        lanes,
        page_top: pageTop,
        view_reached: viewReached,
        bar: bar ? [Math.round(bar.top), Math.round(bar.bottom)] : null,
        immersive: document.querySelector("[data-immersive]")?.dataset.immersive ?? null,
        size: ph.size,
        scale: ph.scale,
      };
    })()`);

  /** Ctrl and a letter, as the window's shortcuts take them. */
  const ctrl = async (p, key, code, vk) => {
    await p.send("Input.dispatchKeyEvent", {
      type: "keyDown",
      key: "Control",
      code: "ControlLeft",
      windowsVirtualKeyCode: 17,
      modifiers: 2,
    });
    await p.send("Input.dispatchKeyEvent", { type: "keyDown", key, code, windowsVirtualKeyCode: vk, modifiers: 2 });
    await p.send("Input.dispatchKeyEvent", { type: "keyUp", key, code, windowsVirtualKeyCode: vk, modifiers: 2 });
    await p.send("Input.dispatchKeyEvent", {
      type: "keyUp",
      key: "Control",
      code: "ControlLeft",
      windowsVirtualKeyCode: 17,
    });
  };

  async function toasts() {
    // the desktop's windows (a mouse; the menu docked and as its rail) and its full screen, a phone's upright and turned
    // (a finger); the demo's drawn phone and photo, at Fit
    const WINDOWS = [
      { tag: "desktop-1440", view: { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false } },
      { tag: "desktop-1024", view: { width: 1024, height: 768, deviceScaleFactor: 1, mobile: false } },
      { tag: "desktop-1024-rail", view: { width: 1024, height: 768, deviceScaleFactor: 1, mobile: false }, rail: true },
      { tag: "phone-390", view: PHONE, finger: true },
      { tag: "phone-375", view: { ...PHONE, width: 375, height: 667 }, finger: true },
      { tag: "phone-844-turned", view: { ...PHONE, width: 844, height: 390 }, finger: true },
      {
        tag: "desktop-1440-immersive",
        view: { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false },
        immersive: true,
      },
    ];
    const out = [];
    for (const w of WINDOWS) {
      const preload = `try {
        localStorage.setItem("ngfxe.immersive", ${JSON.stringify(w.immersive ? "on" : "off")});
        ${w.rail ? `localStorage.setItem("ngfxe.menu", "collapsed");` : ""}
      } catch {}`;
      const { b, p, errors } = await page({
        at: w.immersive ? demo({ fail: "snapshot" }) : demo(),
        preload,
        ...(w.finger ? { viewport: w.view } : { extra: [`--window-size=${w.view.width},${w.view.height}`, MOUSE] }),
      });
      try {
        if (!w.finger) await p.send("Emulation.setDeviceMetricsOverride", w.view);
        for (const name of ["Demo phone", "Everyday phone"]) {
          await press(p, w.finger, `button[aria-label="Start ${name}"]`);
          await until(() => running(p), 30000, "the running phone");
          await sleep(1800);
          if (w.immersive) {
            // the bars that the phone before was stopped with stay as the arrow has them
            if (await p.eval(`document.querySelector("[data-immersive]")?.dataset.immersive === "barred"`))
              await press(p, w.finger, "[data-bar-toggle]");
            await until(
              () => p.eval(`document.querySelector("[data-immersive]")?.dataset.immersive === "on" || null`),
              10000,
              "the bars away",
            );
          }
          if (!w.immersive) {
            // a toast: the screenshot's, as Ctrl+P takes one (a download said)
            await ctrl(p, "p", "KeyP", 80);
            await until(() => has(p, "[data-sonner-toast]"), 10000, "the screenshot's toast");
            await sleep(900);
            const f = await toastFacts(p);
            await keep(p, `toast-${w.tag}-${name.split(" ")[0].toLowerCase()}`);
            const ok =
              f !== null && f.toasts.length > 0 && f.size === "fit" && f.under.length === 0 && f.view_reached !== false;
            out.push({ window: w.tag, phone: name, ok, ...f });
          } else {
            // the phone full screen: a notice (two screenshots') held, nothing drawn, the bar away, its arrow's badge
            // counting it; then an error (a snapshot the demo fails to save) is a toast in its lane, the bar still away
            // and its arrow free to press
            const badge = () =>
              p.eval(`document.querySelector("[data-bar-corner] [data-held-notices]")?.dataset.heldNotices ?? "0"`);
            const counts = [];
            const drawn = [];
            for (let i = 0; i < 2; i++) {
              await ctrl(p, "p", "KeyP", 80);
              await until(async () => ((await badge()) === String(i + 1) ? true : null), 10000, "the arrow's badge");
              await sleep(900);
              counts.push(await badge());
              drawn.push(await p.eval(`document.querySelectorAll("[data-sonner-toast]").length`));
            }
            const quiet = await toastFacts(p);
            await keep(p, `toast-${w.tag}-${name.split(" ")[0].toLowerCase()}-held`);
            await ctrl(p, "s", "KeyS", 83);
            await until(() => has(p, "[data-sonner-toast][data-type='error']"), 10000, "the error's toast");
            await sleep(900);
            const f = await toastFacts(p);
            await keep(p, `toast-${w.tag}-${name.split(" ")[0].toLowerCase()}-error`);
            const arrow = await p.eval(`(() => {
              const e = document.querySelector("[data-bar-toggle]");
              const r = e.getBoundingClientRect();
              return { away: e.closest("[data-bar-corner]").hasAttribute("data-away"),
                free: e.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)) };
            })()`);
            const ok =
              quiet !== null &&
              quiet.toasts.length === 0 &&
              quiet.immersive === "on" &&
              counts.join(",") === "1,2" &&
              drawn.every((n) => n === 0) &&
              f !== null &&
              f.toasts.length === 1 &&
              f.size === "fit" &&
              f.immersive === "on" &&
              arrow.away &&
              arrow.free &&
              f.under.length === 0;
            out.push({ window: w.tag, phone: name, ok, held: { counts, drawn, bars: quiet?.immersive }, ...f });
          }
          // its toasts gone in their own time (removing a toast's node from under the page's tree breaks it when its
          // time is up), the pointer parked off them (a toast keeps while the pointer is over it); an error stays until
          // it is closed, as a person closes it: its ×
          if (!w.finger) await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 1, y: 1 });
          if (await has(p, "[data-sonner-toast][data-type='error'] [data-close-button]")) {
            await press(p, w.finger, "[data-sonner-toast][data-type='error'] [data-close-button]");
          }
          await until(
            () => p.eval(`!document.querySelector("[data-sonner-toast]") || null`),
            20000,
            "the toasts gone",
          ).catch(async (e) => {
            const left = await p.eval(
              `JSON.stringify([...document.querySelectorAll("[data-sonner-toast]")].map((t) => ({ type: t.dataset.type, words: (t.textContent ?? "").slice(0, 80), hovered: t.matches(":hover") })))`,
            );
            throw new Error(`${e.message} (${w.tag}, ${name}: ${left})`);
          });
          await stopPhone(p, w.finger);
          await until(() => has(p, "[data-stop-dialog]"), 10000, "Stop's dialog");
          await press(p, w.finger, `[data-stop-dialog] [data-stop-choice="now"]`);
          // Home again, the phone's view gone (Home's route is the page's under the phone's view too)
          await until(
            async () => ((await state(p))?.route === "home" && !(await has(p, "[data-phone-keys]")) ? true : null),
            20000,
            "Home again",
          );
          await sleep(600);
        }
        out.push({ window: w.tag, errors });
      } finally {
        await b.close();
      }
    }
    const rows = out.filter((r) => r.phone);
    const menu = await toastAndMenu();
    const side = await toastOnSide();
    return {
      ok:
        rows.length === 2 * WINDOWS.length &&
        rows.every((r) => r.ok) &&
        menu.ok &&
        side.every((s) => s.ok) &&
        out.every((r) => (r.errors ?? []).length === 0),
      rows,
      menu,
      side,
    };
  }

  /** A toast that stays (the error of a snapshot the demo fails to save) and *Settings* opened over its place: it steps
   *  aside in one move, stands over nothing of the menu, and stays there as the menu closes. The window is a narrower
   *  desktop's, where the toast stands under the top bar at its right, as a longer notice does on a wider one: a short
   *  one there fits in the bar, clear of the menu. */
  async function toastAndMenu() {
    const view = { width: 900, height: 820, deviceScaleFactor: 1, mobile: false };
    const { b, p, errors } = await page({
      at: demo({ fail: "snapshot" }),
      extra: [`--window-size=${view.width},${view.height}`, MOUSE],
    });
    const places = () => p.eval(`window.__places`);
    try {
      await p.send("Emulation.setDeviceMetricsOverride", view);
      await press(p, false, 'button[aria-label="Start Demo phone"]');
      await until(() => running(p), 30000, "the running phone");
      await sleep(1800);
      await ctrl(p, "s", "KeyS", 83);
      await until(() => has(p, "[data-sonner-toast][data-type='error']"), 10000, "the error's toast");
      await sleep(900);
      // every place it stands in from now on, read at each frame
      await p.eval(`(() => {
        const at = () => {
          const r = document.querySelector("[data-sonner-toast]")?.getBoundingClientRect();
          return r ? [r.left, r.top, r.width, r.height].map(Math.round) : null;
        };
        window.__places = [at()];
        const look = () => {
          const now = at();
          if (JSON.stringify(now) !== JSON.stringify(window.__places.at(-1))) window.__places.push(now);
          requestAnimationFrame(look);
        };
        requestAnimationFrame(look);
      })()`);
      await press(p, false, 'header button[aria-label="Settings"]');
      const menuBox = await until(
        () =>
          p.eval(`(() => {
            const r = document.querySelector('[role="menu"][data-state="open"]')?.getBoundingClientRect();
            return r ? [r.left, r.top, r.width, r.height].map(Math.round) : null;
          })()`),
        10000,
        "the Settings menu",
      );
      await sleep(600);
      await keep(p, "toast-menu-900");
      const opened = await places();
      await p.send("Input.dispatchKeyEvent", { type: "keyDown", key: "Escape", code: "Escape" });
      await p.send("Input.dispatchKeyEvent", { type: "keyUp", key: "Escape", code: "Escape" });
      await until(() => p.eval(`!document.querySelector('[role="menu"]') || null`), 10000, "the menu gone");
      await sleep(400);
      const closed = await places();
      const [from, to] = opened;
      const over = (t) =>
        t[0] < menuBox[0] + menuBox[2] &&
        menuBox[0] < t[0] + t[2] &&
        t[1] < menuBox[1] + menuBox[3] &&
        menuBox[1] < t[1] + t[3];
      return {
        // it stood where the menu opens, and one move took it clear
        ok: opened.length === 2 && over(from) && to !== null && !over(to) && closed.length === 2 && errors.length === 0,
        menu: menuBox,
        places: closed,
        errors,
      };
    } finally {
      await b.close();
    }
  }

  /** Beside a phone on its side, in each way it is shown: two notices held and counted on the arrow, none drawn; then an
   *  error's toast, whole on the page, over no key and not the arrow, which brings the bar back at its press; the same
   *  still. The phone leaves nothing clear there but its display's foot. */
  async function toastOnSide() {
    const rows = [];
    for (const way of ["as-large", "as-whole"]) {
      const { b, p, errors } = await page({
        at: demo({ skins: "wide", fail: "snapshot" }),
        viewport: { ...PHONE, width: 844, height: 390 },
      });
      const facts = () =>
        p.eval(`(() => {
          const box = (e) => e.getBoundingClientRect();
          const over = (a, b) => a.left < b.right - 0.5 && b.left < a.right - 0.5 && a.top < b.bottom - 0.5 && b.top < a.bottom - 0.5;
          const toasts = [...document.querySelectorAll("[data-sonner-toast]")].filter((t) => t.dataset.visible !== "false").map(box);
          const corner = document.querySelector("[data-bar-corner]");
          const toggle = corner.querySelector("[data-bar-toggle]");
          const r = box(toggle);
          const bar = document.querySelector("footer[data-status-line]");
          return {
            toasts: toasts.map((t) => [t.left, t.top, t.width, t.height].map(Math.round)),
            held: corner.querySelector("[data-held-notices]")?.dataset.heldNotices ?? "0",
            away: corner.hasAttribute("data-away"),
            free: toggle.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)),
            stands: toasts.every((t) => t.left >= 0 && t.top >= 0 && t.right <= innerWidth && t.bottom <= innerHeight &&
              ![...document.querySelectorAll("[data-phone-keys] [data-key]")].some((k) => box(k).width > 0 && over(t, box(k))) &&
              !over(t, r) && !(bar.closest("[inert]") === null && over(t, box(bar)))),
            under: toasts.flatMap((t) => [
              ...[...document.querySelectorAll("[data-phone-keys] :is([data-key], [data-lcd], [data-sub-display])")]
                .filter((k) => box(k).width > 0 && over(t, box(k))).map((k) => k.dataset.key ?? "the display"),
              ...(over(t, r) ? ["the arrow"] : []),
              ...(bar.closest("[inert]") === null && over(t, box(bar)) ? ["the bar"] : []),
            ]),
          };
        })()`);
      try {
        await press(p, true, 'button[aria-label="Start Wide phone"]');
        await until(() => has(p, '[data-immersive="on"]'), 30000, "the phone with the whole window");
        const at = await openView(p);
        await p.eval(`document.querySelector(${JSON.stringify(`${at} [data-item="${way}"]`)}).click()`);
        await closeView(p);
        // the bar was had back for View
        await press(p, true, "[data-bar-toggle]");
        await until(async () => (await facts()).away || null, 5000, "the bar away");
        await sleep(900);
        for (const n of ["1", "2"]) {
          await ctrl(p, "p", "KeyP", 80);
          await until(async () => ((await facts()).held === n ? true : null), 10000, "the notice counted");
          await sleep(700);
        }
        const quiet = await facts();
        await ctrl(p, "s", "KeyS", 83);
        await until(() => has(p, "[data-sonner-toast][data-type='error']"), 10000, "the error's toast");
        await sleep(900);
        const error = await facts();
        await keep(p, `toast-side-${way}-error`);
        await press(p, true, "[data-bar-toggle]");
        await sleep(600);
        const back = await facts();
        await keep(p, `toast-side-${way}-bar`);
        rows.push({
          way,
          ok:
            quiet.toasts.length === 0 &&
            quiet.away &&
            quiet.free &&
            error.toasts.length === 1 &&
            error.away &&
            error.free &&
            error.stands &&
            !back.away &&
            back.free &&
            back.toasts.length >= 1 &&
            back.stands &&
            errors.length === 0,
          quiet,
          error,
          back,
          errors,
        });
      } finally {
        await b.close();
      }
    }
    return rows;
  }

  /** The boxes of what a frame shows, read at every frame the page draws for `ms` after `act()` (in the page). */
  const frames = (p, act, ms = 700) =>
    p.eval(`(async () => {
      const r = (e) => { if (!e) return null; const b = e.getBoundingClientRect(); return [b.left, b.top, b.width, b.height].map((v) => Math.round(v * 10) / 10); };
      const toggle = () => document.querySelector("[data-bar-toggle]");
      const edge = () => document.querySelector("[data-panel-edge]");
      const all = (s) => [...document.querySelectorAll(s)].map(r).filter((b) => b[2] > 1 && b[3] > 1);
      const read = () => ({
        t: performance.now(),
        toggle: r(toggle()),
        phone: r(document.querySelector("[data-phone-keys]")),
        // the phone's own: the display seen, the case (a drawn one's body, a photo), each key, the signs beside the case,
        // which are to keep their size, and the button of its lid
        display: all("[data-phone-keys] :is([data-lcd], [data-sub-display])").slice(0, 1),
        case: all("[data-phone-keys] :is([data-drawn-fill], img)").slice(0, 1),
        keys: all("[data-phone-keys] [data-key]:not([data-pill] *)"),
        signs: all("[data-pill] > svg"),
        lid: all("[data-lid-handle]"),
        dock: r(document.querySelector('aside[aria-label="Menu"]')),
        // the docked panel: what it shows, its edge, and whether the edge's line is drawn
        content: r(document.querySelector('[data-panel-edge] [data-menu="expanded"]')),
        edge: r(edge()),
        line: (() => {
          const e = edge();
          if (!e) return null;
          const c = getComputedStyle(e);
          return parseFloat(c.borderRightWidth) >= 1 && c.borderRightColor !== "rgba(0, 0, 0, 0)";
        })(),
        // a dialog: its box and how opaque it is
        dialog: (() => {
          const e = document.querySelector("[data-privacy-dialog]");
          if (!e) return null;
          return [...r(e), Math.round(Number(getComputedStyle(e).opacity) * 100) / 100];
        })(),
      });
      const out = [read()];
      const t0 = performance.now();
      await new Promise((ok) => {
        const f = (now) => { out.push(read()); if (now - t0 < ${ms}) requestAnimationFrame(f); else ok(); };
        requestAnimationFrame(f);
        (${act})();
      });
      return out;
    })()`);
  const same = (a, b, eps = 0.6) => a && b && a.every((v, i) => Math.abs(v - b[i]) <= eps);

  /** The parts of a phone that a change of its size or its room moves. */
  const PARTS = ["display", "case", "keys", "signs", "lid"];

  /** A row for a change the phone eases through (`f`, its frames), as one: each of its parts starts where it stood at the
   *  first frame after the act, to 2 px (a size lays its picture out on whole pixels), and never moves more than half its
   *  way in one frame; the signs beside the case keep their size in all of them. `parts`: for each of a kind the longest
   *  way, the first frame's and the largest one's move, CSS pixels. */
  const eased = (window, step, f, errors) => {
    const off = (a, b) => Math.max(...a.slice(0, 3).map((v, k) => Math.abs(v - b[k])));
    const parts = {};
    const bad = [];
    for (const kind of PARTS) {
      const n = f[0][kind].length;
      if (n === 0 && f.at(-1)[kind].length === 0) continue;
      // one that the new room has no place for, or a new one, goes nowhere: only a sign may
      if (f.some((x) => x[kind].length !== n)) {
        parts[kind] = `${n} of them, then ${f.at(-1)[kind].length}`;
        if (kind !== "signs" && kind !== "lid") bad.push(kind);
        continue;
      }
      const worst = [0, 0, 0];
      for (let i = 0; i < n; i++) {
        const at = f.map((x) => x[kind][i]);
        const way = off(at.at(-1), at[0]);
        const first = off(at[1], at[0]);
        const most = Math.max(...at.slice(1).map((b, k) => off(b, at[k])));
        [way, first, most].forEach((v, k) => (worst[k] = Math.max(worst[k], Math.round(v * 10) / 10)));
        const still = kind !== "signs" || at.every((b) => Math.abs(b[2] - at[0][2]) <= 1);
        if (first > 2 || most > Math.max(2, way / 2) || !still) bad.push(kind);
      }
      parts[kind] = worst;
    }
    return {
      window,
      step,
      ok: f.length > 3 && f[0].display.length === 1 && f[0].keys.length > 0 && bad.length === 0,
      frames: f.length,
      parts,
      jumps: [...new Set(bad)],
      errors,
    };
  };

  /** The phone's shell as laid out (upright): the window's height and safe-area foot, the stage's box, the bar's row
   *  and tab, the phone's box and how much of it the stage shows. */
  const shellNow = (p) =>
    p.eval(`(() => {
      const r = (e) => { if (!e) return null; const b = e.getBoundingClientRect(); return { x: b.left, y: b.top, w: b.width, h: b.height }; };
      const probe = document.createElement("div");
      probe.style.cssText = "position:fixed;visibility:hidden;padding-bottom:env(safe-area-inset-bottom,0px)";
      document.body.append(probe);
      const safe = parseFloat(getComputedStyle(probe).paddingBottom) || 0;
      probe.remove();
      const stage = r(document.querySelector("[data-stage-area]"));
      const phone = r(document.querySelector("[data-phone-keys]"));
      const shown = stage && phone ? Math.max(0, Math.min(stage.y + stage.h, phone.y + phone.h) - Math.max(stage.y, phone.y)) : 0;
      return { window: document.documentElement.clientHeight, width: document.documentElement.clientWidth, safe, stage, row: r(document.querySelector("[data-status-line]")), tab: r(document.querySelector("[data-bar-corner]")), phone, shown };
    })()`);
  /** What stands at each of `points` (client pixels): `stage` where the stage's area holds it, `tab` the bar's tab,
   *  `bar` the rest of the bar's row, or the element's own mark. */
  const standing = (p, points) =>
    p.eval(`${JSON.stringify(points)}.map(([x, y]) => {
      const e = document.elementFromPoint(x, y);
      return !e ? null : e.closest("[data-bar-corner]") ? "tab" : e.closest("[data-stage-area]") ? "stage" : e.closest("[data-status-line]") ? "bar" : e.tagName;
    })`);

  async function motion() {
    const rows = [];
    // the phone's bar, a row at the foot upright and a rail at the side turned: what hides it and the tab that brings it
    // back are at one place, each still from the first frame to the last, a second press at the first one's point the
    // other's; the bar's room given to the stage (a home indicator's safe area emulated where possible), the phone
    // easing
    for (const [tag, view] of [
      ["phone-390", PHONE],
      ["phone-844-turned", { ...PHONE, width: 844, height: 390 }],
    ]) {
      const upright = view.height > view.width;
      const { b, p, errors } = await page({ at: demo(), viewport: view });
      try {
        const safeSet = upright
          ? await p
              .send("Emulation.setSafeAreaInsetsOverride", { insets: { top: 47, bottom: 34, left: 0, right: 0 } })
              .then(
                () => true,
                () => false,
              )
          : false;
        await press(p, true, 'button[aria-label="Start Demo phone"]');
        await until(() => running(p), 30000, "the running phone");
        await sleep(1800);
        for (const step of ["hide", "show"]) {
          const was = await shellNow(p);
          const f = await frames(p, `() => document.querySelector("[data-bar-toggle]").click()`);
          const inert = await p.eval(
            `!!(document.querySelector("[data-status-line] [data-toast-band]")?.closest("[inert]"))`,
          );
          const ends = [f[0].toggle, f.at(-1).toggle];
          const toggleStill = f.every((x) => ends.some((e) => same(x.toggle, e)));
          await sleep(300);
          const [tx, ty] = [ends[0][0] + ends[0][2] / 2, ends[0][1] + ends[0][3] / 2];
          const again = await p.eval(
            `!!document.elementFromPoint(${String(tx)}, ${String(ty)})?.closest("[data-bar-toggle]")`,
          );
          const now = await shellNow(p);
          const motionRow = eased(tag, step, f, errors);
          const foot = now.window - now.safe;
          let layout;
          if (!upright) {
            // the rail's room, at the window's side
            const rail = step === "hide" ? was.row : now.row;
            const x = Math.round(rail.x + rail.w / 2);
            const ys = [Math.round(rail.y + rail.h / 2), Math.round(rail.y + rail.h - 8)];
            const at = await standing(
              p,
              ys.map((y) => [x, y]),
            );
            const side = (s) => Math.abs(s.x + s.w - now.width) <= 1;
            layout = {
              ok:
                step === "hide"
                  ? side(now.stage) && now.stage.w > was.stage.w + 1 && at.every((e) => e === "stage")
                  : side(now.row) && now.stage.w < was.stage.w - 1 && at.every((e) => e === "bar"),
              stage: [was.stage.w, now.stage.w],
              band: at,
              shown: [Math.round(was.shown), Math.round(now.shown)],
            };
          } else if (step === "hide") {
            // the band the bar left: across it, short of the tab, above the safe area
            const y = Math.round(was.row.y + Math.min(was.row.h, Math.max(1, was.row.h - was.safe)) / 2);
            const xs = [8, Math.round(view.width / 4), Math.round(view.width / 2), Math.round(now.tab.x - 8)];
            const at = await standing(
              p,
              xs.map((x) => [x, y]),
            );
            const tabAt = await standing(p, [[Math.round(now.tab.x + now.tab.w / 2), y]]);
            layout = {
              ok:
                Math.abs(now.stage.y + now.stage.h - foot) <= 1 &&
                now.stage.h > was.stage.h + 1 &&
                at.every((w) => w === "stage") &&
                tabAt[0] === "tab" &&
                now.shown >= was.shown - 1,
              stage: [was.stage.h, now.stage.h],
              foot: [Math.round(now.stage.y + now.stage.h), foot],
              band: at,
              tab: tabAt[0],
              shown: [Math.round(was.shown), Math.round(now.shown)],
            };
          } else {
            // the bar back in its row: the stage its height less the bar's again
            layout = {
              ok: now.stage.h < was.stage.h - 1 && Math.abs(now.row.y + now.row.h - now.window) <= 1,
              stage: [was.stage.h, now.stage.h],
            };
          }
          rows.push({
            ...motionRow,
            ok: motionRow.ok && toggleStill && again && inert === (step === "hide") && layout.ok,
            safe: safeSet ? now.safe : false,
            toggle: ends,
            again,
            inert,
            layout,
          });
        }
      } finally {
        await b.close();
      }
    }
    // the desktop's panel: the dock's room changed at once, the phone easing from where it stood, no jump
    const { b, p, errors } = await open(false);
    try {
      await press(p, false, 'button[aria-label="Start Demo phone"]');
      await until(() => running(p), 30000, "the running phone");
      await sleep(1800);
      for (const step of ["hide", "show"]) {
        const f = await frames(p, `() => document.querySelector('[data-menu="rail"] [data-menu-toggle]').click()`);
        const from = f[0].phone[0];
        const to = f.at(-1).phone[0];
        const moves = f.slice(1).map((x, i) => Math.abs(x.phone[0] - f[i].phone[0]));
        const travel = Math.abs(to - from);
        // the panel in one piece: from what it shows to its edge's right side the same in every frame, its edge line
        // drawn in each
        const drawn = f.filter((x) => x.content && x.edge && x.edge[2] > 0);
        const spans = drawn.map((x) => x.edge[0] + x.edge[2] - x.content[0]);
        const panelTravel = drawn.length < 2 ? 0 : Math.abs(drawn.at(-1).edge[0] - drawn[0].edge[0]);
        // the first frame after the press whose panel stands elsewhere (or newly there): within two frames of the
        // press's own work
        const moved = f.findIndex((x, i) => i > 0 && !same(x.edge ?? [-1], f[0].edge ?? [-1]));
        const movedMs = moved > 0 ? Math.round(f[moved].t - f[1].t) : null;
        rows.push({
          window: "desktop-1440",
          step,
          ok:
            f.length > 3 &&
            drawn.length > 2 &&
            spans.every((s) => Math.abs(s - spans[0]) <= 0.6) &&
            drawn.every((x) => x.line === true) &&
            panelTravel > 0 &&
            moved > 0 &&
            movedMs !== null &&
            movedMs <= 34 &&
            // the dock at its new width by the first frame after the press
            Math.abs(f[1].dock[2] - f.at(-1).dock[2]) <= 0.6 &&
            // the phone where it stood at that frame, never moving more than half its way in one frame
            Math.abs(f[1].phone[0] - from) <= 1 &&
            (travel < 1 || Math.max(...moves) <= travel / 2) &&
            same([f.at(-1).phone[2]], [f[0].phone[2]]),
          frames: f.length,
          travel: Math.round(travel),
          largest_step: Math.round(Math.max(...moves) * 10) / 10,
          dock: [f[0].dock[2], f[1].dock[2], f.at(-1).dock[2]],
          panel: {
            frames: drawn.length,
            spans: [Math.min(...spans), Math.max(...spans)],
            travel: Math.round(panelTravel),
            moved_ms: movedMs,
          },
          errors,
        });
        await sleep(500);
      }
      // the Privacy dialog from the top bar: moving by the second frame after the press; closed by Escape with its own
      // motion (fading over some frames, then gone)
      const opened = await frames(
        p,
        `() => [...document.querySelectorAll("header a, header button")].find((e) => e.textContent.trim() === "Privacy").click()`,
      );
      const shownAt = opened.findIndex((x, i) => i > 0 && x.dialog !== null);
      rows.push({
        window: "desktop-1440",
        step: "privacy open",
        ok: opened[0].dialog === null && shownAt === 1 && opened.at(-1).dialog?.[4] === 1,
        frames: opened.length,
        shown_at: shownAt,
        errors,
      });
      await sleep(400);
      const closed = await frames(
        p,
        `() => document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }))`,
      );
      const fading = closed.filter((x, i) => i > 0 && x.dialog !== null && x.dialog[4] < 1).length;
      rows.push({
        window: "desktop-1440",
        step: "privacy close",
        ok: closed[0].dialog !== null && fading >= 2 && closed.at(-1).dialog === null,
        frames: closed.length,
        fading,
        errors,
      });
      await sleep(400);
      // the size's steps, from the bar's end: one smaller, one larger, each eased from where the phone stood
      for (const [step, dir] of [
        ["smaller", "-1"],
        ["larger", "1"],
      ]) {
        const f = await frames(p, `() => document.querySelector('[data-size-step="${dir}"]').click()`);
        rows.push(eased("desktop-1440", step, f, errors));
        await sleep(500);
      }
      // the full screen on (from the stage's View menu) and off (Escape): the stage takes the whole window, the
      // phone easing to its new place
      await press(p, false, "[data-stage-view]");
      await until(() => p.eval(`!!document.querySelector('[data-item="immersive"]') || null`), 5000, "the View menu");
      const on = await frames(p, `() => document.querySelector('[data-item="immersive"]').click()`);
      rows.push(eased("desktop-1440", "full screen on", on, errors));
      await sleep(600);
      const off = await frames(
        p,
        `() => window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }))`,
      );
      rows.push(eased("desktop-1440", "full screen off", off, errors));
    } finally {
      await b.close();
    }
    // the size's steps of a phone with a photo and a lid: its button stands beside the phone's box, not in it
    const lidded = await open(false, { skins: "poses" });
    try {
      await press(lidded.p, false, 'button[aria-label="Start Two-pose phone"]');
      await until(() => running(lidded.p), 30000, "the running phone");
      await sleep(1800);
      for (const [step, dir] of [
        ["larger", "1"],
        ["smaller", "-1"],
      ]) {
        const f = await frames(lidded.p, `() => document.querySelector('[data-size-step="${dir}"]').click()`);
        const row = eased("desktop-1440", `lid ${step}`, f, lidded.errors);
        rows.push({ ...row, ok: row.ok && f[0].lid.length === 1 && row.parts.display[0] > 2 });
        await sleep(500);
      }
    } finally {
      await lidded.b.close();
    }
    return { ok: rows.length === 14 && rows.every((r) => r.ok && (r.errors ?? []).length === 0), rows };
  }

  /** The control the keyboard's focus is on: its name, its outline as computed, its box. */
  const FOCUSED = `(() => {
    const e = document.activeElement;
    if (!e || e === document.body) return null;
    const s = getComputedStyle(e);
    const r = e.getBoundingClientRect();
    return {
      name: (e.getAttribute("aria-label") || e.textContent || e.tagName).trim().replace(/\\s+/g, " ").slice(0, 40),
      visible: e.matches(":focus-visible"),
      style: s.outlineStyle,
      width: parseFloat(s.outlineWidth),
      offset: parseFloat(s.outlineOffset),
      box: [r.left, r.top, r.width, r.height],
    };
  })()`;
  const key = async (p, k, code, vk, modifiers = 0) => {
    await p.send("Input.dispatchKeyEvent", { type: "keyDown", key: k, code, windowsVirtualKeyCode: vk, modifiers });
    await p.send("Input.dispatchKeyEvent", { type: "keyUp", key: k, code, windowsVirtualKeyCode: vk, modifiers });
    await sleep(200);
  };
  const lum = ([r, g, b]) => {
    const f = (v) => {
      const c = v / 255;
      return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
    };
    return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
  };
  const contrast = (a, b) => {
    const [x, y] = [lum(a), lum(b)];
    return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
  };
  /** Judges the focused control's ring: drawn (a style, 2 px) and at 3:1 against the ground just past it (the page
   *  outside an outside ring, the control inside an inside one), read at the middle of its top edge: the ring's row
   *  most its own (a box at a fractional place blends its edge rows), the ground's a row clear of it. */
  const ringOf = async (p, where) => {
    const f = await p.eval(FOCUSED);
    if (!f) return { where, ok: false, why: "nothing focused" };
    const [x, y, w] = f.box;
    const cx = Math.round(x + w / 2);
    // the ring's band, inner edge to outer (an outside ring above the box's top, an inside one in it)
    const inner = y - f.offset;
    const band = [Math.floor(inner - f.width), Math.ceil(inner)].sort((m, n) => m - n);
    const groundY = f.offset < 0 ? Math.ceil(inner + 2) : Math.floor(inner - f.width - 3);
    const top = Math.max(0, Math.min(band[0], groundY) - 1);
    const bottom = Math.max(band[1], groundY) + 1;
    const { data } = await p.send("Page.captureScreenshot", {
      format: "png",
      clip: { x: cx, y: top, width: 1, height: bottom - top + 1, scale: 1 },
    });
    const img = pngPixels(Buffer.from(data, "base64"));
    const at = (yy) => {
      const i = Math.min(img.h - 1, Math.max(0, yy - top)) * img.w * 4;
      return [img.px[i], img.px[i + 1], img.px[i + 2]];
    };
    let ratio = 1;
    for (let yy = band[0]; yy <= band[1]; yy++) ratio = Math.max(ratio, contrast(at(yy), at(groundY)));
    const ok = f.visible && f.style !== "none" && f.width >= 2 && ratio >= 3;
    return {
      where,
      control: f.name,
      ok,
      ...(ok ? {} : { why: `no focus ring on ${f.name}` }),
      style: f.style,
      width: f.width,
      contrast: Math.round(ratio * 100) / 100,
    };
  };

  async function rings() {
    const rows = [];
    const skipped = [];
    const PHONE1 = { ...PHONE, deviceScaleFactor: 1 };
    for (const theme of ["default"]) {
      for (const mode of ["dark", "light"]) {
        const tag = `${theme} ${mode}`;
        const preload = `try { localStorage.setItem("ngfxe.ui-theme", ${JSON.stringify(theme)}); localStorage.setItem("ngfxe.mode", ${JSON.stringify(mode)}); } catch {}`;
        const go = async (phone, more = {}) => {
          const o = await page({
            at: demo({ still: "1", ...more }),
            preload,
            ...(phone ? { viewport: PHONE1 } : { extra: [`--window-size=${DESK.width},${DESK.height}`, MOUSE] }),
          });
          const here = await until(
            () =>
              o.p.eval(`(document.documentElement.dataset.uiTheme ?? "default") === ${JSON.stringify(theme)} || null`),
            8000,
            "the theme",
          ).catch(() => false);
          return { ...o, here };
        };
        // Home's top bar, a dialog's buttons (Privacy, from the palette), a menu's items (Settings, from the keyboard)
        const home = await go(false);
        try {
          if (!home.here) {
            skipped.push(`${theme}: not in this build`);
            continue;
          }
          const p = home.p;
          await sleep(600);
          for (let i = 0; i < 3; i++) {
            await key(p, "Tab", "Tab", 9);
            rows.push({ tag, ...(await ringOf(p, "top bar")) });
          }
          await key(p, "k", "KeyK", 75, 2);
          await p.send("Input.insertText", { text: "Privacy" });
          await sleep(300);
          await key(p, "Enter", "Enter", 13);
          await sleep(700);
          for (let i = 0; i < 2; i++) {
            rows.push({ tag, ...(await ringOf(p, "dialog")) });
            await key(p, "Tab", "Tab", 9);
          }
          await escape(p);
          await p.eval(`document.querySelector('button[aria-label="Settings"]')?.focus()`);
          await key(p, "Enter", "Enter", 13);
          await sleep(500);
          for (let i = 0; i < 2; i++) {
            rows.push({ tag, ...(await ringOf(p, "menu")) });
            await key(p, "ArrowDown", "ArrowDown", 40);
          }
          await escape(p);
        } finally {
          await home.b.close();
        }
        // the running phone: its rail (a desktop's), its sheet's tabs (a phone's window)
        for (const phone of [false, true]) {
          const where = phone ? "sheet tab" : "rail";
          const { b, p } = await go(phone, { power: "phone:everyday" });
          try {
            await until(async () => ((await state(p))?.phone?.powered ? true : null), 60000, "the demo phone on");
            await sleep(800);
            if (phone) {
              await p.eval(`document.querySelector('[data-menu-toggle="controls"]')?.click()`);
              await sleep(800);
            }
            const there = phone
              ? `document.activeElement?.getAttribute("role") === "tab"`
              : `!!document.activeElement?.closest("aside")`;
            let found = false;
            for (let i = 0; i < 40 && !found; i++) {
              await key(p, "Tab", "Tab", 9);
              found = await p.eval(there);
            }
            if (!found) rows.push({ tag, where, ok: false, why: `no ${where} ever had the focus` });
            for (let i = 0; i < 2 && found; i++) {
              rows.push({ tag, ...(await ringOf(p, where)) });
              if (phone) await key(p, "ArrowRight", "ArrowRight", 39);
              else await key(p, "Tab", "Tab", 9);
            }
          } finally {
            await b.close();
          }
        }
      }
    }
    return { ok: rows.length > 0 && rows.every((r) => r.ok), failed: rows.filter((r) => !r.ok), skipped, rows };
  }

  /** The control `[data-ring-probe]` and its page's scrolling area (`main`), read in the page: its box, the area's
   *  foot, the focus ring's reach outside it (`--focus-width` past `--focus-offset` where it stands,
   *  `@ngfxe/ui-kit/styles.css`), the room below its ring (negative: cut), where the focus is (named) and its ring as
   *  drawn. */
  const PROBE = `(() => {
    const m = document.querySelector("main");
    const el = document.querySelector("[data-ring-probe]");
    if (!m || !el) return null;
    const r = el.getBoundingClientRect();
    const mr = m.getBoundingClientRect();
    const top = mr.top + m.clientTop;
    const foot = top + m.clientHeight;
    const s = getComputedStyle(el);
    const a = document.activeElement;
    const name = (e) => (e.getAttribute("aria-label") || e.textContent || e.tagName).trim().replace(/\\s+/g, " ").slice(0, 60);
    const visible = el.matches(":focus-visible");
    const reach = parseFloat(s.getPropertyValue("--focus-width")) + parseFloat(s.getPropertyValue("--focus-offset"));
    return {
      scrollTop: Math.round(m.scrollTop * 100) / 100,
      box: [Math.round(r.top * 100) / 100, Math.round(r.bottom * 100) / 100],
      areaFoot: Math.round(foot * 100) / 100,
      inView: r.top >= top - 0.5 && r.bottom <= foot + 0.5,
      reach,
      ringRoom: Math.round((foot - r.bottom - reach) * 100) / 100,
      focused: a === el,
      active: a ? name(a) : null,
      windowFocus: document.hasFocus(),
      focusMatches: el.matches(":focus"),
      focusVisible: visible,
      ring: visible && s.outlineStyle !== "none" && parseFloat(s.outlineWidth) >= 2,
      outline: s.outlineStyle + " " + s.outlineWidth + " " + s.outlineOffset,
      scrollMargin: s.scrollMarginBottom,
    };
  })()`;

  /** `ring-room`: a control the keyboard focuses at its page's scrolling area's foot (in view, its ring cut at rest)
   *  has its whole ring in view once focused, in Chrome. A headless Firefox draws no ring: its window holds no focus
   *  (128.14.0: `document.hasFocus()` false, even under `focusmanager.testmode`). Each case is made, not found: the
   *  window's height set so the control's foot is on the area's (0 to 1 px of room), at a width:
   *  - a model's page (the demo's AB-12), V 03.00's Start, at 430 px (932 px high; Chrome's focus scroll centres it);
   *  - Home's last model card at 390 px (Chrome's focus scroll leaves it where it is).
   *
   *  The page is reached without the pointer (a script's click), then Tab until the control has the focus
   *  (`document.activeElement`); its room below the ring is read at rest and focused, with its ring (`:focus-visible`,
   *  the outline's style and width), the window's focus and `:focus`. */
  async function ringRoom() {
    const cases = [
      {
        name: "a model's page: V 03.00's Start",
        width: 430,
        open: 'button[data-product="AB-12"]',
        ready: "[data-images]",
        pick: `document.querySelector('button[data-start-new][aria-label^="Start a new phone instance from V 03.00"]')`,
      },
      {
        name: "Home: the gallery's last model card",
        width: 390,
        open: null,
        ready: "button[data-page-card]",
        pick: `[...document.querySelectorAll("main button[data-page-card]")].at(-1)`,
      },
    ];
    const out = [];
    let product = null;
    for (const c of cases) {
      const { b, p, errors } = await page({ at: demo({ still: "1" }) });
      product = b.product;
      const row = { case: c.name };
      try {
        const size = async (width, height) => {
          for (let i = 0; ; i++) {
            try {
              await p.send("Emulation.setDeviceMetricsOverride", {
                width,
                height,
                deviceScaleFactor: 1,
                mobile: false,
              });
              break;
            } catch (e) {
              if (i >= 5) throw e;
              await sleep(500);
            }
          }
          await until(
            () => p.eval(`(innerWidth === ${width} && innerHeight === ${height}) || null`),
            8000,
            `the window at ${width} × ${height}`,
          );
          await sleep(400);
        };
        await size(c.width, 932);
        if (c.open) await p.eval(`document.querySelector(${JSON.stringify(c.open)}).click()`);
        await until(() => has(p, c.ready), 30000, `${c.name}: its page`);
        await until(() => has(p, "[data-fonts-ready]"), 30000, "the page's fonts");
        await sleep(500);
        const there = await p.eval(
          `(() => { const el = ${c.pick}; if (!el) return false; el.setAttribute("data-ring-probe", ""); return true; })()`,
        );
        if (!there) throw new Error(`${c.name}: no such control`);
        // the case made: the window's height that puts the control's foot on the area's (0 to 1 px of room)
        const first = await p.eval(PROBE);
        const height = 932 - Math.floor(first.areaFoot - first.box[1]);
        await size(c.width, height);
        row.window = [c.width, height];
        row.atRest = await p.eval(PROBE);
        // a reach the tokens give (without them no case is made, and a 0 px ring is never taken as whole)
        const reach = row.atRest.reach;
        row.made =
          Number.isFinite(reach) &&
          reach > 0 &&
          row.atRest.inView &&
          row.atRest.ringRoom < 0 &&
          row.atRest.ringRoom >= -reach;
        // Tab, as a person's keyboard reaches it (at most 200 presses)
        let tabs = 0;
        while (tabs < 200 && !(await p.eval(`document.activeElement?.hasAttribute("data-ring-probe") ?? false`))) {
          await p.key({ key: "Tab", code: "Tab", windowsVirtualKeyCode: 9 }, true);
          await p.key({ key: "Tab", code: "Tab", windowsVirtualKeyCode: 9 }, false);
          tabs++;
          await sleep(60);
        }
        row.tabs = tabs;
        await sleep(500);
        row.focused = await p.eval(PROBE);
        const f = row.focused;
        row.ok = row.made && f.focused && f.ring && f.inView && f.ringRoom >= -0.5;
        if (!row.ok)
          row.why = !row.made
            ? "the case not made: the control not at the area's foot with its ring cut"
            : !f.focused
              ? `the focus never reached it (${String(tabs)} Tabs; the focus on ${String(f.active)})`
              : !f.ring
                ? `its ring not drawn (${f.outline})`
                : `its ring cut: ${String(f.ringRoom)} px of room below it`;
        row.errors = errors.slice();
      } catch (e) {
        row.ok = false;
        row.why = String(e instanceof Error ? e.message : e);
      } finally {
        await b.close();
      }
      out.push(row);
    }
    const noErrors = out.every((r) => (r.errors ?? []).length === 0);
    return {
      ok: out.every((r) => r.ok) && noErrors,
      browser: product,
      checks: { each_ring_whole: out.every((r) => r.ok), no_errors: noErrors },
      cases: out,
    };
  }

  /** What a page shows of its colour mode, read in it: its mode, its root's colour scheme and colour-scheme meta, its
   *  ground (the body's background) and the bars' colour (`theme-color`), each colour as its sRGB lightness (0–1, via a
   *  canvas). */
  const SHOWN = `(() => {
    const c = document.createElement("canvas").getContext("2d");
    const light = (colour) => {
      if (!colour) return null;
      c.clearRect(0, 0, 1, 1);
      c.fillStyle = colour;
      c.fillRect(0, 0, 1, 1);
      const [r, g, b] = c.getImageData(0, 0, 1, 1).data;
      return Math.round(((0.2126 * r + 0.7152 * g + 0.0722 * b) / 255) * 100) / 100;
    };
    const root = document.documentElement;
    const bar = document.querySelector('meta[name="theme-color"]')?.getAttribute("content") ?? null;
    return {
      mode: root.dataset.mode ?? null,
      scheme: getComputedStyle(root).colorScheme,
      meta: document.querySelector('meta[name="color-scheme"]')?.getAttribute("content") ?? null,
      ground: light(getComputedStyle(document.body).backgroundColor),
      bar: bar === null ? null : light(bar),
      kept: localStorage.getItem("ngfxe.mode"),
    };
  })()`;

  /** The page's top left corner as drawn (a screenshot's pixel), its lightness 0–1. */
  const cornerLight = async (p) => {
    const { data } = await p.send("Page.captureScreenshot", {
      format: "png",
      clip: { x: 2, y: 2, width: 4, height: 4, scale: 1 },
    });
    const { px } = pngPixels(Buffer.from(data, "base64"));
    return Math.round(((0.2126 * px[0] + 0.7152 * px[1] + 0.0722 * px[2]) / 255) * 100) / 100;
  };

  /** `scheme`: dark where no mode was chosen, whatever the system's. On a light system (media emulated) a fresh
   *  profile's app is dark: its mode, colour scheme, ground, bars' colour and first frame drawn without script; the
   *  access link's page too. A kept light mode is light; a kept system mode follows the system (light, dark, and light
   *  again as the system turns back while the page is open), each kept as it was. */
  async function scheme() {
    const rows = [];
    const media = (p, value) =>
      p.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value }] });
    const ready = (p) =>
      until(async () => ((await state(p))?.phase === "ready" ? true : null), 60000, "the app's Home");
    const reload = async (p, app) => {
      await p.send("Page.reload", { ignoreCache: true });
      await sleep(400);
      if (app) await ready(p);
      else await until(() => p.eval(`document.readyState === "complete" || null`), 20000, "the page");
      await sleep(300);
    };
    const check = (where, got, want) => {
      const bad = Object.entries(want).filter(([k, v]) => (typeof v === "function" ? !v(got[k]) : got[k] !== v));
      rows.push({ where, ok: bad.length === 0, ...(bad.length ? { wrong: bad.map(([k]) => k) } : {}), got });
    };
    const dark = (l) => l !== null && l < 0.2;
    const light = (l) => l !== null && l > 0.8;
    const { b, p } = await page({
      at: demo({ still: "1" }),
      extra: [`--window-size=${DESK.width},${DESK.height}`, MOUSE],
    });
    try {
      // no choice, a light system: the app dark, first frame and all
      await media(p, "light");
      await p.eval(`localStorage.removeItem("ngfxe.mode"); localStorage.removeItem("ngfxe.theme"); true`);
      await reload(p, true);
      check("app, none chosen, light system", await p.eval(SHOWN), {
        mode: "dark",
        scheme: "dark",
        meta: "dark",
        ground: dark,
        bar: dark,
        kept: null,
      });
      await p.send("Emulation.setScriptExecutionDisabled", { value: true });
      await reload(p, false);
      const first = await cornerLight(p);
      rows.push({ where: "app's first frame, no script, light system", ok: dark(first), got: { corner: first } });
      await p.send("Emulation.setScriptExecutionDisabled", { value: false });
      // the light mode kept: light, kept
      await p.eval(`localStorage.setItem("ngfxe.mode", "light"); true`);
      await reload(p, true);
      check("app, light chosen", await p.eval(SHOWN), {
        mode: "light",
        scheme: "light",
        meta: "light",
        ground: light,
        bar: light,
        kept: "light",
      });
      // the system's kept: the system's, either way, kept
      await p.eval(`localStorage.setItem("ngfxe.mode", "system"); true`);
      await reload(p, true);
      check("app, system chosen, light system", await p.eval(SHOWN), {
        mode: "system",
        scheme: "light",
        ground: light,
        bar: light,
        kept: "system",
      });
      await media(p, "dark");
      await sleep(400);
      check("app, system chosen, dark system", await p.eval(SHOWN), {
        mode: "system",
        scheme: "dark",
        ground: dark,
        bar: dark,
        kept: "system",
      });
      // and back: the system light again while the page is open
      await media(p, "light");
      await sleep(400);
      check("app, system chosen, back to a light system", await p.eval(SHOWN), {
        mode: "system",
        scheme: "light",
        ground: light,
        bar: light,
        kept: "system",
      });
      // the access link's page: dark with no choice on a light system; a choice kept, its own
      await media(p, "light");
      await p.eval(`localStorage.removeItem("ngfxe.mode"); true`);
      await p.send("Page.navigate", { url: new URL("pass/", demo()).href });
      await until(
        () => p.eval(`(document.readyState === "complete" && !!document.querySelector("main")) || null`),
        20000,
        "the access link's page",
      );
      await sleep(400);
      check("access page, none chosen, light system", await p.eval(SHOWN), {
        mode: "dark",
        scheme: "dark",
        ground: dark,
        kept: null,
      });
      await p.eval(`localStorage.setItem("ngfxe.mode", "light"); true`);
      await reload(p, false);
      check("access page, light chosen", await p.eval(SHOWN), {
        mode: "light",
        scheme: "light",
        ground: light,
        kept: "light",
      });
      await p.eval(`localStorage.setItem("ngfxe.mode", "system"); true`);
      await reload(p, false);
      check("access page, system chosen, light system", await p.eval(SHOWN), {
        mode: "system",
        scheme: "light",
        ground: light,
      });
      await media(p, "dark");
      await sleep(300);
      check("access page, system chosen, dark system", await p.eval(SHOWN), {
        mode: "system",
        scheme: "dark",
        ground: dark,
      });
      await media(p, "light");
      await sleep(300);
      check("access page, system chosen, back to a light system", await p.eval(SHOWN), {
        mode: "system",
        scheme: "light",
        ground: light,
      });
    } finally {
      await b.close();
    }
    return { ok: rows.length > 0 && rows.every((r) => r.ok), failed: rows.filter((r) => !r.ok), rows };
  }

  /** `press-fill`: a key held on a photo is a translucent darkening with a light edge, its figures readable, with the
   *  page's highlight token and with it made unusable (a browser that cannot read it): the held shade's fill under half
   *  opaque; its edge (the outline stroked alone beside the shade, `.edge`) drawn with some opacity and width and
   *  lighter than the darkened middle; the key's middle keeping at least two fifths of its lightness at rest. */
  async function pressFill() {
    const rows = [];
    const { b, p } = await open(false);
    try {
      await press(p, false, 'button[aria-label="Start Everyday phone"]');
      await until(() => running(p), 30000, "the running phone");
      await sleep(1800);
      const key = await p.eval(`(() => {
        const g = document.querySelector('[data-phone-keys] svg[role="group"] [data-key="5"]');
        if (!g) return null;
        const r = g.getBoundingClientRect();
        return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
      })()`);
      if (!key) return { ok: false, why: "no key 5 on the photo" };
      /** The key's middle as drawn: its lightness 0–1, of a few pixels. */
      const middle = async () => {
        const { data } = await p.send("Page.captureScreenshot", {
          format: "png",
          clip: { x: key.x - 2, y: key.y - 2, width: 4, height: 4, scale: 1 },
        });
        const { px } = pngPixels(Buffer.from(data, "base64"));
        return (0.2126 * px[0] + 0.7152 * px[1] + 0.0722 * px[2]) / 255;
      };
      /** The held key's shade: its fill's opacity, and its edge (the same outline stroked alone beside the shade,
       *  carrying the edge, halo and glow): stroke opacity, lightness (0-1) and width; each colour a canvas's reading
       *  of the computed one. */
      const shade = () =>
        p.eval(`(() => {
          const g = document.querySelector('[data-phone-keys] svg[role="group"] [data-key="5"]');
          const part = (name) => [...g.children].find((e) => (e.getAttribute("class") ?? "").includes(name));
          const read = (colour) => {
            const c = document.createElement("canvas").getContext("2d");
            c.fillStyle = colour;
            c.fillRect(0, 0, 1, 1);
            const [r, gr, bl, a] = c.getImageData(0, 0, 1, 1).data;
            return { alpha: a / 255, light: (0.2126 * r + 0.7152 * gr + 0.0722 * bl) / 255 };
          };
          const s = part("shade");
          const e = part("edge");
          const cs = getComputedStyle(s);
          const es = e ? getComputedStyle(e) : null;
          const edge = es && es.stroke !== "none" ? read(es.stroke) : { alpha: 0, light: 0 };
          return {
            down: g.hasAttribute("data-down"),
            fill: cs.fill,
            alpha: read(cs.fill).alpha,
            edge: !!e,
            stroke: es ? es.stroke : "none",
            edgeAlpha: edge.alpha,
            edgeLight: edge.light,
            width: es ? parseFloat(es.strokeWidth) || 0 : 0,
          };
        })()`);
      const hold = async (what) => {
        await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 4, y: 4 });
        await sleep(400);
        const rest = await middle();
        await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: key.x, y: key.y });
        await p.send("Input.dispatchMouseEvent", {
          type: "mousePressed",
          x: key.x,
          y: key.y,
          button: "left",
          clickCount: 1,
        });
        await sleep(400);
        const s = await shade();
        const held = await middle();
        await p.send("Input.dispatchMouseEvent", {
          type: "mouseReleased",
          x: key.x,
          y: key.y,
          button: "left",
          clickCount: 1,
        });
        await sleep(300);
        const kept = rest > 0 ? held / rest : 1;
        // the edge drawn (some opacity and width) and lighter than the darkened middle it rims, so over the held cap it
        // lifts it at any opacity, never darkens it
        const lit = s.edge && s.edgeAlpha > 0 && s.width > 0 && s.edgeLight > held;
        const ok = s.down && s.alpha > 0 && s.alpha < 0.5 && lit && kept >= 0.4;
        const r2 = (x) => Math.round(x * 100) / 100;
        rows.push({
          what,
          ok,
          alpha: r2(s.alpha),
          fill: s.fill,
          stroke: s.stroke,
          edgeAlpha: r2(s.edgeAlpha),
          edgeLight: r2(s.edgeLight),
          width: s.width,
          held: r2(held),
          kept: r2(kept),
        });
      };
      await hold("the theme's token");
      await p.eval(`document.documentElement.style.setProperty("--hl-colour", "not-a-colour"); true`);
      await hold("the token unusable");
      await p.eval(`document.documentElement.style.removeProperty("--hl-colour"); true`);
    } finally {
      await b.close();
    }
    return { ok: rows.length === 2 && rows.every((r) => r.ok), rows };
  }

  /** `offer-room`: the install offer (a card among Home's notes) never covers what Home holds, in Chrome. On a phone's
   *  window (390 × 844, a finger), the demo core with no files but its phones (`files=none`), a phone run here
   *  before (the offer waits for one), and each offer the page makes (iOS Safari's hint, by its user agent; Android's
   *  card in Chrome, the install question handed to the page as Chrome does, and in Firefox, which gives none) over
   *  Home, Home's last row's Start is:
   *  - reached by Tab from the top: focused, its whole ring clear of the offer;
   *  - reached by a thumb's scroll to Home's foot: its box clear of the offer, itself at its centre, and a finger's tap
   *    there starts its phone;
   *  and at the top as at the foot the offer lies over no control of Home's. Android's card has its two ways, the app's
   *  download first (its address read, never asked for), then the Home Screen. */
  async function offerRoom() {
    const UA = {
      ios: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1",
      android:
        "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/153.0.0.0 Mobile Safari/537.36",
      firefox: "Mozilla/5.0 (Android 14; Mobile; rv:146.0) Gecko/146.0 Firefox/146.0",
    };
    /** Android's card's ways, in order: each its name in the page and what its control is (Firefox's has none). */
    const WAYS = {
      android: ["app: a Download", "home: button Install"],
      firefox: ["app: a Download", "home: words"],
    };
    // a phone run here before, as the page notes one (`../src/model/pwa/offer.ts`'s `RAN_KEY`), before its scripts run
    // the browser's own install question, which it may give this page too, is kept from it
    const RAN = `try { localStorage.setItem("ngfxe.install.ran", "1"); } catch {}
      addEventListener("beforeinstallprompt", (e) => { if (e.isTrusted) e.stopImmediatePropagation(); }, true);`;
    // the browser's install question, as Chrome hands it to a page (`beforeinstallprompt`, its prompt and its answer)
    const QUESTION = `(() => {
      const e = new Event("beforeinstallprompt", { cancelable: true });
      e.prompt = () => Promise.resolve();
      e.userChoice = Promise.resolve({ outcome: "dismissed" });
      window.dispatchEvent(e);
      return true;
    })()`;
    /** Home's last row's Start (`[data-offer-probe]`) against the offer, read in the page: the boxes' tops and feet,
     *  the room between the Start's box (and its focus ring's, its reach from the kit's tokens) and the offer's, over it
     *  or under it (negative: one over the other), what is at its centre, whether it has the focus, the controls of Home
     *  the offer lies over, and Home's scroll and its maximum. */
    const READ = `(() => {
      const m = document.querySelector("main");
      const el = document.querySelector("[data-offer-probe]");
      const offer = document.querySelector("[data-install-offer]");
      if (!m || !el || !offer) return { main: !!m, start: !!el, offer: !!offer };
      const r2 = (v) => Math.round(v * 100) / 100;
      const r = el.getBoundingClientRect();
      const o = offer.getBoundingClientRect();
      const s = getComputedStyle(el);
      const reach = parseFloat(s.getPropertyValue("--focus-width")) + parseFloat(s.getPropertyValue("--focus-offset"));
      const x = r.left + r.width / 2;
      const y = r.top + r.height / 2;
      const at = document.elementFromPoint(x, y);
      const clear = Math.max(o.top - r.bottom, r.top - o.bottom);
      const covered = [...document.querySelectorAll("button, a[href], input, select")].filter((e) => {
        if (offer.contains(e)) return false;
        const b = e.getBoundingClientRect();
        return b.width > 1 && b.left < o.right && b.right > o.left && b.top < o.bottom && b.bottom > o.top;
      });
      const named = (e) => (e.getAttribute("aria-label") || e.textContent || e.tagName).trim().replace(/\\s+/g, " ").slice(0, 40);
      return {
        offer: offer.dataset.installOffer,
        box: [r2(r.top), r2(r.bottom)],
        offerBox: [r2(o.top), r2(o.bottom)],
        clear: r2(clear),
        ringClear: r2(clear - reach),
        covered: covered.map(named),
        centre: { x: r2(x), y: r2(y) },
        hit: !!at && (at === el || el.contains(at)),
        atCentre: at === null ? null : at.closest("[data-install-offer]") ? "the offer: " + named(at) : named(at),
        focused: document.activeElement === el,
        scroll: [r2(m.scrollTop), r2(m.scrollHeight - m.clientHeight)],
      };
    })()`;
    const toTop = `(() => { document.activeElement?.blur?.(); document.querySelector("main").scrollTop = 0; return true; })()`;
    const cases = [];
    let product = null;
    for (const kind of ["ios", "android", "firefox"]) {
      const offer = kind === "ios" ? "ios" : "android";
      const { b, p, errors } = await page({ at: demo({ files: "none", still: "1" }), viewport: PHONE, preload: RAN });
      product = b.product;
      const row = { offer: kind };
      try {
        await p.send("Emulation.setUserAgentOverride", { userAgent: UA[kind] });
        await p.reload();
        await sleep(400);
        await until(async () => ((await state(p))?.phase === "ready" ? true : null), 60000, "the app's Home");
        await until(() => has(p, PHONE_ROWS), 30000, "Home's phones");
        if (kind === "android") await p.eval(QUESTION);
        row.shown = await until(
          () => p.eval(`document.querySelector("[data-install-offer]")?.dataset.installOffer ?? null`),
          20000,
          "the offer",
        );
        await p.eval("document.fonts.ready.then(() => true)");
        row.ways = await p.eval(`[...document.querySelectorAll("[data-install-way]")].map((w) => {
          const c = w.querySelector("a[href], button");
          return w.dataset.installWay + ": " + (c ? c.localName + " " + c.textContent.trim() : "words");
        })`);
        row.app = await p.eval(`document.querySelector('[data-install-way="app"] a')?.href ?? null`);
        // the last row's Start, marked, and its phone
        row.phone = await p.eval(`(() => {
          const last = [...document.querySelectorAll(${JSON.stringify(PHONE_ROWS)})].at(-1);
          const start = last?.querySelector('button[aria-label^="Start "]');
          if (!start) return null;
          start.setAttribute("data-offer-probe", "");
          return { key: last.dataset.phone, start: start.getAttribute("aria-label") };
        })()`);
        if (!row.phone) throw new Error("no Start in Home's last row");
        await sleep(400);
        await p.eval(toTop);
        await sleep(200);
        row.top = await p.eval(READ);
        // the keyboard: Tab from the page's top until the Start has the focus (at most 200 presses)
        await p.eval(toTop);
        let tabs = 0;
        while (tabs < 200 && !(await p.eval(`document.activeElement?.hasAttribute("data-offer-probe") ?? false`))) {
          await p.key({ key: "Tab", code: "Tab", windowsVirtualKeyCode: 9 }, true);
          await p.key({ key: "Tab", code: "Tab", windowsVirtualKeyCode: 9 }, false);
          tabs++;
          await sleep(60);
        }
        await sleep(500);
        row.keyboard = { tabs, ...(await p.eval(READ)) };
        // a thumb: Home from top to foot by a finger's slow drags up (as `./touch.mjs` drags: 14 moves 20 ms apart, no
        // flick), 400 px each, until Home goes no further; then a finger's tap at the Start's centre
        await p.eval(toTop);
        await sleep(300);
        const scrolled = `(() => { const m = document.querySelector("main"); return [m.scrollTop, m.scrollHeight - m.clientHeight]; })()`;
        let drags = 0;
        for (; drags < 12; drags++) {
          const [top, most] = await p.eval(scrolled);
          if (top >= most - 0.5) break;
          const finger = (y) => [{ x: 195, y, radiusX: 9, radiusY: 9, force: 1 }];
          await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: finger(600) });
          for (let i = 1; i <= 14; i++) {
            await p.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: finger(600 - (400 * i) / 14) });
            await sleep(20);
          }
          await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
          await sleep(200);
        }
        await sleep(600);
        row.finger = { drags, ...(await p.eval(READ)) };
        await tap(p, row.finger.centre);
        row.started = await until(
          async () => {
            const s = await state(p);
            return s?.phone.open ? s.phone.key : null;
          },
          8000,
          "a phone started",
        ).catch(() => null);
        const k = row.keyboard;
        const f = row.finger;
        row.ok =
          row.shown === offer &&
          row.ways.join() === (WAYS[kind] ?? []).join() &&
          (kind === "ios" || /\/releases\/download\/android-v[\d.]+\/ngfxe-android\.apk$/.test(row.app)) &&
          k.focused === true &&
          k.ringClear >= -0.5 &&
          f.clear >= 0 &&
          f.hit === true &&
          row.top.covered.length === 0 &&
          f.covered.length === 0 &&
          row.started === row.phone.key;
        if (!row.ok)
          row.why =
            row.shown !== offer || row.ways.join() !== (WAYS[kind] ?? []).join()
              ? `the offer shown: ${String(row.shown)} (${row.ways.join(", ")}; ${String(row.app)})`
              : k.focused !== true
                ? `the focus never reached the Start (${String(tabs)} Tabs)`
                : !(k.ringClear >= -0.5)
                  ? `focused, its ring under the offer: ${String(k.ringClear)} px`
                  : !(f.clear >= 0)
                    ? `Home at its foot, the Start under the offer: ${String(f.clear)} px`
                    : f.hit !== true
                      ? `at the Start's centre: ${String(f.atCentre)}`
                      : row.top.covered.length + f.covered.length > 0
                        ? `the offer lies over ${[...row.top.covered, ...f.covered].join(", ")}`
                        : `the tap started ${String(row.started)}, not ${row.phone.key}`;
        row.errors = errors.slice();
      } catch (e) {
        row.ok = false;
        row.why = String(e instanceof Error ? e.message : e);
      } finally {
        await b.close();
      }
      cases.push(row);
    }
    const noErrors = cases.every((r) => (r.errors ?? []).length === 0);
    return {
      ok: cases.every((r) => r.ok) && noErrors,
      browser: product,
      checks: { each_start_clear: cases.every((r) => r.ok), no_errors: noErrors },
      cases,
    };
  }

  /** `offer-android`: what a browser on Android is offered, in Chrome by its user agent (390 × 844, a finger; a phone
   *  run here before; every model the page can offer, `models.early`):
   *  - Home's card has the Android app first, with how many of the page's phones it runs, then the Home Screen;
   *  - every model's page has the same card at its foot, and on the pages of the others the Home Screen's way alone;
   *  - the Settings menu has the app's download, but on the pages of the others;
   *  - the card's × closes it on both pages for good, a reload included, and the menu keeps the download.
   *  The download's address is read, never asked for. */
  async function offerAndroid() {
    const UA =
      "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/153.0.0.0 Mobile Safari/537.36";
    // a phone run here before, and the browser's own install question, which it may give this page too, kept from it
    const RAN = `try { localStorage.setItem("ngfxe.install.ran", "1"); } catch {}
      addEventListener("beforeinstallprompt", (e) => { if (e.isTrusted) e.stopImmediatePropagation(); }, true);`;
    const QUESTION = `(() => {
      const e = new Event("beforeinstallprompt", { cancelable: true });
      e.prompt = () => Promise.resolve();
      e.userChoice = Promise.resolve({ outcome: "dismissed" });
      window.dispatchEvent(e);
      return true;
    })()`;
    const APK = /\/releases\/download\/android-v[\d.]+\/ngfxe-android\.apk$/;
    const at = withQuery(url, "flag.models.early", "on");
    const { b, p, errors } = await page({ at, viewport: PHONE, preload: RAN });
    const why = [];
    const models = [];
    const is = (what, got, want) => {
      if (got !== want) why.push(`${what}: ${String(got)}, not ${String(want)}`);
    };
    /** Home, its models listed, the page asked by the browser. */
    const home = async () => {
      await until(async () => ((await state(p))?.phase === "ready" ? true : null), 60000, "the app's Home");
      await until(() => has(p, "button[data-product]"), 30000, "Home's models");
      await p.eval(QUESTION);
    };
    const ways = () =>
      p.eval(`[...document.querySelectorAll("[data-install-way]")].map((w) => w.dataset.installWay).join()`);
    /** Whether the Settings menu has the download. */
    const inMenu = async () => {
      await press(p, true, 'button[aria-label="Settings"]');
      await until(() => has(p, '[role="menu"]'), 5000, "the Settings menu");
      const there = (await has(p, '[role="menu"] [data-item="android"]')) === true;
      await escape(p);
      await until(async () => ((await has(p, '[role="menu"]')) ? null : true), 5000, "the Settings menu shut");
      return there;
    };
    const toModel = async (product) => {
      await press(p, true, `button[data-product="${product}"]`);
      return until(
        () => p.eval(`document.querySelector("#ngfxe-model-h")?.textContent ?? null`),
        15000,
        `the page of ${product}`,
      );
    };
    const toHome = async () => {
      await press(p, true, "header button", "All phones");
      await until(() => has(p, "button[data-product]"), 15000, "Home again");
    };
    try {
      await p.send("Emulation.setUserAgentOverride", { userAgent: UA });
      await p.reload();
      await sleep(400);
      await home();
      await until(() => has(p, '[data-install-way="home"]'), 20000, "the card on Home");
      is("Home's card", await ways(), "app,home");
      const app = await p.eval(`(() => {
        const w = document.querySelector('[data-install-way="app"]');
        return { href: w.querySelector("a").href, says: w.querySelector("p").textContent };
      })()`);
      if (!APK.test(app.href)) why.push(`the download's address: ${app.href}`);
      is("Home's Settings menu has the download", await inMenu(), true);
      // each model's page: as many with the app's way as the card says it runs
      const [, runs, all] = /(\d+)\sof\s(\d+)\sphones/.exec(app.says) ?? [];
      const products = await p.eval(
        `[...document.querySelectorAll("button[data-product]")].map((e) => e.dataset.product)`,
      );
      for (const product of products) {
        const name = await toModel(product);
        const shown = await ways();
        models.push({ name, ways: shown });
        const apart = shown === "home";
        if (!apart) is(`the card of ${name}`, shown, "app,home");
        // the menu, once for each kind
        if (models.filter((m) => m.ways === shown).length === 1)
          is(`the menu of ${name} has the download`, await inMenu(), !apart);
        await toHome();
      }
      is("the phones the card counts", all, String(models.length));
      is("those it says the app runs", runs, String(models.filter((m) => m.ways === "app,home").length));
      if (runs === all) why.push("no phone without the app: its page isn't seen");
      // the ×, then both pages, and both again after a reload with the browser's question given once more
      await press(p, true, '[data-install-offer] button[aria-label="Not now"]');
      const gone = async (when) => {
        is(`Home's card ${when}`, await has(p, "[data-install-offer]"), null);
        await toModel(products[0]);
        is(`a model's card ${when}`, await has(p, "[data-install-offer]"), null);
        await toHome();
      };
      await gone("after its ×");
      await p.reload();
      await sleep(400);
      await home();
      // longer than the page waits for the question (`../src/model/pwa/offer.ts`'s `QUESTION_MS`)
      await sleep(2500);
      await gone("after a reload");
      is("the menu keeps the download", await inMenu(), true);
    } catch (e) {
      why.push(String(e instanceof Error ? e.message : e));
    } finally {
      await b.close();
    }
    return { ok: why.length === 0 && errors.length === 0, browser: b.product, why, models, errors };
  }

  /** `line-room`: the status line of Home, a model's page and the Skins page (*Loading…*, the core's news) moves nothing
   *  as it comes and goes, and hides nothing at the page's end, in Chrome: on a phone's window (a finger) and a desktop's
   *  (a mouse), each page at its top and scrolled to its end. The list read again, as when a tab is shown again: every
   *  control of the page is where it was, at the moment the line stands and after it. The line held: the same, the
   *  page's last control clear of it, itself at its centre, and so when the keyboard's focus brings it into view. Its
   *  words are a live region all the while. */
  async function lineRoom() {
    const windows = {
      phone: { viewport: PHONE },
      desktop: { viewport: { ...DESK, width: 1280, height: 640 }, extra: [MOUSE] },
    };
    // what the page's measures share: the controls of its scroller, their boxes, the line and the last control
    const TOOLS = `(() => {
      const main = () => document.querySelector("main");
      const bar = () => document.querySelector("footer[data-status-bar]");
      const controls = () =>
        [...main().querySelectorAll("button, a[href], input, select, summary")].filter(
          (e) => e.getClientRects().length > 0 && getComputedStyle(e).visibility === "visible",
        );
      const r2 = (v) => Math.round(v * 100) / 100;
      const named = (e) => (e.getAttribute("aria-label") || e.textContent || e.tagName).trim().replace(/\\s+/g, " ").slice(0, 40);
      const places = () => {
        const m = main();
        return {
          boxes: controls().map((e) => {
            const r = e.getBoundingClientRect();
            return [named(e), r2(r.left), r2(r.top), r2(r.width), r2(r.height)];
          }),
          scroll: [r2(m.scrollTop), m.scrollHeight - m.clientHeight],
          stands: !bar().hasAttribute("data-status-bar-away"),
          live: !!bar().querySelector('[role="status"][aria-live="polite"]'),
        };
      };
      const last = () => {
        const e = controls().at(-1);
        const r = e.getBoundingClientRect();
        const b = bar().getBoundingClientRect();
        const at = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
        return { name: named(e), clear: r2(b.top - r.bottom), hit: !!at && (at === e || e.contains(at)) };
      };
      // the list read again as a window focused again reads it, and the controls as the line stands
      const read = () =>
        new Promise((done) => {
          let during = null;
          const seen = new MutationObserver(() => {
            const now = places();
            if (now.stands) during = now;
            else if (during !== null) {
              seen.disconnect();
              done(during);
            }
          });
          seen.observe(bar(), { attributes: true });
          setTimeout(() => {
            seen.disconnect();
            done(during);
          }, 5000);
          window.dispatchEvent(new Event("focus"));
        });
      const hold = () => {
        const mark = document.createElement("span");
        mark.id = "ngfxe-line-held";
        mark.textContent = "Held";
        bar().querySelector("[data-diag-slot]").append(mark);
      };
      window.__line = { places, last, read, hold, main, controls };
      return true;
    })()`;
    /** The controls that moved between two readings, at most four said. */
    const moved = (a, b) => {
      if (a.boxes.length !== b.boxes.length) return [`${a.boxes.length} controls, then ${b.boxes.length}`];
      return a.boxes
        .map((box, i) => [box, b.boxes[i]])
        .filter(([x, y]) => x.some((v, i) => (typeof v === "number" ? Math.abs(v - y[i]) > 0.5 : v !== y[i])))
        .slice(0, 4)
        .map(([x, y]) => `${x[0]}: ${x.slice(1).join(" ")} to ${y.slice(1).join(" ")}`);
    };
    const cases = [];
    const errorsSeen = [];
    let product = null;
    for (const [name, how] of Object.entries(windows)) {
      const phone = name === "phone";
      const { b, p, errors } = await page({ at: demo({ still: "1" }), ...how });
      product = b.product;
      const look = async (where) => {
        await p.eval("document.fonts.ready.then(() => true)");
        await p.eval(TOOLS);
        for (const end of [false, true]) {
          const row = { window: name, page: where, at: end ? "end" : "top" };
          const why = [];
          await p.eval(
            `(() => { const m = window.__line.main(); m.scrollTop = ${end ? "m.scrollHeight" : "0"}; return true; })()`,
          );
          // past the least time between two readings (`../src/app/libraryWatch.ts`'s `READ_GAP_MS`)
          await sleep(2300);
          const before = await p.eval("window.__line.places()");
          row.scrolls = before.scroll[1] > 0;
          const during = await p.eval("window.__line.read()");
          await sleep(100);
          const after = await p.eval("window.__line.places()");
          if (before.stands || after.stands) why.push("the line stands with nothing to say");
          if (during === null) why.push("the line never stood while the list was read");
          else why.push(...moved(before, during).map((m) => `as the list was read: ${m}`));
          why.push(...moved(before, after).map((m) => `after it was read: ${m}`));
          await p.eval("window.__line.hold(); true");
          await until(
            async () => ((await p.eval("window.__line.places()")).stands ? true : null),
            5000,
            "the line held",
          );
          const held = await p.eval("window.__line.places()");
          why.push(...moved(before, held).map((m) => `the line held: ${m}`));
          if (![before, during ?? held, after, held].every((r) => r.live)) why.push("no live region");
          await keep(p, `line-${name}-${where}-${row.at}`);
          if (end) row.last = await p.eval("window.__line.last()");
          else {
            // the last control brought into view by the keyboard's focus, the line standing
            await p.eval("window.__line.controls().at(-1).focus(); true");
            await sleep(300);
            row.last = await p.eval("window.__line.last()");
            await p.eval("document.activeElement.blur(); true");
          }
          if (!(row.last.clear >= 0)) why.push(`${row.last.name} under the line: ${String(row.last.clear)} px`);
          if (row.last.hit !== true) why.push(`${row.last.name} not at its own centre`);
          await p.eval(`document.getElementById("ngfxe-line-held").remove(); true`);
          await until(
            async () => ((await p.eval("window.__line.places()")).stands ? null : true),
            5000,
            "the line gone",
          );
          row.ok = why.length === 0;
          if (!row.ok) row.why = why;
          cases.push(row);
        }
      };
      try {
        await until(() => has(p, PHONE_ROWS), 30000, "Home's phones");
        await look("home");
        await press(p, phone, 'button[data-product="AB-12"]');
        await until(() => has(p, "[data-images]"), 15000, "the model's images");
        await look("model");
        await press(p, phone, "header button", "All phones");
        await until(() => has(p, PHONE_ROWS), 15000, "Home again");
        await press(p, phone, 'button[aria-label="Skin editor"]');
        await until(() => has(p, '[data-skin-package="demo-phone"] [data-skin-tile] img'), 15000, "a skin's tile");
        await look("skins");
      } catch (e) {
        cases.push({ window: name, ok: false, why: [String(e instanceof Error ? e.message : e)] });
      } finally {
        errorsSeen.push(...errors);
        await b.close();
      }
    }
    // Home is longer than either window: its end is one that a scroll reaches
    const scrolled = Object.keys(windows).every((w) =>
      cases.some((r) => r.window === w && r.page === "home" && r.at === "end" && r.scrolls),
    );
    const checks = {
      still: cases.length === 12 && cases.every((r) => r.ok),
      scrolled,
      no_errors: errorsSeen.length === 0,
    };
    return { ok: Object.values(checks).every(Boolean), browser: product, checks, cases, errors: errorsSeen };
  }

  /** `narrower`: a window over Home on a phone, the phone's own window made narrower under it (393 px to 360, as a
   *  foldable or a split screen makes it), in Chrome. For a frame Home's top bar needs more room than it has, the page
   *  is laid out wider than the window and the dialog with it, until the bar gives a word away: the page says no error
   *  meanwhile, the dialog ends as wide as the window with nothing past its edge, and it still answers a finger. */
  async function narrower() {
    const wide = { width: 393, height: 659, deviceScaleFactor: 3, mobile: true };
    const { b, p, errors } = await page({ at: demo({ card: "full", still: "1" }), viewport: wide });
    const r = {};
    try {
      await until(() => has(p, PHONE_ROWS), 30000, "Home's phones");
      await press(p, true, 'button[aria-label="Actions for Everyday phone"]');
      await press(p, true, '[role="menuitem"]', "Phone content…");
      await until(() => has(p, '[role="dialog"] [data-files-read="ready"]'), 15000, "the phone's content");
      await sleep(800);
      const read = `(() => {
        const d = document.querySelector('[role="dialog"]')?.getBoundingClientRect();
        return { window: innerWidth, dialog: d ? Math.round(d.width) : null, over: document.documentElement.scrollWidth - innerWidth };
      })()`;
      r.before = await p.eval(read);
      const earlier = errors.length;
      await p.send("Emulation.setDeviceMetricsOverride", { ...wide, width: 360, height: 640 });
      await sleep(800);
      r.after = await p.eval(read);
      r.said = errors.slice(earlier);
      await press(p, true, '[data-files-kind="all"]');
      // the kinds give way to the files of the one opened
      r.answers = await until(
        async () => !(await has(p, '[role="dialog"] [data-files-kind]')) || null,
        5000,
        "all the phone's files",
      ).then(
        () => true,
        () => false,
      );
    } finally {
      await b.close();
    }
    const whole = (x, width) => x.window === width && x.dialog === width && x.over <= 0;
    return {
      ok: whole(r.before, 393) && whole(r.after, 360) && r.answers && errors.length === 0,
      ...r,
      errors,
    };
  }

  /** `other-emulators`: *Try other projects* on Home (`../src/features/emulators`), on the demo core. Under a mouse
   *  (1440 × 900) the top bar's link opens its dialog by a click and by the keyboard (Enter on the focused link):
   *  its title, the DCT-3 emulator's card, and its two links, each a new tab (`target="_blank"`, no referrer) named
   *  whole for a screen reader, its words what a reader sees; the focus inside as it opens; Escape closes it and the
   *  keyboard is back on the button. Under a finger (600 and 360 px wide) the button, or the Settings menu's item where
   *  the bar has no room for it (an action sheet), opens it too, and Close at its foot closes it, the button taking
   *  the focus back (a sheet's row leaves it to the page, as for every dialog the sheet opens). Nothing is fetched from
   *  the links' sites. */
  async function otherEmulators() {
    const rows = [];
    const SITE = "https://retro-phone.com/";
    const SOURCE = "https://github.com/djr-747/nokia-dct3-emulator";
    const WANT = [
      [
        SITE,
        "_blank",
        "noreferrer",
        "Open retro-phone.com, the DCT-3 emulator's site (opens in a new tab)",
        "Open retro-phone.com",
      ],
      [SOURCE, "_blank", "noreferrer", "DCT-3 emulator's source on GitHub (opens in a new tab)", "Source on GitHub"],
    ];
    /** The dialog as the page has it: its title, its cards' names, its links (address, target, rel, whole name,
     *  words), whether the focus is inside, and what has it; null while it is not open. */
    const READ = `(() => {
      const d = document.querySelector("[data-emulators-dialog]");
      if (!d || d.getAttribute("data-state") !== "open") return null;
      const a = document.activeElement;
      return {
        title: d.querySelector('[data-slot="dialog-title"]')?.textContent ?? null,
        cards: [...d.querySelectorAll("[data-other-emulator] h3")].map((h) => h.textContent),
        links: [...d.querySelectorAll("a[href]")].map((l) => [
          l.getAttribute("href"),
          l.getAttribute("target"),
          l.getAttribute("rel"),
          l.getAttribute("aria-label"),
          l.textContent,
        ]),
        inside: d.contains(a),
        focused: a ? (a.getAttribute("aria-label") ?? a.textContent ?? "").trim() : null,
      };
    })()`;
    /** Where the button is: in the bar (shown), else away in the Settings menu. */
    const BUTTON_SHOWN = `(() => {
      const b = document.querySelector('header [data-project-link="emulators"]');
      return !!b && b.getClientRects().length > 0;
    })()`;
    const ON_BUTTON = `document.activeElement === document.querySelector('header [data-project-link="emulators"]')`;
    const ON_SETTINGS = `document.activeElement === document.querySelector('header button[aria-label="Settings"]')`;
    const opened = (p) => until(() => p.eval(READ), 10000, "the other projects' dialog");
    const gone = (p) =>
      until(
        async () => ((await p.eval(`!!document.querySelector("[data-emulators-dialog]")`)) ? null : true),
        5000,
        "the dialog closed",
      );
    const right = (d) =>
      d !== null &&
      d.title === "Other projects" &&
      JSON.stringify(d.cards) === JSON.stringify(["DCT-3 emulator"]) &&
      JSON.stringify(d.links) === JSON.stringify(WANT);
    const ready = (p) =>
      until(async () => ((await state(p))?.phase === "ready" ? true : null), 60000, "the app's Home");
    const key = async (p, k, code, vk) => {
      // Enter carries its character, as a keyboard's does: a button takes it as a press
      const text = k === "Enter" ? { text: "\r", unmodifiedText: "\r" } : {};
      await p.send("Input.dispatchKeyEvent", { type: "keyDown", key: k, code, windowsVirtualKeyCode: vk, ...text });
      await p.send("Input.dispatchKeyEvent", { type: "keyUp", key: k, code, windowsVirtualKeyCode: vk });
      await sleep(400);
    };
    // the links' sites never asked for: any request to them is a fault here
    const asked = [];
    const watchOut = async (b, p) => {
      b.cdp.on((msg) => {
        if (msg.method !== "Network.requestWillBeSent" || msg.sessionId !== p.sessionId) return;
        const u = msg.params.request?.url ?? "";
        if (u.startsWith(SITE) || u.startsWith("https://github.com/")) asked.push(u);
      });
      await p.send("Network.enable", {});
    };
    {
      const { b, p } = await open(false);
      try {
        await watchOut(b, p);
        await ready(p);
        // a click: the dialog opens, its links right, the focus inside; Escape, and the keyboard is on the button
        await press(p, false, 'header [data-project-link="emulators"]');
        const clicked = await opened(p);
        await escape(p);
        await gone(p);
        const back = await p.eval(ON_BUTTON);
        rows.push({
          where: "1440, mouse, a click",
          ok: right(clicked) && clicked.inside && back,
          dialog: clicked,
          back,
        });
        // the keyboard: Enter on the focused button opens it, the focus inside; Tab stays inside; Escape, and back
        await p.eval(`document.querySelector('header [data-project-link="emulators"]').focus(); true`);
        await key(p, "Enter", "Enter", 13);
        const typed = await opened(p);
        const tabbed = [];
        for (let i = 0; i < 4; i++) {
          await key(p, "Tab", "Tab", 9);
          tabbed.push(await p.eval(READ));
        }
        const kept = tabbed.every((t) => t !== null && t.inside);
        const reached = tabbed.map((t) => t?.focused ?? null);
        const both = WANT.every(([, , , name]) => reached.includes(name));
        await escape(p);
        await gone(p);
        const backK = await p.eval(ON_BUTTON);
        rows.push({
          where: "1440, mouse, the keyboard",
          ok: right(typed) && typed.inside && kept && both && backK,
          dialog: typed,
          reached,
          back: backK,
        });
      } finally {
        await b.close();
      }
    }
    for (const width of [600, 360]) {
      const { b, p } = await page({ at: demo(), viewport: { ...PHONE, width } });
      try {
        await watchOut(b, p);
        await ready(p);
        const inBar = await p.eval(BUTTON_SHOWN);
        if (inBar) await press(p, true, 'header [data-project-link="emulators"]');
        else {
          await press(p, true, 'header button[aria-label="Settings"]');
          const at = await settledCentre(p, '[data-item="emulators"]');
          await tap(p, at);
          await sleep(450);
        }
        const d = await opened(p);
        // Close at its foot, a finger's
        const close = await settledCentre(p, '[data-emulators-dialog] [data-slot="dialog-footer"] button', "Close");
        await tap(p, close);
        await gone(p);
        const back = await p.eval(inBar ? ON_BUTTON : ON_SETTINGS);
        rows.push({
          where: `${width}, finger, ${inBar ? "the bar" : "the Settings menu"}`,
          ok: right(d) && (back || !inBar),
          dialog: d,
          back,
        });
      } finally {
        await b.close();
      }
    }
    return {
      ok: rows.length === 4 && rows.every((r) => r.ok) && asked.length === 0,
      checks: { each_way_opens_it: rows.every((r) => r.ok), nothing_fetched_from_the_sites: asked.length === 0 },
      rows,
      ...(asked.length ? { asked } : {}),
    };
  }

  return {
    kit,
    audit: auditPages,
    touchUi,
    jank,
    toasts,
    motion,
    rings,
    ringRoom,
    scheme,
    pressFill,
    offerRoom,
    offerAndroid,
    lineRoom,
    narrower,
    otherEmulators,
  };
}
