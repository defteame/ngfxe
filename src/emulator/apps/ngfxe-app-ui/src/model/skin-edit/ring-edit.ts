// SPDX-License-Identifier: MPL-2.0
// What each skin editor gesture writes into an `ngfxe.skin/5` outline: a ring of corners `[x, y]`, rounded corners `[x,
// y, r]` (both sides straight) and curve points `{at, in?, out?, smooth?}` (handles as offsets from `at`), in picture
// pixels. Every gesture is closed form (+ − × ÷ √, nothing iterated or fitted); the tools find where a press is and
// hand it here, and get back the edited ring and where its points went (`Edited`), or a refusal in words.
//
// - **Points** are read into position, handles, radius and `smooth` (`readPoint`) and written back canonically
//   (`writePoint`): hundredths, halves away from zero, empty handles and radii left out.
// - **The smooth rule** (`smoothRule`): handles along the tangent of the circle through a point and its neighbours,
//   each two thirds of its side over one plus how far the side already runs along the tangent; points on a circle give
//   that circle.
// - **A rounded corner** (`reachOf`) reaches t = r·|u × v| / (1 + u·v) along each side, its handles h = (4/3)·r·√((1 −
//   u·v)/2) / (1 + √((1 + u·v)/2)) long. An edit that would curve its side first writes it as its tangent points P −
//   t·u and P + t·v with handles h·u and −h·v (`unrounded`).
// - **Smooth points stay in line** (`smoothBreak`, `inLineAgain`): a gesture that turns a smooth point's tangents
//   further apart puts them back (the changed handle leads, the other turns keeping its length; both changed, each
//   turns to their middle). Only a kind change (Curve, or a corner) parts them.

import type { Skin5Point } from "@ngfxe/core";

import { add, cross, dist, dot, len, mul, sub, type Pt } from "../geom";
import type { RingPoint } from "../skin/ring";
import { MAX_POINTS } from "./document";

export type { Pt };

/** A point of an outline as a gesture works on it: its position; its handles, offsets from it (`[0, 0]`
 *  none); its radius (0: none; only a corner's); and whether the editor keeps its handles in line. */
export interface EditPoint {
  readonly at: Pt;
  readonly in: Pt;
  readonly out: Pt;
  readonly r: number;
  readonly smooth: boolean;
}

export const NO_HANDLE: Pt = [0, 0];

/** `a` made a unit's length; `[0, 0]` stays itself. */
export const unit = (a: Pt): Pt => {
  const n = len(a);
  return n > 0 ? [a[0] / n, a[1] / n] : NO_HANDLE;
};
export const isNone = (h: Pt): boolean => h[0] === 0 && h[1] === 0;

// ---- numbers ----

/** A number in pixels rounded to whole hundredths (halves away from zero), as a reader rounds it: `−0` is `0`. */
export function hundredth(x: number): number {
  const n = Math.floor(Math.abs(x) * 100 + 0.5);
  return n === 0 ? 0 : (x < 0 ? -n : n) / 100;
}

/** A position or a handle rounded to hundredths. */
export const hundredth2 = (p: Pt): Pt => [hundredth(p[0]), hundredth(p[1])];

/** A radius reduced to fit, rounded toward zero to hundredths (the format's rule for a radius a writer reduced). */
export function radiusDown(r: number): number {
  return r > 0 ? Math.floor(r * 100 + 1e-9) / 100 : 0;
}

// ---- points read and written ----

/** A point as the file writes it, read: either spelling. */
export function readPoint(p: RingPoint): EditPoint {
  if (isCurvePoint(p))
    return { at: p.at, in: p.in ?? NO_HANDLE, out: p.out ?? NO_HANDLE, r: 0, smooth: p.smooth === true };
  const r = p.length === 3 ? p[2] : 0;
  return { at: [p[0], p[1]], in: NO_HANDLE, out: NO_HANDLE, r: r > 0 ? r : 0, smooth: false };
}

/** A curve point as the file writes it, `{at, in?, out?, smooth?}`. */
type CurvePoint = Exclude<RingPoint, readonly number[]>;

/** Whether a point is written as a curve point (an object; an array has an `at` of its own). */
function isCurvePoint(p: RingPoint): p is CurvePoint {
  return !Array.isArray(p);
}

/** A point written in the file's canonical spelling, each number to hundredths. A radius rounded to 0 is
 *  none; a rounded corner has no handles. */
export function writePoint(p: EditPoint): Skin5Point {
  const [x, y] = hundredth2(p.at);
  const r = hundredth(p.r);
  if (r > 0) return [x, y, r];
  const hin = hundredth2(p.in);
  const hout = hundredth2(p.out);
  if (isNone(hin) && isNone(hout)) return [x, y];
  return {
    at: [x, y],
    ...(isNone(hin) ? {} : { in: [hin[0], hin[1]] }),
    ...(isNone(hout) ? {} : { out: [hout[0], hout[1]] }),
    ...(p.smooth ? { smooth: true } : {}),
  };
}

export const readRing = (ring: readonly RingPoint[]): EditPoint[] => ring.map(readPoint);

/** A ring written (`writePoint` each). */
export const writeRing = (points: readonly EditPoint[]): Skin5Point[] => points.map(writePoint);

export const cornerAt = (at: Pt): EditPoint => ({ at, in: NO_HANDLE, out: NO_HANDLE, r: 0, smooth: false });

/** What a point is, as its mark and the Properties name it: a corner, a rounded corner, a smooth point, or a curve
 *  point whose handles are free. A curve point of no handle reads as a corner. */
export type PointKind = "corner" | "rounded" | "smooth" | "curve";

