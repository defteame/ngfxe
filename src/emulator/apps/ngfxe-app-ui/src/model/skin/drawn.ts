// SPDX-License-Identifier: MPL-2.0
// The Generic phone's geometry: a bar phone of its era drawn round its display, in CSS pixels of its item; every key
// one shape that is both drawn (`features/phone/face/DrawnPhone.tsx`) and hit (`./genericPresenter.ts`), so what is
// seen is what is pressed. Every measure is a share of the body's width (`u`), the body `SHARE` wider than the main
// display (at least `MIN_WIDTH`): a larger scale makes a larger phone, not a wider slab. The display is a larger share
// of the face than on real phones (about 0.6 of the 6220's width) so the screen stays large; the body is about 1.95
// times as tall as wide (real bars: 2.28 to 2.41). Corners are small (`CORNER`) times the theme's `corner`, kept within
// each shape's box. Keys by the face (`./layout.ts`'s `drawnKeys`).

import type { Box, Shape } from "./scene";
import type { DrawnKeys, Sides } from "./layout";
import { roundHundredths } from "../../shared/lib/round";

/** The body's width over the main display's (the display's share of the face, inverted). */
export const SHARE = 0.76;
/** The least body width, CSS pixels: a small scale still makes a phone a person can press. */
export const MIN_WIDTH = 200;

/** The corners, in `u`: the body's, the glass's, a cap's, a wing's outer and inner, a bump's (a share of its depth). */
export const CORNER = { body: 8, glass: 2, cap: 1.8, wingOuter: 1.8, wingInner: 1.2, bump: 0.4 } as const;

/** The least edge between a monochrome display's glass and its frame, in `u`. */
const PANE_EDGE = 0.7;

/** What a placed key is drawn as. */
type DrawnKind = "digit" | "soft" | "send" | "end" | "nav" | "select" | "side";

/** A navigation arm's direction. */
type Arm = "up" | "down" | "left" | "right";

/** A key placed on the drawn phone: its index in the face, its kind, its shape in the item (CSS pixels), and for an arm
 *  its direction, for a side key its edge. */
