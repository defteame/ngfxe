// SPDX-License-Identifier: MPL-2.0
// What the skin editor shows, as its scenes (`./skin-editor-scenes.mjs`), its shot matrix states
// (`./matrix-editor.mjs`) and its detectors (`./editor-checks.mjs`) read it: one list of the page's hooks (`UI`), the
// reads built on them, and the pointer and key gestures. Every hook a test reads is named here alone, so the editor and
// its tests agree in one place. Where the editor still draws its marks by the older hooks (`data-handle="round:1"`,
// `control:0.2`, `radius:round:1`), `readMarks` reads them as the same roles and kinds, so a scene runs on either.

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { zipMembers } from "./skin-library.mjs";
import { viewOf } from "./skin-rings.mjs";

/** The page's hooks, by what they are. A function takes the name or ref it is for. */
export const UI = {
  editor: "[data-skin-editor]",
  canvas: '[data-skin-canvas] [role="application"]',
  picture: "[data-skin-canvas] image",
  /** The canvas's picture group: what maps picture pixels to the screen (its screen matrix). */
  world: "[data-skin-canvas] svg > g",
  /** A tool of the strip by its letter (V, A, P, U, R, E, W, H). */
  tool: (letter) => `[role="toolbar"][aria-label="Tools"] button[aria-keyshortcuts="${letter}"]`,
  shape: (ref) => `[data-shape="${ref}"]`,
  selected: "[data-selected]",
  selectedOf: (ref) => `[data-selected="${ref}"]`,
  marks: (ref) => `[data-handles="${ref}"]`,
  drawing: "[data-drawing]",
  rubberBand: "[data-rubber-band]",
  closeRing: "[data-close-ring]",
  hover: '[data-preview="hover"]',
  marquee: "[data-marquee]",
  axis: "[data-skin-canvas] [data-axis]",
  ghost: "[data-mirror-ghost]",
  mirrorImage: "[data-mirror-image]",
  guide: "[data-guide]",
  guideLabel: "[data-guide-label]",
  radiusReadout: "[data-radius-readout]",
  loupe: "[data-loupe]",
  hint: "[data-skin-hint]",
  said: '[data-skin-canvas] [aria-live="polite"]',
  undo: 'button[aria-label="Undo"]',
  redo: 'button[aria-label="Redo"]',
  unsaved: "[data-skin-unsaved]",
  checks: "[data-skin-checks]",
  checked: "[data-skin-checks][data-checked]",
  checklist: "section[data-skin-checklist][data-checked]",
  /** The side panels: each rail's button where a panel is folded (by hand, or by a window too narrow; `aria-expanded`
   *  when shown over the canvas), a panel shown over the canvas and its Close, a column's fold button. */
  showChecklist: 'button[aria-label="Show the structure"]',
  showProperties: 'button[aria-label="Show the properties"]',
  checklistOver: '[data-panel-over="left"]',
  propertiesOver: '[data-panel-over="right"]',
  closeProperties: '[data-panel-over="right"] button[aria-label="Close the properties"]',
  foldChecklist: 'button[aria-label="Fold the structure"]',
  placed: (name) => `[role="treeitem"][aria-label="${name}, placed"]`,
  /** The structure's rows by node (`shape:key:4`, `list:0/0/key`): a selected row is `aria-selected`; the selection's
   *  mirror partner's row has `data-partner`; a list's lock is its button (`data-lock`; under a finger, the list ⋯
   *  menu's *Lock Keys*). */
  treeRow: (node) => `[role="treeitem"][data-node="${node}"]`,
  partnerRow: '[role="treeitem"][data-partner]',
  lock: (layer) => `button[data-lock="${layer}"]`,
  place: (name) => `button[aria-label="Place ${name}"]`,
  mirror: 'button[aria-keyshortcuts="M"][aria-pressed]',
  /** The top row's breadcrumb: the view's crumb, and its menu's views (each its words, then its keys). */
  viewCrumb: 'button[data-crumb="view"]',
  viewItem: '[role="menuitemradio"]',
  more: 'button[aria-label="More for this skin"]',
  readOnly: "[data-read-only]",
  /** The touch bar's latches and steppers. */
  noSnap: 'button[aria-label="No snap"][aria-pressed]',
  constrain: 'button[aria-label="Constrain"][aria-pressed]',
  prevPoint: 'button[aria-label="Previous point"]',
  nextPoint: 'button[aria-label="Next point"]',
  /** Properties' fields of the selected point: `x`, `y`, `r`, `kind`, `in.x`, `in.y`, `out.x`, `out.y`; and the
   *  Advanced fold's outline as JSON. */
  field: (name) => `[data-properties] [data-field="${name}"]`,
  outlineJson: "[data-properties] textarea[data-outline-json]",
  /** The SVG outline import: its part of the dialog (file input, list, preview), its rows (`data-import-row` replaced,
   *  added, left or refused, words "name — reason"), and the dialog, whose footer holds Import and Cancel. */
  importDialog: "[data-import-svg]",
  importFile: "[data-import-svg] input[type=file]",
  importPreview: "[data-import-preview]",
  importRow: "[data-import-svg] [data-import-row]",
  importFooter: '[role="dialog"]:has([data-import-svg]) button',
};

