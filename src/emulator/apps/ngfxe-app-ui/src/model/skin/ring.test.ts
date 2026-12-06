// SPDX-License-Identifier: MPL-2.0
// An outline drawn as the skin crate draws it (`ngfxe_skin::ring`), held to the crate by the contract's ring cases (the
// format's examples, the spellings and corners the drawing treats apart, invalid rings, random rings): control points
// and chord rings within 10⁻⁹ px, the path data the crate's text, the hit test and the canonical points the crate's.

import type { Skin5Outline } from "@ngfxe/core";
import cases from "@ngfxe/core/ring-cases.json" with { type: "json" };
import { describe, expect, it } from "vitest";

import {
  canonical,
  chords,
  chordsContain,
  hundredths,
  milli,
  type Piece,
  pieces,
  type RingPoint,
  ringD,
  rounding,
  type Xy,
} from "./ring";

/** How near the port's numbers must be to the crate's, picture pixels. */
const NEAR = 1e-9;

interface Case {
  readonly name: string;
  readonly ring: RingPoint[];
  readonly canonical: RingPoint[];
  readonly pieces: Piece[];
  readonly d: string;
  readonly chords: Xy[];
  readonly taps: [number, number, boolean][];
}

const rings = cases.rings as unknown as Case[];
const numbers = cases.hundredths as unknown as [number, number][];

/** The largest distance, along either axis, between two lists of points of one length. */
function apart(a: readonly Xy[], b: readonly Xy[]): number {
  expect(a).toHaveLength(b.length);
  return a.reduce((m, p, i) => {
    const q = b[i] ?? [NaN, NaN];
    return Math.max(m, Math.abs(p[0] - q[0]), Math.abs(p[1] - q[1]));
  }, 0);
}

const controls = (p: Piece): Xy[] => (p.kind === "line" ? [p.a, p.b] : p.p);
const named = (p: Piece) => (p.kind === "corner" ? `corner ${p.point}` : `${p.kind} ${p.side}`);

describe("the contract's ring cases", () => {
  it("cover rings enough", () => {
    expect(rings.length).toBeGreaterThan(40);
    expect(numbers.length).toBeGreaterThan(10);
  });

  it("round each number to the crate's hundredths", () => {
    for (const [x, n] of numbers) expect(hundredths(x), String(x)).toBe(n);
  });

  it.each(rings.map((c) => [c.name, c] as const))("%s: drawn as the crate draws it", (_, c) => {
    // the canonical points
    expect(JSON.stringify(c.ring.map(canonical))).toBe(JSON.stringify(c.canonical));
    // the pieces: the same kinds of the same points and sides, their control points within 1e-9 px
    const mine = pieces(c.ring);
    expect(mine.map(named)).toEqual(c.pieces.map(named));
    mine.forEach((p, i) => {
      const theirs = c.pieces[i];
      expect(theirs).toBeDefined();
      if (theirs) expect(apart(controls(p), controls(theirs))).toBeLessThanOrEqual(NEAR);
    });
    // the path data, the crate's text
    expect(ringD(c.ring)).toBe(c.d);
    // the chord ring, within 1e-9 px, and the hit test's answers
    const ring = chords(c.ring);
    expect(apart(ring, c.chords)).toBeLessThanOrEqual(NEAR);
    for (const [x, y, inside] of c.taps) expect(chordsContain(ring, x, y), `(${x}, ${y})`).toBe(inside);
  });
});

describe("a ring", () => {
  it("draws a square rounded at half its side as a circle", () => {
    const led: RingPoint[] = [
      [421, 552, 10],
      [441, 552, 10],
      [441, 572, 10],
      [421, 572, 10],
    ];
    expect(ringD(led)).toBe(
      "M 421 562 C 421 556.477 425.477 552 431 552 C 436.523 552 441 556.477 441 562 " +
        "C 441 567.523 436.523 572 431 572 C 425.477 572 421 567.523 421 562 Z",
    );
    const r = rounding(led, 0);
    expect(r?.t).toBe(10);
    expect(r?.u).toEqual([0, -1]);
    for (const [x, y] of chords(led))
      expect(Math.abs(Math.sqrt((x - 431) ** 2 + (y - 562) ** 2) - 10)).toBeLessThan(0.003);
  });

  it("takes an outline as the manifest's types write it", () => {
    const outline: Skin5Outline = [
      { at: [100, 40], out: [26.67, -8] },
      { at: [180, 40], in: [-26.67, -8] },
      [180, 80, 6],
    ];
    expect(pieces(outline).map((p) => p.kind)).toEqual(["cubic", "line", "corner", "line"]);
  });

  it("draws a rounded corner beside a curve as a corner", () => {
    const ring: RingPoint[] = [{ at: [0, 0], out: [5, 0] }, [10, 0, 2], [10, 10]];
    expect(rounding(ring, 1)).toBeUndefined();
    expect(ringD(ring)).toBe("M 0 0 C 5 0 10 0 10 0 L 10 10 Z");
  });

  it("writes its points in their canonical form", () => {
    expect(canonical({ at: [1, 2], in: [0, 0], out: [0, 0], smooth: true })).toEqual([1, 2]);
    expect(canonical([1.004, 2.006, 0.004])).toEqual([1, 2.01]);
    expect(canonical({ at: [1, 2], in: [0, 0], out: [3, 0], smooth: false })).toEqual({ at: [1, 2], out: [3, 0] });
    expect(JSON.stringify(canonical({ smooth: true, out: [0.5, 0], at: [1, 2], in: [-0.5, 0] }))).toBe(
      '{"at":[1,2],"in":[-0.5,0],"out":[0.5,0],"smooth":true}',
    );
  });

  it("writes thousandths halves away from zero, as the crate does", () => {
    const xs = [0, -0, 436, 436.5, -0.125, 0.0625, -0.0625, 0.0004999, 1.0005, 2.25, NaN];
    expect(xs.map(milli).join(" ")).toBe("0 0 436 436.5 -0.125 0.063 -0.063 0 1.001 2.25 0");
  });
});
