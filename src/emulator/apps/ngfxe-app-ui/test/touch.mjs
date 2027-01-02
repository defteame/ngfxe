// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `touch-app` scene: every touch on the app does what the finger meant, on a phone's window, by the DevTools'
// touch (`Input.dispatchTouchEvent` with the page emulating a touch screen): a slow drag, a flick, a scroll that stops
// on a control, a tap, a finger held, a double tap, a turn; and the page's own record of what changed.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { ensurePhone, keyCentre, menuAway, powerOn, toHome } from "./drive.mjs";

/** The phones' windows the touch scene runs on (`--devices iphone,android`): an iPhone's and an Android's. */
const TOUCH_DEVICES = [
  { id: "iphone", viewport: { width: 390, height: 844, deviceScaleFactor: 3, mobile: true } },
  { id: "android", viewport: { width: 412, height: 915, deviceScaleFactor: 2.625, mobile: true } },
];

/** A finger's touch point at `x`, `y`, 3 mm round at a phone's density. */
const fingerAt = (x, y) => ({ x, y, radiusX: 9, radiusY: 9, force: 1 });

/** A finger set down at `from` and dragged `dy` (negative: up, scrolling the list on) in `steps` moves `stepMs` apart
 *  (14 moves 20 ms apart: a slow drag; 6 moves 8 ms apart: a flick the browser carries on), held still `endMs` before
 *  it lifts (a scroll that stops on a control). */
async function fingerDrag(p, from, dy, { steps = 14, stepMs = 20, endMs = 0 } = {}) {
  await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [fingerAt(from.x, from.y)] });
  for (let i = 1; i <= steps; i++) {
    await p.send("Input.dispatchTouchEvent", {
      type: "touchMove",
      touchPoints: [fingerAt(from.x, from.y + (dy * i) / steps)],
    });
    await sleep(stepMs);
  }
  if (endMs > 0) await sleep(endMs);
  await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
}

/** A finger's tap at `at`, down `ms`. */
async function fingerPress(p, at, ms = 50) {
  await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [fingerAt(at.x, at.y)] });
  await sleep(ms);
  await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
}

/** What a finger could change, as the page has it: the page, the open dialogs and menus, the running phone's pause, the
 *  keys the core was given (the demo core's key edge count), the connectors' lamps and the menu's switches, the open
 *  menu section; the page's zoom. */
function touchFacts(p) {
  return p.eval(`(() => {
    const s = window.__ngfxe.state();
    const ph = s.phone ?? {};
    return {
      route: s.route,
      dialog: s.dialog,
      // a menu shown as a sheet (the phone's menu; an action sheet under a finger) is a menu, not a dialog
      dialogs: [...document.querySelectorAll('[role=dialog],[role=alertdialog]')].filter((d) => !d.matches('[data-menu]') && !d.querySelector('[data-menu]') && d.dataset.slot !== "menu-sheet").length,
      menus: document.querySelectorAll('[role=menu]').length,
      paused: ph.paused ?? null,
      fast: ph.fast ?? null,
      keyEdges: s.core?.keyEdges ?? null,
      lamps: [...document.querySelectorAll('[data-menu-group] [data-key]')].map((e) => e.dataset.key + '=' + e.getAttribute('aria-pressed')).join(' '),
      ticks: [...document.querySelectorAll('[role=dialog] [role=checkbox], [role=dialog] [role=switch], [role=dialog] [role=radio]')].map((e) => e.getAttribute('aria-checked')).join(''),
      sliders: [...document.querySelectorAll('[role=dialog] input[type=range]')].map((e) => e.value).join(' '),
      section: document.querySelector('[data-menu="expanded"]')?.dataset.menuOpen ?? null,
      zoom: Math.round((visualViewport?.scale ?? 1) * 100) / 100,
    };
  })()`);
}

/** The facts that differ, `[before, after]` each. */
function factsMoved(a, b) {
  return Object.fromEntries(
    Object.keys(b)
      .filter((k) => a[k] !== b[k])
      .map((k) => [k, [a[k], b[k]]]),
  );
}

/** The first element of `selector` (whose words hold `text`) brought to its scroller's middle: its point (`x` near its
 *  left where it is wide, as a thumb lands), its box, and the scroller's scroll then (`scroller`, else the nearest one
 *  that scrolls). */
async function touchTarget(p, selector, text = "", scroller = null) {
  return p.eval(`(() => {
    const el = [...document.querySelectorAll(${JSON.stringify(selector)})].find((e) => e.getClientRects().length > 0 &&
      ((e.textContent || '').includes(${JSON.stringify(text)}) || e.getAttribute('aria-label') === ${JSON.stringify(text)}));
    if (!el) return null;
    el.scrollIntoView({ block: 'center' });
    const sc = ${scroller === null ? "null" : `document.querySelector(${JSON.stringify(scroller)})`};
    const r = el.getBoundingClientRect();
    return {
      x: r.left + Math.min(r.width / 2, 40), y: r.top + r.height / 2, w: r.width, h: r.height,
      top: sc ? sc.scrollTop : null, room: sc ? sc.scrollHeight - sc.clientHeight - sc.scrollTop : null,
    };
  })()`);
}

/** The scroll of `scroller` now. */
function scrollOf(p, scroller) {
  return p.eval(`document.querySelector(${JSON.stringify(scroller)})?.scrollTop ?? null`);
}

/** The phone's size and box now: the scale shown, whether that is Fit between two scales (`between`) and how many times
 *  its own pixels it shows the display at then (`times`, else the scale), the box's own and shown width, its transform,
 *  its easings, the hint its holder gives (a pinch's scale). */
function boxFacts(p) {
  return p.eval(`(() => {
    const s = window.__ngfxe.state();
    const el = document.querySelector('[data-phone-keys]');
    const between = s.phone.size === 'fit' ? (s.phone.measure?.between ?? null) : null;
    return { scale: s.phone.scale, between: between !== null, times: between?.exact ?? s.phone.scale, keyEdges: s.core?.keyEdges ?? null, keys: s.phone.keys_down.length,
      w: el.getBoundingClientRect().width, lw: el.offsetWidth, transform: el.style.transform, easing: el.getAnimations().length,
      hint: Number(el.parentElement.style.scale || 1) };
  })()`);
}

