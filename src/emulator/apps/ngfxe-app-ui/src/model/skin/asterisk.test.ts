// SPDX-License-Identifier: MPL-2.0
// The star key's asterisk (`./asterisk.ts`): three round-ended bars through its middle, one upright, within its
// radius of the middle, mirror-symmetric about the upright.

import { describe, expect, it } from "vitest";

import { asteriskPath } from "./asterisk";

/** The points a path names (its moves', lines' and arcs' ends). */
function points(d: string): [number, number][] {
  const out: [number, number][] = [];
  for (const m of d.matchAll(/[ML](-?[\d.]+) (-?[\d.]+)/g)) out.push([Number(m[1]), Number(m[2])]);
  for (const m of d.matchAll(/A[\d.]+ [\d.]+ 0 0 1 (-?[\d.]+) (-?[\d.]+)/g)) out.push([Number(m[1]), Number(m[2])]);
  return out;
}

describe("the star key's asterisk", () => {
  it("is three closed bars through its middle", () => {
    const d = asteriskPath(50, 40, 6, 2);
    expect(d.match(/M/g)).toHaveLength(3);
    expect(d.match(/Z/g)).toHaveLength(3);
    expect(d.match(/A/g)).toHaveLength(6);
  });

  it("stays within its radius of the middle, and reaches it with its round ends", () => {
    const [cx, cy, r, w] = [50, 40, 6, 2];
    const far = Math.max(...points(asteriskPath(cx, cy, r, w)).map(([x, y]) => Math.hypot(x - cx, y - cy)));
    // the bars' corners: the arms' length less half their width, and half their width aside
    expect(far).toBeCloseTo(Math.hypot(r - w / 2, w / 2), 1);
    expect(far).toBeLessThanOrEqual(r);
  });

  it("is upright and mirror-symmetric about its upright arm", () => {
    const [cx, cy] = [50, 40];
    const ps = points(asteriskPath(cx, cy, 6, 2));
    // the upright bar's ends straight above and below the middle
    expect(ps.some(([x, y]) => Math.abs(x - (cx + 1)) < 0.01 && Math.abs(y - (cy - 5)) < 0.01)).toBe(true);
    expect(ps.some(([x, y]) => Math.abs(x - (cx - 1)) < 0.01 && Math.abs(y - (cy + 5)) < 0.01)).toBe(true);
    for (const [x, y] of ps) {
      expect(ps.some(([x2, y2]) => Math.abs(x2 - (2 * cx - x)) < 0.02 && Math.abs(y2 - y) < 0.02)).toBe(true);
    }
  });
});
