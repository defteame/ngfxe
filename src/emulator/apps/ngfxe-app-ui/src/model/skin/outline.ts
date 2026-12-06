// SPDX-License-Identifier: MPL-2.0
// An outline of a picture look as the page receives it (`SkinOutline`): drawn once by the skin crate, which sends its
// SVG path data (`d`: absolute `M L C Z`, numbers to thousandths of a picture pixel) and its chord ring (`chords`: the
// points it is cut into, a sixteenth of a pixel from the curve at most, the last joined to the first). The page draws
// the one and measures the other, and parses no outline: a key's highlight is drawn along `d`, and what the pointer
// takes is the chord ring by the even-odd rule (`./scene.ts`'s polygons), which is the crate's own hit test.

import type { SkinOutline } from "../../core/types";

/** A point of a picture, `[x, y]`. */
export type Pt = [number, number];

/** A box of a picture, `[x0, y0, x1, y1]`. */
export type Extent = [number, number, number, number];

/** An outline's extent: its chord ring's extremes (`[0, 0, 0, 0]` for a ring of no point). */
export function outlineExtent(o: Pick<SkinOutline, "chords">): Extent {
  let x0 = Infinity;
  let y0 = Infinity;
  let x1 = -Infinity;
  let y1 = -Infinity;
  for (const [x, y] of o.chords) {
    x0 = Math.min(x0, x);
    y0 = Math.min(y0, y);
    x1 = Math.max(x1, x);
    y1 = Math.max(y1, y);
  }
  return Number.isFinite(x0) ? [x0, y0, x1, y1] : [0, 0, 0, 0];
}

/** An outline's middle: the area centroid of its chord ring, so that it does not depend on where the ring starts or
 *  how its points are laid out; the mean of its points where it encloses nothing. */
export function outlineMiddle(o: Pick<SkinOutline, "chords">): Pt {
  const p = o.chords;
  const n = p.length;
  if (n === 0) return [0, 0];
  // taken from the first point, so that a ring far from the origin keeps its digits
  const [ox, oy] = p[0] ?? [0, 0];
  let a = 0;
  let cx = 0;
  let cy = 0;
  for (let i = 0; i < n; i++) {
    const [ax, ay] = p[i] ?? [0, 0];
    const [bx, by] = p[(i + 1) % n] ?? [0, 0];
    const [x0, y0, x1, y1] = [ax - ox, ay - oy, bx - ox, by - oy];
    const cross = x0 * y1 - x1 * y0;
    a += cross;
    cx += (x0 + x1) * cross;
    cy += (y0 + y1) * cross;
  }
  if (Math.abs(a) < 1e-9) {
    return [p.reduce((s, [x]) => s + x, 0) / n, p.reduce((s, [, y]) => s + y, 0) / n];
  }
  return [ox + cx / (3 * a), oy + cy / (3 * a)];
}

/** An outline of the points of a polygon (the page's own shapes, a side key's mark): its path data and its points as
 *  its chord ring. */
export function polygonOutline(points: readonly Pt[]): SkinOutline {
  const d = points.map(([x, y], i) => `${i === 0 ? "M" : "L"} ${String(x)} ${String(y)}`).join(" ");
  return { d: points.length === 0 ? "" : `${d} Z`, chords: points.map(([x, y]) => [x, y]) };
}
