// SPDX-License-Identifier: MPL-2.0
// One control's strip, on any page the shot scripts drive over the DevTools Protocol (a page with `eval` and `send`):
// the shot matrix's kit states and walks (`src/emulator/apps/ngfxe-app-ui/test/matrix-states.mjs`) and the catalog's,
// the firmware studio's and the landing site's shots. A strip is the control's clip in `CELLS`, left to right: at rest,
// under the pointer, with the keyboard's focus, focused by a press (a field's alone: a text field shows its ring then
// too) and held; a cell a window cannot show (hover under a finger) left empty. Each clip and each focus runs the
// rules `ring-gap` (`ringGap`) and `hover-step` (`hoverStep`, its band the tokens' hover steps, `HOVER`).
//
// The states are made, not pressed for: a hover by the mouse moved over the control; the keyboard's focus by focusing
// it with nothing focused (Chrome then shows the ring, as after a key); a press's focus by focusing it after a press on
// a spot of the page's own (`POINTER_SPOT`: Chrome then shows a ring only where a press shows one); held by
// `data-pressed`, the kit's pressed state (or another attribute: a splitter's drag). So no control is activated:
// nothing opens, toggles or leaves the page.

import { STEPS } from "@ngfxe/ui-tokens/schema";

import { sleep } from "./cdp.mjs";
import { pngEncode, pngPixels } from "./png.mjs";

/** A strip's cells, left to right. */
export const CELLS = ["rest", "hover", "focus-key", "focus-pointer", "pressed"];

/** Room round a control in its clip, CSS px: its ring (2 px past a 2 px offset) and some of what stands beside it. */
export const MARGIN = 12;

/** Room between a strip's cells and a sheet's tiles, device px. */
export const GAP = 8;

/** How long a state is given to be drawn after its frames, ms (a colour's change is 100 ms where no token sets it). */
export const SETTLE_MS = 140;

/** A field: a press focuses it and Chrome shows its ring then too. */
export const FIELD =
  'input:not([type="checkbox"], [type="radio"], [type="file"], [type="range"], [type="button"], [type="submit"]), textarea, select';

/** A chosen segment or tab: no hover step of its own (`docs/architecture/ui.md`: one not chosen takes the track's). */
export const CHOSEN =
  '[data-slot="segmented-item"][data-state="checked"], [role="tab"][aria-selected="true"], [data-slot="tabs-trigger"][data-state="active"]';

/** A filled control, its ring 2 px apart with the ground between (`docs/architecture/ui.md`): a chosen check box or
 *  radio button, a switch on, the slider's thumb; an empty one keeps its ring on its edge. */
export const FILLED =
  '[role="checkbox"][data-state="checked"], [role="radio"][data-state="checked"], [role="switch"][data-state="checked"], [role="slider"], input:is([type="checkbox"], [type="radio"]):checked';

/** One strip of pictures of one size (`{ w, h, px }`, null an empty cell), `gap` apart, side by side. */
export function strip(cells, gap = GAP) {
  const one = cells.find((c) => c !== null);
  if (!one) throw new Error("strip: no picture");
  const { w, h } = one;
  if (cells.some((c) => c !== null && (c.w !== w || c.h !== h))) throw new Error("strip: pictures of two sizes");
  const W = cells.length * w + (cells.length - 1) * gap;
  const px = Buffer.alloc(W * h * 4);
  cells.forEach((c, k) => {
    if (c === null) return;
    for (let y = 0; y < h; y++) c.px.copy(px, (y * W + k * (w + gap)) * 4, y * w * 4, (y + 1) * w * 4);
  });
  return { w: W, h, px };
}

// — the rules —

/** The ring-gap rule: a control with the keyboard's focus, from its computed style `s` (the outline's style, width,
 *  offset and colour; each border's width and colour) and `rgba(css)` (a colour's `[r, g, b, a]`, `a` 0 to 1). Where
 *  it draws its own edge, a ring outside it with a gap between, or against it in another colour, is two lines: what it
 *  says, else null. A ring drawn inside, over its edge, or by other means (a shadow, a part's fill) is no finding here,
 *  nor a ring apart from a control filled to its edge (its edge its fill's colour: `docs/architecture/ui.md`'s ring
 *  apart from a fill in its hue), nor one apart from a `filled` control (`FILLED`: a chosen check or radio, a switch
 *  on, the slider's thumb, whose ring stands apart as a primary button's does).
 *  Self-contained, for the page too (`RING_GAP`). */