export interface DrawnKey {
  key: number;
  kind: DrawnKind;
  shape: Shape;
  arm?: Arm;
  edge?: "left" | "right" | "top";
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
  /** The earpiece's slot (its middle and size) and the microphone's hole. */
  earpiece: { cx: number; cy: number; w: number; h: number };
  mic: { cx: number; cy: number; r: number };
  /** The navigation key's disc (its middle, its radius, its centre's); null where the pose reaches no arm. */
  nav: { cx: number; cy: number; r: number; centre: number; select: boolean } | null;
  /** The keypad's block (for its light's glow); null where the pose reaches no digit. */
  keypad: Box | null;
  /** The keys placed, in the order of `drawnKeys`' places: the cluster, the keypad, the edges. */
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

/** The drawn phone laid out for the keys `k`, the main display `mainW` CSS pixels wide, the display shown `w × h` with
 *  `round` a monochrome one's glass round it (null: none shown); corners `corner` times `CORNER`. */
export function drawnLayout(
  k: DrawnKeys,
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
  const keys: DrawnKey[] = [];
  const put = (key: number | undefined, kind: DrawnKind, shape: Shape, more: Partial<DrawnKey> = {}) => {
    if (key !== undefined) keys.push({ key, kind, shape, ...more });
  };
  let y = glass.y + glass.h;
  // the cluster: the navigation key's disc, the soft keys above and the call keys below either side of it
  const arms = (["up", "down", "left", "right"] as const).filter((a) => k.nav[a] !== undefined);
  const cluster = arms.length > 0 || [k.select, k.lsk, k.rsk, k.send, k.end].some((x) => x !== undefined) ? 15 * u : 0;
  let nav: DrawnLayout["nav"] = null;
  if (cluster > 0) {
    const R = cluster;
    const cx = x0 + W / 2;
    const cy = y + 5 * u + R;
    const select = k.select !== undefined;
    const centre = select ? 6.6 * u : 4.6 * u;
    if (arms.length > 0 || select) nav = { cx, cy, r: R, centre, select };
    // a wing: between the body's side (6u in) and the disc's clearance, above or below the middle
    const clear = R + 2 * u;
    const half = 1.1 * u;
    const wing = (side: -1 | 1, upper: boolean): [number, number][] => {
      const top = upper ? cy - R : cy + half;
      const bottom = upper ? cy - half : cy + R;
      const outer = side < 0 ? x0 + 6 * u : x0 + W - 6 * u;
      const inner = (yy: number) => cx + side * Math.sqrt(Math.max(0, clear * clear - (yy - cy) * (yy - cy)));
      const angle = (yy: number) => Math.atan2(yy - cy, inner(yy) - cx);
      let a0 = angle(top);
      let a1 = angle(bottom);
      // the left side's angles straddle ±π: walk the short way round
      if (side < 0) {
        if (a0 < 0) a0 += 2 * Math.PI;
        if (a1 < 0) a1 += 2 * Math.PI;
      }
      const curve = arc(cx, cy, clear, a0, a1);
      // clockwise for the right side, so the outline is the same way round on both
      const pts: [number, number][] = [[outer, top], ...curve, [outer, bottom]];
      const corners = [0, 1, pts.length - 2, pts.length - 1];
      const rOut = CORNER.wingOuter * u * c;
      const rIn = CORNER.wingInner * u * c;
      const rounded = filleted(pts, corners, [rOut, rIn, rIn, rOut]);
      return rounded;
    };
    put(k.lsk, "soft", { polygon: wing(-1, true) });
    put(k.rsk, "soft", { polygon: wing(1, true) });
    put(k.send, "send", { polygon: wing(-1, false) });
    put(k.end, "end", { polygon: wing(1, false) });
    // the arms: a quarter of the ring each, round the disc's middle — its centre key, or a boss that is no key
    const inner = centre + 1.4 * u;
    const heading: Record<Arm, number> = { up: -90 * DEG, right: 0, down: 90 * DEG, left: 180 * DEG };
    for (const a of ["up", "right", "down", "left"] as const) {
      const h = heading[a];
      const shape = [...arc(cx, cy, R, h - 45 * DEG, h + 45 * DEG), ...arc(cx, cy, inner, h + 45 * DEG, h - 45 * DEG)];
      put(k.nav[a], "nav", { polygon: shape }, { arm: a });
    }
    put(k.select, "select", { ellipse: { x: cx - centre, y: cy - centre, w: 2 * centre, h: 2 * centre } });
    y = cy + R;
  }
  // the keypad: 3 × 4 caps, their corners small
  let keypad: Box | null = null;
  if (k.digits.some((d) => d !== undefined)) {
    const top = y + (cluster > 0 ? 4.6 : 5) * u;
    const left = x0 + 7 * u;
    const width = W - 14 * u;
    const gx = 2.8 * u;
    const gy = 2.4 * u;
    const rh = 10.6 * u;
    const cw = (width - 2 * gx) / 3;
    const r = Math.min(CORNER.cap * u * c, rh / 2, cw / 2);
    k.digits.forEach((key, i) => {
      put(key, "digit", {
        rect: { x: left + (i % 3) * (cw + gx), y: top + Math.floor(i / 3) * (rh + gy), w: cw, h: rh },
        r: [r, r, r, r],
      });
    });
    keypad = { x: left, y: top, w: width, h: 4 * rh + 3 * gy };
    y = top + keypad.h;
  }
  const H = y + (keypad ? 7 : 11) * u - y0;
  const mic = { cx: x0 + W / 2, cy: y0 + H - (keypad ? 3.4 : 5) * u, r: Math.max(1.5, 0.75 * u) };
  // the edge keys: bumps of the body (volume by the display, push-to-talk lower on the other side), within a short
  // body's height
  const b = bump;
  const round = Math.min(b * CORNER.bump * c, b);
  const volTop = Math.min(27 * u, 0.2 * H);
  const vol = Math.min(12 * u, 0.3 * H);
  put(
    k.volup,
    "side",
    { rect: { x: x0 - b, y: y0 + volTop, w: b, h: vol }, r: [round, 0, 0, round] },
    { edge: "left" },
  );
  put(
    k.voldown,
    "side",
    { rect: { x: x0 - b, y: y0 + volTop + vol, w: b, h: vol }, r: [round, 0, 0, round] },
    { edge: "left" },
  );
  put(
    k.ptt,
    "side",
    {
      rect: { x: x0 + W, y: y0 + Math.min(30 * u, 0.25 * H), w: b, h: Math.min(18 * u, 0.5 * H) },
      r: [0, round, round, 0],
    },
    { edge: "right" },
  );
  put(
    k.power,
    "side",
    { rect: { x: x0 + W / 2 - 8 * u, y: y0 - b, w: 16 * u, h: b }, r: [round, round, 0, 0] },
    { edge: "top" },
  );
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
    nav,
    keypad,
    keys,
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
