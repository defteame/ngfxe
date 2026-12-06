// SPDX-License-Identifier: MPL-2.0
// The timeline's layout over the test catalog: its lanes, the cards' places and lines, the lineage and the axis.
import { describe, expect, it } from "vitest";

import { FIXTURE, catalogOf } from "../../test/support.ts";
import { deriveListing } from "./listing.ts";
import { emptyState } from "./list.ts";
import { lookupsOf } from "./lookups.ts";
import { DEFAULT_ZOOM, axisTicks, layoutTimeline, openingZoom, yearSpan } from "./timeline.ts";

const lookups = lookupsOf((await catalogOf(FIXTURE)).current.index);
const GEOMETRY = { cardW: 180, cardH: 96, row: 106, lanePad: 10, left: 148, head: 30, perYear: 130 };
const listed = (group: string[], variants: "folded" | "apart" = "folded") =>
  deriveListing(
    lookups.products,
    { ...emptyState(), view: "timeline", group, variants },
    { list: "products", catalogue: lookups.productCatalogue, rich: true, cells: new Map(), deep: {}, hits: null },
  );

describe("the timeline's layout", () => {
  it("places the dated cards in a lane a group, each at its date's first day, on the first line it fits", () => {
    const l = listed(["generation"], "apart");
    const layout = layoutTimeline(l.shown, l.groups, "announced", GEOMETRY, l.byId);
    if (layout === null) throw new Error("nothing placed");
    expect(layout.lanes.map((lane) => [lane.key, lane.items.map((p) => p.row.id), lane.count])).toEqual([
      ["/dct4", ["ZA-1", "ZA-2", "ZA-3"], 3],
      ["/bb5", ["YA-100"], 1],
    ]);
    // the first year starts the axis; a year's date stands at its first day and spans the year
    expect(layout.from).toBe(2003);
    const za3 = layout.lanes[0]?.items.find((p) => p.row.id === "ZA-3");
    expect(za3?.x).toBeCloseTo(130, 0);
    expect(za3?.span).toBeCloseTo(130, 0);
    // cards that would overlap take the next line; the lanes stack
    expect(layout.lanes[0]?.items.map((p) => p.line)).toEqual([0, 1, 2]);
    expect(layout.lanes[0]?.height).toBe(3 * 106 + 2 * 10);
    expect(layout.lanes[1]?.top).toBe(layout.lanes[0]?.height);
    expect(layout.placedTypes).toBe(4);
  });

  it("draws the lineage once, from a predecessor's card to its successor's", () => {
    const l = listed([]);
    const layout = layoutTimeline(l.shown, l.groups, "announced", GEOMETRY, l.byId);
    expect(layout?.arrows.map((a) => [a.key, a.words])).toEqual([["ZA-1>ZA-3", "the A200 followed the A100"]]);
    expect(layout?.arrows[0]?.d).toMatch(/^M \d/);
  });

  it("has no layout without a date on its axis", () => {
    const l = listed([]);
    expect(
      layoutTimeline(
        l.shown.filter((r) => r.id === "ZB-10"),
        null,
        "announced",
        GEOMETRY,
        l.byId,
      ),
    ).toBeNull();
  });

  it("marks the years, and the quarters from 280 px a year; opens a step out where only that fits", () => {
    expect(axisTicks(2003, 2007, 130)).toEqual({ years: [2003, 2004, 2005, 2006, 2007], quarters: false });
    expect(axisTicks(2003, 2004, 280).quarters).toBe(true);
    const span = yearSpan(listed([]).shown, "announced");
    expect(span).toBe(4);
    expect(openingZoom(span, 0, 148, 180)).toBe(DEFAULT_ZOOM);
    expect(openingZoom(span, 2000, 148, 180)).toBe(DEFAULT_ZOOM);
    expect(openingZoom(span, 148 + 4 * 90 + 180 + 24, 148, 180)).toBe(DEFAULT_ZOOM - 1);
    expect(openingZoom(span, 300, 148, 180)).toBe(DEFAULT_ZOOM);
  });
});
