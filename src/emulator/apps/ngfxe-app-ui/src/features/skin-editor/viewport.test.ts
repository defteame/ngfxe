// SPDX-License-Identifier: MPL-2.0
// The canvas's viewport: the fit (never above 16:1), a zoom about a point that stays under the pointer, held between
// half the picture's fit and 64:1, a pan, 1:1, a box brought into view (the selection's at 8:1 at most), and the zoom
// in words.

import { describe, expect, it } from "vitest";

import {
  fitClear,
  fitView,
  leastZoom,
  FIT_MOST,
  MAX_ZOOM,
  NO_INSET,
  SELECTION_MOST,
  oneToOne,
  panBy,
  roomOf,
  toPicture,
  toScreen,
  zoomAbout,
  zoomToBox,
  zoomWords,
  type Pair,
} from "./viewport";

const FRAME: [number, number, number, number] = [40, 60, 520, 1280];
const PICTURE: Pair = [600, 1400];
const SIZE: Pair = [800, 600];

describe("the editor's canvas", () => {
  it("fits the frame whole, its middle at the canvas's, a margin round it", () => {
    const v = fitView(FRAME, SIZE);
    expect(v.fit).toBe(true);
    expect(v.centre).toEqual([300, 700]);
    // the frame's height limits it: (600 − 48) / 1280
    expect(v.zoom).toBeCloseTo(552 / 1280, 9);
    const top = toScreen(v, [300, 60], SIZE);
    const bottom = toScreen(v, [300, 1340], SIZE);
    expect(top[1]).toBeCloseTo(24, 9);
    expect(bottom[1]).toBeCloseTo(576, 9);
  });

  it("never fits a small frame above 16:1, and zooms in to 64:1", () => {
    expect(FIT_MOST).toBe(16);
    expect(MAX_ZOOM).toBe(64);
    expect(fitView([0, 0, 10, 10], SIZE).zoom).toBe(FIT_MOST);
  });

  it("zooms about a point that stays under it, held between half the picture's fit and 64:1", () => {
    const fit = fitView(FRAME, SIZE);
    const at: Pair = [610, 130];
    const under = toPicture(fit, at, SIZE);
    const v = zoomAbout(fit, 4, at, SIZE, FRAME, PICTURE);
    expect(v.fit).toBe(false);
    expect(v.zoom).toBe(4);
    const still = toPicture(v, at, SIZE);
    expect(still[0]).toBeCloseTo(under[0], 9);
    expect(still[1]).toBeCloseTo(under[1], 9);
    expect(zoomAbout(v, 100, at, SIZE, FRAME, PICTURE).zoom).toBe(MAX_ZOOM);
    // back down to the fit's zoom: the fit again; below it, out to half the whole picture's fit
    expect(zoomAbout(v, fit.zoom, at, SIZE, FRAME, PICTURE)).toEqual(fit);
    const out = zoomAbout(v, 0.01, at, SIZE, FRAME, PICTURE);
    expect(out.fit).toBe(false);
    expect(out.zoom).toBeCloseTo(leastZoom(PICTURE, SIZE), 9);
    expect(leastZoom(PICTURE, SIZE)).toBeCloseTo(fitView([0, 0, 600, 1400], SIZE).zoom / 2, 9);
  });

  it("a tiny frame does not stop the zoom from going out", () => {
    const tiny: [number, number, number, number] = [100, 100, 10, 10];
    const v = fitView(tiny, SIZE);
    expect(v.zoom).toBe(FIT_MOST);
    const out = zoomAbout(v, 0.01, [400, 300], SIZE, tiny, PICTURE);
    expect(out.fit).toBe(false);
    expect(out.zoom).toBeCloseTo(fitView([0, 0, 600, 1400], SIZE).zoom / 2, 9);
  });

  it("shows the picture's pixels 1:1, and brings a box into view whole", () => {
    const fit = fitView(FRAME, SIZE);
    expect(oneToOne(fit)).toEqual({ fit: false, zoom: 1, centre: fit.centre });
    const v = zoomToBox([100, 600, 110, 50], SIZE);
    expect(v.fit).toBe(false);
    expect(v.centre).toEqual([155, 625]);
    // the box whole with the margin round it, never past 16:1; the selection's never past 8:1
    expect(v.zoom).toBeCloseTo((800 - 48) / 110, 9);
    expect(zoomToBox([100, 600, 2, 2], SIZE).zoom).toBe(FIT_MOST);
    expect(zoomToBox([100, 600, 2, 2], SIZE, SELECTION_MOST).zoom).toBe(SELECTION_MOST);
  });

  it("pans by screen pixels, the picture following the pointer", () => {
    const v = { fit: false, zoom: 2, centre: [300, 700] as Pair };
    const p = panBy(v, [40, -20]);
    expect(p.centre).toEqual([280, 710]);
    expect(p.zoom).toBe(2);
    expect(panBy(fitView(FRAME, SIZE), [1, 0]).fit).toBe(false);
  });

  it("says a zoom as a ratio", () => {
    expect(zoomWords(4)).toBe("4:1");
    expect(zoomWords(1)).toBe("1:1");
    expect(zoomWords(1.41421)).toBe("1.4:1");
    expect(zoomWords(0.4)).toBe("1:2.5");
  });

  it("keeps a margin of at most an eighth of a short room, so the frame fills it (a phone turned on its side)", () => {
    // the canvas of a phone's window on its side under a finger: 844 by 123, the strip at its left, the foot's bar
    // over its last 56 pixels
    const size: Pair = [844, 123];
    const bars = { left: 70, top: 0, right: 0, bottom: 56 };
    expect(roomOf(size, bars)).toEqual([70, 0, 774, 67]);
    // the frame's height limits it: the room's 67 less an eighth of it each side, not less 48
    const v = fitView(FRAME, size, undefined, bars);
    expect(v.zoom).toBeCloseTo((67 * 3) / 4 / 1280, 9);
    // past 4:1 within sixteen of the zoom's steps from the fit
    expect(v.zoom * Math.SQRT2 ** 16).toBeGreaterThan(4);
  });

  it("fits the frame and frames a box in the room the canvas's bars leave, never under them", () => {
    const bars = { left: 60, top: 50, right: 0, bottom: 56 };
    // the room: the canvas less the bars' edges
    expect(roomOf(SIZE, bars)).toEqual([60, 50, 740, 494]);
    const v = fitView(FRAME, SIZE, undefined, bars);
    // the frame's height limits it within the room: (494 − 48) / 1280
    expect(v.zoom).toBeCloseTo(446 / 1280, 9);
    // the frame's middle at the room's middle, its edges inside the room by the margin at least
    const [a, b] = [
      toScreen(v, [FRAME[0], FRAME[1]], SIZE),
      toScreen(v, [FRAME[0] + FRAME[2], FRAME[1] + FRAME[3]], SIZE),
    ];
    expect((a[0] + b[0]) / 2).toBeCloseTo(60 + 740 / 2, 9);
    expect((a[1] + b[1]) / 2).toBeCloseTo(50 + 494 / 2, 9);
    expect(a[0]).toBeGreaterThanOrEqual(60 + 24 - 1e-9);
    expect(a[1]).toBeGreaterThanOrEqual(50 + 24 - 1e-9);
    expect(b[1]).toBeLessThanOrEqual(600 - 56 - 24 + 1e-9);
    // a box brought into view the same way, inside the room
    const box = zoomToBox([100, 600, 110, 50], SIZE, SELECTION_MOST, bars);
    const p = toScreen(box, [100, 600], SIZE);
    expect(p[0]).toBeGreaterThanOrEqual(60 + 24 - 1e-9);
    // a zoom back to the fit's zoom is the fit, in the room
    expect(zoomAbout(box, v.zoom, [400, 300], SIZE, FRAME, PICTURE, bars)).toEqual(v);
    // bars (or a panel over the canvas) wider than three quarters of a narrow canvas: the room is a quarter of it, the
    // bars' shares kept
    expect(roomOf([200, 600], { left: 120, top: 0, right: 80, bottom: 0 })).toEqual([90, 0, 50, 600]);
    // a panel over the canvas at a tablet's width beside the strip: the room between them, whole
    expect(roomOf([543, 1000], { left: 69, top: 0, right: 259, bottom: 0 })).toEqual([69, 0, 215, 1000]);
  });
});

