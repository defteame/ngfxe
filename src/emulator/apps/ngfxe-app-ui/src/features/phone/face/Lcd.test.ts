// SPDX-License-Identifier: MPL-2.0
// The screen's canvas in a box its view turns (a phone photographed on its side): laid in the box turned about its
// corner, a quarter turn its height across, each corner of the canvas on a corner of the box. And a screen drawn
// smaller than its pixels.

import { describe, expect, it } from "vitest";

import { shownSmaller, turned } from "./Lcd";

/** Where a point `(x, y)` of the canvas lands in the box under a `translate(tx, ty) rotate(deg)` transform. */
function land(t: Record<string, string>, x: number, y: number): [number, number] {
  const m = /translate\((-?[\d.]+)(?:px)?, (-?[\d.]+)(?:px)?\) rotate\((\d+)deg\)/.exec(t.transform ?? "");
  const [tx, ty, deg] = [Number(m?.[1]), Number(m?.[2]), Number(m?.[3])];
  const r = (deg * Math.PI) / 180;
  const [c, s] = [Math.round(Math.cos(r)), Math.round(Math.sin(r))];
  return [tx + c * x - s * y, ty + s * x + c * y];
}

describe("a turned screen", () => {
  it("fills its box unturned, and turned lays its canvas corner to corner in it", () => {
    expect(turned(0, 160, 128)).toBeNull();
    // a box 160 wide and 128 high: a quarter turn's canvas is 128 wide and 160 high
    for (const rotate of [90, 180, 270]) {
      const [w, h] = [160, 128];
      const t = turned(rotate, w, h);
      if (t === null) throw new Error("turned");
      const cw = Number.parseFloat(t.width ?? "0");
      const ch = Number.parseFloat(t.height ?? "0");
      expect([cw, ch]).toEqual(rotate === 180 ? [w, h] : [h, w]);
      const corners = [land(t, 0, 0), land(t, cw, 0), land(t, cw, ch), land(t, 0, ch)];
      // the canvas's corners are the box's, each once
      const key = (p: [number, number]) => `${String(Math.round(p[0]))},${String(Math.round(p[1]))}`;
      expect(new Set(corners.map(key))).toEqual(
        new Set(["0,0", `${String(w)},0`, `${String(w)},${String(h)}`, `0,${String(h)}`]),
      );
      // turned clockwise: the canvas's top left corner goes to the box's top right at a quarter turn
      if (rotate === 90) expect(key(corners[0] ?? [0, 0])).toBe(`${String(w)},0`);
    }
  });
});

describe("a screen drawn smaller than its pixels", () => {
  it("is one laid out finer than the window's own pixel ratio, at any zoom", () => {
    expect(shownSmaller(1, 1)).toBe(false);
    expect(shownSmaller(1.25, 1.25)).toBe(false);
    expect(shownSmaller(1.5, 1.5)).toBe(false);
    // a phone too large for an 800 by 600 window even at scale 1, laid out at 1.125 to stand in it
    expect(shownSmaller(1.125, 1)).toBe(true);
    expect(shownSmaller(1.6, 1.5)).toBe(true);
  });
});
