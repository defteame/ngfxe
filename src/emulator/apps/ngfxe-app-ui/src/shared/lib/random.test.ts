// SPDX-License-Identifier: MPL-2.0
// Seeded pseudo-random numbers: a seed's stream pinned, every number in [0, 1).

import { describe, expect, it } from "vitest";

import { seeded } from "./random";

describe("seeded numbers", () => {
  it("draws mulberry32's stream for a seed", () => {
    const r = seeded(1);
    expect([r(), r(), r()].map((v) => Math.round(v * 2 ** 32))).toEqual([2693262067, 11749833, 2265367787]);
  });

  it("draws the same stream again from the same seed, in [0, 1)", () => {
    const a = seeded(0x6e67_6678);
    const b = seeded(0x6e67_6678);
    for (let i = 0; i < 1000; i++) {
      const v = a();
      expect(v).toBe(b());
      expect(v >= 0 && v < 1).toBe(true);
    }
  });
});
