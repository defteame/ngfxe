// SPDX-License-Identifier: MPL-2.0
// Where the glass stands that shows what lies under an aiming finger (`./aim.ts`): over the finger, or beside it where
// the page ends above it, always clear of the fingertip and in the page. The hand comes from the foot of the page and
// covers the finger's own side, so beside it is towards the page's middle.

import type { Box } from "../skin/scene";

/** The glass, CSS pixels, and how many of them it gives a pixel of the display: a key of an on-screen keyboard and a part of its
 *  neighbours are in it, as large as a finger can tell them. */
export const GLASS = { w: 120, h: 96, scale: 2.5 } as const;

/** How far the glass keeps from the finger's place, above it and beside it, and from the page's edges, CSS pixels: a
 *  fingertip is about 10 mm wide. */
const OVER = 52;
const BESIDE = 64;
const EDGE = 4;

const within = (v: number, least: number, most: number) => Math.max(least, Math.min(most, v));

/** The glass's box on a page of this size for a finger at `x`, `y`, all in the page's own directions. */
export function glassAt(x: number, y: number, page: { readonly width: number; readonly height: number }): Box {
  const { w, h } = GLASS;
  const over = y - OVER - h;
  if (over >= EDGE) return { x: within(x - w / 2, EDGE, page.width - w - EDGE), y: over, w, h };
  const beside = x > page.width / 2 ? x - BESIDE - w : x + BESIDE;
  return { x: within(beside, EDGE, page.width - w - EDGE), y: within(y - h / 2, EDGE, page.height - h - EDGE), w, h };
}
