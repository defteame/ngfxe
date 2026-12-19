// SPDX-License-Identifier: MPL-2.0
// The side keys' marks: a mark hugs its key — a few photo pixels across, inside the widened hit area, the slant kept —
// and shows only near its key, that key alone; a key of a side key's name outlined round or squarish has none.

import { describe, expect, it } from "vitest";

import { faceOutline, outlineOf } from "../../core/mockOutlines";
import { outlineExtent } from "./outline";
import { MARK_THICK, markOf, markPolygon, nearestSide, NEAR_PX, SIDE_ASPECT, sideShaped, type Box } from "./sideMarks";

// RH-20's skin's widened outlines (modules/ngfxe-assets/skins/rh-20/skin.json): the rocker's upper half, the power
// key's rim
const VOLUP: [number, number][] = [
  [98, 183],
  [130, 183],
  [134, 187],
  [132, 263],
  [128, 267],
  [96, 267],
  [92, 263],
  [94, 187],
];
const POWER: [number, number][] = [
  [372, 29],
  [392, 31],
  [412, 34],
  [432, 38],
  [452, 43],
  [452, 69],
  [432, 64],
  [412, 60],
  [392, 57],
  [372, 55],
];

const bbox = (ps: readonly [number, number][]) => {
  const xs = ps.map((p) => p[0]);
  const ys = ps.map((p) => p[1]);
  return { x0: Math.min(...xs), x1: Math.max(...xs), y0: Math.min(...ys), y1: Math.max(...ys) };
};

describe("a side key's mark", () => {
  it("is the rocker a few pixels across, inside its hit area, along most of its length", () => {
    const m = markPolygon(VOLUP);
    const hit = bbox(VOLUP);
    const b = bbox(m);
    // a row's width is the mark's thickness; the rocker's slant moves its rows a little
    expect(b.x1 - b.x0).toBeLessThanOrEqual(MARK_THICK + 3);
    expect(b.x0).toBeGreaterThan(hit.x0);
    expect(b.x1).toBeLessThan(hit.x1);
    expect(b.y1 - b.y0).toBeGreaterThan(0.8 * (hit.y1 - hit.y0));
    expect(b.y1 - b.y0).toBeLessThan(hit.y1 - hit.y0);
  });

  it("keeps the power key's rim slanted as the photo's top is, a few pixels thick", () => {
    const m = markPolygon(POWER);
    // its left end higher than its right, as the rim is (29..55 at x 372, 43..69 at x 452)
    const left = m.filter((p) => p[0] < 400).map((p) => p[1]);
    const right = m.filter((p) => p[0] > 430).map((p) => p[1]);
    expect(Math.max(...left)).toBeLessThan(Math.min(...right) + MARK_THICK);
    for (const x of [380, 412, 444]) {
      const near = m.filter((p) => Math.abs(p[0] - x) < 12).map((p) => p[1]);
      if (near.length >= 2) expect(Math.max(...near) - Math.min(...near)).toBeLessThan(MARK_THICK + 8);
    }
    const b = bbox(m);
    expect(b.y0).toBeGreaterThan(29);
    expect(b.y1).toBeLessThan(69);
  });

  it("squeezes a rectangle and an ellipse alike, by their chord rings", () => {
    expect(markOf(outlineOf({ rect: [10, 10, 30, 100] })).chords).toEqual([
      [22.5, 16],
      [27.5, 16],
      [27.5, 104],
      [22.5, 104],
    ]);
    const [x0, y0, x1, y1] = outlineExtent(markOf(outlineOf({ ellipse: [0, 0, 100, 20] })));
    expect(x0).toBeCloseTo(6, 6);
    expect(x1).toBeCloseTo(94, 6);
    expect(y0).toBeGreaterThanOrEqual(7.5 - 1e-9);
    expect(y1).toBeLessThanOrEqual(12.5 + 1e-9);
    // drawn as the polygon it is
    expect(markOf(outlineOf({ rect: [10, 10, 30, 100] })).d).toBe("M 22.5 16 L 27.5 16 L 27.5 104 L 22.5 104 Z");
  });
});

describe("a key of a side key's name", () => {
  it("is marked as a side key where its outline is long and thin, the rocker and the rim", () => {
    expect(sideShaped(outlineOf({ polygon: VOLUP }))).toBe(true);
    expect(sideShaped(outlineOf({ polygon: POWER }))).toBe(true);
    expect(sideShaped(outlineOf({ ellipse: [0, 0, 100, 20] }))).toBe(true);
  });

  it("is a face key where its outline is round or squarish: the Nokia 2300's power key, before and after its fit", () => {
    // modules/ngfxe-assets/skins/rm-4/skin.json: the C key's outline reflected (72.1 by 71.0), then a circle (72 by 72)
    const reflected = faceOutline([
      [577.22, 868.66, 33.68],
      [506.68, 869.9, 31.79],
      [508.34, 939.67, 33.85],
      [578.78, 939.67, 36.57],
    ]);
    const circle = faceOutline([
      [510, 870, 36],
      [582, 870, 36],
      [582, 942, 36],
      [510, 942, 36],
    ]);
    expect(sideShaped(reflected)).toBe(false);
    expect(sideShaped(circle)).toBe(false);
    expect(sideShaped(outlineOf({ ellipse: [0, 0, 72, 72] }))).toBe(false);
    expect(sideShaped(outlineOf({ rect: [0, 0, 40, 30], r: 6 }))).toBe(false);
  });

  it("is a side key from SIDE_ASPECT to one, either way round, and a face key short of it", () => {
    expect(SIDE_ASPECT).toBe(1.5);
    expect(sideShaped(outlineOf({ rect: [10, 10, 30, 45] }))).toBe(true);
    expect(sideShaped(outlineOf({ rect: [10, 10, 45, 30] }))).toBe(true);
    expect(sideShaped(outlineOf({ rect: [10, 10, 30, 44.9] }))).toBe(false);
    expect(sideShaped(outlineOf({ rect: [10, 10, 44.9, 30] }))).toBe(false);
  });
});

describe("the side key the pointer is near", () => {
  const boxes: Box[] = [
    { left: 100, top: 100, right: 104, bottom: 180 },
    { left: 100, top: 184, right: 104, bottom: 260 },
    { left: 300, top: 40, right: 380, bottom: 52 },
  ];

  it("is the one whose hit area the pointer is in, or within its reach", () => {
    expect(nearestSide(boxes, 102, 150)).toBe(0);
    expect(nearestSide(boxes, 100 - NEAR_PX + 1, 220)).toBe(1);
    expect(nearestSide(boxes, 340, 52 + NEAR_PX - 1)).toBe(2);
  });

  it("is none elsewhere on the phone, and the nearest of two in reach", () => {
    expect(nearestSide(boxes, 200, 150)).toBe(-1);
    expect(nearestSide(boxes, 100 - NEAR_PX - 1, 150)).toBe(-1);
    expect(nearestSide(boxes, 102, 182.5)).toBe(1);
  });
});
