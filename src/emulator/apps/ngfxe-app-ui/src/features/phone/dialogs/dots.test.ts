// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { digitsOf } from "./dots";

/** Pixels, one a word: `#` black, `.` white, `r` red, `y` yellow. */
function pixels(words: string): number[] {
  const of: Record<string, number[]> = { "#": [0, 0, 0], ".": [255, 255, 255], r: [255, 0, 0], y: [255, 255, 0] };
  return Array.from(words).flatMap((w) => [...(of[w] ?? []), 255]);
}

describe("a picture's dots", () => {
  it("are a bit each from the left, the dark ones set", () => {
    expect(digitsOf(pixels("#......####.#..#"))).toBe("81e9");
  });

  it("go by how bright a colour looks", () => {
    expect(digitsOf(pixels("ryry"))).toBe("a");
  });
});