/** The modifier bits of the DevTools' input events. */
export const MOD = { alt: 1, ctrl: 2, meta: 4, shift: 8 };

/** The keys the scenes press, as the DevTools' key events name them. */
export const KEY = {
  Enter: { key: "Enter", code: "Enter", windowsVirtualKeyCode: 13 },
  Escape: { key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 },
  Delete: { key: "Delete", code: "Delete", windowsVirtualKeyCode: 46 },
  Backspace: { key: "Backspace", code: "Backspace", windowsVirtualKeyCode: 8 },
  Tab: { key: "Tab", code: "Tab", windowsVirtualKeyCode: 9 },
  ArrowLeft: { key: "ArrowLeft", code: "ArrowLeft", windowsVirtualKeyCode: 37 },
  ArrowUp: { key: "ArrowUp", code: "ArrowUp", windowsVirtualKeyCode: 38 },
  ArrowRight: { key: "ArrowRight", code: "ArrowRight", windowsVirtualKeyCode: 39 },
  ArrowDown: { key: "ArrowDown", code: "ArrowDown", windowsVirtualKeyCode: 40 },
  Home: { key: "Home", code: "Home", windowsVirtualKeyCode: 36 },
  End: { key: "End", code: "End", windowsVirtualKeyCode: 35 },
  F2: { key: "F2", code: "F2", windowsVirtualKeyCode: 113 },
  F10: { key: "F10", code: "F10", windowsVirtualKeyCode: 121 },
  "[": { key: "[", code: "BracketLeft", windowsVirtualKeyCode: 219 },
  "]": { key: "]", code: "BracketRight", windowsVirtualKeyCode: 221 },
  "@": { key: "@", code: "Digit2", windowsVirtualKeyCode: 50 },
  "+": { key: "+", code: "Equal", windowsVirtualKeyCode: 187 },
  "-": { key: "-", code: "Minus", windowsVirtualKeyCode: 189 },
  0: { key: "0", code: "Digit0", windowsVirtualKeyCode: 48 },
  ...Object.fromEntries(
    [..."abcdefghijklmnopqrstuvwxyz"].map((c) => [
      c,
      { key: c, code: `Key${c.toUpperCase()}`, windowsVirtualKeyCode: c.toUpperCase().charCodeAt(0) },
    ]),
  ),
};

/** A key pressed and let go (`mods`: `MOD`'s bits; a letter with Shift its capital). */
export async function key(p, name, mods = 0) {
  const k = KEY[name];
  if (k === undefined) throw new Error(`no key ${name} in the scenes' table`);
  const shifted = (mods & MOD.shift) !== 0 && k.key.length === 1 ? { ...k, key: k.key.toUpperCase() } : k;
  for (const type of ["keyDown", "keyUp"])
    await p.send("Input.dispatchKeyEvent", { type, ...shifted, modifiers: mods });
  await sleep(60);
}

// ---- the page's reads ----

/** In the page (`readMarks(root)`, handed to the page's scripts): the editor's marks under `root`, each with its
 *  element, its id (`data-handle`: `point:3`, `in:3`, `out:3`, `radius:3`, `control:3`; the older `round:1`,
 *  `control:0.2`, `radius:round:1`), its role (`point`, `tip` for a handle's disc, `radius`, `control`, or a shapeless
 *  mark's kind: the axis's knob, a snap's target), its point's index in the ring (`i`; for the older hooks, its place
 *  among them), a tip's side (`in`, `out`), a point's kind (`corner`, `rounded`, `smooth`), the shape (`of`) and the
 *  point a radius dot answers (`pair`). A mark is the element a press takes: its kind in `data-mark`, its id in
 *  `data-handle`, its casings beside it (`data-casing`); or the older hooks' `data-handle` alone. */
export function readMarks(root) {
  const POINT = new Set(["corner", "rounded", "smooth", "symmetric", "curve", "round"]);
  const KIND = { round: "rounded", symmetric: "smooth", curve: "corner" };
  const els = [...new Set(root.querySelectorAll("[data-mark], [data-handle]"))].filter(
    (el) => !el.hasAttribute("data-casing") && el.closest("[data-handles], [data-skin-canvas]") !== null,
  );
  const counts = new Map();
  return els.map((el) => {
    const of = el.closest("[data-handles]")?.getAttribute("data-handles") ?? null;
    const mark = el.getAttribute("data-mark");
    const id = el.getAttribute("data-handle") ?? `${mark ?? "mark"}:${el.getAttribute("data-point") ?? ""}`;
    const [, head = "", tail = ""] = /^([a-z]+):?(.*)$/.exec(id) ?? [];
    const role =
      mark === "handle" || head === "in" || head === "out" || (mark === null && head === "control")
        ? "tip"
        : mark === "radius" || head === "radius"
          ? "radius"
          : mark === "control" || (mark !== null && head === "control" && mark !== "handle")
            ? "control"
            : POINT.has(mark ?? "") || head === "point" || (mark === null && POINT.has(head))
              ? "point"
              : (mark ?? head);
    const own = /^\d+$/.test(tail)
      ? Number(tail)
      : el.hasAttribute("data-point")
        ? Number(el.getAttribute("data-point"))
        : null;
    let i = own;
    if (i === null && role === "point") {
      i = counts.get(of) ?? 0;
      counts.set(of, i + 1);
    }
    const raw = el.getAttribute("data-kind") ?? mark;
    const kind = role === "point" ? (KIND[raw] ?? raw) : null;
    const tip = head === "in" || head === "out" ? head : el.getAttribute("data-tip");
    const pair =
      own !== null ? String(own) : role === "radius" ? id.replace(/^radius:/, "") : role === "point" ? id : null;
    return { el, id, role, i, tip, kind, of, pair };
  });
}

