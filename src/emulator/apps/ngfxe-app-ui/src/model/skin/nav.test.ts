// SPDX-License-Identifier: MPL-2.0
// Where a pointer comes down on the navigation key (`./nav.ts`), on every phone's faces, its photos and drawn, from the
// smallest size to a large one: a new phone is held by being there.

import { KEY_FACES } from "@ngfxe/core/key-faces";
import { SKIN_FRAMES } from "@ngfxe/core/skin-cases";
import { describe, expect, it } from "vitest";

import { communicatorOf } from "../../core/mockDemos";
import { faceOutline } from "../../core/mockOutlines";
import type { Face } from "../../core/types";
import { barFace } from "../../test/skins";
import { BESIDE_HOLD_MS, MIDDLE_HOLD_MS } from "../input/rock";
import { genericPresenter } from "./genericPresenter";
import { BESIDE_PX, MIDDLE_PX, navDown } from "./nav";
import { PHONE, sceneHit, shapeBox, type Scene } from "./scene";
import { reachOf, touchHit } from "./touch";

/** Every phone's navigation key: one pad or one stick, or keys of their own. */
const NAV: Record<string, "pad" | "stick" | "apart"> = {
  "RH-20": "pad",
  "RM-37": "pad",
  "NHL-4JX": "pad",
  "NPL-5": "pad",
  "RH-37": "pad",
  "RH-19": "pad",
  "RH-64": "pad",
  "RM-4": "pad",
  "RH-12": "pad",
  "RH-51": "pad",
  "RM-12": "pad",
  "RM-30": "stick",
  "NHL-10": "stick",
  "NHM-7": "apart",
  "RH-18": "apart",
};
/** The phones with a middle key on their photo; the 2300's stands above the pad there, and in its middle when drawn. */
const FIVE = ["NPL-5", "RH-12", "RH-37", "RH-51", "RM-30", "NHL-10"];
/** The phones without a photo of their own yet: they are drawn alone. */
const DRAWN_ALONE = ["RM-12"];
const DIRECTIONS = ["up", "down", "left", "right"];
/** How wide a photo's keys stand, CSS pixels: a very small phone, one in an iPhone's window, a large one. */
const WIDTHS = [110, 300, 700];

type Item = Scene["items"][number];
interface Look {
  readonly kind: "photo" | "drawn";
  readonly scene: Pick<Scene, "items">;
}

/** A phone's front photo as a scene, its keys `wide` across: their outlines as the skin has them. */
function photo(product: string, names: readonly string[], wide: number): Look[] {
  const frame = SKIN_FRAMES.find((f) => f.look.startsWith(`${product.toLowerCase()}/`) && f.view === "front");
  if (frame === undefined) return [];
  const rings = frame.keys.map((k) => ({ key: names.indexOf(k.key), chords: faceOutline(k.outline).chords }));
  const xs = rings.flatMap((r) => r.chords.map(([x]) => x));
  const by = wide / (Math.max(...xs) - Math.min(...xs));
  const places = rings.map(({ key, chords }) => ({
    key,
    shape: { polygon: chords.map(([x, y]): [number, number] => [x * by, y * by]) },
  }));
  const box = { x: 0, y: 0, w: 4000, h: 4000 };
  const item: Item = {
    device: PHONE,
    view: "front",
    side: "front",
    box,
    body: box,
    floor: box.h,
    screens: [],
    places,
    picture: null,
  };
  return [{ kind: "photo", scene: { items: [item] } }];
}

/** A phone drawn, from the smallest size to a large one. */
function drawn(face: Face): Look[] {
  const p = genericPresenter(face, null);
  return [1, 2, 4].map((scale) => ({
    kind: "drawn",
    scene: p.layout({ pose: 0, views: p.shown(0), scale, dpr: scale === 1 ? 2 : 1 }),
  }));
}

const boxOfKey = (scene: Pick<Scene, "items">, key: number) => {
  const place = scene.items.flatMap((i) => i.places).find((q) => "key" in q && q.key === key);
  if (place === undefined) throw new Error(`no key ${String(key)}`);
  return shapeBox(place.shape);
};
/** The middle of the four directions' boxes, and the key's shorter side. */
function middleOf(face: Face, scene: Pick<Scene, "items">): [number, number, number] {
  const b = DIRECTIONS.map((d) => boxOfKey(scene, face.names.indexOf(d)));
  const x = [Math.min(...b.map((q) => q.x)), Math.max(...b.map((q) => q.x + q.w))] as const;
  const y = [Math.min(...b.map((q) => q.y)), Math.max(...b.map((q) => q.y + q.h))] as const;
  return [(x[0] + x[1]) / 2, (y[0] + y[1]) / 2, Math.min(x[1] - x[0], y[1] - y[0])];
}
/** The points of a grid over every key's outline, with the key each is on. */
function* points(scene: Pick<Scene, "items">): Generator<[number, number, number]> {
  for (const place of scene.items.flatMap((i) => i.places)) {
    if (!("key" in place)) continue;
    const b = shapeBox(place.shape);
    for (let i = 0; i <= 12; i++) {
      for (let j = 0; j <= 12; j++) {
        const [x, y] = [b.x + (b.w * i) / 12, b.y + (b.h * j) / 12];
        const hit = sceneHit(scene, x, y);
        if (hit !== null && "key" in hit && hit.key === place.key) yield [x, y, hit.key];
      }
    }
  }
}

it("knows every phone there is", () => {
  expect(KEY_FACES.map((f) => f.product).sort()).toEqual(Object.keys(NAV).sort());
});

