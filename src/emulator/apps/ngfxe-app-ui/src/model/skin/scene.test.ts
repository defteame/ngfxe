// SPDX-License-Identifier: MPL-2.0
// The scene's geometry as the page reads it: "as large as fits" fits the phone alone (its status is the window's status
// bar's); the stage's bottom right corner is the install queue's, clear of the scene and its scrollbars; the shapes the
// pointer takes (`ngfxe_skin::geom`'s rules); the row a scene of several items stands in.

import { describe, expect, it } from "vitest";

import { communicatorOf } from "../../core/mockDemos";
import type { SkinRect } from "../../core/types";
import { barFace, photoSkin } from "../../test/skins";
import { genericPresenter } from "./genericPresenter";
import { L, photoGeometry, type PhotoPlace, type Room } from "./layout";
import { keyboardView, photoPresenter } from "./photoPresenter";
import type { Presenter } from "./presenter";
import {
  betweenFit,
  contains,
  cornerBox,
  fitScale,
  floatingSets,
  floatingShape,
  handleBox,
  keysClear,
  overhang,
  posesFit,
  row,
  shapeBox,
  standing,
  standsIn,
  type SceneItem,
  type Shape,
} from "./scene";

const KEYS = [
  ..."1 2 3 4 5 6 7 8 9 * 0 #".split(" "),
  ..."lsk rsk up down left right send end volup voldown power hook charger headset simout".split(" "),
];
/** The corner's inset from the stage's edges the tests lay boxes at (the chrome's, as the theme has it). */
const INSET = 16;
const face = (w = 128, h = 128) => barFace(w, h, [], KEYS);
const at = (p: Presenter, dpr: number) => (scale: number) => p.layout({ pose: 0, views: p.shown(0), scale, dpr });
const drawn = (dpr = 1) => at(genericPresenter(face(), null), dpr);

/** The 6220's photo's proportions (skins/rh-20: its display and frame), a 128 × 128 screen. */
const SLIM = photoSkin([520, 1000], [83, 22, 437, 966], [183, 216, 245, 247]);

