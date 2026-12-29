// SPDX-License-Identifier: MPL-2.0
// What takes room from the phone in its stage (`./StageArea.tsx`): the restart card and the install queue. The phone is
// laid out in what they leave, but not while a person presses its keys: the key under the finger would move, and the
// next press meet another. The phone's own asks (the camera's, the microphone's, the compass's) come from its keys, so
// they take none (`asksSpan`). What is said of the phone at the stage's foot (`./NoteStrip.tsx`) takes its room there on
// a phone's window, and on a larger one where it would lie on the phone (`lineOnPhone`).

import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";

import type { Room } from "../../../model/skin/layout";
import { keysClear, shapeBox, standing, type Box, type Scene } from "../../../model/skin/scene";

/** The room taken at each edge of the stage, CSS pixels. */
export interface Docks {
  top: number;
  right: number;
  bottom: number;
}

/** How long after the last finger or mouse button has left the stage it is taken for no longer pressed, ms: longer than
 *  between two presses of one key. */
export const QUIET_MS = 1000;

/** Whether two are the same room taken. */
export const sameDocks = (a: Docks, b: Docks) => a.top === b.top && a.right === b.right && a.bottom === b.bottom;

/** `wanted` as the stage (`area`) may show it, for whatever would move the phone: at once while nobody presses in the
 *  stage, else once every pointer has been up for QUIET_MS. `same`: two of it are alike. */
export function useWhenQuiet<T>(
  area: RefObject<HTMLElement | null>,
  wanted: T,
  same: (a: T, b: T) => boolean = Object.is,
): T {
  const [shown, setShown] = useState({ value: wanted });
  const latest = useRef({ wanted, same });
  const pressed = useRef(false);
  useLayoutEffect(() => {
    latest.current = { wanted, same };
    if (!pressed.current && !same(shown.value, wanted)) setShown({ value: wanted });
  }, [shown, wanted, same]);
  useEffect(() => {
    const el = area.current;
    if (el === null) return;
    const down = new Set<number>();
    let quiet: ReturnType<typeof setTimeout> | undefined;
    const press = (e: PointerEvent) => {
      down.add(e.pointerId);
      pressed.current = true;
      clearTimeout(quiet);
    };
    const release = (e: PointerEvent) => {
      if (!down.delete(e.pointerId) || down.size > 0) return;
      quiet = setTimeout(() => {
        pressed.current = false;
        const now = latest.current;
        setShown((s) => (now.same(s.value, now.wanted) ? s : { value: now.wanted }));
      }, QUIET_MS);
    };
    el.addEventListener("pointerdown", press, true);
    window.addEventListener("pointerup", release, true);
    window.addEventListener("pointercancel", release, true);
    return () => {
      el.removeEventListener("pointerdown", press, true);
      window.removeEventListener("pointerup", release, true);
      window.removeEventListener("pointercancel", release, true);
      clearTimeout(quiet);
      pressed.current = false;
    };
  }, [area]);
  return shown.value;
}

/** Whether `line`, a box at the foot of the room, lies on the phone as it is laid out there: on a key or a display, or,
 *  where the phone is sized to its room (`sized`), on its case. */
export function lineOnPhone(
  scene: Pick<Scene, "w" | "h" | "items">,
  room: Pick<Room, "width" | "height">,
  line: Box,
  sized: boolean,
): boolean {
  if (!keysClear(scene, room, line)) return true;
  if (!sized) return false;
  const phone = standing(scene);
  const x = phone.x + (room.width - scene.w) / 2;
  const y = phone.y + (room.height - scene.h) / 2;
  return x < line.x + line.w && x + phone.w > line.x && y < line.y + line.h && y + phone.h > line.y;
}

/** The width an ask's card is given where it can have it, CSS pixels: its two buttons side by side and its words in a
 *  few short lines. Beside a key it is narrower, down to what its two buttons need one over the other. */
const ASK_WIDE = 264;
const ASK_LEAST = 180;
/** How tall a card is taken to be before it is measured, CSS pixels: across a phone's window, and in a column. */
const ASK_TALL = { band: 112, column: 170 } as const;
/** How near the window's edges a card stands where the phone leaves less than its width free, CSS pixels. */
const ASK_NEAR = 8;
/** What a card leaves free beside a key and above it, CSS pixels. */
const KEY_GAP = 4;
/** The share of a display that stays free under a card, at its foot: the line where the soft keys are named. */
const LAST_LINE = 1 / 8;

/** Where the ask stands in the room the phone is laid out in, CSS pixels. */
export interface AsksSpan {
  readonly left: number;
  readonly right: number;
  readonly top: number;
  /** How far down it may reach: a longer one scrolls. */
  readonly foot: number;
}

/** The ask over the stage's top: across an upright phone's window (`band`), else at the stage's right, as wide as the
 *  phone leaves free there, up to `column`, and over the phone's edge where that is under a card's width, nearer to the
 *  window's edges then. `inset`, `top`: its distance from the window's sides, and its own top edge. No key but the power
 *  key (`power`, whose long press alone does something) ever stands under it: it ends beside a key of the
 *  phone's edge, and above one it can't stand beside, and it leaves the display's last line free. `tall`: how tall it is
 *  drawn (0: not yet); narrower it is taller, so what it was moved for stays in its way and it never goes back and
 *  forth. */
export function asksSpan(
  scene: Pick<Scene, "w" | "h" | "items">,
  room: Pick<Room, "width" | "height">,
  {
    band,
    inset,
    top: from,
    column,
    tall,
    power,
  }: { band: boolean; inset: number; top: number; column: number; tall: number; power: number },
): AsksSpan {
  const inRoom = (b: Box): Box => ({ ...b, x: b.x + (room.width - scene.w) / 2, y: b.y + (room.height - scene.h) / 2 });
  const phone = inRoom(standing(scene));
  const free = room.width - 2 * inset - (phone.x + phone.w);
  const side = free < ASK_WIDE ? Math.min(ASK_NEAR, inset) : inset;
  const top = from - inset + side;
  let right = room.width - side;
  let left = band ? side : right - Math.round(Math.min(column, Math.max(ASK_WIDE, free)));
  const over = (b: Box) => b.x < right && b.x + b.w > left && b.y + b.h > top;

  const displays = scene.items.flatMap((i) => i.screens.map((d) => inRoom(d.box)));
  let foot = room.height - inset;
  for (const d of displays) if (over(d)) foot = Math.min(foot, Math.floor(d.y + d.h * (1 - LAST_LINE)));
  const drawn = top + Math.max(tall, band ? ASK_TALL.band : ASK_TALL.column);

  const keys = scene.items
    .flatMap((i) => i.places.flatMap((p) => ("key" in p && p.key !== power ? [inRoom(shapeBox(p.shape))] : [])))
    .sort((a, b) => a.y - b.y);
  for (const k of keys) {
    if (k.y >= foot) break;
    if (!over(k)) continue;
    // across the window a key at the phone's right edge ends it there; in the column it begins after every key
    const before = band && k.x + k.w / 2 > room.width / 2;
    const to = before ? { left, right: Math.floor(k.x - KEY_GAP) } : { left: Math.ceil(k.x + k.w + KEY_GAP), right };
    if (to.right - to.left < ASK_LEAST) foot = Math.floor(k.y - KEY_GAP);
    else if (k.y < drawn) ({ left, right } = to);
  }
  return { left, right, top, foot };
}
