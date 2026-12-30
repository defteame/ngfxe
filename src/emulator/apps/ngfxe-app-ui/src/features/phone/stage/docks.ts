// SPDX-License-Identifier: MPL-2.0
// What takes room from the phone in its stage (`./StageArea.tsx`): the restart card and the install queue. The phone is
// laid out in what they leave, but not while a person presses its keys: the key under the finger would move, and the
// next press meet another. What is said of the phone at the stage's foot (`./NoteStrip.tsx`) takes its room there on a
// phone's window, and on a larger one where it would lie on the phone (`lineOnPhone`).

import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";

import type { Room } from "../../../model/skin/layout";
import { keysClear, standing, type Box, type Scene } from "../../../model/skin/scene";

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
