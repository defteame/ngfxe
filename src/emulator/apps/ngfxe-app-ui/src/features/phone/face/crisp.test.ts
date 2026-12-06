// SPDX-License-Identifier: MPL-2.0
// The drawn phone's lines crisp (`./crisp.ts`): whole device pixels where a line covers whole pixels (an odd width's
// middle on a pixel's middle, an even one's on an edge), nothing moved more than half a device pixel, curves left as
// they are.

import { describe, expect, it } from "vitest";

import { crispBox, crispShape, gridOf, snap } from "./crisp";

describe("a crisp line", () => {
  it("is whole device pixels wide, one at least", () => {
    expect(gridOf(1, 1)).toEqual({ dpr: 1, width: 1 });
    expect(gridOf(1, 2)).toEqual({ dpr: 2, width: 2 });
    expect(gridOf(1, 1.5)).toEqual({ dpr: 1.5, width: 2 });
    expect(gridOf(0.25, 1)).toEqual({ dpr: 1, width: 1 });
    expect(gridOf(Number.NaN, 1)).toEqual({ dpr: 1, width: 1 });
  });

  it("covers whole pixels: an odd width's middle on a pixel's middle, an even one's on an edge", () => {
    const one = gridOf(1, 1);
    expect(snap(10.2, one)).toBe(10.5);
    expect(snap(10.9, one)).toBe(10.5);
    const two = gridOf(1, 2);
    expect(snap(10.2, two)).toBe(10);
    expect(snap(10.3, two)).toBe(10.5);
    for (const g of [one, two, gridOf(1, 1.5), gridOf(2, 3)])
      for (let v = 0; v < 20; v += 0.37) expect(Math.abs(snap(v, g) - v)).toBeLessThanOrEqual(0.5 / g.dpr + 1e-9);
  });

  it("moves a box's edges and a polygon's straight edges, never a curve's points", () => {
    const g = gridOf(1, 1);
    expect(crispBox({ x: 3.2, y: 4.8, w: 10.1, h: 6 }, g)).toEqual({ x: 3.5, y: 4.5, w: 10, h: 6 });
    const wing = crispShape(
      {
        polygon: [
          [1.2, 2.2],
          [8.3, 2.2],
          [9.1, 4.7],
          [8.3, 7.6],
          [1.2, 7.6],
        ],
      },
      g,
    );
    // the top and the bottom along the axis, the left side too; the points where the curve begins keep their x
    expect(wing).toEqual({
      polygon: [
        [1.5, 2.5],
        [8.3, 2.5],
        [9.1, 4.7],
        [8.3, 7.5],
        [1.5, 7.5],
      ],
    });
    expect(crispShape({ rect: { x: 0.2, y: 0.2, w: 4, h: 4 }, r: [1, 1, 1, 1] }, g)).toEqual({
      rect: { x: 0.5, y: 0.5, w: 4, h: 4 },
      r: [1, 1, 1, 1],
    });
  });
});
