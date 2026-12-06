// SPDX-License-Identifier: MPL-2.0
// Wave messaging, illustrated: a text's columns in the emulator's font, the column a place of the swing shows, the
// still, the swings the keys and a device's motion make, and the strip on the phone's picture.

import { describe, expect, it } from "vitest";

import type { DrawnLight, Face, SkinLight } from "../../core/types";
import { outlineOf } from "../../core/mockOutlines";
import { barFace, photoSkin } from "../../test/skins";
import {
  columnAt,
  columns,
  drawnAsLights,
  drawnFace,
  exposure,
  fitText,
  keySwing,
  LEDS,
  lit,
  MAX_CHARS,
  motionSwing,
  SPAN,
  strip,
  stripLevels,
  stripView,
} from "./wave";

describe("the text", () => {
  it("is upper case, its unknown characters a question mark, at most fifteen", () => {
    expect(fitText("Hi there")).toBe("HI THERE");
    expect(fitText("a~b")).toBe("A?B");
    expect(fitText("x".repeat(40))).toHaveLength(MAX_CHARS);
    expect(fitText("I ♥ U")).toBe("I ♥ U");
  });

  it("is columns of the twelve LEDs, the glyphs on LEDs 1 to 10, a blank column between two", () => {
    const i = columns("I");
    // `I` is three columns wide: its middle column lit on LEDs 1 to 10, its sides on the top and bottom rows
    expect(i).toHaveLength(3);
    expect(i[1]).toBe(0b0111_1111_1110);
    expect(lit(i[0] ?? 0, 1) && lit(i[0] ?? 0, 10) && !lit(i[0] ?? 0, 5)).toBe(true);
    // no LED 0 or 11: a blank LED above and below
    for (const c of columns("HELLO WORLD")) expect(c & 0b1000_0000_0001).toBe(0);
    const two = columns("II");
    expect(two).toHaveLength(7);
    expect(two[3]).toBe(0);
    expect(columns("")).toEqual([]);
  });

  it("is still a long exposure: every lit LED of every column", () => {
    const e = exposure("I");
    expect(e.width).toBe(3);
    // `I`: 10 in the middle column, top and bottom of each side
    expect(e.dots).toHaveLength(14);
    expect(e.dots.every(([, led]) => led >= 1 && led <= 10 && led < LEDS)).toBe(true);
  });
});

describe("the swing", () => {
  it("shows a column by the place of the strip, the same both ways, its ends dark", () => {
    const n = 20;
    expect(columnAt(n, 0)).toBeNull();
    expect(columnAt(n, (1 - SPAN) / 2 - 0.01)).toBeNull();
    expect(columnAt(n, (1 - SPAN) / 2)).toBe(0);
    expect(columnAt(n, 0.5)).toBe(10);
    expect(columnAt(n, 1 - (1 - SPAN) / 2 - 1e-9)).toBe(n - 1);
    expect(columnAt(n, 1)).toBeNull();
    expect(columnAt(0, 0.5)).toBeNull();
  });

  it("swings with a key held: a stroke in its time, turning at the ends", () => {
    const half = keySwing(0.5, 1, 0.175);
    expect(half.x).toBeCloseTo(1, 5);
    const turned = keySwing(0.9, 1, 0.07);
    expect(turned.way).toBe(-1);
    expect(turned.x).toBeCloseTo(0.9, 5);
    const back = keySwing(0.1, -1, 0.07);
    expect(back.way).toBe(1);
    expect(back.x).toBeCloseTo(0.1, 5);
  });

  it("follows a device's sideways push, damped, held at the ends", () => {
    let s = { x: 0.5, v: 0 };
    for (let i = 0; i < 10; i++) s = motionSwing(s.x, s.v, 20, 0.016);
    expect(s.x).toBeGreaterThan(0.5);
    expect(s.v).toBeGreaterThan(0);
    for (let i = 0; i < 200; i++) s = motionSwing(s.x, s.v, 0, 0.016);
    expect(Math.abs(s.v)).toBeLessThan(0.01);
    const wall = motionSwing(0.99, 5, 0, 0.1);
    expect(wall).toEqual({ x: 1, v: 0 });
  });
});

/** The cover's twelve LEDs as the face lists them, after a drawn light of another kind. */
function coverFace(): Face {
  const led = (k: number): DrawnLight => ({
    id: `fun-shell.led-${k + 1}`,
    kind: "cover",
    group: "fun-shell",
    rgb: [255, 140, 0],
    part: "fun-shell",
  });
  const other: DrawnLight = { id: "lamp", kind: "torch", group: "lamp", rgb: null, part: "lamp" };
  const skin = photoSkin([874, 1240], [148, 21, 575, 1201], [300, 300, 128, 128]);
  const front = skin.views[0];
  if (front === undefined) throw new Error("a photo skin has its view");
  const back = { ...front, id: "back", side: "back" as const };
  const at = (k: number): SkinLight => ({
    light: `fun-shell.led-${k + 1}`,
    outline: outlineOf({ ellipse: [423, 554 + 43 * k, 16, 16] }),
    glow: 10,
  });
  return {
    ...barFace(128, 128, [
      skin,
      {
        ...skin,
        id: "fun-shell-red",
        views: [back].map((v) => ({ ...v, lights: Array.from({ length: 12 }, (_, k) => at(k)) })),
      },
    ]),
    drawn_lights: [other, ...Array.from({ length: 12 }, (_, k) => led(k))],
  };
}

describe("the strip on the phone's picture", () => {
  it("is the face's drawn lights of a cover, in order, each a light of one LED that never signals", () => {
    const face = coverFace();
    expect(strip(face)).toEqual(Array.from({ length: 12 }, (_, k) => k + 1));
    const lights = drawnAsLights(face.drawn_lights ?? []);
    expect(lights[1]).toEqual({
      id: "fun-shell.led-1",
      kind: "cover",
      group: "fun-shell",
      leds: 1,
      rgb: [255, 140, 0],
      edge: "back",
      from: 0,
      to: 0,
      signals: false,
    });
    expect(drawnFace(face).lights.map((l) => l.id)).toEqual(lights.map((l) => l.id));
    expect(strip(barFace())).toEqual([]);
  });

  it("lights the LEDs a column's mask names, and nothing else", () => {
    const face = coverFace();
    const mask = columns("I")[1] ?? 0;
    const { levels } = stripLevels(face, mask);
    expect(levels).toHaveLength(13);
    expect(levels[0]).toEqual({ now: 0, peak: 0, mean: 0 });
    for (let k = 0; k < LEDS; k++) expect(levels[k + 1]?.now).toBe(lit(mask, k) ? 100 : 0);
    expect(stripLevels(face, 0).levels.every((l) => l.now === 0)).toBe(true);
  });

  it("is drawn from the view that places every LED, its box a LED's pitch around them", () => {
    const placed = stripView(coverFace());
    expect(placed?.skin.id).toBe("fun-shell-red");
    expect(placed?.view.id).toBe("back");
    expect(placed?.leds.map((l) => l.light)).toEqual(Array.from({ length: 12 }, (_, k) => `fun-shell.led-${k + 1}`));
    // the middles: x 431, y 562 to 1035, the pitch 43
    expect(placed?.box).toEqual([431 - 43, 562 - 43, 86, 1035 - 562 + 86]);
    expect(stripView(barFace())).toBeNull();
  });
});
