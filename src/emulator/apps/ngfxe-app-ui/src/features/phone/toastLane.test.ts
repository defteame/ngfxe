// SPDX-License-Identifier: MPL-2.0
// The toasts' lane on the running phone's page (the kit's `toastLane`, the room `./PhoneView.tsx` gives it), on every
// look of every registered board (`@ngfxe/core/skin-cases`: each picture look, and Generic) at "as large as fits",
// on a desktop's, a tablet's and a phone's windows: no key or screen stands under the lane's whole box, and the lane is
// in one place per kind of window (a larger window's at the stage's top right, a phone's just above its bar). In full
// screen a lane over the phone keeps every key clear, else it is where the bars' band is when they are back. On an
// upright phone's window "as large as fits" keeps the lane clear (`floatingSets`).

import { describe, expect, it } from "vitest";

import { TOAST_LANE, toastLane, type ToastBox, type ToastLane, type ToastRoom } from "@ngfxe/ui-kit/components/sonner";
import { keysClear } from "../../model/skin/scene";
import { PHONE_BAR, phoneWindow, roomOn, SUITE, WINDOWS } from "../../test/windows";

/** A lane's whole box (a toast never taller than it). */
function boxOf(lane: ToastLane): ToastBox {
  return { left: lane.left, top: lane.top, width: lane.width, height: lane.height };
}

/** The lane found, where there must be one (a toast that goes by itself always has one). */
function laneOf(...args: Parameters<typeof toastLane>): ToastLane {
  const lane = toastLane(...args);
  if (lane === null) throw new Error("no lane");
  return lane;
}

describe.each(SUITE)("the toasts' lane — $title", ({ p }) => {
  it("leaves every key and screen clear at Fit, on every window", () => {
    const under: string[] = [];
    for (const w of WINDOWS.filter((x) => !x.immersive)) {
      const { toasts, scene, room, inStage, phone } = roomOn(p, w);
      const lane = laneOf(toasts, phone);
      // the bar's own band is no stage's: nothing of the phone stands under it
      const inBand = toasts.bar !== null && lane.compact && lane.foot === undefined && lane.top >= toasts.bar.top;
      if (!inBand && !keysClear(scene, room, inStage(boxOf(lane)))) under.push(`${w.tag}: ${JSON.stringify(lane)}`);
    }
    expect(under).toEqual([]);
  });

  it("stands at the stage's top right on a wide desktop, above its bar or along its top on a phone, never in a band", () => {
    const desk = WINDOWS.find((w) => w.tag === "desktop 1920x1080 docked");
    if (!desk) throw new Error("no window");
    const d = roomOn(p, desk);
    expect(laneOf(d.toasts, false)).toEqual({
      left: d.toasts.stage.left + d.toasts.stage.width - TOAST_LANE.inset - TOAST_LANE.width,
      top: d.toasts.stage.top + TOAST_LANE.inset,
      width: TOAST_LANE.width,
      height: TOAST_LANE.height,
      compact: false,
    });
    for (const w of WINDOWS.filter((x) => phoneWindow(x) && !x.immersive && x.width < x.height)) {
      const f = roomOn(p, w);
      const lane = laneOf(f.toasts, true);
      // upright: across the stage, just above the bar (its foot the bar's top less 4 px), or along the stage's top
      expect(lane.width, w.tag).toBe(w.width - 16);
      if (lane.foot !== undefined) expect(lane.foot, w.tag).toBe(w.height - PHONE_BAR - 4);
      else expect(lane.top, w.tag).toBe(8);
    }
  });

  it("keeps every key clear in full screen, else stands where the bars' band is", () => {
    for (const w of WINDOWS.filter((x) => x.immersive)) {
      const { toasts, scene, room, inStage, phone } = roomOn(p, w);
      const lane = laneOf(toasts, phone);
      const bar = toasts.bar;
      const inBand = bar !== null && lane.compact && lane.foot === undefined && lane.top >= bar.top;
      expect(inBand || keysClear(scene, room, inStage(boxOf(lane))), w.tag).toBe(true);
    }
  });
});