describe("as large as fits", () => {
  it("fits a desktop window and a phone's", () => {
    expect(fitScale({ width: 1280, height: 716, dpr: 1.5 }, drawn(1.5))).toBe(3);
    expect(fitScale({ width: 390, height: 760, dpr: 3 }, drawn(3))).toBe(6);
  });

  it("keeps the room the stage keeps from the bars and the menu beside it", () => {
    // a room 8 px taller than the phone at 3 x: 3 x at its edges, 2 x 16 px from the bars above and below it
    const three = drawn(1)(3);
    const room: Room = { width: 4000, height: three.h + 8, dpr: 1 };
    const keep = { top: 16, right: 0, bottom: 16, left: 16 };
    expect(fitScale(room, drawn(1))).toBe(3);
    expect(fitScale({ ...room, keep }, drawn(1))).toBe(2);
    // the menu's edge alone across: as wide as the phone and 16 px, centred, it keeps 16 px from both sides
    const wide: Room = { width: three.w + 16, height: 4000, dpr: 1 };
    expect(standsIn(three, wide).x).toBe(true);
    expect(standsIn(three, { ...wide, keep: { top: 0, right: 0, bottom: 0, left: 16 } }).x).toBe(false);
  });

  it("fits the phone alone: the scale is the room's, whatever else the page shows", () => {
    // a room as wide as the phone at 3 x and its margins, no more: 3 x still
    const box = drawn(1.5)(3);
    const tight: Room = { width: box.w + 2 * L.margin, height: 716, dpr: 1.5 };
    expect(fitScale(tight, drawn(1.5))).toBe(3);
    // as the room widens the scale stays (the height decides)
    const scales = new Set<number>();
    for (let width = tight.width; width <= 1600; width += 7) scales.add(fitScale({ ...tight, width }, drawn(1.5)));
    expect([...scales]).toEqual([3]);
  });

  it("is the largest step whose phone stands in the stage: the photo's card and its ground cut at the edges", () => {
    // the 6220's proportions on an iPhone's stage: at 4 x its picture is 667 px high (the card 687, with the stage's
    // margin 695) and the phone in it 646 — a 650 px stage holds the phone, not the card
    const slim = barFace(128, 128, [SLIM], KEYS);
    const p = photoPresenter(slim, SLIM);
    if (!p) throw new Error("no photo");
    const room: Room = { width: 390, height: 650, dpr: 3 };
    const four = at(p, 3)(4);
    expect(four.h + 2 * L.margin).toBeGreaterThan(room.height);
    expect(standing(four).h).toBeLessThanOrEqual(room.height);
    expect(standsIn(four, room)).toEqual({ x: true, y: true });
    expect(fitScale(room, at(p, 3))).toBe(4);
    // what stands out of the stage is cut there, half each side, and scrolls nothing
    expect(overhang(four, room)).toEqual({ x: 0, y: four.h + 2 * L.margin - room.height });
    // a stage shorter than the phone itself: a step smaller, and a phone shown at 4 x there does not stand in it
    // (it scrolls: no overhang cut)
    const short: Room = { ...room, height: standing(four).h - 1 };
    expect(fitScale(short, at(p, 3))).toBe(3);
    expect(standsIn(four, short).y).toBe(false);
    expect(overhang(four, short)).toEqual({ x: 0, y: 0 });
  });

  it("folds the size control where whole it would stand over a key, rather than take a step down", () => {
    const room: Room = { width: 400, height: 600, dpr: 1 };
    // a phone of one key at its foot: under the whole control at 4 x, clear of its folded button
    const at = (scale: number) => {
      const w = 100 * scale;
      const h = 150 * scale;
      const item: SceneItem = {
        device: "phone",
        view: "front",
        side: "front",
        box: { x: 0, y: 0, w, h },
        body: { x: 0, y: 0, w, h },
        floor: h,
        screens: [],
        places: [{ key: 0, shape: { rect: { x: w - 250, y: h - 40, w: 30, h: 30 } } }],
        picture: null,
      };
      return { w, h, items: [item] };
    };
    // the View menu's button beside the control, whole or folded, as the shell measured them
    const whole = cornerBox(room, { w: 256, h: 46 }, INSET);
    const folded = cornerBox(room, { w: 176, h: 46 }, INSET);
    expect(folded).toEqual({ x: 400 - 16 - 176, y: 600 - 16 - 46, w: 176, h: 46 });
    expect(keysClear(at(4), room, whole)).toBe(false);
    expect(keysClear(at(4), room, folded)).toBe(true);
    expect(fitScale(room, at, [[whole]])).toBe(3);
    expect(fitScale(room, at, [[whole], [folded]])).toBe(4);
  });

  it("moves the immersive view's handle to the top left corner where in the middle it would stand over a key", () => {
    // a phone turned on its side: its height the stage's, a key on its top in the middle (a power key)
    const room: Room = { width: 800, height: 330, dpr: 1 };
    const at = (scale: number) => {
      const w = 100 * scale;
      const h = 150 * scale;
      const item: SceneItem = {
        device: "phone",
        view: "front",
        side: "front",
        box: { x: 0, y: 0, w, h },
        body: { x: 0, y: 0, w, h },
        floor: h,
        screens: [],
        places: [{ key: 0, shape: { rect: { x: w / 2 - 10, y: 0, w: 20, h: 8 } } }],
        picture: null,
      };
      return { w, h, items: [item] };
    };
    const middle = handleBox(room, { w: 80, h: 44 }, INSET);
    const aside = handleBox(room, { w: 80, h: 44 }, INSET, true);
    expect(middle).toEqual({ x: (800 - 80) / 2, y: 0, w: 80, h: 44 });
    expect(aside).toEqual({ x: 16, y: 0, w: 80, h: 44 });
    expect(keysClear(at(2), room, middle)).toBe(false);
    expect(keysClear(at(2), room, aside)).toBe(true);
    expect(fitScale(room, at, [[middle]])).toBe(1);
    expect(fitScale(room, at, [[middle], [aside]])).toBe(2);
  });

  it("keeps a screen clear of a control as it keeps a key", () => {
    const room: Room = { width: 390, height: 683, dpr: 3 };
    const scene = drawn(3)(5);
    const d = scene.items[0]?.screens[0]?.box ?? { x: 0, y: 0, w: 0, h: 0 };
    const over = { x: d.x + (room.width - scene.w) / 2, y: d.y + (room.height - scene.h) / 2, w: 10, h: 10 };
    expect(keysClear(scene, room, over)).toBe(false);
    expect(keysClear(scene, room, { ...over, y: over.y - 20 })).toBe(true);
  });

  it("leaves no key under the size control in the corner: a step smaller where the largest would cover one", () => {
    // an iPhone 15's stage in Safari (its bars and safe areas taken off)
    const phone: Room = { width: 390, height: 683, dpr: 3 };
    // the drawn phone at 6 x fits it to its foot, a key under the control; at 5 x every key is clear
    const box = cornerBox(phone, { w: 256, h: 46 }, INSET);
    expect(box).toEqual({ x: 390 - 16 - 256, y: 683 - 16 - 46, w: 256, h: 46 });
    expect(fitScale(phone, drawn(3))).toBe(6);
    expect(keysClear(drawn(3)(6), phone, box)).toBe(false);
    expect(keysClear(drawn(3)(5), phone, box)).toBe(true);
    expect(fitScale(phone, drawn(3), [[box]])).toBe(5);
    // a desktop's window, the phone with room round it: the control changes nothing
    const desk: Room = { width: 1280, height: 716, dpr: 1.5 };
    expect(fitScale(desk, drawn(1.5), [[cornerBox(desk, { w: 256, h: 32 }, INSET)]])).toBe(fitScale(desk, drawn(1.5)));
    // a shape's bounds
    expect(
      shapeBox({
        polygon: [
          [2, 3],
          [10, 1],
          [6, 9],
        ],
      }),
    ).toEqual({ x: 2, y: 1, w: 8, h: 8 });
    expect(shapeBox({ ellipse: { x: 1, y: 2, w: 3, h: 4 } })).toEqual({ x: 1, y: 2, w: 3, h: 4 });
  });

  it("leaves no key under a turned phone's controls, on a phone's window", () => {
    // a phone turned on its side: in the stage's bottom right corner under the phone's status, the phone's height its
    // own; never wider than the stage
    const turned: Room = { width: 844, height: 390, dpr: 3 };
    const controls = { w: 240, h: 142 };
    expect(cornerBox(turned, controls, INSET)).toEqual({ x: 844 - 16 - 240, y: 390 - 16 - 142, w: 240, h: 142 });
    expect(fitScale(turned, drawn(3), [[cornerBox(turned, controls, INSET)]])).toBe(fitScale(turned, drawn(3)));
    expect(cornerBox({ width: 200, height: 400 }, controls, INSET).w).toBe(200);
  });

  it("builds what floats in the shapes it may take: nothing on the desktop; the handle in the middle, then aside, or a phone's in its corner; the hidden bar's tab", () => {
    const room: Room = { width: 800, height: 600, dpr: 1 };
    const sizes = { aside: { w: 240, h: 100 }, handle: { w: 64, h: 24 } };
    // the desktop's and the tablet's stage controls are their bar's: nothing floats on the stage
    const desk = floatingSets(room, { phone: false, turned: false, immersive: false, inset: INSET, sizes });
    expect(desk).toEqual([[]]);
    expect(floatingShape(0, { immersive: false })).toEqual({ handleAside: false });
    // the immersive view: the handle in the middle, then aside
    const immersive = floatingSets(room, { phone: false, turned: false, immersive: true, inset: INSET, sizes });
    expect(immersive).toEqual([[handleBox(room, sizes.handle, INSET)], [handleBox(room, sizes.handle, INSET, true)]]);
    expect(floatingShape(1, { immersive: true })).toEqual({ handleAside: true });
    // a phone's window: nothing upright, its controls turned on its side (none in the immersive view)
    expect(floatingSets(room, { phone: true, turned: false, immersive: false, inset: INSET, sizes })).toEqual([[]]);
    expect(floatingSets(room, { phone: true, turned: true, immersive: false, inset: INSET, sizes })).toEqual([
      [cornerBox(room, sizes.aside, INSET)],
    ]);
    // its two parts measured each by itself: the status over controls that are wider, the corner between them free
    const parts = { ...sizes, status: { w: 180, h: 60 }, controls: { w: 240, h: 32 } };
    expect(floatingSets(room, { phone: true, turned: true, immersive: false, inset: INSET, sizes: parts })).toEqual([
      [
        { x: 800 - 16 - 180, y: 600 - 16 - 100, w: 180, h: 60 },
        { x: 800 - 16 - 240, y: 600 - 16 - 32, w: 240, h: 32 },
      ],
    ]);
    const away = { ...parts, aside: null };
    expect(floatingSets(room, { phone: true, turned: true, immersive: false, inset: INSET, sizes: away })).toEqual([
      [],
    ]);
    // a phone's window in the immersive view: the handle in the bottom right corner, flush with it, where its bar
    // comes back
    expect(floatingSets(room, { phone: true, turned: true, immersive: true, inset: INSET, sizes })).toEqual([
      [{ x: 800 - 64, y: 600 - 24, w: 64, h: 24 }],
    ]);
    // the phone's bar hidden by the person, upright: its tab in the bottom right corner, flush with it — not turned
    // on its side (the controls aside are the corner's), nor in the immersive view, nor on the desktop
    const tab = { w: 44, h: 44 };
    const hidden = { ...sizes, tab };
    expect(
      floatingSets(room, { phone: true, turned: false, immersive: false, stowed: true, inset: INSET, sizes: hidden }),
    ).toEqual([[{ x: 800 - 44, y: 600 - 44, w: 44, h: 44 }]]);
    expect(floatingSets(room, { phone: true, turned: false, immersive: false, inset: INSET, sizes: hidden })).toEqual([
      [],
    ]);
    expect(
      floatingSets(room, { phone: true, turned: true, immersive: false, stowed: true, inset: INSET, sizes: hidden }),
    ).toEqual([[cornerBox(room, sizes.aside, INSET)]]);
    expect(
      floatingSets(room, { phone: true, turned: false, immersive: true, stowed: true, inset: INSET, sizes: hidden })[0],
    ).toEqual([cornerBox(room, sizes.handle, 0)]);
    expect(
      floatingSets(room, { phone: false, turned: false, immersive: false, stowed: true, inset: INSET, sizes: hidden }),
    ).toEqual([[]]);
    // the toasts' lane on an upright phone's window: one line just above the bar, else two along the stage's top;
    // none turned on its side, in the immersive view, with the bar hidden, or on the desktop
    const lane = { ...sizes, lane: { one: 32, two: 52 } };
    expect(floatingSets(room, { phone: true, turned: false, immersive: false, inset: INSET, sizes: lane })).toEqual([
      [{ x: 8, y: 600 - 4 - 32, w: 800 - 16, h: 32 }],
      [{ x: 8, y: 8, w: 800 - 16, h: 52 }],
    ]);
    expect(floatingSets(room, { phone: true, turned: true, immersive: false, inset: INSET, sizes: lane })).toEqual([
      [cornerBox(room, sizes.aside, INSET)],
    ]);
    expect(floatingSets(room, { phone: true, turned: false, immersive: true, inset: INSET, sizes: lane })).toEqual([
      [cornerBox(room, sizes.handle, 0)],
    ]);
    expect(
      floatingSets(room, { phone: true, turned: false, immersive: false, stowed: true, inset: INSET, sizes: lane }),
    ).toEqual([[]]);
    expect(floatingSets(room, { phone: false, turned: false, immersive: false, inset: INSET, sizes: lane })).toEqual([
      [],
    ]);
    // nothing measured yet: nothing kept clear of, the shapes the same in number
    const none = { aside: null, handle: null };
    expect(floatingSets(room, { phone: false, turned: false, immersive: true, inset: INSET, sizes: none })).toEqual([
      [],
      [],
    ]);
  });

  it("is 1 when nothing fits, and at most 8", () => {
    expect(fitScale({ width: 100, height: 100, dpr: 1 }, drawn())).toBe(1);
    expect(fitScale({ width: 10_000, height: 10_000, dpr: 1 }, drawn())).toBe(8);
  });

  it("fits the photo by its own size", () => {
    const skin = photoSkin([1000, 2000], [100, 150, 700, 1700], [301, 402, 255, 257]);
    const f = barFace(128, 128, [skin], KEYS);
    const p = photoPresenter(f, skin);
    if (!p) throw new Error("no photo");
    const room = { width: 1920, height: 2000, dpr: 1 };
    const s = fitScale(room, at(p, 1));
    expect(s).toBe(2);
    const place: PhotoPlace = { view: { frame: [100, 150, 700, 1700] }, screen: [301, 402, 255, 257] };
    expect(photoGeometry(f, place, s).photoH + 2 * L.cardPad + 2 * L.margin).toBeLessThanOrEqual(room.height);
    expect(photoGeometry(f, place, s + 1).photoH + 2 * L.cardPad + 2 * L.margin).toBeGreaterThan(room.height);
    // a photo taller than the room: 1, the stage scrolls
    expect(fitScale({ width: 1280, height: 716, dpr: 1 }, at(p, 1))).toBe(1);
  });
});

