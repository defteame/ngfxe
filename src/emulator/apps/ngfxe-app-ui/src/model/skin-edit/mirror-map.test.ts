// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { axisMirror, axisUpright, type Axis } from "./axis";
import {
  answerPoint,
  answerSide,
  answerWhich,
  answers,
  imageOf,
  localScale,
  matchPair,
  matchSelf,
  mirrorImage,
  writtenAsImage,
  type Answer,
} from "./mirror-map";
import { boxRing, readRing, type EditPoint, type Pt } from "./ring-edit";

/** An upright axis at x = 100. */
const AXIS = axisUpright(100, 0);
const near = (a: Pt, b: Pt, within: number) => Math.hypot(a[0] - b[0], a[1] - b[1]) <= within;
const lerp = (a: Pt, b: Pt, t: number): Pt => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
const at = (p: readonly EditPoint[], i: number): Pt => p[i]?.at ?? [NaN, NaN];

function answered(m: ReturnType<typeof matchPair>): Answer {
  if (!answers(m)) throw new Error(`no answer: ${JSON.stringify(m)}`);
  return m;
}

describe("the map", () => {
  it("a handle is its mapped tip less its mapped point; a radius kept under a plain reflection", () => {
    const [q] = mirrorImage(readRing([[90, 10, 3]]), AXIS);
    expect(q).toMatchObject({ at: [110, 10], r: 3 });
    const [h] = mirrorImage(readRing([{ at: [90, 10], in: [-2, 1], out: [4, 0], smooth: true }]), AXIS);
    expect(h).toMatchObject({ at: [110, 10], in: [2, 1], out: [-4, 0], smooth: true });
    // the answering point of a reversed pair takes `in` for `out`
    const [p] = readRing([{ at: [90, 10], in: [-2, 1], out: [4, 0] }]);
    if (p === undefined) throw new Error("a point read");
    const r = imageOf(p, AXIS, true);
    expect(r).toMatchObject({ in: [-4, 0], out: [2, 1] });
  });

  it("a keystone's local scale is √|det J| of the map", () => {
    const axis: Axis = { at: [100, 0], dir: [0, 1], keystone: 2e-4, skew: 0 };
    expect(localScale(AXIS, [10, 10])).toBe(1);
    const p: Pt = [60, 40];
    const e = 1e-4;
    const f = (q: Pt) => axisMirror(axis, q);
    const dx = [
      (f([p[0] + e, p[1]])[0] - f([p[0] - e, p[1]])[0]) / (2 * e),
      (f([p[0] + e, p[1]])[1] - f([p[0] - e, p[1]])[1]) / (2 * e),
    ];
    const dy = [
      (f([p[0], p[1] + e])[0] - f([p[0], p[1] - e])[0]) / (2 * e),
      (f([p[0], p[1] + e])[1] - f([p[0], p[1] - e])[1]) / (2 * e),
    ];
    const det = Math.abs((dx[0] ?? 0) * (dy[1] ?? 0) - (dx[1] ?? 0) * (dy[0] ?? 0));
    expect(localScale(axis, p)).toBeCloseTo(Math.sqrt(det), 6);
  });
});

describe("which point answers which", () => {
  // key 4 left of the axis, key 6 its mirror image, both drawn clockwise from their top left
  const four = boxRing([40, 20, 20, 10]);
  const six = boxRing([140, 20, 20, 10]);

  it("a pair drawn the same way round answers in reverse, `in` for `out`", () => {
    const m = answered(matchPair(four, six, AXIS));
    expect(m.reversed).toBe(true);
    expect(m.off).toBe(0);
    four.forEach((p, i) => expect(near(axisMirror(AXIS, p.at), at(six, answerPoint(m, i, 4)), 1e-9)).toBe(true));
    expect(answerWhich(m, "in")).toBe("out");
    // a side at t answers the side between the answering points at 1 − t
    for (let side = 0; side < 4; side++) {
      const s = answerSide(m, side, 0.3, 4);
      const spot = axisMirror(AXIS, lerp(at(four, side), at(four, (side + 1) % 4), 0.3));
      expect(near(spot, lerp(at(six, s.side), at(six, (s.side + 1) % 4), s.t), 1e-9)).toBe(true);
    }
  });

  it("a partner written as the mirror image answers point for point, the order kept", () => {
    const image = writtenAsImage(four, AXIS);
    const m = answered(matchPair(four, image.points, AXIS));
    expect(m).toEqual({ c: 0, reversed: false, off: 0 });
    expect(image.answer).toEqual(m);
    const s = answerSide(m, 2, 0.3, 4);
    expect(s).toEqual({ side: 2, t: 0.3 });
  });

  it("a shape that is its own partner answers itself in reverse", () => {
    const five = boxRing([90, 20, 20, 10]);
    const m = answered(matchSelf(five, AXIS));
    expect(m.reversed).toBe(true);
    five.forEach((p, i) => expect(near(axisMirror(AXIS, p.at), at(five, answerPoint(m, i, 4)), 1e-9)).toBe(true));
  });

  it("says why a pair does not answer", () => {
    expect(matchPair(four, boxRing([140, 20, 20, 10]).slice(0, 3), AXIS)).toEqual({ why: "count", a: 4, b: 3 });
    const off = matchPair(four, boxRing([142, 20, 20, 10]), AXIS);
    expect(answers(off)).toBe(false);
    expect(!answers(off) && off.why === "off" && off.px).toBeCloseTo(2, 9);
    expect(answers(matchSelf(boxRing([93, 20, 20, 10]), AXIS))).toBe(false);
  });
});
