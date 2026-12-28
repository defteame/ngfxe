// SPDX-License-Identifier: MPL-2.0
// The Generic phone's geometry: a bar phone of its era drawn round its display, in CSS pixels of its item; every key
// one shape that is both drawn (`features/phone/face/DrawnPhone.tsx`) and hit (`./genericPresenter.ts`), so what is
// seen is what is pressed. Every measure is a share of the body's width (`u`), the body `SHARE` wider than the main
// display (at least `MIN_WIDTH`): a larger scale makes a larger phone, not a wider slab. The display is a larger share
// of the face than on real phones (about 0.6 of the 6220's width) so the screen stays large; the body is about 1.95
// times as tall as wide (real bars: 2.28 to 2.41). Corners are small (`CORNER`) times the theme's `corner`, kept within
// each shape's box.
//
// It knows places, never keys (`./keys.ts`'s `keyPlaces`): what is drawn comes from the places given. A keypad row is
// there where a key is on it and the body grows by it; the navigation key, the wings beside it and the keypad are each
// there where a key is. A navigation key of a middle alone (the Nokia 1100's Menu key) has no disc: the keys beside it
// are two rows of the digits' caps, as far apart as they are, and it stands between them, both rows high.
//
// A phone worked with its display wide between its keys, or over a keyboard, is another shape: `./drawnWide.ts`.

import type { KeyPlace } from "../../core/types";
import type { Box, Shape } from "./scene";
import type { Sides } from "./layout";
import { roundHundredths } from "../../shared/lib/round";

/** The body's width over the main display's (the display's share of the face, inverted). */
export const SHARE = 0.76;
/** The least body width, CSS pixels: a small scale still makes a phone a person can press. */
export const MIN_WIDTH = 200;

/** The corners, in `u`: the body's, the glass's, a cap's, a wing's outer and inner, a bump's (a share of its depth). */
export const CORNER = { body: 8, glass: 2, cap: 1.8, wingOuter: 1.8, wingInner: 1.2, bump: 0.4 } as const;

/** The least edge between a monochrome display's glass and its frame, in `u`. */
const PANE_EDGE = 0.7;

/** The first keys of each edge, in the body's unit: how far from its top (on the top edge, from its left) and how long.
 *  The two on the left are one rocker's halves. A further key stands `EDGE_GAP` after the one before it, `EDGE_KEY`
 *  long. */
const EDGE_KEYS = {
  left: [
    [27, 12],
    [39, 12],
  ],
  right: [[30, 18]],
  top: [[42, 16]],
} as const;
const EDGE_KEY = 12;
const EDGE_GAP = 6;
/** The height, in the same unit, of a body with room for its edges' keys where they usually are. */
const FULL_HEIGHT = 135;

export type On<K extends KeyPlace["on"]> = Extract<KeyPlace, { on: K }>;

/** An edge key's stretch of its edge on a body with room for it, in `u`: `[from, to]`. */
function stretch(side: On<"edge">["side"], slot: number): [number, number] {
  const first = EDGE_KEYS[side][slot];
  if (first) return [first[0], first[0] + first[1]];
  const from = stretch(side, slot - 1)[1] + EDGE_GAP;
  return [from, from + EDGE_KEY];
}

/** A key to draw: its index in the face, and its place. */
export interface PlacedKey {
  key: number;
  place: KeyPlace;
}

/** A key on the drawn phone: with its shape in the item (CSS pixels). */
export interface DrawnKey extends PlacedKey {
  shape: Shape;
}

