// SPDX-License-Identifier: MPL-2.0
// The shot matrix's states of controls (`./matrix.mjs`): what a whole page's shot cannot show, a control under the
// pointer, with the keyboard's focus, focused by a press, and held.
//
// - `kitStates`, the screen `kit-states`: on the kit's gallery (`?view=kit`), each control of both boards and of the
//   chrome's specimens (one of each look: its kind, its classes and its state) as one strip of clips, left to right
//   `CELLS`: at rest, under the pointer, with the keyboard's focus, focused by a press (a field's alone: a text field
//   shows its ring then too) and held; a cell a window cannot show (hover under a finger) left empty. Then each
//   board's overlays opened by their buttons (`data-gallery-open`) and shot whole. At 1440 under a mouse and 390
//   under a finger. A strip is `ks-<board>-<kind>-<words>`. A board's open menu and palette are shot again with the
//   mouse on their second row (`kit-open-<board>-menu-hover`, `-palette-hover`).
// - `walkState`, the matrix's `--walk`: on the states `WALK` names, after their shot, the keyboard's focus taken
//   through the open dialog, menu or page (Tab, or the arrows in a menu) from its first stop, each stop a clip, all on
//   one sheet (`walk-<state>-focus`); and under a pointer, each card, row, radio card and menu item at rest beside
//   itself hovered, on another (`walk-<state>-hover`).
//
// The states are made, not pressed for: a hover by the mouse moved over the control; the keyboard's focus by focusing
// it with nothing focused (Chrome then shows the ring, as after a key); a press's focus by focusing it after a press on
// a spot of the page's own (`POINTER_SPOT`: Chrome then shows a ring only where a press shows one); held by
// `data-pressed`, the kit's pressed state. So no control is activated: nothing opens, toggles or leaves the page.
// Each clip and each focus runs the rules `ring-gap` and `hover-step` (`./visual-checks.mjs`).
//
// A strip itself, and the rules it runs, are `tools/browser/strips.mjs`'s, shared with the shot scripts of the
// catalog, the firmware studio and the landing site.

import { until } from "../../../../../tools/browser/cdp.mjs";
import { pngEncode } from "../../../../../tools/browser/png.mjs";
import {
  CHOSEN,
  drawn,
  FIELD,
  FILLED,
  finding,
  GAP,
  hoverStep,
  keyboard,
  MARGIN,
  park,
  RECT,
  RING_GAP,
  scaled,
  SCROLL,
  shoot,
  strip,
  stripOf,
} from "../../../../../tools/browser/strips.mjs";

export { CELLS, MARK_ONE, strip, stripFor, stripOf } from "../../../../../tools/browser/strips.mjs";

/** The widest sheet of a walk, device px. */
export const SHEET_WIDTH = 2400;

/** The most stops and hovers a walk takes. */
export const MAX_STOPS = 40;

/** The states the matrix's `--walk` walks, by their shot's name. */
export const WALK = new Set([
  "new-phone",
  "configure",
  "phone-section-config",
  "phone-config-looks",
  "home-storage",
  "skins-library-new",
  "dialog-sms",
  "instance-rename",
  "home-theme-menu",
  "phone-view",
]);

/** What a control is, in the gallery: a focusable element, or an item of a roving group. */
export const CONTROL =
  'a[href], button, input:not([type="hidden"]), select, textarea, summary, [role="radio"], [role="tab"], [role="switch"], [role="checkbox"], [role="slider"], [role="separator"][tabindex], [tabindex="0"]';

/** What a walk hovers: the cards, rows, radio cards and menu items (each a clickable surface of the kit). */
export const HOVER_TARGETS =
  '[data-slot="radio-card"], [data-slot="tile"], [data-slot="choice-row"], [data-slot="list-row"], [data-slot="list-button"], [data-slot="row-button"], [data-slot="card"], [data-slot="segmented-item"], [data-slot="tabs-trigger"], [role="menuitem"], [role="menuitemradio"], [role="menuitemcheckbox"], [data-skin-package] [data-skin-open], button[data-product]';

