// SPDX-License-Identifier: MPL-2.0
// Mirror mode's maps through the view's mirror plane (`./axis.ts`'s `axisMirror`: a reflection about a tilted line,
// with a keystone). A position goes through the map; a handle is its mapped tip less its mapped point; a radius scales
// by the map's local scale √|det J| = (1 + 2·k·x)^(−3/2). A pair answers point for point when both have as many points
// and every mirrored point lies within [`LINK_PX`] of its answer: point i answers c + i where they run the same way
// once mirrored (`in` answering `in`), else c − i (`in` answering `out`); every c and both ways are tried, the nearest
// wins. A shape that is its own partner answers itself the opposite way; a side answers the side between the answering
// points (1 − t where the order reverses). A pair that does not answer says why.

import { dist } from "../geom";
import { axisFrame, axisMirror, type Axis } from "./axis";
import { mapRing, type EditPoint, type Pt, type Which } from "./ring-edit";

/** How near a point must be to its partner's mirrored point for the two shapes to answer point for point, pixels. */
export const LINK_PX = 1;

/** A point through the mirror plane. */
export function mirrored(axis: Axis, p: Pt): Pt {
  return axisMirror(axis, p);
}

/** The map's local scale at `p`: 1 for a plain reflection. */
export function localScale(axis: Axis, p: Pt): number {
  if (axis.keystone === 0) return 1;
  const w = 1 + 2 * axis.keystone * axisFrame(axis, p)[0];
  return w > 0 ? w ** -1.5 : 1;
}

/** A ring's mirror image, point for point in its own order. */
export function mirrorImage(points: readonly EditPoint[], axis: Axis): EditPoint[] {
  return mapRing(
    points,
    (p) => axisMirror(axis, p),
    (p) => localScale(axis, p),
  );
}

/** One point's mirror image, as the answering point of a pair taken the way `reversed` says (`in` and `out` swapped
 *  where the order reverses). */
export function imageOf(p: EditPoint, axis: Axis, reversed: boolean): EditPoint {
  const [q] = mirrorImage([p], axis);
  if (q === undefined) return p;
  return reversed ? { ...q, in: q.out, out: q.in } : q;
}

/** How a shape's points answer its partner's: point i answers point `c + i`, or `c − i` where `reversed`;
 *  `off` is the farthest a mirrored point lies from its answer, pixels. */
export interface Answer {
  readonly c: number;
  readonly reversed: boolean;
  readonly off: number;
}

/** Why a pair does not answer point for point: another count of points, or a point too far from its answer (its index
 *  and how far, pixels, at the best c). */
export type NoAnswer =
  | { readonly why: "count"; readonly a: number; readonly b: number }
  | { readonly why: "off"; readonly at: number; readonly px: number };

export const answers = (m: Answer | NoAnswer): m is Answer => "c" in m;

const mod = (i: number, n: number) => ((i % n) + n) % n;

/** The point of the partner that answers point `i` of a shape of `n` points. */
export function answerPoint(m: Answer, i: number, n: number): number {
  return mod(m.reversed ? m.c - i : m.c + i, n);
}

/** The handle that answers a handle: the same where the order is kept, the other where it reverses. */
export function answerWhich(m: Answer, which: Which): Which {
  if (!m.reversed) return which;
  return which === "in" ? "out" : "in";
}

/** The side of the partner that answers the side leaving point `side` at `t`. */
export function answerSide(
  m: Answer,
  side: number,
  t: number,
  n: number,
): { readonly side: number; readonly t: number } {
  return m.reversed ? { side: mod(m.c - side - 1, n), t: 1 - t } : { side: mod(m.c + side, n), t };
}

/** The best way the mirrored points `a` answer the points `b`: every c, the ways `ways` (kept, reversed). */
function best(
  a: readonly Pt[],
  b: readonly Pt[],
  ways: readonly boolean[],
): { readonly m: Answer; readonly at: number } {
  const n = a.length;
  let found: { m: Answer; at: number } = { m: { c: 0, reversed: false, off: Infinity }, at: 0 };
  for (const reversed of ways) {
    for (let c = 0; c < n; c++) {
      let off = 0;
      let at = 0;
      for (let i = 0; i < n && off < found.m.off; i++) {
        const p = a[i];
        const q = b[mod(reversed ? c - i : c + i, n)];
        if (p === undefined || q === undefined) continue;
        const d = dist(p, q);
        if (d > off) {
          off = d;
          at = i;
        }
      }
      if (off < found.m.off) found = { m: { c, reversed, off }, at };
    }
  }
  return found;
}

/** How shape `a`'s points answer its partner `b`'s through the plane, or why they do not. */
export function matchPair(a: readonly EditPoint[], b: readonly EditPoint[], axis: Axis): Answer | NoAnswer {
  if (a.length !== b.length) return { why: "count", a: a.length, b: b.length };
  const found = best(
    a.map((p) => axisMirror(axis, p.at)),
    b.map((p) => p.at),
    [false, true],
  );
  return found.m.off <= LINK_PX ? found.m : { why: "off", at: found.at, px: found.m.off };
}

/** How a shape that is its own partner answers itself through the plane, or why it does not. */
export function matchSelf(a: readonly EditPoint[], axis: Axis): Answer | NoAnswer {
  if (a.length === 0) return { why: "count", a: 0, b: 0 };
  const found = best(
    a.map((p) => axisMirror(axis, p.at)),
    a.map((p) => p.at),
    [true],
  );
  return found.m.off <= LINK_PX ? found.m : { why: "off", at: found.at, px: found.m.off };
}

/** A pair's partner written as the shape's mirror image, in the answer's order (`in` and `out` swapped where it
 *  reverses). */
export function writtenAsImage(
  points: readonly EditPoint[],
  axis: Axis,
): {
  readonly points: EditPoint[];
  readonly answer: Answer;
} {
  return { points: mirrorImage(points, axis), answer: { c: 0, reversed: false, off: 0 } };
}
