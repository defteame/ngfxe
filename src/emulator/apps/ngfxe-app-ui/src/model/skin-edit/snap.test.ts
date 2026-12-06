// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { ALL_LAYERS, FRONT, keyAt, testDoc } from "../../test/skinTools";
import { gapWords, snapMove, snapPoint, type SnapCtx } from "./snap";

const ctx = (over: Partial<SnapCtx> = {}): SnapCtx => ({
  doc: testDoc(),
  view: FRONT,
  snapping: { shapes: true, centre: true },
  layers: ALL_LAYERS,
  zoom: 1,
  off: false,
  exclude: [],
  ...over,
});

describe("snapping on ngfxe.skin/5", () => {
  it("a point onto another shape's ring point within reach, else onto its edge; nothing with snapping held off", () => {
    // key 3's top left corner is [420, 600]
    expect(snapPoint(ctx(), [423, 602]).at).toEqual([420, 600]);
    // key 3's top side, away from its points and its middle: onto the edge
    const e = snapPoint(ctx(), [450, 603]);
    expect(e.at[1]).toBeCloseTo(600, 9);
    expect(snapPoint(ctx({ off: true }), [423, 602]).at).toEqual([423, 602]);
  });

  it("a shape moved lines up by its own sides with another's; a gap says its millimetres by the view's scale", () => {
    // key 1 (100..180) moved right towards key 2 (260..340): its right side, 2 px short of key 2's left, lines up
    const m = snapMove(ctx({ exclude: [keyAt(0)] }), [keyAt(0)], [78, 0]);
    expect(m.by[0]).toBeCloseTo(80, 9);
    expect(gapWords(19, 9.5)).toBe("19 px · 2 mm");
    expect(gapWords(19, undefined)).toBe("19 px");
  });

  it("takes nothing of a locked list: its points and edges are no targets", () => {
    const locked = { ...ALL_LAYERS, locked: { ...ALL_LAYERS.locked, keys: true } };
    expect(snapPoint(ctx({ layers: locked }), [423, 602]).at).toEqual([423, 602]);
    const m = snapMove(ctx({ exclude: [keyAt(0)], layers: locked }), [keyAt(0)], [78, 0]);
    expect(m.by[0]).toBe(78);
  });
});
