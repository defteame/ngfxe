// SPDX-License-Identifier: MPL-2.0
// What the drawn phones' tests ask of the keys' shapes (`../model/skin/drawn.ts`, `../model/skin/drawnWide.ts`).

import { boundsOf, type DrawnLayout } from "../model/skin/drawn";
import { contains, type Box } from "../model/skin/scene";

/** Whether `inner` lies in `outer`. */
export const inside = (outer: Box, inner: Box, e = 1e-6) =>
  inner.x >= outer.x - e &&
  inner.y >= outer.y - e &&
  inner.x + inner.w <= outer.x + outer.w + e &&
  inner.y + inner.h <= outer.y + outer.h + e;

/** Whether two keys' shapes overlap: a grid over the overlap of their boxes has a point well inside both (keys that
 *  only touch, as a rocker's halves do, share an edge). */
function overlap(a: DrawnLayout["keys"][number], b: DrawnLayout["keys"][number]): boolean {
  const p = boundsOf(a.shape);
  const q = boundsOf(b.shape);
  const x0 = Math.max(p.x, q.x);
  const y0 = Math.max(p.y, q.y);
  const x1 = Math.min(p.x + p.w, q.x + q.w);
  const y1 = Math.min(p.y + p.h, q.y + q.h);
  if (x1 - x0 < 0.01 || y1 - y0 < 0.01) return false;
  for (let i = 0; i <= 12; i++) {
    for (let j = 0; j <= 12; j++) {
      const x = x0 + ((x1 - x0) * i) / 12;
      const y = y0 + ((y1 - y0) * j) / 12;
      if (contains(a.shape, x, y) && contains(b.shape, x, y)) return true;
    }
  }
  return false;
}

/** The keys of `keys` that lie over another. */
export const overlaps = (keys: DrawnLayout["keys"]) =>
  keys.flatMap((a, i) => keys.slice(i + 1).flatMap((b) => (overlap(a, b) ? [[a.key, b.key]] : [])));
