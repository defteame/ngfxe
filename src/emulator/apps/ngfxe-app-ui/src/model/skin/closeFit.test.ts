// SPDX-License-Identifier: MPL-2.0
// A phone that takes all of a phone's window (`./edgePills.ts`'s `Takes`): as large as it can be with itself and every
// sign beside it whole, in every such window, upright and on its side, with the browser's bars and without; one held
// sideways with its display, its keys and the signs whole, its case over the window's edges, and with the bar hidden no
// smaller than beside it.

import { describe, expect, it } from "vitest";

import { betweenEnds, fitRoomOf, largerBeside, NO_ENDS, withEnds, type Ends } from "../../features/phone/stage/fitRoom";
import { largePhones, type LargePhone } from "../../test/largePhones";
import { CLOSE, CLOSE_GAIN, OVER, withPills, type Takes } from "./edgePills";
import {
  allClear,
  betweenFit,
  caseBox,
  posesFit,
  shapeBox,
  standing,
  type Box,
  type PosesFit,
  type Scene,
} from "./scene";
import { edgeOf } from "./silhouette";

/** A phone's bar under the page or beside it, and the strip for a message over it, CSS pixels. */
const [BAR, STRIP] = [44, 44];

/** The windows, upright: each with its browser's bars, without them, and with a message under the phone. */
const SIZES = [
  [360, 640],
  [360, 740],
  [375, 667],
  [390, 664],
  [390, 844],
  [393, 659],
  [393, 852],
  [412, 915],
  [430, 739],
  [430, 932],
] as const;

/** The stages of two iPhones on their sides (932x430, 852x393), and of low windows on theirs: less the safe areas, with
 *  the page's bar and without it. */
const SIDEWAYS = [
  [814, 345],
  [873, 345],
  [747, 348],
  [806, 348],
  [814, 409],
  [734, 314],
  [676, 316],
  [734, 372],
  [667, 331],
  [623, 331],
  [915, 360],
  [871, 360],
  [800, 310],
  [734, 270],
] as const;

/** The room of a phone in a window `w` by `h`: one held sideways lies on its side in a page that stands. */
function roomIn(q: LargePhone, w: number, h: number, strip: number) {
  const free = w > h ? { width: w - BAR, height: h - strip } : { width: w, height: h - BAR - strip };
  const lies = w < h && q.face.poses[q.pose]?.hold === "right";
  return { width: lies ? free.height : free.width, height: lies ? free.width : free.height, dpr: 3 };
}

const WINDOWS = SIZES.flatMap(([w, h]) =>
  [0, STRIP].flatMap((strip) => [
    { tag: `${String(w)}x${String(h)} strip ${String(strip)}`, w, h, strip },
    { tag: `${String(h)}x${String(w)} strip ${String(strip)}`, w: h, h: w, strip },
  ]),
);

const PHONES = largePhones();

const takesOf = (q: LargePhone): Takes => (q.face.poses[q.pose]?.hold === "right" ? "over" : "close");

/** `arrow`: the hidden bar's, where it lies on the stage. */
function shown(q: LargePhone, room: ReturnType<typeof roomIn>, arrow?: Box) {
  const beside = (ends: Ends) => (scale: number, dpr: number) => {
    const scene = q.p.layout({ pose: q.pose, views: q.p.shown(q.pose), scale, dpr });
    return withEnds(withPills(scene, q.face, betweenEnds(room, ends), q.cases, takesOf(q)), ends);
  };
  const none = { top: 0, right: 0, bottom: 0, left: 0 };
  const keeps = { beside: none, drawn: false, sideways: false, alone: false, across: false, down: false };
  const fitRoom = fitRoomOf(room, { ...keeps, takes: takesOf(q) });
  const clear = arrow === undefined ? [] : [[arrow]];
  const ends = takesOf(q) === "over" ? largerBeside(fitRoom, clear, beside) : NO_ENDS;
  const at = beside(ends);
  const crisp = posesFit(fitRoom, [at], clear);
  const between = betweenFit(fitRoom, [at], crisp, clear, CLOSE_GAIN);
  const fit: PosesFit = between ?? crisp;
  // a drawn phone's parts are laid on whole pixels: it grows by steps
  const more = between === null ? CLOSE_GAIN + 0.005 : q.p.kind === "generic" ? 1.02 : 1.004;
  return { at, ends, fitRoom, fit, more, scene: at(fit.scale, fit.dpr) };
}

const seen = PHONES.flatMap((q) => [
  ...WINDOWS.map((w) => {
    const room = roomIn(q, w.w, w.h, w.strip);
    return { title: `${q.title} in ${w.tag}`, q, room, ...shown(q, room) };
  }),
  ...SIDEWAYS.map(([width, height]) => {
    const room = { width, height, dpr: 3 };
    return { title: `${q.title} in a stage of ${String(width)}x${String(height)}`, q, room, ...shown(q, room) };
  }),
]);