/** A name's words as a state's part: lower case, letters and figures, hyphens between, at most `max` long. */
export function slug(words, max = 28) {
  const s = String(words ?? "")
    .toLowerCase()
    .normalize("NFKD")
    .replace(/\p{M}/gu, "")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return s.slice(0, max).replace(/-+$/g, "") || "x";
}

/** Each control's state name (`ks-<board>-<kind>-<words>`), a figure after one met before (`-2`, `-3` …). */
export function stripNames(controls) {
  const seen = new Map();
  return controls.map((c) => {
    const base = `ks-${slug(c.board, 20)}-${slug(c.slot, 20)}-${slug(c.label)}`;
    const n = (seen.get(base) ?? 0) + 1;
    seen.set(base, n);
    return n === 1 ? base : `${base}-${n}`;
  });
}

/** Pictures of any size on one sheet: in rows no wider than `width` (a wider picture alone on its row), `gap` apart;
 *  `at` each picture's place. */
export function sheet(tiles, width = SHEET_WIDTH, gap = GAP) {
  const at = [];
  let [x, y, row, W] = [0, 0, 0, 0];
  for (const t of tiles) {
    if (x > 0 && x + t.w > width) {
      [x, y, row] = [0, y + row + gap, 0];
    }
    at.push({ x, y });
    x += t.w + gap;
    row = Math.max(row, t.h);
    W = Math.max(W, x - gap);
  }
  const H = tiles.length === 0 ? 0 : y + row;
  const px = Buffer.alloc(Math.max(W, 1) * Math.max(H, 1) * 4);
  tiles.forEach((t, k) => {
    for (let r = 0; r < t.h; r++)
      t.px.copy(px, ((at[k].y + r) * Math.max(W, 1) + at[k].x) * 4, r * t.w * 4, (r + 1) * t.w * 4);
  });
  return { w: Math.max(W, 1), h: Math.max(H, 1), px, at };
}

// — in the page —

/** The gallery's controls marked `data-ks` (their figure), one of each look: its board (`compact`, `comfortable`, the
 *  chrome's `chrome-desktop`, `chrome-phone`), its kind (`data-slot`), its words, whether it is a field, and the look
 *  it was told apart by (a tab's by its list's variant too). A disabled control, a still state of the gallery's own
 *  (`data-demo-state`, `data-pressed`) and what stands outside the boards are left out. */
export const MARK_CONTROLS = `(() => {
  const CONTROL = ${JSON.stringify(CONTROL)};
  const FIELD = ${JSON.stringify(FIELD)};
  const CHOSEN = ${JSON.stringify(CHOSEN)};
  const STATE = ["data-state", "aria-checked", "aria-pressed", "aria-selected", "aria-current", "aria-invalid", "aria-expanded", "data-on", "data-tone"];
  const boardOf = (el) => {
    const chrome = el.closest("[data-chrome]");
    if (chrome) return "chrome-" + chrome.dataset.chrome;
    const scope = el.closest("[data-density]");
    return scope && scope.querySelector("[data-board]") ? scope.dataset.density : null;
  };
  const words = (el) => {
    const own = el.labels && el.labels[0] ? el.labels[0].textContent : null;
    return (el.getAttribute("aria-label") || own || el.innerText || el.getAttribute("placeholder") || el.value || "")
      .trim().replace(/\\s+/g, " ").slice(0, 40);
  };
  const seen = new Set();
  const out = [];
  for (const el of document.querySelectorAll(CONTROL)) {
    if (el.matches(':disabled, [aria-disabled="true"], [data-disabled], [data-demo-state], [data-pressed]')) continue;
    // a group of controls (its roving focus's own stop) is no control of its own
    if (el.matches('[role="radiogroup"], [role="tablist"], [role="toolbar"], [role="menubar"], [role="group"], [role="listbox"]')) continue;
    if (el.closest('[aria-hidden="true"], [inert], [data-gallery-section="Colours"]')) continue;
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) continue;
    if (typeof el.checkVisibility === "function" && !el.checkVisibility({ visibilityProperty: true, opacityProperty: true })) continue;
    const board = boardOf(el);
    if (board === null) continue;
    const slot = el.dataset.slot || (el.closest("[data-slot]") && el.closest("[data-slot]").dataset.slot) || el.tagName.toLowerCase();
    const cls = [...new Set((el.getAttribute("class") || "").split(/\\s+/).filter(Boolean))].sort().join(" ");
    // a tab's look is its list's variant (a line tab's classes are the default tab's)
    const list = el.closest('[data-slot="tabs-list"]');
    const variant = list ? list.getAttribute("data-variant") : null;
    const key = [board, el.tagName, el.getAttribute("role"), slot, el.getAttribute("type"), cls, variant, ...STATE.map((a) => el.getAttribute(a))].join("|");
    if (seen.has(key)) continue;
    seen.add(key);
    const n = out.length;
    el.setAttribute("data-ks", String(n));
    out.push({ n, board, slot, label: words(el), field: el.matches(FIELD), chosen: el.matches(CHOSEN) });
  }
  return out;
})()`;

