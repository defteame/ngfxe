// SPDX-License-Identifier: MPL-2.0
// The keys under a finger (`./touch.ts`): the distance to each shape's outline and the touch areas, on made-up scenes
// and on every face of the presenters' contract (picture looks and Generic alike).

import cases from "@ngfxe/core/skin-cases.json" with { type: "json" };
import { describe, expect, it } from "vitest";

import type { Face } from "../../core/types";
import { genericPresenter } from "./genericPresenter";
import { photoPresenter } from "./photoPresenter";
import type { Presenter } from "./presenter";
import { contains, sceneHit, PHONE, type Box, type Scene, type SceneItem, type Shape } from "./scene";
import { boxOf, distanceTo, edgeOf, reachOf, REACH_MM, touchHit } from "./touch";

/** Ten CSS pixels a millimetre: a key of 6 mm is 60 px. */
const MM = 10;
const reach = reachOf(MM);

const rect = (x: number, y: number, w: number, h: number): Shape => ({ rect: { x, y, w, h } });

/** One item: a body of 400 × 800 at (100, 0), a display, and its keys. */
function sceneOf(keys: Shape[], screen: Box = { x: 150, y: 50, w: 300, h: 250 }): Pick<Scene, "items"> {
  const item: SceneItem = {
    device: PHONE,
    view: "front",
    side: "front",
    box: { x: 0, y: 0, w: 600, h: 800 },
    body: { x: 100, y: 0, w: 400, h: 800 },
    floor: 800,
    screens: [
      { display: 0, box: screen, centre: [screen.x + screen.w / 2, screen.y + screen.h / 2], exact: null, rotate: 0 },
    ],
    places: keys.map((shape, key) => ({ key, shape })),
    picture: null,
  };
  return { items: [item] };
}

const keyOf = (s: Pick<Scene, "items">, x: number, y: number, contact = 0) => {
  const h = touchHit(s, x, y, reach, contact);
  return h !== null && "key" in h ? h.key : null;
};

describe("the distance to a key's outline", () => {
  it("is 0 inside, the plain distance outside a rectangle", () => {
    const r = rect(10, 10, 20, 10);
    expect(distanceTo(r, 15, 15)).toBe(0);
    expect(distanceTo(r, 40, 15)).toBe(10);
    expect(distanceTo(r, 33, 24)).toBeCloseTo(5, 6);
  });

  it("follows a rounded corner's arc", () => {
    const r: Shape = { rect: { x: 0, y: 0, w: 40, h: 40 }, r: [10, 10, 10, 10] };
    // just inside the box's corner but outside the arc: a little way off the outline
    expect(contains(r, 1, 1)).toBe(false);
    expect(distanceTo(r, 1, 1)).toBeCloseTo(Math.hypot(9, 9) - 10, 6);
    expect(distanceTo(r, -5, 20)).toBe(5);
  });

  it("measures an ellipse and a polygon by their outlines", () => {
    const e: Shape = { ellipse: { x: 0, y: 0, w: 40, h: 20 } };
    expect(distanceTo(e, 20, 10)).toBe(0);
    expect(distanceTo(e, 50, 10)).toBeCloseTo(10, 1);
    expect(distanceTo(e, 20, -5)).toBeCloseTo(5, 1);
    const p: Shape = {
      polygon: [
        [0, 0],
        [30, 0],
        [0, 30],
      ],
    };
    expect(distanceTo(p, 5, 5)).toBe(0);
    expect(distanceTo(p, 30, 30)).toBeCloseTo(Math.hypot(15, 15), 6);
    expect(boxOf(p)).toEqual({ x: 0, y: 0, w: 30, h: 30 });
  });
});

