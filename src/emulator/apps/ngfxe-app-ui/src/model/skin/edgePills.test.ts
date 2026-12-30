// SPDX-License-Identifier: MPL-2.0
// The page's own buttons for the keys of a phone's edge: where they stand along it and how far off it, what a finger has
// of them, the phone in the middle and as large as without them, and every built-in skin's.

import { describe, expect, it } from "vitest";

import { SUITE, WINDOWS, roomOn } from "../../test/windows";
import { along, isSliver, PILL_ROOM, pillWays, withPills } from "./edgePills";
import { allClear, caseBox, sceneHit, shapeBox, standing, standsIn, type Box, type Pill, type Scene } from "./scene";
import { keyPlaces } from "./keys";
import { MAX_SCALE } from "./layout";
import type { Silhouette } from "./silhouette";

const box = (x: number, y: number, w: number, h: number): Box => ({ x, y, w, h });

const FACE = { names: ["volup", "voldown", "power", "send", "end", "5"], kinds: Array<"press">(6).fill("press") };
const [VOLUP, VOLDOWN, POWER, SEND, END] = [0, 1, 2, 3, 4];
/** The call keys on the case's upper edge, as the Nokia 7710 has them. */
const OVER = { ...FACE, places: [null, null, null, 0, 1, null].map((s) => (s === null ? null : edge("top", s))) };

function edge(side: "left" | "top" | "right", slot: number) {
  return { on: "edge", side, slot } as const;
}

/** A phone of 200 by 400 in a picture with no ground, in a card of 10 round it; `keys`: their boxes by key. */
const phone = (keys: Readonly<Record<number, Box>>, side = "front"): Scene =>
  ({
    pose: 0,
    scale: 1,
    dpr: 2,
    w: 220,
    h: 420,
    anchor: 0,
    items: [
      {
        view: "a",
        side,
        box: box(0, 0, 220, 420),
        body: box(10, 10, 200, 400),
        floor: 410,
        screens: [],
        places: Object.entries(keys).map(([key, rect]) => ({ key: Number(key), shape: { rect } })),
        // two picture pixels a CSS pixel
        picture: { photoW: 400, photoH: 800, src: [0, 0, 400, 800] },
      },
    ],
  }) as unknown as Scene;

const WIDE = { width: 800, height: 900 };
const none = () => null;

/** The scene's buttons by key. */
const pillsOf = (s: Scene): Record<number, Pill> =>
  Object.fromEntries(s.items.flatMap((i) => i.places.flatMap((p) => ("key" in p && p.pill ? [[p.key, p.pill]] : []))));

/** A scene's button for `key`, its shape, and the phone's own box. */
function at(s: Scene, key: number) {
  const item = s.items[0];
  const place = item?.places.find((p) => "key" in p && p.key === key);
  if (item === undefined || place === undefined || !("key" in place) || place.pill === undefined)
    throw new Error("none");
  return { pill: place.pill, shape: shapeBox(place.shape), body: caseBox(item) };
}

/** The room between the phone's own box and the scene's edges: left, over, right, under. */
const roundOf = (s: Scene) => {
  const c = caseBox(s.items[0] ?? { body: box(0, 0, 0, 0), picture: null });
  return [c.x, c.y, s.w - c.x - c.w, s.h - c.y - c.h].map((v) => Math.round(v * 10) / 10);
};

