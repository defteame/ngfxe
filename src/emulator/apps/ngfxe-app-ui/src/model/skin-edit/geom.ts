// SPDX-License-Identifier: MPL-2.0
// The skin editor's geometry of a shape's outline (`./document.ts`'s: a ring of points, or a box), answered from its
// drawing (`../skin/ring.ts`): a ring's chord ring, worked out once a ring (a document is immutable, so a ring unchanged
// is the same list); an outline's extent as it is drawn (a curve's own, from its chords, not its control points'), its
// middle; whether it holds a point, as the page's hit test does; how far a point is from its edge; and the plain
// distances the guides and the hit test measure with.

import { dist, type Extent } from "../geom";
import { chords, chordsContain } from "../skin/ring";
import type { Outline, Pt, Ring } from "./document";

export { dist, type Extent };

/** The least and the greatest of points: their extent. */
function extentOfPoints(pts: readonly Pt[]): Extent {
  if (pts.length === 0) return [0, 0, 0, 0];
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const [x, y] of pts) {
    x0 = Math.min(x0, x);
    y0 = Math.min(y0, y);
    x1 = Math.max(x1, x);
    y1 = Math.max(y1, y);
  }
  return [x0, y0, x1, y1];
}

/** A ring's chord ring, kept by the ring (`../skin/ring.ts`'s `chords`). */
const ringChords = new WeakMap<Ring, readonly Pt[]>();

/** An outline's chord ring: a ring's (its curves cut into chords a sixteenth of a pixel at most from them, as the crate
 *  cuts them), a box's four corners; kept by the ring. */
export function chordsOf(o: Outline): readonly Pt[] {
  if (o.kind === "box") {
    const [x, y, w, h] = o.box;
    return [
      [x, y],
      [x + w, y],
      [x + w, y + h],
      [x, y + h],
    ];
  }
  const kept = ringChords.get(o.ring);
  if (kept !== undefined) return kept;
  const made = chords(o.ring);
  ringChords.set(o.ring, made);
  return made;
}

/** Whether an outline holds the point `p` (the even-odd rule over its chord ring, as the page's hit test). */
export function inOutline(o: Outline, p: Pt): boolean {
  return chordsContain(chordsOf(o) as readonly [number, number][], p[0], p[1]);
}

/** How far the point `p` is from an outline's edge, picture pixels. */
export function distToOutline(o: Outline, p: Pt): number {
  return distToRing(chordsOf(o), p);
}

/** An outline's extent as it is drawn: a box's own; a ring's chord ring's, the curve's own extent (a sixteenth of a
 *  pixel at most inside it), never its control points'. */
export function extentOf(o: Outline): Extent {
  if (o.kind === "box") {
    const [x, y, w, h] = o.box;
    return [x, y, x + w, y + h];
  }
  return extentOfPoints(chordsOf(o));
}

export function middleOf(e: Extent): Pt {
  return [(e[0] + e[2]) / 2, (e[1] + e[3]) / 2];
}

/** How far a point is from a ring's edge (its closing chord among them), picture pixels. */
export function distToRing(ring: readonly Pt[], p: Pt): number {
  let best = Infinity;
  for (let i = 0; i < ring.length; i++) {
    const a = ring[i];
    const b = ring[(i + 1) % ring.length];
    if (a === undefined || b === undefined) continue;
    best = Math.min(best, dist(p, nearestOnSegment(p, a, b)));
  }
  return best;
}

/** The point of the segment `a`–`b` nearest `p`. */
export function nearestOnSegment(p: Pt, a: Pt, b: Pt): Pt {
  const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
  const len = dx * dx + dy * dy;
  const t = len === 0 ? 0 : Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len));
  return [a[0] + t * dx, a[1] + t * dy];
}
