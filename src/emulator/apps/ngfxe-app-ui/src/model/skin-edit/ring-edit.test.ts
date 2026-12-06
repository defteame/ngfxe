// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { cubicAt, pieces, rounding, type RingPoint } from "../skin/ring";
import {
  arcMiddle,
  bendSide,
  bendWeight,
  boxRing,
  cornerAt,
  cubicPoint,
  deletePoints,
  ellipseRing,
  hundredth,
  inLineAgain,
  isRefused,
  KAPPA,
  kindOf,
  mapRing,
  moveHandle,
  movePoint,
  penRing,
  RADIUS_NEEDS,
  radiusCap,
  reachOf,
  readPoint,
  readRing,
  reshape,
  scaleRing,
  setRadius,
  sideCubic,
  smoothBreak,
  smoothRule,
  splitCorner,
  splitSide,
  straightenSide,
  toggleKind,
  turnRing,
  unrounded,
  writePoint,
  writeRing,
  type EditOut,
  type Edited,
  type EditPoint,
  type Pt,
} from "./ring-edit";

/** rh-20 grey `lsk` as /5 writes it: four rounded corners. */
const LSK: RingPoint[] = [
  [227.05, 490.25, 4.09],
  [230.59, 557.64, 3.91],
  [160.86, 547.84, 4.32],
  [156.49, 480.07, 3.75],
];

const near = (a: Pt, b: Pt, within: number) => Math.hypot(a[0] - b[0], a[1] - b[1]) <= within;

function ok(e: EditOut): Edited {
  if (isRefused(e)) throw new Error(`refused: ${e.refused}`);
  return e;
}

/** The drawing of a ring sampled finely: each piece at 64 steps. */
function sampled(ring: readonly RingPoint[]): Pt[] {
  const out: Pt[] = [];
  for (const p of pieces(ring)) {
    if (p.kind === "line") {
      for (let k = 0; k <= 64; k++)
        out.push([p.a[0] + ((p.b[0] - p.a[0]) * k) / 64, p.a[1] + ((p.b[1] - p.a[1]) * k) / 64]);
    } else {
      for (let k = 0; k <= 64; k++) out.push(cubicAt(p.p, k / 64));
    }
  }
  return out;
}

/** How far the drawing `b` strays from the drawing `a` at worst (each of b's samples to a's nearest). */
function strays(a: readonly RingPoint[], b: readonly RingPoint[]): number {
  const sa = sampled(a);
  let worst = 0;
  for (const q of sampled(b)) {
    let best = Infinity;
    for (let k = 1; k < sa.length; k++) {
      const p0 = sa[k - 1];
      const p1 = sa[k];
      if (p0 === undefined || p1 === undefined) continue;
      const d: Pt = [p1[0] - p0[0], p1[1] - p0[1]];
      const l = d[0] * d[0] + d[1] * d[1];
      const t = l === 0 ? 0 : Math.max(0, Math.min(1, ((q[0] - p0[0]) * d[0] + (q[1] - p0[1]) * d[1]) / l));
      best = Math.min(best, Math.hypot(q[0] - p0[0] - t * d[0], q[1] - p0[1] - t * d[1]));
    }
    worst = Math.max(worst, best);
  }
  return worst;
}

