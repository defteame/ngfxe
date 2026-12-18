// SPDX-License-Identifier: MPL-2.0
// The toasts' lane on the running phone's page (the kit's `toastLane`, the room `./PhoneView.tsx` gives it), on every
// look of every registered board (`@ngfxe/core/skin-cases`: each picture look, and Generic) at "as large as fits",
// on a desktop's, a tablet's and a phone's windows: no key or screen stands under the lane's whole box, and the lane is
// in one place per kind of window (a larger window's at the stage's top right, a phone's just above its bar). In the
// immersive view a lane over the phone keeps every key clear, else it is the bars' band, with the bars back over the
// stage while a toast shows. On an upright phone's window "as large as fits" keeps the lane clear (`floatingSets`).

import { SKIN_FACES } from "@ngfxe/core/skin-cases";
import { describe, expect, it } from "vitest";

import { TOAST_LANE, toastLane, type ToastBox, type ToastLane, type ToastRoom } from "@ngfxe/ui-kit/components/sonner";
import type { Face } from "../../core/types";
import { genericPresenter } from "../../model/skin/genericPresenter";
import { photoPresenter } from "../../model/skin/photoPresenter";
import type { Presenter } from "../../model/skin/presenter";
import { fitScale, floatingSets, keysClear, type Box } from "../../model/skin/scene";
import { stageKeep } from "../../shared/layout/occluders";
import { MENU, menuMode } from "../../shared/layout/shell";

/** The chrome's sizes the windows are laid out with (the default theme's): the menu's panel and rail, the top bar and
 *  the status bar. */
const PANEL = 400;
const RAIL = 48;
const BARS_TOP = 48;
const BARS_BOTTOM = 32;
/** A phone's bar under the stage, and its meters' band beside its controls (what the controls leave of the row). */
const PHONE_BAR = 44;
const PHONE_CONTROLS = 180;

function presentersOf(face: Face): Presenter[] {
  const out: Presenter[] = [];
  for (const s of face.skins) {
    const p = s.kind === "picture" ? photoPresenter(face, s) : null;
    if (p) out.push(p);
  }
  out.push(genericPresenter(face, face.skins.find((s) => s.kind === "generic") ?? null));
  return out;
}

interface Win {
  tag: string;
  width: number;
  height: number;
  /** under a finger (or a phone-shaped window): the kit's top presentation */
  finger: boolean;
  /** the menu beside the stage: docked open (its width), its rail, or none (a sheet) */
  menu: number;
  immersive: boolean;
  dpr: number;
}

const WINDOWS: Win[] = [
  ...[1024, 1280, 1440, 1920, 2560].flatMap((width) =>
    [600, 768, 900, 1080, 1440].flatMap((height) =>
      [PANEL, RAIL].map((menu) => ({
        tag: `desktop ${width}x${height} ${menu === PANEL ? "docked" : "rail"}`,
        width,
        height,
        finger: false,
        menu,
        immersive: false,
        dpr: 1,
      })),
    ),
  ),
  ...[
    [768, 1024],
    [820, 1180],
    [1024, 1366],
  ].map(([width = 0, height = 0]) => ({
    tag: `tablet ${width}x${height}`,
    width,
    height,
    finger: true,
    menu: width >= MENU.dockFrom ? PANEL : RAIL,
    immersive: false,
    dpr: 2,
  })),
  ...[
    [375, 667],
    [390, 844],
    [412, 915],
    [430, 932],
  ].flatMap(([width = 0, height = 0]) => [
    { tag: `phone ${width}x${height}`, width, height, finger: true, menu: 0, immersive: false, dpr: 3 },
    { tag: `phone ${width}x${height} immersive`, width, height, finger: true, menu: 0, immersive: true, dpr: 3 },
    {
      tag: `phone ${height}x${width} turned`,
      width: height,
      height: width,
      finger: true,
      menu: 0,
      immersive: false,
      dpr: 3,
    },
  ]),
];

/** Whether a window is a phone's (its shell the phone's: narrow, or short under a finger). */
const phoneWindow = (w: Win) => w.tag.startsWith("phone");

/** The room the phone view gives the kit on a window, the scene shown at Fit; and the stage's room and the scene. */
function roomOn(p: Presenter, w: Win) {
  const phone = phoneWindow(w);
  const turned = phone && w.width > w.height;
  // a larger window: the top bar over the stage, the status bar under it; a phone's: its bar under the stage (none
  // turned on its side); the immersive view: the stage the whole window
  const top = w.immersive || phone ? 0 : BARS_TOP;
  const bottom = w.immersive || turned ? 0 : phone ? PHONE_BAR : BARS_BOTTOM;
  const stage: ToastBox = { left: w.menu, top, width: w.width - w.menu, height: w.height - top - bottom };
  const room = { width: stage.width, height: stage.height, dpr: w.dpr };
  const sceneAt = (scale: number) => p.layout({ pose: 0, views: p.shown(0), scale, dpr: w.dpr });
  // what floats, as a shell would measure it: a turned phone's status over its controls, the immersive handle
  const corners = floatingSets(room, {
    phone,
    turned,
    immersive: w.immersive,
    inset: 16,
    sizes: {
      aside: turned ? { w: 206, h: 128 } : null,
      handle: w.finger ? { w: 80, h: 44 } : { w: 64, h: 24 },
      lane: { one: TOAST_LANE.band, two: TOAST_LANE.two },
    },
  });
  // what the drawn phone keeps from the bars and the menu, as the stage has it
  const keep = stageKeep(phone ? "phone" : w.finger ? "tablet" : "desktop", menuMode(w.width, w.height), w.immersive);
  const fit = fitScale(p.kind === "generic" ? { ...room, keep } : room, sceneAt, corners);
  const scene = sceneAt(fit);
  const inStage = (b: ToastBox): Box => ({ x: b.left - stage.left, y: b.top - stage.top, w: b.width, h: b.height });
  // the bars' band: a larger window's top bar; a phone's meters beside its controls (where its bar stands when back,
  // over the stage, in the immersive view); none for a phone turned on its side
  const bar: ToastBox | null = !phone
    ? { left: 0, top: 0, width: w.width, height: BARS_TOP }
    : turned
      ? null
      : { left: 10, top: w.height - PHONE_BAR, width: w.width - PHONE_CONTROLS, height: PHONE_BAR };
  const toasts: ToastRoom = { stage, clear: (b) => keysClear(scene, room, inStage(b)), bar };
  return { toasts, scene, room, inStage, fit, phone };
}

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

const SUITE = SKIN_FACES.flatMap(({ name, face }) =>
  presentersOf(face).map((p) => ({ title: `${name}: ${p.skin ? p.skin.id : "generic"}`, p })),
);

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

  it("keeps every key clear in the immersive view, else stands in the bars' band, the bars back for it", () => {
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