it("leaves four arrows that are keys of their own alone, whatever their places", () => {
  const keys = KEY_FACES.find((f) => f.product === "RH-20");
  if (keys === undefined) throw new Error("no 6220");
  const face: Face = { ...barFace(keys.lcd_w, keys.lcd_h), ...keys };
  for (const { scene } of [...photo("RH-20", face.names, 300), ...drawn(face)]) {
    const up = face.names.indexOf("up");
    const b = boxOfKey(scene, up);
    const at = [b.x + b.w / 2, b.y + 2, up, true] as const;
    expect(navDown(face, scene, ...at)?.key).toBe(up);
    expect(navDown({ names: face.names, nav: "apart" }, scene, ...at)).toBeNull();
    expect(navDown({ names: face.names }, scene, ...at)).toBeNull();
  }
});

it("is a keyboard's joystick too, by the place its parts share, and the cover's key in the other position", () => {
  const cover = "1 2 3 4 5 6 7 8 9 * 0 # lsk rsk up down left right select send end power".split(" ");
  const face: Face = { ...communicatorOf(barFace(128, 128, [], cover)), nav: "pad" };
  const p = genericPresenter(face, null);
  for (const [pose, prefix, small] of [
    [0, "kb-stick-", true],
    [1, "", false],
  ] as const) {
    const scene = p.layout({ pose, views: p.shown(pose), scale: 0.5, dpr: 2 });
    const keys = Object.fromEntries(DIRECTIONS.map((d) => [d, face.names.indexOf(prefix + d)]));
    const up = keys.up ?? -1;
    const b = boxOfKey(scene, up);
    const [x, y] = [b.x + b.w / 2, b.y + b.h / 2];
    expect(navDown(face, scene, x, y, up, false)).toEqual({ keys, key: up, wait: 0 });
    // the joystick is a small one: beside its middle a finger may still mean it
    expect(navDown(face, scene, x, y, up, true)?.wait).toBe(small ? BESIDE_HOLD_MS : 0);
    const middle = face.names.indexOf(prefix ? "kb-stick" : "select");
    const m = boxOfKey(scene, middle);
    expect(navDown(face, scene, m.x + m.w / 2, m.y + m.h / 2, middle, true)).toEqual({
      keys,
      key: middle,
      wait: MIDDLE_HOLD_MS,
    });
    const other = face.names.indexOf(prefix ? "kb-q" : "5");
    const o = boxOfKey(scene, other);
    expect(navDown(face, scene, o.x + 1, o.y + 1, other, true)).toBeNull();
  }
});

describe.each(KEY_FACES)("the navigation key of the $title", (keys) => {
  const { product } = keys;
  const nav = NAV[product];
  const face: Face = { ...barFace(keys.lcd_w, keys.lcd_h), ...keys };
  const looks = [...WIDTHS.flatMap((w) => photo(product, face.names, w)), ...drawn(face)];
  const select = face.names.indexOf("select");
  /** Whether the middle of the key is a key in a look. */
  const five = (kind: Look["kind"]) => nav !== "apart" && select >= 0 && (FIVE.includes(product) || kind === "drawn");

  it("is what the phone has", () => {
    expect(face.nav ?? "apart").toBe(nav);
  });

  it("takes a pointer on its directions and its middle, at every size, and on no other key", () => {
    expect(looks).toHaveLength(DRAWN_ALONE.includes(product) ? 3 : 6);
    for (const { kind, scene } of looks) {
      const on = new Map<number, [taken: number, all: number]>();
      for (const [x, y, key] of points(scene)) {
        const own = face.names[key] ?? "";
        for (const finger of [false, true]) {
          const down = navDown(face, scene, x, y, key, finger);
          const what = `${kind} ${own} at ${x.toFixed(1)}, ${y.toFixed(1)}`;
          if (nav === "apart" || !(DIRECTIONS.includes(own) || (five(kind) && key === select))) {
            expect(down, what).toBeNull();
            continue;
          }
          if (down === null) throw new Error(what);
          expect(down.keys).toEqual(Object.fromEntries(DIRECTIONS.map((d) => [d, face.names.indexOf(d)])));
          const [mx, my] = middleOf(face, scene);
          const off = Math.hypot(x - mx, y - my);
          if (key === select) {
            expect(down, what).toMatchObject({ key, wait: MIDDLE_HOLD_MS });
          } else if (down.key === null) {
            // only a key without a middle key has a middle that presses nothing
            expect(five(kind), what).toBe(false);
            expect(off, what).toBeLessThan(MIDDLE_PX);
          } else {
            // a direction is held at once, but for a finger beside a stick's middle
            const beside = finger && nav === "stick" && off < BESIDE_PX;
            expect(down, what).toMatchObject({ key, wait: beside ? BESIDE_HOLD_MS : 0 });
          }
          const [taken, all] = on.get(key) ?? [0, 0];
          on.set(key, [taken + (down.key === key ? 1 : 0), all + 1]);
        }
      }
      // each direction keeps most of its outline for a tap
      for (const [key, [taken, all]] of on) {
        expect(taken / all, `${kind} ${face.names[key] ?? ""}`).toBeGreaterThan(0.75);
      }
      expect(on.size, kind).toBe(nav === "apart" ? 0 : five(kind) ? 5 : 4);
    }
  });

  it("has its middle under a finger there: the middle key, or nothing to press", () => {
    if (nav === "apart") return;
    for (const { kind, scene } of looks) {
      const [mx, my, side] = middleOf(face, scene);
      const hit = touchHit(scene, mx, my, reachOf(6));
      const key = hit !== null && "key" in hit ? hit.key : null;
      expect(navDown(face, scene, mx, my, key, true)?.key, kind).toBe(five(kind) ? select : null);
      // well off the key there is nothing of it
      expect(navDown(face, scene, mx, my + side * 2, null, true)).toBeNull();
    }
  });
});