/** The step a pinch's scale `s` stands at from `step` (the page's `pinchStep`: one step on past each threshold, half
 *  way to the next and 0.1 more), 1..8. */
export function pinchStepOf(s, step) {
  let n = step;
  while (n < 8 && s >= n + 0.6) n++;
  while (n > 1 && s <= n - 0.6) n--;
  return n;
}

/** By how much two fingers' distance changes before a size follows it (the page's `PINCH_SLOP`), CSS pixels. */
const SLOP = 12;

/** How many times as large two fingers `d` px apart make the phone that are moved to `ratio` times that: the distance
 *  counts from where the size began to follow it. */
export function pinchedBy(ratio, d) {
  const more = d * ratio - d;
  return Math.abs(more) < SLOP ? 1 : (d * ratio) / (d + Math.sign(more) * SLOP);
}

/** Two fingers pinched on the phone: set down at `a` and `b`, moved along the line between them to `ratio` times their
 *  distance in `steps` moves `stepMs` apart, lifted together. Records per move how far the phone follows (`hint`: the
 *  most off 1), the scales it was laid out at (`scales`) and the keys held (`pressed`); whether it eased (`eased`, seen in
 *  the page's frames) and how long those took; the display centre's drift; `mid()` at the middle move; the facts before
 *  and once settled. */
async function pinchOn(p, a, b, ratio, { steps, stepMs, mid = null }) {
  const c = { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
  const at = (pt, k, id) => ({ ...fingerAt(c.x + (pt.x - c.x) * k, c.y + (pt.y - c.y) * k), id });
  const before = await boxFacts(p);
  await p.eval(`(() => { const f = (window.__frames = { on: true, t: [], eased: false }); let last = performance.now();
    const tick = (t) => { f.t.push(t - last); last = t; f.eased ||= [...document.querySelectorAll('[data-phone-keys], [data-scene-host]')].some((el) => el.getAnimations().length > 0); if (f.on) requestAnimationFrame(tick); }; requestAnimationFrame(tick); })()`);
  await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [at(a, 1, 0)] });
  await sleep(30);
  await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [at(a, 1, 0), at(b, 1, 1)] });
  const lcdX = () =>
    p.eval(
      `(() => { const r = document.querySelector('[data-lcd]').getBoundingClientRect(); return r.left + r.width / 2; })()`,
    );
  const x0 = await lcdX();
  let hint = 0;
  let pressed = 0;
  const scales = [];
  for (let i = 1; i <= steps; i++) {
    const k = 1 + ((ratio - 1) * i) / steps;
    await p.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [at(a, k, 0), at(b, k, 1)] });
    const f = await boxFacts(p);
    hint = Math.max(hint, Math.abs(f.hint - 1));
    if (scales.at(-1) !== f.scale) scales.push(f.scale);
    pressed = Math.max(pressed, f.keys);
    if (mid && i === Math.round(steps / 2)) await mid();
    await sleep(stepMs);
  }
  await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  await sleep(SETTLED_MS);
  // (one that stands off the stage's middle at Fit goes to its place at the new size in an ease of its own)
  await until(async () => (await boxFacts(p)).easing === 0 || null, 1500, "the phone at rest").catch(() => null);
  const { eased, ...frames } =
    await p.eval(`(() => { const f = window.__frames; f.on = false; const t = f.t.slice(1).sort((a, b) => a - b);
    return { eased: f.eased, n: t.length, p95: Math.round(t[Math.floor(t.length * 0.95)] * 10) / 10, max: Math.round(t[t.length - 1] * 10) / 10 }; })()`);
  const drift = Math.round(Math.abs((await lcdX()) - x0) * 10) / 10;
  return {
    before,
    after: await boxFacts(p),
    hint: Math.round(hint * 1000) / 1000,
    scales,
    eased,
    drift,
    pressed,
    frames,
  };
}

/** Long enough for a change of size to have eased in (its 220 ms, and a frame or two). */
const SETTLED_MS = 450;

/** The room beside a phone's case that a sign takes (the page's `PILL_ROOM`), CSS pixels. */
const SIGN_ROOM = 26;

/** Every touch on the app does what the finger meant (`touch-app`; the demo core, whose key edges it counts;
 *  `--devices iphone,android`; `--shots DIR`). On each phone's window, by the DevTools' touch alone: a scroll started
 *  on a control (a Start, a menu title, a checkbox, a connector, a button, the View button or its sheet's controls)
 *  scrolls and changes nothing; a tap acts once; a finger held on a key's row holds it until it lifts; every control of
 *  Actions and Configuration is 44 × 44 px; sheets close as drawn (a tap on the scrim, or ✕ at full width); a dialog
 *  closes by a tap outside, and in a low window all of it is reached; a press on a button that the keyboard's coming or
 *  going moves, or the browser's scrolling back to the field as the finger lifts, counts for that button; a finger on the
 *  phone presses its key once, on a sheet over it none; two fingers have the phone follow them and lay it out once, as
 *  they lift, at a whole step, eased, the display's centre still, no key pressed; no control's words are selectable; a
 *  double tap never zooms; turned on its side, the open section still scrolls. */