describe("a fit beside the foot's parts", () => {
  const frame = [10, 20, 580, 960] as const;
  const size: Pair = [960, 640];
  // the foot's band 56 px, the zoom's cluster in its right corner
  const inset = { left: 0, top: 0, right: 0, bottom: 56 };
  const loose = { inset: NO_INSET, floats: [[780, 580, 170, 44]] as const };

  it("takes the canvas's height where the frame stands clear of a corner's cluster, in its middle", () => {
    const v = fitClear(frame, size, inset, loose);
    expect(v).toEqual(fitView(frame, size, undefined, NO_INSET));
    expect(v.zoom).toBeGreaterThan(fitView(frame, size, undefined, inset).zoom);
  });

  it("stands beside a corner's cluster where in the middle it would stand over it, a short wide canvas's", () => {
    // a phone turned on its side: 500 by 300, the zoom's cluster at its right foot under the frame's middle
    const short: Pair = [500, 300];
    const corner = { inset: NO_INSET, floats: [[300, 250, 190, 40]] as const };
    const v = fitClear(frame, short, { left: 0, top: 0, right: 0, bottom: 56 }, corner);
    expect(v).toEqual(fitView(frame, short, undefined, { ...NO_INSET, right: 204 }));
    expect(v.zoom).toBeGreaterThan(fitView(frame, short, undefined, { ...NO_INSET, bottom: 56 }).zoom);
  });

  it("keeps clear of the foot's band where the frame would stand over one of its parts", () => {
    const under = { inset: NO_INSET, floats: [[300, 580, 360, 44]] as const };
    expect(fitClear(frame, size, inset, under)).toEqual(fitView(frame, size, undefined, inset));
    expect(fitClear(frame, size, inset, null)).toEqual(fitView(frame, size, undefined, inset));
  });
});