export function ringGap(s, rgba, filled = false) {
  const width = parseFloat(s.outlineWidth) || 0;
  if (s.outlineStyle === "none" || width === 0) return null;
  const offset = parseFloat(s.outlineOffset) || 0;
  if (offset < 0) return null;
  if (filled && offset > 0) return null;
  // a control filled to its edge (a check box checked, a filled button: its edge its fill's colour) draws no line of
  // its own: a ring apart from it is its one line
  const fill = s.backgroundColor ? rgba(s.backgroundColor) : [0, 0, 0, 0];
  const near = (a, b) => Math.max(...[0, 1, 2].map((i) => Math.abs(a[i] - b[i]))) <= 24;
  const edged = ["Top", "Right", "Bottom", "Left"].filter((k) => {
    const c = rgba(s[`border${k}Color`]);
    return (parseFloat(s[`border${k}Width`]) || 0) > 0 && c[3] > 0.1 && !(fill[3] > 0.5 && near(c, fill));
  });
  if (edged.length === 0) return null;
  if (offset > 0) return `its edge and a ring ${offset} px outside it: two lines`;
  const e = rgba(s[`border${edged[0]}Color`]);
  const r = rgba(s.outlineColor);
  const apart = Math.max(...[0, 1, 2].map((i) => Math.abs(e[i] - r[i])));
  return apart > 24 ? "its edge and a ring against it in another colour: two lines" : null;
}

/** The lines a hover step can start from: an edge's step (`card-edge-hover`, `input-hover`) is no fill's. */
const LINES = new Set(["border", "edge", "input"]);

/** The hover band the tokens hold every fill's hover step to (`@ngfxe/ui-tokens`' `STEPS`, the `…hover` steps not
 *  from a line: 1.12 to 1.18:1 against rest, `docs/architecture/palette.md`'s state steps). */
const HOVER_STEPS = STEPS.filter((s) => s.step.endsWith("hover") && !LINES.has(s.rest));

/** The hover-step rule's limits: a fill's step within the tokens' band, `least` to `most` (contrast, rest against
 *  hover), give or take `slack` (8-bit pictures round a colour); an edge's or words' change at least `edge`; a pixel
 *  moved by less than `moved` has not changed. */
export const HOVER = {
  least: Math.min(...HOVER_STEPS.map((s) => s.min)),
  most: Math.max(...HOVER_STEPS.map((s) => s.max)),
  slack: 0.005,
  edge: 1.5,
  moved: 1.02,
  /** A control this thin (device px) is a line, all edge and no fill (a splitter): its edge's rule. */
  line: 2,
};

/** The hover-step rule: two pictures of one clip (`pngPixels`'s `{ w, h, px }`), the control at rest and under the
 *  pointer, and its box in their pixels (`{ x, y, w, h }`). Its fill is the box's commonest colour in each picture:
 *  where hover changes it, the fill's step (the two colours' contrast) must stand in the band, `HOVER.least` to
 *  `HOVER.most`; where it does not, what changes is its edge or its words, by `HOVER.edge` at least. A control no
 *  thicker than `HOVER.line` has no fill: it is its edge. What is wrong, else null: nothing changes; its fill steps
 *  outside the band; or only its edge or words change, and faintly. */
