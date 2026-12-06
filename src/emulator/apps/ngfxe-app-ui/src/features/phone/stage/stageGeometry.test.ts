// SPDX-License-Identifier: MPL-2.0
// The stage's anchors read from the scene: the scene's box, its anchor's, its screen and where it stands. For a picture
// look, the stage's earlier arithmetic, kept here, so no layer moves by a bit; for the drawn phone, its layout's
// (`model/skin/drawn.ts`). The stage's box: what its layers reach, laid over what the stage shows and its margin.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { barFace, photoSkin } from "../../../test/skins";
import { genericPresenter } from "../../../model/skin/genericPresenter";
import { L, photoGeometry } from "../../../model/skin/layout";
import { photoPresenter } from "../../../model/skin/photoPresenter";
import {
  DITHER_WHOLE,
  HALO_REACH,
  holds,
  screenLight,
  stageExtent,
  stageOf,
  stageWindow,
  windowMargin,
  type StageGeometry,
} from "./stageGeometry";

const SKIN = photoSkin([1000, 2000], [100, 150, 700, 1700], [300, 400, 256, 256]);
const CASES = [
  [1, 1],
  [2, 1],
  [3, 2],
  [2, 1.5],
  [3, 1.25],
  [6, 3],
] as const;

describe("the stage's anchors", () => {
  it("find the photo's screen and its floor, as the stage had them", () => {
    const face = barFace(128, 128, [SKIN]);
    const p = photoPresenter(face, SKIN);
    if (!p) throw new Error("no photo presenter");
    for (const [scale, dpr] of CASES) {
      const s = stageOf(p.layout({ pose: 0, views: ["front"], scale, dpr }));
      // the earlier `photoStage`
      const g = photoGeometry(
        face,
        { view: SKIN.views[0] ?? { frame: [0, 0, 1, 1] }, screen: [300, 400, 256, 256] },
        scale,
      );
      const pad = L.cardPad;
      const w = g.photoW / dpr + 2 * pad;
      const h = g.photoH / dpr + 2 * pad;
      expect(s.w).toBe(w);
      expect(s.h).toBe(h);
      expect(s.anchor).toEqual({ x: 0, y: 0, w, h });
      expect(s.screen).toEqual({
        x: pad + (g.lcdX + g.lcdW / 2) / dpr,
        y: pad + (g.lcdY + g.lcdH / 2) / dpr,
        w: g.lcdW / dpr,
        h: g.lcdH / dpr,
      });
      expect(s.floor).toBe(h - pad - (g.photoH / dpr) * 0.016);
      expect(s.floor).toBeLessThan(s.h - L.cardPad);
      expect(s.floor).toBeGreaterThan(s.screen.y + s.screen.h / 2);
    }
  });

  it("find the drawn phone's screen and its floor: the screen centred across the body, the floor its box's foot", () => {
    const face = barFace(128, 160);
    const p = genericPresenter(face, null);
    for (const [scale, dpr] of CASES) {
      const scene = p.layout({ pose: 0, views: ["front"], scale, dpr });
      const s = stageOf(scene);
      const item = scene.items[0];
      if (!item) throw new Error("not laid out");
      const lw = (face.lcd_w * scale) / dpr;
      const lh = (face.lcd_h * scale) / dpr;
      expect([s.w, s.h]).toEqual([item.box.w, item.box.h]);
      expect(s.anchor).toEqual({ x: 0, y: 0, w: item.box.w, h: item.box.h });
      // the body centred in its box (its bumps either side), the screen centred across the body
      expect(item.body.x * 2 + item.body.w).toBeCloseTo(item.box.w, 9);
      expect(s.screen.x).toBeCloseTo(item.body.x + item.body.w / 2, 9);
      expect([s.screen.w, s.screen.h]).toEqual([lw, lh]);
      expect(s.screen.y - lh / 2).toBeGreaterThan(item.body.y);
      expect(s.floor).toBe(item.box.h);
    }
  });

  it("light the stage only while the phone is on", () => {
    expect(screenLight(true, 100)).toBe(1);
    expect(screenLight(true, 40)).toBe(0.4);
    expect(screenLight(false, 100)).toBe(0);
    expect(screenLight(true, 250)).toBe(1);
    expect(screenLight(true, -3)).toBe(0);
  });
});

describe("the stage's box", () => {
  // a phone 400 x 800 standing at 780, its screen's centre at 200, 300
  const g: StageGeometry = {
    w: 400,
    h: 800,
    anchor: { x: 0, y: 0, w: 400, h: 800 },
    screen: { x: 200, y: 300, w: 200, h: 200 },
    floor: 780,
    floors: [],
  };

  it("reaches as far as the sheet's layers: the dither under a lit halo, ten sevenths of the halo's box", () => {
    const sheet = readFileSync(join(import.meta.dirname, "..", "..", "..", "styles", "globals.css"), "utf8");
    expect(sheet).toContain(`--halo-reach: calc(var(--aw) * ${String(HALO_REACH)});`);
    expect(sheet).toContain(`--w: calc((var(--pw) + 2 * var(--halo-reach)) / ${String(DITHER_WHOLE)});`);
    const reach = 0.95 * 400;
    const e = stageExtent(g);
    expect(e.w).toBeCloseTo((400 + 2 * reach) / 0.7, 6);
    expect(e.h).toBeCloseTo((800 + 2 * reach) / 0.7, 6);
    expect(e.x + e.w / 2).toBeCloseTo(200, 6);
    expect(e.y + e.h / 2).toBeCloseTo(400, 6);
  });

  it("is what the stage shows and a margin, within that reach; a scroll inside the half margin moves nothing", () => {
    const e = stageExtent(g);
    // the phone the stage's size: an eighth and a little more of the larger side each side
    expect(windowMargin(1)).toBeCloseTo(0.12, 9);
    expect(windowMargin(0.2)).toBe(0.5);
    expect(windowMargin(2)).toBeCloseTo(0.12, 9);
    const view = { x: 0, y: 0, w: 430, h: 880 };
    const r = stageWindow(view, 0.12, e);
    const m = 0.12 * 880;
    expect(r).toEqual({
      x: Math.floor(-m),
      y: Math.floor(-m),
      w: Math.ceil(430 + m) - Math.floor(-m),
      h: Math.ceil(880 + m) - Math.floor(-m),
    });
    // within what the layers reach: a phone smaller than the view, its stage no larger than its layers
    const small = stageWindow({ x: -2000, y: -2000, w: 5000, h: 5000 }, 0.12, e);
    expect(small).toEqual({
      x: Math.floor(e.x),
      y: Math.floor(e.y),
      w: Math.ceil(e.x + e.w) - Math.floor(e.x),
      h: Math.ceil(e.y + e.h) - Math.floor(e.y),
    });
    // nothing of the stage in view: none
    expect(stageWindow({ x: 5000, y: 0, w: 430, h: 880 }, 0.12, e)).toBeNull();
    // a scroll a little way: the half margin still held; a long way: not
    expect(holds(r, stageWindow({ ...view, y: 30 }, 0.06, e))).toBe(true);
    expect(holds(r, stageWindow({ ...view, y: 200 }, 0.06, e))).toBe(false);
    expect(holds(null, null)).toBe(true);
  });
});