describe("the toasts' lane", () => {
  const room = (clear: (b: ToastBox) => boolean): ToastRoom => ({
    stage: { left: 352, top: 48, width: 672, height: 688 },
    clear,
    bar: { left: 0, top: 0, width: 1024, height: 48 },
  });
  it("slides along the stage's top, then narrows, where a key would stand under it", () => {
    // a key in the stage's top right 200 px
    const key = (b: ToastBox) => b.left + b.width <= 352 + 672 - 200 || b.top >= 48 + 300;
    const lane = laneOf(room(key), false);
    expect(lane.compact).toBe(false);
    expect(lane.left + lane.width).toBeLessThanOrEqual(352 + 672 - 200);
    expect(lane.top).toBe(48 + TOAST_LANE.inset);
  });

  it("goes across the bar's band where nothing on a larger window's stage is clear", () => {
    expect(
      laneOf(
        room(() => false),
        false,
      ),
    ).toEqual({ left: 8, top: 4, width: 1024 - 16, height: TOAST_LANE.band, compact: true, band: true });
  });

  it("stands just above a phone's bar across the stage, two lines, else one; else along its top; else the band", () => {
    // a phone's bar 390 px wide, its meters' band 216 px beside its controls, under a stage of 800 px
    const stage = { left: 0, top: 0, width: 390, height: 800 };
    const bar = { left: 10, top: 800, width: 216, height: 44 };
    expect(laneOf({ stage, clear: () => true, bar }, true)).toEqual({
      left: 8,
      top: 800 - 4 - TOAST_LANE.two,
      width: 390 - 16,
      height: TOAST_LANE.two,
      compact: false,
      two: true,
      foot: 800 - 4,
    });
    // room for one line only above the bar: one line, across the stage
    const one = (b: ToastBox) => b.top >= 800 - 4 - TOAST_LANE.band;
    expect(laneOf({ stage, clear: one, bar }, true)).toEqual({
      left: 8,
      top: 800 - 4 - TOAST_LANE.band,
      width: 390 - 16,
      height: TOAST_LANE.band,
      compact: true,
      foot: 800 - 4,
    });
    // a key above the bar: along the stage's top
    const low = (b: ToastBox) => b.top + b.height < 700;
    expect(laneOf({ stage, clear: low, bar }, true)).toEqual({
      left: 8,
      top: 8,
      width: 390 - 16,
      height: TOAST_LANE.two,
      compact: false,
      two: true,
    });
    // a key everywhere: the band, one line
    expect(laneOf({ stage, clear: () => false, bar }, true)).toEqual({
      left: 18,
      top: 800 + 44 - 4 - TOAST_LANE.band,
      width: 200,
      height: TOAST_LANE.band,
      compact: true,
      band: true,
    });
  });

  it("keeps clear of what the page marks", () => {
    const card = { left: 352 + 672 - 12 - 352, top: 48 + 12, width: 352, height: 120 };
    const lane = laneOf(
      room(() => true),
      false,
      [card],
    );
    expect(lane.left + lane.width).toBeLessThanOrEqual(card.left);
  });

  it("ends short of the hidden bars' arrow where nothing is clear, in every corner it has", () => {
    const L = TOAST_LANE;
    const none = () => false;
    // under a phone's stage, across the whole bar
    const stage = { left: 0, top: 0, width: 390, height: 844 };
    const bar = { left: 10, top: 800, width: 216, height: 44 };
    const foot = { left: 390 - 44, top: 844 - 34 - 24, width: 44, height: 58 };
    const low = laneOf({ stage, clear: none, bar }, true, [foot], () => 110);
    expect([low.left, low.left + low.width]).toEqual([8, foot.left - 4]);
    // along the side of a page on its side, at its head
    const side = { left: 0, top: 0, width: 844, height: 390 };
    const head = { left: 844 - 24, top: 0, width: 24, height: 44 };
    const high = laneOf({ stage: side, clear: none, bar: null }, true, [head], () => 60);
    expect([high.left + high.width, high.width]).toEqual([head.left - 4, L.width]);
  });

  it("stands over the display, at its foot, where nothing is clear, and never beyond the page", () => {
    const L = TOAST_LANE;
    const none = () => false;
    const words = () => 60;
    // a phone that fills a page on its side, its keys round the display
    const stage = { left: 0, top: 0, width: 844, height: 390 };
    const over = { left: 119, top: 79, width: 594, height: 297 };
    const lane = laneOf({ stage, clear: none, bar: null, over }, true, [], words, true);
    expect(lane).toMatchObject({ left: 119 + 594 - L.inset - L.width, width: L.width, foot: 79 + 297 - L.inset });
    expect(lane.top).toBeGreaterThanOrEqual(over.top);
    // where the hidden bars' arrow is in its way, or a display too small for it: the stage's corner
    const arrow = { left: 680, top: 300, width: 24, height: 44 };
    const corner = { top: L.inset, left: 844 - L.inset - L.width, width: L.width };
    expect(laneOf({ stage, clear: none, bar: null, over }, false, [arrow], words)).toMatchObject(corner);
    const small = { ...over, width: L.width };
    expect(laneOf({ stage, clear: none, bar: null, over: small }, false, [], words)).toMatchObject(corner);
    // the page's last strip, lower than the toast: up from the page's end, its words whole
    const strip = { left: 0, top: 334, width: 844, height: 56 };
    const high = laneOf({ stage: strip, clear: none, bar: null }, true, [], words);
    expect(high.top + high.height).toBe(390 - L.inset);
  });

  it("hides as little of the display as it can where nothing is clear on a page on its side", () => {
    const L = TOAST_LANE;
    // the smallest iPhone's glass with the bar beside the stage, an upright phone in its middle
    const stage = { left: 0, top: 0, width: 524, height: 276 };
    const over = { left: 240, top: 35, width: 43, height: 43 };
    const words = (w: number) => (w > 300 ? 48 : 68);
    const at = (display: ToastBox | null) =>
      laneOf({ stage, clear: () => false, bar: null, over: display }, true, [], words, true);
    // beside it, as wide as it can be there
    const beside = at(over);
    expect(beside.left).toBeGreaterThanOrEqual(over.left + over.width);
    expect(beside.left - L.step).toBeLessThan(over.left + over.width);
    expect([beside.left + beside.width, beside.height]).toEqual([524 - L.inset, 68 + 32]);
    // over one that leaves it no such room, by its narrowest; and as wide as ever where no display is said
    expect(at({ left: 166, top: 79, width: 192, height: 130 }).width).toBeLessThan(L.narrow * 0.7 + L.step);
    expect(at(null).width).toBe(L.width);
  });

  it("keeps a toast that stays as wide as is clear, and on a phone never in the bar's band nor over its controls", () => {
    const L = TOAST_LANE;
    const right = 352 + 672 - L.inset;
    // the stage's top clear only for a lane two steps narrower than a toast's own: a toast that stays takes that one,
    // a toast that goes by itself the next narrower lane of the search
    const screen = (b: ToastBox) => b.left >= right - (L.width - 2 * L.step);
    expect(laneOf(room(screen), false, [], () => 0, true)).toMatchObject({
      left: right - (L.width - 2 * L.step),
      width: L.width - 2 * L.step,
      compact: false,
    });
    expect(laneOf(room(screen), false).width).toBeLessThan(L.width - 2 * L.step);
    // a phone: just above its bar across the stage, with the side inset, where that is clear; else along the stage's
    // top; else no lane (the page's own place, at the top, as while a sheet is open)
    const stage = { left: 0, top: 0, width: 390, height: 800 };
    const bar = { left: 10, top: 800, width: 216, height: 44 };
    const words = () => 110;
    expect(laneOf({ stage, clear: () => true, bar }, true, [], words, true)).toMatchObject({
      left: 8,
      width: 390 - 16,
      foot: 800 - 4,
    });
    const low = (b: ToastBox) => b.top + b.height < 700;
    expect(laneOf({ stage, clear: low, bar }, true, [], words, true)).toMatchObject({
      left: 8,
      top: 8,
      width: 390 - 16,
    });
    expect(toastLane({ stage, clear: () => false, bar }, true, [], words, true)).toBeNull();
  });

  it("holds a toast's words whole: a lane at their height where one is clear, else grown out of the bar's band", () => {
    const words = (h: number) => () => h;
    // a key in the stage from 200 px down: four lines of words fit above it, eight do not
    const keys = (b: ToastBox) => b.top + b.height <= 48 + 200;
    const four = laneOf(room(keys), false, [], words(88));
    expect(four).toMatchObject({ top: 48 + TOAST_LANE.inset, height: 88 + 32, compact: false });
    expect(four.band).toBeUndefined();
    // more than the stage's clear top holds: in the top bar's band, growing down from it, never one line
    expect(laneOf(room(keys), false, [], words(176))).toEqual({
      left: 8,
      top: 4,
      width: 1024 - 16,
      height: 176 + 32,
      compact: false,
      band: true,
    });
    // one line in the band stays one line; two lines (a title and its description) take a lane of their own
    expect(
      laneOf(
        room(() => false),
        false,
        [],
        words(20),
      ),
    ).toMatchObject({ height: TOAST_LANE.band, compact: true });
    expect(
      laneOf(
        room(() => false),
        false,
        [],
        words(TOAST_LANE.band + 2),
      ),
    ).toMatchObject({ compact: false });
    // a phone: above its bar at the words' height; where only one line is clear there, rising from the band's foot
    const stage = { left: 0, top: 0, width: 390, height: 800 };
    const bar = { left: 10, top: 800, width: 216, height: 44 };
    expect(laneOf({ stage, clear: () => true, bar }, true, [], words(110))).toMatchObject({
      top: 800 - 4 - (110 + 12),
      height: 110 + 12,
      foot: 800 - 4,
      two: true,
    });
    // nowhere clear: across the whole bar, rising from its foot, never up the meters' narrow band over the keys
    expect(laneOf({ stage, clear: () => false, bar }, true, [], words(110))).toEqual({
      left: 8,
      top: 800 + 44 - 4 - (110 + 12),
      width: 390 - 16,
      height: 110 + 12,
      compact: false,
      two: true,
      foot: 800 + 44 - 4,
    });
  });
});
