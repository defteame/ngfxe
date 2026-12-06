// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { ctxOf, drive, dragOf, keyAt, keyIn, ptr, sel, testDoc } from "../../../test/skinTools";
import { axisUpright } from "../axis";
import { outlineOf, type ShapeRef, type SkinDoc } from "../document";
import { cubicPoint, readRing, sideCubic } from "../ring-edit";
import { reshapeTool } from "./reshape";

const pointsIn = (doc: SkinDoc, ref: ShapeRef) => {
  const o = outlineOf(doc, ref);
  return o?.kind === "ring" ? readRing(o.ring) : [];
};

describe("Reshape (W)", () => {
  it("pulls the stretch under the pointer, falling off along the outline, in one step", () => {
    // key 1's top right corner [180, 600], grabbed on its top side at the corner, pulled 4 px up, reach 30
    const ctx = ctxOf(testDoc(), { selection: sel(keyAt(0)), reach: 30 });
    const r = drive(reshapeTool, ctx, dragOf([180, 600], [180, 596]));
    const k = pointsIn(r.ctx.doc, keyAt(0));
    expect(k[1]?.at[1]).toBeCloseTo(596, 9);
    // the far corners, beyond the reach, stay
    expect(k[3]?.at).toEqual([100, 650]);
    expect(r.outs[1]?.step).toEqual({ label: "reshape key 1", group: "drag" });
    expect(r.outs[2]?.close).toBe(true);
    // the reach shown round the spot pulled, and let go of
    expect(r.outs[1]?.reachRing).toEqual({ at: [180, 596], r: 30 });
    // let go over the spot pulled: the open hand again, its ring round the spot under the pointer
    expect(r.outs[2]?.hover?.cursor).toBe("grab");
    const over = drive(reshapeTool, ctx, [ptr("move", [140, 601], { buttons: 0 })]);
    expect(over.outs[0]?.reachRing?.r).toBe(30);
  });

  it("an arrow pulls the stretch last grabbed; let go, the run of pulls is over", () => {
    const ctx = ctxOf(testDoc(), { selection: sel(keyAt(0)), reach: 30 });
    const r = drive(reshapeTool, ctx, [
      ...dragOf([180, 600], [180, 596]),
      keyIn("ArrowUp"),
      keyIn("ArrowUp", { type: "up" }),
    ]);
    expect(pointsIn(r.ctx.doc, keyAt(0))[1]?.at[1]).toBeCloseTo(595, 9);
    expect(r.outs[3]?.step?.group).toMatch(/^nudge:/);
    expect(r.outs[4]?.close).toBe(true);
  });

  it("keeps the smooth points it pulls in line: their two handles, pulled by two weights, still one line", () => {
    // key 2, the ellipse of four smooth points; its right side pulled out near point 0 at [340, 625]
    const ctx = ctxOf(testDoc(), { selection: sel(keyAt(1)), reach: 40 });
    const at = cubicPoint(sideCubic(pointsIn(testDoc(), keyAt(1)), 0), 0.3);
    const r = drive(reshapeTool, ctx, dragOf(at, [at[0] + 6, at[1] + 4]));
    const ring = pointsIn(r.ctx.doc, keyAt(1));
    expect(ring.some((p, i) => p.at[0] !== pointsIn(testDoc(), keyAt(1))[i]?.at[0])).toBe(true);
    for (const [i, p] of ring.entries()) {
      expect(p.smooth).toBe(true);
      // in line within what the hundredths the file holds allow
      const off = Math.abs(p.in[0] * p.out[1] - p.in[1] * p.out[0]) / (Math.hypot(...p.in) * Math.hypot(...p.out));
      expect([i, off < 0.002]).toEqual([i, true]);
    }
  });

  it("in mirror mode a shape with no partner is said to change alone, once, at the drag's first move", () => {
    // the pinned power key alone at the top right, its top side from [280, 20] to [325, 20]
    const ctx = ctxOf(testDoc(), { selection: sel(keyAt(3)), reach: 10, mirror: true, axis: axisUpright(300, 0) });
    const r = drive(reshapeTool, ctx, [
      ptr("down", [300, 20]),
      ptr("move", [300, 16]),
      ptr("move", [300, 15]),
      ptr("up", [300, 15]),
    ]);
    expect(r.outs[1]?.step?.label).toBe("reshape key power");
    expect(r.outs[1]?.said).toBe("power has no mirror partner");
    expect(r.outs[2]?.said).toBeUndefined();
  });

  it("Shift keeps the pull along the outline's normal; in mirror mode the partner is pulled the mirrored way", () => {
    const ctx = ctxOf(testDoc(), { selection: sel(keyAt(0)), reach: 10 });
    const r = drive(reshapeTool, ctx, dragOf([140, 600], [146, 596], { shift: true }));
    const k = pointsIn(r.ctx.doc, keyAt(0));
    expect(k.every((p) => p.at[0] === 100 || p.at[0] === 180)).toBe(true);
    const m = drive(
      reshapeTool,
      ctxOf(testDoc(), { selection: sel(keyAt(0)), reach: 30, mirror: true, axis: axisUpright(300, 0) }),
      dragOf([180, 600], [180, 596]),
    );
    expect(pointsIn(m.ctx.doc, keyAt(2)).some((p) => Math.abs(p.at[1] - 596) < 1e-6)).toBe(true);
    expect(m.outs[1]?.step?.label).toBe("reshape 1 and 3");
  });

  it("[ and ] set the reach by a quarter; the arrows pull the stretch last grabbed", () => {
    const ctx = ctxOf(testDoc(), { selection: sel(keyAt(0)), reach: 20 });
    expect(drive(reshapeTool, ctx, [keyIn("]")]).outs[0]?.reach).toBe(25);
    expect(drive(reshapeTool, ctx, [keyIn("[")]).outs[0]?.reach).toBe(16);
    const r = drive(reshapeTool, ctx, [...dragOf([180, 600], [180, 596]), keyIn("ArrowUp")]);
    expect(pointsIn(r.ctx.doc, keyAt(0))[1]?.at[1]).toBeCloseTo(595, 9);
    expect(r.outs.at(-1)?.step?.group).toMatch(/^nudge:/);
  });
});
