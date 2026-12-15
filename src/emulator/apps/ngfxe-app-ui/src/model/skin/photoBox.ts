// SPDX-License-Identifier: MPL-2.0
// Where a photo view's picture and its screen go: the picture's box at the scale, the screen's place in it, and the
// clip that cuts the screen out of the picture.

import type { SkinView } from "../../core/types";

/** The CSS `clip-path` that keeps all of a `w × h` box but the rectangle `[x, y, rw, rh]` (CSS pixels in the box). */
export function clipOut(w: number, h: number, [x, y, rw, rh]: [number, number, number, number]): string {
  const n = (v: number) => String(Math.round(v * 1000) / 1000);
  return `path(evenodd, "M0 0H${n(w)}V${n(h)}H0Z M${n(x)} ${n(y)}H${n(x + rw)}V${n(y + rh)}H${n(x)}Z")`;
}

/** The box of the black behind a cut-through display: the screen's rectangle `[x, y, w, h]` (CSS pixels in the picture's
 *  box) and a CSS pixel and two of the picture's more on every side (`px` CSS pixels each). The cut's edge is resampled
 *  with the picture, so a pixel or two round the screen are see-through; the picture is whole past them. */
export function behindCut(
  [x, y, w, h]: [number, number, number, number],
  px: number,
): { x: number; y: number; w: number; h: number } {
  const past = 1 + 2 * px;
  return { x: x - past, y: y - past, w: w + 2 * past, h: h + 2 * past };
}

/** A picture laid at `photoW × photoH` device pixels showing its part `src` (`[x0, y0, x1, y1]`, its pixels). */
export interface Laying {
  photoW: number;
  photoH: number;
  src: [number, number, number, number];
}

/** Where the picture is laid, CSS pixels: the `<img>`'s size and its offset in the photo's box. */
export function pictureBox(
  view: Pick<SkinView, "size">,
  g: Laying,
  dpr: number,
): { w: number; h: number; x: number; y: number } {
  const [x0, y0, x1, y1] = g.src;
  const sx = g.photoW / (x1 - x0);
  const sy = g.photoH / (y1 - y0);
  return { w: (view.size[0] * sx) / dpr, h: (view.size[1] * sy) / dpr, x: (-x0 * sx) / dpr, y: (-y0 * sy) / dpr };
}

/** A box's rectangle as laid out (a client rectangle), CSS pixels. */
interface Laid {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** The screen's rectangle in the picture's own coordinates, from where both are laid out: what the cut clips off. */
export function screenIn(picture: Laid, screen: Laid): [number, number, number, number] {
  return [screen.left - picture.left, screen.top - picture.top, screen.width, screen.height];
}
