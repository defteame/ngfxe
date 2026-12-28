// SPDX-License-Identifier: MPL-2.0
// Where a pointer comes down on a phone's navigation key, for the finger that rocks it (`../input/rock.ts`). The key is
// one pad or one stick on the phones whose face says so (`Face.nav`), and a keyboard may have a joystick of its own (the
// parts that share one of its places, `KeyPlace`'s `part`); its parts are the four directions' places in the
// scene shown, a photo's outlines or the drawn phone's, and the middle key where it is placed among them (the 2300's
// Navi key is a key of its own above the pad on its photo, and the middle of the key on the drawn phone).
//
// - The middle key waits for a rock before it is held (`MIDDLE_HOLD_MS`), a direction is held at once.
// - A key with no middle key has nothing under the finger in its middle: a little room to rock from, `MIDDLE_PX` round
//   at most and no more than a sixth of the key, so that on a small phone the directions keep theirs.
// - A stick is smaller than a fingertip, and a finger meant for it comes down a little beside its middle: within
//   `BESIDE_PX` a direction waits for a rock too, though not for long. The mouse is exact and needs no such wait.

import type { Face } from "../../core/types";
import { BESIDE_HOLD_MS, MIDDLE_HOLD_MS, type DirectionKeys, type RockStart } from "../input/rock";
import { PHONE, shapeBox, type Box, type Scene } from "./scene";

/** The room without a key in the middle of a key that has no middle key, CSS pixels round at most. */
export const MIDDLE_PX = 14;
/** How far from a stick's middle a finger meant for the stick may come down, CSS pixels (3 mm on an iPhone). */
export const BESIDE_PX = 16;

/** What of a face the navigation key is told by. */
export interface NavFace {
  readonly names: readonly string[];
  readonly nav?: Face["nav"] | undefined;
  readonly places?: Face["places"] | undefined;
}

/** One navigation key: its directions' keys, its middle key where it has one, and whether it is a stick. */
interface NavKey {
  readonly keys: DirectionKeys;
  readonly centre: number | null;
  readonly stick: boolean;
}

/** A phone's navigation keys: the one its face tells the kind of, and the joysticks on its keyboard. */
export function navKeys(face: NavFace): NavKey[] {
  const all: NavKey[] = [];
  const found = (k: number) => (k < 0 ? null : k);
  if (face.nav === "pad" || face.nav === "stick") {
    const index = (name: string) => face.names.indexOf(name);
    const keys = { up: index("up"), down: index("down"), left: index("left"), right: index("right") };
    all.push({ keys, centre: found(index("select")), stick: face.nav === "stick" });
  }
  const parts = new Map<string, Map<string, number>>();
  face.places?.forEach((place, key) => {
    if (place?.on !== "keyboard" || !place.part) return;
    const at = `${place.row}/${place.start}`;
    parts.set(at, (parts.get(at) ?? new Map<string, number>()).set(place.part, key));
  });
  for (const part of parts.values()) {
    const [up, down, left, right] = ["up", "down", "left", "right"].map((p) => part.get(p));
    if (up === undefined || down === undefined || left === undefined || right === undefined) continue;
    all.push({ keys: { up, down, left, right }, centre: part.get("centre") ?? null, stick: true });
  }
  return all;
}

/** A pointer on the navigation key: its directions' keys, and where and on what it came down. */
export interface NavDown {
  readonly keys: DirectionKeys;
  readonly key: RockStart["key"];
  readonly wait: number;
}

/** The box round several. */
function around(boxes: readonly Box[]): Box {
  const x = Math.min(...boxes.map((b) => b.x));
  const y = Math.min(...boxes.map((b) => b.y));
  return {
    x,
    y,
    w: Math.max(...boxes.map((b) => b.x + b.w)) - x,
    h: Math.max(...boxes.map((b) => b.y + b.h)) - y,
  };
}

/** The middle of a box. */
function middleOf(b: Box): readonly [number, number] {
  return [b.x + b.w / 2, b.y + b.h / 2];
}

/** Where a pointer at a point of the scene comes down on a navigation key of the phone, `key` being the key it finds
 *  there (a finger's by the touch areas, the mouse's by the outlines) and `finger` whether it is a finger; null: not on
 *  one, or the phone has none that rocks. */
export function navDown(
  face: NavFace,
  scene: Pick<Scene, "items">,
  x: number,
  y: number,
  key: number | null,
  finger: boolean,
): NavDown | null {
  for (const one of navKeys(face)) {
    const down = downOn(one, scene, x, y, key, finger);
    if (down) return down;
  }
  return null;
}

/** The same for one of them. */
function downOn(
  { keys, centre, stick }: NavKey,
  scene: Pick<Scene, "items">,
  x: number,
  y: number,
  key: number | null,
  finger: boolean,
): NavDown | null {
  for (const item of scene.items) {
    if (item.device !== PHONE) continue;
    const boxOf = (k: number) => {
      const p = item.places.find((q) => "key" in q && q.key === k);
      return p === undefined ? null : shapeBox(p.shape);
    };
    const arms = [keys.up, keys.down, keys.left, keys.right].map(boxOf).filter((b) => b !== null);
    if (arms.length < 4) continue;
    const pad = around(arms);
    const [mx, my] = middleOf(pad);
    const off = Math.hypot(x - mx, y - my);
    const side = Math.min(pad.w, pad.h);
    // the middle key, where it stands in the key's middle
    const at = centre === null ? null : boxOf(centre);
    const [sx, sy] = at === null ? [Infinity, Infinity] : middleOf(at);
    const middle = Math.hypot(sx - mx, sy - my) < side / 4 ? centre : null;
    if (key !== null && key === middle) return { keys, key, wait: MIDDLE_HOLD_MS };
    const direction = key !== null && Object.values(keys).includes(key);
    if (middle === null && off < Math.min(MIDDLE_PX, side / 6) && (key === null || direction)) {
      return { keys, key: null, wait: 0 };
    }
    if (!direction) continue;
    // the same key may stand in another view of the phone: the one the pointer is on
    if (scene.items.length > 1 && !near(pad, x, y, side)) continue;
    return { keys, key, wait: finger && stick && off < BESIDE_PX ? BESIDE_HOLD_MS : 0 };
  }
  return null;
}

/** Whether a point is on a box or within `by` of it. */
function near(b: Box, x: number, y: number, by: number): boolean {
  return x > b.x - by && x < b.x + b.w + by && y > b.y - by && y < b.y + b.h + by;
}
