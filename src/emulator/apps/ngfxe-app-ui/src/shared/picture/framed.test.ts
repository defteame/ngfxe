// SPDX-License-Identifier: MPL-2.0
// The lay of a phone's picture on its tile: a phone as high as it is wide, or higher, lies as its picture has it; one
// that is wider stands up on an upright tile, as large as its neighbours, and what is drawn beneath its display with it.

import { describe, expect, it } from "vitest";

import { USUAL } from "@ngfxe/ui-kit/frame";

import { framedLay } from "./framed";

type Rect = [number, number, number, number];
const CARD = { width: 86, height: 148, inset: 3 };

/** The lay without a turn. */
function flat(size: [number, number], [fx, fy, fw, fh]: Rect, { width, height, inset }: typeof CARD, r: Rect) {
  const k = Math.min((width - 2 * inset) / fw, (height - 2 * inset) / fh);
  const [left, top] = [(width - fw * k) / 2 - fx * k, (height - fh * k) / 2 - fy * k];
  return {
    picture: { width: size[0] * k, height: size[1] * k, left, top },
    box: { left: left + r[0] * k, top: top + r[1] * k, width: r[2] * k, height: r[3] * k },
  };
}

describe("a phone's picture on its tile", () => {
  it.each([
    ["a tall phone on an upright tile", [600, 1400], [40, 60, 520, 1280], CARD],
    ["a square one on it", [600, 600], [50, 50, 500, 500], CARD],
    ["a wide phone on a square tile", [1400, 800], [60, 40, 1280, 700], { width: 96, height: 96, inset: 3 }],
    ["a wide phone on a wide tile", [1400, 800], [60, 40, 1280, 700], { width: 200, height: 96, inset: 0 }],
  ] as [string, [number, number], Rect, typeof CARD][])("%s lies as its picture has it", (_, size, frame, tile) => {
    const lay = framedLay(size, frame, tile);
    const screen: Rect = [frame[0] + 30, frame[1] + 50, 300, 200];
    const was = flat(size, frame, tile, screen);
    expect(lay.turn).toBe(0);
    expect(lay.picture).toEqual(was.picture);
    expect(lay.boxOf(screen)).toEqual(was.box);
  });

  it("stands up where it is wider than high and the tile is upright, on the side the phone's page lays it on", () => {
    const size: [number, number] = [1400, 800];
    const frame: Rect = [60, 20, 1280, 640];
    const lay = framedLay(size, frame, CARD);
    expect(lay.turn).toBe(USUAL);
    // the phone in the tile's middle, its length the tile's height less the inset
    const phone = lay.boxOf(frame);
    expect(phone.height).toBeCloseTo(142);
    expect(phone.width).toBeCloseTo(71);
    expect(phone.left).toBeCloseTo((86 - 71) / 2);
    expect(phone.top).toBeCloseTo(3);
    // turned about its own middle the picture comes to lie where its box does
    const whole = lay.boxOf([0, 0, ...size]);
    const { left, top, width, height } = lay.picture;
    expect(left + width / 2).toBeCloseTo(whole.left + whole.width / 2);
    expect(top + height / 2).toBeCloseTo(whole.top + whole.height / 2);
    expect(width).toBeCloseTo(whole.height);
    expect(height).toBeCloseTo(whole.width);
  });

  it("has the left end of a phone that stands up at the top, and its upper edge at the right", () => {
    const lay = framedLay([1000, 500], [0, 0, 1000, 500], { width: 50, height: 100, inset: 0 });
    // turned to the right, clockwise
    expect(USUAL).toBe(90);
    expect(lay.boxOf([0, 0, 100, 50])).toEqual({ left: 45, top: 0, width: 5, height: 10 });
    expect(lay.boxOf([900, 450, 100, 50])).toEqual({ left: 0, top: 90, width: 5, height: 10 });
  });

  it("is never wider than the tile", () => {
    const lay = framedLay([1000, 900], [0, 0, 1000, 900], CARD);
    const phone = lay.boxOf([0, 0, 1000, 900]);
    expect(phone.width).toBeCloseTo(80);
    expect(phone.height).toBeCloseTo(80 / 0.9);
  });
});