/** The drawn phone laid out, CSS pixels from the item's top-left corner. */
export interface DrawnLayout {
  /** The item's box: the body and the bumps on its edges. */
  box: Box;
  body: Box;
  /** A hundredth of the body's width: the unit of every other measure. */
  u: number;
  /** The body's corners, top and bottom. */
  radius: { top: number; bottom: number };
  /** How far a bump stands out of the body's edge. */
  bump: number;
  /** The glass round the display, its corners' radius. */
  glass: Box & { r: number };
  /** The display shown, where its picture is laid. */
  screen: Box;
  /** A monochrome display's own glass, which goes on round its cells to a thin edge inside the frame, its corners'
   *  radius; null for a colour display, whose picture ends at its pixels. */
  pane: (Box & { r: number }) | null;
  /** The earpiece's slot (its middle and size) and the microphone's hole; null where the phone's face has none. */
  earpiece: { cx: number; cy: number; w: number; h: number } | null;
  mic: { cx: number; cy: number; r: number } | null;
  /** Where the lid ends and the half with the keyboard begins; null for a phone of one piece. */
  fold: number | null;
  /** The navigation key's disc (its middle, its radius, its centre's, and whether that is a key: else a boss); null
   *  where none of its arms is a key. */
  nav: { cx: number; cy: number; r: number; centre: number; select: boolean } | null;
  /** The keypad's block (for its light's glow); null where no key is on it. */
  keypad: Box | null;
  /** The keys, in the order given. */
  keys: DrawnKey[];
}

const DEG = Math.PI / 180;

/** A polygon's corners `at` rounded: each replaced by a sampled quadratic from `r` before to `r` after (`r` at most
 *  half the shorter edge). */
export function filleted(
  pts: readonly [number, number][],
  at: readonly number[],
  r: readonly number[],
): [number, number][] {
  const n = pts.length;
  const p = (i: number): [number, number] => pts[((i % n) + n) % n] ?? [0, 0];
  // the point `d` along the outline from corner `i` in direction `dir`, and the vertex it lies before
  const walk = (i: number, dir: 1 | -1, d: number): { at: [number, number]; past: number } => {
    let j = i;
    let left = d;
    for (let guard = 0; guard < n; guard++) {
      const k = j + dir;
      const [ax, ay] = p(j);
      const [bx, by] = p(k);
      const seg = Math.hypot(bx - ax, by - ay);
      if (seg >= left) {
        const t = seg === 0 ? 0 : left / seg;
        return { at: [ax + (bx - ax) * t, ay + (by - ay) * t], past: k };
      }
      left -= seg;
      j = k;
    }
    return { at: p(i), past: i };
  };
  const replaced = new Map<number, [number, number][]>();
  const skipped = new Set<number>();
  at.forEach((i, m) => {
    const radius = r[m] ?? 0;
    if (radius <= 0) return;
    const a = walk(i, -1, radius);
    const b = walk(i, 1, radius);
    // the vertices the walks passed, strictly between the curve's ends and the corner
    const mod = (j: number) => ((j % n) + n) % n;
    for (let j = mod(a.past + 1); j !== i; j = mod(j + 1)) skipped.add(j);
    for (let j = mod(i + 1); j !== mod(b.past); j = mod(j + 1)) skipped.add(j);
    const [cx, cy] = p(i);
    const curve: [number, number][] = [];
    const steps = 10;
    for (let s = 0; s <= steps; s++) {
      const t = s / steps;
      const w0 = (1 - t) * (1 - t);
      const w1 = 2 * (1 - t) * t;
      const w2 = t * t;
      curve.push([w0 * a.at[0] + w1 * cx + w2 * b.at[0], w0 * a.at[1] + w1 * cy + w2 * b.at[1]]);
    }
    replaced.set(i, curve);
  });
  const out: [number, number][] = [];
  for (let i = 0; i < n; i++) {
    const c = replaced.get(i);
    if (c) out.push(...c);
    else if (!skipped.has(i)) out.push(p(i));
  }
  return out;
}

/** Points along a circle from angle `a0` to `a1` (radians, either way), at most `step` apart in angle, ends included. */
function arc(cx: number, cy: number, r: number, a0: number, a1: number, step = 3 * DEG): [number, number][] {
  const n = Math.max(2, Math.ceil(Math.abs(a1 - a0) / step));
  return Array.from({ length: n + 1 }, (_, i) => {
    const a = a0 + ((a1 - a0) * i) / n;
    return [cx + r * Math.cos(a), cy + r * Math.sin(a)] as [number, number];
  });
}

/** A part of a navigation key's disc of radius `r` about `(cx, cy)`, its middle of radius `centre`: an arm a quarter of
 *  the ring, `gap` clear of the middle, or the middle. */
