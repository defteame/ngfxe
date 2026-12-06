// SPDX-License-Identifier: MPL-2.0
// Where a light's glow is drawn and how finely: the box its blur reaches (the outline's box grown by four deviations,
// where a Gaussian falls under a ten-thousandth of its peak), never the whole picture; and the backing's pixels per
// picture pixel, a few per deviation (enough for a smooth fall; the compositor stretches it) and at most one and a half
// per CSS pixel. A blurred light at device pixels shows nothing more: at three device pixels per CSS pixel it would
// cost nine times the pixels.

import type { SkinOutline } from "../../core/types";
import { outlineExtent } from "../skin/outline";

/** A box, picture pixels: `[x0, y0, x1, y1]`. */
export type Box = [number, number, number, number];

/** How far a glow reaches past its outline, in deviations. */
export const REACH = 4;

/** The least backing pixels a deviation gets (where the caps allow). */
export const PER_DEVIATION = 4;

/** The most backing pixels a picture pixel gets. */
export const MAX_PER_PIXEL = 0.5;

/** The most backing pixels a CSS pixel gets. */
export const MAX_PER_CSS = 1.5;

/** An outline's box, picture pixels: its chord ring's extremes. */
export function outlineBox(o: SkinOutline): Box {
  return outlineExtent(o);
}

/** The box a glow of deviation `blur` round `o` is drawn in: the outline's box grown by REACH deviations, on whole
 *  picture pixels. */
export function glowRegion(o: SkinOutline, blur: number): Box {
  const [x0, y0, x1, y1] = outlineBox(o);
  const r = REACH * blur;
  return [Math.floor(x0 - r), Math.floor(y0 - r), Math.ceil(x1 + r), Math.ceil(y1 + r)];
}

/** The backing's pixels per picture pixel for a glow of deviation `blur` shown at `cssPerPixel`: PER_DEVIATION a
 *  deviation, at most MAX_PER_PIXEL, and MAX_PER_CSS per CSS pixel. */
export function glowDensity(blur: number, cssPerPixel: number): number {
  const fine = PER_DEVIATION / Math.max(blur, 1);
  return Math.max(0.01, Math.min(fine, MAX_PER_PIXEL, MAX_PER_CSS * cssPerPixel));
}

export function unionBox(boxes: readonly Box[]): Box | null {
  if (boxes.length === 0) return null;
  return boxes.reduce<Box>(
    (a, b) => [Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.max(a[2], b[2]), Math.max(a[3], b[3])],
    [Infinity, Infinity, -Infinity, -Infinity],
  );
}