/** What the focused element is, marked `data-walk` (its stop's figure), and what the ring-gap rule finds; null where
 *  the focus is on nothing or has left `scope`. */
const STOP = (scope, n) => `(() => {
  ${RING_GAP}
  const el = document.activeElement;
  const within = ${JSON.stringify(scope)} ? el?.closest(${JSON.stringify(scope || "body")}) : el;
  if (!el || el === document.body || !within) return null;
  el.setAttribute("data-walk", "${n}");
  const visible = el.matches(":focus-visible");
  const words = (el.getAttribute("aria-label") || el.textContent || el.getAttribute("placeholder") || "").trim().replace(/\\s+/g, " ").slice(0, 40);
  const gap = visible ? ringGap(getComputedStyle(el), rgba, el.matches(${JSON.stringify(FILLED)})) : null;
  return { visible, words, gap, was: el.hasAttribute("data-walk-seen") };
})()`;

// — the states —

/** `stripOf` for the matrix's state `d`. */
export const controlStrip = (d, attr, n, field, chosen = false, opts = {}) =>
  stripOf(d.ctx.page, { finger: d.finger, dpr: d.ctx.dpr }, attr, n, field, chosen, opts);

/** The overlays each board opens by its buttons, in the order shot (the toast last: it stays a while). */
const OVERLAYS = ["popover", "menu", "view", "drawer", "dialog", "info", "alert", "sheet", "palette", "toast"];

/** The rows of the overlays shot again with a row under the mouse. */
const HOVER_ROW = {
  menu: '[role="menu"] [role^="menuitem"]:not([data-disabled])',
  palette: '[cmdk-item]:not([data-disabled="true"])',
};

/** The middle of the second shown `sel` (the first where only one shows); null where none does. */
const ROW_AT = (sel) => `(() => {
  const rows = [...document.querySelectorAll(${JSON.stringify(sel)})].filter((e) => {
    const r = e.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  });
  const row = rows[1] ?? rows[0];
  if (!row) return null;
  const r = row.getBoundingClientRect();
  return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
})()`;

/** The screen `kit-states` (see the module's head). */
export async function kitStates(d) {
  const { size, pointer } = d.ctx;
  if (!((size === "390" && pointer === "finger") || (size === "1440" && pointer === "mouse"))) return;
  const p = d.ctx.page;
  await d.go({ view: "kit" });
  await d.wait("[data-board]", 30000);
  const controls = await p.eval(MARK_CONTROLS);
  const names = stripNames(controls);
  for (const [k, c] of controls.entries()) {
    await d.state(names[k], async () => {
      const s = await controlStrip(d, "data-ks", c.n, c.field, c.chosen);
      const el = `${c.board} ${c.slot} "${c.label}"`;
      d.keep(names[k], pngEncode(s.picture.w, s.picture.h, s.picture.px), {
        checks: s.found.map((f) => finding(f, el, s.box)),
        width: s.picture.w / d.ctx.dpr,
        control: { board: c.board, slot: c.slot, label: c.label, field: c.field },
        cells: s.cells,
        focusVisible: s.focus,
      });
    });
  }
  await p.eval(`(document.getElementById("matrix-pointer-spot")?.remove(), true)`);
  for (const board of ["compact", "comfortable"])
    for (const what of OVERLAYS) {
      const opener = `[data-density="${board}"] [data-gallery-open="${what}"]`;
      if (!(await d.has(opener))) continue;
      await d.state(`kit-open-${board}-${what}`, async () => {
        await d.press(opener);
        await d.wait(
          '[role="dialog"], [role="alertdialog"], [role="menu"], [data-slot="popover-content"], [data-slot="drawer"], [data-sonner-toast], [cmdk-root]',
          5000,
        );
        await d.shot(`kit-open-${board}-${what}`);
        // a menu's and the palette's row under the pointer: the mouse on the second row
        if (HOVER_ROW[what] !== undefined && pointer === "mouse") {
          const row = await p.eval(ROW_AT(HOVER_ROW[what]));
          if (row !== null) {
            await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: row.x, y: row.y });
            await drawn(p);
            await d.shot(`kit-open-${board}-${what}-hover`, { pointer: true });
            await park(p);
          }
        }
        // a toast goes by itself after a few seconds: the next board's overlays shot without it
        if (what === "toast")
          d.undo(() =>
            until(async () => ((await d.has("[data-sonner-toast]")) ? null : true), 15000, "the toast gone"),
          );
        else await d.escape();
      });
    }
}

