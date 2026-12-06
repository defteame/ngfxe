// SPDX-License-Identifier: MPL-2.0
// The side panels' columns as their splitters leave them (`./Panels.tsx`'s `columnWidths`): the editor's own width
// unless dragged, held to each column's least and most, a rail's width on a rail, the canvas never left under its
// least (what a column was widened past its own given back as the editor narrows, the properties' first), and each
// splitter's most beside the other column as it stands.

import { describe, expect, it } from "vitest";

import {
  CANVAS_LEAST_PX,
  columnWidths,
  PANEL_LEAST_PX,
  PANEL_MOST_PX,
  panelsLaidOut,
  panelWidths,
  RAIL_PX,
} from "./Panels";

const BOTH = { left: "column", right: "column" } as const;
const NONE = { left: null, right: null } as const;

describe("the side panels' columns", () => {
  it("stand at the editor's own widths until a splitter is dragged", () => {
    const own = panelWidths(1440);
    const w = columnWidths(1440, BOTH, NONE);
    expect([w.left, w.right]).toEqual([own.left, own.right]);
    // each splitter's most: the canvas keeps its least beside the other column
    expect(w.most.left).toBe(Math.min(PANEL_MOST_PX, 1440 - CANVAS_LEAST_PX - own.right));
    expect(w.most.right).toBe(Math.min(PANEL_MOST_PX, 1440 - CANVAS_LEAST_PX - own.left));
  });

  it("take the widths dragged, within each one's least and most", () => {
    expect(columnWidths(1440, BOTH, { left: 360, right: 300 })).toMatchObject({ left: 360, right: 300 });
    expect(columnWidths(1920, BOTH, { left: 9000, right: 10 })).toMatchObject({
      left: PANEL_MOST_PX,
      right: PANEL_LEAST_PX.right,
    });
  });

  it("are a rail's width on a rail, whatever was dragged", () => {
    const laid = panelsLaidOut(820, { left: true, right: true });
    expect(laid).toEqual({ left: "column", right: "rail" });
    const w = columnWidths(820, laid, { left: 260, right: 400 });
    expect([w.left, w.right]).toEqual([260, RAIL_PX]);
    expect(w.most.left).toBe(820 - CANVAS_LEAST_PX - RAIL_PX);
  });

  it("give back what they were widened by as the editor narrows, the properties first, the canvas keeping its least", () => {
    const own = panelWidths(1180);
    // widened at 1440, the editor then 1180 wide: the properties give back what the canvas needs
    const some = columnWidths(1180, BOTH, { left: 400, right: 400 });
    expect([some.left, some.right]).toEqual([400, 1180 - CANVAS_LEAST_PX - 400]);
    // widened further: the properties back to their own, then the structure narrowed
    const w = columnWidths(1180, BOTH, { left: 500, right: 500 });
    expect(w.right).toBe(own.right);
    expect(w.left).toBe(1180 - CANVAS_LEAST_PX - own.right);
    expect(1180 - w.left - w.right).toBe(CANVAS_LEAST_PX);
    // a column narrowed by hand stays narrow
    expect(columnWidths(1180, BOTH, { left: 210, right: 400 })).toMatchObject({ left: 210, right: 400 });
  });

  it("are the editor's own and may be dragged to the most before the editor is laid out", () => {
    const w = columnWidths(null, BOTH, NONE);
    expect([w.left, w.right]).toEqual([panelWidths(null).left, panelWidths(null).right]);
    expect(w.most).toEqual({ left: PANEL_MOST_PX, right: PANEL_MOST_PX });
  });
});
