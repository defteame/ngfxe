// SPDX-License-Identifier: MPL-2.0
// A light's glow box and its backing's density: the outline's box (its chord ring's extent) plus four deviations on
// every side, on whole pixels; four backing pixels a deviation, at most half a picture pixel's and one and a half CSS
// pixel's.

import { describe, expect, it } from "vitest";

import { faceOutline, outlineOf } from "../../core/mockOutlines";
import { glowDensity, glowRegion, outlineBox, unionBox } from "./glowBox";

describe("a glow's box", () => {
  it("is the outline's box, four deviations more on every side", () => {
    expect(outlineBox(outlineOf({ rect: [10, 100, 20, 300] }))).toEqual([10, 100, 30, 400]);
    expect(outlineBox(outlineOf({ ellipse: [5, 6, 10, 20] }))).toEqual([5, 6, 15, 26]);
    expect(
      outlineBox(
        outlineOf({
          polygon: [
            [196, 145],
            [154, 458],
            [183, 602],
          ],
        }),
      ),
    ).toEqual([154, 145, 196, 602]);
    // a curve by its chords (its own extent, not its control points')
    const [, y0] = outlineBox(
      faceOutline([{ at: [100, 900], out: [20, -20] }, { at: [200, 900], in: [-20, -20] }, [200, 960], [100, 960]]),
    );
    expect(y0).toBeGreaterThan(884.9);
    expect(y0).toBeLessThan(885.1);
    expect(glowRegion(outlineOf({ rect: [10, 100, 20, 300] }), 8)).toEqual([-22, 68, 62, 432]);
    expect(unionBox([])).toBeNull();
    expect(
      unionBox([
        [0, 5, 10, 10],
        [-2, 7, 4, 30],
      ]),
    ).toEqual([-2, 5, 10, 30]);
  });

  it("is drawn at four pixels a deviation, at most half a picture pixel's and one and a half a CSS pixel's", () => {
    // a grip's glow (a deviation of 12) and its bloom (36) on a phone's window at Fit (two thirds of a CSS pixel a
    // picture pixel): a third and a ninth of a pixel
    expect(glowDensity(12, 2 / 3)).toBeCloseTo(1 / 3, 6);
    expect(glowDensity(36, 2 / 3)).toBeCloseTo(1 / 9, 6);
    // a narrow glow: half a picture pixel at most
    expect(glowDensity(2, 1)).toBe(0.5);
    // a picture shown small: one and a half backing pixels a CSS pixel at most
    expect(glowDensity(2, 0.1)).toBeCloseTo(0.15, 6);
  });
});