describe("points read and written", () => {
  it("reads every spelling and writes the canonical one, to hundredths", () => {
    expect(readPoint([1, 2])).toEqual({ at: [1, 2], in: [0, 0], out: [0, 0], r: 0, smooth: false });
    expect(readPoint([1, 2, 3])).toMatchObject({ at: [1, 2], r: 3 });
    expect(readPoint({ at: [1, 2], out: [3, 4], smooth: true })).toEqual({
      at: [1, 2],
      in: [0, 0],
      out: [3, 4],
      r: 0,
      smooth: true,
    });
    expect(writePoint({ at: [1.234, 5.675], in: [0, 0], out: [0, 0], r: 0, smooth: true })).toEqual([1.23, 5.68]);
    expect(writePoint({ at: [1, 2], in: [0.001, 0], out: [2, -0.004], r: 0, smooth: true })).toEqual({
      at: [1, 2],
      out: [2, 0],
      smooth: true,
    });
    expect(writePoint({ at: [-0.004, 2], in: [0, 0], out: [0, 0], r: 0.004, smooth: false })).toEqual([0, 2]);
    expect(Object.is((writePoint(cornerAt([-0.001, 0])) as number[])[0], -0)).toBe(false);
    expect(hundredth(-2.255)).toBe(-2.26);
    expect(writeRing(readRing(LSK))).toEqual(LSK);
  });

  it("names a point's kind as its mark does", () => {
    expect(kindOf(readPoint([1, 2]))).toBe("corner");
    expect(kindOf(readPoint([1, 2, 3]))).toBe("rounded");
    expect(kindOf(readPoint({ at: [1, 2], out: [1, 0], smooth: true }))).toBe("smooth");
    expect(kindOf(readPoint({ at: [1, 2], out: [1, 0] }))).toBe("curve");
    expect(kindOf(readPoint({ at: [1, 2], smooth: true }))).toBe("corner");
  });
});

describe("the smooth rule", () => {
  it("gives three points in a line a straight curve, its handles a third of each side", () => {
    const h = smoothRule([0, 0], [10, 0], [30, 0]);
    expect(h?.in[0]).toBeCloseTo(-10 / 3, 12);
    expect(h?.in[1]).toBeCloseTo(0, 12);
    expect(h?.out[0]).toBeCloseTo(20 / 3, 12);
    expect(smoothRule([0, 0], [0, 0], [3, 0])).toBeUndefined();
  });

  it("gives points clicked evenly on a circle that circle, within 0.03 % of its radius", () => {
    const [cx, cy, r] = [431, 562, 10];
    for (const n of [4, 6, 8]) {
      const drawn = Array.from({ length: n }, (_, i) => ({
        at: [cx + r * Math.cos((2 * Math.PI * i) / n), cy + r * Math.sin((2 * Math.PI * i) / n)] as Pt,
        smooth: true,
      }));
      const ring = writeRing(penRing(drawn).points);
      let worst = 0;
      for (const p of sampled(ring)) worst = Math.max(worst, Math.abs(Math.hypot(p[0] - cx, p[1] - cy) - r));
      expect(worst / r).toBeLessThan(0.0003);
    }
  });
});

describe("rounded corners", () => {
  it("reach and handles of a quarter turn: t = r, h = 0.5523 r", () => {
    const q = reachOf([0, 10], [0, 0], [10, 0], 4);
    expect(q?.t).toBeCloseTo(4, 12);
    expect(q?.h).toBeCloseTo(4 * KAPPA, 12);
    expect(reachOf([0, 0], [5, 0], [10, 0], 4)).toBeUndefined();
  });

  it("a corner written as its tangent points draws the same, within 0.0072 px", () => {
    for (let i = 0; i < LSK.length; i++) {
      const e = unrounded(readRing(LSK), [i]);
      expect(e.points.length).toBe(5);
      expect(e.unrounded).toEqual([i]);
      expect(e.added).toEqual([i + 1]);
      const written = writeRing(e.points);
      expect(strays(LSK, written)).toBeLessThan(0.0072);
      expect(strays(written, LSK)).toBeLessThan(0.0072);
      // its cubic the crate's corner cubic, to the hundredths it is written in
      const c = rounding(LSK, i)?.cubic;
      const side = sideCubic(readRing(written), i);
      // a control point is a position and a handle, each to hundredths
      for (let k = 0; k < 4; k++) expect(near(side[k] ?? [0, 0], c?.[k] ?? [9, 9], 0.0142)).toBe(true);
    }
  });

  it("the radius dot's cap: what both sides allow beside their other ends' reaches, toward zero", () => {
    const square = boxRing([0, 0, 10, 10]);
    expect(radiusCap(square, 0)).toBe(10);
    const one = ok(setRadius(square, 1, 4)).points;
    expect(radiusCap(one, 0)).toBe(6);
    expect(ok(setRadius(one, 0, 99)).points[0]?.r).toBe(6);
    expect(ok(setRadius(one, 0, 3.999)).points[0]?.r).toBe(3.99);
    expect(ok(setRadius(one, 1, 0)).points[1]).toEqual(cornerAt([10, 0]));
    // a curve beside it: refused in words
    const curve = ok(bendSide(square, 0, 0.5, [5, -2])).points;
    expect(setRadius(curve, 1, 2)).toEqual({ refused: RADIUS_NEEDS });
  });

  it("the arc's middle sits on the bisector, where the rounded edge passes", () => {
    const one = ok(setRadius(boxRing([0, 0, 20, 20]), 0, 4)).points;
    const m = arcMiddle(one, 0);
    const d = 4 - 4 / Math.SQRT2;
    expect(near(m, [d, d], 1e-3)).toBe(true);
  });
});