export function kindOf(p: EditPoint): PointKind {
  if (p.r > 0) return "rounded";
  if (isNone(p.in) && isNone(p.out)) return "corner";
  return p.smooth ? "smooth" : "curve";
}

// ---- a ring's neighbours and sides ----

/** The index after `i` in a ring of `n` points, the last's the first. */
export const nextOf = (n: number, i: number): number => (i + 1) % n;

/** The index before `i` in a ring of `n` points, the first's the last. */
export const prevOf = (n: number, i: number): number => (i - 1 + n) % n;

/** Point `i` of a ring, taken round (`i` modulo its length). */
export function pointAt(points: readonly EditPoint[], i: number): EditPoint {
  const n = points.length;
  const p = points[((i % n) + n) % n];
  if (p === undefined) throw new Error(`a ring of ${String(n)} points has no point ${String(i)}`);
  return p;
}

/** Whether the side leaving point `i` is a curve: its start has `out` or its end has `in`. */
export function isCurveSide(points: readonly EditPoint[], i: number): boolean {
  const a = pointAt(points, i);
  const b = pointAt(points, i + 1);
  return !isNone(a.out) || !isNone(b.in);
}

/** The side leaving point `i` as a cubic's four control points: A, A + H⁺(A), B + H⁻(B), B (a straight side's
 *  handles at its ends: a line). */
export function sideCubic(points: readonly EditPoint[], i: number): readonly [Pt, Pt, Pt, Pt] {
  const a = pointAt(points, i);
  const b = pointAt(points, i + 1);
  return [a.at, add(a.at, a.out), add(b.at, b.in), b.at];
}

/** A cubic's point at `t`, its Bernstein form. */
export function cubicPoint(c: readonly [Pt, Pt, Pt, Pt], t: number): Pt {
  const u = 1 - t;
  const [a, b, cc, d] = [u * u * u, 3 * u * u * t, 3 * u * t * t, t * t * t];
  return [
    a * c[0][0] + b * c[1][0] + cc * c[2][0] + d * c[3][0],
    a * c[0][1] + b * c[1][1] + cc * c[2][1] + d * c[3][1],
  ];
}

// ---- the smooth rule ----

/** The smooth rule's handles for `p` between `a` and `c`: a = |P − A|, c = |C − P|, u and w the sides' directions,
 *  the tangent t = unit(c·u + a·w); out-handle t·(2/3)·c / (1 + max(t·w, 0)), in-handle −t·(2/3)·a / (1 + max(t·u,
 *  0)). None where a neighbour is on the point or the sides fold straight back. */
export function smoothRule(a: Pt, p: Pt, c: Pt): { readonly in: Pt; readonly out: Pt } | undefined {
  const la = dist(p, a);
  const lc = dist(c, p);
  if (la === 0 || lc === 0) return undefined;
  const u = mul(sub(p, a), 1 / la);
  const w = mul(sub(c, p), 1 / lc);
  const t = unit(add(mul(u, lc), mul(w, la)));
  if (isNone(t)) return undefined;
  const out = mul(t, ((2 / 3) * lc) / (1 + Math.max(dot(t, w), 0)));
  const hin = mul(t, -((2 / 3) * la) / (1 + Math.max(dot(t, u), 0)));
  return { in: hin, out };
}

// ---- rounded corners ----

/** A rounded corner as drawn: its reach t along each side, its handles' length h, and its sides' unit
 *  directions, u arriving and v leaving. */
export interface Reach {
  readonly t: number;
  readonly h: number;
  readonly u: Pt;
  readonly v: Pt;
}

/** Whether the corner at `p`, between `a` before it and `b` after it, turns: its sides are not parallel, tested on the
 *  hundredths the file holds, exactly. */
export function turns(a: Pt, p: Pt, b: Pt): boolean {
  const h = (x: number) => Math.round(x * 100);
  const u = [h(p[0]) - h(a[0]), h(p[1]) - h(a[1])] as const;
  const v = [h(b[0]) - h(p[0]), h(b[1]) - h(p[1])] as const;
  return u[0] * v[1] - u[1] * v[0] !== 0;
}

/** The reach and handles of a corner of radius `r` at `p` between `a` and `b`; none where it does not
 *  turn. */
export function reachOf(a: Pt, p: Pt, b: Pt, r: number): Reach | undefined {
  if (!turns(a, p, b)) return undefined;
  const u = unit(sub(p, a));
  const v = unit(sub(b, p));
  const c = dot(u, v);
  const s = Math.abs(cross(u, v));
  const t = (r * s) / (1 + c);
  const h = ((4 / 3) * r * Math.sqrt((1 - c) / 2)) / (1 + Math.sqrt((1 + c) / 2));
  return Number.isFinite(t) && Number.isFinite(h) ? { t, h, u, v } : undefined;
}

/** Whether point `i` may be rounded: it has no handle, and its two sides are straight (the point before it has no
 *  `out`, the point after it no `in`). */
export function roundable(points: readonly EditPoint[], i: number): boolean {
  const p = pointAt(points, i);
  return isNone(p.in) && isNone(p.out) && isNone(pointAt(points, i - 1).out) && isNone(pointAt(points, i + 1).in);
}

/** Point `i`'s rounding as drawn: none unless it is rounded, its sides straight, and it turns. */
export function drawnReach(points: readonly EditPoint[], i: number): Reach | undefined {
  const p = pointAt(points, i);
  if (p.r <= 0 || !roundable(points, i)) return undefined;
  return reachOf(pointAt(points, i - 1).at, p.at, pointAt(points, i + 1).at, p.r);
}

