// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { ctxOf, drive, dragOf, keyAt, ptr, sel, shapeAt, testDoc } from "../../../test/skinTools";
import { axisUpright } from "../axis";
import { outlineOf, type ShapeRef, type SkinDoc } from "../document";
import { readRing } from "../ring-edit";
import { selectTool } from "./select";
import { transformHandlesOf, transformOf } from "./transform";

const atsOf = (doc: SkinDoc, ref: ShapeRef) => {
  const o = outlineOf(doc, ref);
  return o?.kind === "ring" ? readRing(o.ring).map((p) => p.at) : [];
};

describe("turn and scale handles", () => {
  it("stand round the selection, the knob above it", () => {
    const hs = transformHandlesOf(testDoc(), [keyAt(0)], 2);
    expect(hs.map((h) => h.id)).toEqual(["nw", "n", "ne", "e", "se", "s", "sw", "w", "turn"]);
    expect(hs.find((h) => h.id === "se")?.at).toEqual([180, 650]);
    expect(hs.find((h) => h.id === "turn")?.at).toEqual([140, 588]);
    expect(transformHandlesOf(testDoc(), [shapeAt("frame", 0)], 1)).toEqual([]);
  });

  it("a corner scales about the opposite one, Shift keeping the shape, Alt about the middle", () => {
    const e = [100, 600, 180, 650] as const;
    expect(transformOf("se", [...e], [180, 650], [220, 660], false, false)).toEqual({
      kind: "scale",
      origin: [100, 600],
      sx: 1.5,
      sy: 1.2,
    });
    expect(transformOf("se", [...e], [180, 650], [220, 660], true, false)).toMatchObject({ sx: 1.5, sy: 1.5 });
    expect(transformOf("e", [...e], [180, 625], [200, 640], false, true)).toMatchObject({
      origin: [140, 625],
      sx: 1.5,
      sy: 1,
    });
    const t = transformOf("turn", [...e], [140, 590], [175, 625], true, false);
    expect(t.kind === "turn" && t.angle * (180 / Math.PI)).toBeCloseTo(90, 9);
  });

  it("the select tool scales a key by its corner, and in mirror mode its partner the mirrored way, one step", () => {
    const ctx = ctxOf(testDoc(), { selection: sel(keyAt(0)), mirror: true, axis: axisUpright(300, 0) });
    const r = drive(selectTool, ctx, dragOf([180, 650], [220, 660]));
    expect(atsOf(r.ctx.doc, keyAt(0))).toEqual([
      [100, 600],
      [220, 600],
      [220, 660],
      [100, 660],
    ]);
    // key 3 (420..500) scaled about the mirror of [100, 600], [500, 600]: by the same factors, the other way
    expect(atsOf(r.ctx.doc, keyAt(2))).toEqual([
      [380, 600],
      [500, 600],
      [500, 660],
      [380, 660],
    ]);
    expect(r.outs[1]?.step).toEqual({ label: "scale 1 and 3", group: "drag" });
  });

  it("under a finger, a double tap inside a small selected key is the key's, not its side handle's", () => {
    // key 1 is 50 px tall; at a zoom of 0.4 its half height is 10 screen px, within a finger's 22 px reach of n and s
    const ctx = ctxOf(testDoc(), { selection: sel(keyAt(0)), zoom: 0.4 });
    const tap = drive(selectTool, ctx, [ptr("down", [140, 625], { pointer: "touch", clicks: 2 })]);
    expect(tap.outs[0]?.tool).toBe("points");
    // outside the key, the finger still reaches the side handle: a drag scales it
    const out = drive(selectTool, ctx, dragOf([140, 590], [140, 560], { pointer: "touch" }));
    expect(out.outs[1]?.step?.label).toBe("scale key 1");
  });

  it("turns a key by its knob; a screen stays upright, said so", () => {
    const r = drive(selectTool, ctxOf(testDoc(), { selection: sel(keyAt(0)) }), dragOf([140, 576], [177, 625]));
    const at = atsOf(r.ctx.doc, keyAt(0));
    // a quarter turn about [140, 625]: the top left corner to the top right of the turned box
    expect(at[0]?.[0]).toBeCloseTo(165, 1);
    expect(at[0]?.[1]).toBeCloseTo(585, 1);
    expect(r.outs[1]?.step?.label).toBe("turn key 1");
    const screen = drive(
      selectTool,
      ctxOf(testDoc(), { selection: sel(shapeAt("screen", 0)) }),
      dragOf([300, 76], [460, 300]),
    );
    expect(screen.outs[1]?.said).toBe("A screen's box can't turn: set Turned in its properties");
  });
});