/** What a walk goes through, marked `data-walk-scope`: the topmost open dialog or menu, else the running phone's open
 *  menu (its sheet, or its panel), else the page's main part, else the page. */
const SCOPE = `(() => {
  const shown = (e) => {
    const r = e.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  };
  const open = [...document.querySelectorAll('[role="dialog"], [role="alertdialog"], [role="menu"]')].filter(shown);
  const top = open.at(-1);
  const region = top ?? ['[data-menu="sheet"]', '[data-menu="expanded"]', "main"]
    .map((sel) => [...document.querySelectorAll(sel)].find(shown))
    .find(Boolean) ?? document.body;
  region.setAttribute("data-walk-scope", "");
  // a menu, or an action sheet of a menu's items: walked by the arrows
  const menu = top && (top.getAttribute("role") === "menu" || top.querySelector('[role^="menuitem"]') !== null);
  return { kind: menu ? "menu" : top ? "dialog" : "region", sel: "[data-walk-scope]" };
})()`;

/** The first control in the walk's scope given the keyboard's focus (nothing focused first: its ring shows). */
const FIRST = `(() => {
  const root = document.querySelector("[data-walk-scope]");
  if (!root) return false;
  const first = [...root.querySelectorAll(${JSON.stringify(`${CONTROL}, [role="menuitem"], [role="menuitemradio"], [role="menuitemcheckbox"], [role="option"]`)})].find((e) => {
    const r = e.getBoundingClientRect();
    return r.width > 0 && r.height > 0 && !e.matches(":disabled, [tabindex='-1']");
  });
  document.activeElement?.blur?.();
  if (!first) return false;
  first.focus();
  return true;
})()`;

/** The first item of the walk's menu given the keyboard's focus. */
const FIRST_ITEM = `(() => {
  const item = [...(document.querySelector("[data-walk-scope]")?.querySelectorAll('[role^="menuitem"]') ?? [])].find((e) => {
    const r = e.getBoundingClientRect();
    return r.width > 0 && r.height > 0 && !e.matches("[data-disabled], [aria-disabled='true']");
  });
  document.activeElement?.blur?.();
  if (!item) return false;
  item.focus();
  return true;
})()`;

/** The walk's hover targets in `scope`, marked `data-walk-hover` (their figure): at most `MAX_STOPS`. */
const HOVERS = (scope) => `(() => {
  const root = ${JSON.stringify(scope)} ? document.querySelector(${JSON.stringify(scope || "body")}) : document.body;
  if (!root) return 0;
  let n = 0;
  for (const el of root.querySelectorAll(${JSON.stringify(HOVER_TARGETS)})) {
    if (n >= ${MAX_STOPS}) break;
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2 || el.matches(":disabled, [aria-disabled='true'], [data-disabled]")) continue;
    el.setAttribute("data-walk-hover", String(n++));
  }
  return n;
})()`;

/** The marks a walk puts on the page, taken off at its end. */
const WALK_MARKS = ["data-walk", "data-walk-seen", "data-walk-hover", "data-walk-scope"];