/** What of a scene is where in its room: `b` as the stage's own box. */
const inRoom = (scene: Scene, room: { width: number; height: number }, b: Box) => ({
  left: b.x + (room.width - scene.w) / 2,
  top: b.y + (room.height - scene.h) / 2,
  right: (room.width + scene.w) / 2 - b.x - b.w,
  bottom: (room.height + scene.h) / 2 - b.y - b.h,
});

/** A button's sign, in its middle. */
const signIn = (b: Box): Box => ({ x: b.x + b.w / 2 - 7, y: b.y + b.h / 2 - 7, w: 14, h: 14 });

describe("a phone that takes all of a phone's window", () => {
  it("stands in it whole, 6 px and more from its edges, or runs over them, its display and its keys in it", () => {
    for (const { title, scene, room } of seen) {
      const free = inRoom(scene, room, standing(scene));
      if (scene.kept === undefined) {
        // a drawn phone has a least size: the lowest stage has a few pixels less for it and its sign
        expect(Math.min(...Object.values(free)), title).toBeGreaterThan(scene.cramped === true ? 3 : CLOSE - 0.6);
        continue;
      }
      const off = (b: Box) => Math.min(...Object.values(inRoom(scene, room, b)));
      for (const i of scene.items) {
        for (const s of i.screens) expect(off(s.box), title).toBeGreaterThan(OVER - 1);
        for (const p of i.places)
          if ("key" in p && p.pill === undefined) expect(off(shapeBox(p.shape)), title).toBeGreaterThan(CLOSE - 1);
      }
    }
  });

  it("shows a picture's display on a page on its side as large as upright, but for a keyboard's under it", () => {
    for (const q of PHONES.filter((o) => takesOf(o) === "over" && o.p.kind === "picture")) {
      const wide = (width: number, height: number) =>
        shown(q, { width, height, dpr: 3 }).scene.items[0]?.screens[0]?.box.w ?? 0;
      // the rows of a keyboard need the height that a page on its side has the least of
      const least = q.title.startsWith("ra-2") ? 0.95 : 1;
      // two iPhones' browsers, upright over the page's bar and on their sides without it, in Safari and in Chrome
      for (const [upright, sides] of [
        [wide(739 - BAR, 430), [wide(814, 345), wide(747, 348)]],
        [wide(659 - BAR, 393), [wide(734, 314), wide(676, 316)]],
      ] as const)
        for (const side of sides) expect(side / upright, q.title).toBeGreaterThan(least);
    }
  });

  it("has every sign whole beside its case, off it and off the window's edge, and as much for a finger", () => {
    for (const { title, q, scene, room } of seen)
      for (const item of scene.items) {
        const c = caseBox(item);
        for (const p of item.places) {
          if (p.pill === undefined) continue;
          const { box, side, on } = p.pill;
          const name = `${title}: ${"key" in p ? (q.face.names[p.key] ?? "") : "lid"}`;
          // on the case only where that runs over the stage's edges
          expect(on, name).not.toBe("edge");
          if (on !== "page") expect(scene.kept, name).toBeDefined();
          // the sign itself, in the button's middle, as far off the window's edges as a key
          expect(Math.min(...Object.values(inRoom(scene, room, signIn(box)))), name).toBeGreaterThan(CLOSE - 1);
          expect(side === "top" ? box.h : box.w, name).toBeGreaterThan(17.4);
          expect(Math.min(...Object.values(inRoom(scene, room, box))), name).toBeGreaterThan(-0.1);
          const hit = shapeBox(p.shape);
          // what of it is in the window, from its edge inwards
          const has = inRoom(scene, room, hit)[side] + (side === "top" ? hit.h : hit.w);
          if ("key" in p) expect(has, name).toBeGreaterThan(23.4);
          // off the case where it stands
          const s = q.cases(item.view);
          const own = p.pill.own;
          const along = side === "top" ? [box.x, box.x + box.w] : [box.y, box.y + box.h];
          const whole = {
            top: Math.min(c.y, own.y),
            left: Math.min(c.x, own.x),
            right: Math.max(c.x + c.w, own.x + own.w),
          };
          let edge = item.picture === null ? whole[side] : { top: c.y, left: c.x, right: c.x + c.w }[side];
          if (s !== null && item.picture !== null) {
            const [x0, y0, x1] = item.picture.src;
            const k = (x1 - x0) / item.body.w;
            const zero = side === "top" ? x0 - item.body.x * k : y0 - item.body.y * k;
            const at = edgeOf(s, side, zero + (along[0] ?? 0) * k, zero + (along[1] ?? 0) * k);
            if (at !== null) edge = side === "top" ? item.body.y + (at - y0) / k : item.body.x + (at - x0) / k;
          }
          const off = { top: edge - box.y - box.h, left: edge - box.x - box.w, right: box.x - edge }[side];
          if (on === "page") expect(off, name).toBeGreaterThan(1);
          else expect(off, name).toBeLessThan(-14);
        }
      }
  });

  it("has its signs off its keys, its displays and each other", () => {
    const meet = (a: Box, b: Box) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
    for (const { title, scene } of seen) {
      const all = scene.items.flatMap((i) => i.places);
      const signs = [
        ...new Map(
          all.flatMap(({ pill }) =>
            pill ? [[JSON.stringify(pill.box), pill.on === "page" ? pill.box : signIn(pill.box)]] : [],
          ),
        ).values(),
      ];
      const others = [
        ...scene.items.flatMap((i) => i.screens.map((s) => s.box)),
        ...all.flatMap((p) => ("key" in p && p.pill === undefined ? [shapeBox(p.shape)] : [])),
      ];
      signs.forEach((a, i) => {
        expect([...others, ...signs.slice(i + 1)].filter((b) => meet(a, b)).length, title).toBe(0);
      });
    }
  });

  it("is as large as that lets it, but for a crisp size within two hundredths", () => {
    for (const { title, at, fitRoom, fit, more } of seen) {
      const larger = at(fit.scale, fit.dpr / more);
      const free = Object.values(inRoom(larger, fitRoom, standing(larger)));
      const fits =
        larger.kept === undefined ? Math.min(...free) >= CLOSE : Math.min(free[0] ?? 0, free[2] ?? 0) >= CLOSE;
      expect(fits && larger.cramped !== true, title).toBe(false);
    }
  });
});