describe("as large as fits on a phone of several poses", () => {
  /** A clamshell's photos: closed, its 128-pixel display 256 picture pixels wide on a frame 920 tall; open, its frame
   *  `tall` times as tall, the display as large. */
  const clamshell = (tall: number) => {
    const view = (id: string, pose: number, h: number) => {
      const v = photoSkin([600, h + 80], [40, 40, 520, h], [172, 300, 256, 256]).views[0];
      if (!v) throw new Error("no view");
      return { ...v, id, poses: [pose] };
    };
    const skin = { ...SLIM, views: [view("front@closed", 0, 920), view("front@open", 1, Math.round(920 * tall))] };
    const pose = (id: string, i: number) => ({
      id,
      title: id,
      sensed: false,
      hold: "upright" as const,
      displays: [0],
      keys: [],
      next: [1 - i],
    });
    const f = {
      ...barFace(128, 128, [skin], KEYS),
      form: "fold" as const,
      poses: [pose("closed", 0), pose("open", 1)],
    };
    const p = photoPresenter(f, skin);
    if (!p) throw new Error("no photo");
    return [0, 1].map((pose) => (scale: number, dpr: number) => p.layout({ pose, views: p.shown(pose), scale, dpr }));
  };
  /** A 1440 x 900 window's stage beside the menu docked open, between the top bar and the status bar. */
  const ROOM = { width: 1440 - 400, height: 900 - 48 - 40, dpr: 1 };
  const display = (s: { items: SceneItem[] }) => s.items[0]?.screens[0]?.box;

  it("stands every pose in the stage at one size, the tallest deciding, smaller than the least scale where need be", () => {
    const poses = clamshell(2.2);
    const [closed, open] = poses;
    if (!closed || !open) throw new Error("no poses");
    // open at the least scale, a device pixel a phone pixel, it stands out of the stage
    expect(standsIn(open(1, 1), ROOM).y).toBe(false);
    const fit = posesFit(ROOM, poses);
    expect(fit.scale).toBe(1);
    expect(fit.dpr).toBeGreaterThan(1);
    // both poses in the stage, the display the same size in each: one size
    for (const at of poses) expect(standsIn(at(fit.scale, fit.dpr), ROOM)).toEqual({ x: true, y: true });
    expect(display(open(fit.scale, fit.dpr))).toMatchObject({ w: display(closed(fit.scale, fit.dpr))?.w });
    // as large as that allows: a hundredth smaller a ratio and the open phone stands out again
    expect(standsIn(open(fit.scale, fit.dpr - 0.02), ROOM).y).toBe(false);
  });

  it("is the crisp fit at the room's pixel ratio where every pose stands at it", () => {
    const poses = clamshell(2.2);
    // a room every pose stands in at 2: the largest scale both do, no smaller than crisp
    const room = { width: 3000, height: 2300, dpr: 1 };
    const fit = posesFit(room, poses);
    expect(fit).toEqual({ scale: Math.min(...poses.map((at) => fitScale(room, (s) => at(s, 1)))), dpr: 1 });
    expect(fit.scale).toBe(2);
    // the closed phone alone would be larger: the open one decides
    const [closed] = poses;
    if (!closed) throw new Error("no poses");
    expect(fitScale(room, (s) => closed(s, 1))).toBeGreaterThan(2);
  });

  it("brings a phone of one pose into the stage too, where its least scale stands out", () => {
    // a phone on its side in a 390-wide window under a mouse: wider than the window at a device pixel a phone pixel
    const [, open] = clamshell(2.2);
    if (!open) throw new Error("no pose");
    const narrow = { width: 390, height: 760, dpr: 1 };
    expect(standsIn(open(1, 1), narrow)).not.toEqual({ x: true, y: true });
    const fit = posesFit(narrow, [open]);
    expect(fit.scale).toBe(1);
    expect(standsIn(open(fit.scale, fit.dpr), narrow)).toEqual({ x: true, y: true });
  });
});

