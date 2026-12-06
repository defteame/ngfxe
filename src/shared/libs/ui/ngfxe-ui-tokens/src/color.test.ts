// SPDX-License-Identifier: MPL-2.0
// The sRGB transfer and WCAG 2's luminance and contrast on plain channels, agreeing with the same on parsed colours.

import { describe, expect, it } from "vitest";

import { contrast, contrastRgb, linearToSrgb, luminance, luminanceRgb, parseColour, srgbToLinear } from "./color";

const none = () => undefined;

describe("colour maths on plain channels", () => {
  it("takes sRGB to linear light and back", () => {
    for (const c of [0, 0.02, 0.2, 0.5, 0.9, 1]) expect(linearToSrgb(srgbToLinear(c))).toBeCloseTo(c, 12);
    expect(srgbToLinear(0.5)).toBeCloseTo(0.214041, 6);
  });

  it("gives WCAG 2's luminance and contrast", () => {
    expect(luminanceRgb(0, 0, 0)).toBe(0);
    expect(luminanceRgb(1, 1, 1)).toBeCloseTo(1, 12);
    expect(contrastRgb([1, 1, 1], [0, 0, 0])).toBeCloseTo(21, 12);
    expect(contrastRgb([0, 0, 0], [1, 1, 1])).toBeCloseTo(21, 12);
  });

  it("agrees with the same colours parsed (through OKLab: to 1e-6)", () => {
    const a = parseColour("#336699", none);
    const b = parseColour("#f0e68c", none);
    if (a === null || b === null) throw new Error("unparsed");
    const ca = [0x33 / 255, 0x66 / 255, 0x99 / 255] as const;
    const cb = [0xf0 / 255, 0xe6 / 255, 0x8c / 255] as const;
    expect(luminanceRgb(...ca)).toBeCloseTo(luminance(a), 6);
    expect(contrastRgb(ca, cb)).toBeCloseTo(contrast(a, b), 6);
  });
});
