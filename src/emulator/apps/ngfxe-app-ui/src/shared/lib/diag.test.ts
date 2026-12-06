// SPDX-License-Identifier: MPL-2.0
// The page's diagnosis rings: the last records kept, the oldest let go, a record completed after it was kept.

import { describe, expect, it } from "vitest";

import { diagNow, ring } from "./diag";

describe("the page's diagnosis rings", () => {
  it("keeps the last records, oldest first, each the record itself", () => {
    const r = ring<{ n: number; done?: boolean }>(3);
    const first = r.push({ n: 1 });
    r.push({ n: 2 });
    r.push({ n: 3 });
    // completed after it was kept: the ring holds the record itself
    first.done = true;
    expect(r.list()).toEqual([{ n: 1, done: true }, { n: 2 }, { n: 3 }]);
    r.push({ n: 4 });
    expect(r.list().map((x) => x.n)).toEqual([2, 3, 4]);
    // what it gives is a copy of its list: the ring itself unchanged by a reader
    r.list().length = 0;
    expect(r.list()).toHaveLength(3);
    r.clear();
    expect(r.list()).toEqual([]);
  });

  it("stamps with the page's clock, whole milliseconds", () => {
    const t = diagNow();
    expect(Number.isInteger(t)).toBe(true);
    expect(t).toBeGreaterThanOrEqual(0);
  });
});
