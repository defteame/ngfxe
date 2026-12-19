// SPDX-License-Identifier: MPL-2.0
// The side keys' marks on a photo: small, and shown only when the pointer is near the key, so they never distract. What
// is drawn is apart from what is clicked:
//
// - **the hit area** stays the skin's outline — widened for a pointer (the rocker is a few CSS pixels wide at the usual
//   size [C]: widened 12–14 photo pixels out over the ground and 16 in over the side; the power key's rim 14 above the
//   silhouette and 12 below);
// - **the mark** hugs the key itself: the outline squeezed along its thin axis about each row's (or column's) own
//   midline to a few photo pixels — so the rocker's slant and the rim's stay — and shortened a little at its ends;
// - **shown only near its key**: the pointer inside its hit area or within [[NEAR_PX]] CSS pixels of it, that key's
//   mark alone (`nearestSide`), nothing elsewhere on the phone; a press and keyboard focus show it too (the CSS).
//
// Only a long, thin outline is marked so (`sideShaped`). A key named as a side key but round or squarish sits on the
// phone's face (the Nokia 2300's power key) and is drawn as a face key: squeezed, it would leave a sliver across it.

import type { SkinOutline } from "../../core/types";
import { outlineExtent, polygonOutline } from "./outline";

/** How near the pointer must come to a side key for its mark to show, CSS pixels (within 12–16). */
export const NEAR_PX = 14;

/** A mark's thickness, photo pixels: the rocker's own width on the photo ([C]: its silhouette to its seam, 4–6 px on
 *  RH-20's), the power key's rim the same. */
export const MARK_THICK = 5;

/** The share of the hit area's length a mark keeps (the widening rounded its ends). */
const MARK_LONG = 0.88;

/** The least ratio of an outline's long side to its short side for a side mark. A side key on a photo is a rocker or a
 *  rim, long and thin: the built-in skins' least is 1.71 (RH-20's pink volume rocker), most are 2 to 5. A key on the
 *  face is about 1 (the Nokia 2300's round power key, 1.0 to 1.02). 1.5 lies between the two, with room on both
 *  sides. */
export const SIDE_ASPECT = 1.5;

/** Whether an outline is long and thin enough for a side mark: its chord ring's box at least [[SIDE_ASPECT]] times as
 *  long as it is wide, either way round. */
export function sideShaped(outline: Pick<SkinOutline, "chords">): boolean {
  const [x0, y0, x1, y1] = outlineExtent(outline);
  const w = x1 - x0;
  const h = y1 - y0;
  return Math.max(w, h) >= SIDE_ASPECT * Math.min(w, h);
}

type Pt = [number, number];

/** The polygon's extent across the line `at` (a row: `axis` 1, its x extent; a column: `axis` 0, its y extent). */
function across(points: readonly Pt[], axis: 0 | 1, at: number): [number, number] | null {
  const o = axis === 1 ? 0 : 1;
  let lo = Infinity;
  let hi = -Infinity;
  for (const [i, a] of points.entries()) {
    const b = points[(i + 1) % points.length] ?? a;
    const [a0, b0] = [a[axis], b[axis]];
    if (at < Math.min(a0, b0) - 1e-9 || at > Math.max(a0, b0) + 1e-9) continue;
    if (Math.abs(b0 - a0) < 1e-9) {
      lo = Math.min(lo, a[o], b[o]);
      hi = Math.max(hi, a[o], b[o]);
    } else {
      const t = (at - a0) / (b0 - a0);
      const v = a[o] + t * (b[o] - a[o]);
      lo = Math.min(lo, v);
      hi = Math.max(hi, v);
    }
  }
  return lo <= hi ? [lo, hi] : null;
}

/** A side key's mark from its hit polygon: squeezed along the thin axis to `thick` about each row's or
 *  column's midline, and to `long` of its length about its centre. */
export function markPolygon(points: readonly Pt[], thick = MARK_THICK, long = MARK_LONG): Pt[] {
  const xs = points.map((p) => p[0]);
  const ys = points.map((p) => p[1]);
  const [x0, x1, y0, y1] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
  // tall (the rocker): squeezed across, x; wide (the power key's rim): squeezed across, y
  const thin: 0 | 1 = y1 - y0 >= x1 - x0 ? 0 : 1;
  const along: 0 | 1 = thin === 0 ? 1 : 0;
  const centre = thin === 0 ? (y0 + y1) / 2 : (x0 + x1) / 2;
  return points.map((p) => {
    const span = across(points, along, p[along]) ?? [p[thin], p[thin]];
    const mid = (span[0] + span[1]) / 2;
    const k = Math.min(1, thick / Math.max(span[1] - span[0], 1e-9));
    const q: Pt = [0, 0];
    q[thin] = mid + (p[thin] - mid) * k;
    q[along] = centre + (p[along] - centre) * long;
    return q;
  });
}

/** A side key's mark as an outline: its chord ring squeezed as a polygon (the page's own shape, drawn as it is). */
export function markOf(outline: SkinOutline): SkinOutline {
  return polygonOutline(markPolygon(outline.chords));
}

/** A laid-out box, CSS pixels. */
export interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/** How far a point is from a box, CSS pixels (0 inside). */
export function distanceTo(b: Box, x: number, y: number): number {
  const dx = Math.max(b.left - x, 0, x - b.right);
  const dy = Math.max(b.top - y, 0, y - b.bottom);
  return Math.hypot(dx, dy);
}

/** Of the side keys' hit areas laid out, the one the pointer is near (within [[NEAR_PX]]; the nearest of several), or
 *  -1. */
export function nearestSide(boxes: readonly Box[], x: number, y: number, near = NEAR_PX): number {
  let best = -1;
  let bestD = Infinity;
  boxes.forEach((b, i) => {
    const d = distanceTo(b, x, y);
    if (d <= near && d < bestD) {
      best = i;
      bestD = d;
    }
  });
  return best;
}