/** In the page: the marks of shape `ref` (`readMarks`), each where it is drawn: its box and middle (CSS pixels),
 *  whether selected, whether cased, and whether a press at its middle takes it. */
function pageMarks(read, ref) {
  const group = document.querySelector(`[data-handles="${CSS.escape(ref)}"]`);
  if (group === null) return JSON.stringify([]);
  return JSON.stringify(
    read(group).map(({ el, ...m }) => {
      const r = el.getBoundingClientRect();
      const [x, y] = [r.x + r.width / 2, r.y + r.height / 2];
      const top = document.elementFromPoint(x, y);
      return {
        ...m,
        on: el.hasAttribute("data-on"),
        cased:
          el.hasAttribute("data-casing") ||
          el.querySelector("[data-casing]") !== null ||
          el.parentElement?.querySelector(":scope > [data-casing]") !== null,
        x,
        y,
        box: [r.x, r.y, r.width, r.height],
        takes: top !== null && (top === el || el.contains(top)),
      };
    }),
  );
}

/** The marks of the shape `ref` (`pageMarks`). */
export const marksOf = async (p, ref) =>
  JSON.parse(await p.eval(`(${pageMarks.toString()})(${readMarks.toString()}, ${JSON.stringify(ref)})`));

/** Waits for the mark `id` of shape `ref` (`point:3`, `tip:3.out`, `radius:3`, or an older `round:1`) to stand still
 *  where a press takes it; throws with what is there if it never does. */
export async function markAt(p, ref, id, ms = 10000) {
  let last = null;
  let seen = null;
  try {
    return await until(
      async () => {
        const m = (await marksOf(p, ref)).find((x) => x.id === id) ?? null;
        seen = m;
        const still = m !== null && last !== null && Math.abs(m.x - last.x) < 0.5 && Math.abs(m.y - last.y) < 0.5;
        last = m;
        return still && m.takes ? m : null;
      },
      ms,
      `${ref}'s ${id} where a press takes it`,
    );
  } catch (e) {
    const all = (await marksOf(p, ref)).map((m) => m.id).join(", ");
    throw new Error(`${String(e.message)}: last seen ${JSON.stringify(seen)}; its marks ${all || "none"}`, {
      cause: e,
    });
  }
}

/** In the page: what the editor shows and says now, in one read: the hint line, the live region, the top row's words,
 *  the tool in hand, the zoom, the cursor over the canvas (where the mouse is, `at`; a tool sets its cursor on the
 *  layer under the pointer, not on the canvas's element), the shapes and marks selected, the drawing's marks. */
function pageSays(at) {
  const q = (s) => document.querySelector(s);
  const text = (s) => q(s)?.textContent?.trim() ?? null;
  const app = q('[data-skin-canvas] [role="application"]');
  const pressed = q('[role="toolbar"][aria-label="Tools"] button[aria-pressed="true"]');
  return JSON.stringify({
    hint: text("[data-skin-hint]"),
    hintLines: (() => {
      const e = q("[data-skin-hint]");
      if (e === null) return null;
      const s = getComputedStyle(e);
      const line = parseFloat(s.lineHeight) || parseFloat(s.fontSize) * 1.2;
      return Math.round(e.getBoundingClientRect().height / line);
    })(),
    hintBox: (() => {
      const r = q("[data-skin-hint]")?.getBoundingClientRect();
      return r === undefined ? null : [r.x, r.y, r.width, r.height];
    })(),
    said: text('[data-skin-canvas] [aria-live="polite"]'),
    unsaved: q("[data-skin-unsaved]") !== null,
    checks: text("[data-skin-checks]"),
    undo: q('button[aria-label="Undo"]')?.getAttribute("data-step") ?? null,
    redo: q('button[aria-label="Redo"]')?.getAttribute("data-step") ?? null,
    tool: app?.getAttribute("data-tool") ?? pressed?.getAttribute("aria-keyshortcuts") ?? null,
    zoom: app?.getAttribute("data-zoom") ?? null,
    scale: q("[data-skin-canvas] svg > g")?.getScreenCTM()?.a ?? null,
    cursor: (() => {
      if (app === null) return null;
      const top = at === null ? null : document.elementFromPoint(at.x, at.y);
      return getComputedStyle(top !== null && app.contains(top) ? top : app).cursor;
    })(),
    selected: [...document.querySelectorAll("[data-selected]")].map((e) => e.getAttribute("data-selected")),
    on: [...document.querySelectorAll("[data-handles] [data-on]")].map(
      (e) =>
        `${e.closest("[data-handles]").getAttribute("data-handles")} ${e.getAttribute("data-handle") ?? e.getAttribute("data-mark")}`,
    ),
    drawing: q("[data-drawing]")?.getAttribute("d") ?? null,
    rubberBand: q("[data-rubber-band]") !== null,
    closeRing: q("[data-close-ring]") !== null,
    ghosts: document.querySelectorAll("[data-mirror-ghost]").length,
    guides: document.querySelectorAll("[data-guide]").length,
    guideLabels: [...document.querySelectorAll("[data-guide-label]")].map((e) => e.textContent.trim()),
    readout: text("[data-radius-readout]"),
    loupe: q("[data-loupe]") !== null,
    readOnly: q("[data-read-only]") !== null,
  });
}