/** How far the rounding at point `i` reaches along a side if it were drawn (0 for a point not rounded). */
function reachAlong(points: readonly EditPoint[], i: number): number {
  return drawnReach(points, i)?.t ?? 0;
}

/** The largest radius point `i` may take: on each side its reach plus the other end's fits the side's length;
 *  rounded toward zero to hundredths. None where it may take none (handles, a curved side, or no turn); `loose`
 *  takes the sides as straight lines to the neighbours. */
export function radiusCap(points: readonly EditPoint[], i: number, loose = false): number | undefined {
  if (!loose && !roundable(points, i)) return undefined;
  const p = pointAt(points, i);
  const a = pointAt(points, i - 1);
  const b = pointAt(points, i + 1);
  const unitReach = reachOf(a.at, p.at, b.at, 1);
  if (unitReach === undefined || unitReach.t <= 0) return undefined;
  const before = dist(p.at, a.at) - reachAlong(points, i - 1);
  const after = dist(b.at, p.at) - reachAlong(points, i + 1);
  return radiusDown(Math.max(0, Math.min(before, after) / unitReach.t));
}

/** Where each point of a ring went in an edit: its new index, −1 where it was taken out. */
export type IndexMap = readonly number[];

/** An edit's result: the ring, where each point of the ring before it went, the points it added (by
 *  their new indices), and the rounded corners it wrote as their tangent points (by their indices before it). */
export interface Edited {
  readonly points: readonly EditPoint[];
  readonly map: IndexMap;
  readonly added: readonly number[];
  readonly unrounded: readonly number[];
}

/** A gesture refused, and why in words (the hint line's and the live region's). */
export interface Refused {
  readonly refused: string;
}

export type EditOut = Edited | Refused;

/** No change: every point where it was. */
export function unchanged(points: readonly EditPoint[]): Edited {
  return { points, map: points.map((_, i) => i), added: [], unrounded: [] };
}

export const isRefused = (e: EditOut): e is Refused => "refused" in e;

/** Point `i`'s rounding written as its two tangent points P − t·u (its `out` h·u) and P + t·v (its `in` −h·v), the
 *  same drawing; a rounded point not drawn rounded (beside a curve already, or not turning) just loses
 *  its radius. */
function unroundOne(points: readonly EditPoint[], i: number, force = false): Edited {
  const n = points.length;
  const p = pointAt(points, i);
  const reach =
    force && p.r > 0 ? reachOf(pointAt(points, i - 1).at, p.at, pointAt(points, i + 1).at, p.r) : drawnReach(points, i);
  if (reach === undefined) {
    const out = points.slice();
    out[i] = { ...p, r: 0 };
    return { points: out, map: points.map((_, k) => k), added: [], unrounded: [i] };
  }
  const first: EditPoint = {
    at: sub(p.at, mul(reach.u, reach.t)),
    in: NO_HANDLE,
    out: mul(reach.u, reach.h),
    r: 0,
    smooth: false,
  };
  const second: EditPoint = {
    at: add(p.at, mul(reach.v, reach.t)),
    in: mul(reach.v, -reach.h),
    out: NO_HANDLE,
    r: 0,
    smooth: false,
  };
  const out = [...points.slice(0, i), first, second, ...points.slice(i + 1)];
  const map = Array.from({ length: n }, (_, k) => (k <= i ? k : k + 1));
  return { points: out, map, added: [i + 1], unrounded: [i] };
}

/** Two edits one after the other: the second's map applied to the first's. */
export function andThen(a: Edited, b: Edited): Edited {
  const through = (k: number) => (k < 0 ? -1 : (b.map[k] ?? -1));
  return {
    points: b.points,
    map: a.map.map(through),
    added: [...a.added.map(through).filter((k) => k >= 0), ...b.added],
    unrounded: [...a.unrounded, ...b.unrounded.map((k) => a.map.indexOf(k)).filter((k) => k >= 0)],
  };
}

/** The rounded corners among `indices` written as tangent points, last first so indices hold. With `force`, a corner
 *  beside a curve is written as its rounding between straight sides (the Pen's, where a new corner's radius meets a
 *  smooth point). */
export function unrounded(points: readonly EditPoint[], indices: readonly number[], force = false): Edited {
  const n = points.length;
  const todo = [...new Set(indices.map((i) => ((i % n) + n) % n))]
    .filter((i) => pointAt(points, i).r > 0)
    .sort((a, b) => b - a);
  let done = unchanged(points);
  for (const i of todo) done = andThen(done, unroundOne(done.points, done.map[i] ?? i, force));
  return { ...done, unrounded: [...done.unrounded].sort((a, b) => a - b) };
}

// ---- the gestures ----

/** The fewest points an outline keeps. */
export const MIN_POINTS = 3;

/** Point `i` replaced by `p`. */
function replaced(points: readonly EditPoint[], i: number, p: EditPoint): EditPoint[] {
  const out = points.slice();
  out[((i % out.length) + out.length) % out.length] = p;
  return out;
}

/** **Drag a point**: its `at` to `to`. Its handles come with it, being offsets; a rounded neighbour's trim follows in
 *  the drawing. */
export function movePoint(points: readonly EditPoint[], i: number, to: Pt): Edited {
  return { ...unchanged(points), points: replaced(points, i, { ...pointAt(points, i), at: to }) };
}

/** Every point of `indices` moved by `d` (a nudge, a drag of several points). */
export function movePoints(points: readonly EditPoint[], indices: readonly number[], d: Pt): Edited {
  const n = points.length;
  const moved = new Set(indices.map((i) => ((i % n) + n) % n));
  return { ...unchanged(points), points: points.map((p, k) => (moved.has(k) ? { ...p, at: add(p.at, d) } : p)) };
}

