// SPDX-License-Identifier: MPL-2.0
// A copy of the screen at a size that is no whole multiple of its pixels: drawn at the multiple above first, then
// fitted.

import { describe, expect, it } from "vitest";

import { fittedMultiple } from "./ScreenCopy";

describe("a copy of the screen", () => {
  it("is drawn at the whole multiple above its size before it is fitted, 1 where it is smaller than its pixels", () => {
    expect(fittedMultiple(128, 160, 256, 320)).toBe(2);
    expect(fittedMultiple(128, 160, 205, 256)).toBe(2);
    expect(fittedMultiple(128, 160, 300, 375)).toBe(3);
    expect(fittedMultiple(128, 128, 102, 102)).toBe(1);
    expect(fittedMultiple(128, 128, 128.0001, 128)).toBe(1);
  });
});
