// SPDX-License-Identifier: MPL-2.0
// The demo core's outlines: a rounded rectangle's ring, and the demo photo phone's front drawn from them as its drawing
// has it (`./demos/demo-phone/front.svg`).

import { describe, expect, it } from "vitest";

import { outlineBox } from "../model/lights/glowBox";
import { demoViewsSkin } from "./mock";
import { ringOf } from "./mockOutlines";

describe("the demo core's outlines", () => {
  it("rounds a rectangle's four corners where it is given a radius", () => {
    expect(ringOf({ rect: [120, 640, 110, 50], r: 18 })).toEqual([
      [120, 640, 18],
      [230, 640, 18],
      [230, 690, 18],
      [120, 690, 18],
    ]);
    expect(ringOf({ rect: [120, 640, 110, 50] })).toEqual([
      [120, 640],
      [230, 640],
      [230, 690],
      [120, 690],
    ]);
  });

  it("outlines the photo phone's caps round, its five-way key's triangles pointing out and its grips on its casing", () => {
    const front = demoViewsSkin().views.find((v) => v.side === "front");
    const keys = front?.keys ?? [];
    // the soft keys, the call keys and the keypad curved; the five-way key's four triangles straight
    expect(keys.filter((k) => k.outline.d.includes("C"))).toHaveLength(16);
    // the up key's tip at its top, the down key's at its bottom (the picture's pixels)
    const box = (i: number) => outlineBox(keys[i]?.outline ?? { d: "", chords: [] });
    const tipOf = (i: number, y: number) => keys[i]?.outline.chords.some(([px, py]) => px === 300 && py === y);
    expect([box(4)[1], tipOf(4, 630)]).toEqual([630, true]);
    expect([box(5)[3], tipOf(5, 790)]).toEqual([790, true]);
    // the grips inside the casing's long edges (x 70 to 530)
    const grips = (front?.lights ?? []).map((l) => outlineBox(l.outline));
    expect(grips).toHaveLength(4);
    expect(grips.every(([x0, , x1]) => x0 >= 70 && x1 <= 530)).toBe(true);
  });
});