describe("dragging", () => {
  it("a point carries its handles with it", () => {
    const ring = readRing([[0, 0], { at: [10, 0], in: [-2, 0], out: [2, 1] }, [10, 10]]);
    const moved = movePoint(ring, 1, [12, 3]).points[1];
    expect(moved).toMatchObject({ at: [12, 3], in: [-2, 0], out: [2, 1] });
  });

  it("a smooth point's other handle turns to stay in line and keeps its length", () => {
    const ring = readRing([[0, 0], { at: [10, 0], in: [-4, 0], out: [2, 0], smooth: true }, [10, 10]]);
    const p = moveHandle(ring, 1, "out", [10, 3]).points[1];
    expect(p?.out).toEqual([0, 3]);
    expect(p?.in[0]).toBeCloseTo(0, 12);
    expect(p?.in[1]).toBeCloseTo(-4, 12);
    // Shift: 15° steps
    const s = moveHandle(ring, 1, "out", [13, 1], true).points[1];
    expect(Math.atan2(s?.out[1] ?? 0, s?.out[0] ?? 0) * (180 / Math.PI)).toBeCloseTo(15, 9);
    // a straight side behind it: the handle stays in line with that side
    const line = readRing([[0, 0], { at: [10, 0], out: [2, 0], smooth: true }, [10, 10]]);
    expect(moveHandle(line, 1, "out", [14, 3]).points[1]?.out).toEqual([4, 0]);
  });

  it("a side bends so that the grabbed spot follows the pointer, by the bend's weights", () => {
    expect(bendWeight(0.1)).toBe(0);
    expect(bendWeight(0.5)).toBe(0.5);
    expect(bendWeight(0.9)).toBe(1);
    const tri = readRing([
      [0, 0],
      [30, 0],
      [15, 20],
    ]);
    for (const t of [0.1, 0.5, 0.9]) {
      const e = bendSide(tri, 0, t, [30 * t, -6]);
      const c = sideCubic(e.points, 0);
      const tt = Math.min(1 - 1e-3, Math.max(1e-3, t));
      expect(near([c[0][0], c[0][1]], [0, 0], 0)).toBe(true);
      // the grabbed spot where the pointer is
      const u = 1 - tt;
      const at: Pt = [
        u * u * u * c[0][0] + 3 * u * u * tt * c[1][0] + 3 * u * tt * tt * c[2][0] + tt * tt * tt * c[3][0],
        u * u * u * c[0][1] + 3 * u * u * tt * c[1][1] + 3 * u * tt * tt * c[2][1] + tt * tt * tt * c[3][1],
      ];
      expect(near(at, [30 * t, -6], 1e-9)).toBe(true);
      // t ≤ 1/6 moves the first handle alone, t ≥ 5/6 the second
      if (t === 0.1) expect(e.points[1]?.in).toEqual([-10, 0]);
      if (t === 0.9) expect(e.points[0]?.out).toEqual([10, 0]);
      // nothing else moved
      expect(e.points[2]).toEqual(tri[2]);
    }
  });

  it("a side beside a rounded corner: the corner written as its tangent points first, the rest drawn as it was", () => {
    const e = bendSide(readRing(LSK), 0, 0.5, [229.5, 524]);
    expect(e.unrounded).toEqual([0, 1]);
    expect(e.points.length).toBe(6);
    // the bent side runs from corner 0's second tangent point to corner 1's first
    const c = sideCubic(e.points, 1);
    const r0 = rounding(LSK, 0)?.cubic[3] ?? [0, 0];
    const r1 = rounding(LSK, 1)?.cubic[0] ?? [0, 0];
    expect(near(c[0], r0, 1e-9)).toBe(true);
    expect(near(c[3], r1, 1e-9)).toBe(true);
    // the two other corners as they were
    expect(e.points[e.map[2] ?? -1]).toEqual(readPoint(LSK[2] ?? [0, 0]));
    expect(e.points[e.map[3] ?? -1]).toEqual(readPoint(LSK[3] ?? [0, 0]));
  });

  it("a smooth end keeps its other handle in line as the side bends; Shift+L straightens it", () => {
    const ring = readRing([{ at: [0, 0], in: [0, 4], out: [3, 0], smooth: true }, [30, 0], [15, 20]]);
    const e = bendSide(ring, 0, 0.3, [9, -5]);
    const p = e.points[0] ?? cornerAt([0, 0]);
    expect(Math.abs(p.in[0] * p.out[1] - p.in[1] * p.out[0])).toBeLessThan(1e-9);
    expect(Math.hypot(p.in[0], p.in[1])).toBeCloseTo(4, 12);
    const back = straightenSide(e.points, 0).points;
    expect(back[0]?.out).toEqual([0, 0]);
    expect(back[1]?.in).toEqual([0, 0]);
  });
});