/** Where the mouse was last sent on each page (CSS pixels): the cursor is read there. */
const lastMouse = new WeakMap();

/** What the editor shows and says now (`pageSays`). */
export const says = async (p) =>
  JSON.parse(await p.eval(`(${pageSays.toString()})(${JSON.stringify(lastMouse.get(p) ?? null)})`));

/** Undo's step in words ("draw key 1"): its `data-step`, else its tooltip's words (the mouse over it, then off the page
 *  again); null with nothing to undo. */
export async function undoStep(p, which = "Undo") {
  const own = await p.eval(
    `document.querySelector('button[aria-label="${which}"]')?.getAttribute("data-step") ?? "no step hook"`,
  );
  if (own !== "no step hook") return own === "" ? null : own;
  const at = await p.eval(`(() => {
    const r = document.querySelector('button[aria-label="${which}"]')?.getBoundingClientRect();
    return r === undefined ? null : { x: r.x + r.width / 2, y: r.y + r.height / 2 };
  })()`);
  if (at === null) return null;
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
  lastMouse.set(p, at);
  const tip = await until(
    () => p.eval(`document.querySelector('[role="tooltip"]')?.textContent?.trim() || null`),
    5000,
    `${which}'s tooltip`,
  ).catch(() => null);
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 0, y: 0 });
  lastMouse.set(p, { x: 0, y: 0 });
  // the tooltip gone again before anything else is read or shot
  await until(() => p.eval(`!document.querySelector('[role="tooltip"]')`), 3000, "the tooltip closed").catch(
    () => null,
  );
  if (tip === null || tip.startsWith("Nothing to")) return null;
  // the tooltip's words, less the key it names ("Ctrl+Z")
  return tip
    .replace(/^(Undo|Redo): /, "")
    .replace(/Ctrl\+(Shift\+)?Z$/, "")
    .trim();
}

/** A point of the picture (its pixels) where it is on the screen (CSS pixels), by the canvas's own matrix. */
export async function toScreen(p, at) {
  return JSON.parse(
    await p.eval(`(() => {
      const m = document.querySelector(${JSON.stringify(UI.world)})?.getScreenCTM();
      if (!m) return "null";
      const [x, y] = ${JSON.stringify(at)};
      return JSON.stringify({ x: m.a * x + m.c * y + m.e, y: m.b * x + m.d * y + m.f });
    })()`),
  );
}

/** A point of the screen (CSS pixels) where it is on the picture (its pixels). */
export async function toPicture(p, at) {
  return JSON.parse(
    await p.eval(`(() => {
      const m = document.querySelector(${JSON.stringify(UI.world)})?.getScreenCTM()?.inverse();
      if (!m) return "null";
      const { x, y } = ${JSON.stringify(at)};
      return JSON.stringify([m.a * x + m.c * y + m.e, m.b * x + m.d * y + m.f]);
    })()`),
  );
}

/** In the page: how far apart two outlines (SVG path text, picture pixels) are drawn at worst, each sampled along its
 *  length to the other's nearest point, in picture pixels and on screen at the canvas's zoom. */
function pagePathGap(a, b) {
  const NS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(NS, "svg");
  svg.setAttribute("style", "position:absolute;width:0;height:0;visibility:hidden");
  document.body.append(svg);
  const sample = (d, n) => {
    const e = document.createElementNS(NS, "path");
    e.setAttribute("d", d);
    svg.append(e);
    const l = e.getTotalLength();
    const out = [];
    for (let i = 0; i <= n; i++) {
      const q = e.getPointAtLength((l * i) / n);
      out.push([q.x, q.y]);
    }
    return out;
  };
  try {
    const [sa, sb] = [sample(a, 400), sample(b, 1600)];
    const [ta, tb] = [sample(a, 1600), sample(b, 400)];
    const far = (from, to) =>
      Math.max(...from.map((q) => Math.min(...to.map((r) => Math.hypot(q[0] - r[0], q[1] - r[1])))));
    const px = Math.max(far(sa, sb), far(tb, ta));
    const scale = document.querySelector("[data-skin-canvas] svg > g")?.getScreenCTM()?.a ?? 1;
    return JSON.stringify({ px, screen: px * scale });
  } finally {
    svg.remove();
  }
}

