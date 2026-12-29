// SPDX-License-Identifier: MPL-2.0
// The words a phone's display shows for the keys beside it, taken off its picture: where the ink of one is in its part
// of the display, and the colour behind it. An upright page shows them again on keys of a finger's size
// (`./WordCopy.tsx`), as the phone draws them.

import type { Box } from "../../../model/skin/scene";

/** A word: its ink's box in the display's own pixels, and the colour of the ground it is on. */
export interface Word {
  readonly ink: Box;
  readonly ground: readonly [number, number, number];
}

/** How far a colour is from the ground's before it is ink, of 255. */
const INK = 70;

/** The word in `px`, the `w × h` pixels (four bytes each) of a part of the display; null where it has none. The part's
 *  outermost pixels are the frame the phone draws round it. A word stands whole in its part, at its right: ink that
 *  comes in from the left, from above or from below is a piece of something larger (the picture a phone starts with, a
 *  page across the whole display), and ink in the left half alone is the edge of what is beside it. */
export function wordIn(px: Uint8ClampedArray, w: number, h: number): Word | null {
  const edge = 3;
  const seen = new Map<number, number>();
  const colour = (x: number, y: number) => {
    const at = 4 * (y * w + x);
    return ((px[at] ?? 0) << 16) | ((px[at + 1] ?? 0) << 8) | (px[at + 2] ?? 0);
  };
  for (let y = edge; y < h - edge; y++)
    for (let x = edge; x < w - edge; x++) {
      // near colours are one ground: a copy of a picture drawn larger is not exact
      const c = colour(x, y) & 0xf8f8f8;
      seen.set(c, (seen.get(c) ?? 0) + 1);
    }
  const [most] = [...seen].sort((a, b) => b[1] - a[1])[0] ?? [0];
  // the ground as it is: the middle of those near colours
  const sum = [0, 0, 0, 0] as [number, number, number, number];
  for (let y = edge; y < h - edge; y++)
    for (let x = edge; x < w - edge; x++) {
      const c = colour(x, y);
      if ((c & 0xf8f8f8) !== most) continue;
      sum[0] += c >> 16;
      sum[1] += (c >> 8) & 255;
      sum[2] += c & 255;
      sum[3]++;
    }
  const ground = [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3]].map(Math.round) as [number, number, number];
  let [x0, y0, x1, y1] = [w, h, -1, -1];
  for (let y = edge; y < h - edge; y++)
    for (let x = edge; x < w - edge; x++) {
      const c = colour(x, y);
      const off = Math.max(
        Math.abs((c >> 16) - ground[0]),
        Math.abs(((c >> 8) & 255) - ground[1]),
        Math.abs((c & 255) - ground[2]),
      );
      if (off <= INK) continue;
      x0 = Math.min(x0, x);
      x1 = Math.max(x1, x);
      y0 = Math.min(y0, y);
      y1 = Math.max(y1, y);
    }
  if (x1 < w / 2 || x0 === edge || y0 === edge || y1 === h - edge - 1) return null;
  return { ink: { x: x0 - 1, y: y0 - 1, w: x1 - x0 + 3, h: y1 - y0 + 3 }, ground };
}
