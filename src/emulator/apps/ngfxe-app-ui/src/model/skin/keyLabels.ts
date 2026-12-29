// SPDX-License-Identifier: MPL-2.0
// The computer's names for a phone's keys, laid on the phone while the menu's Keyboard section is open
// (`../../features/phone/names/KeyNames.tsx` draws them): one name for each key that a person reaches in the phone's
// position and that the computer calls otherwise (`./keycaps.ts`'s `otherName`), and one for a key's four directions
// that the arrows press with the same keys held. A name stands on a key that nothing is printed on, else over or under
// its key, or beside one that is higher than wide, at the phone's outer side before the inner one: never over another
// key, a display or another name, and within the stage. A key with no such place has none: the section's list and the
// pointer name it.

import { reachedOn } from "@ngfxe/core";

import type { Face } from "../../core/types";
import { ARMS, capOf, heldWithArrows, otherName } from "./keycaps";
import { keyInfo } from "./keys";
import { caseBox, contains, exposedIn, shapeBox, type Box, type Scene, type Shape } from "./scene";

/** The computer's name for a key of the phone's, or for its directions together. */
export interface KeyLabel {
  /** The phone's keys, by index. */
  readonly keys: readonly number[];
  readonly text: string;
}

/** One that has a place, its box in the scene, CSS pixels. */
export interface KeyLabelAt extends KeyLabel {
  readonly box: Box;
}

/** The names for the keys that a person reaches in the position `pose`. */
export function keyLabels(
  face: Pick<Face, "names" | "kinds" | "poses">,
  bindings: Readonly<Record<string, string[]>>,
  pose: number | undefined,
): KeyLabel[] {
  const { names } = face;
  const reached = reachedOn(face, pose);
  const ways = ARMS.flatMap(({ by }): { keys: string[]; text: string }[] => {
    const keys = Object.keys(by).filter((k) => names.includes(k) && reached(k));
    const held = keys.length < 2 ? undefined : heldWithArrows(by, keys, bindings);
    if (held === undefined || held === "") return [];
    const { text } = capOf(`${held}Up`);
    return [{ keys, text: `${text.slice(0, -1).trimEnd()} arrows` }];
  });
  const together = new Set(ways.flatMap(({ keys }) => keys));
  return names.flatMap((name, key): KeyLabel[] => {
    if (names.indexOf(name) !== key || !reached(name)) return [];
    if (together.has(name))
      return ways
        .filter(({ keys }) => keys[0] === name)
        .map(({ keys, text }) => ({ keys: keys.map((k) => names.indexOf(k)), text }));
    const text = otherName(name, bindings[name] ?? []);
    return text === undefined ? [] : [{ keys: [key], text }];
  });
}

/** A name's height, and its width by its letters, CSS pixels: the small text's in the code face, in both of the page's
 *  densities. A Mac's signs come from another face, as wide as they are high. */
const HIGH = 18;
const LETTER = 7.2;
const SIGN = 12;
const ENDS = 10;
const widthOf = (text: string): number =>
  Math.ceil(Array.from(text).reduce((w, c) => w + (/[⌃⌥⇧⌘]/u.test(c) ? SIGN : LETTER), ENDS));
/** Between a name and its key, and the least between a name and anything it must not cover. */
const GAP = 3;
const CLEAR = 1;

const overlap = (a: Box, b: Box): boolean =>
  a.x < b.x + b.w + CLEAR && b.x < a.x + a.w + CLEAR && a.y < b.y + b.h + CLEAR && b.y < a.y + a.h + CLEAR;

/** The points of a grid over a box, its corners among them, 4 CSS pixels apart at most. */
function gridOf({ x, y, w, h }: Box): [number, number][] {
  const [nx, ny] = [Math.ceil(w / 4), Math.ceil(h / 4)];
  const down = Array.from({ length: ny + 1 }, (_, j) => y + (h * j) / ny);
  return Array.from({ length: nx + 1 }, (_, i) => x + (w * i) / nx).flatMap((px) =>
    down.map((py): [number, number] => [px, py]),
  );
}

/** Whether a box lies over a part of a shape. */
const lies = (b: Box, over: Shape): boolean => {
  const wide = { x: b.x - CLEAR, y: b.y - CLEAR, w: b.w + 2 * CLEAR, h: b.h + 2 * CLEAR };
  return overlap(b, shapeBox(over)) && ("rect" in over || gridOf(wide).some(([x, y]) => contains(over, x, y)));
};

