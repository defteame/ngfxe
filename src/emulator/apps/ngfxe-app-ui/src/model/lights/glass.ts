// SPDX-License-Identifier: MPL-2.0
// A monochrome display's empty glass on a card: the colour of its ground with the light off, as CSS, and how far it is
// painted round the cells beneath a picture cut through at its window. A colour display has none of it. On the stage the
// core paints the glass itself (`features/phone/face/Lcd.tsx`).

import { glassOf } from "@ngfxe/core";

import type { Face } from "../../core/types";
import { colourOf } from "./ambient";

/** A colour's channels (0 to 255) as CSS. */
export function cssOf([r, g, b]: readonly [number, number, number]): string {
  return colourOf({ rgb: [r, g, b], a: 1 });
}

/** The colour of the phone's glass with its light off, CSS: what a card's picture of it shows. Null for a colour
 *  display. */
export function groundUnlit(face: Pick<Face, "displays">): string | null {
  const glass = glassOf(face);
  return glass === null ? null : cssOf(glass.ground);
}

/** Where the ground is painted beneath a picture cut through at its window, for the cells at `[x, y, w, h]`: a tenth of
 *  their longer side past them all round, as far as the core paints it on the stage (`glassMargin`). */
export function groundBox([x, y, w, h]: readonly [number, number, number, number]): [number, number, number, number] {
  const d = Math.max(w, h) / 10;
  return [x - d, y - d, w + 2 * d, h + 2 * d];
}