export function discPart(
  at: On<"nav">["at"],
  { cx, cy, r, centre }: { cx: number; cy: number; r: number; centre: number },
  gap: number,
): Shape {
  if (at === "centre") return { ellipse: { x: cx - centre, y: cy - centre, w: 2 * centre, h: 2 * centre } };
  const h = { up: -90, right: 0, down: 90, left: 180 }[at] * DEG;
  const inner = centre + gap;
  return {
    polygon: [...arc(cx, cy, r, h - 45 * DEG, h + 45 * DEG), ...arc(cx, cy, inner, h + 45 * DEG, h - 45 * DEG)],
  };
}

/** The drawn phone laid out for the keys `placed`, the main display `mainW` CSS pixels wide, the display shown `w × h`
 *  with `round` a monochrome one's glass round it (null: none shown); corners `corner` times `CORNER`. */
export function drawnLayout(
  placed: readonly PlacedKey[],
  mainW: number,
  shown: { w: number; h: number; round?: Sides } | null,
  corner = 1,
): DrawnLayout {
  const W = Math.max(MIN_WIDTH, mainW / SHARE);
  const u = W / 100;
  const c = Number.isFinite(corner) && corner > 0 ? corner : 0;
  const bump = Math.max(5, 2.2 * u);
  // the body starts a bump in from the item's left and top: the item is the body with its bumps, centred
  const x0 = bump;
  const y0 = bump;
  const lw = shown?.w ?? mainW;
  const lh = shown?.h ?? mainW;
  // the glass: round the display, a margin each side and a little more below; a monochrome display's frame is as wide,
  // its edge even round the glass that goes on past the cells
  const g = Math.max(6, 3.8 * u);
  const own = shown?.round;
  const [pl, pt, pr, pb]: Sides = own ?? [0, 0, 0, 0];
  const edge = own ? Math.max(g - Math.max(pl, pr), PANE_EDGE * u) : g;
  const glassW = lw + pl + pr + 2 * edge;
  const glassH = lh + pt + pb + 2 * edge + (own ? 0 : u);
  const glass = {
    x: x0 + (W - glassW) / 2,
    y: y0 + 13.5 * u,
    w: glassW,
    h: glassH,
    r: Math.min(Math.max(3 * Math.min(c, 1), CORNER.glass * u * c), glassH / 2),
  };
  const screen = { x: glass.x + edge + pl, y: glass.y + edge + pt, w: lw, h: lh };
  const inner = { x: glass.x + edge, y: glass.y + edge, w: lw + pl + pr, h: lh + pt + pb };
  const pane = own ? { ...inner, r: Math.max(0, glass.r - edge) } : null;
  const earpiece = { cx: x0 + W / 2, cy: y0 + 6.8 * u, w: 15 * u, h: Math.max(3, 2.2 * u) };
  const on = <K extends KeyPlace["on"]>(part: K) => placed.map((k) => k.place).filter((p): p is On<K> => p.on === part);
  // a cap: one of three across, `rows` of the keypad's rows high
  const left = x0 + 7 * u;
  const width = W - 14 * u;
  const [gx, gy, rh] = [2.8 * u, 2.4 * u, 10.6 * u];
  const step = rh + gy;
  const cw = (width - 2 * gx) / 3;
  const capAt = (col: number, top: number, rows = 1): Shape => {
    const r = Math.min(CORNER.cap * u * c, rh / 2, cw / 2);
    return { rect: { x: left + col * (cw + gx), y: top, w: cw, h: rows * step - gy }, r: [r, r, r, r] };
  };
  let y = glass.y + glass.h;
  // the cluster: the navigation key's disc, and two wings either side of it; with no arm on the navigation key, two rows
  // of caps, the middle key between them
  const arms = on("nav");
  const select = arms.some((p) => p.at === "centre");
  const disc = arms.some((p) => p.at !== "centre");
  const R = 15 * u;
  const cx = x0 + W / 2;
  const top = y + 5 * u;
  const cy = top + R;
  const centre = select ? 6.6 * u : 4.6 * u;
  const cluster = arms.length + on("beside").length > 0;
  const nav = disc ? { cx, cy, r: R, centre, select } : null;
  if (cluster) y = top + (disc ? 2 * R : 2 * step - gy);
  const besideCap = ({ side, half }: On<"beside">): Shape =>
    capAt(side === "left" ? 0 : 2, half === "upper" ? top : top + step);
  // a wing: between the body's side (6u in) and the disc's clearance, above or below the middle
  const wing = ({ side, half }: On<"beside">): Shape => {
    const s = side === "left" ? -1 : 1;
    const clear = R + 2 * u;
    const gap = 1.1 * u;
    const from = half === "upper" ? cy - R : cy + gap;
    const to = half === "upper" ? cy - gap : cy + R;
    const outer = s < 0 ? x0 + 6 * u : x0 + W - 6 * u;
    const inner = (yy: number) => cx + s * Math.sqrt(Math.max(0, clear * clear - (yy - cy) * (yy - cy)));
    const angle = (yy: number) => Math.atan2(yy - cy, inner(yy) - cx);
    let a0 = angle(from);
    let a1 = angle(to);
    // the left side's angles straddle ±π: walk the short way round
    if (s < 0) {
      if (a0 < 0) a0 += 2 * Math.PI;
      if (a1 < 0) a1 += 2 * Math.PI;
    }
    const pts: [number, number][] = [[outer, from], ...arc(cx, cy, clear, a0, a1), [outer, to]];
    const rOut = CORNER.wingOuter * u * c;
    const rIn = CORNER.wingInner * u * c;
    return { polygon: filleted(pts, [0, 1, pts.length - 2, pts.length - 1], [rOut, rIn, rIn, rOut]) };
  };
  // an arm, round the disc's middle (its centre key, or a boss that is no key)
  const arm = ({ at }: On<"nav">): Shape => discPart(at, { cx, cy, r: R, centre }, 1.4 * u);
  // the keypad: rows of three caps, a row for each the phone has a key on
  const rows = [...new Set(on("pad").map((p) => p.row))].sort((a, b) => a - b);
  const padTop = y + (disc ? 4.6 * u : cluster ? gy : 5 * u);
  const cap = ({ row, col }: On<"pad">): Shape => capAt(col, padTop + rows.indexOf(row) * step);
  const keypad = rows.length > 0 ? { x: left, y: padTop, w: width, h: rows.length * step - gy } : null;
  if (keypad) y = padTop + keypad.h;
  const H = y + (keypad ? 7 : 11) * u - y0;
  const mic = { cx: x0 + W / 2, cy: y0 + H - (keypad ? 3.4 : 5) * u, r: Math.max(1.5, 0.75 * u) };
  // an edge key: a bump of the body at its slot; on a short body the edge's keys begin higher, and are shorter where
  // they would not end in time
  const b = bump;
  const round = Math.min(b * CORNER.bump * c, b);
  const along = ({ side, slot }: On<"edge">): [number, number] => {
    const [from, to] = stretch(side, slot);
    if (side === "top") return [from * u, to * u];
    const first = stretch(side, 0)[0];
    const last = Math.max(...on("edge").map((p) => (p.side === side ? stretch(side, p.slot)[1] : 0)));
    const begin = first * Math.min(u, H / FULL_HEIGHT);
    const e = Math.min(u, (0.8 * H - begin) / (last - first));
    return [begin + (from - first) * e, begin + (to - first) * e];
  };
  const bumpAt = (p: On<"edge">): Shape => {
    const [from, to] = along(p);
    if (p.side === "top") return { rect: { x: x0 + from, y: y0 - b, w: to - from, h: b }, r: [round, round, 0, 0] };
    const rect = { x: p.side === "left" ? x0 - b : x0 + W, y: y0 + from, w: b, h: to - from };
    return { rect, r: p.side === "left" ? [round, 0, 0, round] : [0, round, round, 0] };
  };
  const shapeOf = (p: KeyPlace): Shape => {
    if (p.on === "beside") return disc ? wing(p) : besideCap(p);
    if (p.on === "nav") return disc ? arm(p) : capAt(1, top, 2);
    if (p.on === "pad") return cap(p);
    if (p.on === "edge") return bumpAt(p);
    throw new Error(`a key ${p.on === "display" ? "beside the display" : "on a keyboard"} is not a bar phone's`);
  };
  return {
    box: { x: 0, y: 0, w: W + 2 * b, h: H + b },
    body: { x: x0, y: y0, w: W, h: H },
    u,
    radius: { top: CORNER.body * u * c, bottom: CORNER.body * u * c },
    bump: b,
    glass,
    screen,
    pane,
    earpiece,
    mic,
    fold: null,
    nav,
    keypad,
    keys: placed.map(({ key, place }) => ({ key, place, shape: shapeOf(place) })),
  };
}