export function hoverStep(rest, hover, box) {
  const lin = (v) => {
    const c = v / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  const lum = (px, i) => 0.2126 * lin(px[i]) + 0.7152 * lin(px[i + 1]) + 0.0722 * lin(px[i + 2]);
  const ratioOf = (a, b) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
  const x0 = Math.max(0, Math.round(box.x));
  const y0 = Math.max(0, Math.round(box.y));
  const x1 = Math.min(rest.w, Math.round(box.x + box.w));
  const y1 = Math.min(rest.h, Math.round(box.y + box.h));
  const ratios = [];
  const counts = [new Map(), new Map()];
  let all = 0;
  for (let y = y0; y < y1; y++)
    for (let x = x0; x < x1; x++) {
      const i = (y * rest.w + x) * 4;
      for (const [k, img] of [rest, hover].entries()) {
        const key = (img.px[i] << 16) | (img.px[i + 1] << 8) | img.px[i + 2];
        counts[k].set(key, (counts[k].get(key) ?? 0) + 1);
      }
      const ratio = ratioOf(lum(rest.px, i), lum(hover.px, i));
      all++;
      if (ratio >= HOVER.moved) ratios.push(ratio);
    }
  if (all === 0) return null;
  const r2 = (v) => Math.round(v * 100) / 100;
  const share = ratios.length / all;
  if (share < 0.002) return "nothing changes under the pointer";
  // the fill: the commonest colour, at rest and hovered
  const [fillRest, fillHover] = counts.map((m) => [...m].reduce((best, e) => (e[1] > best[1] ? e : best))[0]);
  const lumOf = (key) => lum([key >> 16, (key >> 8) & 255, key & 255], 0);
  const step = ratioOf(lumOf(fillRest), lumOf(fillHover));
  if (fillRest !== fillHover && step >= HOVER.moved && Math.min(box.w, box.h) > HOVER.line) {
    if (step < HOVER.least - HOVER.slack)
      return `its fill steps ${r2(step)}:1 under the pointer, under ${HOVER.least}:1`;
    if (step > HOVER.most + HOVER.slack) return `its fill steps ${r2(step)}:1 under the pointer, over ${HOVER.most}:1`;
    return null;
  }
  // its fill as it was: its edge or its words change
  ratios.sort((p, q) => p - q);
  const top = ratios[Math.floor(0.9 * (ratios.length - 1))];
  return top < HOVER.edge
    ? `only its edge or words change under the pointer (${Math.round(share * 100)} % of it), by ${r2(top)}:1 at most, under ${HOVER.edge}:1`
    : null;
}

// — in the page —

/** The first shown `sel` whose label or words hold `text` marked `attr`=`n` (any other so marked unmarked): its words,
 *  whether it is a field and a chosen segment or tab; null where none is shown. */
export const MARK_ONE = (attr, n, sel, text = "") => `(() => {
  for (const e of document.querySelectorAll("[${attr}]")) e.removeAttribute(${JSON.stringify(attr)});
  const words = (el) => (el.getAttribute("aria-label") || (el.labels && el.labels[0] ? el.labels[0].textContent : "") || el.textContent || el.getAttribute("placeholder") || "").trim().replace(/\\s+/g, " ");
  const el = [...document.querySelectorAll(${JSON.stringify(sel)})].find((e) => {
    const r = e.getBoundingClientRect();
    if (r.width < 1 || r.height < 1) return false;
    if (typeof e.checkVisibility === "function" && !e.checkVisibility({ visibilityProperty: true, opacityProperty: true })) return false;
    return words(e).includes(${JSON.stringify(text)});
  });
  if (!el) return null;
  el.setAttribute(${JSON.stringify(attr)}, ${JSON.stringify(String(n))});
  return { label: words(el).slice(0, 40), field: el.matches(${JSON.stringify(FIELD)}), chosen: el.matches(${JSON.stringify(CHOSEN)}) };
})()`;

/** Brings the marked element `attr`=`n` into the window's middle. */
export const SCROLL = (attr, n) =>
  `(document.querySelector('[${attr}="${n}"]')?.scrollIntoView({ block: "center", inline: "nearest" }), true)`;

/** The marked element's clip (its box and `margin` round it, in the window, at the document's place), its box in the
 *  clip and its middle in the window; null where it is not there. */
export const RECT = (attr, n, margin) => `(() => {
  const el = document.querySelector('[${attr}="${n}"]');
  if (!el) return null;
  const r = el.getBoundingClientRect();
  const W = document.documentElement.clientWidth;
  const H = window.innerHeight;
  const x0 = Math.max(0, Math.floor(r.left - ${margin}));
  const y0 = Math.max(0, Math.floor(r.top - ${margin}));
  const x1 = Math.min(W, Math.ceil(r.right + ${margin}));
  const y1 = Math.min(H, Math.ceil(r.bottom + ${margin}));
  if (x1 - x0 < 2 || y1 - y0 < 2) return null;
  return {
    clip: { x: x0 + window.scrollX, y: y0 + window.scrollY, width: x1 - x0, height: y1 - y0 },
    box: { x: r.left - x0, y: r.top - y0, w: r.width, h: r.height },
    centre: { x: r.left + r.width / 2, y: r.top + r.height / 2 },
  };
})()`;

/** A colour's RGBA in the page (a 1-pixel canvas), and the ring-gap rule (`ringGap`), as a page expression's start. */
export const RING_GAP = `const paint = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  const rgba = (c) => {
    paint.clearRect(0, 0, 1, 1);
    paint.fillStyle = "#000";
    paint.fillStyle = c;
    paint.fillRect(0, 0, 1, 1);
    const d = paint.getImageData(0, 0, 1, 1).data;
    return [d[0], d[1], d[2], d[3] / 255];
  };
  const ringGap = ${ringGap.toString()};`;

/** Focuses the marked element (with nothing focused first where `fresh`: the keyboard's look) and says whether it shows
 *  its ring and what the ring-gap rule finds. */
export const FOCUS = (attr, n, fresh) => `(() => {
  ${RING_GAP}
  const el = document.querySelector('[${attr}="${n}"]');
  if (!el) return null;
  if (${fresh}) document.activeElement?.blur?.();
  el.focus({ preventScroll: true });
  const visible = el.matches(":focus-visible");
  const gap = visible ? ringGap(getComputedStyle(el), rgba, el.matches(${JSON.stringify(FILLED)})) : null;
  return { focused: document.activeElement === el, visible, gap };
})()`;

/** The marked element's text decoration and words' colour as drawn (a link's underline and its colour). */
export const LINE = (attr, n) => `(() => {
  const el = document.querySelector('[${attr}="${n}"]');
  if (!el) return null;
  const s = getComputedStyle(el);
  return { line: s.textDecorationLine, deco: s.textDecorationColor, color: s.color };
})()`;

/** A spot of the page's own, top left, that a press focuses without a ring (`POINTER_SPOT`'s element). */
export const POINTER_SPOT = `(() => {
  let spot = document.getElementById("matrix-pointer-spot");
  if (!spot) {
    spot = document.createElement("div");
    spot.id = "matrix-pointer-spot";
    spot.tabIndex = -1;
    spot.style.cssText = "position:fixed;left:0;top:0;width:4px;height:4px;z-index:2147483647;outline:none";
    document.body.append(spot);
  }
  return true;
})()`;

export const BLUR = `(document.activeElement?.blur?.(), true)`;

// — the page's driving —

/** A key that does nothing, pressed: Chrome then shows a focused control's ring as after any key (a press had taken
 *  it away). */
export const keyboard = async (p) => {
  for (const type of ["keyDown", "keyUp"])
    await p.send("Input.dispatchKeyEvent", { type, key: "F13", code: "F13", windowsVirtualKeyCode: 124 });
};

/** Two frames and a settling: what a state changed is drawn. */
export async function drawn(p) {
  await p.eval("new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(() => ok(true))))");
  await sleep(SETTLE_MS);
}

/** The mouse parked off the page: no hover. */
export const park = (p) => p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: -1, y: -1 });

