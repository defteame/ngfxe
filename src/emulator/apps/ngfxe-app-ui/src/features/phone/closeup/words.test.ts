// SPDX-License-Identifier: MPL-2.0
// The words a display shows for the keys beside it (`./words.ts`), on parts drawn by hand: 85 by 50 pixels of a grey
// ground, ink where a box says.

import { describe, expect, it } from "vitest";

import type { Box } from "../../../model/skin/scene";
import { wordIn } from "./words";

const [W, H] = [85, 50];

/** A part with ink in `boxes`. */
function part(...boxes: Box[]): Uint8ClampedArray {
  const px = new Uint8ClampedArray(4 * W * H);
  for (let y = 0; y < H; y++)
    for (let x = 0; x < W; x++) {
      const ink = boxes.some((b) => x >= b.x && x < b.x + b.w && y >= b.y && y < b.y + b.h);
      px.set(ink ? [10, 10, 10, 255] : [180, 178, 189, 255], 4 * (y * W + x));
    }
  return px;
}

describe("a word in its part of the display", () => {
  it("is its ink, a pixel of the ground round it, and that ground", () => {
    expect(wordIn(part({ x: 40, y: 18, w: 38, h: 12 }), W, H)).toEqual({
      ink: { x: 39, y: 17, w: 40, h: 14 },
      ground: [180, 178, 189],
    });
  });

  it("is none on an empty key: nothing there, or the edge of what is beside it", () => {
    expect(wordIn(part(), W, H)).toBeNull();
    expect(wordIn(part({ x: 5, y: 4, w: 4, h: 40 }), W, H)).toBeNull();
  });

  it("is none where a picture reaches in", () => {
    expect(wordIn(part({ x: 0, y: 18, w: 80, h: 12 }), W, H)).toBeNull();
    expect(wordIn(part({ x: 40, y: 0, w: 38, h: 30 }), W, H)).toBeNull();
  });
});
