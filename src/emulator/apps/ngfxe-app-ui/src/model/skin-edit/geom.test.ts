// SPDX-License-Identifier: MPL-2.0
// An outline's geometry (`./geom.ts`): a box's corners, a ring's chord ring, the extent of what is drawn (a rounded
// corner's curve, not its corner point), whether an outline holds a point, and a point's distance from its edge.

import { describe, expect, it } from "vitest";

import { chordsOf, distToOutline, extentOf, inOutline } from "./geom";
import type { Outline, Ring } from "./document";

/** A 40 × 20 key with its four corners rounded to 10 px: a stadium. */
const RING: Ring = [
  [100, 100, 10],
  [140, 100, 10],
  [140, 120, 10],
  [100, 120, 10],
];
const STADIUM: Outline = { kind: "ring", ring: RING };

describe("the geometry of a /5 outline", () => {
  it("gives a box's corners and a ring's chord ring, kept by the ring", () => {
    expect(chordsOf({ kind: "box", box: [1, 2, 3, 4] })).toEqual([
      [1, 2],
      [4, 2],
      [4, 6],
      [1, 6],
    ]);
    const a = chordsOf(STADIUM);
    expect(a.length).toBeGreaterThan(8);
    expect(chordsOf({ kind: "ring", ring: RING })).toBe(a);
  });

  it("measures what is drawn: the extent of a rounded ring, a box's own", () => {
    const [x0, y0, x1, y1] = extentOf(STADIUM);
    expect([x0, y0, x1, y1].map((v) => Math.round(v * 16) / 16)).toEqual([100, 100, 140, 120]);
    expect(extentOf({ kind: "box", box: [5, 6, 10, 20] })).toEqual([5, 6, 15, 26]);
  });

  it("holds a point inside its drawing, not one cut off by a rounding, and says how far a point is from its edge", () => {
    expect(inOutline(STADIUM, [120, 110])).toBe(true);
    // the corner point itself lies outside the rounded corner
    expect(inOutline(STADIUM, [100.5, 100.5])).toBe(false);
    expect(inOutline({ kind: "box", box: [0, 0, 10, 10] }, [5, 5])).toBe(true);
    expect(distToOutline(STADIUM, [120, 90])).toBeCloseTo(10, 6);
    expect(distToOutline({ kind: "box", box: [0, 0, 10, 10] }, [5, 12])).toBeCloseTo(2, 9);
  });
});
