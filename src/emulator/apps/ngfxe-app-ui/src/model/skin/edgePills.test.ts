// SPDX-License-Identifier: MPL-2.0
// The page's own buttons for the keys of a phone's edge: where they stand along it and how far off it, what a finger has
// of them, the phone in the middle and as large as without them, and every built-in skin's.

import { describe, expect, it } from "vitest";

import { SUITE, WINDOWS, roomOn } from "../../test/windows";
import { along, isSliver, PILL_ROOM, pillWays, withPills } from "./edgePills";
import { caseBox, sceneHit, shapeBox, standing, type Box, type Pill, type Scene } from "./scene";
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
    expect(lidHandle).toMatchObject({ side: "right", box: { y: 200, w: 22, h: 40 } });
    expect((lidHandle?.box.x ?? 0) + PILL_ROOM - 2).toBeCloseTo(alone.w - (after ?? 0) + PILL_ROOM, 6);
    expect(pillWays(alone)).toEqual({ across: true, down: false });
    // a key's button near it: both give way
    const right = { ...FACE, places: FACE.names.map((_, k) => (k === POWER ? edge("right", 0) : null)) };
    const beside = withPills(lidded({ [POWER]: box(206, 190, 6, 40) }), right, WIDE, none);
    const [key, lid] = [at(beside, POWER).pill.box, handle(beside)?.box];
    expect((lid?.y ?? 0) - key.y - key.h).toBeCloseTo(8, 6);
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
    const slope: Silhouette = { step: 100, left: [], right: [], top: [40, 40, 20, 20] };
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

  it("stand over the rim by what the stage has not, and the phone keeps its size", () => {
    const s = phone({ [POWER]: box(100, 8, 40, 8) });
    const c = caseBox(s.items[0] ?? { body: box(0, 0, 0, 0), picture: null });
    const tight = withPills(s, FACE, { width: 800, height: c.h + 20 }, none);
    const { pill, body } = at(tight, POWER);
    expect(Math.round((body.y - pill.box.y) * 10) / 10).toBe(8);
    expect(standing(tight)).toMatchObject({ w: standing(s).w, h: standing(s).h });
  });

  it("are hit outside the picture, and so is the key on it", () => {
    const s = withPills(phone({ [POWER]: box(100, 8, 40, 8) }), FACE, WIDE, none);
    const { pill } = at(s, POWER);
    const middle = (b: Box): [number, number] => [b.x + b.w / 2, b.y + b.h / 2];
    expect(sceneHit(s, ...middle(pill.box))).toEqual({ device: undefined, key: POWER });
    expect(sceneHit(s, ...middle(pill.own))).toEqual({ device: undefined, key: POWER });
  });
});

describe("every built-in skin's buttons, in every window", () => {
  const seen = SUITE.flatMap(({ title, p, face }) =>
    WINDOWS.map((w) => {
      const { scene, room, fit } = roomOn(p, w);
      return { title: `${title} in ${w.tag}`, fit, scene, room, laid: withPills(scene, face, room, none) };
    }),
  );

  it("leave each phone as large, in the middle of its stage", () => {
    for (const { title, scene, laid } of seen) {
      const [was, is] = [standing(scene), standing(laid)];
      expect(
        [is.w, is.h].map((v) => v.toFixed(6)),
        title,
      ).toEqual([was.w, was.h].map((v) => v.toFixed(6)));
      const from = (s: Scene, b: Box) => [b.x - s.w / 2, b.y - s.h / 2].map((v) => v.toFixed(6));
      expect(from(laid, is), title).toEqual(from(scene, was));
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
});