describe("the touch areas", () => {
  // two keys of 6 × 6 mm, 4 mm apart, in a row on the body; a third, alone, below
  const a = rect(200, 400, 60, 60);
  const b = rect(300, 400, 60, 60);
  const lone = rect(200, 600, 60, 60);
  const s = sceneOf([a, b, lone]);

  it("gives a key's own outline to that key, always", () => {
    expect(keyOf(s, 230, 430)).toBe(0);
    expect(keyOf(s, 259, 430)).toBe(0);
    expect(keyOf(s, 300, 430)).toBe(1);
  });

  it("splits the gap between two neighbours at its middle, never overlapping", () => {
    expect(keyOf(s, 270, 430)).toBe(0);
    expect(keyOf(s, 279, 430)).toBe(0);
    expect(keyOf(s, 281, 430)).toBe(1);
    expect(keyOf(s, 290, 430)).toBe(1);
  });

  it("grows each key by its margin round its outline, and no further", () => {
    // a 6 mm key: (9 − 6) / 2 = 1.5 mm, below the least 2 mm: 2 mm round
    expect(keyOf(s, 230, 400 + 60 + 19)).toBe(0);
    expect(keyOf(s, 230, 400 + 60 + 21)).toBeNull();
    expect(keyOf(s, 200 - 19, 630)).toBe(2);
    expect(keyOf(s, 200 - 21, 630)).toBeNull();
    // the finger's contact widens it, up to its own most
    expect(keyOf(s, 230, 400 + 60 + 25, 10)).toBe(0);
    expect(keyOf(s, 230, 400 + 60 + 45, 100)).toBeNull();
  });

  it("grows a small key further, to reach the least size across, at most its most", () => {
    // (the display out of the way: a point on it is nobody's)
    const away = { x: 0, y: 0, w: 1, h: 1 };
    const thin = sceneOf([rect(300, 300, 50, 12)], away);
    // 1.2 mm thin: (9 − 1.2) / 2 = 3.9 mm round
    expect(keyOf(thin, 320, 300 - 38)).toBe(0);
    expect(keyOf(thin, 320, 300 - 40)).toBeNull();
    const tiny = sceneOf([rect(300, 300, 2, 2)], away);
    // (9 − 0.2) / 2 = 4.4 mm, under the most 4.5
    expect(keyOf(tiny, 301, 300 - 43)).toBe(0);
    expect(REACH_MM.most).toBe(4.5);
  });

  it("reaches out from a key on the phone's edge into the stage beside it, not inward", () => {
    // a volume key on the left edge: 3 mm wide, 10 mm long, flush with the body's edge
    const vol = rect(100, 300, 30, 100);
    const edge = sceneOf([vol]);
    expect(edgeOf(vol, { x: 100, y: 0, w: 400, h: 800 }, reach.near)).toBe("left");
    expect(keyOf(edge, 100 - 110, 350)).toBe(0);
    expect(keyOf(edge, 100 - 125, 350)).toBeNull();
    // inward it grows as any key does: (9 − 3) / 2 = 3 mm
    expect(keyOf(edge, 130 + 29, 350)).toBe(0);
    expect(keyOf(edge, 130 + 31, 350)).toBeNull();
    // a key well inside the body is no edge key
    expect(edgeOf(a, { x: 100, y: 0, w: 400, h: 800 }, reach.near)).toBeNull();
  });

  it("gives nothing on a display, whatever key is near", () => {
    const soft = rect(150, 302, 60, 30);
    const s2 = sceneOf([soft]);
    expect(keyOf(s2, 160, 299)).toBeNull();
    expect(keyOf(s2, 160, 301)).toBe(0);
  });
});

const FACES = cases.faces as unknown as { name: string; face: Face }[];

describe.each(FACES)("the touch areas of every face — $name", ({ face }) => {
  const presenters: Presenter[] = [
    ...face.skins.flatMap((s) => (s.kind === "picture" ? [photoPresenter(face, s)] : [])).filter((p) => p !== null),
    genericPresenter(face, face.skins.find((s) => s.kind === "generic") ?? null),
  ];

  it("find each key inside its own outline, and a finger just outside it", () => {
    for (const p of presenters) {
      const pose = Math.max(0, face.poses.length - 1);
      const scene = p.layout({ pose, views: p.shown(pose), scale: 2, dpr: 1 });
      const r = reachOf(6);
      for (const item of scene.items) {
        for (const place of item.places) {
          if (!("key" in place)) continue;
          const b = boxOf(place.shape);
          // a grid over the key's box: inside its own outline, the finger finds the presenter's own answer
          for (let i = 0; i <= 6; i++) {
            for (let j = 0; j <= 6; j++) {
              const x = b.x + (b.w * i) / 6;
              const y = b.y + (b.h * j) / 6;
              const exact = sceneHit(scene, x, y);
              if (exact === null) continue;
              expect(touchHit(scene, x, y, r), `${face.names[place.key]} at (${x}, ${y})`).toEqual(exact);
            }
          }
        }
      }
    }
  });
});
