// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { ctxOf, drive, keyIn, ptr, shapeAt, testDoc } from "../../../test/skinTools";
import { axisUpright } from "../axis";
import { nameOf, outlineOf, type Pt, type ShapeRef, type SkinDoc } from "../document";
import { arcMiddle, readRing, smoothRule } from "../ring-edit";
import { CLOSE_WORDS, PEN_WORDS, penTool } from "./pen";
import type { PointerIn, ToolCtx } from "./tool";

const KEY4 = { kind: "key", key: "4" } as const;
/** The test package's keys after it: 1, 2, 3, power, then each one placed. */
const placedAt = (i: number) => shapeAt("key", 4 + i);
const pointsIn = (doc: SkinDoc, ref: ShapeRef) => {
  const o = outlineOf(doc, ref);
  return o?.kind === "ring" ? readRing(o.ring) : [];
};
const click = (at: Pt, over: Partial<PointerIn> = {}): PointerIn[] => [ptr("down", at, over), ptr("up", at, over)];
const pen = (over: Partial<ToolCtx> = {}) => ctxOf(testDoc(), { target: KEY4, ...over });
const SQUARE: Pt[] = [
  [100, 700],
  [140, 700],
  [140, 730],
  [100, 730],
];

describe("a quick polygon", () => {
  it("four clicks and a click on the first point: four corners where clicked, placed in one step", () => {
    const r = drive(penTool, pen(), [...SQUARE.flatMap((p) => click(p)), ...click([101, 701])]);
    expect(pointsIn(r.ctx.doc, placedAt(0)).map((p) => p.at)).toEqual(SQUARE);
    expect(pointsIn(r.ctx.doc, placedAt(0)).every((p) => p.r === 0 && p.in[0] === 0 && p.out[0] === 0)).toBe(true);
    const steps = r.outs.filter((o) => o.step !== undefined);
    expect(steps.map((o) => o.step?.label)).toEqual(["draw key 4"]);
    const last = r.outs.find((o) => o.placed !== undefined);
    expect(last?.placed).toEqual(placedAt(0));
    expect(last?.selection).toEqual({ shapes: [placedAt(0)], nodes: [] });
    expect(last?.preview).toBeNull();
  });

  it("says what a click does: the Pen's words, and over the first point a close", () => {
    const idle = drive(penTool, pen(), [ptr("move", [50, 50], { buttons: 0 })]);
    expect(idle.outs[0]?.hover?.words).toBe(PEN_WORDS);
    expect(idle.outs[0]?.hover?.cursor).toBe("crosshair");
    const three = drive(penTool, pen(), [
      ...SQUARE.slice(0, 3).flatMap((p) => click(p)),
      ptr("move", [101, 701], { buttons: 0 }),
    ]);
    const over = three.outs.at(-1);
    expect(over?.hover?.words).toBe(CLOSE_WORDS);
    expect(over?.hover?.target).toEqual({ kind: "close", at: [100, 700] });
    expect(over?.preview?.close).toEqual([100, 700]);
    expect(over?.preview?.drawing).toBe(true);
    // the band runs from the last point to the pointer while it is elsewhere
    const band = drive(penTool, pen(), [...click([100, 700]), ptr("move", [120, 690], { buttons: 0 })]);
    expect(band.outs.at(-1)?.preview?.open).toEqual([120, 690]);
  });

  it("nothing to draw without a row being placed", () => {
    const r = drive(penTool, ctxOf(testDoc()), [ptr("move", [50, 50], { buttons: 0 })]);
    expect(r.outs[0]?.hover?.cursor).toBe("not-allowed");
  });
});

describe("smooth points", () => {
  it("a press-drag places a smooth point where let go, its handles by the smooth rule, the drawing as previewed", () => {
    const r = drive(penTool, pen(), [
      ...click([100, 700]),
      ptr("down", [120, 690]),
      ptr("move", [124, 686]),
      ptr("up", [124, 686]),
      ...click([140, 700]),
      ...click([120, 730]),
    ]);
    const preview = r.outs.at(-1)?.preview?.outline;
    // closed by Enter, the Pen's state carried on from the drive above
    const done = penTool.key(r.state, keyIn("Enter"), r.ctx);
    const k = pointsIn(done.doc ?? r.ctx.doc, placedAt(0));
    expect(k[1]?.at).toEqual([124, 686]);
    expect(k[1]?.smooth).toBe(true);
    const h = smoothRule([100, 700], [124, 686], [140, 700]);
    expect(Math.hypot((k[1]?.out[0] ?? 0) - (h?.out[0] ?? 9), (k[1]?.out[1] ?? 0) - (h?.out[1] ?? 9))).toBeLessThan(
      0.0071,
    );
    // no jump: the committed outline is the last preview drawn
    expect(outlineOf(done.doc ?? r.ctx.doc, placedAt(0))).toEqual(preview);
  });
});

describe("the first press-and-drag", () => {
  it("draws its point smooth while it is held, the outline's second point as its first", () => {
    const r = drive(penTool, pen(), [...click([100, 700]), ptr("down", [140, 700]), ptr("move", [146, 694])]);
    const ring = r.outs.at(-1)?.preview?.outline;
    const second = ring?.kind === "ring" ? ring.ring[1] : undefined;
    expect(second).toMatchObject({ at: [146, 694], smooth: true });
    // the very first point of an outline pressed and dragged: smooth from its first move
    const one = drive(penTool, pen(), [ptr("down", [100, 700]), ptr("move", [106, 694])]);
    const first = one.outs.at(-1)?.preview?.outline;
    expect(first?.kind === "ring" ? first.ring[0] : undefined).toMatchObject({ at: [106, 694], smooth: true });
  });
});