/** How far apart two outlines are drawn at worst (`pagePathGap`): `{ px, screen }`. */
export const pathGap = async (p, a, b) =>
  JSON.parse(await p.eval(`(${pagePathGap.toString()})(${JSON.stringify(a)}, ${JSON.stringify(b)})`));

/** In the page: how far a point (picture pixels) stands from an outline's nearest point, in picture pixels and on
 *  screen. */
function pageNearestOn(d, at) {
  const NS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(NS, "svg");
  svg.setAttribute("style", "position:absolute;width:0;height:0;visibility:hidden");
  document.body.append(svg);
  try {
    const e = document.createElementNS(NS, "path");
    e.setAttribute("d", d);
    svg.append(e);
    const l = e.getTotalLength();
    let px = Infinity;
    for (let i = 0; i <= 4000; i++) {
      const q = e.getPointAtLength((l * i) / 4000);
      px = Math.min(px, Math.hypot(q.x - at[0], q.y - at[1]));
    }
    const scale = document.querySelector("[data-skin-canvas] svg > g")?.getScreenCTM()?.a ?? 1;
    return JSON.stringify({ px, screen: px * scale });
  } finally {
    svg.remove();
  }
}

/** How far a point stands from an outline (`pageNearestOn`): `{ px, screen }`. */
export const nearestOn = async (p, d, at) =>
  JSON.parse(await p.eval(`(${pageNearestOn.toString()})(${JSON.stringify(d)}, ${JSON.stringify(at)})`));

/** The outline `ref` as the canvas draws it now: its selection's line where it is selected, else its layer's. */
export const drawnD = (p, ref) =>
  p.eval(
    `(document.querySelector('[data-selected="${ref}"]') ?? document.querySelector('[data-shape="${ref}"]'))?.getAttribute("d") ?? null`,
  );

// ---- the frames: what each frame drew while a gesture ran ----

/** In the page: a frame-by-frame record from now: each frame's time, the outline the first of `sels` draws (its path
 *  text where changed), where the picture stands on screen, the zoom; until `__editorFrames.stop()`. */
function pageFrames(sels) {
  const rec = { t: [], d: [], box: [], zoom: [], on: true };
  const loop = (t) => {
    if (!rec.on) return;
    const e = sels.map((s) => document.querySelector(s)).find((x) => x !== null) ?? null;
    const r = document.querySelector("[data-skin-canvas] image")?.getBoundingClientRect();
    rec.t.push(t);
    const d = e?.getAttribute("d") ?? null;
    rec.d.push(rec.d.length > 0 && rec.d.findLast((x) => x !== undefined) === d ? undefined : d);
    rec.box.push(r === undefined ? null : [r.x, r.y, r.width, r.height].map((v) => Math.round(v * 100) / 100));
    rec.zoom.push(document.querySelector('[data-skin-canvas] [role="application"]')?.getAttribute("data-zoom") ?? null);
    requestAnimationFrame(loop);
  };
  window.__editorFrames = {
    stop: () => {
      rec.on = false;
      return JSON.stringify(rec);
    },
  };
  requestAnimationFrame(loop);
  return true;
}

/** Starts the frame record (`pageFrames`) of the first of `sels` drawn; its `stop()` returns `t` (ms), `d` (each
 *  frame's path text, carried over where unchanged), and each frame's `box` and `zoom`. */
export async function frames(p, sels) {
  await p.eval(`(${pageFrames.toString()})(${JSON.stringify(sels)})`);
  return {
    stop: async () => {
      const rec = JSON.parse(await p.eval("window.__editorFrames.stop()"));
      let last = null;
      rec.d = rec.d.map((d) => (d === null || d === undefined ? (d === null ? null : last) : (last = d)));
      return rec;
    },
  };
}

/** The intervals between frames past the first `skip`, ms, and those over `long` (a frame dropped at 60 Hz). */
export function frameTimes(rec, skip = 2, long = 25) {
  const gaps = rec.t.slice(skip + 1).map((t, i) => t - rec.t[skip + i]);
  return { gaps, long: gaps.filter((g) => g > long), worst: gaps.length ? Math.max(...gaps) : 0 };
}

/** Whether the picture stood still and the zoom held through a record: the frames where either moved. */
export function viewMoved(rec) {
  const moved = [];
  for (let i = 1; i < rec.t.length; i++) {
    const [a, b] = [rec.box[i - 1], rec.box[i]];
    if (rec.zoom[i] !== rec.zoom[i - 1] || (a !== null && b !== null && a.some((v, k) => Math.abs(v - b[k]) > 0.5)))
      moved.push({ frame: i, ms: Math.round(rec.t[i] - rec.t[0]), box: b, zoom: rec.zoom[i] });
  }
  return moved;
}

// ---- the pointer ----