describe("double-clicks", () => {
  it("a corner becomes smooth by the smooth rule, and back; a free curve point turns smooth along its longer handle", () => {
    const ring = readRing([
      [0, 0],
      [10, 0],
      [20, 10],
      [0, 10],
    ]);
    const s = ok(toggleKind(ring, 1)).points[1];
    const rule = smoothRule([0, 0], [10, 0], [20, 10]);
    expect(s).toMatchObject({ at: [10, 0], smooth: true, in: rule?.in, out: rule?.out });
    expect(ok(toggleKind(ok(toggleKind(ring, 1)).points, 1)).points[1]).toEqual(cornerAt([10, 0]));
    const free = readRing([[0, 0], { at: [10, 0], in: [-1, -1], out: [4, 0] }, [20, 10]]);
    const f = ok(toggleKind(free, 1)).points[1];
    expect(f?.out).toEqual([4, 0]);
    expect(f?.in[0]).toBeCloseTo(-Math.SQRT2, 12);
    expect(f?.smooth).toBe(true);
  });

  it("a rounded corner made smooth drops its radius; a rounded neighbour is written as its tangent points", () => {
    const e = ok(toggleKind(readRing(LSK), 1));
    expect(e.unrounded).toEqual([0, 2]);
    const p = e.points[e.map[1] ?? -1];
    expect(p?.smooth).toBe(true);
    expect(p?.r).toBe(0);
    expect(p?.at).toEqual([230.59, 557.64]);
  });

  it("a side splits: a line at a corner on it, a curve by de Casteljau with nothing else moving", () => {
    const tri = readRing([
      [0, 0],
      [30, 0],
      [15, 20],
    ]);
    const line = ok(splitSide(tri, 0, 0.5));
    expect(line.points[1]).toEqual(cornerAt([15, 0]));
    expect(line.map).toEqual([0, 2, 3]);
    expect(line.added).toEqual([1]);
    const bent = bendSide(tri, 0, 0.5, [15, -6]).points;
    const split = ok(splitSide(bent, 0, 0.3)).points;
    expect(split[1]?.smooth).toBe(true);
    const before = writeRing(bent);
    // the curve drawn the same, before rounding to hundredths
    const c = sideCubic(bent, 0);
    const c1 = sideCubic(split, 0);
    const c2 = sideCubic(split, 1);
    for (let k = 0; k <= 20; k++) {
      const t = k / 20;
      const q = t <= 0.3 ? cubicPoint(c1, t / 0.3) : cubicPoint(c2, (t - 0.3) / 0.7);
      expect(near(q, cubicPoint(c, t), 1e-9)).toBe(true);
    }
    expect(strays(before, writeRing(split))).toBeLessThan(0.01);
  });

  it("a rounded corner's arc splits once the corner is written as its tangent points", () => {
    const e = ok(splitCorner(readRing(LSK), 0, 0.5));
    expect(e.points.length).toBe(6);
    expect(e.points[1]?.smooth).toBe(true);
    expect(strays(LSK, writeRing(e.points))).toBeLessThan(0.0072);
  });
});

