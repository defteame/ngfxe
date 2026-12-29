// SPDX-License-Identifier: MPL-2.0
// Where a hand takes a lid: the edge of the case that a skin's place lies at, what answers along it and past it, and
// the handle beside it.

import { describe, expect, it } from "vitest";

import { lidEdges, type Zone } from "./lidEdge";
import { contains, type Box, type Scene } from "./scene";

const box = (x: number, y: number, w: number, h: number): Box => ({ x, y, w, h });

/** A key of the phone's, and the button that the page sets beside the case for one of its edge. */
interface Key {
  own: Box;
  button?: Box;
}

const place = ({ own, button }: Key) => ({
  key: 0,
  shape: { rect: button ?? own },
  ...(button && { pill: { box: button, side: "right", own, part: 0, of: 1, tight: false } }),
});

/** A phone of 300 by 200 at 100, 50, with a place for the move to the pose 1 for each of `strips`, and `keys`. */
const phone = (strips: Box[], keys: Key[] = []): Scene =>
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
        places: [
          ...keys.map(place),
          ...strips.map(({ x, y, w, h }) => ({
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
        ],
        picture: null,
      },
    ],
  }) as unknown as Scene;

const RIGHT = box(360, 100, 40, 100);
const TOP = box(200, 50, 100, 40);
const only = (strip: Box, keys: Key[] = []) => {
  const [edge, ...more] = lidEdges(phone([strip], keys));
  if (edge === undefined || more.length > 0) throw new Error("not one edge");
  return edge;
};
/** Whether a zone answers at a point as the browser has it: a path's fill, where two shapes the other way round to each
 *  other leave a hole. */
const at = ({ shapes }: Zone, x: number, y: number) => {
  const area = (s: [number, number][]) =>
    s.reduce((sum, [x0, y0], i) => {
      const [x1, y1] = s[(i + 1) % s.length] ?? [x0, y0];
      return sum + x0 * y1 - x1 * y0;
    }, 0);
  return shapes.reduce((n, polygon) => (contains({ polygon }, x, y) ? n + Math.sign(area(polygon)) : n), 0) !== 0;
};
const answers = (strip: Box, x: number, y: number, keys: Key[] = []) => at(only(strip, keys).whole, x, y);
/** Every point of a grid over the scene and past it that answers. */
const grid = (zone: Zone): [number, number][] =>
  Array.from({ length: 280 * 180 }, (_, i): [number, number] => [
    (i % 280) * 2 + 0.5,
    Math.floor(i / 280) * 2 + 0.5,
  ]).filter(([x, y]) => at(zone, x, y));
/** How far a point is from a box. */
const off = ({ x, y, w, h }: Box, [px, py]: [number, number]) =>
  Math.hypot(Math.max(x - px, 0, px - x - w), Math.max(y - py, 0, py - y - h));

describe("the edge of a lid", () => {
  it.each([
    ["right", RIGHT, box(402, 130, 22, 40)],
    ["left", box(100, 100, 40, 100), box(76, 130, 22, 40)],
    ["top", TOP, box(230, 26, 40, 22)],
    ["bottom", box(200, 210, 100, 40), box(230, 252, 40, 22)],
  ])("is the case's %s one, with its handle outside at the strip's middle", (side, strip, handle) => {
    expect(only(strip)).toMatchObject({ side, to: 1, handle });
  });

  it("answers on the strip's outer half, along the whole case and a target's height past it", () => {
    expect(answers(RIGHT, 390, 150)).toBe(true);
    expect(answers(RIGHT, 382, 150)).toBe(true);
    for (const y of [55, 150, 245]) {
      expect(answers(RIGHT, 420, y)).toBe(true);
      expect(answers(RIGHT, 443, y)).toBe(true);
      expect(answers(RIGHT, 447, y)).toBe(false);
    }
    // the strip's inner half, the case beside the strip, its keys and its display are the phone's
    expect(answers(RIGHT, 378, 150)).toBe(false);
    expect(answers(RIGHT, 390, 70)).toBe(false);
    expect(answers(RIGHT, 355, 150)).toBe(false);
  });

  it.each([
    ["a key well inside", [{ own: box(300, 120, 30, 30) }]],
    ["keys near the strip", [{ own: box(330, 90, 35, 20) }, { own: box(330, 150, 32, 20) }]],
    ["a key at the case's rim", [{ own: box(350, 215, 45, 20) }]],
    ["a key of that edge, with its button outside", [{ own: box(394, 60, 6, 16), button: box(402, 58, 22, 20) }]],
    ["a key of the edge beside it, with its button", [{ own: box(370, 50, 24, 5), button: box(370, 26, 24, 22) }]],
    ["another picture's key beside the phone", [{ own: box(440, 120, 20, 20) }]],
  ])("is never nearer than 20 px to %s, and still answers at its sign", (_, keys) => {
    const { whole, sign } = only(RIGHT, keys);
    const points = grid(whole);
    expect(points.length).toBeGreaterThan(500);
    const mine = grid(sign);
    const signs = new Set(mine.map(String));
    for (const key of keys)
      for (const b of [key.own, ...("button" in key ? [key.button] : [])])
        expect(points.filter((p) => off(b, p) < 20 && !signs.has(String(p)))).toEqual([]);
    // the sign has all of its place, also where the rest lies over it
    expect(mine.length).toBeGreaterThan(500);
    expect(mine.filter(([x, y]) => !at(whole, x, y))).toEqual([]);
  });

  it("begins outside the case where a key leaves it too little there, and only there", () => {
    const keys = [{ own: box(330, 150, 45, 20) }];
    // 5 px of the strip are 20 px clear of the key
    expect(answers(RIGHT, 398, 160, keys)).toBe(false);
    expect(answers(RIGHT, 402, 160, keys)).toBe(true);
    expect(answers(RIGHT, 390, 110, keys)).toBe(true);
  });

  it("has a sign as wide as a finger's target, from the handle's foot out", () => {
    const { sign, handle } = only(RIGHT);
    expect(sign.box).toEqual(box(handle.x, handle.y - 10, 44, handle.h + 20));
    // beside a small phone it is clear of a key too, by as much as leaves the handle's outer half
    expect(only(RIGHT, [{ own: box(330, 140, 58, 20) }]).sign.box).toMatchObject({ x: 408, w: 38 });
    expect(only(RIGHT, [{ own: box(330, 140, 69, 20) }]).sign.box).toMatchObject({ x: 413, w: 33 });
  });

  it.each([
    ["one line", 70, 1, 76],
    ["two lines", 55, 2, 58],
    ["no words", 20, 0, 44],
  ])("takes the lid at %s beside its handle too, by the stage's room", (_, free, lines, w) => {
    // a scene that ends 8 px past the handle's foot
    const scene = { ...phone([RIGHT]), w: 410 };
    const [edge] = lidEdges(scene, { told: () => true, free });
    expect(edge).toMatchObject({ lines, sign: { box: { x: 402, w } } });
    const [other] = lidEdges(scene, { told: () => false, free: 200 });
    expect(other).toMatchObject({ lines: 0, sign: { box: { x: 402, w: 44 } } });
  });

  it("has the words of a handle that lies along the case on beside it", () => {
    const [edge] = lidEdges(phone([TOP]), { told: () => true, free: 0 });
    expect(edge).toMatchObject({ lines: 1, sign: { box: { x: 220, w: 114, h: 44 } } });
  });

  it("is none where the pictures place no move", () => {
    expect(lidEdges(phone([]))).toEqual([]);
  });
});