/** A pointer's event: `kind` mouse or touch, `type` down, move or up, at `at` (CSS pixels), `mods` held. */
export async function pointer(p, kind, type, at, mods = 0) {
  if (kind === "touch") {
    const t = { down: "touchStart", move: "touchMove", up: "touchEnd" }[type];
    // a touch point is its place alone (the DevTools refuse any other field on it)
    const point = { x: at.x, y: at.y };
    await p.send("Input.dispatchTouchEvent", { type: t, touchPoints: type === "up" ? [] : [point], modifiers: mods });
    return;
  }
  const t = { down: "mousePressed", move: "mouseMoved", up: "mouseReleased" }[type];
  const buttons = type === "down" || type === "move-held" ? 1 : 0;
  lastMouse.set(p, { x: at.x, y: at.y });
  await p.send("Input.dispatchMouseEvent", {
    type: t,
    x: at.x,
    y: at.y,
    button: type === "move" ? "none" : "left",
    buttons,
    clickCount: type === "move" ? 0 : 1,
    modifiers: mods,
  });
}

/** A mouse's move with its button held. */
const heldMove = (p, at, mods) => {
  lastMouse.set(p, { x: at.x, y: at.y });
  return p.send("Input.dispatchMouseEvent", {
    type: "mouseMoved",
    x: at.x,
    y: at.y,
    button: "left",
    buttons: 1,
    modifiers: mods,
  });
};

/** A click (or a tap) at `at`: pressed and let go where it was pressed. */
export async function click(p, at, { kind = "mouse", mods = 0 } = {}) {
  if (kind === "mouse") await pointer(p, "mouse", "move", at, mods);
  await pointer(p, kind, "down", at, mods);
  await pointer(p, kind, "up", at, mods);
  await sleep(80);
}

/** A double click (or a double tap) at `at`: two clicks 80 ms apart, the second the mouse's second. */
export async function doubleClick(p, at, { kind = "mouse", mods = 0 } = {}) {
  await click(p, at, { kind, mods });
  if (kind === "touch") return click(p, at, { kind, mods });
  for (const type of ["mousePressed", "mouseReleased"])
    await p.send("Input.dispatchMouseEvent", {
      type,
      x: at.x,
      y: at.y,
      button: "left",
      buttons: type === "mousePressed" ? 1 : 0,
      clickCount: 2,
      modifiers: mods,
    });
  await sleep(80);
}

/** A drag from `from` to `to` (CSS pixels) in `steps` moves a frame apart, `mods` held. `hold` leaves it pressed (the
 *  caller lets go: `release`); `during(i)` runs after each move. Returns where the pointer stands. */
export async function drag(p, from, to, { kind = "mouse", mods = 0, steps = 8, hold = false, during = null } = {}) {
  if (kind === "mouse") await pointer(p, "mouse", "move", from, mods);
  await pointer(p, kind, "down", from, mods);
  await sleep(30);
  for (let i = 1; i <= steps; i++) {
    const at = { x: from.x + ((to.x - from.x) * i) / steps, y: from.y + ((to.y - from.y) * i) / steps };
    if (kind === "touch") await pointer(p, "touch", "move", at, mods);
    else await heldMove(p, at, mods);
    await sleep(20);
    if (during !== null) await during(i);
  }
  if (!hold) await release(p, to, { kind, mods });
  return to;
}

/** The pointer let go at `at`. */
export async function release(p, at, { kind = "mouse", mods = 0 } = {}) {
  await pointer(p, kind, "up", at, mods);
  await sleep(80);
}

// ---- the editor's way in and out ----

/** The page at Home with the editor's flag on: opened again with it where its address lacks it. */
export async function withFlag(p) {
  const u = new URL(await p.eval("location.href"));
  if (u.searchParams.get("flag.skins.editor") === "on") return;
  u.searchParams.set("flag.skins.editor", "on");
  await p.eval(`location.assign(${JSON.stringify(u.href)})`);
  await until(
    () =>
      p.eval(
        `location.href.includes("flag.skins.editor=on") && !!document.querySelector('button[aria-label="Skin editor"]')`,
      ),
    60000,
    "Home with the editor's flag",
  );
}

/** A press of the first `sel` whose words or name hold `text`, at its middle once it stands still, by `kind`. */
export async function pressOn(p, sel, text = "", kind = "mouse") {
  const find = `[...document.querySelectorAll(${JSON.stringify(sel)})].find((e) => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && (${JSON.stringify(text)} === "" || (e.getAttribute("aria-label") ?? e.textContent).includes(${JSON.stringify(text)})); })`;
  let last = null;
  const at = await until(
    async () => {
      const c = JSON.parse(
        await p.eval(`(() => {
          const e = ${find};
          if (!e) return "null";
          e.scrollIntoView({ block: "nearest" });
          const r = e.getBoundingClientRect();
          const at = { x: r.x + r.width / 2, y: r.y + r.height / 2 };
          const top = document.elementFromPoint(at.x, at.y);
          return JSON.stringify({ ...at, on: top !== null && (top === e || e.contains(top)) });
        })()`),
      );
      const still = c !== null && last !== null && Math.abs(c.x - last.x) < 0.5 && Math.abs(c.y - last.y) < 0.5;
      last = c;
      return still && c.on ? c : null;
    },
    15000,
    `${sel} ${text}`.trim(),
  );
  await click(p, at, { kind });
  await sleep(150);
}