describe("the buttons of an edge", () => {
  it("stand at their keys, too near ones spread and nearly even gaps made even", () => {
    const keys = (n: number) => Array<number>(n).fill(40);
    expect(along([100, 120, 300], keys(3))).toEqual([86, 134, 300]);
    expect(along([20, 92, 162], keys(3))).toEqual([20, 91, 162]);
    // clearly another group: left where its keys are
    expect(along([20, 68, 162], keys(3))).toEqual([20, 68, 162]);
    expect(along([10], keys(1))).toEqual([10]);
    // a long one takes its own length of it
    expect(along([100, 120], [72, 40])).toEqual([78, 142]);
  });

  it("have the lid's among them, beside the edge that takes it, which answers as before", () => {
    const strip = {
      polygon: [
        [200, 180],
        [210, 180],
        [210, 260],
        [200, 260],
      ] as [number, number][],
    };
    const lidded = (keys: Readonly<Record<number, Box>>): Scene => {
      const s = phone(keys);
      return { ...s, items: s.items.map((i) => ({ ...i, places: [...i.places, { move: 1, shape: strip }] })) };
    };
    const handle = (s: Scene) => {
      const place = s.items[0]?.places.find((p) => "move" in p);
      const over = s.w / 2 - 110;
      expect(shapeBox(place?.shape ?? strip)).toEqual(box(200 + over, 180, 10, 80));
      return place?.pill;
    };
    const alone = withPills(lidded({}), FACE, WIDE, none);
    const [before, , after] = roundOf(alone);
    expect(before).toBe(after);
    expect(after).toBeGreaterThanOrEqual(PILL_ROOM);
    const lidHandle = handle(alone);
    expect(lidHandle).toMatchObject({ side: "right", box: { y: 190, w: 22, h: 40 } });
    expect((lidHandle?.box.x ?? 0) + PILL_ROOM - 2).toBeCloseTo(alone.w - (after ?? 0) + PILL_ROOM, 6);
    expect(pillWays(alone)).toEqual({ across: true, down: false });
    // a key's button near it: both give way
    const right = { ...FACE, places: FACE.names.map((_, k) => (k === POWER ? edge("right", 0) : null)) };
    const beside = withPills(lidded({ [POWER]: box(206, 190, 6, 40) }), right, WIDE, none);
    const [key, lid] = [at(beside, POWER).pill.box, handle(beside)?.box];
    expect((lid?.y ?? 0) - key.y - key.h).toBeCloseTo(8, 6);
  });

  it("have the lid's at the middle of the phone on an edge that runs down, beside its strip, clear of a key's", () => {
    // the phone is 10 to 410 down and 10 to 210 across
    const tidy = (n: number) => Math.round(n * 1e6) / 1e6;
    const lidOn = (strip: Box, keys: Readonly<Record<number, Box>> = {}, face: typeof FACE = FACE) => {
      const s = phone(keys);
      const items = s.items.map((i) => ({ ...i, places: [...i.places, { move: 1, shape: { rect: strip } }] }));
      const laid = withPills({ ...s, items }, face, WIDE, none);
      const [item, place] = [laid.items[0], laid.items[0]?.places.find((p) => "move" in p)];
      if (item === undefined || place?.pill === undefined) throw new Error("none");
      const [{ body }, pill] = [item, place.pill.box];
      const downOf = (b: Box) => tidy(b.y + b.h / 2 - body.y + 10);
      return { laid, downOf, down: downOf(pill), across: tidy(pill.x + pill.w / 2 - body.x + 10) };
    };
    // the strip's own middle is 130, 300 and 210
    expect([box(200, 20, 10, 220), box(200, 200, 10, 200), box(10, 20, 10, 380)].map((b) => lidOn(b).down)).toEqual([
      210, 220, 210,
    ]);
    // no farther than the strip reaches under all of it, and beside the middle of one shorter than it
    expect([box(200, 300, 10, 100), box(200, 20, 10, 100)].map((b) => lidOn(b).down)).toEqual([320, 100]);
    expect(lidOn(box(200, 300, 10, 30)).down).toBe(315);
    // an edge that lies keeps it at the strip's middle
    expect(lidOn(box(20, 10, 80, 10)).across).toBe(60);
    // a key before the strip's middle and past the phone's: each on its own side of the other
    const right = { ...FACE, places: FACE.names.map((_, k) => (k === POWER ? edge("right", 0) : null)) };
    const { laid, downOf, down } = lidOn(box(200, 100, 10, 300), { [POWER]: box(206, 215, 6, 20) }, right);
    expect(down).toBeLessThan(210);
    expect(downOf(at(laid, POWER).pill.box) - down).toBe(48);
  });

  it("are of keys that a picture shows as a sliver of the rim, no round one", () => {
    expect([isSliver(box(0, 0, 6, 40)), isSliver(box(0, 0, 40, 6)), isSliver(box(0, 0, 30, 45))]).toEqual([
      true,
      true,
      true,
    ]);
    expect([isSliver(box(0, 0, 40, 40)), isSliver(box(0, 0, 30, 44.9))]).toEqual([false, false]);
    expect(pillsOf(withPills(phone({ [POWER]: box(100, 8, 30, 30) }), FACE, WIDE, none))).toEqual({});
  });

  it("stand 2 off the case, 22 thick, and a finger has 44 out from there", () => {
    const { pill, shape, body } = at(withPills(phone({ [POWER]: box(100, 8, 40, 8) }), FACE, WIDE, none), POWER);
    expect([body.y - pill.box.y - pill.box.h, pill.box.h, pill.box.w]).toEqual([2, 22, 40]);
    expect(pill.box.x + pill.box.w / 2).toBe(pill.own.x + pill.own.w / 2);
    expect([body.y - shape.y, shape.h, shape.w]).toEqual([46, 44, 60]);
  });

  it("have a volume rocker on one, half a key each, at least 72 long", () => {
    const s = withPills(phone({ [VOLUP]: box(8, 60, 6, 30), [VOLDOWN]: box(8, 92, 6, 30) }), FACE, WIDE, none);
    const [up, down] = [at(s, VOLUP), at(s, VOLDOWN)];
    expect(up.pill.box).toEqual(down.pill.box);
    expect([up.pill.box.h, up.pill.part, down.pill.part, up.pill.of]).toEqual([72, 0, 1, 2]);
    expect(up.shape.y + up.shape.h).toBe(down.shape.y);
    const long = withPills(phone({ [VOLUP]: box(8, 60, 6, 60), [VOLDOWN]: box(8, 122, 6, 60) }), FACE, WIDE, none);
    expect(at(long, VOLUP).pill.box.h).toBe(122);
  });

  it("stand each by the case's own edge at its place, once its picture is read", () => {
    // the case's upper edge slopes: 20 picture pixels lower under the left key than under the right one
    const slope: Silhouette = { step: 100, left: [], right: [], top: [40, 40, 20, 20], tone: null };
    const s = withPills(phone({ [SEND]: box(40, 12, 40, 6), [END]: box(140, 12, 40, 6) }), OVER, WIDE, () => slope);
    const up = at(s, SEND);
    const [send, end] = [SEND, END].map((k) => at(s, k).pill.box);
    const top = s.items[0]?.body.y ?? 0;
    expect((send?.y ?? 0) + (send?.h ?? 0) - top).toBe(18);
    expect((end?.y ?? 0) + (end?.h ?? 0) - top).toBe(8);
    expect(up.body.y).toBeGreaterThan(0);
  });

  it("are on the other side of a phone's back, and none is where a view shows the edge itself", () => {
    const keys = { [VOLUP]: box(205, 60, 6, 40) };
    expect(at(withPills(phone(keys, "back"), FACE, WIDE, none), VOLUP).pill.side).toBe("right");
    expect(pillsOf(withPills(phone(keys, "left"), FACE, WIDE, none))).toEqual({});
  });

  it("leave the phone in the middle, the same room at both its ends", () => {
    const s = phone({ [VOLUP]: box(8, 60, 6, 40), [POWER]: box(100, 8, 40, 6) });
    const [left, over, right, under] = roundOf(withPills(s, FACE, WIDE, none));
    expect(left).toBe(right);
    expect(over).toBe(under);
    expect([left, over].every((v) => (v ?? 0) >= PILL_ROOM)).toBe(true);
    expect(pillWays(withPills(s, FACE, WIDE, none))).toEqual({ across: true, down: true });
    expect(pillWays(s)).toEqual({ across: false, down: false });
  });

  it("are thinner where the stage has less, down to their sign, then over the rim; the phone keeps its size", () => {
    const s = phone({ [POWER]: box(100, 18, 40, 8) });
    const c = caseBox(s.items[0] ?? { body: box(0, 0, 0, 0), picture: null });
    /** How far the button's ends are off the case and what the phone has over and under it, in a stage with `more`. */
    const inStage = (more: number) => {
      const room = { width: 800, height: c.h + more };
      const tight = withPills(s, FACE, room, none);
      expect(standing(tight)).toMatchObject({ w: standing(s).w, h: standing(s).h });
      expect(standsIn(tight, room).y).toBe(true);
      const { pill, body } = at(tight, POWER);
      const over = body.y + (room.height - tight.h) / 2;
      const off = body.y - pill.box.y - pill.box.h;
      return [off, off + pill.box.h, over, more - over].map((v) => Math.round(v * 10) / 10);
    };
    expect(inStage(60)).toEqual([2, 24, 30, 30]);
    expect(inStage(48)).toEqual([2, 22, 24, 24]);
    expect(inStage(32)).toEqual([1, 15, 16, 16]);
    // not even the sign's room over it: the phone a little lower
    expect(inStage(20)).toEqual([1, 15, 16, 4]);
    expect(inStage(13)).toEqual([0, 13, 13, 0]);
    expect(inStage(10)).toEqual([-2, 10, 10, 0]);
  });

  it("have as much in the stage for a pointer, however thin they are", () => {
    const s = phone({ [POWER]: box(100, 18, 40, 8) });
    const c = caseBox(s.items[0] ?? { body: box(0, 0, 0, 0), picture: null });
    const inStage = (more: number) => {
      const room = { width: 800, height: c.h + more };
      const tight = withPills(s, FACE, room, none);
      const { shape } = at(tight, POWER);
      return Math.round(shape.y + shape.h + (room.height - tight.h) / 2);
    };
    expect([52, 40, 20, 10].map(inStage)).toEqual([24, 24, 24, 24]);
  });

  it("are hit outside the picture, and so is the key on it", () => {
    const s = withPills(phone({ [POWER]: box(100, 8, 40, 8) }), FACE, WIDE, none);
    const { pill } = at(s, POWER);
    const middle = (b: Box): [number, number] => [b.x + b.w / 2, b.y + b.h / 2];
    expect(sceneHit(s, ...middle(pill.box))).toEqual({ device: undefined, key: POWER });
    expect(sceneHit(s, ...middle(pill.own))).toEqual({ device: undefined, key: POWER });
  });
});

