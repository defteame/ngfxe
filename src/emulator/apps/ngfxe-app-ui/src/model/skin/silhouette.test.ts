// SPDX-License-Identifier: MPL-2.0
// How far the phone reaches in its picture, read off the picture's transparency, and how light it is where.

import { describe, expect, it } from "vitest";

import { edgeOf, silhouetteIn, toneIn, toneOf } from "./silhouette";

/** A picture's pixels: `#` the phone, `+` its cutout's soft edge, anything else the ground. */
const picture = (rows: readonly string[]) => {
  const w = rows[0]?.length ?? 0;
  const px = new Uint8ClampedArray(w * rows.length * 4);
  rows.forEach((row, y) => {
    for (let x = 0; x < row.length; x++) {
      px[4 * (y * w + x) + 3] = row[x] === "#" ? 255 : row[x] === "+" ? 90 : 0;
    }
  });
  return silhouetteIn(px, w, rows.length, 2);
};

const PHONE = picture([
  "........", // nothing of the phone
  "..+##...", // its rounded top
  ".####.#.", // a hole at its display's side is not its edge
  ".######.",
]);

describe("the phone's reach in its picture", () => {
  it("is its first and last pixel of a row, its first of a column, a soft edge no part of it", () => {
    expect(PHONE.left).toEqual([null, 6, 2, 2]);
    expect(PHONE.right).toEqual([null, 10, 14, 14]);
    expect(PHONE.top).toEqual([null, 4, 4, 2, 2, 6, 4, null]);
  });

  it("on a side is the outermost between two places along it; none where the phone is not", () => {
    expect([edgeOf(PHONE, "left", 2, 4), edgeOf(PHONE, "left", 2, 8)]).toEqual([6, 2]);
    expect([edgeOf(PHONE, "right", 2, 4), edgeOf(PHONE, "right", 3, 5)]).toEqual([10, 14]);
    expect([edgeOf(PHONE, "top", 2, 6), edgeOf(PHONE, "top", 0, 16)]).toEqual([4, 2]);
    expect(edgeOf(PHONE, "left", 0, 2)).toBeNull();
    expect(edgeOf(PHONE, "top", 40, 60)).toBeNull();
  });
});

describe("how light the phone is in its picture", () => {
  // 32 by 16 pixels, each two of the picture's: black, then white, then grey, and at the end nothing of the phone
  const px = new Uint8ClampedArray(32 * 16 * 4);
  for (let i = 0; i < 32 * 16; i++) {
    const part = Math.floor((i % 32) / 8);
    px.set([...Array<number>(3).fill([0, 255, 128, 90][part] ?? 0), part === 3 ? 90 : 255], 4 * i);
  }
  const tone = toneIn(px, 32, 16, 2);

  it("is read in cells, as luminance, none where some of it is not of the phone", () => {
    expect(tone).toMatchObject({ cell: 16, across: 4 });
    expect([...tone.light].map((v) => Math.round(v * 100) / 100)).toEqual([0, 1, 0.22, -1, 0, 1, 0.22, -1]);
  });

  it("in a box is its darkest and its lightest; none past the phone or the picture", () => {
    const of = (...b: [number, number, number, number]) =>
      toneOf(tone, ...b)?.map((v) => Math.round(v * 100) / 100) ?? null;
    expect(of(2, 2, 12, 12)).toEqual([0, 0]);
    expect(of(17, 0, 32, 32)).toEqual([1, 1]);
    expect(of(20, 0, 40, 10)).toEqual([0.22, 1]);
    expect(of(33, 0, 50, 10)).toBeNull();
    expect(of(-1, 0, 10, 10)).toBeNull();
    expect(of(0, 20, 10, 40)).toBeNull();
  });
});
