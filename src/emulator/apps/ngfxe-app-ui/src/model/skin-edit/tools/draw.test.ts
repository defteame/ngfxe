// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { ctxOf, drive, dragOf, FRONT, ptr, shapeAt, testDoc } from "../../../test/skinTools";
import { outlineOf, viewAt, type ShapeRef, type SkinDoc } from "../document";
import { nameOf } from "../document";
import { ellipseTool, frameTool, rectTool, roundedTool, screenTool } from "./draw";

const ringOf = (doc: SkinDoc, ref: ShapeRef) => {
  const o = outlineOf(doc, ref);
  return o?.kind === "ring" ? o.ring : undefined;
};
const KEY4 = { kind: "key", key: "4" } as const;
/** The test package's keys after it: 1, 2, 3, power, then each one placed. */
const placedAt = (i: number) => shapeAt("key", 4 + i);

describe("the drawing tools on ngfxe.skin/5", () => {
  it("a box from corner to corner, placed as the row being placed, selected, one step", () => {
    const r = drive(rectTool, ctxOf(testDoc(), { target: KEY4 }), dragOf([100, 700], [140, 730]));
    const last = r.outs[2];
    expect(last?.placed).toEqual(placedAt(0));
    expect(last?.step).toEqual({ label: "draw key 4" });
    expect(last?.selection).toEqual({ shapes: [placedAt(0)], nodes: [] });
    expect(ringOf(r.ctx.doc, placedAt(0))).toEqual([
      [100, 700],
      [140, 700],
      [140, 730],
      [100, 730],
    ]);
    // the drag shown as it goes, and let go of
    expect(r.outs[1]?.preview?.outline.kind).toBe("ring");
    expect(last?.preview).toBeNull();
  });

  it("in mirror mode a key's partner not placed yet is placed as its mirror image, in the same step", () => {
    const r = drive(rectTool, ctxOf(testDoc(), { target: KEY4, mirror: true }), dragOf([100, 700], [140, 730]));
    expect(r.outs[2]?.step?.label).toBe("draw 4 and 6");
    expect(nameOf(r.ctx.doc, placedAt(1))).toBe("6");
    const six = ringOf(r.ctx.doc, placedAt(1)) ?? [];
    expect([...six].map((p) => (Array.isArray(p) ? [p[0], p[1]] : p)).sort()).toEqual(
      [
        [460, 700],
        [500, 700],
        [500, 730],
        [460, 730],
      ].sort(),
    );
  });

  it("a rounded box takes the radius for new corners, else a quarter of its shorter side; an ellipse, a circle", () => {
    const chip = drive(roundedTool, ctxOf(testDoc(), { target: KEY4, radius: 3 }), dragOf([100, 700], [140, 730]));
    expect(ringOf(chip.ctx.doc, placedAt(0))?.[0]).toEqual([100, 700, 3]);
    const share = drive(roundedTool, ctxOf(testDoc(), { target: KEY4 }), dragOf([100, 700], [140, 720]));
    expect(ringOf(share.ctx.doc, placedAt(0))?.[0]).toEqual([100, 700, 5]);
    const oval = drive(ellipseTool, ctxOf(testDoc(), { target: KEY4 }), dragOf([100, 700], [140, 720]));
    expect(ringOf(oval.ctx.doc, placedAt(0))?.[0]).toEqual({
      at: [120, 700],
      in: [-11.05, 0],
      out: [11.05, 0],
      smooth: true,
    });
    const round = drive(
      ellipseTool,
      ctxOf(testDoc(), { target: KEY4 }),
      dragOf([100, 700], [120, 720], { shift: true }),
    );
    expect(ringOf(round.ctx.doc, placedAt(0))?.[0]).toEqual([100, 700, 10]);
  });

  it("a screen keeps its display's shape in whole pixels; the frame is set and Select comes back", () => {
    const target = { kind: "screen", display: "main" } as const;
    const s = drive(screenTool, ctxOf(testDoc(), { target }), dragOf([100, 100], [228, 300]));
    expect(outlineOf(s.ctx.doc, shapeAt("screen", 1))).toEqual({ kind: "box", box: [100, 100, 128, 160] });
    const f = drive(frameTool, ctxOf(testDoc()), dragOf([5, 5], [595, 995]));
    expect(viewAt(f.ctx.doc, FRONT)?.frame).toEqual([5, 5, 590, 990]);
    expect(f.outs[2]?.tool).toBe("select");
  });

  it("a display's row is drawn as given, its display's shape kept where the face lists it, free where it does not", () => {
    const target = { kind: "screen", display: "sub" } as const;
    const free = drive(screenTool, ctxOf(testDoc(), { target, displays: [] }), dragOf([100, 100], [180, 160]));
    expect(outlineOf(free.ctx.doc, shapeAt("screen", 1))).toEqual({ kind: "box", box: [100, 100, 80, 60] });
    expect(free.outs[2]?.step?.label).toBe("draw screen sub");
    const kept = drive(
      screenTool,
      ctxOf(testDoc(), { target, displays: [{ id: "sub", size: [96, 64] }] }),
      dragOf([100, 100], [196, 200]),
    );
    expect(outlineOf(kept.ctx.doc, shapeAt("screen", 1))).toEqual({ kind: "box", box: [100, 100, 96, 64] });
  });

  it("nothing to draw without a row being placed; a first click draws nothing, a later one the last size at it", () => {
    const none = drive(rectTool, ctxOf(testDoc()), [ptr("move", [100, 700], { buttons: 0 })]);
    expect(none.outs[0]?.hover?.words).toBe("Nothing to draw: place a row of the structure first");
    const click = drive(rectTool, ctxOf(testDoc(), { target: KEY4 }), [ptr("down", [100, 700]), ptr("up", [101, 700])]);
    expect(click.outs[1]?.doc).toBeUndefined();
    const again = drive(rectTool, ctxOf(testDoc(), { target: KEY4 }), [
      ...dragOf([100, 700], [140, 730]),
      ptr("down", [300, 800]),
      ptr("up", [300, 800]),
    ]);
    expect(again.outs[4]?.step?.label).toBe("draw key 4");
    expect(ringOf(again.ctx.doc, placedAt(1))).toEqual([
      [280, 785],
      [320, 785],
      [320, 815],
      [280, 815],
    ]);
  });
});