/** A clip of the window (`clip`: CSS px at the document's place), as pixels. */
export async function shoot(p, clip) {
  await drawn(p);
  const { data } = await p.send("Page.captureScreenshot", { format: "png", clip: { ...clip, scale: 1 } });
  return pngPixels(Buffer.from(data, "base64"));
}

/** A press on the page's own spot, by the mouse or a finger: the focus there, with no ring. */
export async function pressSpot(p, finger) {
  await p.eval(POINTER_SPOT);
  if (finger) {
    await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: 1, y: 1 }] });
    await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  } else
    for (const type of ["mousePressed", "mouseReleased"])
      await p.send("Input.dispatchMouseEvent", { type, x: 1, y: 1, button: "left", clickCount: 1 });
  await sleep(60);
}

/** A control's box in a clip's pixels (its CSS px at the window's scale). */
export const scaled = (box, dpr) => ({ x: box.x * dpr, y: box.y * dpr, w: box.w * dpr, h: box.h * dpr });

/** One control's strip (`CELLS`) and what the rules find on it, on the page `p` (`eval`, `send`) in a window `win`
 *  (`{ finger, dpr }`): `attr`=`n` marks it; `chosen`: a chosen segment or tab, whose hover is not judged (`CHOSEN`);
 *  `held`: the attribute that holds it pressed (`data-pressed`, the kit's; a splitter's drag is `data-dragging`). */