/** Which handle of a point: the one into it, or the one out of it. */
export type Which = "in" | "out";

/** A handle constrained to 15° steps (Shift), its length kept. */
export function fifteen(h: Pt): Pt {
  const l = len(h);
  if (l === 0) return h;
  const step = Math.PI / 12;
  const a = Math.round(Math.atan2(h[1], h[0]) / step) * step;
  return [l * Math.cos(a), l * Math.sin(a)];
}

/** **Drag a handle**: point `i`'s handle `which` to `tip` (Shift: 15° steps). On a smooth point the other handle
 *  turns to stay in line, keeping its length; a single handle stays along the other side's drawn tangent. */
export function moveHandle(points: readonly EditPoint[], i: number, which: Which, tip: Pt, shift = false): Edited {
  const p = pointAt(points, i);
  let h = sub(tip, p.at);
  if (shift) h = fifteen(h);
  const other: Which = which === "in" ? "out" : "in";
  if (p.smooth) {
    const o = p[other];
    if (!isNone(o)) {
      const way = unit(h);
      const next = isNone(way) ? o : mul(way, -len(o));
      return { ...unchanged(points), points: replaced(points, i, { ...p, [which]: h, [other]: next }) };
    }
    // no other handle: along the other side's drawn tangent, never back over the point
    const way = which === "out" ? arrivingWay(points, i) : mul(leavingWay(points, i), -1);
    if (!isNone(way)) h = mul(way, Math.max(0, dot(h, way)));
  }
  return { ...unchanged(points), points: replaced(points, i, { ...p, [which]: h }) };
}

/** The way the curve arrives at point `i`, a unit: back along `in`; with none, from the previous side's control
 *  point, or along a straight side. None where it arrives from the point itself. */
export function arrivingWay(points: readonly EditPoint[], i: number): Pt {
  const p = pointAt(points, i);
  if (!isNone(p.in)) return unit(mul(p.in, -1));
  const b = pointAt(points, i - 1);
  return unit(sub(p.at, add(b.at, b.out)));
}

/** The way the curve leaves point `i`, a unit: along `out`; with none, toward the next side's control point, or
 *  along a straight side. */
export function leavingWay(points: readonly EditPoint[], i: number): Pt {
  const p = pointAt(points, i);
  if (!isNone(p.out)) return unit(p.out);
  const a = pointAt(points, i + 1);
  return unit(sub(add(a.at, a.in), p.at));
}

/** How far apart a smooth point's two drawn tangents stand, radians (0: in line): none where the point is
 *  not smooth, has no handle, or a tangent is none. */
export function smoothBreak(points: readonly EditPoint[], i: number): number | undefined {
  const p = pointAt(points, i);
  if (!p.smooth || (isNone(p.in) && isNone(p.out))) return undefined;
  const [u, v] = [arrivingWay(points, i), leavingWay(points, i)];
  if (isNone(u) || isNone(v)) return undefined;
  return Math.atan2(Math.abs(cross(u, v)), dot(u, v));
}

/** How much further out of line a gesture may leave a smooth point before it is put back, radians (the arithmetic's own
 *  noise, never a person's). */
const BREAK_EPS = 1e-6;

/** Point `i` put back in line: the handle that changed from `was` leads and the other turns to it keeping its
 *  length; both changed, each turns to their middle; a single handle along the other side's tangent. */
function putInLine(points: readonly EditPoint[], i: number, was: EditPoint | undefined): EditPoint {
  const p = pointAt(points, i);
  const same = (a: Pt, b: Pt) => a[0] === b[0] && a[1] === b[1];
  if (!isNone(p.in) && !isNone(p.out)) {
    const outLeads = was !== undefined && !same(p.out, was.out) && same(p.in, was.in);
    const inLeads = was !== undefined && !same(p.in, was.in) && same(p.out, was.out);
    const way = outLeads ? unit(p.out) : inLeads ? unit(mul(p.in, -1)) : unit(sub(unit(p.out), unit(p.in)));
    if (isNone(way)) return p;
    return { ...p, in: mul(way, -len(p.in)), out: mul(way, len(p.out)) };
  }
  if (!isNone(p.out)) {
    const way = arrivingWay(points, i);
    return isNone(way) ? p : { ...p, out: mul(way, Math.max(0, dot(p.out, way))) };
  }
  const way = leavingWay(points, i);
  return isNone(way) ? p : { ...p, in: mul(way, -Math.max(0, dot(p.in, mul(way, -1)))) };
}

/** A gesture's result with its smooth points kept in line: each one turned further out of line than in `before` is
 *  put back (an added point is in line already); a single-handle point may turn its neighbour's side, so they are
 *  looked at again, a few rounds at most. */
export function inLineAgain(before: readonly EditPoint[], e: Edited): Edited {
  const from: (number | undefined)[] = e.points.map(() => undefined);
  e.map.forEach((k, j) => {
    if (k >= 0 && k < from.length) from[k] = j;
  });
  let points = e.points;
  for (let round = 0; round < 3; round++) {
    let moved = false;
    const next = points.slice();
    for (let k = 0; k < points.length; k++) {
      const now = smoothBreak(points, k);
      if (now === undefined || now <= BREAK_EPS) continue;
      const j = from[k];
      const then = j === undefined ? undefined : smoothBreak(before, j);
      if (j === undefined || (then !== undefined && now <= then + BREAK_EPS)) continue;
      next[k] = putInLine(points, k, before[j]);
      moved = true;
    }
    if (!moved) break;
    points = next;
  }
  return points === e.points ? e : { ...e, points };
}