describe("a phone held sideways whose window's bar is hidden", () => {
  /** The bar's arrow at the glass's end of a page turned either way, as the phone has it: over at its right, under at
   *  its left. */
  const arrows = ({ width, height }: { width: number; height: number }) => [
    { x: width - 24, y: 0, w: 24, h: 51 },
    { x: 0, y: height - 51, w: 24, h: 51 },
  ];
  const wide = (scene: Scene) => scene.items[0]?.screens[0]?.box.w ?? 0;
  const over = PHONES.filter((q) => takesOf(q) === "over");
  /** A drawn phone's parts are laid on whole pixels: between two windows as good as alike it is a step apart. */
  const step = ({ p }: LargePhone) => (p.kind === "generic" ? 0.997 : 1);
  // those stages, and three windows of a glass that keeps nothing for itself
  const rooms = [...SIDEWAYS, [640, 360] as const, [667, 375] as const, [915, 412] as const].map(([width, height]) => ({
    width,
    height,
    dpr: 3,
  }));

  // a test for each phone: it is laid out anew at many sizes for each of the stages, long on a busy host
  it.each(over.map((q) => [q.title, q] as const))(
    "is no smaller than beside the bar, with nothing of it under the arrow: %s",
    (_, q) => {
      for (const room of rooms) {
        const barred = wide(shown(q, { ...room, width: room.width - BAR }).scene);
        for (const arrow of arrows(room)) {
          const { scene, ends } = shown(q, room, arrow);
          const title = `${String(room.width)}x${String(room.height)}, arrow at ${String(arrow.x)}`;
          expect(wide(scene), title).toBeGreaterThan(barred * step(q) - 0.5);
          expect(allClear(scene, room, [arrow]), title).toBe(true);
          const beside = arrow.x > 0 ? { left: 0, right: 24 } : { left: 24, right: 0 };
          expect([NO_ENDS, beside], title).toContainEqual(ends);
        }
      }
    },
  );

  it("stands beside the arrow where it is larger there, else in the stage's middle", () => {
    const [atRight, atLeft] = [
      { left: 0, right: 24 },
      { left: 24, right: 0 },
    ];
    const cases = [
      ["rm-12 front generic", 814, 345, [atRight, atLeft]],
      ["rm-12 front generic", 932, 430, [NO_ENDS, NO_ENDS]],
      ["ra-2 open picture", 734, 372, [atRight, NO_ENDS]],
      ["rm-12 front picture", 734, 372, [NO_ENDS, NO_ENDS]],
    ] as const;
    expect(over.length).toBeGreaterThan(1);
    for (const [title, width, height, ends] of cases) {
      const q = over.find((o) => o.title === title);
      // a picture needs the assets checked out
      if (q === undefined) continue;
      const room = { width, height, dpr: 3 };
      expect(
        arrows(room).map((arrow) => shown(q, room, arrow).ends),
        title,
      ).toEqual(ends);
    }
  });
});
