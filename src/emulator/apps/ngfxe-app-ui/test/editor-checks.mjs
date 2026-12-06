// SPDX-License-Identifier: MPL-2.0
// The skin editor's own detectors, run on every editor shot beside the page's (`./visual-checks.mjs`): by the shot
// matrix after each shot and by the editor's scenes where they keep one. Findings are `{ rule, el, box, detail }` like
// the page detectors', so the matrix's checks pages list them together. The rules (`EDITOR_RULES`):
// - `mark-contrast`: a mark (a point, a handle's tip, a radius dot, a mirror image, the close ring) under 3:1 against
//   the picture around it (its box and 3 px round, read from a second capture with the editor's drawings hidden; at
//   nine samples in ten one of its colours, glyph's or casing's, must reach 3:1), or a mark or line (a side, a handle's
//   line, a guide, the axis, a ghost, the rubber band, the marquee) drawn without its casing;
// - `mark-overlap`: a mark, guide or guide label under a panel (the tool strip, the bars, the findings drawer, a
//   popover); a mark past the canvas's edge where nothing clips it; a chip of words over the canvas (a guide's gap, the
//   radius, the axis, a mirror mark, a box's size, the loupe's caption) cut by the canvas's edge or over a mark or
//   another chip; a radius dot within 20 px of its corner;
// - `hint-line`: the hint line not two lines high, or its words cut.
//
// A page with no canvas gives none.

import { pngPixels } from "../../../../../tools/browser/png.mjs";
import { readMarks } from "./skin-editor-ui.mjs";

/** The rules and what each says. */
export const EDITOR_RULES = {
  "mark-contrast": "a mark under 3:1 against the picture around it, or a mark or a line without its casing",
  "mark-overlap": "a mark or guide under a panel, past the canvas, or over another; a radius dot near its corner",
  "hint-line": "the hint line not two lines high, or its words cut",
};

/** The least contrast a mark keeps against the picture around it. */
export const MARK_CONTRAST = 3;

/** How far a radius dot stands from its corner's mark at least, screen pixels. */
export const RADIUS_GAP_PX = 20;

/** How far round a mark the picture is read, CSS pixels. */
const AROUND_PX = 3;