export async function touchApp({ page, url, devices: ids, shots }) {
  if (shots) mkdirSync(shots, { recursive: true });
  const at = new URL(url);
  at.search = "?core=demo";
  const results = [];
  const allErrors = [];
  for (const dev of TOUCH_DEVICES.filter((d) => ids.includes(d.id))) {
    const { b, p, errors } = await page({ viewport: dev.viewport, at: at.href });
    const rows = [];
    /** A row of the scene: `ok` and what it measured. */
    const row = (name, ok, facts = {}) => {
      rows.push({ row: name, ok: !!ok, ...facts });
    };
    const keep = async (name) => {
      if (!shots || dev.id !== "iphone") return;
      const { data } = await p.send("Page.captureScreenshot", { format: "png" });
      writeFileSync(join(shots, `touch-app-${dev.id}-${name}.png`), Buffer.from(data, "base64"));
    };
    /** A scroll started on `selector`'s element in `scroller` (`how`: "drag", "flick", "stop" — a scroll that stops
     *  on it): nothing of `touchFacts` changed, the scroller moved. */
    const scrollFrom = async (name, selector, text, scroller, how = "drag") => {
      const t = await touchTarget(p, selector, text, scroller);
      if (!t) return row(name, false, { missing: selector });
      await sleep(250);
      const before = await touchFacts(p);
      const dy = t.room > 60 ? -110 : 110;
      if (how === "flick") await fingerDrag(p, t, dy * 1.5, { steps: 6, stepMs: 8 });
      else if (how === "stop") await fingerDrag(p, { x: t.x, y: t.y - dy }, dy, { steps: 10, stepMs: 20, endMs: 150 });
      else await fingerDrag(p, t, dy);
      await sleep(how === "flick" ? 900 : 500);
      const after = await touchFacts(p);
      const scrolled = Math.round(((await scrollOf(p, scroller)) ?? 0) - (t.top ?? 0));
      const moved = factsMoved(before, after);
      row(name, Object.keys(moved).length === 0 && Math.abs(scrolled) >= 40, {
        how,
        scrolled,
        moved,
        at: [Math.round(t.x), Math.round(t.y)],
        room: t.room,
        dy,
      });
    };
    /** A finger's tap on `selector`'s element: what it changed, for `ok` to judge. */
    const tapOn = async (name, selector, text, ok, ms = 50) => {
      const t = await touchTarget(p, selector, text);
      if (!t) return row(name, false, { missing: selector });
      await sleep(250);
      const before = await touchFacts(p);
      await fingerPress(p, t, ms);
      await sleep(500);
      const after = await touchFacts(p);
      const moved = factsMoved(before, after);
      row(name, ok(moved, before, after), { moved });
      return moved;
    };
    const escape = async () => {
      const esc = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };
      await p.key(esc, true);
      await p.key(esc, false);
      await sleep(300);
    };
    try {
      // Home: a list scrolled from a row's controls; a menu; the configuration's sheet
      await ensurePhone(p);
      await toHome(p);
      await sleep(400);
      await scrollFrom("Home: scrolled from a row's Start", "button[aria-label^='Start ']", "", "main");
      await toHome(p);
      await scrollFrom("Home: scrolled from a row's menu title", "button[aria-label^='Actions for']", "", "main");
      await toHome(p);
      await scrollFrom(
        "Home: flicked from a row's menu title",
        "button[aria-label^='Actions for']",
        "",
        "main",
        "flick",
      );
      await toHome(p);
      await tapOn(
        "Home: a row's menu title tapped",
        "button[aria-label^='Actions for']",
        "",
        (m) => m.menus?.[1] === 1,
      );
      const item = await touchTarget(p, "[role=menu] [role=menuitem]", "Rename");
      const f0 = await touchFacts(p);
      await fingerDrag(p, item, -60, { steps: 10 });
      await sleep(400);
      row("Home: a drag from a menu's item", Object.keys(factsMoved(f0, await touchFacts(p))).length === 0, {
        moved: factsMoved(f0, await touchFacts(p)),
      });
      await tapOn(
        "Home: the menu's Configure… tapped",
        "[role=menu] [role=menuitem]",
        "Configure",
        (m) => m.dialogs?.[1] === 1,
      );
      await keep("dialog");
      const sheet = "[role=dialog] .overflow-auto";
      await scrollFrom("Configure: scrolled from a checkbox", "[role=dialog] [role=checkbox]", "", sheet);
      await tapOn(
        "Configure: a checkbox tapped",
        "[role=dialog] [role=checkbox]",
        "",
        (m) => !!m.ticks && Object.keys(m).length === 1,
      );
      await tapOn(
        "Configure: tapped back",
        "[role=dialog] [role=checkbox]",
        "",
        (m) => !!m.ticks && Object.keys(m).length === 1,
      );
      /** Leaves the configuration's sheet as a finger does, by what is drawn: a tap on the scrim where one shows
       *  (beside the sheet, from 640 px), else its ✕ (a phone's window, the sheet its whole width); closed, nothing
       *  else pressed. */
      const wayOut = async (name) => {
        const g0 = await touchFacts(p);
        const out = await p.eval(`(() => {
          const d = [...document.querySelectorAll('[role=dialog]')].find((x) => !x.querySelector('[data-menu]') && !x.matches('[data-menu]'));
          const r = d.getBoundingClientRect();
          if (r.left >= 24) return { how: "scrim", x: Math.round(r.left / 2), y: Math.round(innerHeight / 2) };
          if (r.top >= 24) return { how: "scrim", x: 8, y: Math.round(r.top / 2) };
          const c = d.querySelector('[data-slot="sheet-close"]').getBoundingClientRect();
          return { how: "close", x: Math.round(c.left + c.width / 2), y: Math.round(c.top + c.height / 2) };
        })()`);
        await fingerPress(p, out, 40);
        await sleep(500);
        const g1 = await touchFacts(p);
        const moved = factsMoved(g0, g1);
        row(
          `${name}: ${out.how === "scrim" ? "a tap outside" : "its ✕ tapped"}`,
          g0.dialogs === 1 &&
            g1.dialogs === 0 &&
            ["route", "paused", "keyEdges", "lamps", "zoom"].every((k) => !(k in moved)),
          { way: out.how, at: [out.x, out.y], moved },
        );
        if (g1.dialogs > 0) await escape();
      };
      /** The dialog or sheet shown on a phone turned on its side with its keyboard up, a window this low: each field
       *  and button brought into view stands there whole and takes the finger. */
      const LOW = { ...dev.viewport, width: dev.viewport.height, height: 160 };
      const reachedLow = async (name) => {
        await p.send("Emulation.setDeviceMetricsOverride", LOW);
        await sleep(600);
        const lost = await p.eval(`(() => {
          const d = [...document.querySelectorAll('[role=dialog]')].at(-1);
          const all = [...d.querySelectorAll('button, input, select, textarea')].filter((e) => e.getClientRects().length > 0);
          return { of: all.length, lost: all.filter((e) => {
            e.scrollIntoView({ block: 'center' });
            const r = e.getBoundingClientRect();
            const at = (y) => { const f = document.elementFromPoint(r.left + r.width / 2, y); return f !== null && (e.contains(f) || f.contains(e) && f !== d && !f.matches('[data-slot$=body]')); };
            return !(r.top >= 0 && r.bottom <= innerHeight && at(r.top + 3) && at(r.bottom - 3));
          }).map((e) => (e.getAttribute('aria-label') || e.name || e.textContent).slice(0, 30)) };
        })()`);
        await keep(`low-${name.toLowerCase()}`);
        row(
          `${name}: sideways with the keyboard up, all of it is reached`,
          lost.of > 1 && lost.lost.length === 0,
          lost,
        );
        await p.send("Emulation.setDeviceMetricsOverride", dev.viewport);
        await sleep(600);
      };
      await reachedLow("Configure");
      await wayOut("Configure");
      // a dialog's form, its field and its foot's buttons
      await fingerPress(p, await touchTarget(p, "button[aria-label^='Actions for']"));
      await sleep(600);
      await fingerPress(p, await touchTarget(p, "[role=menu] [role=menuitem]", "Rename"));
      await sleep(800);
      await reachedLow("Rename");
      await escape();
      await sleep(400);
      // where a scrim shows, a tablet's window (from 640 px) under the same finger: the sheet beside it, closed by a tap
      // on it; then the phone's window again
      await p.send("Emulation.setDeviceMetricsOverride", {
        width: 820,
        height: 1180,
        deviceScaleFactor: 2,
        mobile: true,
      });
      await sleep(800);
      await tapOn(
        "Configure at 820: a row's menu title tapped",
        "button[aria-label^='Actions for']",
        "",
        (m) => m.menus?.[1] === 1,
      );
      await tapOn(
        "Configure at 820: the menu's Configure… tapped",
        "[role=menu] [role=menuitem]",
        "Configure",
        (m) => m.dialogs?.[1] === 1,
      );
      await wayOut("Configure at 820");
      await p.send("Emulation.setDeviceMetricsOverride", dev.viewport);
      await sleep(800);

      // the running phone's menu (the phone's shell): a sheet from the controls at the stage's foot, Actions
      await powerOn(p);
      await sleep(600);
      const sheetMenu = '[data-menu="sheet"]';
      const openMenu = async () => {
        if (await p.eval(`!!document.querySelector('${sheetMenu}')`)) return;
        await fingerPress(p, await touchTarget(p, '[data-menu-toggle="controls"]'));
        await until(() => p.eval(`!!document.querySelector('${sheetMenu}') || null`), 5000, "the menu's sheet");
        await sleep(500);
      };
      const tab = async (id) => {
        await fingerPress(p, await touchTarget(p, `${sheetMenu} [role=tab][data-section="${id}"]`));
        await sleep(400);
      };
      await openMenu();
      if (!(await p.eval(`!!document.querySelector('${sheetMenu} [data-section-body="actions"]')`)))
        await tab("actions");
      const well = `${sheetMenu} [data-menu-scroll]`;
      await keep("panel");
      const pause = '[data-menu-group="emulator"] [data-pause]';
      const unlimited = '[data-menu-group="emulator"] [role=radio][value="unlimited"]';
      await scrollFrom("Menu: scrolled from the Pause button", pause, "", well);
      await scrollFrom("Menu: scrolled from a segment (Speed: Unlimited)", unlimited, "", well);
      await scrollFrom(
        "Menu: scrolled from a connector (Charger)",
        '[data-menu-group="connectors"] [data-key="charger"]',
        "",
        well,
      );
      await keep("panel-scrolled");
      // the basic headset chosen on the Pop-Port, as a person would, so the headset's button takes a finger (greyed
      // without it); pulled out again after the button's hold below
      const hookRow = `${sheetMenu} [data-menu-group="connectors"] [data-key="hook"]`;
      const popPort = async (v) => {
        await p.eval(`(() => {
          const s = document.querySelector('${sheetMenu} select[name="actions_pop_port"]');
          s.value = ${JSON.stringify(v)};
          s.dispatchEvent(new Event("change", { bubbles: true }));
        })()`);
        await until(
          () => p.eval(`document.querySelector('${hookRow}')?.disabled === ${v === "" ? "true" : "false"} || null`),
          5000,
          `the Pop-Port at "${v}"`,
        );
        await sleep(250);
      };
      await popPort("headset");
      await scrollFrom(
        "Menu: flicked from a connector (Headset button)",
        '[data-menu-group="connectors"] [data-key="hook"]',
        "",
        well,
        "flick",
      );
      await scrollFrom("Menu: scrolled from a button", '[data-menu-group="network"] button', "Incoming message", well);
      await scrollFrom(
        "Menu: a scroll that stops on a connector (SIM)",
        '[data-menu-group="connectors"] [data-key="simout"]',
        "",
        well,
        "stop",
      );
      // Pause tapped: paused, the button Resume; Resume tapped: running again; nothing else
      const once = (key, to) => (m) => m[key]?.[1] === to && Object.keys(m).every((k) => k === key || k === "ticks");
      await tapOn("Menu: Pause tapped", pause, "", once("paused", true));
      const said = await p.eval(`document.querySelector('${pause}')?.textContent ?? ""`);
      row("Menu: the button then reads Resume", /^Resume/.test(said), { said });
      await tapOn("Menu: Resume tapped", pause, "", once("paused", false));
      // the speed's segments: Unlimited, then Realtime, each by a tap
      await tapOn("Menu: Unlimited tapped", unlimited, "", once("fast", true));
      await tapOn(
        "Menu: Realtime tapped",
        '[data-menu-group="emulator"] [role=radio][value="realtime"]',
        "",
        once("fast", false),
      );
      const plugged = (m) => /charger=true/.test(m.lamps?.[1] ?? "") && m.keyEdges?.[1] - m.keyEdges?.[0] === 1;
      await tapOn(
        "Menu: a connector tapped (Charger)",
        '[data-menu-group="connectors"] [data-key="charger"]',
        "",
        plugged,
      );
      await tapOn("Menu: tapped again", '[data-menu-group="connectors"] [data-key="charger"]', "", (m) =>
        /charger=false/.test(m.lamps?.[1] ?? ""),
      );
      // a finger held on a key's row (the headset's button, the basic headset in) holds it until it lifts
      const hook = await touchTarget(p, '[data-menu-group="connectors"] [data-key="hook"]');
      const h0 = await touchFacts(p);
      await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [fingerAt(hook.x, hook.y)] });
      await sleep(450);
      const held = await touchFacts(p);
      await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
      await sleep(400);
      const h1 = await touchFacts(p);
      row("Menu: a finger held on a key's row", held.keyEdges - h0.keyEdges === 1 && h1.keyEdges - h0.keyEdges === 2, {
        edges: [h0.keyEdges, held.keyEdges, h1.keyEdges],
      });
      await popPort("");
      // each control a finger reaches over 44 × 44 px (its own box, its label, or a hit area round it)
      const reach = (section) =>
        p.eval(`(() => {
          const sc = document.querySelector('${well}');
          const els = [...sc.querySelectorAll('button, [role=switch], [role=checkbox], [role=radio], select, input:not([type=hidden])')]
            .filter((e) => e.getClientRects().length > 0 && !e.closest('[data-menu-control] > label'));
          const its = (el, h) => !!h && (el === h || el.contains(h) || (h.closest('label') && h.closest('label').control === el) ||
            !!h.closest('[data-slot=slider-ground]')?.contains(el));
          const band = (el, cx, cy, dx, dy) => { let n = 0; for (let i = 1; i <= 40; i++) { if (!its(el, document.elementFromPoint(cx + dx * i, cy + dy * i))) break; n++; } return n; };
          const small = [];
          let least = Infinity;
          for (const el of els) {
            el.scrollIntoView({ block: 'center' });
            const r = el.getBoundingClientRect();
            const cx = r.left + r.width / 2, cy = r.top + r.height / 2;
            if (!its(el, document.elementFromPoint(cx, cy))) continue;
            const h = 1 + band(el, cx, cy, 0, -1) + band(el, cx, cy, 0, 1);
            const w = 1 + band(el, cx, cy, -1, 0) + band(el, cx, cy, 1, 0);
            least = Math.min(least, h, w);
            if (h < 44 || w < 44) small.push((el.getAttribute('aria-label') || el.dataset.key || el.id || el.textContent || el.tagName).trim().slice(0, 30) + ' ' + w + 'x' + h);
          }
          sc.scrollTop = 0;
          return { section: ${JSON.stringify(section)}, controls: els.length, least, small };
        })()`);
      const actions = await reach("actions");
      row("Menu: Actions' controls reached over 44 px", actions.small.length === 0 && actions.controls > 10, actions);
      await tab("config");
      // the Screen light stage (Look and feel, its radio card), whose light has its sliders
      await tapOn(
        "Menu: the Screen light stage tapped",
        `${sheetMenu} [data-slot=radio-card]`,
        "Screen light",
        (m) => !!m.ticks,
      );
      await sleep(300);
      const config = await reach("config");
      row(
        "Menu: Configuration's controls reached over 44 px",
        config.small.length === 0 && config.controls > 10,
        config,
      );
      // a slider: a scroll started on its track changes nothing (the browser's own range input would jump to the
      // finger); a finger along it slides it
      const range = `${sheetMenu} [data-slot=slider-ground]`;
      await scrollFrom("Menu: scrolled from a slider's track", range, "", well);
      const r0 = await touchFacts(p);
      const along = await touchTarget(p, range);
      await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [fingerAt(along.x, along.y)] });
      for (let i = 1; i <= 8; i++) {
        await p.send("Input.dispatchTouchEvent", {
          type: "touchMove",
          touchPoints: [fingerAt(along.x + 12 * i, along.y + 1)],
        });
        await sleep(20);
      }
      await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
      await sleep(400);
      const r1 = await touchFacts(p);
      row("Menu: a finger along a slider slides it", r1.sliders !== r0.sliders, { moved: factsMoved(r0, r1) });
      await tapOn("Menu: the minimal stage tapped", `${sheetMenu} [data-slot=radio-card]`, "Minimal", (m) => !!m.ticks);
      // a long press on a control selects none of its words (so no callout)
      const selectable =
        await p.eval(`[...document.querySelectorAll('${sheetMenu} [role=tab], ${sheetMenu} [role=switch], ${sheetMenu} [data-menu-scroll] label')]
        .filter((e) => !e.querySelector('input, textarea, select') && getComputedStyle(e).userSelect !== 'none')
        .map((e) => e.textContent.trim().slice(0, 30))`);
      row("Menu: no control's words selectable", selectable.length === 0, { selectable });
      // under a finger, five tabs and the key map under the head's ⋯ (*Keyboard map*): the Keyboard section in the
      // sheet, no tab chosen
      const sheetTabs = await p.eval(
        `[...document.querySelectorAll('${sheetMenu} [role=tab]')].map((t) => t.dataset.section)`,
      );
      row(
        "Menu: five tabs under a finger",
        sheetTabs.join() === ["actions", "files", "config", "snapshots", "status"].join(),
        { tabs: sheetTabs },
      );
      await fingerPress(p, await touchTarget(p, `${sheetMenu} [data-sheet-more]`));
      const mapItem = await until(
        () => touchTarget(p, '[role="menuitem"]', "Keyboard map"),
        5000,
        "the ⋯'s Keyboard map",
      ).catch(() => null);
      if (mapItem) {
        await sleep(400);
        await fingerPress(p, await touchTarget(p, '[role="menuitem"]', "Keyboard map"));
      }
      const keyMap = await until(
        () =>
          p.eval(`(() => {
            const s = document.querySelector('${sheetMenu}');
            const body = s?.querySelector('[data-section-body="keyboard"]');
            if (!body) return null;
            return { chosen: [...s.querySelectorAll('[role=tab][aria-selected="true"]')].map((t) => t.dataset.section) };
          })()`),
        5000,
        "the Keyboard section in the sheet",
      ).catch(() => null);
      row(
        "Menu: the ⋯'s Keyboard map opens the Keyboard section in the sheet",
        !!mapItem && keyMap?.chosen.length === 0,
        {
          item: !!mapItem,
          keyMap,
        },
      );
      // a press on Save while the device's keyboard comes or goes, as Android lays the page out in the room that is
      // left: Save stands elsewhere as the finger (the mouse) lifts, and it counts all the same, once; a finger that
      // slid off it gives it up
      const nameField = `${sheetMenu} input[name="snapshot_name"]`;
      const save = `${sheetMenu} [data-section-body="snapshots"] button[type="submit"]`;
      const room = (left) =>
        p.send("Emulation.setDeviceMetricsOverride", { ...dev.viewport, height: dev.viewport.height - left });
      const KEYBOARD = 310;
      const saves = async (name, { from, to, by, slid = 0 }) => {
        await room(from);
        await sleep(500);
        await openMenu();
        await tab("snapshots");
        const counted = () => p.eval(`Object.values(window.__ngfxe.state().snapshotsOf).flat().length`);
        await p.eval(`(() => { const f = document.querySelector('${nameField}'); f.focus(); f.select(); })()`);
        await p.send("Input.insertText", { text: name });
        const at = await touchTarget(p, save);
        await sleep(300);
        const was = await counted();
        const mouse = (type, y) =>
          p.send("Input.dispatchMouseEvent", { type, x: at.x, y, button: "left", clickCount: 1 });
        const finger = (type, y) =>
          p.send("Input.dispatchTouchEvent", { type, touchPoints: type === "touchEnd" ? [] : [fingerAt(at.x, y)] });
        if (by === "mouse") await mouse("mousePressed", at.y);
        else await finger("touchStart", at.y);
        await room(to);
        await sleep(300);
        if (slid !== 0) await finger("touchMove", at.y + slid);
        if (by === "mouse") await mouse("mouseReleased", at.y);
        else await finger("touchEnd");
        await sleep(700);
        const now = await p.eval(`(() => {
          const r = document.querySelector('${save}')?.getBoundingClientRect();
          return r ? { top: r.top, bottom: r.bottom, left: document.querySelector('${nameField}').value } : null;
        })()`);
        const away = now !== null && (at.y < now.top || at.y > now.bottom);
        const n = (await counted()) - was;
        row(`Snapshots: ${name}`, away && (slid === 0 ? n === 1 && now.left === "" : n === 0), {
          away,
          saved: n,
          now,
          at,
        });
      };
      await saves("Save as the keyboard comes", { from: 0, to: KEYBOARD, by: "finger" });
      await saves("Save as the keyboard goes", { from: KEYBOARD, to: 0, by: "finger" });
      await saves("Save by the mouse as the keyboard goes", { from: KEYBOARD, to: 0, by: "mouse" });
      await saves("slid off Save as the keyboard goes", { from: KEYBOARD, to: 0, by: "finger", slid: 40 });
      await room(0);
      await sleep(800);
      // back to Actions once the sheet has risen again (a tap on a moving tab may miss it)
      await openMenu();
      await sleep(600);
      for (let i = 0; i < 3; i++) {
        if (await p.eval(`!!document.querySelector('${sheetMenu} [data-section-body="actions"]')`)) break;
        await tab("actions");
      }
      // a finger on the menu's sheet over the phone presses no key; on the phone, its key once
      const plain = await touchTarget(p, `${sheetMenu} [data-menu-group="phone-files"] h3`);
      const k0 = await touchFacts(p);
      await fingerPress(p, plain, 60);
      await sleep(200);
      await fingerDrag(p, plain, -80, { steps: 10 });
      await sleep(400);
      const k1 = await touchFacts(p);
      row("Menu over the phone: no key pressed", k1.keyEdges === k0.keyEdges, { edges: [k0.keyEdges, k1.keyEdges] });
      await menuAway(p);
      const five = await keyCentre(p, "5");
      const k2 = await touchFacts(p);
      await fingerPress(p, five, 80);
      await sleep(500);
      const k3 = await touchFacts(p);
      row("Phone: a finger on the 5 presses it once", k3.keyEdges - k2.keyEdges === 2, {
        edges: [k2.keyEdges, k3.keyEdges],
      });

      // two fingers pinched on the phone's screen, slowly closer and quickly apart: the phone follows them, laid out as
      // it was until they lift, eased on to a whole step and laid out there once, the display's centre staying put, no key
      // pressed
      const lcd = await p.eval(`(() => { const r = document.querySelector('[data-lcd]').getBoundingClientRect();
        return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
      const settled = (r, by, d) => {
        const ratio = pinchedBy(by, d);
        const n = pinchStepOf(r.before.times * ratio, r.before.scale);
        return (
          r.after.scale === n &&
          r.after.transform === "" &&
          r.after.easing === 0 &&
          r.after.hint === 1 &&
          Math.abs(r.after.w - r.after.lw) < 1 &&
          r.hint > 0.05 &&
          r.hint <= Math.abs(ratio - 1) + 0.041 &&
          r.scales.every((x) => x === r.before.scale) &&
          (n === r.before.scale || r.eased) &&
          // at Fit between two scales the signs beside its case may have it off the stage's middle, by their room
          r.drift <= (r.before.between || r.after.between ? SIGN_ROOM : 2) &&
          r.pressed === 0 &&
          r.after.keyEdges === r.before.keyEdges &&
          r.frames.max <= 50
        );
      };
      const across = (h) => [
        { x: lcd.x - h, y: lcd.y },
        { x: lcd.x + h, y: lcd.y },
      ];
      const slow = await pinchOn(p, ...across(80), 0.6, { steps: 30, stepMs: 16, mid: () => keep("pinch-mid") });
      await keep("pinch-settled");
      row("Phone: a slow pinch closer", settled(slow, 0.6, 160), slow);
      const fast = await pinchOn(p, ...across(60), 1.5, { steps: 6, stepMs: 8 });
      row("Phone: a fast pinch apart", settled(fast, 1.5, 120), fast);
      // a pinch whose first finger lands on a key (the 2), its second on the screen: the key pressed, let go as the
      // second finger lands, nothing more
      const two = await keyCentre(p, "2");
      const onKey = await pinchOn(p, two, lcd, 0.7, { steps: 10, stepMs: 16 });
      row(
        "Phone: a pinch begun on a key lets it go",
        onKey.after.keyEdges - onKey.before.keyEdges === 2 && onKey.after.keys === 0,
        { edges: [onKey.before.keyEdges, onKey.after.keyEdges], scale: [onKey.before.scale, onKey.after.scale] },
      );
      // the View sheet's Larger screen: eased in as well
      const viewButton = "[data-phone-controls] [data-stage-view]";
      const viewSheet = "[data-view-sheet]";
      const openView = async () => {
        await fingerPress(p, await touchTarget(p, viewButton));
        await until(() => p.eval(`!!document.querySelector('${viewSheet}') || null`), 5000, "the View sheet");
        await sleep(500);
      };
      const viewGone = () =>
        until(() => p.eval(`!document.querySelector('${viewSheet}') || null`), 5000, "no View sheet");
      await openView();
      const larger = await touchTarget(p, `${viewSheet} [data-item="size-more"]`);
      const l0 = await boxFacts(p);
      await fingerPress(p, larger, 40);
      await sleep(60);
      const l1 = await boxFacts(p);
      await sleep(SETTLED_MS);
      const l2 = await boxFacts(p);
      row(
        "Phone: the View sheet's Larger screen eases in",
        l2.scale === l0.scale + 1 && l1.easing === 1 && l2.easing === 0 && l2.transform === "",
        { scale: [l0.scale, l2.scale], easing: [l1.easing, l2.easing], shown: [Math.round(l1.w), l1.lw] },
      );
      await escape();
      await viewGone();
      // Fit again (Ctrl+0), for what follows
      const zero = { code: "Digit0", key: "0", windowsVirtualKeyCode: 48 };
      const ctrl = { code: "ControlLeft", key: "Control", windowsVirtualKeyCode: 17, location: 1 };
      await p.key(ctrl, true, { modifiers: 2 });
      await p.key(zero, true, { modifiers: 2 });
      await p.key(zero, false, { modifiers: 2 });
      await p.key(ctrl, false);
      await sleep(SETTLED_MS);

      // the View button at the stage's foot: a drag from it, a tap (its sheet), a drag on a control of the sheet, a
      // tap away
      const v = await touchTarget(p, viewButton);
      const m0 = await touchFacts(p);
      await fingerDrag(p, v, -80, { steps: 10 });
      await sleep(400);
      row("The controls: a drag from View", Object.keys(factsMoved(m0, await touchFacts(p))).length === 0, {
        moved: factsMoved(m0, await touchFacts(p)),
      });
      await tapOn("The controls: View tapped", viewButton, "", (m) => m.dialogs?.[1] === 1);
      await sleep(300);
      await keep("menu");
      const vi = await touchTarget(p, `${viewSheet} [data-sheet-row="theme"] [role=radio]`);
      const m1 = await touchFacts(p);
      await fingerDrag(p, vi ?? v, -70, { steps: 10 });
      await sleep(400);
      const m2 = await touchFacts(p);
      row("The View sheet: a drag from a control", m2.dialogs === 1 && Object.keys(factsMoved(m1, m2)).length === 0, {
        moved: factsMoved(m1, m2),
      });
      await fingerPress(p, { x: dev.viewport.width - 10, y: 60 }, 40);
      await sleep(600);
      const m3 = await touchFacts(p);
      row("The View sheet: a tap away", m3.dialogs === 0 && m3.keyEdges === m2.keyEdges, { moved: factsMoved(m2, m3) });
      if (m3.dialogs > 0) await escape();
      await viewGone().catch(() => null);
      // a double tap on View: the page never zooms
      const d0 = await touchFacts(p);
      await fingerPress(p, v, 30);
      await sleep(90);
      await fingerPress(p, v, 30);
      await sleep(600);
      const d1 = await touchFacts(p);
      row("The controls: a double tap on View", d1.zoom === 1, { moved: factsMoved(d0, d1) });
      if (d1.dialogs > 0) await escape();
      await viewGone().catch(() => null);
      // the View sheet over the phone: a press on a key it leaves in sight (over the scrim) closes it and presses
      // nothing; the mouse's alike
      for (const by of ["finger", "mouse"]) {
        const t = await touchTarget(p, viewButton);
        if (by === "finger") await fingerPress(p, t);
        else await p.click(t.x, t.y);
        await until(() => p.eval(`!!document.querySelector('${viewSheet}') || null`), 5000, "the View sheet");
        await sleep(500);
        const top = await p.eval(`document.querySelector('${viewSheet}').getBoundingClientRect().top`);
        // the lowest key whose middle stands above the sheet (the keypad's upper keys, the soft keys, the screen's own)
        const key = await p.eval(`(() => {
          const sc = window.__ngfxe.scene();
          let best = null;
          for (const pl of sc.scene.items[sc.scene.anchor].places) {
            if (!("key" in pl)) continue;
            const s = pl.shape;
            const b = s.rect ?? s.ellipse ?? (() => {
              const xs = s.polygon.map((q) => q[0]);
              const ys = s.polygon.map((q) => q[1]);
              const x = Math.min(...xs), y = Math.min(...ys);
              return { x, y, w: Math.max(...xs) - x, h: Math.max(...ys) - y };
            })();
            const c = { x: sc.origin[0] + b.x + b.w / 2, y: sc.origin[1] + b.y + b.h / 2 };
            if (c.y < ${top} - 8 && c.y > 8 && (best === null || c.y > best.y)) best = c;
          }
          return best;
        })()`);
        if (!key) throw new Error("every key under the View sheet");
        const k4 = await touchFacts(p);
        if (by === "finger") await fingerPress(p, key, 60);
        else await p.click(key.x, key.y);
        await sleep(600);
        const k5 = await touchFacts(p);
        row(
          `The View sheet: a ${by}'s press on a key closes it, no key pressed`,
          k5.dialogs === 0 && k5.keyEdges === k4.keyEdges,
          { moved: factsMoved(k4, k5) },
        );
        if (k5.dialogs > 0) await escape();
        await viewGone().catch(() => null);
      }
      // a dialog: Actions' Incoming call…, closed by a tap outside (Incoming message… takes a phone's whole
      // height, its form growing, so nothing of the page stands outside it to tap)
      await openMenu();
      await tab("actions");
      await tapOn(
        "Menu: Incoming call… tapped",
        `${sheetMenu} [data-menu-group="network"] button`,
        "Incoming call",
        (m) => m.dialogs?.[1] === 1,
      );
      await sleep(300);
      const s0 = await touchFacts(p);
      // outside it: above the dialog where it is docked at a phone's foot, below it where it stands higher
      const outside = await p.eval(`(() => {
        const d = [...document.querySelectorAll('[role=dialog]')].find((x) => !x.querySelector('[data-menu]') && !x.matches('[data-menu]')).getBoundingClientRect();
        return d.top > 60 ? { x: 8, y: Math.round(d.top / 2) } : { x: 8, y: Math.round((d.bottom + innerHeight) / 2) };
      })()`);
      await fingerPress(p, outside, 40);
      await sleep(500);
      const s1 = await touchFacts(p);
      row("A dialog: a tap outside closes it", s0.dialogs === 1 && s1.dialogs === 0 && s1.keyEdges === s0.keyEdges, {
        moved: factsMoved(s0, s1),
      });
      if (s1.dialogs > 0) await escape();
      // a word still being typed (a device's keyboard composes it) in a field scrolled out of sight above the button: as
      // the press takes the focus from the field the browser puts the word in and scrolls back to it, before the click,
      // and what lies under the finger then is no longer the button. The press counts for the button all the same, once
      const send = '[role=dialog] button[type="submit"][form]';
      const pressedFar = async (name, typed) => {
        await openMenu();
        await tab("actions");
        await fingerPress(p, await touchTarget(p, `${sheetMenu} [data-menu-group="network"] button`, name));
        await until(() => p.eval(`!!document.querySelector('[role=dialog] [name="from"]') || null`), 5000, name);
        await sleep(400);
        await p.send("Emulation.setDeviceMetricsOverride", LOW);
        await sleep(600);
        for (const [i, [field, text]] of typed.entries()) {
          await p.eval(
            `(() => { const f = document.querySelector('[role=dialog] [name="${field}"]'); f.focus(); f.select(); })()`,
          );
          // the last is the word still being typed
          const end = text.length;
          if (i < typed.length - 1) await p.send("Input.insertText", { text });
          else await p.send("Input.imeSetComposition", { text, selectionStart: end, selectionEnd: end });
          await sleep(500);
        }
        const at = await touchTarget(p, send, "Send");
        await sleep(300);
        // where the field and the button stand as the finger comes down, and the button once the press has the focus
        const facts = await p.eval(`(() => {
          const b = document.querySelector('${send}');
          const box = (e) => { const r = e.getBoundingClientRect(); return [Math.round(r.top), Math.round(r.bottom)]; };
          const far = (window.__far = { clicks: 0, field: box(document.activeElement), button: box(b), moved: null });
          b.addEventListener('click', () => { far.clicks++; });
          b.addEventListener('focus', () => { far.moved = box(b); }, { once: true });
          return far;
        })()`);
        await fingerPress(p, at);
        await sleep(700);
        const { clicks, moved } = await p.eval("window.__far");
        const open = await p.eval(`!!document.querySelector('[role=dialog] [name="from"]')`);
        const away = facts.field[1] <= 0 && moved !== null && (at.y < moved[0] || at.y > moved[1]);
        const all = { ...facts, clicks, moved, open, y: Math.round(at.y) };
        row(`${name}: Send pressed, a word being typed out of sight`, away && clicks === 1 && !open, all);
        if (open) await escape();
        await p.send("Emulation.setDeviceMetricsOverride", dev.viewport);
        await sleep(600);
      };
      await pressedFar("Incoming message", [["from", "Anna"]]);
      await pressedFar("Incoming multimedia message", [
        ["text", "hello"],
        ["subject", "Anna"],
      ]);
      await menuAway(p);

      // on its side: the menu's open section still a list to scroll
      const { width, height } = dev.viewport;
      await p.send("Emulation.setDeviceMetricsOverride", {
        ...dev.viewport,
        width: height,
        height: width,
        screenOrientation: { type: "landscapePrimary", angle: 90 },
      });
      await sleep(1200);
      await openMenu();
      const body = await p.eval(`document.querySelector('${well}')?.clientHeight ?? 0`);
      row("On its side: the open section's height", body >= 200, { body });
      await scrollFrom("On its side: scrolled from the Pause button", pause, "", well);
      await menuAway(p);
      await p.send("Emulation.setDeviceMetricsOverride", dev.viewport);
      await sleep(800);
    } catch (e) {
      row("the scene ran", false, { error: String(e.stack ?? e) });
    } finally {
      await b.close();
    }
    results.push({ device: dev.id, ok: rows.every((r) => r.ok), rows });
    allErrors.push(...errors);
  }
  return {
    ok: results.length > 0 && results.every((r) => r.ok) && allErrors.length === 0,
    devices: results,
    errors: allErrors,
  };
}