/** The weight a bend gives the second handle at `t` (Inkscape's): none near the start, all near the end. */
export function bendWeight(t: number): number {
  if (t <= 1 / 6) return 0;
  if (t <= 0.5) return ((6 * t - 1) / 2) ** 3 / 2;
  if (t <= 5 / 6) return (1 - ((6 * (1 - t) - 1) / 2) ** 3) / 2 + 0.5;
  return 1;
}

/** The side leaving point `i` made ready to curve: its rounded ends written as their tangent points;
 *  the side's start and end as they are then. */
function curveReady(points: readonly EditPoint[], i: number): { readonly e: Edited; readonly from: number } {
  const n = points.length;
  const e = unrounded(points, [i, nextOf(n, i)]);
  // a start drawn rounded is two points now: the side leaves the second
  const from = (e.map[i] ?? i) + (drawnReach(points, i) === undefined ? 0 : 1);
  return { e, from: from % e.points.length };
}

/** **Drag a side**: the side leaving `side`, grabbed at `t`, bent so the grabbed spot follows the pointer: a
 *  straight side first gets handles at its thirds and its rounded ends become tangent points; the two handles move
 *  by the bend's weights (the first alone for t ≤ 1/6, the second for t ≥ 5/6, smoothly between). A smooth end keeps
 *  its other handle in line. */
export function bendSide(points: readonly EditPoint[], side: number, t: number, to: Pt): Edited {
  const ready = isCurveSide(points, side) ? { e: unchanged(points), from: side } : curveReady(points, side);
  const work = ready.e.points;
  const i = ready.from;
  const a0 = pointAt(work, i);
  const b0 = pointAt(work, i + 1);
  // a straight side's handles at its thirds: the same line
  const thirds = isNone(a0.out) && isNone(b0.in);
  const a = thirds ? { ...a0, out: mul(sub(b0.at, a0.at), 1 / 3) } : a0;
  const b = thirds ? { ...b0, in: mul(sub(a0.at, b0.at), 1 / 3) } : b0;
  const c: readonly [Pt, Pt, Pt, Pt] = [a.at, add(a.at, a.out), add(b.at, b.in), b.at];
  const tt = Math.min(1 - 1e-3, Math.max(1e-3, t));
  const d = sub(to, cubicPoint(c, tt));
  const w = bendWeight(tt);
  const out = add(a.out, mul(d, (1 - w) / (3 * tt * (1 - tt) ** 2)));
  const hin = add(b.in, mul(d, w / (3 * tt * tt * (1 - tt))));
  const inLine = (p: EditPoint, h: Pt, other: Which): Pt => {
    const o = p[other];
    return p.smooth && !isNone(o) && !isNone(unit(h)) ? mul(unit(h), -len(o)) : o;
  };
  const a1: EditPoint = { ...a, out, in: inLine(a, out, "in") };
  const b1: EditPoint = { ...b, in: hin, out: inLine(b, hin, "out") };
  const n = work.length;
  let next = replaced(work, i, a1);
  next = replaced(next, nextOf(n, i), b1);
  return { ...ready.e, points: next };
}

/** **Shift+L**: the side leaving point `side` straight again, its two handles dropped. */
export function straightenSide(points: readonly EditPoint[], side: number): Edited {
  const n = points.length;
  const a = pointAt(points, side);
  const b = pointAt(points, side + 1);
  let next = replaced(points, side, { ...a, out: NO_HANDLE, smooth: a.smooth && !isNone(a.in) });
  next = replaced(next, nextOf(n, side), { ...b, in: NO_HANDLE, smooth: b.smooth && !isNone(b.out) });
  return { ...unchanged(points), points: next };
}

/** Why a radius is refused on a point (the hint line's words). */
export const RADIUS_NEEDS = "A radius needs two straight sides";
export const RADIUS_TURN = "A straight corner takes no radius";

/** **Drag ◎, `[` `]`**: point `i` given the radius `r`, capped at what its two sides allow and rounded toward zero; at
 *  0 a corner. Refused on a point with handles or a curve beside it, and on a corner that does not turn. */
export function setRadius(points: readonly EditPoint[], i: number, r: number): EditOut {
  if (!roundable(points, i)) return { refused: RADIUS_NEEDS };
  const cap = radiusCap(points, i);
  if (cap === undefined) return { refused: RADIUS_TURN };
  const p = pointAt(points, i);
  const next = radiusDown(Math.min(Math.max(0, r), cap));
  return { ...unchanged(points), points: replaced(points, i, { ...p, r: next, smooth: false }) };
}

/** How far the radius goes for a pixel the radius dot is dragged along the corner's bisector, so that the arc's middle
 *  follows the pointer: sin(α/2) / (1 − sin(α/2)) for an inner angle α (at most 20). None where it does not turn. */
export function radiusPerPixel(points: readonly EditPoint[], i: number): number | undefined {
  const p = pointAt(points, i);
  const a = pointAt(points, i - 1).at;
  const b = pointAt(points, i + 1).at;
  if (!turns(a, p.at, b)) return undefined;
  const c = dot(unit(sub(p.at, a)), unit(sub(b, p.at)));
  const s = Math.sqrt((1 + c) / 2);
  return Math.min(20, s / Math.max(1e-6, 1 - s));
}

/** The unit direction from a corner into its angle, along its bisector (the side the rounding cuts): none where it
 *  does not turn. */
