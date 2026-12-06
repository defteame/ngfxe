// SPDX-License-Identifier: MPL-2.0
// What a running phone would press under the pointer on the editor's canvas, for its pressed shading alone: the hit
// test a running phone's pointer takes — the even-odd rule over an outline's chord ring, as the face carries it
// (`model/skin-edit/geom.ts`'s `inOutline`, `model/skin/ring.ts`'s chords) — a shape in the picture's pixels holding the
// point inside it, a cap's hole none of its cap's. What a press of the editor takes is the editing model's one pick
// (`model/skin-edit/pick.ts`): the shading is shown where the shape it takes holds the point as the phone would.

import { inOutline } from "../../model/skin-edit/geom";
import type { Drawn } from "./shapes";
import type { Pair } from "./viewport";

/** Whether a shape holds the picture's point `p` (a cap's hole holds none of its cap's). */
export function holds(s: Drawn, p: Pair): boolean {
  if (!inOutline(s.outline, p)) return false;
  return s.hole === undefined || !inOutline(s.hole, p);
}