/** The matrix's `--walk` on the state just shot (`name`, one `WALK` names; see the module's head); its marks taken off
 *  however it ends. */
export async function walkState(d, name) {
  try {
    await walkOn(d, name);
  } finally {
    await d.ctx.page
      .eval(`(document.querySelectorAll(${JSON.stringify(WALK_MARKS.map((a) => `[${a}]`).join(", "))}).forEach((e) => {
      for (const a of ${JSON.stringify(WALK_MARKS)}) e.removeAttribute(a);
    }), true)`);
  }
}

async function walkOn(d, name) {
  const p = d.ctx.page;
  const finger = d.finger;
  const dpr = d.ctx.dpr;
  const scope = await p.eval(SCOPE);
  // the hovers first, while the page is as it was shot (a focus walk may change a tab or a choice)
  if (!finger) {
    const count = await p.eval(HOVERS(scope.sel));
    const tiles = [];
    const checks = [];
    for (let n = 0; n < count; n++) {
      await park(p);
      await p.eval(SCROLL("data-walk-hover", n));
      await drawn(p);
      const r = await p.eval(RECT("data-walk-hover", n, MARGIN));
      if (!r) continue;
      const rest = await shoot(p, r.clip);
      await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: r.centre.x, y: r.centre.y });
      const hover = await shoot(p, r.clip);
      const step = hoverStep(rest, hover, scaled(r.box, dpr));
      if (step) checks.push({ rule: "hover-step", n: tiles.length, detail: `hover ${tiles.length + 1}: ${step}` });
      tiles.push(strip([rest, hover]));
    }
    await park(p);
    if (tiles.length > 0) {
      const s = sheet(tiles, SHEET_WIDTH, GAP * 3);
      d.keep(`walk-${name}-hover`, pngEncode(s.w, s.h, s.px), {
        checks: checks.map((c) => finding(c, `${name}: hover ${c.n + 1}`, boxAt(s.at[c.n], dpr))),
        width: s.w / dpr,
        walked: tiles.length,
      });
    }
  }
  // the focus's stops: from the scope's first control on, by Tab; in a menu, by the arrows from its first item
  const tiles = [];
  const checks = [];
  const menu = scope.kind === "menu";
  await keyboard(p);
  // a menu's first item focused (an item may be out of Tab's order: its group's roving focus)
  if (menu) {
    if (!(await p.eval(FIRST_ITEM))) return;
  } else if (!(await p.eval(FIRST))) return;
  const next = async () => {
    if (menu) await d.key("ArrowDown", "ArrowDown", 40);
    else
      for (const type of ["keyDown", "keyUp"])
        await p.send("Input.dispatchKeyEvent", { type, key: "Tab", code: "Tab", windowsVirtualKeyCode: 9 });
  };
  for (let n = 0; n < MAX_STOPS; n++) {
    // the first stop is the first control (a menu's first item) itself
    if (n > 0) await next();
    await drawn(p);
    const s = await p.eval(STOP(scope.sel, n));
    if (!s || s.was) break;
    await p.eval(`(document.querySelector('[data-walk="${n}"]')?.setAttribute("data-walk-seen", ""), true)`);
    const r = await p.eval(RECT("data-walk", n, MARGIN));
    if (!r) continue;
    const at = tiles.length;
    tiles.push(await shoot(p, r.clip));
    if (s.gap) checks.push({ rule: "ring-gap", n: at, detail: `stop ${n + 1}, "${s.words}": ${s.gap}` });
    if (!s.visible) checks.push({ rule: "ring", n: at, detail: `stop ${n + 1}, "${s.words}": no ring shown` });
  }
  if (tiles.length > 0) {
    const s = sheet(tiles);
    d.keep(`walk-${name}-focus`, pngEncode(s.w, s.h, s.px), {
      checks: checks.map((c) => finding(c, `${name}: stop ${c.n + 1}`, boxAt(s.at[c.n], dpr))),
      width: s.w / dpr,
      walked: tiles.length,
    });
  }
}

/** A tile's place on a sheet as a box in CSS px (a small mark at its corner, for the checks page). */
const boxAt = (at, dpr) => ({ x: at.x / dpr, y: at.y / dpr, w: 24, h: 24 });