describe("Delete", () => {
  it("takes a point out, its neighbours keeping their handles; never below three points", () => {
    const ring = readRing([[0, 0], { at: [10, 0], out: [2, 2] }, [20, 0], { at: [20, 10], in: [1, -1] }, [0, 10]]);
    const e = ok(deletePoints(ring, [2]));
    expect(e.points.length).toBe(4);
    expect(e.points[1]).toEqual(ring[1]);
    expect(e.points[2]).toEqual(ring[3]);
    expect(e.map).toEqual([0, 1, -1, 2, 3]);
    expect(
      deletePoints(
        readRing([
          [0, 0],
          [1, 0],
          [0, 1],
        ]),
        [0],
      ),
    ).toEqual({
      refused: "An outline needs 3 points at least",
    });
  });

  it("a rounded corner left beside a curve is written as its tangent points first", () => {
    const ring = readRing([[0, 0, 2], [10, 0], { at: [10, 10], in: [0, -3] }, [0, 10]]);
    const e = ok(deletePoints(ring, [1]));
    expect(e.unrounded).toEqual([0]);
    expect(e.points.every((p) => p.r === 0)).toBe(true);
  });
});

describe("shapes drawn whole", () => {
  it("a box, a rounded box capped at half its side, a circle and an ellipse", () => {
    expect(writeRing(boxRing([1, 2, 10, 4]))).toEqual([
      [1, 2],
      [11, 2],
      [11, 6],
      [1, 6],
    ]);
    expect(boxRing([0, 0, 10, 4], 3).every((p) => p.r === 2)).toBe(true);
    expect(writeRing(ellipseRing([0, 0, 20, 20]))).toEqual([
      [0, 0, 10],
      [20, 0, 10],
      [20, 20, 10],
      [0, 20, 10],
    ]);
    const e = writeRing(ellipseRing([0, 0, 40, 20]));
    expect(e[0]).toEqual({ at: [20, 0], in: [-11.05, 0], out: [11.05, 0], smooth: true });
    expect(KAPPA).toBeCloseTo(0.5523, 4);
  });
});

describe("a whole outline mapped", () => {
  it("each handle is its mapped tip less its mapped point; radii scale with a uniform scale", () => {
    const ring = readRing([[0, 0, 2], [10, 0], { at: [10, 10], in: [0, -3], out: [-2, 1] }]);
    const mirrored = mapRing(
      ring,
      (p) => [-p[0], p[1]],
      () => 1,
    );
    expect(mirrored[2]).toMatchObject({ at: [-10, 10], in: [0, -3], out: [2, 1] });
    const turned = turnRing(ring, [0, 0], Math.PI / 2);
    expect(near(turned[1]?.at ?? [0, 0], [0, 10], 1e-12)).toBe(true);
    expect(turned[0]?.r).toBe(2);
    expect(scaleRing(ring, [0, 0], 2, 2).points[0]?.r).toBe(4);
    const stretched = scaleRing(ring, [0, 0], 2, 1);
    expect(stretched.unrounded).toEqual([0]);
    expect(stretched.points.every((p) => p.r === 0)).toBe(true);
  });
});