/** The body's outline as path data, its corners cubics a little fuller than a circle's quarter, so they run into the
 *  sides with no visible start. */
export function bodyPath(l: Pick<DrawnLayout, "body" | "radius">): string {
  const { x, y, w, h } = l.body;
  const t = Math.min(l.radius.top, w / 2, h / 2);
  const b = Math.min(l.radius.bottom, w / 2, h / 2);
  const k = 0.6;
  return [
    `M${n(x + t)} ${n(y)}H${n(x + w - t)}`,
    `C${n(x + w - t + t * k)} ${n(y)} ${n(x + w)} ${n(y + t - t * k)} ${n(x + w)} ${n(y + t)}`,
    `V${n(y + h - b)}`,
    `C${n(x + w)} ${n(y + h - b + b * k)} ${n(x + w - b + b * k)} ${n(y + h)} ${n(x + w - b)} ${n(y + h)}`,
    `H${n(x + b)}`,
    `C${n(x + b - b * k)} ${n(y + h)} ${n(x)} ${n(y + h - b + b * k)} ${n(x)} ${n(y + h - b)}`,
    `V${n(y + t)}`,
    `C${n(x)} ${n(y + t - t * k)} ${n(x + t - t * k)} ${n(y)} ${n(x + t)} ${n(y)}Z`,
  ].join("");
}

