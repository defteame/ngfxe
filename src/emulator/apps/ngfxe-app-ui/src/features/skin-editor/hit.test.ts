// SPDX-License-Identifier: MPL-2.0
// What a running phone would press under the pointer, by its own hit test (an outline's chord ring, as the face carries
// it): a shape holds a point inside it; a cap's hole none of its cap's; a rounded corner's point outside its curve.

import { describe, expect, it } from "vitest";

import { holds } from "./hit";
import type { Drawn } from "./shapes";

const at = { look: 0, view: 0 };

/** A shape drawn: its outline, its path data, its hole. */
function drawn(ref: Drawn["ref"], words: string, outline: Drawn["outline"], hole?: Drawn["outline"]): Drawn {
  return {
    ref,
    layer: ref.kind === "frame" ? "frame" : "keys",
    words,
    outline,
    d: "",
    ...(hole === undefined ? {} : { hole, holeD: "" }),
  };
}

const SHAPES: Drawn[] = [
  drawn({ ...at, kind: "frame", index: 0 }, "the frame", { kind: "box", box: [0, 0, 100, 100] }),
  drawn(
    { ...at, kind: "cap", index: 0 },
    "the cap of 1, 2",
    {
      kind: "ring",
      ring: [
        [10, 10],
        [60, 10],
        [60, 60],
        [10, 60],
      ],
    },
    {
      kind: "ring",
      ring: [
        [30, 30],
        [40, 30],
        [40, 40],
        [30, 40],
      ],
    },
  ),
  // a circle of radius 10 at (20, 20): a square rounded to half its side
  drawn({ ...at, kind: "key", index: 0 }, "key 1", {
    kind: "ring",
    ring: [
      [10, 10, 10],
      [30, 10, 10],
      [30, 30, 10],
      [10, 30, 10],
    ],
  }),
  // a circle of radius 10 at (70, 80)
  drawn({ ...at, kind: "key", index: 1 }, "key 5", {
    kind: "ring",
    ring: [
      [60, 70, 10],
      [80, 70, 10],
      [80, 90, 10],
      [60, 90, 10],
    ],
  }),
];

const holding = (p: [number, number]) => SHAPES.filter((s) => holds(s, p)).map((s) => s.words);

describe("what a running phone would press under the pointer", () => {
  it("is each shape that holds the point: a key and its cap, the frame under them", () => {
    expect(holding([20, 20])).toEqual(["the frame", "the cap of 1, 2", "key 1"]);
    expect(holding([50, 50])).toEqual(["the frame", "the cap of 1, 2"]);
  });

  it("is never a cap through its hole, nor a key outside its curve", () => {
    expect(holding([35, 35])).toEqual(["the frame"]);
    expect(holding([71, 80])).toEqual(["the frame", "key 5"]);
    expect(holding([61.5, 71.5])).toEqual(["the frame"]);
  });

  it("is nothing outside every shape", () => {
    expect(holding([150, 150])).toEqual([]);
  });
});