export function bisectorOf(points: readonly EditPoint[], i: number): Pt | undefined {
  const p = pointAt(points, i);
  const a = pointAt(points, i - 1).at;
  const b = pointAt(points, i + 1).at;
  if (!turns(a, p.at, b)) return undefined;
  const way = unit(sub(unit(sub(b, p.at)), unit(sub(p.at, a))));
  return isNone(way) ? undefined : way;
}

/** Where the rounding of point `i` passes its bisector, the arc's middle (its corner's mark): the point itself where
 *  it is not drawn rounded. */
export function arcMiddle(points: readonly EditPoint[], i: number): Pt {
  const p = pointAt(points, i);
  const reach = drawnReach(points, i);
  if (reach === undefined) return p.at;
  const k = reach.t - reach.h;
  const c: readonly [Pt, Pt, Pt, Pt] = [
    sub(p.at, mul(reach.u, reach.t)),
    sub(p.at, mul(reach.u, k)),
    add(p.at, mul(reach.v, k)),
    add(p.at, mul(reach.v, reach.t)),
  ];
  return cubicPoint(c, 0.5);
}

/** **Double-click a point**: a corner or rounded corner becomes smooth (handles by the smooth rule); a smooth point
 *  becomes a corner; a non-smooth curve point becomes smooth, both handles along the longer one's direction. */
export function toggleKind(points: readonly EditPoint[], i: number): EditOut {
  const p = pointAt(points, i);
  switch (kindOf(p)) {
    case "smooth":
      return {
        ...unchanged(points),
        points: replaced(points, i, { ...p, in: NO_HANDLE, out: NO_HANDLE, smooth: false }),
      };
    case "curve": {
      const way = len(p.out) >= len(p.in) ? unit(p.out) : unit(mul(p.in, -1));
      const q: EditPoint = { ...p, in: mul(way, -len(p.in)), out: mul(way, len(p.out)), smooth: true };
      return { ...unchanged(points), points: replaced(points, i, q) };
    }
    case "corner":
    case "rounded": {
      const n = points.length;
      const e = unrounded(replaced(points, i, { ...p, r: 0 }), [prevOf(n, i), nextOf(n, i)]);
      const k = e.map[i] ?? i;
      const w = e.points;
      const handles = smoothRule(pointAt(w, k - 1).at, pointAt(w, k).at, pointAt(w, k + 1).at);
      if (handles === undefined) return { refused: "A point on its neighbour cannot be smooth" };
      return {
        ...e,
        points: replaced(w, k, { ...pointAt(w, k), r: 0, in: handles.in, out: handles.out, smooth: true }),
      };
    }
  }
}

/** A point inserted after point `i`. */
function inserted(points: readonly EditPoint[], i: number, p: EditPoint, rest = points): Edited {
  const n = points.length;
  const out = [...rest.slice(0, i + 1), p, ...rest.slice(i + 1)];
  return { points: out, map: Array.from({ length: n }, (_, k) => (k <= i ? k : k + 1)), added: [i + 1], unrounded: [] };
}

/** Too many points to add one. */
export const TOO_MANY = `An outline holds ${String(MAX_POINTS)} points at most`;

/** The straight piece of the side leaving point `i` as drawn: from its start, past a rounded start's reach, to its
 *  end, short of a rounded end's. */
export function drawnLine(points: readonly EditPoint[], i: number): readonly [Pt, Pt] {
  const a = pointAt(points, i);
  const b = pointAt(points, i + 1);
  const ra = drawnReach(points, i);
  const rb = drawnReach(points, i + 1);
  return [ra === undefined ? a.at : add(a.at, mul(ra.v, ra.t)), rb === undefined ? b.at : sub(b.at, mul(rb.u, rb.t))];
}

/** **Double-click a side**: a point added where the side leaving point `side` is at `t` along it: on a straight side a
 *  corner on its drawn line; on a curve a smooth point by de Casteljau's split, the side's two handles shortened to
 *  their halves'. Nothing else moves. */
export function splitSide(points: readonly EditPoint[], side: number, t: number): EditOut {
  if (points.length >= MAX_POINTS) return { refused: TOO_MANY };
  const n = points.length;
  const i = ((side % n) + n) % n;
  if (!isCurveSide(points, i)) {
    const [from, to] = drawnLine(points, i);
    return inserted(points, i, cornerAt(add(from, mul(sub(to, from), t))));
  }
  const [p0, p1, p2, p3] = sideCubic(points, i);
  const lerp = (x: Pt, y: Pt) => add(x, mul(sub(y, x), t));
  const q0 = lerp(p0, p1);
  const q1 = lerp(p1, p2);
  const q2 = lerp(p2, p3);
  const r0 = lerp(q0, q1);
  const r1 = lerp(q1, q2);
  const m = lerp(r0, r1);
  const a = pointAt(points, i);
  const b = pointAt(points, i + 1);
  let rest = replaced(points, i, { ...a, out: sub(q0, p0) });
  rest = replaced(rest, nextOf(n, i), { ...b, in: sub(q2, p3) });
  return inserted(points, i, { at: m, in: sub(r0, m), out: sub(r1, m), r: 0, smooth: true }, rest);
}

/** **Double-click a rounded corner's arc**: the corner written as its two tangent points, then the arc
 *  between them split at `t`. */
export function splitCorner(points: readonly EditPoint[], i: number, t: number): EditOut {
  if (points.length + 1 >= MAX_POINTS) return { refused: TOO_MANY };
  const e = unrounded(points, [i]);
  if (e.points.length === points.length) return splitSide(points, i, t);
  const split = splitSide(e.points, e.map[i] ?? i, t);
  return isRefused(split) ? split : andThen(e, split);
}