/** Opens package `id` in the editor from the Skins page (the editor's flag on first): its canvas, picture and the
 *  core's first check in; then the view `side` (and `pose`) from its tab if not the first. A package with a draft (left
 *  by an earlier scene in the same app) asks whether to resume it: answered "Open the saved skin", its words returned
 *  (`asked`, else null). */
export async function openEditor(p, id, { side = null, kind = "mouse" } = {}) {
  await withFlag(p);
  // the Skin editor's page from the header's Skin editor (already on it, as Back to Skin editor leaves it, the header
  // offers Home instead)
  if (!(await p.eval(`!!document.getElementById("ngfxe-skins-h")`))) await pressOn(p, "button", "Skin editor", kind);
  await until(() => p.eval(`!!document.getElementById("ngfxe-skins-h")`), 30000, "the library's page");
  await pressOn(p, `[data-skin-package="${id}"] button`, "Edit", kind);
  const first = await until(
    () =>
      p.eval(`(() => {
        if (document.querySelector(${JSON.stringify(UI.picture)})) return "picture";
        const saved = [...document.querySelectorAll("button")].find((b) => b.textContent.trim() === "Open the saved skin");
        return saved ? "asked: " + (saved.parentElement?.parentElement?.textContent ?? "").trim().slice(0, 240) : null;
      })()`),
    60000,
    "the editor's picture",
  );
  const asked = first.startsWith("asked: ") ? first.slice("asked: ".length) : null;
  if (asked !== null) {
    await pressExactly(p, "button", "Open the saved skin", kind);
    await until(() => p.eval(`!!document.querySelector(${JSON.stringify(UI.picture)})`), 60000, "the editor's picture");
  }
  // the core's check in: the checklist's marks, or the top row's when the checklist is folded to its rail
  await until(
    () =>
      p.eval(
        `!!document.querySelector(${JSON.stringify(UI.checklist)}) || (!!document.querySelector(${JSON.stringify(UI.showChecklist)}) && !!document.querySelector(${JSON.stringify(UI.checked)}))`,
      ),
    60000,
    "the core's check",
  );
  if (side !== null) {
    await showView(p, side, kind);
  }
  return { asked };
}

/** The view whose words hold `words` shown, from the top row's breadcrumb's menu, by `kind`. */
export async function showView(p, words, kind = "mouse") {
  await pressOn(p, UI.viewCrumb, "", kind);
  await pressOn(p, UI.viewItem, words, kind);
  await sleep(400);
}

/** A press of the first `sel` whose words are exactly `text` (a dialog's footer button: Import, not the title's
 *  "Import outlines from SVG…"), at its middle, by `kind`. */
export async function pressExactly(p, sel, text, kind = "mouse") {
  const at = await until(
    () =>
      p.eval(`(() => {
        const e = [...document.querySelectorAll(${JSON.stringify(sel)})].find((x) => x.textContent.trim() === ${JSON.stringify(text)} && x.getClientRects().length > 0);
        if (!e) return null;
        const r = e.getBoundingClientRect();
        return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
      })()`),
    15000,
    `${sel} "${text}"`,
  );
  await click(p, at, { kind });
  await sleep(150);
}

/** Runs `fn` with the checklist's rows on the page: where the checklist is folded to its rail (a window too narrow, or
 *  folded by hand), the rail shows it first and closes it after; elsewhere just `fn`. Returns `fn`'s result. */
export async function withRows(p, kind, fn) {
  const folded = await p.eval(
    `!document.querySelector(${JSON.stringify(UI.checklist)}) && !!document.querySelector(${JSON.stringify(UI.showChecklist)})`,
  );
  if (!folded) return fn();
  await pressOn(p, UI.showChecklist, "", kind);
  await until(() => p.eval(`!!document.querySelector(${JSON.stringify(UI.checklist)})`), 5000, "the checklist shown");
  try {
    return await fn();
  } finally {
    // shown over the canvas: closed again (a row press may have closed it already); in its column: folded again
    if (await p.eval(`!!document.querySelector(${JSON.stringify(UI.checklistOver)})`))
      await pressOn(p, UI.showChecklist, "", kind);
    else if (await p.eval(`!!document.querySelector(${JSON.stringify(UI.foldChecklist)})`))
      await pressOn(p, UI.foldChecklist, "", kind);
    await sleep(200);
  }
}

/** The canvas focused (where the keys go). */
export const focusCanvas = (p) => p.eval(`document.querySelector(${JSON.stringify(UI.canvas)})?.focus() ?? true`);

/** Presses the checklist's row `name` (selecting the shape) and brings the selection into view (Shift+2) once its
 *  outline stands still. Returns its ref (`key:11`). */