describe("as large as fits between two crisp scales", () => {
  /** The demo communicator open, drawn: a display 640 pixels wide. */
  const wide = genericPresenter(communicatorOf(face()), null);
  const open = (scale: number, dpr: number) => wide.layout({ pose: 0, views: wide.shown(0), scale, dpr });
  /** A room `share` of the way from the open phone's width at scale 1 to its width at scale 2. */
  const roomAt = (share: number, dpr: number): Room => {
    const [one, two] = [standing(open(1, dpr)).w, standing(open(2, dpr)).w];
    return { width: one + share * (two - one), height: 4000, dpr };
  };
  const fitIn = (room: Room) => posesFit(room, [open]);

  it("fills the room a wide display's whole step leaves empty, on a fine screen", () => {
    const room = roomAt(0.7, 3);
    const fit = fitIn(room);
    expect(fit).toEqual({ scale: 1, dpr: 3 });
    const between = betweenFit(room, open, fit);
    if (between === null) throw new Error("none between");
    // drawn at the scale above, laid out finer than the screen: shown smaller
    expect(between.scale).toBe(2);
    expect(between.dpr).toBeGreaterThan(3);
    const shown = open(between.scale, between.dpr);
    expect(standsIn(shown, room)).toEqual({ x: true, y: true });
    // the room filled to a hundredth of its width, past the crisp size
    expect(standing(shown).w).toBeGreaterThan(room.width * 0.985);
    expect(standing(open(1, 3)).w).toBeLessThan(room.width * 0.65);
    // every edge the room keeps is kept
    const keep = { top: 8, right: 8, bottom: 8, left: 8 };
    const kept = betweenFit({ ...room, keep }, open, fit);
    if (kept === null) throw new Error("none between");
    expect(standing(open(kept.scale, kept.dpr)).w).toBeLessThanOrEqual(room.width - 16);
  });

  it("fills a computer's screen as well, of one device pixel a CSS pixel", () => {
    const coarse = roomAt(0.7, 1);
    const between = betweenFit(coarse, open, fitIn(coarse));
    if (between === null) throw new Error("none between");
    expect(standing(open(between.scale, between.dpr)).w).toBeGreaterThan(coarse.width * 0.985);
  });

  it("leaves the crisp size where the gain is small or the phone is laid out smaller already", () => {
    // under a tenth larger
    const tight = roomAt(0.05, 3);
    expect(betweenFit(tight, open, fitIn(tight))).toBeNull();
    // too narrow for the least scale: laid out smaller by `posesFit`
    const narrow: Room = { width: standing(open(1, 2)).w * 0.8, height: 4000, dpr: 2 };
    const small = fitIn(narrow);
    expect(small.dpr).toBeGreaterThan(2);
    expect(betweenFit(narrow, open, small)).toBeNull();
  });

  it("keeps every key and display clear of what floats on the stage", () => {
    const room = { ...roomAt(0.7, 3), height: open(1, 3).h * 1.6 };
    const fit = fitIn(room);
    const free = betweenFit(room, open, fit);
    if (free === null) throw new Error("none between");
    // a box as wide as the stage at its foot, just past the phone at the crisp size
    const foot = (room.height + open(1, 3).h) / 2 + 1;
    const set = [{ x: 0, y: foot, w: room.width, h: room.height - foot }];
    const clear = betweenFit(room, open, fit, [set]);
    expect(clear === null || clear.dpr > free.dpr).toBe(true);
    if (clear !== null) expect(set.every((b) => keysClear(open(clear.scale, clear.dpr), room, b))).toBe(true);
  });
});

