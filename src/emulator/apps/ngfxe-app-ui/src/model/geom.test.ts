// SPDX-License-Identifier: MPL-2.0
// The page's plane geometry: the vector maths, a length by `Math.sqrt`.

import { describe, expect, it } from "vitest";

import { add, cross, dist, dot, len, mul, sub } from "./geom";

describe("the page's plane geometry", () => {
  it("adds, subtracts and scales vectors", () => {
    expect(add([1, 2], [3, -4])).toEqual([4, -2]);
    expect(sub([1, 2], [3, -4])).toEqual([-2, 6]);
    expect(mul([1.5, -2], 2)).toEqual([3, -4]);
  });

  it("gives the dot and cross products", () => {
    expect(dot([1, 2], [3, 4])).toBe(11);
    expect(cross([1, 0], [0, 1])).toBe(1);
    expect(cross([0, 1], [1, 0])).toBe(-1);
  });

  it("measures a length and a distance as √(x² + y²)", () => {
    expect(len([3, 4])).toBe(5);
    expect(dist([1, 1], [4, 5])).toBe(5);
    for (const p of [
      [0.1, 0.2],
      [1e-3, 7.77],
      [123.45, 678.9],
    ] as const)
      expect(len(p)).toBe(Math.sqrt(p[0] * p[0] + p[1] * p[1]));
  });
});