/** A number as path data writes it: two decimals at most. */
function n(v: number): string {
  return String(roundHundredths(v));
}

/** A shape as SVG path data — exactly the outline the pointer takes (`./scene.ts`'s `contains`). */
export function shapePath(s: Shape): string {
  if ("polygon" in s) return `M${s.polygon.map(([x, y]) => `${n(x)} ${n(y)}`).join("L")}Z`;
  if ("ellipse" in s) {
    const { x, y, w, h } = s.ellipse;
    const [rx, ry] = [w / 2, h / 2];
    return `M${n(x)} ${n(y + ry)}A${n(rx)} ${n(ry)} 0 1 0 ${n(x + w)} ${n(y + ry)}A${n(rx)} ${n(ry)} 0 1 0 ${n(x)} ${n(y + ry)}Z`;
  }
  const { x, y, w, h } = s.rect;
  const [tl, tr, br, bl] = s.r ?? [0, 0, 0, 0];
  return (
    `M${n(x + tl)} ${n(y)}H${n(x + w - tr)}` +
    (tr > 0 ? `A${n(tr)} ${n(tr)} 0 0 1 ${n(x + w)} ${n(y + tr)}` : "") +
    `V${n(y + h - br)}` +
    (br > 0 ? `A${n(br)} ${n(br)} 0 0 1 ${n(x + w - br)} ${n(y + h)}` : "") +
    `H${n(x + bl)}` +
    (bl > 0 ? `A${n(bl)} ${n(bl)} 0 0 1 ${n(x)} ${n(y + h - bl)}` : "") +
    `V${n(y + tl)}` +
    (tl > 0 ? `A${n(tl)} ${n(tl)} 0 0 1 ${n(x + tl)} ${n(y)}` : "") +
    "Z"
  );
}

/** A shape's bounding box. */
export function boundsOf(s: Shape): Box {
  if ("rect" in s) return s.rect;
  if ("ellipse" in s) return s.ellipse;
  const xs = s.polygon.map((p) => p[0]);
  const ys = s.polygon.map((p) => p[1]);
  const x = Math.min(...xs);
  const y = Math.min(...ys);
  return { x, y, w: Math.max(...xs) - x, h: Math.max(...ys) - y };
}
