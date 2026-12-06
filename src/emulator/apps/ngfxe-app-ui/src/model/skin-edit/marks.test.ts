// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { cubicAt, rounding, type RingPoint } from "../skin/ring";
import type { Outline, Pt } from "./document";
import { hitOf, marksOf, RADIUS_DOT_PX, radiusDotAt, sameHandle, SHORT_HANDLE_PX, type Handle } from "./marks";
import { arcMiddle, readRing, sideCubic, cubicPoint } from "./ring-edit";

/** rh-20 grey `lsk`: four rounded corners. */
const LSK: RingPoint[] = [
  [227.05, 490.25, 4.09],
  [230.59, 557.64, 3.91],
  [160.86, 547.84, 4.32],
  [156.49, 480.07, 3.75],
];

const ring = (r: readonly RingPoint[]): Outline => ({ kind: "ring", ring: r });
const near = (a: Pt, b: Pt, within: number) => Math.hypot(a[0] - b[0], a[1] - b[1]) <= within;

/** A closed fair curve: the uniform cubic B-spline of a square's corners, written as its points and handles. */
function spline(d: readonly Pt[]): RingPoint[] {
  const n = d.length;
  const at = (j: number): Pt => d[((j % n) + n) % n] ?? [0, 0];
  return d.map((_, j) => {
    const [a, b, c] = [at(j - 1), at(j), at(j + 1)];
    const p: Pt = [(a[0] + 4 * b[0] + c[0]) / 6, (a[1] + 4 * b[1] + c[1]) / 6];
    const hin: Pt = [(a[0] + 2 * b[0]) / 3 - p[0], (a[1] + 2 * b[1]) / 3 - p[1]];
    const hout: Pt = [(2 * b[0] + c[0]) / 3 - p[0], (2 * b[1] + c[1]) / 3 - p[1]];
    return { at: [p[0], p[1]], in: [hin[0], hin[1]], out: [hout[0], hout[1]], smooth: true };
  });
}

describe("the marks", () => {
  it("a rounded corner's mark stands on its arc's middle, its radius dot on the bisector once it is selected", () => {
    const points = readRing(LSK);
    const none = marksOf(ring(LSK), { zoom: 4, selected: [] });
    expect(none.map((m) => m.glyph)).toEqual(["rounded", "rounded", "rounded", "rounded"]);
    expect(near(none[0]?.at ?? [0, 0], arcMiddle(points, 0), 0)).toBe(true);
    const one = marksOf(ring(LSK), { zoom: 4, selected: [{ kind: "point", i: 0 }] });
    const dot = one.find((m) => m.glyph === "radius");
    expect(dot?.handle).toEqual({ kind: "radius", i: 0 });
    expect(
      Math.hypot((dot?.at[0] ?? 0) - (none[0]?.at[0] ?? 0), (dot?.at[1] ?? 0) - (none[0]?.at[1] ?? 0)),
    ).toBeCloseTo(RADIUS_DOT_PX.mouse / 4, 9);
    // a finger's marks are larger: the dot further out
    const big = marksOf(ring(LSK), { zoom: 4, selected: [{ kind: "point", i: 0 }], finger: true });
    const far = big.find((m) => m.glyph === "radius");
    expect(
      Math.hypot((far?.at[0] ?? 0) - (none[0]?.at[0] ?? 0), (far?.at[1] ?? 0) - (none[0]?.at[1] ?? 0)),
    ).toBeCloseTo(RADIUS_DOT_PX.finger / 4, 9);
    // on hover too, and never on a point with handles
    expect(
      marksOf(ring(LSK), { zoom: 4, selected: [], hover: { kind: "point", i: 2 } }).some((m) => m.glyph === "radius"),
    ).toBe(true);
    const curve: RingPoint[] = [[0, 0], { at: [10, 0], out: [3, 0] }, [10, 10]];
    expect(radiusDotAt(readRing(curve), 1, 1)).toBeUndefined();
  });

  it("handles show on the points selected and their neighbours; a short one only once selected", () => {
    const r: RingPoint[] = [
      { at: [0, 0], out: [5, 0], smooth: true },
      { at: [20, 0], in: [-5, 0], out: [0.5, 0] },
      [20, 20],
      { at: [0, 20], in: [0, 4] },
    ];
    const none = marksOf(ring(r), { zoom: 1, selected: [] });
    expect(none.every((m) => m.glyph !== "handle")).toBe(true);
    const sel = marksOf(ring(r), { zoom: 1, selected: [{ kind: "point", i: 0 }] });
    const handles = sel.filter((m) => m.glyph === "handle").map((m) => m.handle);
    // point 0's out; point 1's in (its out is 0.5 px, short of 3 screen px); point 3's in
    expect(handles).toEqual([
      { kind: "out", i: 0 },
      { kind: "in", i: 1 },
      { kind: "in", i: 3 },
    ]);
    expect(0.5 * 1).toBeLessThan(SHORT_HANDLE_PX);
    const zoomed = marksOf(ring(r), { zoom: 8, selected: [{ kind: "point", i: 0 }] });
    expect(zoomed.some((m) => sameHandle(m.handle, { kind: "out", i: 1 }))).toBe(true);
    expect(sel.find((m) => m.glyph === "handle")?.from).toEqual([0, 0]);
    // glyphs: a smooth point a circle, a free curve point a square
    expect(none.slice(0, 4).map((m) => m.glyph)).toEqual(["smooth", "corner", "corner", "corner"]);
  });

  it("a fair curve's control points over the points they stand for; a box's corners", () => {
    const d: Pt[] = [
      [0, 0],
      [30, 0],
      [30, 30],
      [0, 30],
    ];
    const marks = marksOf(ring(spline(d)), { zoom: 1, selected: [], controls: true });
    const controls = marks.filter((m) => m.glyph === "control");
    expect(controls.length).toBe(4);
    controls.forEach((m) => {
      const i = m.handle.kind === "control" ? m.handle.i : -1;
      expect(near(m.at, d[i] ?? [9, 9], 0.01)).toBe(true);
    });
    expect(marksOf({ kind: "box", box: [1, 2, 3, 4] }, { zoom: 1, selected: [] }).map((m) => m.at)).toEqual([
      [1, 2],
      [4, 2],
      [4, 6],
      [1, 6],
    ]);
  });
});