/** **Delete**: the points `indices` taken out, their neighbours keeping their handles. A rounded corner that would
 *  then have a curve beside it is first written as its tangent points. Refused where fewer than three
 *  points would be left. */
export function deletePoints(points: readonly EditPoint[], indices: readonly number[]): EditOut {
  const n = points.length;
  const gone = new Set(indices.map((i) => ((i % n) + n) % n));
  if (n - gone.size < MIN_POINTS) return { refused: `An outline needs ${String(MIN_POINTS)} points at least` };
  if (gone.size === 0) return unchanged(points);
  // the points left, and for each its neighbours once the others are gone
  const kept = points.map((_, k) => k).filter((k) => !gone.has(k));
  const beside: number[] = [];
  kept.forEach((k, at) => {
    const p = pointAt(points, k);
    if (p.r <= 0) return;
    const before = pointAt(points, kept[(at - 1 + kept.length) % kept.length] ?? k);
    const after = pointAt(points, kept[(at + 1) % kept.length] ?? k);
    if (!isNone(before.out) || !isNone(after.in)) beside.push(k);
  });
  const e = unrounded(points, beside);
  const goneNow = new Set([...gone].map((k) => e.map[k] ?? k));
  const left = e.points.filter((_, k) => !goneNow.has(k));
  const shift: number[] = [];
  let at = 0;
  e.points.forEach((_, k) => {
    shift.push(goneNow.has(k) ? -1 : at);
    if (!goneNow.has(k)) at += 1;
  });
  return andThen(e, { points: left, map: shift, added: [], unrounded: [] });
}

// ---- shapes drawn whole ----

/** A box, `[x, y, width, height]`, in picture pixels. */
export type BoxPx = readonly [number, number, number, number];

/** An ellipse's handles, of each half axis: 4/3·(√2 − 1), the one cubic a quarter of a circle takes (0.5523). */
export const KAPPA = (4 / 3) * (Math.SQRT2 - 1);

/** **Box (R, U)**: a box's four corners from its top left round, each rounded to `r` (0: sharp), capped at half its
 *  shorter side and rounded toward zero. */
export function boxRing([x, y, w, h]: BoxPx, r = 0): EditPoint[] {
  const rr = radiusDown(Math.min(Math.max(0, r), Math.min(Math.abs(w), Math.abs(h)) / 2));
  const at = (p: Pt): EditPoint => ({ ...cornerAt(p), r: rr });
  return [at([x, y]), at([x + w, y]), at([x + w, y + h]), at([x, y + h])];
}

/** **Ellipse (E)**: a circle (a square box, in hundredths) as four corners rounded to half its side; another box's
 *  ellipse as four smooth points at its axes' ends, their handles `KAPPA` of each half axis. */
export function ellipseRing([x, y, w, h]: BoxPx): EditPoint[] {
  if (hundredth(Math.abs(w)) === hundredth(Math.abs(h))) return boxRing([x, y, w, h], Math.abs(w) / 2);
  const [cx, cy, rx, ry] = [x + w / 2, y + h / 2, w / 2, h / 2];
  const smooth = (at: Pt, out: Pt): EditPoint => ({ at, in: mul(out, -1), out, r: 0, smooth: true });
  return [
    smooth([cx, y], [KAPPA * rx, 0]),
    smooth([x + w, cy], [0, KAPPA * ry]),
    smooth([cx, y + h], [-KAPPA * rx, 0]),
    smooth([x, cy], [0, -KAPPA * ry]),
  ];
}

// ---- a whole outline mapped ----

/** Every point of a ring through the map `f`: each position mapped, each handle its mapped tip less its
 *  mapped point, each radius scaled by the map's local scale at its corner (`rScale`). */
export function mapRing(points: readonly EditPoint[], f: (p: Pt) => Pt, rScale: (at: Pt) => number): EditPoint[] {
  return points.map((p) => {
    const at = f(p.at);
    return {
      at,
      in: isNone(p.in) ? NO_HANDLE : sub(f(add(p.at, p.in)), at),
      out: isNone(p.out) ? NO_HANDLE : sub(f(add(p.at, p.out)), at),
      r: p.r > 0 ? p.r * rScale(p.at) : 0,
      smooth: p.smooth,
    };
  });
}

/** **Turn**: the ring turned about `centre` by `angle` radians (clockwise on the screen for a positive one), its
 *  radii kept. */
export function turnRing(points: readonly EditPoint[], centre: Pt, angle: number): EditPoint[] {
  const [c, s] = [Math.cos(angle), Math.sin(angle)];
  const f = (p: Pt): Pt => {
    const v = sub(p, centre);
    return [centre[0] + c * v[0] - s * v[1], centre[1] + s * v[0] + c * v[1]];
  };
  return mapRing(points, f, () => 1);
}

/** **Scale**: the ring scaled about `centre` by `sx` across and `sy` down; a uniform scale scales the radii with it,
 *  another first writes the rounded corners as their tangent points. */
export function scaleRing(points: readonly EditPoint[], centre: Pt, sx: number, sy: number): Edited {
  const f = (p: Pt): Pt => [centre[0] + (p[0] - centre[0]) * sx, centre[1] + (p[1] - centre[1]) * sy];
  if (Math.abs(sx) === Math.abs(sy)) {
    return { ...unchanged(points), points: mapRing(points, f, () => Math.abs(sx)) };
  }
  const e = unrounded(
    points,
    points.map((_, k) => k),
  );
  return { ...e, points: mapRing(e.points, f, () => 1) };
}

// ---- Reshape (W) ----