/** A curve point: its position, its handles (`[0, 0]` none) and whether it is smooth. */
const cp = (at: Pt, hin: Pt, hout: Pt, smooth = true): EditPoint => ({ at, in: hin, out: hout, r: 0, smooth });

/** In degrees, how far apart a point's drawn tangents stand. */
const apart = (points: readonly EditPoint[], i: number) => ((smoothBreak(points, i) ?? NaN) * 180) / Math.PI;

describe("a smooth point kept in line", () => {
  // a ring: a smooth point at [50, 0] between a corner at [0, 0] and one at [100, 0], and one below
  const ring = (p: EditPoint): EditPoint[] => [readPoint([0, 0]), p, readPoint([100, 0]), readPoint([50, 80])];

  it("says how far apart a smooth point's tangents stand: its two handles, or its one and the other side's", () => {
    expect(apart(ring(cp([50, 0], [-10, 0], [10, 0])), 1)).toBeCloseTo(0, 9);
    expect(apart(ring(cp([50, 0], [-10, 0], [10, 10])), 1)).toBeCloseTo(45, 9);
    // one handle, the side before it straight from [0, 0]: in line along it, or 45° off
    expect(apart(ring(cp([50, 0], [0, 0], [10, 0])), 1)).toBeCloseTo(0, 9);
    expect(apart(ring(cp([50, 0], [0, 0], [10, -10])), 1)).toBeCloseTo(45, 9);
    // not smooth, or no handle: none
    expect(smoothBreak(ring(cp([50, 0], [-10, 0], [10, 10], false)), 1)).toBeUndefined();
    expect(smoothBreak(ring(readPoint([50, 0])), 1)).toBeUndefined();
  });

  it("puts a smooth point a gesture turned out of line back: the handle changed leads, both changed meet in the middle", () => {
    const before = ring(cp([50, 0], [-10, 0], [10, 0]));
    // the out handle alone changed (to 45° up): the in handle turns to it, keeping its length
    const one = inLineAgain(before, {
      points: ring(cp([50, 0], [-10, 0], [10, -10])),
      map: [0, 1, 2, 3],
      added: [],
      unrounded: [],
    });
    expect(apart(one.points, 1)).toBeCloseTo(0, 6);
    expect(near(one.points[1]?.out ?? [0, 0], [10, -10], 1e-9)).toBe(true);
    expect(near(one.points[1]?.in ?? [0, 0], [-10 / Math.SQRT2, 10 / Math.SQRT2], 1e-9)).toBe(true);
    // both changed (a reshape's two weights): each turned to their middle way, its length kept
    const both = inLineAgain(before, {
      points: ring(cp([50, 0], [-10, 2], [10, 4])),
      map: [0, 1, 2, 3],
      added: [],
      unrounded: [],
    });
    expect(apart(both.points, 1)).toBeCloseTo(0, 6);
    expect(Math.hypot(...(both.points[1]?.in ?? [0, 0]))).toBeCloseTo(Math.hypot(-10, 2), 9);
    expect(Math.hypot(...(both.points[1]?.out ?? [0, 0]))).toBeCloseTo(Math.hypot(10, 4), 9);
  });

  it("keeps a smooth point's one handle along the other side's tangent as its neighbour moves", () => {
    // a smooth point at [50, 0] with an out handle along the straight side from [0, 0]; [0, 0] moved up to [0, -20]
    const before = ring(cp([50, 0], [0, 0], [20, 0]));
    const moved = before.map((p, i) => (i === 0 ? { ...p, at: [0, -20] as Pt } : p));
    const e = inLineAgain(before, { points: moved, map: [0, 1, 2, 3], added: [], unrounded: [] });
    expect(apart(e.points, 1)).toBeCloseTo(0, 6);
    // along the side from [0, -20] to [50, 0], what of the handle ran that way
    const way: Pt = [50 / Math.hypot(50, 20), 20 / Math.hypot(50, 20)];
    const want = 20 * way[0];
    expect(near(e.points[1]?.out ?? [0, 0], [way[0] * want, way[1] * want], 1e-9)).toBe(true);
  });

  it("leaves a smooth point out of line before the gesture as it is, and one the gesture left no further out", () => {
    const off = ring(cp([50, 0], [-10, 0], [10, -5]));
    // the corner below moved: nothing of the smooth point changed, its 26.6° kept
    const moved = off.map((p, i) => (i === 3 ? { ...p, at: [50, 90] as Pt } : p));
    const e = inLineAgain(off, { points: moved, map: [0, 1, 2, 3], added: [], unrounded: [] });
    expect(e.points[1]).toBe(moved[1]);
    expect(apart(e.points, 1)).toBeCloseTo(26.57, 2);
  });

  it("drags a smooth point's one handle along a curve's tangent beside it, as along a straight side", () => {
    // the side arriving at [50, 0] a curve: [0, 0]'s out handle [10, 10] makes its drawn tangent from [10, 10]
    const points = [
      cp([0, 0], [0, 0], [10, 10], false),
      cp([50, 0], [0, 0], [20, 0]),
      readPoint([100, 0]),
      readPoint([50, 80]),
    ];
    const e = moveHandle(points, 1, "out", [70, 20]);
    expect(apart(e.points, 1)).toBeCloseTo(0, 6);
  });

  it("keeps a smooth point in line through a reshape that pulls its two handles by two weights", () => {
    // a smooth curve point between two corners, its handles along x; the stretch pulled up near its out handle
    const before = ring(cp([50, 0], [-20, 0], [20, 0]));
    const pulled = reshape(before, 1, 0.3, [0, -10], 60);
    expect(apart(pulled.points, 1)).toBeGreaterThan(1);
    expect(apart(inLineAgain(before, pulled).points, 1)).toBeCloseTo(0, 6);
  });
});

