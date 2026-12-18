// SPDX-License-Identifier: MPL-2.0
// Where a photo view's picture and its screen go: the picture's box at the scale, the screen's place in it, and the
// clip that cuts the screen out of the picture.

import type { SkinView } from "../../core/types";

/** The CSS `clip-path` that keeps all of a `w × h` box but the rectangle `[x, y, rw, rh]` (CSS pixels in the box). */
export function clipOut(w: number, h: number, [x, y, rw, rh]: [number, number, number, number]): string {
  const n = (v: number) => String(Math.round(v * 1000) / 1000);
  return `path(evenodd, "M0 0H${n(w)}V${n(h)}H0Z M${n(x)} ${n(y)}H${n(x + rw)}V${n(y + rh)}H${n(x)}Z")`;
}

/** A rectangle, CSS pixels. */
interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** What is behind a cut-through display, whose rectangle is `[x, y, w, h]` (CSS pixels in the photo's box). The cut's
 *  edge is resampled with the picture, so up to a screen pixel and one of the picture's (`px` CSS pixels each) round the
 *  display are see-through. `box` is the display and more than that on every side. `picture` is where the picture laid at
 *  `pic` is drawn once more in it, smaller round the display's middle: its cut ends just so far inside the screen, and the
 *  casing right beside the cut fills what is see-through round it. Further in, a light casing would show as a line inside
 *  a thin dark strip beside the screen. */
export function behindCut(
  [x, y, w, h]: [number, number, number, number],
  pic: Box,
  px: number,
  dpr: number,
): { box: Box; picture: Box } {
  const past = 1 + 2 * px;
  const inside = 1 / dpr + px;
  const [kx, ky] = [(w - 2 * inside) / w, (h - 2 * inside) / h];
  return {
    box: { x: x - past, y: y - past, w: w + 2 * past, h: h + 2 * past },
    picture: {
      x: past + inside + (pic.x - x) * kx,
      y: past + inside + (pic.y - y) * ky,
      w: pic.w * kx,
      h: pic.h * ky,
    },
  };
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