describe("the shapes the pointer takes", () => {
  const all = (s: Shape, pts: [number, number][]) => pts.map(([x, y]) => contains(s, x, y));

  it("are ngfxe_skin::geom's: a rectangle half-open, an ellipse strictly within, a polygon by the even-odd rule", () => {
    const rect: Shape = { rect: { x: 10, y: 20, w: 30, h: 40 } };
    expect(
      all(rect, [
        [10, 20],
        [39.99, 59.99],
        [40, 30],
        [20, 60],
      ]),
    ).toEqual([true, true, false, false]);
    const ellipse: Shape = { ellipse: { x: 0, y: 0, w: 20, h: 10 } };
    expect(
      all(ellipse, [
        [10, 5],
        [0, 5],
        [1, 1],
      ]),
    ).toEqual([true, false, false]);
    const notch: Shape = {
      polygon: [
        [0, 0],
        [10, 0],
        [10, 10],
        [5, 5],
        [0, 10],
      ],
    };
    expect(
      all(notch, [
        [5, 2],
        [5, 8],
        [9, 8],
      ]),
    ).toEqual([true, false, true]);
  });

  it("round a rectangle's corners as its radii say", () => {
    const key: Shape = { rect: { x: 0, y: 0, w: 40, h: 30 }, r: [9, 9, 9, 9] };
    expect(
      all(key, [
        [0.5, 0.5],
        [9, 9],
        [20, 0.5],
        [39.5, 29.5],
      ]),
    ).toEqual([false, true, true, false]);
    const vol: Shape = { rect: { x: 0, y: 0, w: 18, h: 44 }, r: [5, 0, 0, 5] };
    expect(
      all(vol, [
        [0.5, 0.5],
        [17.9, 0.1],
        [17.9, 43.9],
        [0.5, 43.5],
      ]),
    ).toEqual([false, true, true, false]);
  });
});

