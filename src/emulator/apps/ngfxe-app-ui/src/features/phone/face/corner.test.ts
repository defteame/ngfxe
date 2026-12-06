// SPDX-License-Identifier: MPL-2.0
// The drawn phone's corners, the theme's (`./corner.ts`): its `--drawn-corner` over the default's base radius, at the
// page's rem — 1 in the default theme, whatever the person's font size; 1 where the page cannot say.

import { describe, expect, it } from "vitest";

import { cornerScale } from "./corner";

describe("the drawn phone's corners", () => {
  it("are the theme's over the default's base radius, at the page's rem", () => {
    expect(cornerScale(8, 16)).toBe(1);
    expect(cornerScale(10, 20)).toBe(1);
    expect(cornerScale(24, 16)).toBe(3);
    expect(cornerScale(0, 16)).toBe(0);
    expect(cornerScale(Number.NaN, 16)).toBe(1);
    expect(cornerScale(-4, 16)).toBe(1);
    expect(cornerScale(8, 0)).toBe(1);
  });
});
