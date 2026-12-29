// SPDX-License-Identifier: MPL-2.0
// Where a hand takes a lid: the edge of the case that a skin's place lies at, what answers along it and past it, and
// the handle beside it.

import { describe, expect, it } from "vitest";

import { lidEdges } from "./lidEdge";
import { contains, type Box, type Scene } from "./scene";

const box = (x: number, y: number, w: number, h: number): Box => ({ x, y, w, h });

/** A phone of 300 by 200 at 100, 50, with a place for the move to the pose 1 for each of `strips`. */
const phone = (...strips: Box[]): Scene =>
  ({
    pose: 0,
    scale: 1,
    dpr: 2,
    w: 500,
    h: 300,
    anchor: 0,
    items: [
      {
        box: box(90, 40, 320, 220),
        body: box(100, 50, 300, 200),
        screens: [],
        places: strips.map(({ x, y, w, h }) => ({
          move: 1,
          shape: {
            polygon: [
              [x, y],
              [x + w, y],
              [x + w, y + h],
              [x, y + h],
            ],
          },
        })),
        picture: null,
      },
    ],
  }) as unknown as Scene;

const RIGHT = box(380, 100, 20, 100);
const TOP = box(200, 50, 100, 20);
const only = (strip: Box) => {
  const [edge, ...more] = lidEdges(phone(strip));
  if (edge === undefined || more.length > 0) throw new Error("not one edge");
  return edge;
};
const answers = (strip: Box, x: number, y: number) => only(strip).zone.some((polygon) => contains({ polygon }, x, y));

describe("the edge of a lid", () => {
  it.each([
    ["right", RIGHT, box(402, 130, 22, 40)],
    ["left", box(100, 100, 20, 100), box(76, 130, 22, 40)],
    ["top", TOP, box(230, 26, 40, 22)],
    ["bottom", box(200, 230, 100, 20), box(230, 252, 40, 22)],
  ])("is the case's %s one, with its handle outside at the strip's middle", (side, strip, handle) => {
    expect(only(strip)).toMatchObject({ side, to: 1, handle });
  });

  it("answers on the strip, along the whole case and a target's height past it, and nowhere else on the phone", () => {
    expect(answers(RIGHT, 390, 150)).toBe(true);
    for (const y of [55, 150, 245]) {
      expect(answers(RIGHT, 420, y)).toBe(true);
      expect(answers(RIGHT, 443, y)).toBe(true);
      expect(answers(RIGHT, 446, y)).toBe(false);
    }
    // the case beside the strip, its keys and its display are the phone's
    expect(answers(RIGHT, 390, 70)).toBe(false);
    expect(answers(RIGHT, 375, 150)).toBe(false);
  });

  it("is none where the pictures place no move", () => {
    expect(lidEdges(phone())).toEqual([]);
  });
});