describe("the row", () => {
  const item = (view: string, side: SceneItem["side"], w: number, h: number, floor: number): SceneItem => ({
    device: "phone",
    view,
    side,
    box: { x: 0, y: 0, w, h },
    body: { x: 0, y: 0, w, h },
    floor,
    screens: [],
    places: [{ key: 1, shape: { rect: { x: 1, y: 1, w: 2, h: 2 } } }],
    picture: null,
  });

  it("stands one item where it was made", () => {
    const one = item("front", "front", 100, 200, 190);
    expect(row([one], 0)).toEqual({ items: [one], w: 100, h: 200, anchor: 0 });
  });

  it("stands the left view at the anchor's left, the others at its right, all on one floor", () => {
    const r = row(
      [item("front", "front", 100, 200, 190), item("back", "back", 100, 200, 190), item("left", "left", 40, 220, 200)],
      0,
    );
    expect(r.items.map((i) => i.view)).toEqual(["left", "front", "back"]);
    expect(r.items[r.anchor]?.view).toBe("front");
    expect(r.items.map((i) => i.box.x)).toEqual([0, 40, 140]);
    expect(new Set(r.items.map((i) => i.floor)).size).toBe(1);
    expect(r.w).toBe(240);
    // the places move with their item
    expect(r.items[1]?.places[0]?.shape).toEqual({ rect: { x: 41, y: 11, w: 2, h: 2 } });
  });
});

