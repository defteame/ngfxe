// SPDX-License-Identifier: MPL-2.0
// The phone's measures on the stage: a picture's display lands on the screen's device pixels exactly, a monochrome
// one's glass round its cells; the scales. What the scene makes of them: `./scene.test.ts`.

import type { FaceGlass } from "@ngfxe/core";
import { describe, expect, it } from "vitest";

import { GLASS, monoFace } from "../../test/skins";
import {
  clampScale,
  glassMargin,
  glassRound,
  onItsSide,
  photoGeometry,
  photoScale,
  turnedSides,
  type PhotoPlace,
} from "./layout";

const skin: PhotoPlace = { view: { frame: [100, 150, 700, 1700] }, screen: [301, 402, 255, 257] };

describe("the photo's geometry", () => {
  it("lands the display on the screen's device pixels", () => {
    for (const scale of [1, 2, 3, 5]) {
      const g = photoGeometry({ lcd_w: 128, lcd_h: 160 }, skin, scale);
      expect([g.lcdW, g.lcdH]).toEqual([128 * scale, 160 * scale]);
      const [x0, y0, x1, y1] = g.src;
      const sx = g.photoW / (x1 - x0);
      const sy = g.photoH / (y1 - y0);
      // the display's corners, in window pixels, are the screen's
      expect((skin.screen[0] - x0) * sx).toBeCloseTo(g.lcdX, 6);
      expect((skin.screen[1] - y0) * sy).toBeCloseTo(g.lcdY, 6);
      expect(skin.screen[2] * sx).toBeCloseTo(g.lcdW, 6);
      expect(skin.screen[3] * sy).toBeCloseTo(g.lcdH, 6);
      expect(Number.isInteger(g.photoW) && Number.isInteger(g.lcdX)).toBe(true);
    }
  });

  it("lands a display the view shows on its side on its box turned: its height across, its width down", () => {
    // a phone photographed on its side: the 128 × 160 display's box 160 wide and 128 high
    const side: PhotoPlace = { ...skin, screen: [301, 402, 320, 256], rotate: 90 };
    for (const rotate of [90, 270]) {
      const g = photoGeometry({ lcd_w: 128, lcd_h: 160 }, { ...side, rotate }, 2);
      expect([g.lcdW, g.lcdH]).toEqual([320, 256]);
      const [x0, , x1] = g.src;
      expect(side.screen[2] * (g.photoW / (x1 - x0))).toBeCloseTo(g.lcdW, 6);
    }
    // half a turn keeps its shape
    const upside = photoGeometry({ lcd_w: 128, lcd_h: 160 }, { ...skin, rotate: 180 }, 2);
    expect([upside.lcdW, upside.lcdH]).toEqual([256, 320]);
    expect([onItsSide(90), onItsSide(270), onItsSide(180), onItsSide(0), onItsSide(undefined)]).toEqual([
      true,
      true,
      false,
      false,
      false,
    ]);
  });
});

describe("a monochrome display's photo", () => {
  // 84 × 48 cells of 0.32 × 0.42 mm, a 4:3 place in a photo
  const face = monoFace();
  const ROUND_WIDE: FaceGlass["round"] = [1300, 5000, 800, 500];
  const place: PhotoPlace = { view: { frame: [10, 2, 482, 1032] }, screen: [113, 253, 280, 210] };

  it("keeps its shape at every scale, the cells' height the core's, the screen in the middle of its place", () => {
    const high = [63, 126, 192, 252, 315, 384, 432, 504];
    high.forEach((h, i) => {
      const n = i + 1;
      const g = photoGeometry(face, place, n);
      expect([g.lcdW, g.lcdH], `scale ${String(n)}`).toEqual([84 * n, h]);
      // as many photo pixels a device pixel down as across: the width of the cells gives both
      const s = (84 * n) / 280;
      expect([g.photoW, g.photoH]).toEqual([Math.round(482 * s), Math.round(1032 * s)]);
      const [x0, y0, x1, y1] = g.src;
      expect(g.photoW / (x1 - x0)).toBeCloseTo(s, 9);
      expect(g.photoH / (y1 - y0)).toBeCloseTo(s, 9);
      // the middle of the screen on the middle of its place
      expect(x0 + (g.lcdX + g.lcdW / 2) / s).toBeCloseTo(113 + 280 / 2, 6);
      expect(y0 + (g.lcdY + g.lcdH / 2) / s).toBeCloseTo(253 + 210 / 2, 6);
      expect(Number.isInteger(g.lcdX) && Number.isInteger(g.lcdY)).toBe(true);
    });
    expect(photoScale(face, place)).toBeCloseTo(84 / 280, 9);
  });

  it("keeps its shape on its side", () => {
    const side: PhotoPlace = { view: { frame: [0, 0, 1000, 480] }, screen: [300, 100, 210, 280], rotate: 90 };
    const g = photoGeometry(face, side, 3);
    expect([g.lcdW, g.lcdH]).toEqual([192, 252]);
    expect([g.photoW, g.photoH]).toEqual([900, 432]);
    expect(photoScale(face, side)).toBeCloseTo(84 / 280, 9);
  });

  it("has its glass drawn round the cells, a tenth of their width; a colour display none", () => {
    expect([1, 2, 3, 8].map((n) => glassMargin(face, n))).toEqual([8, 17, 25, 67]);
    expect(glassMargin({ lcd_w: 128, lcd_h: 160 }, 3)).toBe(0);
    // and never less than the phone's window shows
    const wide = { ...face, displays: [{ id: "main", w: 84, h: 48, glass: { ...GLASS, round: ROUND_WIDE } }] };
    expect(glassMargin(wide, 3)).toBe(47);
  });

  it("shows as much of it as the phone's window, each side its own", () => {
    // 0.32 mm a cell: 1.3, 1.9, 0.8 and 0.5 mm are 4.1, 5.9, 2.5 and 1.6 cells
    expect([1, 2, 3, 8].map((n) => glassRound(face, n))).toEqual([
      [4, 6, 3, 2],
      [8, 12, 5, 3],
      [12, 18, 8, 5],
      [33, 48, 20, 13],
    ]);
    expect(glassRound({ lcd_w: 128, lcd_h: 160 }, 3)).toEqual([0, 0, 0, 0]);
  });

  it("takes each side along as the display is turned", () => {
    // left, top, right, bottom: a quarter turn clockwise puts the display's bottom on the left, its left on top
    expect([0, 90, 180, 270, undefined].map((r) => turnedSides([1, 2, 3, 4], r))).toEqual([
      [1, 2, 3, 4],
      [4, 1, 2, 3],
      [3, 4, 1, 2],
      [2, 3, 4, 1],
      [1, 2, 3, 4],
    ]);
  });

  it("sizes its photo by its cells' width, a colour one by both its sides", () => {
    expect(photoScale({ lcd_w: 128, lcd_h: 160 }, { screen: [0, 0, 64, 160] })).toBe(1.5);
  });
});

describe("a scale", () => {
  it("is kept to 1..8", () => {
    expect(clampScale(0)).toBe(1);
    expect(clampScale(9)).toBe(8);
    expect(clampScale(3.7)).toBe(3);
  });
});
