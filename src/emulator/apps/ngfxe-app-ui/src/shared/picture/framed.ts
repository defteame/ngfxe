// SPDX-License-Identifier: MPL-2.0
// Where a phone's picture lies on its tile (`./FramedPicture.tsx`): by the phone's frame in it, in the tile's middle and
// as large as the tile allows. A phone that is wider than it is high stands up on a tile that is higher than it is wide,
// turned a quarter to the side the phone's page lays such a phone on in an upright window: across the tile it would be
// a third of its neighbours' size.

import { USUAL, type Turn } from "@ngfxe/ui-kit/frame";

/** A box in the picture, in its pixels: left, top, width and height. */
type Rect = readonly [number, number, number, number];

/** A box on the tile, CSS pixels. */
export interface Laid {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface FramedLay {
  /** The picture's box as it lies before the turn, and the turn about that box's middle, degrees. */
  picture: Laid;
  turn: Turn;
  /** Where a box of the picture's (`Rect`) comes to lie, the turn in it. */
  boxOf: (r: Rect) => Laid;
}

/** The lay of a picture of `size` pixels with the phone in `frame`, on a tile of `width` by `height` CSS pixels that
 *  keeps `inset` round the phone. */
export function framedLay(
  size: readonly [number, number],
  frame: Rect,
  { width, height, inset }: { width: number; height: number; inset: number },
): FramedLay {
  const [fx, fy, fw, fh] = frame;
  const turn: Turn = fw > fh && height > width ? USUAL : 0;
  // the phone's sides as they lie on the tile
  const [across, down] = turn === 0 ? [fw, fh] : [fh, fw];
  const k = Math.min((width - 2 * inset) / Math.max(across, 1), (height - 2 * inset) / Math.max(down, 1));
  if (turn === 0) {
    const left = (width - fw * k) / 2 - fx * k;
    const top = (height - fh * k) / 2 - fy * k;
    return {
      picture: { width: size[0] * k, height: size[1] * k, left, top },
      turn,
      boxOf: ([x, y, w, h]) => ({ left: left + x * k, top: top + y * k, width: w * k, height: h * k }),
    };
  }
  // a point's way from the phone's middle, turned, is its way from the tile's
  const way = Math.sign(turn);
  const boxOf = ([x, y, w, h]: Rect): Laid => {
    const [dx, dy] = [(x + w / 2 - fx - fw / 2) * k, (y + h / 2 - fy - fh / 2) * k];
    return {
      left: width / 2 - way * dy - (h * k) / 2,
      top: height / 2 + way * dx - (w * k) / 2,
      width: h * k,
      height: w * k,
    };
  };
  const lies = boxOf([0, 0, size[0], size[1]]);
  return {
    // the same middle, the sides as the picture has them
    picture: {
      left: lies.left + (lies.width - lies.height) / 2,
      top: lies.top + (lies.height - lies.width) / 2,
      width: lies.height,
      height: lies.width,
    },
    turn,
    boxOf,
  };
}
