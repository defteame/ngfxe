// SPDX-License-Identifier: MPL-2.0
// Tests the compare set: ticking, moving a column, and when a compare page follows the set.
import { describe, expect, it } from "vitest";

import { COMPARE_MAX, followed, moved, sameMembers, toggled } from "./compare.ts";

describe("the compare set", () => {
  it("ticks a name last, unticks it, and a sixth takes the first one's place", () => {
    expect(toggled([], "A")).toEqual(["A"]);
    expect(toggled(["A", "B"], "C")).toEqual(["A", "B", "C"]);
    expect(toggled(["A", "B", "C"], "B")).toEqual(["A", "C"]);
    const five = ["A", "B", "C", "D", "E"];
    expect(five).toHaveLength(COMPARE_MAX);
    expect(toggled(five, "F")).toEqual(["B", "C", "D", "E", "F"]);
  });

  it("moves one, the others keeping their order; a place beyond either end is the end", () => {
    expect(moved(["A", "B", "C"], 2, 0)).toEqual(["C", "A", "B"]);
    expect(moved(["A", "B", "C"], 0, 2)).toEqual(["B", "C", "A"]);
    expect(moved(["A", "B", "C"], 1, 1)).toEqual(["A", "B", "C"]);
    expect(moved(["A", "B", "C"], 1, -4)).toEqual(["B", "A", "C"]);
    expect(moved(["A", "B", "C"], 1, 9)).toEqual(["A", "C", "B"]);
    expect(moved(["A", "B", "C"], 5, 0)).toEqual(["A", "B", "C"]);
  });

  it("a page that shows the set follows it, in its new order too; one opened on other names stays", () => {
    // ticked in another tab
    expect(followed(["A", "B"], ["A", "B"], ["A", "B", "C"])).toEqual(["A", "B", "C"]);
    // the set's names shown in another order: still the set's page
    expect(followed(["B", "A"], ["A", "B"], ["A", "B", "C"])).toEqual(["A", "B", "C"]);
    // moved in another tab
    expect(followed(["A", "B", "C"], ["A", "B", "C"], ["C", "A", "B"])).toEqual(["C", "A", "B"]);
    // cleared
    expect(followed(["A", "B"], ["A", "B"], [])).toEqual([]);
    // a link's names: not the set's
    expect(followed(["X", "Y"], ["A", "B"], ["A", "B", "C"])).toBeNull();
    // the set unchanged: nothing to follow
    expect(followed(["A", "B"], ["A", "B"], ["A", "B"])).toBeNull();
    expect(sameMembers(["A", "B"], ["B", "A"])).toBe(true);
    expect(sameMembers(["A", "B"], ["A", "B", "C"])).toBe(false);
  });
});