describe("a communicator's photos", () => {
  /** Open, its wide display 640 pixels across 1280 picture pixels, 20 a millimetre; closed, its cover's 130 across 260,
   *  10 a millimetre; `cover`: whether the closed one places its display. */
  const photos = (cover = true) => {
    const view = (id: string, pose: number, size: [number, number], display: number, rect: SkinRect, scale: number) => {
      const v = photoSkin(size, [0, 0, ...size], rect).views[0];
      if (!v) throw new Error("no view");
      const screens = display === 1 && !cover ? [] : [{ display, rect, rotate: 0 }];
      return { ...v, id, poses: [pose], scale, screens };
    };
    const skin = {
      ...SLIM,
      views: [
        view("front@open", 0, [2960, 2320], 0, [300, 200, 1280, 400], 20),
        view("front@closed", 1, [570, 1480], 1, [155, 200, 260, 260], 10),
      ],
    };
    return photoPresenter({ ...communicatorOf(face()), skins: [skin] }, skin);
  };

  it("have in each pose the display seen in it on whole pixels, and a real size", () => {
    const p = photos();
    if (!p) throw new Error("no photo");
    const exact = [0, 1].map((pose) => {
      const s = p.layout({ pose, views: p.shown(pose), scale: 3, dpr: 1 }).items[0]?.screens[0];
      return [s?.display, s?.exact?.w, s?.exact?.h];
    });
    expect(exact).toEqual([
      [0, 1920, 600],
      [1, 390, 390],
    ]);
    // device pixels a millimetre at scale 1: half a picture pixel's, 20 and 10 of them a millimetre
    expect([0, 1].map((pose) => p.perMm({ pose, views: p.shown(pose) }))).toEqual([10, 5]);
  });

  it("are none where a pose's display is placed in no view", () => {
    expect(photos(false)).toBeNull();
  });

  it("leave the view of the keyboard by itself to a close up", () => {
    const p = photos();
    const skin = p?.skin;
    const front = skin?.views[0];
    if (!skin || !front) throw new Error("no photo");
    const keyboard = { ...front, id: "keyboard@open", side: "keyboard" as const, screens: [] };
    const more = { ...skin, views: [keyboard, ...skin.views] };
    const q = photoPresenter({ ...communicatorOf(face()), skins: [more] }, more);
    expect([0, 1].map((pose) => q?.views(pose).map((v) => v.id))).toEqual([["front@open"], ["front@closed"]]);
    expect([0, 1].map((pose) => keyboardView(more, pose)?.id)).toEqual(["keyboard@open", undefined]);
  });
});