export async function selectRow(p, name, kind = "mouse") {
  await withRows(p, kind, () => pressOn(p, UI.placed(name), "", kind));
  await focusCanvas(p);
  await key(p, "@", MOD.shift);
  // one zoom step back: Shift+2's frame fills the canvas to its corners, under the bars
  await key(p, "-");
  let last = null;
  return until(
    async () => {
      const now = await p.eval(`(() => {
        const e = document.querySelector("[data-selected]");
        const r = e?.getBoundingClientRect();
        return r === undefined ? null : e.getAttribute("data-selected") + " " + [r.x, r.y, r.width, r.height].map(Math.round).join(",");
      })()`);
      const still = now !== null && now === last;
      last = now;
      if (!still) await sleep(200);
      return still ? now.split(" ")[0] : null;
    },
    15000,
    `${name} selected and in view`,
  );
}

/** A tool armed from the strip by its letter. */
export async function arm(p, letter, kind = "mouse") {
  await pressOn(p, UI.tool(letter), "", kind);
  await until(
    () => p.eval(`document.querySelector(${JSON.stringify(UI.tool(letter))})?.getAttribute("aria-pressed") === "true"`),
    5000,
    `the tool ${letter} armed`,
  );
}

/** Saves the package as the person's own copy (*Save a copy…*, the id offered) and returns its id; the editor goes on
 *  with the copy. A built-in package's *Save a copy…* is the top row's button, a person's own package's is in its menu.
 */
export async function saveCopy(p, kind = "mouse") {
  const own = await p.eval(
    `[...document.querySelectorAll("[data-skin-actions] button")].some((b) => b.textContent.trim() === "Save a copy…")`,
  );
  if (own) await pressOn(p, "[data-skin-actions] button", "Save a copy…", kind);
  else {
    await pressOn(p, UI.more, "", kind);
    await pressOn(p, '[role="menuitem"]', "Save a copy…", kind);
  }
  const id = await until(
    () => p.eval(`document.querySelector('[role="dialog"] input[id$="-id"]')?.value || null`),
    30000,
    "Save a copy's dialog",
  ).catch(async (e) => {
    const shown = await p.eval(`JSON.stringify({
      dialogs: [...document.querySelectorAll('[role="dialog"], [role="alertdialog"]')].map((d) => d.textContent.slice(0, 200)),
      menus: [...document.querySelectorAll('[role="menu"]')].map((d) => d.textContent.slice(0, 200)),
      alerts: [...document.querySelectorAll('[role="alert"], [data-sonner-toast]')].map((d) => d.textContent.slice(0, 200)),
    })`);
    throw new Error(`${String(e.message)}; the page shows ${shown}`, { cause: e });
  });
  await pressOn(p, '[role="dialog"] button[type="submit"]', "Save a copy", kind);
  await until(() => p.eval(`!document.querySelector('[role="dialog"]')`), 60000, "the copy saved");
  return id;
}

/** Back to the Skin editor's page from the editor, the package `id` listed there. */
export async function backToSkins(p, id, kind = "mouse") {
  await pressOn(p, 'button[aria-label="Back to Skin editor"]', "", kind);
  await until(() => p.eval(`!!document.querySelector('[data-skin-package="${id}"]')`), 60000, `${id} in the library`);
}

/** The export of package `id` (the host's way, from Skins): its manifest, the view asked for, the schema (`5` or `4`),
 *  and its bytes. */
export async function exported(host, id, where = {}) {
  const bytes = await host.exportOf(id);
  const manifest = JSON.parse(zipMembers(bytes).get("skin.json")?.toString("utf8") ?? "{}");
  return { bytes, manifest, ...viewOf(manifest, where) };
}

/** The built-in package `id`'s manifest as the page serves it beside itself. */
export async function builtIn(p, id) {
  const text = await p.eval(`(async () => {
    const r = await fetch(new URL("skins/${id}/skin.json", document.baseURI));
    return r.ok ? r.text() : null;
  })()`);
  if (text === null) throw new Error(`skins/${id}/skin.json not served beside the page`);
  return JSON.parse(text);
}

/** The canvas's picture shot now (PNG bytes), cropped to the canvas's box less `inset` px each side (its corner
 *  controls stay out of a before-and-after crop). */
export async function canvasCrop(p, inset = 64) {
  const box = JSON.parse(
    await p.eval(
      `JSON.stringify(document.querySelector(${JSON.stringify(UI.canvas)})?.getBoundingClientRect() ?? null)`,
    ),
  );
  if (box === null) throw new Error("no canvas to shoot");
  // the pointer off the page: a mark under it is ringed (hover), which is no drawing of the document
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 0, y: 0 });
  lastMouse.set(p, { x: 0, y: 0 });
  await sleep(150);
  // toasts hidden while shot (a toast over the canvas is no drawing of it)
  await p.eval(
    `(() => { for (const t of document.querySelectorAll("[data-sonner-toaster]")) t.style.visibility = "hidden"; return true; })()`,
  );
  await p.eval("new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(() => ok(true))))");
  const clip = {
    x: box.x + inset,
    y: box.y + inset,
    width: box.width - 2 * inset,
    height: box.height - 2 * inset,
    scale: 1,
  };
  try {
    const { data } = await p.send("Page.captureScreenshot", { format: "png", clip });
    return Buffer.from(data, "base64");
  } finally {
    await p.eval(
      `(() => { for (const t of document.querySelectorAll("[data-sonner-toaster]")) t.style.visibility = ""; return true; })()`,
    );
  }
}
