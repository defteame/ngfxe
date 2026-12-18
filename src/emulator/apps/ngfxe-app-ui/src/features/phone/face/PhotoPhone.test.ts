// SPDX-License-Identifier: MPL-2.0
// A cut-through picture: laid so its display is the screen's rectangle in the picture's box at every scale and pixel
// ratio, the clip's path keeping all but it; a picture the page cannot read back is taken as opaque.

import { describe, expect, it } from "vitest";

import { photoGeometry } from "../../../model/skin/layout";
import { transparentAt } from "./PhotoPhone";
import { behindCut, clipOut, pictureBox, screenIn } from "../../../model/skin/photoBox";

const photo = {
  view: { size: [1000, 2000] as [number, number], frame: [100, 150, 700, 1700] as [number, number, number, number] },
  screen: [301, 402, 255, 257] as [number, number, number, number],
};

describe("a cut-through picture", () => {
  it("is laid with its display on the screen's rectangle", () => {
    for (const scale of [1, 2, 3, 5]) {
      for (const dpr of [1, 1.5, 2]) {
        const g = photoGeometry({ lcd_w: 128, lcd_h: 160 }, photo, scale);
        const p = pictureBox(photo.view, g, dpr);
        // the display's corners, in the box, are the screen's
        expect(p.x + 301 * (p.w / 1000)).toBeCloseTo(g.lcdX / dpr, 9);
        expect(p.y + 402 * (p.h / 2000)).toBeCloseTo(g.lcdY / dpr, 9);
        expect(p.x + 556 * (p.w / 1000)).toBeCloseTo((g.lcdX + g.lcdW) / dpr, 9);
        expect(p.y + 659 * (p.h / 2000)).toBeCloseTo((g.lcdY + g.lcdH) / dpr, 9);
      }
    }
  });

  it("finds the screen in the picture where both are laid out", () => {
    const pic = { left: 255.40625, top: 197.078125, width: 326, height: 528.578125 };
    const screen = { left: 351, top: 310, width: 128, height: 128 };
    expect(screenIn(pic, screen)).toEqual([95.59375, 112.921875, 128, 128]);
  });

  it("clips out that rectangle only", () => {
    expect(clipOut(100, 200, [10.25, 20, 30, 40.5])).toBe(
      'path(evenodd, "M0 0H100V200H0Z M10.25 20H40.25V60.5H10.25Z")',
    );
    expect(clipOut(1 / 3, 1, [0, 0, 1, 1])).toContain("H0.333V");
  });

  it("has its casing behind it, from inside the screen to two picture pixels past the cut and more", () => {
    for (const scale of [1, 3, 8]) {
      for (const dpr of [1, 1.5, 2]) {
        const g = photoGeometry({ lcd_w: 130, lcd_h: 130 }, photo, scale);
        const p = pictureBox(photo.view, g, dpr);
        const [px, py] = [p.w / 1000, p.h / 2000];
        const { box: b, picture } = behindCut([g.lcdX / dpr, g.lcdY / dpr, g.lcdW / dpr, g.lcdH / dpr], p, px, dpr);
        // the display's corners as the picture is laid, two of its pixels out
        expect(b.x).toBeLessThan(p.x + 299 * px);
        expect(b.y).toBeLessThan(p.y + 400 * py);
        expect(b.x + b.w).toBeGreaterThan(p.x + 558 * px);
        expect(b.y + b.h).toBeGreaterThan(p.y + 661 * py);
        // the picture behind: its own display's corners a pixel of the screen and one of the picture's inside the
        // screen's, on every side
        const [qx, qy] = [picture.w / 1000, picture.h / 2000];
        const inside = [
          b.x + picture.x + 301 * qx - g.lcdX / dpr,
          b.y + picture.y + 402 * qy - g.lcdY / dpr,
          (g.lcdX + g.lcdW) / dpr - (b.x + picture.x + 556 * qx),
          (g.lcdY + g.lcdH) / dpr - (b.y + picture.y + 659 * qy),
        ];
        for (const d of inside) expect(d).toBeCloseTo(1 / dpr + px, 9);
        // and it covers its box: the phone goes on past the display on every side
        expect(picture.x).toBeLessThan(0);
        expect(picture.y).toBeLessThan(0);
        expect(picture.x + picture.w).toBeGreaterThan(b.w);
        expect(picture.y + picture.h).toBeGreaterThan(b.h);
      }
    }
  });

  it("takes a picture it cannot read back for opaque", () => {
    expect(transparentAt(document.createElement("img"), 0, 0)).toBe(false);
  });
});