describe("what a press takes", () => {
  const r: RingPoint[] = [[0, 0], { at: [20, 0], in: [-2, 0], out: [0, 6] }, [20, 20, 4], [0, 20]];
  const o = ring(r);
  const marks = marksOf(o, { zoom: 1, selected: [{ kind: "point", i: 1 }] });
  const press = (p: Pt) => hitOf(o, marks, p, 6);

  it("points before handles, handles before radius dots, all before sides", () => {
    // point 1 and its in-handle both within reach: the point
    expect(press([19, 0])).toEqual({ kind: "mark", mark: marks[1] });
    // the out-handle alone
    const h = press([20, 6.5]);
    expect(h?.kind === "mark" && h.mark.handle).toEqual({ kind: "out", i: 1 });
    // nothing near but a side: the straight side 3 → 0 at its middle
    const s = press([1, 10]);
    expect(s?.kind).toBe("side");
    expect(s?.kind === "side" && s.side).toBe(3);
    expect(s?.kind === "side" && s.t).toBeCloseTo(0.5, 6);
  });

  it("a curved side by its parameter, a rounded corner's arc by its own", () => {
    const c = sideCubic(readRing(r), 0);
    const spot = cubicPoint(c, 0.4);
    const s = press([spot[0], spot[1] + 1]);
    expect(s?.kind === "side" && s.side).toBe(0);
    expect(s?.kind === "side" && Math.abs(s.t - 0.4)).toBeLessThan(0.02);
    // lsk's first corner's arc, a fifth along it: away from the corner's mark (its arc's middle)
    const lsk = ring(LSK);
    const arc = rounding(LSK, 0)?.cubic;
    if (arc === undefined) throw new Error("lsk's corner 0 is drawn rounded");
    const onArc = cubicAt(arc, 0.2);
    const a = hitOf(lsk, marksOf(lsk, { zoom: 8, selected: [] }), onArc, 0.75);
    expect(a?.kind).toBe("arc");
    expect(a?.kind === "arc" && a.point).toBe(0);
    expect(a?.kind === "arc" && Math.abs(a.t - 0.2)).toBeLessThan(0.02);
    expect(press([40, 40])).toBeUndefined();
  });

  it("handle kinds name their point", () => {
    const all: Handle[] = [
      { kind: "point", i: 1 },
      { kind: "in", i: 1 },
      { kind: "radius", i: 1 },
    ];
    expect(sameHandle(all[0] ?? { kind: "point", i: 0 }, { kind: "point", i: 1 })).toBe(true);
    expect(sameHandle(all[0] ?? { kind: "point", i: 0 }, { kind: "in", i: 1 })).toBe(false);
    expect(sameHandle({ kind: "corner", corner: "nw" }, { kind: "corner", corner: "nw" })).toBe(true);
  });
});
