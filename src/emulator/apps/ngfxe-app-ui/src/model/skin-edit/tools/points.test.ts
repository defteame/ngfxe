// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { ALL_LAYERS, ctxOf, drive, dragOf, keyAt, keyIn, ptr, sel, shapeAt, testDoc } from "../../../test/skinTools";
import { axisUpright } from "../axis";
import { outlineOf, withOutline, type Pt, type ShapeRef, type SkinDoc } from "../document";
import { RADIUS_DOT_PX, radiusDotAt } from "../marks";
import { cubicPoint, readRing, sideCubic, smoothRule, writeRing, type EditPoint } from "../ring-edit";
import type { RingPoint } from "../../skin/ring";
import { radiusWords } from "./common";
import { BEND_CURSOR, capWords, pointNode, pointsTool, SMOOTH_HANDLE_WORDS } from "./points";
import type { ToolCtx } from "./tool";

const pointsIn = (doc: SkinDoc, ref: ShapeRef): EditPoint[] => {
  const o = outlineOf(doc, ref);
  return o?.kind === "ring" ? readRing(o.ring) : [];
};
/** A double-click at `at`: a click, then the second press on the same spot. */
const dbl = (at: Pt) => [ptr("down", at), ptr("up", at), ptr("down", at, { clicks: 2 })];
const near = (a: Pt | undefined, b: Pt, within = 1e-9) =>
  a !== undefined && Math.hypot(a[0] - b[0], a[1] - b[1]) <= within;

/** The points tool on key `k` selected, mirror mode as `mirror` says. */
const onKey = (k: number, mirror = false, over: Partial<ToolCtx> = {}): ToolCtx =>
  ctxOf(testDoc(), { selection: sel(keyAt(k)), mirror, ...over });

