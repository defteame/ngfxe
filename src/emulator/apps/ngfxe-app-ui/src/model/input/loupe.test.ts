// SPDX-License-Identifier: MPL-2.0
// The glass over an aiming finger: never under the fingertip, never out of the page, wherever the finger is.

import { describe, expect, it } from "vitest";

import { GLASS, glassAt } from "./loupe";

/** The smallest window a phone has, a common one upright and turned, a tablet's. */
const PAGES = [
  [320, 568],
  [568, 320],
  [393, 659],
  [659, 393],
  [820, 1180],
] as const;

describe("the glass over an aiming finger", () => {
  it("stands over the finger where there is room, its middle over the finger's", () => {
    const at = glassAt(300, 300, { width: 659, height: 393 });
    expect(at.x + GLASS.w / 2).toBe(300);
    expect(at.y + GLASS.h).toBeLessThan(300);
  });

  it("stands beside it at the page's head, on the side of the page's middle", () => {
    const page = { width: 659, height: 393 };
    expect(glassAt(100, 20, page).x).toBeGreaterThan(100);
    expect(glassAt(600, 20, page).x + GLASS.w).toBeLessThan(600);
  });

  it.each(PAGES)("is whole in a page of %i x %i and clear of the fingertip everywhere", (width, height) => {
    let nearest = Infinity;
    for (let x = 0; x <= width; x += 5)
      for (let y = 0; y <= height; y += 5) {
        const at = glassAt(x, y, { width, height });
        expect(Math.min(at.x, at.y, width - at.x - at.w, height - at.y - at.h)).toBeGreaterThanOrEqual(0);
        const [dx, dy] = [Math.max(at.x - x, 0, x - at.x - at.w), Math.max(at.y - y, 0, y - at.y - at.h)];
        nearest = Math.min(nearest, Math.hypot(dx, dy));
      }
    // 5 mm and more from the middle of the fingertip
    expect(nearest).toBeGreaterThanOrEqual(30);
  });
});