const around = (boxes: readonly Box[]): Box => {
  const x = Math.min(...boxes.map((b) => b.x));
  const y = Math.min(...boxes.map((b) => b.y));
  return {
    x,
    y,
    w: Math.max(...boxes.map((b) => b.x + b.w)) - x,
    h: Math.max(...boxes.map((b) => b.y + b.h)) - y,
  };
};

/** The middle of what a shape covers: a key cut round another one's is not in the middle of its box. */
function middleOf(s: Shape): [number, number] {
  const box = shapeBox(s);
  if (!("polygon" in s)) return [box.x + box.w / 2, box.y + box.h / 2];
  let [area, x, y] = [0, 0, 0];
  s.polygon.forEach(([ax, ay], i) => {
    const [bx, by] = s.polygon[(i + 1) % s.polygon.length] ?? [ax, ay];
    const part = ax * by - bx * ay;
    area += part;
    x += (ax + bx) * part;
    y += (ay + by) * part;
  });
  return area === 0 ? [box.x + box.w / 2, box.y + box.h / 2] : [x / (3 * area), y / (3 * area)];
}

/** The names that find a place on a scene that stands in the middle of `room`. */
export function placeLabels(
  face: Pick<Face, "names">,
  labels: readonly KeyLabel[],
  scene: Pick<Scene, "items" | "w" | "h">,
  room: { readonly width: number; readonly height: number },
): KeyLabelAt[] {
  // what is drawn for a key: its own shape, or the button beside the case that stands for it
  const taken: Shape[] = scene.items.flatMap((item) => [
    ...item.places.flatMap((p) => [p.shape, ...(p.pill === undefined ? [] : [{ rect: p.pill.own }])]),
    ...item.screens.map((s) => ({ rect: s.box })),
  ]);
  const stage = {
    x: Math.min(0, (scene.w - room.width) / 2),
    y: Math.min(0, (scene.h - room.height) / 2),
    w: Math.max(scene.w, room.width),
    h: Math.max(scene.h, room.height),
  };
  const fits = (b: Box) =>
    b.x >= stage.x && b.y >= stage.y && b.x + b.w <= stage.x + stage.w && b.y + b.h <= stage.y + stage.h;
  return labels.flatMap((label): KeyLabelAt[] => {
    const item = scene.items[exposedIn(scene, label.keys[0] ?? -1)];
    const own = item?.places.flatMap((p) => ("key" in p && label.keys.includes(p.key) ? [p.shape] : [])) ?? [];
    const [only] = own;
    if (item === undefined || only === undefined) return [];
    const key = around(own.map(shapeBox));
    const [w, h] = [widthOf(label.text), HIGH];
    const [mx, my] = own.length === 1 ? middleOf(only) : [key.x + key.w / 2, key.y + key.h / 2];
    const [cx, cy] = [mx - w / 2, my - h / 2];
    const free = (box: Box) => fits(box) && !taken.some((t) => !own.includes(t) && lies(box, t));
    const at = (x: number, y: number): KeyLabelAt => ({ ...label, box: { x: Math.round(x), y: Math.round(y), w, h } });
    // on a key with nothing printed on it: under its middle where it is high enough, where a drawn one has its line
    if (label.keys.length === 1 && blank(face.names[label.keys[0] ?? -1])) {
      const on = [key.y + key.h * 0.75 - h / 2, cy]
        .map((y) => at(cx, y))
        .find(
          ({ box }, i) => (i > 0 || key.h >= 2.5 * h) && free(box) && gridOf(box).every((p) => contains(only, ...p)),
        );
      if (on !== undefined) return [on];
    }
    const body = caseBox(item);
    const leftward = key.x + key.w / 2 < body.x + body.w / 2;
    const upward = key.y + key.h / 2 < body.y + body.h / 2;
    const sides = [at(key.x - w - GAP, cy), at(key.x + key.w + GAP, cy)];
    const ends = [at(cx, key.y - h - GAP), at(cx, key.y + key.h + GAP)];
    const over = upward ? ends : ends.toReversed();
    const beside = leftward ? sides : sides.toReversed();
    const found = (key.h > key.w ? [...beside, ...over] : [...over, ...beside]).find(({ box }) => free(box));
    if (found === undefined) return [];
    taken.push({ rect: found.box });
    return [found];
  });
}

/** Whether nothing is printed on a key, on its phone or drawn: its place says what it is. */
function blank(name: string | undefined): boolean {
  const info = name === undefined ? undefined : keyInfo(name);
  return info?.label === "" && info.mark === "bar";
}