/** WCAG's relative luminance of an sRGB colour (0 to 255 a channel). */
export function luminance([r, g, b]) {
  const lin = (c) => {
    const s = c / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

/** WCAG's contrast ratio of two colours, 1 to 21. */
export function contrast(a, b) {
  const [x, y] = [luminance(a), luminance(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

/** A colour of a mark (RGBA, alpha 0 to 255) laid over a colour of the picture: what shows. */
const over = (c, bg) => {
  const a = c[3] / 255;
  return [0, 1, 2].map((k) => c[k] * a + bg[k] * (1 - a));
};

/** How a mark of `colours` (RGBA: its glyph's and casing's) stands against the picture's `samples` (RGB): at each
 *  sample its best colour's contrast laid over the sample; the score is the tenth worst in a hundred (nine samples in
 *  ten at it or better), with the worst sample. A mark with no colour of its own scores 1. */
export function markScore(colours, samples) {
  const own = colours.filter((c) => c[3] >= 64);
  if (own.length === 0 || samples.length === 0) return { score: own.length === 0 ? 1 : 21, worst: null };
  const scored = samples
    .map((bg) => ({ bg, s: Math.max(...own.map((c) => contrast(over(c, bg), bg))) }))
    .sort((a, b) => a.s - b.s);
  const at = scored[Math.floor(scored.length * 0.1)];
  return { score: at.s, worst: scored[0].bg };
}

/** The picture's colours over a box (CSS pixels `[x, y, w, h]`) of a capture at `dpr`, and `around` px round it; at
 *  most `max` of them, evenly spread. */
export function samplesOf(img, box, dpr, around = AROUND_PX, max = 400) {
  const x0 = Math.max(0, Math.floor((box[0] - around) * dpr));
  const y0 = Math.max(0, Math.floor((box[1] - around) * dpr));
  const x1 = Math.min(img.w, Math.ceil((box[0] + box[2] + around) * dpr));
  const y1 = Math.min(img.h, Math.ceil((box[1] + box[3] + around) * dpr));
  const all = Math.max(0, (x1 - x0) * (y1 - y0));
  const step = Math.max(1, Math.floor(Math.sqrt(all / max)));
  const out = [];
  for (let y = y0; y < y1; y += step)
    for (let x = x0; x < x1; x += step) {
      const i = (y * img.w + x) * 4;
      out.push([img.px[i], img.px[i + 1], img.px[i + 2]]);
    }
  return out;
}

/** Whether two boxes (`[x, y, w, h]`) overlap by more than `slack` px each way. */
export const boxesMeet = (a, b, slack = 0.5) =>
  Math.min(a[0] + a[2], b[0] + b[2]) - Math.max(a[0], b[0]) > slack &&
  Math.min(a[1] + a[3], b[1] + b[3]) - Math.max(a[1], b[1]) > slack;

/** Whether box `a` lies inside box `b`, within `slack` px. */
export const boxWithin = (a, b, slack = 0.5) =>
  a[0] >= b[0] - slack &&
  a[1] >= b[1] - slack &&
  a[0] + a[2] <= b[0] + b[2] + slack &&
  a[1] + a[3] <= b[1] + b[3] + slack;

/** The radius dots too near their corners' marks: each `{ dot, mark, gap }` under `RADIUS_GAP_PX`; `marks` the page's
 *  (`id`, `role`, `of` its shape, `pair` the point it belongs to, `x`, `y`). */
export function radiusTooNear(marks, least = RADIUS_GAP_PX) {
  const out = [];
  for (const dot of marks.filter((m) => m.role === "radius")) {
    const corner = marks.find((m) => m.role === "point" && m.of === dot.of && m.pair === dot.pair);
    if (corner === undefined) continue;
    const gap = Math.hypot(dot.x - corner.x, dot.y - corner.y);
    // (half a pixel spare: a rounded corner's turned glyph has its box's middle a fraction off its point)
    if (gap < least - 0.5) out.push({ dot: dot.id, mark: corner.id, of: dot.of, box: dot.box ?? null, gap });
  }
  return out;
}

/** In the page: the editor's marks and lines as drawn now, with the geometry rules' findings (mark-overlap, hint-line,
 *  casings), as JSON; `null` where there is no canvas. Each mark: its shape, id, role, point, box and middle (CSS
 *  pixels), colours (RGBA, every fill and stroke of it and its casing). */
function pageEditorFacts(read) {
  const app = document.querySelector('[data-skin-canvas] [role="application"]');
  if (app === null) return JSON.stringify(null);
  const appBox = (() => {
    const r = app.getBoundingClientRect();
    return [r.x, r.y, r.width, r.height];
  })();
  const ctx = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  const rgba = (c) => {
    ctx.clearRect(0, 0, 1, 1);
    ctx.fillStyle = "rgba(0, 0, 0, 0)";
    ctx.fillStyle = c;
    ctx.fillRect(0, 0, 1, 1);
    return [...ctx.getImageData(0, 0, 1, 1).data];
  };
  const SHAPES = "rect, circle, ellipse, path, line, polygon, polyline";
  const paints = (el) => {
    const out = [];
    for (const e of [el, ...el.querySelectorAll(SHAPES)]) {
      if (!e.matches(SHAPES)) continue;
      const s = getComputedStyle(e);
      if (s.visibility === "hidden" || s.display === "none") continue;
      const op = Number(s.opacity);
      for (const [paint, alpha] of [
        [s.fill, Number(s.fillOpacity)],
        [s.stroke, Number(s.strokeOpacity) * (parseFloat(s.strokeWidth) > 0 ? 1 : 0)],
      ]) {
        if (paint === "none" || paint.startsWith("url(")) continue;
        const c = rgba(paint);
        c[3] = Math.round(c[3] * alpha * op);
        if (c[3] > 0) out.push(c);
      }
    }
    return out;
  };
  const boxOf = (el) => {
    const r = el.getBoundingClientRect();
    return [r.x, r.y, r.width, r.height];
  };
  // the marks (`readMarks`, the scenes' own reader), and the mirror's images and the Pen's close ring
  const extra = [...app.querySelectorAll("[data-mirror-image], [data-close-ring]")]
    .filter((el) => !el.hasAttribute("data-casing"))
    .map((el) => {
      const role = el.hasAttribute("data-close-ring") ? "close" : "image";
      return { el, id: role, role, of: null, pair: null };
    });
  const known = read(app);
  const marks = [...known, ...extra.filter((x) => !known.some((m) => m.el === x.el))].map(
    ({ el, id, role, of, pair }) => {
      // its casings: the elements beside it marked so, drawn just before it (or inside it)
      const casings = [];
      for (let e = el.previousElementSibling; e !== null && e.hasAttribute("data-casing"); e = e.previousElementSibling)
        casings.push(e);
      const box = boxOf(el);
      return {
        el,
        of,
        id,
        role,
        pair,
        box,
        x: box[0] + box[2] / 2,
        y: box[1] + box[3] / 2,
        colours: [el, ...casings].flatMap(paints),
        cased:
          casings.length > 0 ||
          el.querySelector("[data-casing]") !== null ||
          el.parentElement?.querySelector(":scope > [data-casing]") !== null,
      };
    },
  );
  const LINES =
    "[data-handle-line], [data-guide], [data-axis], [data-mirror-ghost], [data-rubber-band], [data-marquee], [data-drawing], [data-selected], [data-selection-box]";
  const lines = [...document.querySelectorAll(LINES)].map((el) => ({
    el,
    what: [...el.attributes].find((a) => a.name.startsWith("data-"))?.name ?? el.tagName,
    cased:
      el.parentElement?.querySelector(":scope > [data-casing], :scope > [data-selected-halo]") !== null ||
      el.closest("[data-mark]") !== null,
    box: boxOf(el),
  }));
  const findings = [];
  const name = (m) => `${m.id}${m.of === null ? "" : ` of ${m.of}`}`;
  const round = (v) => Math.round(v * 10) / 10;
  const meet = (a, b) =>
    Math.min(a[0] + a[2], b[0] + b[2]) - Math.max(a[0], b[0]) > 0.5 &&
    Math.min(a[1] + a[3], b[1] + b[3]) - Math.max(a[1], b[1]) > 0.5;
  const within = (a, b) =>
    a[0] >= b[0] - 0.5 && a[1] >= b[1] - 0.5 && a[0] + a[2] <= b[0] + b[2] + 0.5 && a[1] + a[3] <= b[1] + b[3] + 0.5;
  const describe = (e) =>
    `${e.tagName.toLowerCase()}${e.getAttribute("role") ? `[role=${e.getAttribute("role")}]` : ""}${e.getAttribute("aria-label") ? `[aria-label="${e.getAttribute("aria-label").slice(0, 30)}"]` : ""}${e.getAttribute("data-slot") ? `[data-slot=${e.getAttribute("data-slot")}]` : ""}`;
  // what covers a point of the canvas: the first element there that is no part of it (a panel over it); a dialog, menu
  // or popover open over the editor (and its scrim) covers it by intent and is no panel
  const MODAL =
    '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"], [data-slot$="-overlay"], [data-radix-popper-content-wrapper]';
  const modalOpen = document.querySelector('[role="dialog"], [role="alertdialog"], [role="menu"]') !== null;
  const coveredAt = (x, y) => {
    if (x < appBox[0] || y < appBox[1] || x > appBox[0] + appBox[2] || y > appBox[1] + appBox[3]) return null;
    const top = document.elementFromPoint(x, y);
    if (top === null || app.contains(top) || top.closest(MODAL) !== null) return null;
    // with a menu or dialog open, the page under it and an action sheet's scrim (a presentation layer of its own)
    const under = top === document.documentElement || top === document.body;
    return modalOpen && (under || top.closest('[role="presentation"]') !== null) ? null : top;
  };
  const clipped = getComputedStyle(app).overflow !== "visible";
  for (const m of marks) {
    if (m.box[2] < 1 && m.box[3] < 1) continue;
    if (!within(m.box, appBox)) {
      // past the canvas's edge: clipped there, or drawn over the page beside it
      if (!clipped && meet(m.box, appBox))
        findings.push(["mark-overlap", name(m), m.box, "drawn past the canvas's edge, nothing clipping it"]);
      continue;
    }
    for (const [x, y] of [
      [m.x, m.y],
      [m.box[0] + 1, m.box[1] + 1],
      [m.box[0] + m.box[2] - 1, m.box[1] + m.box[3] - 1],
    ]) {
      const c = coveredAt(x, y);
      if (c === null) continue;
      findings.push(["mark-overlap", name(m), m.box, `under ${describe(c)} at (${round(x)}, ${round(y)})`]);
      break;
    }
    if (!m.cased) findings.push(["mark-contrast", name(m), m.box, "drawn without its casing"]);
  }
  for (const l of lines) {
    if (l.box[2] < 1 && l.box[3] < 1) continue;
    if (!l.cased) findings.push(["mark-contrast", l.what, l.box, "a line drawn without its casing"]);
    if (l.what === "data-guide") {
      const c = coveredAt(l.box[0] + l.box[2] / 2, l.box[1] + l.box[3] / 2);
      if (c !== null) findings.push(["mark-overlap", "a guide", l.box, `under ${describe(c)}`]);
    }
  }
  // the chips of words: whole within the canvas, under no panel, over no mark (the loupe's caption, under its disc,
  // aside) and over no other chip (the loupe's caption first: it carries the hook of what it reads)
  const CHIPS = {
    "data-loupe-caption": "the loupe's caption",
    "data-guide-label": "the guide's label",
    "data-radius-readout": "the radius's readout",
    "data-axis-chip": "the axis's chip",
    "data-mirror-chip": "a mirror mark",
    "data-drawing-size": "the size drawn",
  };
  const chips = [
    ...document.querySelectorAll(
      Object.keys(CHIPS)
        .map((a) => `[${a}]`)
        .join(", "),
    ),
  ].map((el) => {
    const kind = Object.keys(CHIPS).find((a) => el.hasAttribute(a));
    return { el, kind, box: boxOf(el), what: `${CHIPS[kind]} "${el.textContent.trim()}"` };
  });
  chips.forEach(({ kind, box, what }, i) => {
    if (!within(box, appBox)) findings.push(["mark-overlap", what, box, "cut by the canvas's edge"]);
    const c = coveredAt(box[0] + box[2] / 2, box[1] + box[3] / 2);
    if (c !== null) findings.push(["mark-overlap", what, box, `under ${describe(c)}`]);
    if (kind !== "data-loupe-caption")
      for (const m of marks) if (meet(box, m.box)) findings.push(["mark-overlap", what, box, `over ${name(m)}`]);
    for (const other of chips.slice(i + 1))
      if (meet(box, other.box)) findings.push(["mark-overlap", what, box, `over ${other.what}`]);
  });
  // the hint line: two lines high, its words whole
  const hint = document.querySelector("[data-skin-hint]");
  if (hint !== null && hint.getClientRects().length > 0) {
    const s = getComputedStyle(hint);
    const line = parseFloat(s.lineHeight) || parseFloat(s.fontSize) * 1.2;
    const box = boxOf(hint);
    const lines2 = Math.round(box[3] / line);
    if (lines2 !== 2) findings.push(["hint-line", "the hint line", box, `${String(lines2)} line(s) high, not 2`]);
    if (hint.scrollWidth > hint.clientWidth + 1 || hint.scrollHeight > hint.clientHeight + 1)
      findings.push(["hint-line", "the hint line", box, `its words cut: "${hint.textContent.trim().slice(0, 80)}"`]);
  }
  return JSON.stringify({
    marks: marks.map((m) => ({ ...m, el: undefined })),
    findings: findings.map(([rule, el, box, detail]) => ({ rule, el, box: box.map(round), detail })),
  });
}

/** The page's script: the editor's facts (`pageEditorFacts`). */
export const EDITOR_FACTS = `(${pageEditorFacts.toString()})(${readMarks.toString()})`;

/** In the page: hides every editor drawing (marks, outlines, guides, labels; the picture and its ground left), or shows
 *  them again (`show`). */
function pageBare(show) {
  const app = document.querySelector('[data-skin-canvas] [role="application"]');
  if (app === null) return false;
  const hide = [
    ...app.querySelectorAll("svg > g > :not(image)"),
    ...app.querySelectorAll(":scope > :not(svg)"),
    ...(app.parentElement?.querySelectorAll(':scope > :not([role="application"])') ?? []),
  ];
  for (const e of hide) {
    if (show) {
      e.style.visibility = e.dataset.bareWas ?? "";
      delete e.dataset.bareWas;
    } else {
      e.dataset.bareWas = e.style.visibility;
      e.style.visibility = "hidden";
    }
  }
  return true;
}

/** The editor's detectors on page `p` as just shot: the geometry's findings (`pageEditorFacts`) and each mark's
 *  contrast against the picture around it, from a capture taken now with the editor's drawings hidden (at the shot's
 *  `dpr`). Returns the findings (none without a canvas). */
export async function editorChecks(p, dpr) {
  const facts = JSON.parse(await p.eval(EDITOR_FACTS));
  if (facts === null) return [];
  const findings = [...facts.findings];
  for (const n of radiusTooNear(facts.marks))
    findings.push({
      rule: "mark-overlap",
      el: `${n.dot} of ${String(n.of)}`,
      box: (n.box ?? [0, 0, 0, 0]).map((v) => Math.round(v * 10) / 10),
      detail: `${n.gap.toFixed(1)} px from its corner's mark (${n.mark}), under ${String(RADIUS_GAP_PX)}`,
    });
  const small = facts.marks.filter((m) => m.box[2] >= 1 && m.box[3] >= 1);
  if (small.length === 0) return findings;
  await p.eval(`(${pageBare.toString()})(false)`);
  let img;
  try {
    await p.eval("new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(() => ok(true))))");
    const { data } = await p.send("Page.captureScreenshot", { format: "png" });
    img = pngPixels(Buffer.from(data, "base64"));
  } finally {
    await p.eval(`(${pageBare.toString()})(true)`);
  }
  for (const m of small) {
    const { score, worst } = markScore(m.colours, samplesOf(img, m.box, dpr));
    if (score < MARK_CONTRAST)
      findings.push({
        rule: "mark-contrast",
        el: `${m.id}${m.of === null ? "" : ` of ${m.of}`}`,
        box: m.box.map((v) => Math.round(v * 10) / 10),
        detail: `${score.toFixed(2)}:1 against the picture around it${worst === null ? "" : ` (at worst rgb(${worst.join(", ")}))`}`,
      });
  }
  return findings;
}

/** How many pixels of two shots (PNG bytes) differ (`imagesApart`). */
export const pixelsApart = (a, b, threshold = 0.1) => imagesApart(pngPixels(a), pngPixels(b), threshold);

/** How many pixels of two same-size pictures (`{ w, h, px }`, RGBA) differ by more than `threshold` (0 to 1, YIQ, as
 *  the matrix's), and the box round them; a picture of another size differs whole. */
export function imagesApart(x, y, threshold = 0.1) {
  if (x.w !== y.w || x.h !== y.h) return { count: x.w * x.h, box: [0, 0, x.w, x.h], size: [x.w, x.h, y.w, y.h] };
  const max = 35215 * threshold * threshold;
  let count = 0;
  const box = [Infinity, Infinity, -Infinity, -Infinity];
  for (let i = 0; i < x.px.length; i += 4) {
    const yiq = (p, j) => [
      p[j] * 0.29889531 + p[j + 1] * 0.58662247 + p[j + 2] * 0.11448223,
      p[j] * 0.59597799 - p[j + 1] * 0.2741761 - p[j + 2] * 0.32180189,
      p[j] * 0.21147017 - p[j + 1] * 0.52261711 + p[j + 2] * 0.31114694,
    ];
    const [p, q] = [yiq(x.px, i), yiq(y.px, i)];
    const d = 0.5053 * (p[0] - q[0]) ** 2 + 0.299 * (p[1] - q[1]) ** 2 + 0.1957 * (p[2] - q[2]) ** 2;
    if (d <= max) continue;
    count++;
    const [px, py] = [(i / 4) % x.w, Math.floor(i / 4 / x.w)];
    box[0] = Math.min(box[0], px);
    box[1] = Math.min(box[1], py);
    box[2] = Math.max(box[2], px);
    box[3] = Math.max(box[3], py);
  }
  return { count, box: count === 0 ? null : [box[0], box[1], box[2] - box[0] + 1, box[3] - box[1] + 1] };
}