describe("dragging", () => {
  it("a point: it moves where it is let go, in one step named for it", () => {
    // key 1's top right corner, [180, 600]
    const r = drive(pointsTool, onKey(0), dragOf([180, 600], [185, 603]));
    expect(pointsIn(r.ctx.doc, keyAt(0))[1]?.at).toEqual([185, 603]);
    expect(r.outs[1]?.step).toEqual({ label: "move a point of key 1", group: "drag" });
    expect(r.outs[2]?.close).toBe(true);
    expect(r.ctx.selection.nodes).toEqual([pointNode(keyAt(0), 1)]);
    // its partner left as it was with mirror mode off
    expect(pointsIn(r.ctx.doc, keyAt(2))).toEqual(pointsIn(testDoc(), keyAt(2)));
  });

  it("a point in mirror mode: the partner's answering point goes to its mirror image, in the same step", () => {
    const r = drive(pointsTool, onKey(0, true), dragOf([180, 600], [185, 603]));
    expect(pointsIn(r.ctx.doc, keyAt(0))[1]?.at).toEqual([185, 603]);
    // key 3 (420..500) mirrors key 1 about x = 300; its point answering [180, 600] is [420, 600]
    const three = pointsIn(r.ctx.doc, keyAt(2));
    expect(three.some((p) => near(p.at, [415, 603], 1e-6))).toBe(true);
    expect(r.outs[1]?.step?.label).toBe("move a point of 1 and 3");
    // the partner given back, for the gesture's words to name it
    expect(r.outs[1]?.partners).toEqual([keyAt(2)]);
    expect(r.outs[1]?.ghost?.length).toBe(1);
    expect(r.outs[2]?.ghost).toBeNull();
  });

  it("a point of a shape that is its own partner: its answer moves the mirrored way, a point on the axis stays on it", () => {
    // key 2, the ellipse centred on x = 300: point 0 at [340, 625] answers point 2 at [260, 625]
    const r = drive(pointsTool, onKey(1, true), dragOf([340, 625], [345, 625]));
    const two = pointsIn(r.ctx.doc, keyAt(1));
    expect(two[0]?.at).toEqual([345, 625]);
    expect(two[2]?.at).toEqual([255, 625]);
    // point 1 at [300, 650], on the axis: dragged sideways and down, it slides down along the axis
    const s = drive(pointsTool, onKey(1, true), dragOf([300, 650], [306, 654]));
    expect(near(pointsIn(s.ctx.doc, keyAt(1))[1]?.at, [300, 654], 1e-6)).toBe(true);
  });

  it("in mirror mode a shape its own partner but not its own mirror image changes alone, said why, its image shown", () => {
    // key 2, the ellipse about x = 300, its point 0 moved 6 px right: [346, 625] answers point 2, [260, 625], no more
    const ring = pointsIn(testDoc(), keyAt(1)).map((p, i): EditPoint => (i === 0 ? { ...p, at: [346, 625] } : p));
    const doc = withOutline(testDoc(), keyAt(1), { kind: "ring", ring: writeRing(ring) });
    const ctx = ctxOf(doc, { selection: sel(keyAt(1)), mirror: true, axis: axisUpright(300, 0) });
    const r = drive(pointsTool, ctx, [
      ptr("down", [260, 625]),
      ptr("move", [256, 625]),
      ptr("move", [255, 625]),
      ptr("up", [255, 625]),
    ]);
    const two = pointsIn(r.ctx.doc, keyAt(1));
    // point 2 where it was let go, point 0 left where it was
    expect(two[2]?.at).toEqual([255, 625]);
    expect(two[0]?.at).toEqual([346, 625]);
    expect(r.outs[1]?.said).toMatch(
      /^2 is not symmetric \([\d.]+ px off( at point \d)?\): its other side won't follow · Shift\+M: make it symmetric$/,
    );
    expect(r.outs[2]?.said).toBeUndefined();
    // its mirror image drawn dashed while the drag runs: point 2's image at [345, 625]
    const ghost = r.outs[2]?.ghost?.[0];
    expect(ghost?.ref).toEqual(keyAt(1));
    const image = ghost?.outline.kind === "ring" ? readRing(ghost.outline.ring) : [];
    expect(image.some((p) => near(p.at, [345, 625], 1e-6))).toBe(true);
    expect(r.outs[3]?.ghost).toBeNull();
  });

  it("in mirror mode a shape with no partner is said to change alone, once, at the drag's first move", () => {
    // the pinned power key, alone at the top right: [325, 20] its second point
    const r = drive(pointsTool, onKey(3, true), [
      ptr("down", [280, 20]),
      ptr("move", [284, 18]),
      ptr("move", [286, 17]),
      ptr("up", [286, 17]),
    ]);
    expect(r.outs[1]?.said).toBe("power has no mirror partner");
    expect(r.outs[2]?.said).toBeUndefined();
  });

  it("a handle of a smooth point: the other turns to stay in line and keeps its length", () => {
    // key 2's point 0 at [340, 625], its out-handle [0, 13.81]; selected first, so its handles show
    const ctx = { ...onKey(1), selection: { shapes: [keyAt(1)], nodes: [pointNode(keyAt(1), 0)] } };
    const r = drive(pointsTool, ctx, dragOf([340, 638.81], [346, 638.81]));
    const p = pointsIn(r.ctx.doc, keyAt(1))[0];
    expect(p?.out).toEqual([6, 13.81]);
    // in line within half a degree, as the file holds them
    const angle = (h: Pt) => Math.atan2(h[1], h[0]);
    const off = Math.abs(angle(p?.out ?? [0, 0]) - angle(p?.in ?? [0, 0]));
    expect(Math.abs(off - Math.PI) * (180 / Math.PI)).toBeLessThan(0.5);
    expect(Math.hypot(p?.in[0] ?? 0, p?.in[1] ?? 0)).toBeCloseTo(13.81, 1);
    expect(r.outs[1]?.step?.label).toBe("move a handle of key 2");
  });

  it("a handle of a smooth point, Alt held or not: the other kept in line, the hint naming the switch that parts them", () => {
    const ctx = { ...onKey(1), selection: { shapes: [keyAt(1)], nodes: [pointNode(keyAt(1), 0)] } };
    // Alt is snapping's other way, never a break: the point stays smooth, its handles in line
    const alt = { alt: true };
    const r = drive(pointsTool, ctx, [
      ptr("down", [340, 638.81], alt),
      ptr("move", [344, 638.81], alt),
      ptr("move", [346, 638.81], alt),
      ptr("up", [346, 638.81], alt),
    ]);
    const p = pointsIn(r.ctx.doc, keyAt(1))[0];
    expect([p?.out, p?.smooth]).toEqual([[6, 13.81], true]);
    const angle = (h: Pt) => Math.atan2(h[1], h[0]);
    const off = Math.abs(angle(p?.out ?? [0, 0]) - angle(p?.in ?? [0, 0]));
    expect(Math.abs(off - Math.PI) * (180 / Math.PI)).toBeLessThan(0.5);
    expect(r.outs[1]?.step?.label).toBe("move a handle of key 2");
    // while it is dragged, the hint says the handles stay in line and how to part them
    expect(r.outs[1]?.hover?.words).toBe(SMOOTH_HANDLE_WORDS);
    expect(SMOOTH_HANDLE_WORDS).toBe(
      "Smooth: its handles stay in line · double-click: make it a corner · set Kind to Curve to move them apart",
    );
    // a curve point that is not smooth: its handle alone moves, nothing said of a kind
    const free = {
      ...ctx,
      doc: withOutline(testDoc(), keyAt(1), {
        kind: "ring",
        ring: writeRing(pointsIn(testDoc(), keyAt(1)).map((q, i) => (i === 0 ? { ...q, smooth: false } : q))),
      }),
    };
    const c = drive(pointsTool, free, dragOf([340, 638.81], [346, 638.81]));
    expect(pointsIn(c.ctx.doc, keyAt(1))[0]?.in).toEqual([0, -13.81]);
    expect(c.outs[1]?.hover).toBeUndefined();
  });

  it("a smooth point's one handle beside a straight side: a bend of its curve keeps it along the straight side", () => {
    // key 1 with a smooth point at [180, 600]: arriving straight from [100, 600], leaving as a curve by its one handle
    const ring = [[100, 600], { at: [180, 600], out: [20, 0], smooth: true }, [220, 650], [100, 650]] as const;
    const doc = withOutline(testDoc(), keyAt(0), { kind: "ring", ring: ring as unknown as RingPoint[] });
    // the curve from [180, 600] to [220, 650] grabbed near its start and pulled down
    const before = pointsIn(doc, keyAt(0));
    const side = sideCubic(before, 1);
    const at = cubicPoint(side, 0.25);
    const r = drive(pointsTool, ctxOf(doc, { selection: sel(keyAt(0)) }), dragOf(at, [at[0] - 4, at[1] + 6]));
    const p = pointsIn(r.ctx.doc, keyAt(0))[1];
    expect(p?.smooth).toBe(true);
    // its one handle along the straight side's way (within the hundredths the file holds)
    expect(Math.abs(p?.out[1] ?? 1)).toBeLessThanOrEqual(0.005);
    expect(p?.out[0] ?? 0).toBeGreaterThan(0);
  });

  it("a side: it bends so that the spot grabbed follows the pointer", () => {
    // key 1's top side from [100, 600] to [180, 600], grabbed at its middle and pulled 6 px up
    const r = drive(pointsTool, onKey(0), dragOf([140, 600], [140, 594]));
    const k = pointsIn(r.ctx.doc, keyAt(0));
    const [a, b] = [k[0], k[1]];
    if (a === undefined || b === undefined) throw new Error("key 1's points");
    const [c1, c2]: Pt[] = [
      [a.at[0] + a.out[0], a.at[1] + a.out[1]],
      [b.at[0] + b.in[0], b.at[1] + b.in[1]],
    ];
    const mid: Pt = [
      (a.at[0] + 3 * (c1?.[0] ?? 0) + 3 * (c2?.[0] ?? 0) + b.at[0]) / 8,
      (a.at[1] + 3 * (c1?.[1] ?? 0) + 3 * (c2?.[1] ?? 0) + b.at[1]) / 8,
    ];
    expect(near(mid, [140, 594], 0.02)).toBe(true);
    expect(r.outs[1]?.step?.label).toBe("bend a side of key 1");
  });

  it("a radius dot: the corner rounds, capped at what its sides allow and said so with the radius it stops at", () => {
    // key 1's corner 0 at [100, 600], selected: its dot RADIUS_DOT_PX into its angle
    const ctx = { ...onKey(0), selection: { shapes: [keyAt(0)], nodes: [pointNode(keyAt(0), 0)] } };
    const dot: Pt = [100 + RADIUS_DOT_PX.mouse / Math.SQRT2, 600 + RADIUS_DOT_PX.mouse / Math.SQRT2];
    const r = drive(pointsTool, ctx, dragOf(dot, [dot[0] + 3, dot[1] + 3]));
    const p = pointsIn(r.ctx.doc, keyAt(0))[0];
    expect(p?.r).toBeGreaterThan(0);
    expect(r.outs[1]?.step?.label).toBe("round a corner of key 1");
    // the readout the radius as the file holds it, to hundredths, as the properties show it
    expect(r.outs[1]?.readout?.words).toBe(`${String(p?.r ?? 0)} px`);
    expect(r.outs[2]?.readout).toBeNull();
    const far = drive(pointsTool, ctx, dragOf(dot, [dot[0] + 200, dot[1] + 200]));
    expect(pointsIn(far.ctx.doc, keyAt(0))[0]?.r).toBe(50);
    expect(far.outs[1]?.said).toBe("Radius 50 px (maximum)");
    expect(capWords(6.2)).toBe("Radius 6.2 px (maximum)");
    expect([radiusWords(1.11), radiusWords(6), radiusWords(0.5), radiusWords(12.3456)]).toEqual([
      "1.11 px",
      "6 px",
      "0.5 px",
      "12.35 px",
    ]);
  });

  it("a press soon after a drag of the radius dot is a press of its own: dragged out, the corner rounds to its cap", () => {
    // the dot dragged a little, then pressed again at once where it now stands (the canvas counts a second press so
    // soon and so near a double-click's), and dragged far out
    const ctx = { ...onKey(0), selection: { shapes: [keyAt(0)], nodes: [pointNode(keyAt(0), 0)] } };
    const dot: Pt = [100 + RADIUS_DOT_PX.mouse / Math.SQRT2, 600 + RADIUS_DOT_PX.mouse / Math.SQRT2];
    const first = dragOf(dot, [dot[0] + 3, dot[1] + 3]);
    const at = radiusDotAt(pointsIn(drive(pointsTool, ctx, first).ctx.doc, keyAt(0)), 0, 1);
    if (at === undefined) throw new Error("no radius dot after the first drag");
    const far: Pt = [at[0] + 200, at[1] + 200];
    const r = drive(pointsTool, ctx, [...first, ptr("down", at, { clicks: 2 }), ptr("move", far), ptr("up", far)]);
    // not a double-click on the dot (which makes the corner sharp): the drag, to the cap, said
    expect(r.outs[3]?.step).toBeUndefined();
    expect(pointsIn(r.ctx.doc, keyAt(0))[0]?.r).toBe(50);
    expect(r.outs[4]?.said).toBe("Radius 50 px (maximum)");
  });
});

