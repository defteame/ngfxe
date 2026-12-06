// SPDX-License-Identifier: MPL-2.0
// Where each mark of an outline stands and what a press takes: one list for the canvas and the tools, so what is drawn
// is what a press takes. `marksOf`: points (corner square, smooth circle, rounded corner square on its arc), handles
// near the selected points (a handle shorter than [`SHORT_HANDLE_PX`] on screen only when selected), a radius dot on a
// roundable corner's bisector, a fair curve's control points (`./runs.ts`), a box's corners. `hitOf`: within reach, by
// tiers (points, then handles and control points, then radius dots, then sides), the nearest of the first tier that has
// one.

import { add, len, mul, sub } from "../geom";
import { cubicAt, pieces, type Piece } from "../skin/ring";
import type { Outline, Pt } from "./document";
import { arcMiddle, bisectorOf, isNone, kindOf, readRing, roundable, type EditPoint } from "./ring-edit";
import { runsOf } from "./runs";

/** A mark of an outline: point `i`'s position, its `in` or `out` handle, its radius dot, the side leaving it, the
 *  control point over it, or a box's corner. */
export type Handle =
  | { readonly kind: "point"; readonly i: number }
  | { readonly kind: "in"; readonly i: number }
  | { readonly kind: "out"; readonly i: number }
  | { readonly kind: "radius"; readonly i: number }
  | { readonly kind: "side"; readonly i: number }
  | { readonly kind: "control"; readonly i: number }
  | { readonly kind: "corner"; readonly corner: "nw" | "ne" | "se" | "sw" };

export function sameHandle(a: Handle, b: Handle): boolean {
  if (a.kind !== b.kind) return false;
  if (a.kind === "corner" || b.kind === "corner")
    return a.kind === "corner" && b.kind === "corner" && a.corner === b.corner;
  return a.i === b.i;
}

/** A mark's id as the canvas writes it (`data-handle`): `point:3`, `in:3`, `out:3`, `radius:3`, `side:3`,
 *  `control:3`, `corner:nw`. */
export function handleId(h: Handle): string {
  return h.kind === "corner" ? `corner:${h.corner}` : `${h.kind}:${String(h.i)}`;
}

/** The point a handle belongs to (a box's corner: none). */
export function pointOf(h: Handle): number | undefined {
  return h.kind === "corner" ? undefined : h.i;
}

/** How far a radius dot stands into its corner's angle, screen pixels (room for its hover ring; further under a
 *  finger). */
export const RADIUS_DOT_PX = { mouse: 20, finger: 26 } as const;

/** A handle shorter than this on screen is not drawn unless selected: it would sit under its point. */
export const SHORT_HANDLE_PX = 3;

/** What a mark is drawn as: a point's square, rounded square or circle; a handle's disc; a radius dot; a control
 *  point; a box's corner. */
export type Glyph = "corner" | "rounded" | "smooth" | "handle" | "radius" | "control" | "box";

/** A mark: what it is, where it stands, how it is drawn, and the point its line is drawn from. */
export interface Mark {
  readonly handle: Handle;
  readonly at: Pt;
  readonly glyph: Glyph;
  readonly from?: Pt;
}

/** What the marks show besides an outline's points. */
export interface MarksOf {
  /** Screen pixels a picture pixel. */
  readonly zoom: number;
  /** The handles selected on this outline. */
  readonly selected: readonly Handle[];
  /** The handle the pointer is over, if any. */
  readonly hover?: Handle | null;
  /** Whether its fair curves' control polygons are shown. */
  readonly controls?: boolean;
  /** Whether the marks are drawn a finger's size (a radius dot stands further from its corner). */
  readonly finger?: boolean;
}

/** Where point `i`'s mark stands: at its position, or a rounded corner's on its arc's middle. */
export function markAt(points: readonly EditPoint[], i: number): Pt {
  return arcMiddle(points, i);
}

