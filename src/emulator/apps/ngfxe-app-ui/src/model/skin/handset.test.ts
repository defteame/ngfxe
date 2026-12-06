// SPDX-License-Identifier: MPL-2.0
// The call keys' receiver (`./handset.ts`): pixel-aligned at every scale, End's level and Send's turned, the same size,
// one closed shape inside its stated bounds.

import { describe, expect, it } from "vitest";

import { MIN_WIDTH, SHARE } from "./drawn";
import { BOTTOM, HANDSET, handsetPlace, LEFT, RIGHT, TOP, WIDTH_U } from "./handset";

/** The drawn phone's unit at each crisp scale of a 96-pixel-wide display (the demo phone's, and the 6220's 128). */
const UNITS = [96, 128].flatMap((display) =>
  [1, 2, 3, 4, 5, 6, 7, 8].map((scale) => Math.max(MIN_WIDTH, (display * scale) / SHARE) / 100),
);

const whole = (v: number) => Math.abs(v - Math.round(v)) < 1e-6;

/** The numbers of a transform's parts, in order. */
function parts(t: string): number[] {
  return [...t.matchAll(/-?\d+(?:\.\d+)?/g)].map((m) => Number(m[0]));
}

describe("the call keys' receiver", () => {
  it("is one closed shape inside its stated bounds", () => {
    expect(HANDSET.startsWith("M")).toBe(true);
    expect(HANDSET.endsWith("Z")).toBe(true);
    expect(HANDSET.match(/M/g)).toHaveLength(1);
    const xs: number[] = [];
    const ys: number[] = [];
    for (const m of HANDSET.matchAll(/(-?\d+(?:\.\d+)?)[ ,](-?\d+(?:\.\d+)?)/g)) {
      xs.push(Number(m[1]));
      ys.push(Number(m[2]));
    }
    expect(Math.min(...xs)).toBeGreaterThanOrEqual(LEFT);
    expect(Math.max(...xs)).toBeLessThanOrEqual(RIGHT);
    expect(Math.min(...ys)).toBeGreaterThanOrEqual(TOP);
    expect(Math.max(...ys)).toBeLessThanOrEqual(BOTTOM);
    // the pieces' feet: straight along the bottom
    expect(HANDSET).toContain(`L17.2 ${BOTTOM}`);
  });

  it("lies level on End with its feet and its sides on pixel edges, its middle at the mark's", () => {
    for (const u of UNITS) {
      for (const [x, y] of [
        [100, 200],
        [100.37, 200.81],
        [57.5, 33.25],
      ] as const) {
        const p = handsetPlace(false, x, y, u);
        const width = p.box.right - p.box.left;
        expect(whole(width), `width at u ${u}`).toBe(true);
        expect(width).toBe(Math.max(8, Math.round(WIDTH_U * u)));
        expect(whole(p.box.left) && whole(p.box.right) && whole(p.box.bottom), `edges at u ${u}`).toBe(true);
        expect(Math.abs((p.box.left + p.box.right) / 2 - x)).toBeLessThanOrEqual(0.5);
        expect(Math.abs((p.box.top + p.box.bottom) / 2 - y)).toBeLessThanOrEqual(0.5);
        // the transform takes the design's corners to the box
        const [tx = 0, ty = 0, s = 0] = parts(p.transform);
        expect(tx + LEFT * s).toBeCloseTo(p.box.left, 2);
        expect(ty + BOTTOM * s).toBeCloseTo(p.box.bottom, 2);
        expect(s).toBeCloseTo(p.scale, 3);
      }
    }
  });

  it("is lifted on Send, turned 45 degrees about its middle, on a pixel, as large as End's", () => {
    for (const u of UNITS) {
      const send = handsetPlace(true, 100.37, 200.81, u);
      const end = handsetPlace(false, 100.37, 200.81, u);
      expect(send.scale).toBe(end.scale);
      expect(send.transform).toMatch(/^translate\(100 201\) rotate\(45\) scale\([\d.]+\) translate\(-12 -11\.6\)$/);
    }
  });

  it("stays a legible size at the smallest phone", () => {
    expect(handsetPlace(false, 0, 0, 0.5).box.right - handsetPlace(false, 0, 0, 0.5).box.left).toBe(8);
  });
});
