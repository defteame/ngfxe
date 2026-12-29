// SPDX-License-Identifier: MPL-2.0
// What a phone held sideways is first shown as on a computer or a tablet: whole where its display is then exact and
// large enough to read and its keys to press, else its display large (`../../../model/skin/closeUp.ts`). Asked once as
// the phone is shown: a change of the window's size never changes the view by itself.

import type { CloseUpFacts } from "../../../model/skin/closeUp";
import { posesFit, shapeBox, type Scene } from "../../../model/skin/scene";
import { keepAtLeast, SIDEWAYS_CLEAR } from "../../../shared/layout/occluders";
import type { Room } from "../../../shared/layout/room";

/** The least width a display is read at beside a computer's own text, CSS pixels. */
const READ = 640;
/** The least height of a key for a finger on a tablet, CSS pixels. */
const PRESS = 24;

const NOTHING = { top: 0, right: 0, bottom: 0, left: 0 };

export function wholeFirst(
  facts: CloseUpFacts,
  room: Room,
  coarse: boolean,
  at: (scale: number, dpr: number) => Scene,
): boolean {
  const fit = posesFit({ ...room, keep: keepAtLeast(NOTHING, SIDEWAYS_CLEAR) }, [at]);
  if (fit.dpr !== room.dpr || (facts.display.w * fit.scale) / fit.dpr < READ) return false;
  if (!coarse) return true;
  const keys = at(fit.scale, fit.dpr).items.flatMap((i) => i.places.map((p) => shapeBox(p.shape).h));
  return Math.min(...keys) >= PRESS;
}
