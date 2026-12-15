// SPDX-License-Identifier: MPL-2.0
// A monochrome display's size, as the Rust's cases have it (`glass-cases.json`).

import { describe, expect, it } from "vitest";

import type { FaceGlass } from "../src/generated/protocol.ts";
import generated from "../src/generated/glass-cases.json" with { type: "json" };
import { glassCellRows, glassOf, glassRows, pictureSize } from "../src/glass.ts";

describe("a monochrome display's glass", () => {
  it.each(generated.cases)("is as high at each scale as the core draws it: $name", (c) => {
    const glass = { pitch: c.pitch as [number, number] };
    const [w, h] = c.size as [number, number];
    expect(c.high.length).toBeGreaterThan(0);
    c.high.forEach(([cell, high], i) => {
      expect([glassCellRows(glass, i + 1), glassRows(glass, h, i + 1)], `scale ${String(i + 1)}`).toEqual([cell, high]);
      expect(pictureSize(w, h, i + 1, glass)).toEqual([w * (i + 1), high]);
    });
  });

  it("is the main display's, and none on a colour phone, whose pixels are square", () => {
    const glass: FaceGlass = {
      pitch: [320, 420],
      round: [1300, 1900, 800, 500],
      ground: [155, 167, 156],
      ink: [41, 47, 47],
      ground_lit: [217, 225, 244],
      ink_lit: [42, 40, 74],
      detail: { line: [0, 0], shadow: [0, 0], blur: 0, dark: 0, own_light: 0, clear: 0, grain: 0, grain_light: 0 },
    };
    expect(glassOf({ displays: [{ id: "main", w: 84, h: 48, glass }] })).toBe(glass);
    expect(glassOf({ displays: [{ id: "main", w: 128, h: 128 }] })).toBeNull();
    expect(glassOf({ displays: [] })).toBeNull();
    expect(glassOf({})).toBeNull();
    expect(pictureSize(128, 160, 3, null)).toEqual([384, 480]);
  });
});
