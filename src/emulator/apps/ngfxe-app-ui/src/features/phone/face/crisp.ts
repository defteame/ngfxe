// SPDX-License-Identifier: MPL-2.0
// The drawn phone's crisp outlines (`./DrawnPhone.tsx`): a line of whole device pixels drawn where it covers whole
// pixels (an odd width centred on a pixel, an even one on an edge), so it is equally sharp at every size and screen.
// Only what is drawn moves, by at most half a device pixel; the pointer's shape (`../../../model/skin/drawn.ts`) is
// filled as it is.

import type { Box, Shape } from "../../../model/skin/scene";

/** The device pixel and the outline's width in device pixels. */
export interface Grid {
  dpr: number;
  /** The outline's width, whole device pixels (at least one). */
  width: number;
}

/** The outline's width in device pixels for the theme's CSS width (`--drawn-stroke`; unreadable: one CSS pixel). */
export function gridOf(css: number, dpr: number): Grid {
  const d = dpr > 0 ? dpr : 1;
  return { dpr: d, width: Math.max(1, Math.round((Number.isFinite(css) && css > 0 ? css : 1) * d)) };
}

/** A coordinate moved to where the outline covers whole pixels. */
export function snap(v: number, g: Grid): number {
  const half = g.width % 2 === 1 ? 0.5 : 0;
  return (Math.round(v * g.dpr - half) + half) / g.dpr;
}

/** A box with its edges moved there. */
export function crispBox(b: Box, g: Grid): Box {
  const x = snap(b.x, g);
  const y = snap(b.y, g);
  return { x, y, w: snap(b.x + b.w, g) - x, h: snap(b.y + b.h, g) - y };
}

/** A shape drawn crisp: a rectangle's and an ellipse's box, a polygon's axis-aligned edges (curve points stay). */
export function crispShape(s: Shape, g: Grid): Shape {
  if ("rect" in s) return s.r === undefined ? { rect: crispBox(s.rect, g) } : { rect: crispBox(s.rect, g), r: s.r };
  if ("ellipse" in s) return { ellipse: crispBox(s.ellipse, g) };
  const pts = s.polygon;
  const n = pts.length;
  const xs = new Set<number>();
  const ys = new Set<number>();
  for (let i = 0; i < n; i++) {
    const [ax = 0, ay = 0] = pts[i] ?? [];
    const [bx = 0, by = 0] = pts[(i + 1) % n] ?? [];
    if (Math.abs(ax - bx) < 1e-9 && Math.abs(ay - by) > 1e-9) xs.add(ax);
    if (Math.abs(ay - by) < 1e-9 && Math.abs(ax - bx) > 1e-9) ys.add(ay);
  }
  return {
    polygon: pts.map(([x, y]) => [xs.has(x) ? snap(x, g) : x, ys.has(y) ? snap(y, g) : y] as [number, number]),
  };
}