/** Where corner `i`'s radius dot stands at `zoom`: on its bisector, [`RADIUS_DOT_PX`] screen pixels in (`finger`:
 *  further); none where it may not be rounded. */
export function radiusDotAt(points: readonly EditPoint[], i: number, zoom: number, finger = false): Pt | undefined {
  if (!roundable(points, i)) return undefined;
  const way = bisectorOf(points, i);
  if (way === undefined) return undefined;
  const px = finger ? RADIUS_DOT_PX.finger : RADIUS_DOT_PX.mouse;
  return add(markAt(points, i), mul(way, px / Math.max(zoom, 1e-6)));
}

/** The glyph of a point. */
function glyphOf(p: EditPoint): Glyph {
  const k = kindOf(p);
  return k === "curve" ? "corner" : k;
}

/** A box's four corners, from its top left round. */
function boxMarks([x, y, w, h]: readonly [number, number, number, number]): Mark[] {
  const at = (corner: "nw" | "ne" | "se" | "sw", p: Pt): Mark => ({
    handle: { kind: "corner", corner },
    at: p,
    glyph: "box",
  });
  return [at("nw", [x, y]), at("ne", [x + w, y]), at("se", [x + w, y + h]), at("sw", [x, y + h])];
}

/** An outline's marks: its points, then the handles shown, the radius dots shown and its control
 *  points. */
export function marksOf(o: Outline, show: MarksOf): Mark[] {
  if (o.kind === "box") return boxMarks(o.box);
  const points = readRing(o.ring);
  const n = points.length;
  const z = Math.max(show.zoom, 1e-6);
  const selected = show.selected;
  const chosen = new Set(selected.map(pointOf).filter((i): i is number => i !== undefined));
  const isSelected = (h: Handle) => selected.some((s) => sameHandle(s, h));
  const out: Mark[] = points.map((p, i) => ({
    handle: { kind: "point", i },
    at: markAt(points, i),
    glyph: glyphOf(p),
  }));
  // handles: on the points selected and their neighbours
  const near = new Set<number>();
  for (const i of chosen) for (const j of [i - 1, i, i + 1]) near.add(((j % n) + n) % n);
  for (const i of [...near].sort((a, b) => a - b)) {
    const p = points[i];
    if (p === undefined) continue;
    for (const which of ["in", "out"] as const) {
      const h = p[which];
      const handle: Handle = { kind: which, i };
      if (isNone(h) || (len(h) * z < SHORT_HANDLE_PX && !isSelected(handle))) continue;
      out.push({ handle, at: add(p.at, h), glyph: "handle", from: p.at });
    }
  }
  // radius dots: on the corner selected or hovered
  const dots = new Set(chosen);
  const hovered = show.hover === undefined || show.hover === null ? undefined : pointOf(show.hover);
  if (hovered !== undefined && (show.hover?.kind === "point" || show.hover?.kind === "radius")) dots.add(hovered);
  for (const i of [...dots].sort((a, b) => a - b)) {
    const p = points[i];
    if (p === undefined || !isNone(p.in) || !isNone(p.out)) continue;
    const at = radiusDotAt(points, i, z, show.finger === true);
    if (at !== undefined) out.push({ handle: { kind: "radius", i }, at, glyph: "radius", from: markAt(points, i) });
  }
  // fair curves' control points
  if (show.controls === true) {
    for (const run of runsOf(o.ring)) {
      const m = run.controls.length;
      const base = run.closed ? run.first : run.first - 1;
      run.controls.forEach((c, k) => {
        const movable = run.closed || (k > 0 && k < m - 1);
        const prev = k > 0 ? run.controls[k - 1] : run.closed ? run.controls[m - 1] : undefined;
        if (!movable) return;
        const i = (((base + k) % n) + n) % n;
        out.push({
          handle: { kind: "control", i },
          at: c,
          glyph: "control",
          ...(prev === undefined ? {} : { from: prev }),
        });
      });
    }
  }
  return out;
}