describe("nothing changes in silence", () => {
  it("a side bent beside a rounded corner says the corner is now curve points, once, at the first move", () => {
    // the power key's top side, from [280, 20] to its rounded corner at [325, 20]
    const r = drive(pointsTool, onKey(3), [
      ptr("down", [300, 20]),
      ptr("move", [300, 16]),
      ptr("move", [300, 14]),
      ptr("up", [300, 14]),
    ]);
    expect(r.outs[1]?.said).toMatch(/^A rounded corner beside the curve became curve points · Undo/);
    expect(r.outs[2]?.said).toBeUndefined();
  });

  it("Delete offers Undo in the hint, for points, shapes and pairs, and leaves the live region to the step", () => {
    const one = drive(pointsTool, { ...onKey(0), selection: { shapes: [keyAt(0)], nodes: [pointNode(keyAt(0), 1)] } }, [
      keyIn("Delete"),
    ]);
    expect(one.outs[0]?.hover?.words).toMatch(/^Delete point \d of key 1 · Undo: Ctrl\+Z$/);
    expect(one.outs[0]?.said).toBeUndefined();
    const pair = drive(pointsTool, onKey(0, true), [keyIn("Delete")]);
    expect(pair.outs[0]?.hover?.words).toBe("Delete 1 and 3 · Undo: Ctrl+Z");
    expect(pair.outs[0]?.said).toBeUndefined();
  });
});

