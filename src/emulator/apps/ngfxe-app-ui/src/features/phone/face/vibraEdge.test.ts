// SPDX-License-Identifier: MPL-2.0
// The vibra's look's geometry (`./vibraEdge.ts`): a picture's outline and rim brightness row by row, the drawn body's
// rounded box, the room outside and the rim inside each side, and the echo's strips along the edge (small boxes, never
// one of the phone's size).

import { describe, expect, it } from "vitest";

import {
  alphaRows,
  boxOutline,
  ECHO_REACH,
  echoPlaces,
  edgeStrips,
  inkOf,
  photoOutline,
  rimDepth,
  roomOutside,
  sidePieces,
  stripBox,
  type Box,
} from "./vibraEdge";

/** A picture `w` x `h` of RGBA bytes, opaque where `fill(x, y)` gives a colour (its grey level), transparent elsewhere. */
function picture(w: number, h: number, fill: (x: number, y: number) => number | null): Uint8ClampedArray {
  const d = new Uint8ClampedArray(w * h * 4);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const g = fill(x, y);
      if (g === null) continue;
      const i = (y * w + x) * 4;
      d.set([g, g, g, 255], i);
    }
  return d;
}

/** A phone of a picture: a body from column 10 to 89 on rows 5 to 194, its top ten rows narrower by a column a row
 *  either side (a rounded top), a light casing (white) with a dark middle (the keys' grey) from column 20 to 79. */
const PHONE = picture(100, 200, (x, y) => {
  if (y < 5 || y > 194) return null;
  const inset = y < 15 ? 15 - y : 0;
  if (x < 10 + inset || x > 89 - inset) return null;
  return x >= 20 && x <= 79 ? 60 : 255;
});

const CLIP: Box = { left: 0, top: 0, right: 430, bottom: 900 };

describe("the vibra's look: a picture's outline", () => {
  it("reads each row's opaque extent, the rows that hold any, and the rim's brightness either side", () => {
    const rows = alphaRows(PHONE, 100, 200);
    expect([rows.top, rows.bottom]).toEqual([5, 194]);
    expect([rows.x0[100], rows.x1[100]]).toEqual([10, 89]);
    expect([rows.x0[5], rows.x1[5]]).toEqual([20, 79]);
    expect(rows.x0[0]).toBe(-1);
    // the casing 1 to 6 pixels in from either edge: white
    expect(rows.rim.left).toBeGreaterThan(0.9);
    expect(rows.rim.right).toBeGreaterThan(0.9);
  });

  it("follows the picture as the face shows it: its corner and its scale", () => {
    const o = photoOutline(alphaRows(PHONE, 100, 200), { x: 50, y: 20, scale: 2 });
    expect(o.top).toBe(30);
    expect(o.bottom).toBe(410);
    expect(o.at(220)).toEqual([70, 230]);
    expect(o.at(10)).toBeNull();
  });

  it("follows the drawn body's rounded corners", () => {
    const o = boxOutline({ left: 0, top: 0, right: 100, bottom: 200 }, 20, 10);
    expect(o.at(100)).toEqual([0, 100]);
    expect(o.at(0)?.[0]).toBeCloseTo(20);
    expect(o.at(20)?.[0]).toBeCloseTo(0);
    expect(o.at(195)?.[0]).toBeGreaterThan(0);
    expect(o.at(201)).toBeNull();
  });
});

describe("the vibra's look: where the echo goes", () => {
  const o = boxOutline({ left: 30, top: 50, right: 400, bottom: 850 }, 24, 24);

  it("measures each side's room outside against the box that clips it", () => {
    expect(roomOutside(o, CLIP)).toEqual({ left: 30, right: 30 });
    expect(roomOutside(o, { ...CLIP, left: 25, right: 405 })).toEqual({ left: 5, right: 5 });
  });

  it("keeps the echo outside while its room holds the echo's 8 px", () => {
    expect(echoPlaces({ left: 8, right: 30 }, { left: 20, right: 20 })).toEqual({
      left: { at: "out" },
      right: { at: "out" },
    });
  });

  it("moves a side's echo onto the rim where its room is short, short of the screen and the keys", () => {
    // the rim from the edge in to the keys: 5 px on the left, 20 on the right
    const rim = rimDepth(o, [
      { left: 35, top: 400, right: 200, bottom: 420 },
      { left: 220, top: 400, right: 380, bottom: 420 },
    ]);
    expect(rim).toEqual({ left: 5, right: 20 });
    expect(echoPlaces({ left: 3, right: 3 }, rim)).toEqual({
      left: { at: "rim", width: 3 },
      right: { at: "rim", width: 6 },
    });
    // a rim too narrow for a band: none
    expect(echoPlaces({ left: 3, right: 3 }, { left: 3, right: 3 })).toEqual({
      left: { at: "none" },
      right: { at: "none" },
    });
  });

  it("inks the rim against its own brightness: black over a light casing, white over a dark one", () => {
    expect(inkOf(0.9)).toBe("dark");
    expect(inkOf(0.05)).toBe("light");
  });
});

describe("the vibra's look: the echo's strips", () => {
  it("cuts each side's edge into strips as narrow as the edge's range over their rows and the echo's reach", () => {
    const o = photoOutline(alphaRows(PHONE, 100, 200), { x: 0, y: 0, scale: 4 });
    const strips = edgeStrips(o, "left", 6);
    expect(strips).toHaveLength(6);
    // the first strip holds the rounded top: its edge's range the corner's; the others a straight side
    expect(strips[0]?.lo).toBe(40);
    expect(strips[0]?.hi).toBeGreaterThan(strips[0]?.lo ?? 0);
    for (const s of strips.slice(1)) expect([s.lo, s.hi]).toEqual([40, 40]);
    // every strip's box a narrow band of the phone's side, never the phone's width (the phone 320 px across here)
    for (const s of strips) {
      const b = stripBox(s, "left", ECHO_REACH, 9);
      expect(b.right - b.left).toBeLessThan(80);
      expect(b.left).toBe(s.lo - ECHO_REACH);
    }
    const right = stripBox(edgeStrips(o, "right", 6)[3] ?? { top: 0, bottom: 0, lo: 0, hi: 0 }, "right", ECHO_REACH, 9);
    expect([right.left, right.right]).toEqual([360 - 9, 360 + ECHO_REACH]);
  });
});

describe("the drawn body's side echo", () => {
  const body = { x: 10, y: 0, w: 200, h: 400 };
  it("is one strip along a side with no key, its corners the body's", () => {
    expect(sidePieces(body, 20, 30, 28, "right", [])).toEqual([{ x: 182, y: 0, w: 28, h: 400, r: [0, 20, 30, 0] }]);
  });

  it("steps out round the keys on its side, so its bands pass outside them", () => {
    // two volume keys one under the other, 4 px out from the left edge
    const up = { x: 6, y: 100, w: 4, h: 40, r: [3, 0, 0, 3] as [number, number, number, number] };
    const down = { ...up, y: 140 };
    expect(sidePieces(body, 20, 30, 28, "left", [down, up])).toEqual([
      { x: 10, y: 0, w: 28, h: 100, r: [20, 0, 0, 0] },
      { x: 6, y: 100, w: 32, h: 40, r: [3, 0, 0, 3] },
      { x: 6, y: 140, w: 32, h: 40, r: [3, 0, 0, 3] },
      { x: 10, y: 180, w: 28, h: 220, r: [0, 0, 0, 30] },
    ]);
  });
});