/** What a press takes: a mark, a side (`t` along its drawn line or its parameter), or a rounded corner's arc. */
export type Hit =
  | { readonly kind: "mark"; readonly mark: Mark }
  | { readonly kind: "side"; readonly side: number; readonly t: number; readonly at: Pt }
  | { readonly kind: "arc"; readonly point: number; readonly t: number; readonly at: Pt };

/** The tier of a mark's glyph: points first, then handles and control points, then radius dots. */
function tierOf(g: Glyph): number {
  switch (g) {
    case "corner":
    case "rounded":
    case "smooth":
    case "box":
      return 0;
    case "handle":
    case "control":
      return 1;
    case "radius":
      return 2;
  }
}

/** The nearest point of the segment a–b to `p`, and how far along it. */
function onSegment(p: Pt, a: Pt, b: Pt): { readonly at: Pt; readonly s: number } {
  const d = sub(b, a);
  const l = d[0] * d[0] + d[1] * d[1];
  const s = l === 0 ? 0 : Math.max(0, Math.min(1, ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l));
  return { at: add(a, mul(d, s)), s };
}

/** How many steps a cubic is searched in: enough that a step is a few screen pixels at most. */
const SEARCH_STEPS = 64;

/** The nearest spot of a piece of the drawing to `p`: where, and its parameter (a line's: how far along it). */
function nearestOn(piece: Piece, p: Pt): { readonly at: Pt; readonly t: number } {
  if (piece.kind === "line") {
    const q = onSegment(p, piece.a, piece.b);
    return { at: q.at, t: q.s };
  }
  let best = { at: piece.p[0] as Pt, t: 0, d: Infinity };
  let prev: Pt = cubicAt(piece.p, 0);
  for (let k = 1; k <= SEARCH_STEPS; k++) {
    const next: Pt = cubicAt(piece.p, k / SEARCH_STEPS);
    const q = onSegment(p, prev, next);
    const d = len(sub(q.at, p));
    if (d < best.d) best = { at: q.at, t: (k - 1 + q.s) / SEARCH_STEPS, d };
    prev = next;
  }
  return { at: cubicAt(piece.p, best.t), t: best.t };
}

/** How near a mark's middle a press lands right on it, screen pixels: taken then whatever its tier. */
export const ON_MARK_PX = 5;

/** What a press at `p` takes within `reach`; a mark landed right on (within `on`) wins whatever its tier, so a tap
 *  on a radius dot is the dot's, not its corner's. */
export function hitOf(o: Outline, marks: readonly Mark[], p: Pt, reach: number, on = 0): Hit | undefined {
  let right: { readonly mark: Mark; readonly d: number } | undefined;
  for (const mark of marks) {
    const d = len(sub(mark.at, p));
    if (d <= on && (right === undefined || d < right.d)) right = { mark, d };
  }
  if (right !== undefined) return { kind: "mark", mark: right.mark };
  let found: { readonly mark: Mark; readonly tier: number; readonly d: number } | undefined;
  for (const mark of marks) {
    const d = len(sub(mark.at, p));
    if (d > reach) continue;
    const tier = tierOf(mark.glyph);
    if (found === undefined || tier < found.tier || (tier === found.tier && d < found.d)) found = { mark, tier, d };
  }
  if (found !== undefined) return { kind: "mark", mark: found.mark };
  if (o.kind === "box") return undefined;
  let side: { readonly hit: Hit; readonly d: number } | undefined;
  for (const piece of pieces(o.ring)) {
    const q = nearestOn(piece, p);
    const d = len(sub(q.at, p));
    if (d > reach || (side !== undefined && d >= side.d)) continue;
    const hit: Hit =
      piece.kind === "corner"
        ? { kind: "arc", point: piece.point, t: q.t, at: q.at }
        : { kind: "side", side: piece.side, t: q.t, at: q.at };
    side = { hit, d };
  }
  return side?.hit;
}