describe("a sign without room beside the case", () => {
  /** The phone's picture, as light at each of its pixels as `light` says, read in cells of ten. */
  const cased = (light: (x: number, y: number) => number): Silhouette => ({
    step: 100,
    left: Array<number>(8).fill(0),
    right: Array<number>(8).fill(400),
    top: Array<number>(4).fill(0),
    tone: {
      cell: 10,
      across: 40,
      light: Float32Array.from({ length: 40 * 80 }, (_, i) => light(10 * (i % 40) + 5, 10 * Math.floor(i / 40) + 5)),
    },
  });
  const NARROW = { width: 204, height: 900 };
  const keys = { [VOLUP]: box(10, 100, 4, 30), [VOLDOWN]: box(10, 140, 4, 30) };
  /** The rocker's button in a stage of `room`, its box in the picture's pixels. */
  const stands = (s: Silhouette | null, scene = phone(keys), room = NARROW) => {
    const laid = withPills(scene, FACE, room, () => s);
    const { pill } = at(laid, VOLUP);
    const from = laid.items[0]?.body ?? box(0, 0, 0, 0);
    const [x, y, w, h] = [pill.box.x - from.x, pill.box.y - from.y, pill.box.w, pill.box.h].map((v) => 2 * v);
    return { on: pill.on, box: box(x ?? 0, y ?? 0, w ?? 0, h ?? 0) };
  };

  it("stands on it at its key, in the ink that is read there", () => {
    const [silver, black] = [stands(cased(() => 0.6)), stands(cased(() => 0.02))];
    expect([silver.on, black.on]).toEqual(["light", "dark"]);
    // its middle at the rocker's, all of it on the case
    expect(silver.box.y + silver.box.h / 2).toBeCloseTo(250, 0);
    expect(silver.box.x).toBeGreaterThanOrEqual(0);
    expect(black.box).toEqual(silver.box);
  });

  it("goes aside from what is printed there, and from every key and display", () => {
    const words = box(0, 200, 200, 110);
    const inWords = (x: number, y: number) => x < words.w && y > words.y && y < words.y + words.h;
    const printed = stands(cased((x, y) => (inWords(x, y) ? Math.floor(x / 10) % 2 : 0.6)));
    expect(printed.on).toBe("light");
    expect(printed.box.y >= words.y + words.h || printed.box.y + printed.box.h <= words.y).toBe(true);
    const five = box(20, 90, 60, 60);
    const beside = stands(
      cased(() => 0.6),
      phone({ ...keys, 5: five }),
    );
    // the key in the picture's pixels: the card's ten off
    const [top, foot] = [2 * (five.y - 10), 2 * (five.y - 10 + five.h)];
    expect(beside.on).toBe("light");
    expect(beside.box.y >= foot || beside.box.y + beside.box.h <= top).toBe(true);
  });

  it("has its own ground only where no place on the case reads", () => {
    expect(stands(cased((x) => Math.floor(x / 10) % 2)).on).toBe("edge");
    expect(stands(null).on).toBe("edge");
  });

  it("counts the room beside the case from where a key stands out of it", () => {
    // the case is ten wider at its keys than the phone's body
    const bumped: Silhouette = { ...cased(() => 0.6), left: Array<number>(8).fill(-20) };
    const beside = stands(bumped, phone(keys), { width: 200 + 2 * (10 + PILL_ROOM), height: 900 });
    expect(beside.on).toBe("page");
    // two off the case and as thick as with all its room
    expect(beside.box.x + beside.box.w).toBeCloseTo(-24, 5);
    expect(beside.box.w).toBe(44);
  });
});

