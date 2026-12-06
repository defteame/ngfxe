// SPDX-License-Identifier: MPL-2.0
// Fair curves (`./runs.ts`): a ring written from a uniform B-spline's control points reads back as one closed run with
// those control points; creases, moved controls and open runs' ends.

import { describe, expect, it } from "vitest";

import type { RingPoint } from "../skin/ring";
import { movedControl, runAt, runsOf } from "./runs";
import type { Pt } from "./document";

const h = (x: number) => Math.round(x * 100) / 100;

/** A ring written from the control points `c` of a closed uniform cubic B-spline (each point and handle by the rule),
 *  in hundredths. */
function splineRing(c: readonly Pt[]): RingPoint[] {
  const k = c.length;
  const at = (j: number): Pt => c[((j % k) + k) % k] ?? [0, 0];
  return c.map((_, j) => {
    const a: Pt = [(at(j - 1)[0] + 4 * at(j)[0] + at(j + 1)[0]) / 6, (at(j - 1)[1] + 4 * at(j)[1] + at(j + 1)[1]) / 6];
    const tin: Pt = [(at(j - 1)[0] + 2 * at(j)[0]) / 3, (at(j - 1)[1] + 2 * at(j)[1]) / 3];
    const tout: Pt = [(2 * at(j)[0] + at(j + 1)[0]) / 3, (2 * at(j)[1] + at(j + 1)[1]) / 3];
    return {
      at: [h(a[0]), h(a[1])],
      in: [h(tin[0] - a[0]), h(tin[1] - a[1])],
      out: [h(tout[0] - a[0]), h(tout[1] - a[1])],
      smooth: true,
    };
  });
}

/** Eight control points round an oval key. */
const C: Pt[] = [
  [100, 40],
  [140, 50],
  [160, 80],
  [150, 120],
  [110, 140],
  [70, 120],
  [60, 80],
  [70, 50],
];

const near = (a: readonly Pt[], b: readonly Pt[], tol = 0.02) =>
  a.length === b.length &&
  a.every((p, i) => Math.abs(p[0] - (b[i]?.[0] ?? NaN)) <= tol && Math.abs(p[1] - (b[i]?.[1] ?? NaN)) <= tol);

describe("fair curves on /5", () => {
  it("reads a ring written from a closed uniform B-spline back as one closed run, its control points those", () => {
    const runs = runsOf(splineRing(C));
    expect(runs).toHaveLength(1);
    const [run] = runs;
    expect(run?.closed).toBe(true);
    expect(near(run?.controls ?? [], C)).toBe(true);
  });

  it("cuts a run at a crease: an open run, its ends standing over the points it ends at", () => {
    const ring = splineRing(C);
    ring[0] = [h(100), h(46)];
    const runs = runsOf(ring);
    expect(runs).toHaveLength(1);
    const [run] = runs;
    expect([run?.first, run?.last, run?.closed]).toEqual([2, 6, false]);
    // controls over points 1 … 7: the ends over 1 and 7, read from the end sides
    expect(near(run?.controls ?? [], C.slice(1, 8))).toBe(true);
    expect(runAt(ring, 1)).toBeUndefined();
    expect(runAt(ring, 2)?.k).toBe(1);
    expect(runAt(ring, 6)?.k).toBe(5);
  });

  it("moves a control point: only the points it reaches rewritten, the run kept, the control where it was led", () => {
    const ring = splineRing(C);
    const [run] = runsOf(ring);
    if (run === undefined) throw new Error("no run");
    const to: Pt = [158, 118];
    const moved = movedControl(ring, run, 3, to);
    if (moved === null) throw new Error("refused");
    // points 2, 3 and 4 rewritten; the rest the same objects
    for (const i of [0, 1, 5, 6, 7]) expect(moved[i]).toBe(ring[i]);
    for (const i of [2, 3, 4]) expect(moved[i]).not.toEqual(ring[i]);
    const [again] = runsOf(moved);
    expect(again?.closed).toBe(true);
    expect(
      near(
        again?.controls ?? [],
        C.map((p, j) => (j === 3 ? to : p)),
      ),
    ).toBe(true);
    // every point of a run stays smooth
    for (const i of [2, 3, 4]) expect((moved[i] as { smooth?: boolean }).smooth).toBe(true);
  });

  it("keeps an open run's ends: they do not move, and keep their positions and their handles away from the run", () => {
    const ring = splineRing(C);
    ring[0] = [100, 46];
    const [run] = runsOf(ring);
    if (run === undefined) throw new Error("no run");
    expect(movedControl(ring, run, 0, [0, 0])).toBeNull();
    expect(movedControl(ring, run, run.controls.length - 1, [0, 0])).toBeNull();
    // the first control past the end moved: point 1 (the end) keeps its place and its in-handle; the run stays one
    const moved = movedControl(ring, run, 1, [145, 55]);
    if (moved === null) throw new Error("refused");
    const end = moved[1] as { at: Pt; in?: Pt };
    const was = ring[1] as { at: Pt; in?: Pt };
    expect(end.at).toEqual(was.at);
    expect(end.in).toEqual(was.in);
    const [again] = runsOf(moved);
    expect([again?.first, again?.last]).toEqual([2, 6]);
    expect(moved[0]).toBe(ring[0]);
  });

  it("finds no run on a ring of corners, or on curves that are no uniform spline", () => {
    expect(
      runsOf([
        [0, 0],
        [10, 0],
        [10, 10],
        [0, 10],
      ]),
    ).toEqual([]);
    const bent: RingPoint[] = [
      { at: [0, 0], in: [0, -5], out: [0, 5] },
      { at: [10, 10], in: [-9, 0], out: [1, 0] },
      { at: [20, 0], in: [0, 3], out: [0, -8] },
    ];
    expect(runsOf(bent)).toEqual([]);
  });
});