describe("double-clicks while drawing", () => {
  it("on empty canvas: its first click places the last point, its second closes, no point twice", () => {
    const r = drive(penTool, pen(), [
      ...click([100, 700]),
      ...click([140, 700]),
      ...click([140, 730]),
      ...click([100, 730]),
      ptr("down", [100, 730], { clicks: 2 }),
    ]);
    const k = pointsIn(r.ctx.doc, placedAt(0));
    expect(k.map((p) => p.at)).toEqual(SQUARE);
    expect(r.outs.at(-1)?.step?.label).toBe("draw key 4");
    // the second press's own release, and a third press, start no new outline
    const after = penTool.pointer(r.state, ptr("down", [100, 730], { clicks: 2 }), r.ctx);
    expect(after.state).toEqual({ kind: "idle" });
  });

  it("on a placed point: it turns smooth (or back), and nothing is placed or closed", () => {
    const r = drive(penTool, pen(), [
      ...click([100, 700]),
      ...click([140, 700]),
      ...click([140, 700]),
      ptr("down", [140, 700], { clicks: 2 }),
    ]);
    expect(r.state.kind).toBe("drawing");
    if (r.state.kind !== "drawing") return;
    expect(r.state.points).toEqual([
      { at: [100, 700], smooth: false },
      { at: [140, 700], smooth: true },
    ]);
    expect(r.outs.some((o) => o.doc !== undefined)).toBe(false);
  });

  it("with two points placed, never closes: an outline needs three", () => {
    const r = drive(penTool, pen(), [
      ...click([100, 700]),
      ...click([140, 700]),
      ptr("down", [140, 740], { clicks: 2 }),
    ]);
    expect(r.outs.some((o) => o.doc !== undefined)).toBe(false);
    expect(r.outs.at(-1)?.said).toBe("An outline needs 3 points at least");
  });
});

describe("undo while drawing, Escape, cancel", () => {
  it("Backspace takes the last point back, Ctrl+Shift+Z puts it back; Escape asks once with three points", () => {
    const r = drive(penTool, pen(), [
      ...SQUARE.slice(0, 3).flatMap((p) => click(p)),
      keyIn("Backspace"),
      keyIn("z", { mod: true, shift: true }),
      keyIn("Escape"),
    ]);
    expect(r.outs.at(-2)?.said).toBeUndefined();
    expect(r.outs.at(-1)?.said).toBe("Escape again discards 3 points · Enter: close");
    if (r.state.kind !== "drawing") throw new Error("still drawing");
    expect(r.state.points.length).toBe(3);
    const gone = penTool.key(r.state, keyIn("Escape"), r.ctx);
    expect(gone.state).toEqual({ kind: "idle" });
  });

  it("a cancelled press leaves no point, those placed stay", () => {
    const r = drive(penTool, pen(), [...click([100, 700]), ptr("down", [140, 700]), ptr("cancel", [140, 700])]);
    if (r.state.kind !== "drawing") throw new Error("still drawing");
    expect(r.state.points).toEqual([{ at: [100, 700], smooth: false }]);
  });
});

describe("the radius for new corners and mirror mode", () => {
  it("each corner rounded so that its rounding passes under its click", () => {
    const r = drive(penTool, pen({ radius: 4 }), [...SQUARE.flatMap((p) => click(p)), keyIn("Enter")]);
    const k = pointsIn(r.ctx.doc, placedAt(0));
    expect(k.every((p) => p.r === 4)).toBe(true);
    k.forEach((_, i) => {
      const m = arcMiddle(k, i);
      expect(Math.hypot(m[0] - (SQUARE[i]?.[0] ?? 0), m[1] - (SQUARE[i]?.[1] ?? 0))).toBeLessThan(0.01);
    });
  });

  it("a key's partner drawn as a ghost and placed as its mirror image at the close", () => {
    const ctx = pen({ mirror: true, axis: axisUpright(300, 0) });
    const r = drive(penTool, ctx, [...SQUARE.slice(0, 2).flatMap((p) => click(p))]);
    expect(r.outs.at(-1)?.ghost?.length).toBe(1);
    const done = drive(penTool, ctx, [...SQUARE.flatMap((p) => click(p)), keyIn("Enter")]);
    expect(done.outs.at(-1)?.step?.label).toBe("draw 4 and 6");
    expect(nameOf(done.ctx.doc, placedAt(1))).toBe("6");
  });

  it("a half drawn from the axis back to it is closed through its mirror image", () => {
    const ctx = ctxOf(testDoc(), { target: { kind: "key", key: "5" }, mirror: true, axis: axisUpright(300, 0) });
    const half: Pt[] = [
      [300, 700],
      [330, 700],
      [330, 730],
      [300, 730],
    ];
    const r = drive(penTool, ctx, [...half.flatMap((p) => click(p)), keyIn("Enter")]);
    expect(pointsIn(r.ctx.doc, placedAt(0)).map((p) => p.at)).toEqual([...half, [270, 730], [270, 700]]);
  });
});