/** The windows as low or as narrow as a phone, where a button's sign has no room beside its case and lies on it, on its
 *  own ground: by the phones and the edge. */
const ON_THE_CASE: Readonly<Record<string, readonly string[]>> = {
  "phone 375x667 immersive top": ["rh20-0901: grey"],
  "phone 667x375 turned top": [
    "nhl4jx-1040: generic",
    "npl5-r1: generic",
    "rh19-2701: generic",
    "rh20-0901: generic",
    "rh37-6253: generic",
    "rm30-r1: generic",
    "rm37: generic",
  ],
  "phone 430x932 immersive left": [
    "nhl4jx-1040: generic",
    "npl5-r1: generic",
    "rh20-0901: generic",
    "rm30-r1: generic",
    "rm37: generic",
    "a test phone that opens: two poses, two displays: generic",
  ],
  "phone 430x932 immersive right": ["npl5-r1: generic", "rm30-r1: generic"],
  "phone 390x844 immersive left": ["a test phone that opens: two poses, two displays: silver"],
  "phone 412x915 immersive left": ["a test phone that opens: two poses, two displays: generic"],
  "tablet 768x1024 left": ["a test phone that opens: two poses, two displays: generic"],
};

describe("every built-in skin's buttons, in every window", () => {
  const seen = SUITE.flatMap(({ title, p, face }) =>
    WINDOWS.map((w) => {
      const { scene, room, corners } = roomOn(p, w);
      return { title: `${title} in ${w.tag}`, corners, scene, room, laid: withPills(scene, face, room, none) };
    }),
  );

  it("leave each phone as large, in the middle of its stage or a few pixels lower, and as clear of what floats", () => {
    for (const { title, corners, scene, room, laid } of seen) {
      const [was, is] = [standing(scene), standing(laid)];
      expect(
        [is.w, is.h].map((v) => v.toFixed(6)),
        title,
      ).toEqual([was.w, was.h].map((v) => v.toFixed(6)));
      expect((is.x - laid.w / 2).toFixed(6), title).toBe((was.x - scene.w / 2).toFixed(6));
      const over = (s: Scene, b: Box) => b.y + (room.height - s.h) / 2;
      const [lower, had] = [over(laid, is) - over(scene, was), over(scene, was)];
      expect(lower, title).toBeGreaterThan(-1e-6);
      expect(lower, title).toBeLessThan(had < 0 ? 1e-6 : Math.max(1e-6, 16 - had + 1e-6));
      expect(standsIn(laid, room), title).toEqual(standsIn(scene, room));
      const clear = (s: Scene) => corners.map((set) => allClear(s, room, set));
      expect(clear(laid), title).toEqual(clear(scene));
    }
  });

  it("are 8 apart at least, along the case and inside the stage", () => {
    for (const { title, room, laid } of seen)
      for (const item of laid.items) {
        const pills = [
          ...new Map(
            item.places.flatMap((p) => ("key" in p && p.pill ? [[JSON.stringify(p.pill.box), p.pill] as const] : [])),
          ).values(),
        ];
        const c = caseBox(item);
        for (const { box: b, side } of pills) {
          for (const { box: o } of pills) {
            if (o === b) continue;
            const apart = Math.max(o.x - b.x - b.w, b.x - o.x - o.w, o.y - b.y - b.h, b.y - o.y - o.h);
            expect(apart, title).toBeGreaterThan(7.999);
          }
          const lies = side === "top";
          // its middle beside the case, not past the case's end
          const mid = lies ? b.x + b.w / 2 - c.x : b.y + b.h / 2 - c.y;
          expect(mid, title).toBeGreaterThan(0);
          expect(mid, title).toBeLessThan(lies ? c.w : c.h);
          const out = { left: b.x, right: laid.w - b.x - b.w, top: b.y }[side];
          const free = lies ? (room.height - laid.h) / 2 : (room.width - laid.w) / 2;
          if (standing(laid).w <= room.width && standing(laid).h <= room.height)
            expect(out + free, title).toBeGreaterThan(-0.5);
        }
      }
  });

  it("are beside every key that a drawn phone has on its edge", () => {
    let n = 0;
    for (const { title, p, face } of SUITE) {
      if (p.kind !== "generic") continue;
      const at = keyPlaces(face);
      const drawn = WINDOWS.slice(0, 1).flatMap((w) => {
        const { scene, room } = roomOn(p, w);
        return withPills(scene, face, room, none).items.flatMap((i) => i.places);
      });
      for (const place of drawn) {
        if (!("key" in place)) continue;
        const beside = at[place.key]?.on === "edge";
        expect(place.pill !== undefined, `${title} ${face.names[place.key] ?? ""}`).toBe(beside);
        if (beside) n++;
      }
    }
    expect(n).toBeGreaterThan(20);
  });

  // the largest size that fits is looked for at every scale, at each turn and each menu that opens
  it("measure a drawn phone's outlines a few times, however long a sign looks for its place", () => {
    let [most, searched] = [0, 0];
    for (const w of WINDOWS.filter(({ tag }) => ["desktop 1280x900 rail", "phone 667x375 turned"].includes(tag)))
      for (const { p, face } of SUITE.filter((s) => s.p.kind === "generic")) {
        const { room } = roomOn(p, w);
        for (let scale = 1; scale <= MAX_SCALE; scale++) {
          const scene = p.layout({ pose: 0, views: p.shown(0), scale, dpr: room.dpr });
          for (const item of scene.items)
            item.places = item.places.map((place) => {
              let read = 0;
              return {
                ...place,
                get shape() {
                  most = Math.max(most, ++read);
                  return place.shape;
                },
              };
            });
          const places = withPills(scene, face, room, none).items.flatMap((i) => i.places);
          if (places.some((q) => q.pill?.on === "drawn")) searched++;
        }
      }
    expect(searched).toBeGreaterThan(5);
    expect(most).toBeLessThan(100);
  });

  it("have their signs off the case, and as much for a pointer as beside a small phone", () => {
    const over = new Set<string>();
    for (const { title, room, laid } of seen) {
      const stands = standsIn(laid, room);
      for (const item of laid.items) {
        const c = caseBox(item);
        for (const p of item.places) {
          if (!("key" in p) || p.pill === undefined) continue;
          const { box: b, side, own, on } = p.pill;
          if (side === "top" ? !stands.y : !stands.x) continue;
          // a drawn phone's own key stands out from its case
          const [x0, y0] = item.picture === null ? [Math.min(c.x, own.x), Math.min(c.y, own.y)] : [c.x, c.y];
          const x1 = item.picture === null ? Math.max(c.x + c.w, own.x + own.w) : c.x + c.w;
          const off = { top: y0 - b.y - b.h, left: x0 - b.x - b.w, right: b.x - x1 }[side];
          // a sign's lines are 1 px and more within its box
          if (off < -0.5) over.add(`${title} ${side}`);
          // a picture that is not read has no other place for it
          expect(on, title).toBe(off >= -0.5 ? "page" : item.picture === null ? "drawn" : "edge");
          const [hit, x, y] = [shapeBox(p.shape), (room.width - laid.w) / 2, (room.height - laid.h) / 2];
          const has = { top: hit.y + hit.h + y, left: hit.x + hit.w + x, right: room.width - hit.x - x }[side];
          expect(has, title).toBeGreaterThan(23.4);
        }
      }
    }
    const known = Object.entries(ON_THE_CASE).flatMap(([where, titles]) => titles.map((t) => `${t} in ${where}`));
    expect([...over].sort()).toEqual(known.sort());
  });
});