describe("a locked list under the points tool", () => {
  it("leaves the marks of a locked shape selected from the structure alone, and says why", () => {
    const layers = { ...ALL_LAYERS, locked: { ...ALL_LAYERS.locked, keys: true } };
    const ctx = { ...onKey(0), layers };
    // key 1's corner [180, 600]: hovered, pressed and dragged, it stays; a click says why
    const r = drive(pointsTool, ctx, [
      ptr("move", [180, 600], { buttons: 0 }),
      ptr("down", [180, 600]),
      ptr("up", [180, 600]),
      ...dragOf([180, 600], [185, 603]),
    ]);
    expect(r.outs[0]?.hover?.words).toBe("Keys are locked: unlock them in Structure to edit them");
    expect(r.outs[2]?.said).toBe("Keys are locked: unlock them in Structure to edit them");
    expect(r.ctx.selection).toEqual(ctx.selection);
    expect(pointsIn(r.ctx.doc, keyAt(0))[1]?.at).toEqual([180, 600]);
    expect(r.outs.some((o) => o.doc !== undefined)).toBe(false);
  });
});

describe("sides, cursors and taps", () => {
  it("a click on a side selects its two ends, and Shift+L straightens the side so chosen or the one the pointer is over", () => {
    const bent = drive(pointsTool, onKey(0), dragOf([140, 600], [140, 594]));
    // the bent side's spot, a click: its two ends selected; Shift+L: straight again
    const click = drive(pointsTool, bent.ctx, [
      ptr("down", [140, 594]),
      ptr("up", [140, 594]),
      keyIn("L", { shift: true }),
    ]);
    expect(click.outs[1]?.selection?.nodes).toEqual([pointNode(keyAt(0), 0), pointNode(keyAt(0), 1)]);
    expect(pointsIn(click.ctx.doc, keyAt(0))[0]?.out).toEqual([0, 0]);
    // the pointer over the bent side, nothing selected: Shift+L straightens it
    const over = drive(pointsTool, bent.ctx, [ptr("move", [140, 594], { buttons: 0 }), keyIn("L", { shift: true })]);
    expect(over.outs[0]?.hover?.cursor).toBe(BEND_CURSOR);
    expect(over.outs[1]?.step?.label).toBe("straighten a side of key 1");
    expect(pointsIn(over.ctx.doc, keyAt(0))[1]?.in).toEqual([0, 0]);
  });

  it("let go, the hover is where the pointer is, no ring left where the press was, and Shift+L takes that side", () => {
    const r = drive(pointsTool, onKey(0), [...dragOf([140, 600], [140, 594]), keyIn("L", { shift: true })]);
    expect(r.outs[2]?.hover?.target).toMatchObject({ kind: "side", side: 0 });
    // no move since the bend: the side under the pointer straightened
    expect(r.outs[3]?.step?.label).toBe("straighten a side of key 1");
    expect(pointsIn(r.ctx.doc, keyAt(0))[0]?.out).toEqual([0, 0]);
  });

  it("under a finger, a tap right on a radius dot is the dot's, and a tap on a corner then on its dot is no double tap", () => {
    // key 1's corner 0 selected, the marks a finger's size: its dot a finger's distance into its angle
    const ctx = { ...onKey(0), finger: true, selection: { shapes: [keyAt(0)], nodes: [pointNode(keyAt(0), 0)] } };
    const dot: Pt = [100 + RADIUS_DOT_PX.finger / Math.SQRT2, 600 + RADIUS_DOT_PX.finger / Math.SQRT2];
    const finger = { pointer: "touch" as const };
    const r = drive(pointsTool, ctx, [
      ptr("down", [100, 600], finger),
      ptr("up", [100, 600], finger),
      ptr("down", dot, { ...finger, clicks: 2 }),
      ptr("move", [dot[0] + 6, dot[1] + 6], finger),
      ptr("up", [dot[0] + 6, dot[1] + 6], finger),
    ]);
    const p = pointsIn(r.ctx.doc, keyAt(0))[0];
    expect(p?.smooth).toBe(false);
    expect(p?.r).toBeGreaterThan(0);
  });
});