export async function stripOf(p, win, attr, n, field, chosen = false, { held = "data-pressed" } = {}) {
  const { finger, dpr } = win;
  const at = { attr, n };
  await p.eval(BLUR);
  if (!finger) await park(p);
  await p.eval(SCROLL(at.attr, at.n));
  await drawn(p);
  const r = await p.eval(RECT(at.attr, at.n, MARGIN));
  if (!r) throw new Error("not in sight");
  const box = scaled(r.box, dpr);
  const cells = Object.fromEntries(CELLS.map((c) => [c, null]));
  const found = [];
  cells.rest = await shoot(p, r.clip);
  if (!finger) {
    const before = await p.eval(LINE(at.attr, at.n));
    await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: r.centre.x, y: r.centre.y });
    cells.hover = await shoot(p, r.clip);
    const after = await p.eval(LINE(at.attr, at.n));
    await park(p);
    // a link's hover is its underline's step (its words' colour from 40 % to whole), a pixel's row the pictures'
    // measure misses: read from the page where it has one
    const underlined = before?.line.includes("underline") && after !== null;
    const lineStep = underlined && (before.deco !== after.deco || before.color !== after.color);
    const step = chosen || lineStep ? null : hoverStep(cells.rest, cells.hover, box);
    if (step) found.push({ rule: "hover-step", detail: step });
  }
  await keyboard(p);
  const key = await p.eval(FOCUS(at.attr, at.n, true));
  cells["focus-key"] = await shoot(p, r.clip);
  if (key?.gap) found.push({ rule: "ring-gap", detail: `with the keyboard's focus: ${key.gap}` });
  await p.eval(BLUR);
  let pointer = null;
  if (field) {
    await pressSpot(p, finger);
    pointer = await p.eval(FOCUS(at.attr, at.n, false));
    // the pointer where the press was: on the control
    if (!finger) await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: r.centre.x, y: r.centre.y });
    cells["focus-pointer"] = await shoot(p, r.clip);
    if (pointer?.gap) found.push({ rule: "ring-gap", detail: `focused by a press: ${pointer.gap}` });
    await p.eval(BLUR);
    if (!finger) await park(p);
  }
  if (!finger) await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: r.centre.x, y: r.centre.y });
  await p.eval(`(document.querySelector('[${at.attr}="${at.n}"]')?.setAttribute(${JSON.stringify(held)}, ""), true)`);
  cells.pressed = await shoot(p, r.clip);
  await p.eval(`(document.querySelector('[${at.attr}="${at.n}"]')?.removeAttribute(${JSON.stringify(held)}), true)`);
  if (!finger) await park(p);
  return {
    picture: strip(CELLS.map((c) => cells[c])),
    found,
    cells: CELLS.filter((c) => cells[c] !== null),
    focus: { key: key?.visible ?? null, pointer: pointer?.visible ?? null },
    box: r.box,
    width: r.clip.width,
  };
}

/** The marked control's caret drawn in no colour (it blinks: a picture would hold it or not), as the matrix's still page
 *  draws none: its own style, which a page's content security policy allows where it refuses a style sheet. */
export const NO_CARET = `(document.querySelector("[data-strip]")?.style.setProperty("caret-color", "transparent", "important"), true)`;

/** The strip of the first shown `sel` whose label or words hold `text` (`MARK_ONE`), its picture as a PNG and its
 *  findings as the checks pages read them (`checks`); null where none is shown. No caret is drawn meanwhile. */
export async function stripFor(p, win, sel, text = "", opts = {}) {
  const c = await p.eval(MARK_ONE("data-strip", 0, sel, text));
  if (c === null) return null;
  await p.eval(NO_CARET);
  try {
    const s = await stripOf(p, win, "data-strip", 0, c.field, c.chosen, opts);
    return {
      ...s,
      label: c.label,
      png: pngEncode(s.picture.w, s.picture.h, s.picture.px),
      checks: s.found.map((f) => finding(f, `"${c.label}"`, s.box)),
    };
  } finally {
    await p.eval(
      `(() => {
        const el = document.querySelector("[data-strip]");
        el?.style.removeProperty("caret-color");
        el?.removeAttribute("data-strip");
        document.getElementById("matrix-pointer-spot")?.remove();
        return true;
      })()`,
    );
  }
}

/** A finding of a clip's rule, as the checks pages read it: the element, its box in the shot (CSS px). */
export const finding = (f, el, box) => ({ rule: f.rule, el, detail: f.detail, box: [box.x, box.y, box.w, box.h] });