/** A side's length as the reshape takes it (closed form): a straight side's chord; a curve's the mean of its chord and
 *  its control polygon's length. */
function sideLength(points: readonly EditPoint[], i: number): number {
  const [a, b, c, d] = sideCubic(points, i);
  const chord = dist(a, d);
  return isCurveSide(points, i) ? (chord + dist(a, b) + dist(b, c) + dist(c, d)) / 2 : chord;
}

/** **Reshape (W)**: points and handle tips within `reach` (along the outline) of the grabbed spot move by `d`,
 *  scaled by (1 + cos(π·s/reach))/2 at distance s; a handle's tip counts a third of its side from its point. Radii
 *  stay. */
export function reshape(points: readonly EditPoint[], side: number, t: number, d: Pt, reach: number): Edited {
  const n = points.length;
  const lengths = points.map((_, i) => sideLength(points, i));
  const total = lengths.reduce((a, b) => a + b, 0);
  const starts: number[] = [];
  lengths.reduce((s, l) => {
    starts.push(s);
    return s + l;
  }, 0);
  const i0 = ((side % n) + n) % n;
  const grab = (starts[i0] ?? 0) + t * (lengths[i0] ?? 0);
  const weight = (s: number): number => {
    const far = Math.abs(s - grab) % total;
    const along = Math.min(far, total - far);
    return reach > 0 && along < reach ? (1 + Math.cos((Math.PI * along) / reach)) / 2 : 0;
  };
  const next = points.map((p, i) => {
    const s = starts[i] ?? 0;
    const at = add(p.at, mul(d, weight(s)));
    const tip = (h: Pt, at0: number): Pt => (isNone(h) ? NO_HANDLE : sub(add(add(p.at, h), mul(d, weight(at0))), at));
    return {
      ...p,
      at,
      in: tip(p.in, s - (lengths[prevOf(n, i)] ?? 0) / 3),
      out: tip(p.out, s + (lengths[i] ?? 0) / 3),
    };
  });
  return { ...unchanged(points), points: next };
}

// ---- the Pen ----

/** A point the Pen placed: where, and whether a press-and-drag placed it (smooth) or a click (a corner). */
export interface PenPoint {
  readonly at: Pt;
  readonly smooth: boolean;
}

/** Where a corner of radius `r` stands so that its rounding passes under the click `click`, between the points `a`
 *  before it and `b` after it: out along its bisector by r·(1/√((1 + u·v)/2) − 1), u and v the directions of its sides
 *  through the click. The click itself where it does not turn. */
export function cornerUnderClick(a: Pt, click: Pt, b: Pt, r: number): Pt {
  if (r <= 0 || !turns(a, click, b)) return click;
  const u = unit(sub(click, a));
  const v = unit(sub(b, click));
  const way = unit(sub(v, u));
  const c = dot(u, v);
  const far = r * (1 / Math.sqrt((1 + c) / 2) - 1);
  return sub(click, mul(way, far));
}

/** The sharpest corner the Pen rounds: one sharper stays sharp, as its radius would reach far beyond its click. */
export const PEN_ROUNDS_FROM_DEG = 60;

/** Whether the corner at `p` between `a` and `b` is sharper than [`PEN_ROUNDS_FROM_DEG`]. */
function acute(a: Pt, p: Pt, b: Pt): boolean {
  const c = dot(unit(sub(a, p)), unit(sub(b, p)));
  return c > Math.cos((PEN_ROUNDS_FROM_DEG * Math.PI) / 180);
}

/** A smooth point's handles where the smooth rule has none (one or two points so far): a third of the way to its
 *  neighbour each side, or a pixel each side, level, so it draws as smooth from the first drag. */
function fewHandles(a: Pt, p: Pt, c: Pt): { readonly in: Pt; readonly out: Pt } {
  const to = sub(c, p);
  const back = sub(p, a);
  const way = unit(!isNone(to) ? to : back);
  if (isNone(way)) return { in: [-1, 0], out: [1, 0] };
  return { in: mul(way, -len(back) / 3 || -1), out: mul(way, len(to) / 3 || 1) };
}

/** The ring the Pen's points draw, closed: smooth points' handles by the smooth rule from their neighbours now
 *  (`fewHandles` with fewer); corners with the radius `r` placed so the rounding passes under the click (sharper
 *  than 60° stays sharp), a rounded corner beside a smooth point written as tangent points. */
export function penRing(drawn: readonly PenPoint[], r = 0): Edited {
  const n = drawn.length;
  const at = (i: number): Pt => drawn[((i % n) + n) % n]?.at ?? [0, 0];
  const points: EditPoint[] = drawn.map((p, i) => {
    if (p.smooth) {
      const h = smoothRule(at(i - 1), p.at, at(i + 1)) ?? fewHandles(at(i - 1), p.at, at(i + 1));
      return { at: p.at, in: h.in, out: h.out, r: 0, smooth: true };
    }
    if (r <= 0 || n < 3 || acute(at(i - 1), p.at, at(i + 1))) return cornerAt(p.at);
    return { ...cornerAt(cornerUnderClick(at(i - 1), p.at, at(i + 1), r)), r };
  });
  if (r <= 0 || n < 3) return unchanged(points);
  // each radius to what its sides allow, then a rounded corner beside a curve as its tangent points
  const capped = points.map((p, i) => (p.r > 0 ? { ...p, r: Math.min(p.r, radiusCap(points, i, true) ?? 0) } : p));
  const beside = capped.map((_, i) => i).filter((i) => (capped[i]?.r ?? 0) > 0 && !roundable(capped, i));
  return unrounded(capped, beside, true);
}