describe("double-clicks and keys", () => {
  it("a double-click turns a corner smooth by the smooth rule; on a side it adds a point, selected", () => {
    const r = drive(pointsTool, onKey(0), dbl([180, 600]));
    const k = pointsIn(r.ctx.doc, keyAt(0));
    const h = smoothRule([100, 600], [180, 600], [180, 650]);
    expect(k[1]?.smooth).toBe(true);
    for (const [got, want] of [
      [k[1]?.in, h?.in],
      [k[1]?.out, h?.out],
    ] as const)
      expect(near(got, want ?? [0, 0], 0.0071)).toBe(true);
    expect(r.outs.at(-1)?.step?.label).toBe("smooth a point of key 1");
    const s = drive(pointsTool, onKey(0), dbl([140, 650]));
    const added = pointsIn(s.ctx.doc, keyAt(0));
    expect(added.length).toBe(5);
    expect(added[3]?.at).toEqual([140, 650]);
    expect(s.ctx.selection.nodes).toEqual([pointNode(keyAt(0), 3)]);
  });

  it("on a side that is its own mirror image, a double-click adds a pair at t and 1 − t, or one point at its middle", () => {
    // the power key is pinned and alone; the cap of up and down is its own partner, its top side from [250, 500] to
    // [350, 500] its own mirror image about x = 300
    const cap = { ...onKey(0, true, { axis: axisUpright(300, 0) }), selection: sel(shapeAt("cap", 0)) };
    const r = drive(pointsTool, cap, dbl([270, 500]));
    const ring = pointsIn(r.ctx.doc, shapeAt("cap", 0)).map((p) => p.at);
    expect(ring.slice(0, 4)).toEqual([
      [250, 500],
      [270, 500],
      [330, 500],
      [350, 500],
    ]);
    const mid = drive(pointsTool, cap, dbl([300, 500]));
    expect(pointsIn(mid.ctx.doc, shapeAt("cap", 0)).length).toBe(5);
  });

  it("Delete takes the points selected out, never below three; with shapes selected, them and their partners", () => {
    const ctx = { ...onKey(0), selection: { shapes: [keyAt(0)], nodes: [pointNode(keyAt(0), 1)] } };
    const r = drive(pointsTool, ctx, [keyIn("Delete")]);
    expect(pointsIn(r.ctx.doc, keyAt(0)).length).toBe(3);
    // the points counted from 1, as a person counts them: point:1 is the second
    expect(r.outs[0]?.step?.label).toBe("delete point 2 of key 1");
    const shapes = drive(pointsTool, onKey(0, true), [keyIn("Delete")]);
    expect(outlineOf(shapes.ctx.doc, keyAt(0))?.kind).toBe("ring");
    // keys 1 and 3 both gone: what was key 2 is now first
    expect(outlineOf(shapes.ctx.doc, keyAt(2))).toBeUndefined();
    expect(shapes.outs[0]?.step?.label).toBe("delete 1 and 3");
  });

  it("the arrows nudge the points selected by 1, 10 and 0.1 px", () => {
    const ctx = { ...onKey(0), selection: { shapes: [keyAt(0)], nodes: [pointNode(keyAt(0), 1)] } };
    const r = drive(pointsTool, ctx, [
      keyIn("ArrowRight"),
      keyIn("ArrowDown", { shift: true }),
      keyIn("ArrowLeft", { alt: true }),
    ]);
    expect(pointsIn(r.ctx.doc, keyAt(0))[1]?.at).toEqual([180.9, 610]);
    // one group, the selection's nudges: the history takes a run of them within a second as one step
    const groups = r.outs.map((o) => o.step?.group);
    expect(new Set(groups).size).toBe(1);
    expect(groups[0]).toMatch(/^nudge:/);
    // an arrow let go ends the run's gesture, for the canvas to say it; another key let go does not
    const up = drive(pointsTool, ctx, [keyIn("ArrowRight", { type: "up" }), keyIn("Delete", { type: "up" })]);
    expect(up.outs.map((o) => o.close)).toEqual([true, undefined]);
  });

  it("an arrow with no point selected nudges the shapes, mirror mode's partners with them, both named", () => {
    const r = drive(pointsTool, onKey(0, true), [keyIn("ArrowRight")]);
    expect(r.outs[0]?.step?.label).toBe("nudge 1 and 3");
    expect(r.outs[0]?.partners).toEqual([keyAt(2)]);
    expect(pointsIn(r.ctx.doc, keyAt(0))[0]?.at).toEqual([101, 600]);
    expect(pointsIn(r.ctx.doc, keyAt(2)).map((p) => p.at)).toContainEqual([419, 600]);
  });

  it("Tab steps through the points and handles; Escape lets go of them, then of the tool", () => {
    const r = drive(pointsTool, onKey(1), [keyIn("Tab"), keyIn("Tab"), keyIn("Tab")]);
    expect(r.ctx.selection.nodes).toEqual([{ shape: keyAt(1), handle: { kind: "out", i: 0 } }]);
    const esc = drive(pointsTool, r.ctx, [keyIn("Escape"), keyIn("Escape")]);
    expect(esc.outs[0]?.selection?.nodes).toEqual([]);
    expect(esc.outs[1]?.tool).toBe("select");
  });

  it("`]` rounds the selected corners by half a pixel; refused in words beside a curve", () => {
    const ctx = { ...onKey(0), selection: { shapes: [keyAt(0)], nodes: [pointNode(keyAt(0), 0)] } };
    const r = drive(pointsTool, ctx, [keyIn("]"), keyIn("]")]);
    expect(pointsIn(r.ctx.doc, keyAt(0))[0]?.r).toBe(1);
    const curve = { ...onKey(1), selection: { shapes: [keyAt(1)], nodes: [pointNode(keyAt(1), 0)] } };
    expect(drive(pointsTool, curve, [keyIn("]")]).outs[0]?.said).toBe("A radius needs two straight sides");
  });

  it("a press on another shape selects it; a marquee selects the points within it", () => {
    const r = drive(pointsTool, onKey(0), [ptr("down", [460, 625]), ptr("up", [460, 625])]);
    expect(r.ctx.selection.shapes).toEqual([keyAt(2)]);
    const m = drive(pointsTool, onKey(0), dragOf([90, 590], [150, 660]));
    expect(m.ctx.selection.nodes).toEqual([pointNode(keyAt(0), 0), pointNode(keyAt(0), 3)]);
  });
});