describe("Reshape (W)", () => {
  it("moves the grabbed spot's points by the drag, falling off along the outline by a cosine", () => {
    const ring = boxRing([0, 0, 100, 100]);
    // grabbed at point 1 itself (the start of side 1)
    const e = reshape(ring, 1, 0, [0, -10], 50);
    expect(e.points[1]?.at).toEqual([100, -10]);
    expect(e.points[3]).toEqual(ring[3]);
    // at half the reach, half the move
    const half = reshape(ring, 0, 0.75, [0, -10], 50).points[1];
    expect(half?.at[1]).toBeCloseTo(-5, 12);
  });
});

describe("the Pen", () => {
  it("places corners where clicked, or with a radius so that each rounding passes under its click", () => {
    const clicks = [
      { at: [0, 0] as Pt, smooth: false },
      { at: [20, 0] as Pt, smooth: false },
      { at: [20, 20] as Pt, smooth: false },
      { at: [0, 20] as Pt, smooth: false },
    ];
    expect(writeRing(penRing(clicks).points)).toEqual([
      [0, 0],
      [20, 0],
      [20, 20],
      [0, 20],
    ]);
    const rounded = penRing(clicks, 4).points;
    rounded.forEach((p, i) => {
      expect(p.r).toBe(4);
      expect(near(arcMiddle(rounded, i), clicks[i]?.at ?? [0, 0], 1e-9)).toBe(true);
    });
  });

  it("gives a smooth point its handles from its neighbours, and writes a rounded corner beside it as tangent points", () => {
    const drawn = [
      { at: [0, 0] as Pt, smooth: false },
      { at: [20, -5] as Pt, smooth: true },
      { at: [40, 0] as Pt, smooth: false },
      { at: [20, 30] as Pt, smooth: false },
    ];
    const e = penRing(drawn, 3);
    const smooth = e.points[e.map[1] ?? -1];
    expect(smooth?.smooth).toBe(true);
    expect(smooth?.out).toEqual(smoothRule([0, 0], [20, -5], [40, 0])?.out);
    expect(e.unrounded).toEqual([0, 2]);
  });
});
